//! gdi32 minimal : objets GDI (pinceaux, plumes) et primitives de dessin qui
//! alimentent la liste de commandes du noyau GUI. Le backend (X11) rejoue cette
//! liste à chaque cycle de peinture.

use crate::dlls::gui::{self, DrawCmd, FontSpec, Rect};
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BitmapInfoHeader {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bit_count: u16,
    pub compression: u32,
    pub size_image: u32,
    pub x_pels_per_meter: i32,
    pub y_pels_per_meter: i32,
    pub colors_used: u32,
    pub colors_important: u32,
}

#[repr(C)]
pub struct BitmapObject {
    pub bm_type: i32,
    pub bm_width: i32,
    pub bm_height: i32,
    pub bm_width_bytes: i32,
    pub bm_planes: u16,
    pub bm_bits_pixel: u16,
    pub bm_bits: *mut c_void,
}

#[repr(C)]
pub struct LogBrush {
    pub style: u32,
    pub color: u32,
    pub hatch: usize,
}

#[repr(C)]
pub struct WinPoint {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct LogPen {
    pub style: u32,
    pub width: WinPoint,
    pub color: u32,
}

#[repr(C)]
pub struct LogFontA {
    pub height: i32,
    pub width: i32,
    pub escapement: i32,
    pub orientation: i32,
    pub weight: i32,
    pub italic: u8,
    pub underline: u8,
    pub strikeout: u8,
    pub charset: u8,
    pub out_precision: u8,
    pub clip_precision: u8,
    pub quality: u8,
    pub pitch_and_family: u8,
    pub face: [u8; 32],
}

#[repr(C)]
pub struct LogFontW {
    pub height: i32,
    pub width: i32,
    pub escapement: i32,
    pub orientation: i32,
    pub weight: i32,
    pub italic: u8,
    pub underline: u8,
    pub strikeout: u8,
    pub charset: u8,
    pub out_precision: u8,
    pub clip_precision: u8,
    pub quality: u8,
    pub pitch_and_family: u8,
    pub face: [u16; 32],
}

pub extern "win64" fn get_stock_object(index: i32) -> usize {
    if index >= 0 {
        (index as usize) + 1
    } else {
        0
    }
}

pub extern "win64" fn create_solid_brush(color: u32) -> usize {
    gui::create_solid_brush(color)
}

pub extern "win64" fn create_pen(style: u32, width: i32, color: u32) -> usize {
    gui::create_pen(style, width, color)
}

fn create_font_common(
    height: i32,
    width: i32,
    weight: i32,
    italic: u32,
    underline: u32,
    strikeout: u32,
    face: String,
) -> usize {
    gui::create_font(FontSpec {
        height,
        width,
        weight,
        italic: italic != 0,
        underline: underline != 0,
        strikeout: strikeout != 0,
        face: if face.is_empty() {
            "fixed".to_string()
        } else {
            face
        },
    })
}

pub unsafe extern "win64" fn create_font_a(
    height: i32,
    width: i32,
    _escapement: i32,
    _orientation: i32,
    weight: i32,
    italic: u32,
    underline: u32,
    strikeout: u32,
    _charset: u32,
    _out_precision: u32,
    _clip_precision: u32,
    _quality: u32,
    _pitch_and_family: u32,
    face: *const u8,
) -> usize {
    let face = if face.is_null() {
        String::new()
    } else {
        crate::dlls::cstr(face)
    };
    create_font_common(height, width, weight, italic, underline, strikeout, face)
}

pub unsafe extern "win64" fn create_font_w(
    height: i32,
    width: i32,
    _escapement: i32,
    _orientation: i32,
    weight: i32,
    italic: u32,
    underline: u32,
    strikeout: u32,
    _charset: u32,
    _out_precision: u32,
    _clip_precision: u32,
    _quality: u32,
    _pitch_and_family: u32,
    face: *const u16,
) -> usize {
    let face = if face.is_null() {
        String::new()
    } else {
        crate::dlls::wstr(face)
    };
    create_font_common(height, width, weight, italic, underline, strikeout, face)
}

pub extern "win64" fn select_object(hdc: usize, obj: usize) -> usize {
    gui::select_object(hdc, obj)
}

pub extern "win64" fn delete_object(obj: usize) -> i32 {
    gui::delete_object(obj) as i32
}

/// Taille d'un DIBSECTION en x64 : BITMAP (32), BITMAPINFOHEADER (40),
/// dsBitfields (12), dshSection (aligné, 8) et dsOffset (4, puis 4 de
/// remplissage).
const DIBSECTION_SIZE: usize = 104;

/// Remplit un DIBSECTION : la hauteur de dsBmih est négative pour une DIB
/// haut-bas, comme à sa création.
unsafe fn write_dib_section(
    out: *mut u8,
    obj: usize,
    width: usize,
    height: usize,
    width_bytes: usize,
    bits_per_pixel: u16,
    bits: usize,
) {
    std::ptr::write_bytes(out, 0, DIBSECTION_SIZE);
    std::ptr::write_unaligned(
        out.cast::<BitmapObject>(),
        BitmapObject {
            bm_type: 0,
            bm_width: width as i32,
            bm_height: height as i32,
            bm_width_bytes: width_bytes as i32,
            bm_planes: 1,
            bm_bits_pixel: bits_per_pixel,
            bm_bits: bits as *mut c_void,
        },
    );
    let top_down = gui::dib_top_down(obj).unwrap_or(false);
    let put = |off: usize, v: u32| (out.add(off) as *mut u32).write_unaligned(v);
    put(32, 40); // biSize
    put(36, width as u32);
    put(
        40,
        if top_down {
            (height as i32).wrapping_neg() as u32
        } else {
            height as u32
        },
    );
    (out.add(44) as *mut u16).write_unaligned(1); // biPlanes
    (out.add(46) as *mut u16).write_unaligned(bits_per_pixel);
    put(48, 0); // BI_RGB
    put(52, (width_bytes * height) as u32); // biSizeImage
}

pub unsafe extern "win64" fn get_object_a(obj: usize, size: i32, out: *mut c_void) -> i32 {
    get_object_common(obj, size, out, false)
}

pub unsafe extern "win64" fn get_object_w(obj: usize, size: i32, out: *mut c_void) -> i32 {
    get_object_common(obj, size, out, true)
}

unsafe fn get_object_common(obj: usize, size: i32, out: *mut c_void, wide: bool) -> i32 {
    let Some(info) = gui::object_info(obj) else {
        return 0;
    };
    let needed = match &info {
        gui::GdiObjectInfo::Brush { .. } => core::mem::size_of::<LogBrush>(),
        gui::GdiObjectInfo::Pen { .. } => core::mem::size_of::<LogPen>(),
        gui::GdiObjectInfo::Font(_) => {
            if wide {
                core::mem::size_of::<LogFontW>()
            } else {
                core::mem::size_of::<LogFontA>()
            }
        }
        // DIBSECTION (104 octets) quand le tampon le permet et que la bitmap
        // en est une : wxWidgets n'utilise les pixels d'une DIB section
        // qu'après ce test, sinon il les recopie par GetDIBits (#793).
        gui::GdiObjectInfo::Bitmap { bits, .. }
            if *bits != 0
                && size >= DIBSECTION_SIZE as i32
                && !out.is_null()
                && !gui::is_device_dependent(obj) =>
        {
            DIBSECTION_SIZE
        }
        gui::GdiObjectInfo::Bitmap { .. } => core::mem::size_of::<BitmapObject>(),
        // GetObject ne décrit pas les régions (GetRgnBox s'en charge).
        gui::GdiObjectInfo::Region(_) => return 0,
    };
    if out.is_null() && size == 0 {
        return needed as i32;
    }
    if out.is_null() || size < needed as i32 {
        crate::process::set_last_error(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    match info {
        gui::GdiObjectInfo::Brush {
            style,
            color,
            hatch,
        } => {
            std::ptr::write_unaligned(
                out.cast::<LogBrush>(),
                LogBrush {
                    style,
                    color,
                    hatch,
                },
            );
        }
        gui::GdiObjectInfo::Pen {
            style,
            width,
            color,
        } => {
            std::ptr::write_unaligned(
                out.cast::<LogPen>(),
                LogPen {
                    style,
                    width: WinPoint { x: width, y: 0 },
                    color,
                },
            );
        }
        gui::GdiObjectInfo::Bitmap {
            width,
            height,
            width_bytes,
            bits_per_pixel,
            bits,
        } => {
            if needed == DIBSECTION_SIZE {
                write_dib_section(
                    out.cast::<u8>(),
                    obj,
                    width,
                    height,
                    width_bytes,
                    bits_per_pixel,
                    bits,
                );
                return needed as i32;
            }
            std::ptr::write_unaligned(
                out.cast::<BitmapObject>(),
                BitmapObject {
                    bm_type: 0,
                    bm_width: width as i32,
                    bm_height: height as i32,
                    bm_width_bytes: width_bytes as i32,
                    bm_planes: 1,
                    bm_bits_pixel: bits_per_pixel,
                    // Une DDB n'expose pas ses pixels (bmBits nul).
                    bm_bits: if gui::is_device_dependent(obj) {
                        std::ptr::null_mut()
                    } else {
                        bits as *mut c_void
                    },
                },
            );
        }
        gui::GdiObjectInfo::Font(font) if wide => {
            let mut face = [0u16; 32];
            for (dst, ch) in face.iter_mut().zip(font.face.encode_utf16()) {
                *dst = ch;
            }
            std::ptr::write_unaligned(
                out.cast::<LogFontW>(),
                LogFontW {
                    height: font.height,
                    width: font.width,
                    escapement: 0,
                    orientation: 0,
                    weight: font.weight,
                    italic: font.italic as u8,
                    underline: font.underline as u8,
                    strikeout: font.strikeout as u8,
                    charset: 1,
                    out_precision: 0,
                    clip_precision: 0,
                    quality: 0,
                    pitch_and_family: 0,
                    face,
                },
            );
        }
        gui::GdiObjectInfo::Font(font) => {
            let mut face = [0u8; 32];
            let ansi = crate::dlls::encode_ansi(&font.face);
            let count = ansi.len().min(face.len() - 1);
            face[..count].copy_from_slice(&ansi[..count]);
            std::ptr::write_unaligned(
                out.cast::<LogFontA>(),
                LogFontA {
                    height: font.height,
                    width: font.width,
                    escapement: 0,
                    orientation: 0,
                    weight: font.weight,
                    italic: font.italic as u8,
                    underline: font.underline as u8,
                    strikeout: font.strikeout as u8,
                    charset: 1,
                    out_precision: 0,
                    clip_precision: 0,
                    quality: 0,
                    pitch_and_family: 0,
                    face,
                },
            );
        }
        gui::GdiObjectInfo::Region(_) => return 0,
    }
    needed as i32
}

pub extern "win64" fn set_text_color(hdc: usize, color: u32) -> u32 {
    gui::set_dc_text_color(hdc, color)
}

pub extern "win64" fn set_bk_color(hdc: usize, color: u32) -> u32 {
    gui::set_dc_bk_color(hdc, color)
}

pub extern "win64" fn set_bk_mode(hdc: usize, mode: u32) -> u32 {
    gui::set_dc_bk_mode(hdc, mode)
}

/// Remplit un rectangle par le pinceau courant ou une couleur constante.
pub unsafe extern "win64" fn pat_blt(
    hdc: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    rop: u32,
) -> i32 {
    if gui::dc_window(hdc).is_none() {
        crate::process::set_last_error(1400); // ERROR_INVALID_HANDLE
        return 0;
    }
    if width <= 0 || height <= 0 {
        crate::process::set_last_error(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    let (color, operation) = match rop {
        0x00F0_0021 => (gui::object_color(gui::dc_brush(hdc)), gui::RasterOp::Copy),
        0x0000_0042 => (Some(0), gui::RasterOp::Clear),
        0x00FF_0062 => (Some(0x00FF_FFFF), gui::RasterOp::Set),
        0x005A_0049 => (gui::object_color(gui::dc_brush(hdc)), gui::RasterOp::Xor), // PATINVERT
        0x0055_0009 => (Some(0), gui::RasterOp::Invert),                            // DSTINVERT
        0x00A0_00C9 => (gui::object_color(gui::dc_brush(hdc)), gui::RasterOp::And), // PATAND
        0x00FA_0089 => (gui::object_color(gui::dc_brush(hdc)), gui::RasterOp::Or),  // PATOR
        _ => {
            crate::process::set_last_error(87);
            return 0;
        }
    };
    if let Some(color) = color {
        gui::record(
            hdc,
            DrawCmd::PatternRect {
                rect: Rect::from_size(x, y, width, height),
                color,
                rop: operation,
            },
        );
    }
    1
}

/// Copie une aire entre deux DC de fenêtre. ROP pris en charge : SRCCOPY.
pub extern "win64" fn bit_blt(
    dst_hdc: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    src_hdc: usize,
    src_x: i32,
    src_y: i32,
    rop: u32,
) -> i32 {
    blit_common(
        dst_hdc, x, y, width, height, src_hdc, src_x, src_y, width, height, rop, false,
    )
}

/// Copie/redimensionne une aire entre DC de fenêtre par rééchantillonnage X11.
pub extern "win64" fn stretch_blt(
    dst_hdc: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    src_hdc: usize,
    src_x: i32,
    src_y: i32,
    src_width: i32,
    src_height: i32,
    rop: u32,
) -> i32 {
    blit_common(
        dst_hdc, x, y, width, height, src_hdc, src_x, src_y, src_width, src_height, rop, true,
    )
}

fn blit_common(
    dst_hdc: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    src_hdc: usize,
    src_x: i32,
    src_y: i32,
    src_width: i32,
    src_height: i32,
    rop: u32,
    stretch: bool,
) -> i32 {
    let Some(operation) = bitblt_rop(rop) else {
        crate::process::set_last_error(87); // ERROR_INVALID_PARAMETER
        return 0;
    };
    // Source en coordonnées logiques de son DC (la destination est
    // déplacée par gui::record, #1232).
    let (sdx, sdy) = gui::dc_offset(src_hdc);
    let (src_x, src_y) = (src_x + sdx, src_y + sdy);
    if width <= 0 || height <= 0 || src_width <= 0 || src_height <= 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let Some(dst_hwnd) = gui::dc_window(dst_hdc) else {
        crate::process::set_last_error(1400);
        return 0;
    };
    let Some(src_hwnd) = gui::dc_window(src_hdc) else {
        crate::process::set_last_error(1400);
        return 0;
    };
    // Destination dans un autre processus (#1345) : elle ne reçoit que des
    // images, la source étant lue ici.
    let dst_foreign = dst_hwnd != 0
        && gui::wnd_proc_of(dst_hwnd).is_none()
        && gui::foreign_window(dst_hwnd).is_some();
    if (dst_hwnd != 0 && gui::wnd_proc_of(dst_hwnd).is_none() && !dst_foreign)
        || (src_hwnd != 0 && gui::wnd_proc_of(src_hwnd).is_none())
    {
        crate::process::set_last_error(1400);
        return 0;
    }
    let Some(dst_right) = x.checked_add(width) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let Some(dst_bottom) = y.checked_add(height) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let Some(src_right) = src_x.checked_add(src_width) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let Some(src_bottom) = src_y.checked_add(src_height) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let source = Rect {
        left: src_x,
        top: src_y,
        right: src_right,
        bottom: src_bottom,
    };
    let destination = Rect {
        left: x,
        top: y,
        right: dst_right,
        bottom: dst_bottom,
    };
    let cmd = if src_hwnd != 0 && dst_hwnd != 0 && !dst_foreign {
        DrawCmd::Blit {
            source_hwnd: src_hwnd,
            source,
            destination,
            stretch,
            smooth: stretch && gui::dc_stretch_mode(dst_hdc) == HALFTONE,
            rop: operation,
        }
    } else {
        let snapshot = if src_hwnd == 0 {
            gui::bitmap_snapshot(src_hdc, source)
        } else {
            gui::capture_window(src_hwnd, source)
        };
        let Some(mut snapshot) = snapshot else {
            crate::process::set_last_error(1400); // source bitmap/window unavailable
            return 0;
        };
        let src_bitmap = if src_hwnd == 0 {
            gui::dc_bitmap(src_hdc)
        } else {
            0
        };
        if dst_hwnd == 0
            && gui::is_monochrome(gui::dc_bitmap(dst_hdc))
            && !gui::is_monochrome(src_bitmap)
        {
            to_monochrome(&mut snapshot.pixels, gui::dc_bk_color(src_hdc));
        }
        let Some(pixels) = resize_bitmap(snapshot, width as usize, height as usize) else {
            crate::process::set_last_error(8); // ERROR_NOT_ENOUGH_MEMORY
            return 0;
        };
        DrawCmd::Bitmap {
            rect: destination,
            pixels,
            rop: operation,
        }
    };
    if !gui::record(dst_hdc, cmd) {
        return 0;
    }
    if dst_foreign && src_hwnd == 0 && !stretch {
        shape_foreign_popup(dst_hwnd, src_hdc, src_x, src_y, x, y, width, height);
    }
    1
}

/// Surgissant d'un autre processus peint en entier depuis une bitmap 32 bits
/// à alpha (processus GPU de Chromium, sortie logicielle) : sous Windows le
/// compositeur respecte l'alpha de ces fenêtres translucides, et la marge
/// d'ombre laisse voir le dessous. Le serveur X ne compose pas l'alpha :
/// les pixels transparents sont découpés par une forme X, comme pour
/// UpdateLayeredWindow (#1220, #1357).
#[allow(clippy::too_many_arguments)]
fn shape_foreign_popup(
    hwnd: usize,
    src_hdc: usize,
    src_x: i32,
    src_y: i32,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    let Some(f) = gui::foreign_window(hwnd) else {
        return;
    };
    if f.style & WS_POPUP == 0 && f.ex_style & WS_EX_LAYERED == 0 {
        return;
    }
    // Taille de la fenêtre X11, ou à défaut (sans serveur) celle de l'image.
    let client = gui::foreign_client_rect(hwnd).unwrap_or(gui::Rect {
        left: 0,
        top: 0,
        right: x + width,
        bottom: y + height,
    });
    // Seule une image de toute la fenêtre décide de la forme : une mise à
    // jour partielle garde la précédente.
    if x > 0 || y > 0 || x + width < client.right || y + height < client.bottom {
        return;
    }
    let Some((bw, bh, pixels, true)) = gui::bitmap_pixels(gui::dc_bitmap(src_hdc)) else {
        return;
    };
    let (cw, ch) = (client.right as usize, client.bottom as usize);
    let mut area = vec![0u32; cw * ch];
    for row in 0..ch {
        for col in 0..cw {
            let px = src_x as i64 - x as i64 + col as i64;
            let py = src_y as i64 - y as i64 + row as i64;
            if px >= 0 && py >= 0 && (px as usize) < bw && (py as usize) < bh {
                area[row * cw + col] = pixels[py as usize * bw + px as usize];
            }
        }
    }
    let shape = super::win32_basics::layered_shape(cw, ch, &area, true, None);
    // La même forme n'est pas renvoyée à chaque image.
    static LAST: std::sync::Mutex<Option<(u64, Option<Vec<gui::Rect>>)>> =
        std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last
        .as_ref()
        .is_some_and(|(xid, s)| *xid == f.xid && *s == shape)
    {
        return;
    }
    #[cfg(test)]
    FOREIGN_SHAPES.with(|v| v.borrow_mut().push((f.xid, shape.clone())));
    gui::with_backend_public(|b| b.shape_foreign(f.xid, shape.as_deref()));
    *last = Some((f.xid, shape));
}

#[cfg(test)]
thread_local! {
    static FOREIGN_SHAPES: std::cell::RefCell<Vec<(u64, Option<Vec<gui::Rect>>)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Copie couleur → monochrome (documentation de BitBlt, Remarks) : les
/// pixels de la couleur de fond du DC source deviennent blancs, tous les
/// autres noirs. wxWidgets fabrique ainsi le masque d'une bitmap
/// (#1121 : la graduation des vumètres d'Audacity était recouverte).
fn to_monochrome(pixels: &mut [u32], bk_colorref: u32) {
    // Les bitmaps gardent des COLORREF ; le fond peut être un PALETTERGB
    // (0x02BBGGRR) : seule la couleur compte.
    let bk = bk_colorref & 0x00FF_FFFF;
    for p in pixels {
        *p = if *p & 0x00FF_FFFF == bk {
            0x00FF_FFFF
        } else {
            0
        };
    }
}

fn bitblt_rop(rop: u32) -> Option<gui::RasterOp> {
    Some(match rop {
        0x00CC_0020 => gui::RasterOp::Copy,         // SRCCOPY
        0x00EE_0086 => gui::RasterOp::Or,           // SRCPAINT
        0x0088_00C6 => gui::RasterOp::And,          // SRCAND
        0x0066_0046 => gui::RasterOp::Xor,          // SRCINVERT
        0x0033_0008 => gui::RasterOp::CopyInverted, // NOTSRCCOPY
        0x0055_0009 => gui::RasterOp::Invert,       // DSTINVERT
        0x0000_0042 => gui::RasterOp::Clear,        // BLACKNESS
        0x00FF_0062 => gui::RasterOp::Set,          // WHITENESS
        0x0044_0328 => gui::RasterOp::SrcErase,     // SRCERASE
        0x0011_0226 => gui::RasterOp::NotSrcErase,  // NOTSRCERASE
        0x00BB_0226 => gui::RasterOp::MergePaint,   // MERGEPAINT
        0x00F0_0009 => gui::RasterOp::PatCopy,      // PATCOPY
        0x00FB_0A09 => gui::RasterOp::PatPaint,     // PATPAINT
        0x00AA_0029 => gui::RasterOp::DstCopy,      // DSTCOPY
        _ => return None,
    })
}

struct ResizeCache {
    key: (usize, usize, usize, usize),
    source: Vec<u32>,
    output: Vec<u32>,
}
static RESIZE_CACHE: Mutex<Option<ResizeCache>> = Mutex::new(None);

#[cfg(test)]
mod region_tests {
    use super::*;

    #[test]
    fn create_rect_rgn_alloue_un_objet_region() {
        let rgn = create_rect_rgn(10, 10, 30, 20);
        assert_ne!(rgn, 1, "1 est WHITE_BRUSH");
        assert_eq!(get_object_type(rgn), 8); // OBJ_REGION
        let mut boite = Rect::default();
        assert_eq!(unsafe { get_rgn_box(rgn, &mut boite) }, SIMPLEREGION);
        assert_eq!(boite, Rect::from_size(10, 10, 20, 10));
        assert_eq!(pt_in_region(rgn, 10, 10), 1);
        assert_eq!(pt_in_region(rgn, 30, 10), 0);
        let dehors = Rect::from_size(40, 40, 5, 5);
        let dedans = Rect::from_size(25, 15, 20, 20);
        assert_eq!(unsafe { rect_in_region(rgn, &dehors) }, 0);
        assert_eq!(unsafe { rect_in_region(rgn, &dedans) }, 1);
        assert_eq!(offset_rgn(rgn, 5, 5), SIMPLEREGION);
        assert_eq!(unsafe { get_rgn_box(rgn, &mut boite) }, SIMPLEREGION);
        assert_eq!(boite, Rect::from_size(15, 15, 20, 10));
        // Combinaison dans une région cible, puis libération par DeleteObject.
        let autre = create_rect_rgn(0, 0, 100, 100);
        let cible = create_rect_rgn(0, 0, 0, 0);
        assert_eq!(combine_rgn(cible, rgn, autre, 1), SIMPLEREGION); // RGN_AND
        assert_eq!(unsafe { get_rgn_box(cible, &mut boite) }, SIMPLEREGION);
        assert_eq!(boite, Rect::from_size(15, 15, 20, 10));
        assert_eq!(set_rect_rgn(cible, 0, 0, 0, 0), 1);
        assert_eq!(unsafe { get_rgn_box(cible, &mut boite) }, NULLREGION);
        for h in [rgn, autre, cible] {
            assert_eq!(delete_object(h), 1);
            assert_eq!(get_object_type(h), 0);
        }
        assert_eq!(unsafe { get_rgn_box(rgn, &mut boite) }, REGION_ERROR);
        // L'export « ext » suit le même chemin.
        let via_ext = crate::dlls::gdi32_ext::create_rect_rgn(0, 0, 1, 1);
        assert_eq!(get_object_type(via_ext), 8);
        assert_eq!(delete_object(via_ext), 1);
    }
}

#[cfg(test)]
mod scaling_tests {
    use super::*;
    #[test]
    fn image_ajustee_sans_deformation() {
        // Image 4×2 rouge opaque dans une boîte 8×8 : bandes de fond en haut
        // et en bas, image centrée sur 8×4.
        let red = [[255u8, 0, 0, 255]; 8];
        let out = fit_rgba(4, 2, &red, 8, 8, 0x00FF_FFFF);
        assert_eq!(out.len(), 64);
        assert_eq!(out[0], 0x00FF_FFFF);
        assert_eq!(out[2 * 8 + 4], 0x0000_00FF);
        assert_eq!(out[5 * 8 + 7], 0x0000_00FF);
        assert_eq!(out[7 * 8], 0x00FF_FFFF);
        // Transparence composée sur le fond.
        let clear = [[0u8, 0, 0, 0]; 1];
        assert_eq!(
            fit_rgba(1, 1, &clear, 2, 2, 0x0012_3456),
            vec![0x0012_3456; 4]
        );
    }
    #[test]
    fn agrandissement_lisse_et_bitmap_4k() {
        let image = gui::BitmapSnapshot {
            width: 2,
            height: 1,
            pixels: vec![0, 0x00ff_ffff],
        };
        let output = resize_bitmap(image, 3, 1).unwrap();
        assert_eq!(output, [0, 0x0080_8080, 0x00ff_ffff]);
        let image = gui::BitmapSnapshot {
            width: 1,
            height: 1,
            pixels: vec![0x0012_3456],
        };
        let output = resize_bitmap(image, 3840, 2160).unwrap();
        assert_eq!(output.len(), 3840 * 2160);
        assert_eq!(output[0], 0x0012_3456);
        assert_eq!(output[output.len() - 1], 0x0012_3456);
    }
}

fn resize_bitmap(snapshot: gui::BitmapSnapshot, width: usize, height: usize) -> Option<Vec<u32>> {
    let count = width.checked_mul(height)?;
    if width == 0
        || height == 0
        || count > gui::MAX_BITMAP_PIXELS
        || snapshot.width == 0
        || snapshot.height == 0
    {
        return None;
    }
    if snapshot.pixels.len() < snapshot.width.checked_mul(snapshot.height)? {
        return None;
    }
    if snapshot.width == width && snapshot.height == height {
        return Some(snapshot.pixels);
    }
    let key = (snapshot.width, snapshot.height, width, height);
    let cacheable = count >= 65536;
    if cacheable {
        if let Some(cached) = RESIZE_CACHE
            .lock()
            .ok()?
            .as_ref()
            .filter(|c| c.key == key && c.source == snapshot.pixels)
        {
            return Some(cached.output.clone());
        }
    }
    let mut output = vec![0; count];
    for y in 0..height {
        let sy = (y as f32 + 0.5) * snapshot.height as f32 / height as f32 - 0.5;
        for x in 0..width {
            let sx = (x as f32 + 0.5) * snapshot.width as f32 / width as f32 - 0.5;
            output[y * width + x] =
                gui::bilinear_colorref(&snapshot.pixels, snapshot.width, snapshot.height, sx, sy);
        }
    }
    if cacheable {
        *RESIZE_CACHE.lock().ok()? = Some(ResizeCache {
            key,
            source: snapshot.pixels,
            output: output.clone(),
        });
    }
    Some(output)
}

pub extern "win64" fn create_compatible_dc(_dc: usize) -> usize {
    // Les opérations de dessin écrivent dans la bitmap sélectionnée.
    gui::create_dc(0)
}

pub extern "win64" fn create_compatible_bitmap(dc: usize, width: i32, height: i32) -> usize {
    if gui::dc_window(dc).is_none() {
        crate::process::set_last_error(1400); // ERROR_INVALID_HANDLE
        return 0;
    }
    if width < 0 || height < 0 {
        crate::trace!("CreateCompatibleBitmap refusée : {width}x{height}");
        crate::process::set_last_error(87);
        return 0;
    }
    // Largeur ou hauteur nulle : Windows rend une bitmap 1x1 monochrome,
    // pas une erreur (documentation de CreateCompatibleBitmap, Remarks :
    // « If either the width or the height of the bitmap is zero,
    // CreateCompatibleBitmap returns the handle to a 1-by-1 pixel,
    // monochrome bitmap »). La VCL de Delphi en dépend pour toute TBitmap
    // vide ; un échec levait EOutOfResources dans WinSCP x86 (#905).
    // Voir docs/compat/gdi32-comportements.md : ne pas refuser ce cas.
    let (width, height) = if width == 0 || height == 0 {
        (1, 1)
    } else {
        (width, height)
    };
    match gui::create_compatible_bitmap(width, height) {
        Some(bitmap) => bitmap,
        None => {
            crate::process::set_last_error(8); // ERROR_NOT_ENOUGH_MEMORY
            0
        }
    }
}

/// Crée une DIB section 24/32bpp BI_RGB (ou BI_BITFIELDS BGRX en 32 bpp) ;
/// le tampon exposé utilise des pixels BGR(X).
pub unsafe extern "win64" fn create_dib_section(
    dc: usize,
    info: *const BitmapInfoHeader,
    usage: u32,
    bits: *mut *mut c_void,
    section: usize,
    offset: u32,
) -> usize {
    if !bits.is_null() {
        // Les appelants (SDL) copient parfois sans vérifier : jamais de pointeur indéfini.
        std::ptr::write_unaligned(bits, std::ptr::null_mut());
    }
    // DC 0 ou DC de l'écran (GetDC(NULL)) : le format vient de la BITMAPINFO.
    if dc != 0 && gui::dc_window(dc).is_none() {
        crate::process::set_last_error(1400);
        return 0;
    }
    // ppvBits peut être nul : la DIB est créée, ses pixels restent
    // accessibles par GetDIBits ou un DC mémoire.
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let header = std::ptr::read_unaligned(info);
    // BI_BITFIELDS en 32 bits (en-têtes V4/V5 des curseurs SDL) : les masques
    // usuels B8G8R8(A8) correspondent au tampon BGRX de Winlux.
    let bitfields_ok = header.compression == 3 && header.bit_count == 32 && {
        let masks = (info as *const u8).add(40) as *const u32;
        let (r, g, b) = (
            std::ptr::read_unaligned(masks),
            std::ptr::read_unaligned(masks.add(1)),
            std::ptr::read_unaligned(masks.add(2)),
        );
        (r, g, b) == (0x00FF_0000, 0x0000_FF00, 0x0000_00FF) || (r, g, b) == (0, 0, 0)
    };
    if header.size < std::mem::size_of::<BitmapInfoHeader>() as u32
        || header.width <= 0
        || header.height == 0
        || header.height == i32::MIN
        || header.planes != 1
        || !matches!(header.bit_count, 1 | 4 | 8 | 16 | 24 | 32)
        || (header.compression != 0 && !bitfields_ok) // BI_RGB ou BI_BITFIELDS BGRX
        || usage != 0 // DIB_RGB_COLORS
        || (section == 0 && offset != 0)
        || !offset.is_multiple_of(4)
    {
        // Diagnostic (WINLUX_TRACE=1) : une DIB refusée fait lever
        // EOutOfResources aux programmes Delphi sans dire laquelle.
        crate::trace!(
            "CreateDIBSection refusée : {}x{} {} bpp, compression {}, usage {usage}, section 0x{section:x}",
            header.width,
            header.height,
            header.bit_count,
            header.compression
        );
        crate::process::set_last_error(87);
        return 0;
    }
    // Table de couleurs (RGBQUAD : bleu, vert, rouge, réservé) après
    // l'en-tête pour 1, 4 et 8 bits ; biClrUsed nul = 2^bits entrées.
    let mut palette = Vec::new();
    if header.bit_count <= 8 {
        let max = 1usize << header.bit_count;
        let count = match header.colors_used as usize {
            0 => max,
            n => n.min(max),
        };
        let table = (info as *const u8).add(header.size as usize);
        for i in 0..count {
            let q = std::ptr::read_unaligned(table.add(i * 4) as *const [u8; 4]);
            palette.push(u32::from(q[0]) << 16 | u32::from(q[1]) << 8 | u32::from(q[2]));
        }
    }
    // hSection : les pixels vivent dans la section, à `offset` (Chromium y
    // dessine sa sortie logicielle et la partage avec le navigateur, #996).
    let Some((bitmap, pixel_bits)) = gui::create_dib_section_in(
        header.width,
        header.height.abs(),
        header.bit_count,
        header.height < 0,
        palette,
        (section != 0).then_some((section, offset)),
    ) else {
        crate::process::set_last_error(8); // ERROR_NOT_ENOUGH_MEMORY
        return 0;
    };
    if !bits.is_null() {
        std::ptr::write_unaligned(bits, pixel_bits.cast::<c_void>());
    }
    bitmap
}

pub extern "win64" fn delete_dc(dc: usize) -> i32 {
    if gui::dc_window(dc).is_some() {
        crate::dlls::winspool::delete_printer_dc(dc);
        gui::free_dc(dc);
        1
    } else {
        0
    }
}

pub extern "win64" fn get_device_caps(dc: usize, index: i32) -> i32 {
    if let Some(v) = crate::dlls::winspool::device_caps(dc, index) {
        return v;
    }
    screen_caps(index, gui::screen_size())
}

/// GetDeviceCaps d'un DC d'écran : 32 bits par pixel sur un plan, comme
/// EnumDisplaySettings. Darkplaces (xonotic-wgl.exe) refusait son mode
/// vidéo avec les 24 bits annoncés jusqu'ici (#1420).
fn screen_caps(index: i32, (w, h): (i32, i32)) -> i32 {
    // Taille physique à 96 ppp, en millimètres.
    let mm = |px: i32| px * 254 / 960;
    match index {
        2 => 1,        // TECHNOLOGY : DT_RASDISPLAY
        4 => mm(w),    // HORZSIZE
        6 => mm(h),    // VERTSIZE
        8 | 118 => w,  // HORZRES, DESKTOPHORZRES : écran réel, 1920 sans affichage
        10 | 117 => h, // VERTRES, DESKTOPVERTRES
        12 => 32,      // BITSPIXEL
        14 => 1,       // PLANES
        24 => -1,      // NUMCOLORS : plus de 256 couleurs
        38 => 0x7e99, // RASTERCAPS : BITBLT, BITMAP64, DI_BITMAP, DIBTODEV, STRETCHBLT, STRETCHDIB…
        88 | 90 => 96, // LOGPIXELSX, LOGPIXELSY
        104 => 0,     // SIZEPALETTE : pas de palette
        116 => 60,    // VREFRESH
        _ => 0,
    }
}

#[cfg(test)]
mod screen_caps_tests {
    /// #1420 : un DC d'écran annonce 32 bits sur un plan.
    #[test]
    fn screen_is_32_bits_one_plane() {
        let c = |i| super::screen_caps(i, (1920, 1080));
        assert_eq!(c(12) * c(14), 32);
        assert_eq!((c(8), c(10), c(118), c(117)), (1920, 1080, 1920, 1080));
        assert_eq!(c(2), 1);
        assert_eq!(c(24), -1);
    }
}

/// `TextOutA(hdc, x, y, texte, count)` : enregistre le texte au coin haut-gauche.
///
/// # Sécurité
/// `text` doit pointer sur `count` octets lisibles.
pub unsafe extern "win64" fn text_out_a(
    hdc: usize,
    x: i32,
    y: i32,
    text: *const u8,
    count: i32,
) -> i32 {
    if text.is_null() || gui::dc_window(hdc).is_none() {
        crate::process::set_last_error(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    let s = if count < 0 {
        crate::dlls::cstr(text)
    } else {
        crate::dlls::decode_ansi(std::slice::from_raw_parts(text, count as usize))
    };
    let color = gui::dc_text_color(hdc);
    // Fond opaque (mode 2, valeur par défaut Win32) : la couleur du fond est
    // dessinée derrière les glyphes ; mode transparent : aucun fond.
    let bk = if gui::dc_bk_mode(hdc) == 1 {
        None
    } else {
        Some(gui::dc_bk_color(hdc))
    };
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    let (x, y) = super::gdi32_ext::aligned_origin(hdc, x, y, &s);
    gui::record(
        hdc,
        DrawCmd::Text {
            x,
            y,
            text: s,
            color,
            bk,
            font,
        },
    );
    1
}

/// `SIZE` Win32.
#[repr(C)]
pub struct Size {
    cx: i32,
    cy: i32,
}

unsafe fn text_extent(hdc: usize, s: &str, size: *mut Size) -> i32 {
    if size.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    let font = crate::dlls::winspool::printer_text_font(hdc, font);
    let (cx, cy) = gui::measure_text(&font, s);
    std::ptr::write_unaligned(size, Size { cx, cy });
    1
}

/// `GetTextExtentPoint32A(hdc, text, count, size)` : taille du texte dans la
/// police sélectionnée du DC (fenêtre ou mémoire).
pub unsafe extern "win64" fn get_text_extent_point32_a(
    hdc: usize,
    text: *const u8,
    count: i32,
    size: *mut Size,
) -> i32 {
    if text.is_null() || count < 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let s = crate::dlls::decode_ansi(std::slice::from_raw_parts(text, count as usize));
    text_extent(hdc, &s, size)
}

pub unsafe extern "win64" fn get_text_extent_point32_w(
    hdc: usize,
    text: *const u16,
    count: i32,
    size: *mut Size,
) -> i32 {
    if text.is_null() || count < 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, count as usize));
    text_extent(hdc, &s, size)
}

type IconCache = HashMap<(String, usize, u32), Vec<u32>>;
static ICON_CACHE: OnceLock<Mutex<IconCache>> = OnceLock::new();

fn desktop_icon_name(request: &str) -> Option<String> {
    if !request.ends_with(".desktop") {
        return Some(request.to_string());
    }
    let mut candidates = Vec::new();
    if Path::new(request).is_absolute() {
        candidates.push(PathBuf::from(request));
    } else {
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(
                PathBuf::from(home)
                    .join(".local/share/applications")
                    .join(request),
            );
        }
        candidates.push(PathBuf::from("/usr/local/share/applications").join(request));
        candidates.push(PathBuf::from("/usr/share/applications").join(request));
    }
    for path in candidates {
        let Ok(file) = File::open(path) else { continue };
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Some(icon) = line.strip_prefix("Icon=") {
                let icon = icon.trim();
                if !icon.is_empty() {
                    return Some(icon.to_string());
                }
            }
        }
    }
    None
}

fn resolve_icon_path(request: &str) -> Option<PathBuf> {
    let icon = desktop_icon_name(request)?;
    let direct = PathBuf::from(&icon);
    if direct.is_file()
        && direct
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Some(direct);
    }
    let icon = icon.strip_suffix(".png").unwrap_or(&icon);
    // Le thème d'icônes de Winlux d'abord (/usr/share/icons/Winlux sur
    // l'ISO) : sans lui, la liste d'images système retombait sur l'icône de
    // fenêtre par défaut pour les dossiers et les fichiers (#794).
    let themes = [
        "Winlux",
        "Mint-L",
        "Mint-Y",
        "Mint-X",
        "hicolor",
        "HighContrast",
        "Yaru",
    ];
    let sections = [
        "apps",
        "places",
        "categories",
        "status",
        "devices",
        "mimetypes",
        "legacy",
    ];
    let sizes = [
        "512", "256@2x", "256x256", "256", "128@2x", "128x128", "128", "96x96", "64@2x", "64x64",
        "64", "48x48", "48", "32x32", "32",
    ];
    for theme in themes {
        for size in sizes {
            for section in sections {
                for candidate in [
                    PathBuf::from("/usr/share/icons")
                        .join(theme)
                        .join(section)
                        .join(size)
                        .join(format!("{icon}.png")),
                    PathBuf::from("/usr/share/icons")
                        .join(theme)
                        .join(size)
                        .join(section)
                        .join(format!("{icon}.png")),
                ] {
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    let pixmap = PathBuf::from("/usr/share/pixmaps").join(format!("{icon}.png"));
    pixmap.is_file().then_some(pixmap)
}

/// Icône du thème Linux (nom freedesktop) en image avec alpha.
pub(crate) fn theme_icon(name: &str) -> Option<super::icons::Image> {
    let (w, h, rgba) = decode_png(&resolve_icon_path(name)?)?;
    let px = rgba
        .iter()
        .map(|p| ((p[3] as u32) << 24) | ((p[2] as u32) << 16) | ((p[1] as u32) << 8) | p[0] as u32)
        .collect();
    Some(super::icons::Image { w, h, px })
}

fn decode_png(path: &Path) -> Option<(usize, usize, Vec<[u8; 4]>)> {
    let file = File::open(path).ok()?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width == 0 || info.height == 0 || info.width > 4096 || info.height > 4096 {
        return None;
    }
    let output_size = reader.output_buffer_size()?;
    if output_size > 64 * 1024 * 1024 {
        return None;
    }
    let mut buffer = vec![0; output_size];
    let info = reader.next_frame(&mut buffer).ok()?;
    let bytes = &buffer[..info.buffer_size()];
    let count = (info.width as usize).checked_mul(info.height as usize)?;
    let mut rgba = Vec::with_capacity(count);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| [p[0], p[1], p[2], p[3]]),
        ),
        png::ColorType::Rgb => rgba.extend(
            bytes
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| [p[0], p[1], p[2], 255]),
        ),
        png::ColorType::GrayscaleAlpha => rgba.extend(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| [p[0], p[0], p[0], p[1]]),
        ),
        png::ColorType::Grayscale => rgba.extend(bytes.iter().map(|p| [*p, *p, *p, 255])),
        png::ColorType::Indexed => return None,
    }
    (rgba.len() == count).then_some((info.width as usize, info.height as usize, rgba))
}

fn icon_pixels(request: &str, size: usize, background: u32) -> Option<Vec<u32>> {
    let key = (request.to_string(), size, background);
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(pixels) = cache.lock().ok()?.get(&key).cloned() {
        return Some(pixels);
    }
    let (width, height, source) = decode_png(&resolve_icon_path(request)?)?;
    let output = fit_rgba(width, height, &source, size, size, background);
    cache.lock().ok()?.insert(key, output.clone());
    Some(output)
}

/// Redimensionne (filtrage bilinéaire) une image RGBA pour qu'elle tienne,
/// proportions gardées et centrée, dans une boîte `box_w` × `box_h` ; la
/// transparence est composée sur `background` (COLORREF).
fn fit_rgba(
    width: usize,
    height: usize,
    source: &[[u8; 4]],
    box_w: usize,
    box_h: usize,
    background: u32,
) -> Vec<u32> {
    let scale = (box_w as f32 / width as f32).min(box_h as f32 / height as f32);
    let fitted_width = ((width as f32 * scale).round() as usize).clamp(1, box_w);
    let fitted_height = ((height as f32 * scale).round() as usize).clamp(1, box_h);
    let offset_x = (box_w - fitted_width) / 2;
    let offset_y = (box_h - fitted_height) / 2;
    let bg = [
        (background & 0xff) as u8,
        ((background >> 8) & 0xff) as u8,
        ((background >> 16) & 0xff) as u8,
    ];
    let mut output = vec![background; box_w * box_h];
    for y in 0..fitted_height {
        let sy = ((y as f32 + 0.5) * height as f32 / fitted_height as f32 - 0.5)
            .clamp(0.0, height.saturating_sub(1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(height - 1);
        let fy = sy - y0 as f32;
        for x in 0..fitted_width {
            let sx = ((x as f32 + 0.5) * width as f32 / fitted_width as f32 - 0.5)
                .clamp(0.0, width.saturating_sub(1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(width - 1);
            let fx = sx - x0 as f32;
            let sample = |channel: usize| {
                let top = source[y0 * width + x0][channel] as f32 * (1.0 - fx)
                    + source[y0 * width + x1][channel] as f32 * fx;
                let bottom = source[y1 * width + x0][channel] as f32 * (1.0 - fx)
                    + source[y1 * width + x1][channel] as f32 * fx;
                top * (1.0 - fy) + bottom * fy
            };
            let alpha = sample(3) / 255.0;
            let channel = |index: usize| {
                (sample(index) * alpha + bg[index] as f32 * (1.0 - alpha)).round() as u32
            };
            output[(offset_y + y) * box_w + offset_x + x] =
                channel(0) | (channel(1) << 8) | (channel(2) << 16);
        }
    }
    output
}

type ImageCache = Vec<((String, usize, usize, u32), Vec<u32>)>;
static IMAGE_CACHE: OnceLock<Mutex<ImageCache>> = OnceLock::new();

/// Pixels d'une image PNG (chemin Linux ou Windows) ajustée à la boîte ;
/// les 48 dernières images servies restent en cache.
fn image_pixels(path: &str, w: usize, h: usize, background: u32) -> Option<Vec<u32>> {
    let key = (path.to_string(), w, h, background);
    let cache = IMAGE_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Some((_, pixels)) = crate::dlls::lock(cache).iter().find(|(k, _)| *k == key) {
        return Some(pixels.clone());
    }
    let file = if path.starts_with('/') {
        PathBuf::from(path)
    } else {
        crate::paths::to_linux(path)
    };
    let (width, height, source) = decode_png(&file)?;
    let output = fit_rgba(width, height, &source, w, h, background);
    let mut cache = crate::dlls::lock(cache);
    if cache.len() >= 48 {
        cache.remove(0);
    }
    cache.push((key, output.clone()));
    Some(output)
}

/// Extension Winlux : dessine une image PNG (vignette, capture d'écran)
/// ajustée dans le rectangle `x, y, w, h`, sans déformation.
pub unsafe extern "win64" fn winlux_draw_image_a(
    hdc: usize,
    path: *const u8,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    background: u32,
) -> i32 {
    if path.is_null()
        || gui::dc_window(hdc).is_none()
        || !(1..=2048).contains(&w)
        || !(1..=2048).contains(&h)
    {
        crate::process::set_last_error(87);
        return 0;
    }
    let path = crate::dlls::cstr(path);
    let Some(pixels) = image_pixels(&path, w as usize, h as usize, background) else {
        return 0;
    };
    let rect = Rect {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    gui::record(
        hdc,
        DrawCmd::Bitmap {
            rect,
            pixels,
            rop: gui::RasterOp::Copy,
        },
    ) as i32
}

/// Extension Winlux : charge l'icône PNG réelle déclarée par un fichier
/// `.desktop`, la redimensionne avec filtrage et la dessine via le chemin GDI.
pub unsafe extern "win64" fn winlux_draw_icon_a(
    hdc: usize,
    request: *const u8,
    x: i32,
    y: i32,
    size: i32,
    background: u32,
) -> i32 {
    if request.is_null() || gui::dc_window(hdc).is_none() || !(1..=512).contains(&size) {
        crate::process::set_last_error(87);
        return 0;
    }
    let request = crate::dlls::cstr(request);
    let Some(pixels) = icon_pixels(&request, size as usize, background) else {
        return 0;
    };
    let rect = Rect {
        left: x,
        top: y,
        right: x + size,
        bottom: y + size,
    };
    gui::record(
        hdc,
        DrawCmd::Bitmap {
            rect,
            pixels,
            rop: gui::RasterOp::Copy,
        },
    ) as i32
}

/// `Rectangle(hdc, left, top, right, bottom)` : cadre avec la plume et
/// intérieur avec le pinceau sélectionnés dans le DC.
pub unsafe extern "win64" fn rectangle(
    hdc: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> i32 {
    if gui::dc_window(hdc).is_none() {
        crate::process::set_last_error(1400); // ERROR_INVALID_WINDOW_HANDLE
        return 0;
    }
    // Win32 n'a que 5 paramètres : lire deux « arguments » de plus prenait
    // R9 et la pile (valeurs aléatoires) pour des handles GDI.
    let (pen, brush) = (gui::dc_pen(hdc), gui::dc_brush(hdc));
    let rect = Rect {
        left,
        top,
        right,
        bottom,
    };
    let outline = gui::object_color(pen);
    if let Some(color) = gui::object_color(brush) {
        // Sans plume (NULL_PEN), la figure fait un pixel de moins en largeur
        // et en hauteur, mais commence bien en (left, top) (documentation
        // de Rectangle). Rogner aussi le haut et la gauche laissait une
        // ligne noire au bord des bitmaps neuves (#1239, vumètres
        // d'Audacity).
        let inset = i32::from(outline.is_some());
        let inner = Rect {
            left: left + inset,
            top: top + inset,
            right: right - 1,
            bottom: bottom - 1,
        };
        if inner.width() > 0 && inner.height() > 0 {
            gui::record(hdc, DrawCmd::FillRect { rect: inner, color });
        }
    }
    if let Some(color) = outline {
        let width = gui::object_pen_width(pen);
        gui::record(hdc, DrawCmd::FrameRect { rect, color, width });
    }
    1
}

/// `Ellipse(hdc, left, top, right, bottom)` : ellipse pleine (pinceau).
pub unsafe extern "win64" fn ellipse(
    hdc: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> i32 {
    if gui::dc_window(hdc).is_none() {
        crate::process::set_last_error(1400);
        return 0;
    }
    let rect = Rect {
        left,
        top,
        right,
        bottom,
    };
    let brush = gui::dc_brush(hdc);
    if let Some(color) = gui::object_color(brush) {
        gui::record(hdc, DrawCmd::Ellipse { rect, color });
    }
    1
}

// =====================================================================
// TextOutW (manquant)
// =====================================================================

pub unsafe extern "win64" fn text_out_w(
    hdc: usize,
    x: i32,
    y: i32,
    text: *const u16,
    count: i32,
) -> i32 {
    if text.is_null() || gui::dc_window(hdc).is_none() {
        crate::process::set_last_error(87);
        return 0;
    }
    let len = if count < 0 {
        let mut p = text;
        let mut n = 0;
        while *p != 0 {
            p = p.add(1);
            n += 1;
        }
        n
    } else {
        count as usize
    };
    let chars = std::slice::from_raw_parts(text, len);
    let s = String::from_utf16_lossy(chars);
    let color = gui::dc_text_color(hdc);
    let bk = if gui::dc_bk_mode(hdc) == 1 {
        None
    } else {
        Some(gui::dc_bk_color(hdc))
    };
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    let (x, y) = super::gdi32_ext::aligned_origin(hdc, x, y, &s);
    gui::record(
        hdc,
        DrawCmd::Text {
            x,
            y,
            text: s,
            color,
            bk,
            font,
        },
    );
    1
}

// =====================================================================
// ExtTextOutA/W
// =====================================================================

pub unsafe extern "win64" fn ext_text_out_a(
    hdc: usize,
    x: i32,
    y: i32,
    _options: u32,
    _clip: *const Rect,
    text: *const u8,
    count: u32,
    _dx: *const i32,
) -> i32 {
    if count == 0 || text.is_null() {
        return 1; // Rien à dessiner, mais succès
    }
    text_out_a(hdc, x, y, text, count as i32)
}

pub unsafe extern "win64" fn ext_text_out_w(
    hdc: usize,
    x: i32,
    y: i32,
    _options: u32,
    _clip: *const Rect,
    text: *const u16,
    count: u32,
    _dx: *const i32,
) -> i32 {
    if count == 0 || text.is_null() {
        return 1;
    }
    text_out_w(hdc, x, y, text, count as i32)
}

// =====================================================================
// DrawTextA/W (fonctions complètes dans gdi32, contrairement à user32)
// =====================================================================

pub unsafe extern "win64" fn draw_text_a(
    hdc: usize,
    text: *const u8,
    count: i32,
    rect: *mut Rect,
    format: u32,
) -> i32 {
    if rect.is_null() {
        return 0;
    }
    let len = if count == -1 {
        let mut p = text;
        let mut n = 0;
        while !p.is_null() && *p != 0 {
            p = p.add(1);
            n += 1;
        }
        n
    } else {
        count as usize
    };
    let bytes = std::slice::from_raw_parts(text, len);
    let s = crate::dlls::decode_ansi(bytes);
    draw_text_gdi(hdc, &s, &mut *rect, format)
}

pub unsafe extern "win64" fn draw_text_w(
    hdc: usize,
    text: *const u16,
    count: i32,
    rect: *mut Rect,
    format: u32,
) -> i32 {
    if rect.is_null() {
        return 0;
    }
    let len = if count == -1 {
        let mut p = text;
        let mut n = 0;
        while !p.is_null() && *p != 0 {
            p = p.add(1);
            n += 1;
        }
        n
    } else {
        count as usize
    };
    let chars: Vec<u16> = std::slice::from_raw_parts(text, len).to_vec();
    let s = String::from_utf16_lossy(&chars);
    draw_text_gdi(hdc, &s, &mut *rect, format)
}

fn draw_text_gdi(hdc: usize, text: &str, rect: &mut Rect, format: u32) -> i32 {
    const DT_CALCRECT: u32 = 0x0400;
    const DT_CENTER: u32 = 0x0001;
    const DT_VCENTER: u32 = 0x0004;
    const DT_SINGLELINE: u32 = 0x0020;

    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    let (tw, th) = gui::measure_text(&font, text);

    if format & DT_CALCRECT != 0 {
        rect.right = rect.left + tw;
        rect.bottom = rect.top + th;
        return th;
    }

    let mut x = rect.left;
    let mut y = rect.top;
    if format & DT_CENTER != 0 {
        x = rect.left + (rect.width() - tw) / 2;
    }
    if format & DT_SINGLELINE != 0 && format & DT_VCENTER != 0 {
        y = rect.top + (rect.height() - th) / 2;
    }

    let color = gui::dc_text_color(hdc);
    let bk = if gui::dc_bk_mode(hdc) == 1 {
        None
    } else {
        Some(gui::dc_bk_color(hdc))
    };
    gui::record(
        hdc,
        DrawCmd::Text {
            x,
            y,
            text: text.to_string(),
            color,
            bk,
            font,
        },
    );
    th
}

// =====================================================================
// Line drawing : MoveToEx, LineTo, Polyline, Polygon
// =====================================================================

// Position courante du « crayon » par DC (approximation thread-local)
fn pen_pos() -> &'static Mutex<HashMap<usize, (i32, i32)>> {
    static P: OnceLock<Mutex<HashMap<usize, (i32, i32)>>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock_pen() -> std::sync::MutexGuard<'static, HashMap<usize, (i32, i32)>> {
    pen_pos()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub unsafe extern "win64" fn move_to_ex(hdc: usize, x: i32, y: i32, prev: *mut gui::Point) -> i32 {
    let mut map = lock_pen();
    let old = map.insert(hdc, (x, y)).unwrap_or((0, 0));
    if !prev.is_null() {
        (*prev).x = old.0;
        (*prev).y = old.1;
    }
    1
}

pub unsafe extern "win64" fn line_to(hdc: usize, x: i32, y: i32) -> i32 {
    let (x0, y0) = {
        let mut map = lock_pen();
        let pos = map.entry(hdc).or_insert((0, 0));
        let old = *pos;
        *pos = (x, y);
        old
    };
    let pen = gui::dc_pen(hdc);
    let color = gui::object_color(pen).unwrap_or(0);
    gui::record(
        hdc,
        DrawCmd::Line {
            x1: x0,
            y1: y0,
            x2: x,
            y2: y,
            color,
            width: gui::object_pen_width(pen),
        },
    );
    1
}

pub unsafe extern "win64" fn polyline(hdc: usize, points: *const gui::Point, count: i32) -> i32 {
    if points.is_null() || count < 2 {
        return 0;
    }
    let pts = std::slice::from_raw_parts(points, count as usize);
    let color = gui::object_color(gui::dc_brush(hdc)).unwrap_or(0);
    for w in pts.windows(2) {
        let rect = Rect {
            left: w[0].x.min(w[1].x),
            top: w[0].y.min(w[1].y),
            right: w[0].x.max(w[1].x) + 1,
            bottom: w[0].y.max(w[1].y) + 1,
        };
        gui::record(
            hdc,
            DrawCmd::FrameRect {
                rect,
                color,
                width: 1,
            },
        );
    }
    1
}

pub unsafe extern "win64" fn polygon(hdc: usize, points: *const gui::Point, count: i32) -> i32 {
    if points.is_null() || count < 2 {
        return 0;
    }
    // Dessine les arêtes comme un polyline fermé
    polyline(hdc, points, count);
    // Fermer le polygone
    let pts = std::slice::from_raw_parts(points, count as usize);
    let first = pts[0];
    let last = pts[count as usize - 1];
    let color = gui::object_color(gui::dc_brush(hdc)).unwrap_or(0);
    let rect = Rect {
        left: first.x.min(last.x),
        top: first.y.min(last.y),
        right: first.x.max(last.x) + 1,
        bottom: first.y.max(last.y) + 1,
    };
    gui::record(
        hdc,
        DrawCmd::FrameRect {
            rect,
            color,
            width: 1,
        },
    );
    1
}

pub unsafe extern "win64" fn polyline_to(hdc: usize, points: *const gui::Point, count: u32) -> i32 {
    let _ = (hdc, points, count);
    1
}

pub unsafe extern "win64" fn poly_bezier(hdc: usize, points: *const gui::Point, count: u32) -> i32 {
    let _ = (hdc, points, count);
    1
}

pub unsafe extern "win64" fn poly_bezier_to(
    hdc: usize,
    points: *const gui::Point,
    count: u32,
) -> i32 {
    let _ = (hdc, points, count);
    1
}

// =====================================================================
// RoundRect
// =====================================================================

/// RoundRect : `width` et `height` sont la largeur et la hauteur de l'ellipse
/// des coins (documentation de RoundRect) ; DrawCmd::RoundRect attend des
/// rayons. Sans la division, les coins étaient deux fois trop ronds et la
/// case à cocher de FileZilla devenait un disque (#866).
pub unsafe extern "win64" fn round_rect(
    hdc: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    width: i32,
    height: i32,
) -> i32 {
    if gui::dc_window(hdc).is_none() {
        crate::process::set_last_error(1400);
        return 0;
    }
    let (rx, ry) = (width.max(0) / 2, height.max(0) / 2);
    let rect = Rect {
        left,
        top,
        right,
        bottom,
    };
    // Intérieur au pinceau, contour à la plume, comme Rectangle : sous
    // NULL_BRUSH l'intérieur reste intact. Le remplir de noir masquait les
    // vignettes de Sumatra, encadrées par un RoundRect (#1379).
    if let Some(color) = gui::object_color(gui::dc_brush(hdc)) {
        gui::record(
            hdc,
            DrawCmd::RoundRect {
                rect,
                color,
                rx,
                ry,
            },
        );
    }
    let pen = gui::dc_pen(hdc);
    if let Some(color) = gui::object_color(pen) {
        let width = gui::object_pen_width(pen).max(1);
        let pts = round_rect_outline(&rect, rx, ry);
        for (a, b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            gui::record(
                hdc,
                DrawCmd::Line {
                    x1: a.0,
                    y1: a.1,
                    x2: b.0,
                    y2: b.1,
                    color,
                    width,
                },
            );
        }
    }
    1
}

/// Contour fermé d'un rectangle arrondi (bords droite et bas exclus, comme
/// Rectangle) : chaque coin est approché par quelques segments.
fn round_rect_outline(rect: &Rect, rx: i32, ry: i32) -> Vec<(i32, i32)> {
    let (l, t, r, b) = (rect.left, rect.top, rect.right - 1, rect.bottom - 1);
    let rx = rx.min((r - l) / 2).max(0);
    let ry = ry.min((b - t) / 2).max(0);
    if rx == 0 || ry == 0 {
        return vec![(l, t), (r, t), (r, b), (l, b)];
    }
    const STEPS: i32 = 6;
    let mut pts = Vec::new();
    // Coins dans le sens horaire : haut droit, bas droit, bas gauche, haut gauche.
    for (cx, cy, start) in [
        (r - rx, t + ry, -90.0f64),
        (r - rx, b - ry, 0.0),
        (l + rx, b - ry, 90.0),
        (l + rx, t + ry, 180.0),
    ] {
        for i in 0..=STEPS {
            let a = (start + 90.0 * f64::from(i) / f64::from(STEPS)).to_radians();
            pts.push((
                cx + (f64::from(rx) * a.cos()).round() as i32,
                cy + (f64::from(ry) * a.sin()).round() as i32,
            ));
        }
    }
    pts.dedup();
    pts
}

// =====================================================================
// SetPixel / GetPixel
// =====================================================================

pub unsafe extern "win64" fn set_pixel(hdc: usize, x: i32, y: i32, color: u32) -> u32 {
    let rect = Rect {
        left: x,
        top: y,
        right: x + 1,
        bottom: y + 1,
    };
    gui::record(hdc, DrawCmd::FillRect { rect, color });
    color
}

/// GetPixel : couleur lue dans la bitmap choisie dans le DC (DC mémoire,
/// DIB section) ; CLR_INVALID hors de la bitmap ou sans bitmap.
pub unsafe extern "win64" fn get_pixel(hdc: usize, x: i32, y: i32) -> u32 {
    const CLR_INVALID: u32 = 0xFFFF_FFFF;
    let (dx, dy) = gui::dc_offset(hdc);
    let (x, y) = (x + dx, y + dy);
    if x < 0 || y < 0 {
        return CLR_INVALID;
    }
    gui::bitmap_snapshot(hdc, Rect::from_size(x, y, 1, 1))
        .and_then(|s| s.pixels.first().copied())
        .map_or(CLR_INVALID, |c| c & 0x00FF_FFFF)
}

pub unsafe extern "win64" fn set_pixel_v(hdc: usize, x: i32, y: i32, color: u32) -> i32 {
    set_pixel(hdc, x, y, color);
    1
}

// =====================================================================
// Region functions
// =====================================================================

/// `CreateRectRgn` : un vrai objet GDI (table `gui::objects`), libéré par
/// `DeleteObject`. Les régions restent des rectangles (boîte englobante).
pub extern "win64" fn create_rect_rgn(left: i32, top: i32, right: i32, bottom: i32) -> usize {
    gui::create_region(Rect {
        left,
        top,
        right,
        bottom,
    })
}

pub unsafe extern "win64" fn create_rect_rgn_indirect(rect: *const Rect) -> usize {
    if rect.is_null() {
        return 0;
    }
    gui::create_region(*rect)
}

pub extern "win64" fn create_elliptic_rgn(left: i32, top: i32, right: i32, bottom: i32) -> usize {
    create_rect_rgn(left, top, right, bottom)
}

/// CreateRoundRectRgn (#1077) : comme les ellipses, les régions de Winlux sont
/// des rectangles, donc la région couvre le rectangle englobant. WPF
/// (WindowChrome) s'en sert pour les coins de ses fenêtres sans cadre.
pub extern "win64" fn create_round_rect_rgn(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    _width_ellipse: i32,
    _height_ellipse: i32,
) -> usize {
    create_rect_rgn(left, top, right, bottom)
}

/// Codes de retour des fonctions de région.
const NULLREGION: i32 = 1;
const SIMPLEREGION: i32 = 2;
const REGION_ERROR: i32 = 0;

fn region_complexity(rect: &Rect) -> i32 {
    if rect.width() <= 0 || rect.height() <= 0 {
        NULLREGION
    } else {
        SIMPLEREGION
    }
}

pub extern "win64" fn combine_rgn(dest: usize, src1: usize, src2: usize, mode: i32) -> i32 {
    // RGN_AND=1 RGN_OR=2 RGN_XOR=3 RGN_DIFF=4 RGN_COPY=5 ; les modes autres
    // que la copie sont approchés par leur boîte englobante.
    let (Some(a), Some(b)) = (gui::region_rect(src1), gui::region_rect(src2)) else {
        return REGION_ERROR;
    };
    let result = match mode {
        1 => Rect {
            left: a.left.max(b.left),
            top: a.top.max(b.top),
            right: a.right.min(b.right),
            bottom: a.bottom.min(b.bottom),
        },
        2 | 3 => Rect {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        },
        _ => a,
    };
    let result = if result.width() <= 0 || result.height() <= 0 {
        Rect::default()
    } else {
        result
    };
    if gui::set_region_rect(dest, result) {
        region_complexity(&result)
    } else {
        REGION_ERROR
    }
}

pub extern "win64" fn set_rect_rgn(
    rgn: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> i32 {
    gui::set_region_rect(
        rgn,
        Rect {
            left,
            top,
            right,
            bottom,
        },
    ) as i32
}

#[allow(dead_code)]
pub extern "win64" fn delete_rgn(rgn: usize) -> i32 {
    gui::delete_object(rgn) as i32
}

pub extern "win64" fn offset_rgn(rgn: usize, x: i32, y: i32) -> i32 {
    let Some(r) = gui::region_rect(rgn) else {
        return REGION_ERROR;
    };
    let moved = Rect {
        left: r.left.saturating_add(x),
        top: r.top.saturating_add(y),
        right: r.right.saturating_add(x),
        bottom: r.bottom.saturating_add(y),
    };
    gui::set_region_rect(rgn, moved);
    region_complexity(&moved)
}

pub unsafe extern "win64" fn get_rgn_box(rgn: usize, rect: *mut Rect) -> i32 {
    let Some(gui::GdiObjectInfo::Region(r)) = gui::object_info(rgn) else {
        return REGION_ERROR;
    };
    if !rect.is_null() {
        *rect = r;
    }
    region_complexity(&r)
}

pub extern "win64" fn pt_in_region(rgn: usize, x: i32, y: i32) -> i32 {
    match gui::region_rect(rgn) {
        Some(r) => i32::from(x >= r.left && x < r.right && y >= r.top && y < r.bottom),
        None => 0,
    }
}

pub unsafe extern "win64" fn rect_in_region(rgn: usize, rect: *const Rect) -> i32 {
    let (Some(r), false) = (gui::region_rect(rgn), rect.is_null()) else {
        return 0;
    };
    let q = *rect;
    i32::from(q.left < r.right && q.right > r.left && q.top < r.bottom && q.bottom > r.top)
}

pub extern "win64" fn equal_rgn(_rgn1: usize, _rgn2: usize) -> i32 {
    0
}

// =====================================================================
// Clipping
// =====================================================================

/// `SelectClipRgn` : la région (un rectangle chez Winlux) devient la zone de
/// découpage du DC ; `NULL` l'enlève.
pub extern "win64" fn select_clip_rgn(hdc: usize, rgn: usize) -> i32 {
    ext_select_clip_rgn(hdc, rgn, 5) // RGN_COPY
}

/// `ExtSelectClipRgn` : combine la région avec la zone actuelle.
pub extern "win64" fn ext_select_clip_rgn(hdc: usize, rgn: usize, mode: i32) -> i32 {
    const RGN_AND: i32 = 1;
    const RGN_DIFF: i32 = 4;
    const RGN_COPY: i32 = 5;
    if gui::dc_window(hdc).is_none() {
        return 0; // ERROR
    }
    if rgn == 0 {
        return if mode == RGN_COPY {
            gui::set_dc_clip(hdc, None)
        } else {
            0
        };
    }
    let Some(r) = gui::region_rect(rgn) else {
        return 0;
    };
    match mode {
        RGN_AND => gui::intersect_dc_clip(hdc, r),
        RGN_DIFF => gui::exclude_dc_clip(hdc, r),
        _ => gui::set_dc_clip(hdc, Some(vec![r])),
    }
}

pub extern "win64" fn intersect_clip_rect(
    hdc: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> i32 {
    if gui::dc_window(hdc).is_none() {
        return 0;
    }
    gui::intersect_dc_clip(
        hdc,
        gui::rect_to_device(
            hdc,
            Rect {
                left,
                top,
                right,
                bottom,
            },
        ),
    )
}

pub extern "win64" fn exclude_clip_rect(
    hdc: usize,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> i32 {
    if gui::dc_window(hdc).is_none() {
        return 0;
    }
    gui::exclude_dc_clip(
        hdc,
        gui::rect_to_device(
            hdc,
            Rect {
                left,
                top,
                right,
                bottom,
            },
        ),
    )
}

/// `GetClipBox` : la zone client de la fenêtre (l'écran pour un DC sans
/// fenêtre), réduite par la zone de découpage du DC.
pub unsafe extern "win64" fn get_clip_box(hdc: usize, rect: *mut Rect) -> i32 {
    let base = match gui::dc_window(hdc) {
        Some(hwnd) if hwnd > 1 => gui::window_client_rect(hwnd),
        _ => None,
    }
    .unwrap_or_else(|| {
        let (w, h) = gui::screen_size();
        Rect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        }
    });
    let (dx, dy) = gui::dc_offset(hdc);
    let (boxed, code) = match gui::dc_clip_box(hdc) {
        Some(c) => match gui::intersect_rects(&c, &base) {
            Some(r) => (r, 2),
            None => (Rect::default(), 1),
        },
        None if gui::dc_clip(hdc).is_some() => (Rect::default(), 1),
        None => (base, 2),
    };
    if !rect.is_null() {
        // Rendu en coordonnées logiques.
        *rect = Rect {
            left: boxed.left - dx,
            top: boxed.top - dy,
            right: boxed.right - dx,
            bottom: boxed.bottom - dy,
        };
    }
    code
}

pub extern "win64" fn get_clip_rgn(_hdc: usize, _rgn: usize) -> i32 {
    0 // Pas de clipping region
}

// =====================================================================
// DC state : SaveDC / RestoreDC
// =====================================================================

pub extern "win64" fn save_dc(hdc: usize) -> i32 {
    gui::save_dc(hdc)
}

pub extern "win64" fn restore_dc(hdc: usize, saved_dc: i32) -> i32 {
    gui::restore_dc(hdc, saved_dc) as i32
}

// =====================================================================
// Map mode / viewport / window origin
// =====================================================================

pub extern "win64" fn get_map_mode(hdc: usize) -> i32 {
    gui::dc_map_mode(hdc)
}

pub extern "win64" fn set_map_mode(hdc: usize, mode: i32) -> i32 {
    gui::set_dc_map_mode(hdc, mode)
}

/// Origine de viewport ou de fenêtre (MM_TEXT) : retenue dans le DC et
/// appliquée au dessin (#1232).
unsafe fn set_origin(hdc: usize, viewport: bool, x: i32, y: i32, prev: *mut gui::Point) -> i32 {
    let Some((px, py)) = gui::set_dc_origin(hdc, viewport, x, y) else {
        return 0;
    };
    if !prev.is_null() {
        (*prev).x = px;
        (*prev).y = py;
    }
    1
}

unsafe fn get_origin(hdc: usize, viewport: bool, pt: *mut gui::Point) -> i32 {
    if pt.is_null() || gui::dc_object_type(hdc).is_none() {
        return 0;
    }
    let (w, v) = gui::dc_origins(hdc);
    let (x, y) = if viewport { v } else { w };
    (*pt).x = x;
    (*pt).y = y;
    1
}

/// OffsetViewportOrgEx / OffsetWindowOrgEx.
pub unsafe fn offset_origin(
    hdc: usize,
    viewport: bool,
    dx: i32,
    dy: i32,
    prev: *mut gui::Point,
) -> i32 {
    let (w, v) = gui::dc_origins(hdc);
    let (x, y) = if viewport { v } else { w };
    set_origin(hdc, viewport, x + dx, y + dy, prev)
}

pub unsafe extern "win64" fn set_viewport_org_ex(
    hdc: usize,
    x: i32,
    y: i32,
    prev: *mut gui::Point,
) -> i32 {
    set_origin(hdc, true, x, y, prev)
}

pub unsafe extern "win64" fn get_viewport_org_ex(hdc: usize, pt: *mut gui::Point) -> i32 {
    get_origin(hdc, true, pt)
}

/// GetDCOrgEx : origine d'un DC en coordonnées d'écran, le coin de la zone
/// cliente pour le DC d'une fenêtre, (0, 0) pour un DC d'écran ou mémoire.
/// La LCL de Free Pascal l'importe (#583).
pub unsafe extern "win64" fn get_dc_org_ex(hdc: usize, pt: *mut gui::Point) -> i32 {
    if pt.is_null() || hdc == 0 {
        return 0;
    }
    let mut org = gui::Point { x: 0, y: 0 };
    let hwnd = gui::window_from_dc(hdc);
    if hwnd != 0 && hwnd != crate::dlls::user32::get_desktop_window() {
        crate::dlls::user32::client_to_screen(hwnd, &mut org);
    }
    *pt = org;
    1
}

pub unsafe extern "win64" fn set_window_org_ex(
    hdc: usize,
    x: i32,
    y: i32,
    prev: *mut gui::Point,
) -> i32 {
    set_origin(hdc, false, x, y, prev)
}

pub unsafe extern "win64" fn get_window_org_ex(hdc: usize, pt: *mut gui::Point) -> i32 {
    get_origin(hdc, false, pt)
}

pub unsafe extern "win64" fn set_viewport_ext_ex(
    _hdc: usize,
    _x: i32,
    _y: i32,
    prev: *mut Size,
) -> i32 {
    if !prev.is_null() {
        (*prev).cx = 1;
        (*prev).cy = 1;
    }
    1
}

pub unsafe extern "win64" fn get_viewport_ext_ex(_hdc: usize, sz: *mut Size) -> i32 {
    if !sz.is_null() {
        (*sz).cx = 1;
        (*sz).cy = 1;
    }
    1
}

pub unsafe extern "win64" fn set_window_ext_ex(
    _hdc: usize,
    _x: i32,
    _y: i32,
    prev: *mut Size,
) -> i32 {
    if !prev.is_null() {
        (*prev).cx = 1;
        (*prev).cy = 1;
    }
    1
}

pub unsafe extern "win64" fn get_window_ext_ex(_hdc: usize, sz: *mut Size) -> i32 {
    if !sz.is_null() {
        (*sz).cx = 1;
        (*sz).cy = 1;
    }
    1
}

/// MM_TEXT : seules les origines déplacent les points.
unsafe fn shift_points(hdc: usize, points: *mut gui::Point, count: i32, sign: i32) -> i32 {
    if points.is_null() || count < 0 {
        return 0;
    }
    let (dx, dy) = gui::dc_offset(hdc);
    for i in 0..count as usize {
        let p = &mut *points.add(i);
        p.x += sign * dx;
        p.y += sign * dy;
    }
    1
}

pub unsafe extern "win64" fn dp_to_lp(hdc: usize, points: *mut gui::Point, count: i32) -> i32 {
    shift_points(hdc, points, count, -1)
}

pub unsafe extern "win64" fn lp_to_dp(hdc: usize, points: *mut gui::Point, count: i32) -> i32 {
    shift_points(hdc, points, count, 1)
}

// =====================================================================
// Font : CreateFontIndirectA/W
// =====================================================================

#[repr(C)]
#[derive(Clone)]
struct LogFontFields {
    height: i32,
    width: i32,
    escapement: i32,
    orientation: i32,
    weight: i32,
    italic: u8,
    underline: u8,
    strikeout: u8,
    charset: u8,
    out_precision: u8,
    clip_precision: u8,
    quality: u8,
    pitch_and_family: u8,
    // face_name : 32 chars (A) or 32 wchars (W) follows
}

pub unsafe extern "win64" fn create_font_indirect_a(lf: *const c_void) -> usize {
    if lf.is_null() {
        return 0;
    }
    let f = &*(lf as *const LogFontFields);
    let face_ptr = (lf as *const u8).add(std::mem::size_of::<LogFontFields>());
    let mut face_bytes = Vec::new();
    for i in 0..32 {
        let b = *face_ptr.add(i);
        if b == 0 {
            break;
        }
        face_bytes.push(b);
    }
    let face = crate::dlls::decode_ansi(&face_bytes);
    let spec = FontSpec {
        height: f.height.abs(),
        width: f.width,
        weight: f.weight,
        italic: f.italic != 0,
        underline: f.underline != 0,
        strikeout: f.strikeout != 0,
        face,
    };
    gui::create_font(spec)
}

pub unsafe extern "win64" fn create_font_indirect_w(lf: *const c_void) -> usize {
    if lf.is_null() {
        return 0;
    }
    let f = &*(lf as *const LogFontFields);
    let face_ptr = (lf as *const u8).add(std::mem::size_of::<LogFontFields>()) as *const u16;
    let mut face_chars = Vec::new();
    for i in 0..32 {
        let c = *face_ptr.add(i);
        if c == 0 {
            break;
        }
        face_chars.push(c);
    }
    let face = String::from_utf16_lossy(&face_chars);
    let spec = FontSpec {
        height: f.height.abs(),
        width: f.width,
        weight: f.weight,
        italic: f.italic != 0,
        underline: f.underline != 0,
        strikeout: f.strikeout != 0,
        face,
    };
    gui::create_font(spec)
}

// =====================================================================
// GetTextMetrics A/W
// =====================================================================

/// TEXTMETRICA minimal (56 bytes en Win32, 60 en Win64 — on écrit les champs
/// utiles aux offsets corrects).
#[repr(C)]
struct TextMetric {
    height: i32,
    ascent: i32,
    descent: i32,
    internal_leading: i32,
    external_leading: i32,
    ave_char_width: i32,
    max_char_width: i32,
    weight: i32,
    overhang: i32,
    digitized_aspect_x: i32,
    digitized_aspect_y: i32,
    first_char: u8,
    last_char: u8,
    default_char: u8,
    break_char: u8,
    italic: u8,
    underlined: u8,
    struck_out: u8,
    pitch_and_family: u8,
    charset: u8,
    _pad: [u8; 3],
}

pub unsafe extern "win64" fn get_text_metrics_a(hdc: usize, tm: *mut c_void) -> i32 {
    if tm.is_null() {
        return 0;
    }
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    let h = if font.height > 0 { font.height } else { 13 };
    let out = &mut *(tm as *mut TextMetric);
    out.height = h;
    out.ascent = (h * 80) / 100;
    out.descent = h - out.ascent;
    out.internal_leading = 0;
    out.external_leading = 0;
    out.ave_char_width = (h * 45) / 100;
    out.max_char_width = h;
    out.weight = font.weight;
    out.overhang = 0;
    out.digitized_aspect_x = 96;
    out.digitized_aspect_y = 96;
    out.first_char = 0x20;
    out.last_char = 0xFF;
    out.default_char = b'?';
    out.break_char = b' ';
    out.italic = font.italic as u8;
    out.underlined = font.underline as u8;
    out.struck_out = font.strikeout as u8;
    out.pitch_and_family = 0x22; // VARIABLE_PITCH | FF_SWISS
    out.charset = 0; // ANSI_CHARSET
    1
}

pub unsafe extern "win64" fn get_text_metrics_w(hdc: usize, tm: *mut c_void) -> i32 {
    // La structure TEXTMETRICW a les mêmes champs avant les chars, qui passent de
    // u8 à u16 — mais en pratique les offsets sont proches. On réutilise la version A.
    get_text_metrics_a(hdc, tm)
}

// =====================================================================
// GetTextFaceA/W
// =====================================================================

pub unsafe extern "win64" fn get_text_face_a(hdc: usize, count: i32, buf: *mut u8) -> i32 {
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    if buf.is_null() {
        return font.face.len() as i32 + 1;
    }
    crate::dlls::put_text_a(&font.face, buf, count.max(0) as u32) as i32
}

pub unsafe extern "win64" fn get_text_face_w(hdc: usize, count: i32, buf: *mut u16) -> i32 {
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    if buf.is_null() {
        return font.face.len() as i32 + 1;
    }
    crate::dlls::put_text_w(&font.face, buf, count.max(0) as u32) as i32
}

// =====================================================================
// Bitmap : GetDIBits, SetDIBitsToDevice, StretchDIBits, GetBitmapBits
// =====================================================================

pub unsafe extern "win64" fn get_dib_its(
    _hdc: usize,
    _bmp: usize,
    _start: u32,
    _lines: u32,
    _bits: *mut c_void,
    _info: *mut c_void,
    _usage: u32,
) -> i32 {
    0 // Stub
}

pub unsafe extern "win64" fn set_dib_its_to_device(
    _hdc: usize,
    _x: i32,
    _y: i32,
    _w: u32,
    _h: u32,
    _src_x: i32,
    _src_y: i32,
    _start: u32,
    _lines: u32,
    _bits: *const c_void,
    _info: *const c_void,
    _usage: u32,
) -> i32 {
    0
}

pub unsafe extern "win64" fn stretch_dib_its(
    _hdc: usize,
    _xd: i32,
    _yd: i32,
    _wd: i32,
    _hd: i32,
    _xs: i32,
    _ys: i32,
    _ws: i32,
    _hs: i32,
    _bits: *const c_void,
    _info: *const c_void,
    _usage: u32,
    _rop: u32,
) -> i32 {
    0
}

pub unsafe extern "win64" fn get_bitmap_bits(_bmp: usize, _count: i32, _bits: *mut c_void) -> i32 {
    0
}

pub unsafe extern "win64" fn set_bitmap_bits(
    _bmp: usize,
    _count: u32,
    _bits: *const c_void,
) -> i32 {
    0
}

// =====================================================================
// Misc GDI
// =====================================================================

pub extern "win64" fn get_current_object(hdc: usize, obj_type: u32) -> usize {
    match obj_type {
        1 => gui::dc_bitmap(hdc), // OBJ_PEN → bitmap (approx)
        2 => gui::dc_brush(hdc),  // OBJ_BRUSH
        6 => gui::dc_font(hdc),   // OBJ_FONT
        7 => match gui::dc_bitmap(hdc) {
            0 if gui::dc_window(hdc) == Some(0) => gui::DEFAULT_BITMAP,
            b => b,
        }, // OBJ_BITMAP
        _ => 0,
    }
}

pub extern "win64" fn get_object_type(obj: usize) -> u32 {
    if let Some(info) = gui::object_info(obj) {
        match info {
            gui::GdiObjectInfo::Brush { .. } => 2,
            gui::GdiObjectInfo::Pen { .. } => 1,
            gui::GdiObjectInfo::Font { .. } => 6,
            gui::GdiObjectInfo::Bitmap { .. } => 7,
            gui::GdiObjectInfo::Region(_) => 8, // OBJ_REGION
        }
    } else {
        gui::dc_object_type(obj).unwrap_or(0)
    }
}

#[allow(dead_code)]
pub extern "win64" fn get_stock_brush(index: i32) -> usize {
    get_stock_object(index)
}

pub extern "win64" fn get_text_color(hdc: usize) -> u32 {
    gui::dc_text_color(hdc)
}

pub extern "win64" fn get_bk_color(hdc: usize) -> u32 {
    gui::dc_bk_color(hdc)
}

pub extern "win64" fn get_bk_mode(hdc: usize) -> i32 {
    gui::dc_bk_mode(hdc) as i32
}

pub extern "win64" fn set_rop2(_hdc: usize, _mode: i32) -> i32 {
    13 // R2_COPYPEN
}

pub extern "win64" fn get_rop2(_hdc: usize) -> i32 {
    13
}

/// `HALFTONE` : la loupe et les agrandissements demandent un rendu lissé.
const HALFTONE: i32 = 4;

/// Mémorise le mode par DC ; HALFTONE active l'interpolation bilinéaire
/// des `StretchBlt` entre fenêtres.
pub extern "win64" fn set_stretch_blt_mode(hdc: usize, mode: i32) -> i32 {
    if !(1..=HALFTONE).contains(&mode) {
        crate::process::set_last_error(87);
        return 0;
    }
    gui::set_dc_stretch_mode(hdc, mode)
}

pub extern "win64" fn get_stretch_blt_mode(hdc: usize) -> i32 {
    gui::dc_stretch_mode(hdc)
}

pub extern "win64" fn set_poly_fill_mode(_hdc: usize, _mode: i32) -> i32 {
    1 // ancien mode
}

pub extern "win64" fn get_poly_fill_mode(_hdc: usize) -> i32 {
    1 // ALTERNATE
}

pub extern "win64" fn set_text_align(_hdc: usize, _mode: u32) -> u32 {
    0
}

pub extern "win64" fn get_text_align(_hdc: usize) -> u32 {
    0 // TA_LEFT | TA_TOP
}

pub unsafe extern "win64" fn get_text_character_extra(_hdc: usize) -> i32 {
    0
}

pub unsafe extern "win64" fn set_text_character_extra(_hdc: usize, _extra: i32) -> i32 {
    0
}

#[allow(dead_code)]
pub extern "win64" fn create_compatible_dc_from(dc: usize) -> usize {
    create_compatible_dc(dc)
}

/// `CreateDC`/`CreateIC` : DC imprimante quand le pilote ou le périphérique
/// désigne une imprimante (`WINSPOOL`, nom d'imprimante), sinon DC sans fenêtre.
/// « DISPLAY » ou un écran nommé « \\.\DISPLAYn » (SDL3 ouvre ainsi le DC
/// de chaque écran) : un DC d'écran, pas une imprimante.
fn is_display_name(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    up == "DISPLAY"
        || up
            .strip_prefix("\\\\.\\DISPLAY")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

unsafe fn create_dc_common(
    driver: *const c_void,
    device: *const c_void,
    init: *const c_void,
    wide: bool,
    info_only: bool,
) -> usize {
    let read = |p: *const c_void| {
        if p.is_null() {
            None
        } else if wide {
            Some(crate::dlls::wstr(p as *const u16))
        } else {
            Some(crate::dlls::cstr(p as *const u8))
        }
    };
    let (driver, device) = (read(driver), read(device));
    let printing = driver.as_deref().is_some_and(|d| !is_display_name(d))
        || device
            .as_deref()
            .is_some_and(|d| !d.is_empty() && !is_display_name(d));
    if printing {
        if let Some(dc) = crate::dlls::winspool::create_printer_dc(
            driver,
            device,
            init as *const u8,
            wide,
            info_only,
        ) {
            return dc;
        }
        crate::process::set_last_error(1801); // ERROR_INVALID_PRINTER_NAME
        return 0;
    }
    gui::create_dc(0) // DC sans fenêtre
}

pub unsafe extern "win64" fn create_dc_a(
    driver: *const u8,
    device: *const u8,
    _output: *const u8,
    init: *const c_void,
) -> usize {
    create_dc_common(driver.cast(), device.cast(), init, false, false)
}

pub unsafe extern "win64" fn create_dc_w(
    driver: *const u16,
    device: *const u16,
    _output: *const u16,
    init: *const c_void,
) -> usize {
    create_dc_common(driver.cast(), device.cast(), init, true, false)
}

pub unsafe extern "win64" fn create_ic_a(
    driver: *const u8,
    device: *const u8,
    _output: *const u8,
    init: *const c_void,
) -> usize {
    create_dc_common(driver.cast(), device.cast(), init, false, true)
}

pub unsafe extern "win64" fn create_ic_w(
    driver: *const u16,
    device: *const u16,
    _output: *const u16,
    init: *const c_void,
) -> usize {
    create_dc_common(driver.cast(), device.cast(), init, true, true)
}

pub unsafe extern "win64" fn get_current_position_ex(hdc: usize, pt: *mut gui::Point) -> i32 {
    if pt.is_null() {
        return 0;
    }
    let map = lock_pen();
    let (x, y) = map.get(&hdc).copied().unwrap_or((0, 0));
    (*pt).x = x;
    (*pt).y = y;
    1
}

pub extern "win64" fn set_brush_org_ex(
    _hdc: usize,
    _x: i32,
    _y: i32,
    _prev: *mut gui::Point,
) -> i32 {
    1
}

pub extern "win64" fn get_nearest_color(_hdc: usize, color: u32) -> u32 {
    color
}

pub extern "win64" fn realize_palette(_hdc: usize) -> u32 {
    0
}

pub extern "win64" fn select_palette(_hdc: usize, _pal: usize, _force: i32) -> usize {
    0
}

pub extern "win64" fn create_palette(_pal: *const c_void) -> usize {
    0
}

pub unsafe extern "win64" fn get_char_width_32a(
    hdc: usize,
    first: u32,
    last: u32,
    widths: *mut i32,
) -> i32 {
    if widths.is_null() || first > last {
        return 0;
    }
    let font = gui::font_spec(gui::dc_font(hdc)).unwrap_or_default();
    let avg_w = if font.height > 0 {
        (font.height * 45) / 100
    } else {
        7
    };
    for i in 0..=(last - first) {
        *widths.add(i as usize) = avg_w;
    }
    1
}

pub unsafe extern "win64" fn get_char_width_32w(
    hdc: usize,
    first: u32,
    last: u32,
    widths: *mut i32,
) -> i32 {
    get_char_width_32a(hdc, first, last, widths)
}

pub unsafe extern "win64" fn get_char_abc_widths_a(
    hdc: usize,
    first: u32,
    last: u32,
    abc: *mut c_void,
) -> i32 {
    let _ = (hdc, first, last, abc);
    0
}

pub unsafe extern "win64" fn get_char_abc_widths_w(
    hdc: usize,
    first: u32,
    last: u32,
    abc: *mut c_void,
) -> i32 {
    let _ = (hdc, first, last, abc);
    0
}

pub extern "win64" fn gdi_flush() -> i32 {
    gui::flush_all_paint_over();
    1
}

pub extern "win64" fn gdi_set_batch_limit(_limit: u32) -> u32 {
    1
}

pub extern "win64" fn gdi_get_batch_limit() -> u32 {
    1
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        // --- Objects ---
        "GetStockObject"=>fn get_stock_object,
        "CreateSolidBrush"=>fn create_solid_brush,
        "CreatePen"=>fn create_pen,
        "CreateFontA"=>fn create_font_a, "CreateFontW"=>fn create_font_w,
        "CreateFontIndirectA"=>fn create_font_indirect_a,
        "CreateFontIndirectW"=>fn create_font_indirect_w,
        "GetObjectA"=>fn get_object_a, "GetObjectW"=>fn get_object_w,
        "GetObjectType"=>fn get_object_type,
        "GetCurrentObject"=>fn get_current_object,
        "SelectObject"=>fn select_object,
        "DeleteObject"=>fn delete_object,
        // --- DC colors ---
        "SetTextColor"=>fn set_text_color, "GetTextColor"=>fn get_text_color,
        "SetBkColor"=>fn set_bk_color, "GetBkColor"=>fn get_bk_color,
        "SetBkMode"=>fn set_bk_mode, "GetBkMode"=>fn get_bk_mode,
        // --- Text output ---
        "TextOutA"=>fn text_out_a, "TextOutW"=>fn text_out_w,
        "ExtTextOutA"=>fn ext_text_out_a, "ExtTextOutW"=>fn ext_text_out_w,
        "DrawTextA"=>fn draw_text_a, "DrawTextW"=>fn draw_text_w,
        "GetTextExtentPoint32A"=>fn get_text_extent_point32_a,
        "GetTextExtentPoint32W"=>fn get_text_extent_point32_w,
        "GetTextExtentPointA"=>fn get_text_extent_point32_a,
        "GetTextExtentPointW"=>fn get_text_extent_point32_w,
        "SetTextAlign"=>fn set_text_align, "GetTextAlign"=>fn get_text_align,
        "SetTextCharacterExtra"=>fn set_text_character_extra,
        "GetTextCharacterExtra"=>fn get_text_character_extra,
        // --- Text metrics ---
        "GetTextMetricsA"=>fn get_text_metrics_a, "GetTextMetricsW"=>fn get_text_metrics_w,
        "GetTextFaceA"=>fn get_text_face_a, "GetTextFaceW"=>fn get_text_face_w,
        "GetCharWidth32A"=>fn get_char_width_32a, "GetCharWidth32W"=>fn get_char_width_32w,
        "GetCharABCWidthsA"=>fn get_char_abc_widths_a, "GetCharABCWidthsW"=>fn get_char_abc_widths_w,
        // --- Font enum ---
        // --- Raster ops ---
        "PatBlt"=>fn pat_blt,
        "BitBlt"=>fn bit_blt, "StretchBlt"=>fn stretch_blt,
        "SetROP2"=>fn set_rop2, "GetROP2"=>fn get_rop2,
        "SetStretchBltMode"=>fn set_stretch_blt_mode, "GetStretchBltMode"=>fn get_stretch_blt_mode,
        // --- Drawing primitives ---
        "Rectangle"=>fn rectangle, "Ellipse"=>fn ellipse, "RoundRect"=>fn round_rect,
        "MoveToEx"=>fn move_to_ex, "LineTo"=>fn line_to,
        "Polyline"=>fn polyline, "Polygon"=>fn polygon,
        "PolylineTo"=>fn polyline_to,
        "PolyBezier"=>fn poly_bezier, "PolyBezierTo"=>fn poly_bezier_to,
        "SetPixel"=>fn set_pixel, "GetPixel"=>fn get_pixel, "SetPixelV"=>fn set_pixel_v,
        "GetCurrentPositionEx"=>fn get_current_position_ex,
        "SetPolyFillMode"=>fn set_poly_fill_mode, "GetPolyFillMode"=>fn get_poly_fill_mode,
        // --- DC management ---
        "CreateCompatibleDC"=>fn create_compatible_dc,
        "CreateCompatibleBitmap"=>fn create_compatible_bitmap,
        "CreateDIBSection"=>fn create_dib_section,
        "CreateDCA"=>fn create_dc_a, "CreateDCW"=>fn create_dc_w,
        "CreateICA"=>fn create_ic_a, "CreateICW"=>fn create_ic_w,
        "DeleteDC"=>fn delete_dc,
        "GetDeviceCaps"=>fn get_device_caps,
        "SaveDC"=>fn save_dc, "RestoreDC"=>fn restore_dc,
        // --- Map mode ---
        "GetMapMode"=>fn get_map_mode, "SetMapMode"=>fn set_map_mode,
        "SetViewportOrgEx"=>fn set_viewport_org_ex, "GetViewportOrgEx"=>fn get_viewport_org_ex,
        "GetDCOrgEx"=>fn get_dc_org_ex,
        "SetWindowOrgEx"=>fn set_window_org_ex, "GetWindowOrgEx"=>fn get_window_org_ex,
        "SetViewportExtEx"=>fn set_viewport_ext_ex, "GetViewportExtEx"=>fn get_viewport_ext_ex,
        "SetWindowExtEx"=>fn set_window_ext_ex, "GetWindowExtEx"=>fn get_window_ext_ex,
        "DPtoLP"=>fn dp_to_lp, "LPtoDP"=>fn lp_to_dp,
        // --- Clipping ---
        "SelectClipRgn"=>fn select_clip_rgn, "ExtSelectClipRgn"=>fn ext_select_clip_rgn,
        "IntersectClipRect"=>fn intersect_clip_rect, "ExcludeClipRect"=>fn exclude_clip_rect,
        "GetClipBox"=>fn get_clip_box, "GetClipRgn"=>fn get_clip_rgn,
        // --- Regions ---
        "CreateRectRgn"=>fn create_rect_rgn, "CreateRectRgnIndirect"=>fn create_rect_rgn_indirect,
        "CreateEllipticRgn"=>fn create_elliptic_rgn,
        "CreateRoundRectRgn"=>fn create_round_rect_rgn,
        "CombineRgn"=>fn combine_rgn, "SetRectRgn"=>fn set_rect_rgn,
        "OffsetRgn"=>fn offset_rgn, "GetRgnBox"=>fn get_rgn_box,
        "PtInRegion"=>fn pt_in_region, "RectInRegion"=>fn rect_in_region,
        "EqualRgn"=>fn equal_rgn,
        // --- Bitmap ---
        "GetDIBits"=>fn get_dib_its, "SetDIBitsToDevice"=>fn set_dib_its_to_device,
        "StretchDIBits"=>fn stretch_dib_its,
        "GetBitmapBits"=>fn get_bitmap_bits, "SetBitmapBits"=>fn set_bitmap_bits,
        // --- Misc ---
        "SetBrushOrgEx"=>fn set_brush_org_ex,
        "GetNearestColor"=>fn get_nearest_color,
        "RealizePalette"=>fn realize_palette,
        "SelectPalette"=>fn select_palette,
        "CreatePalette"=>fn create_palette,
        "GdiFlush"=>fn gdi_flush,
        "GdiSetBatchLimit"=>fn gdi_set_batch_limit, "GdiGetBatchLimit"=>fn gdi_get_batch_limit,
        // --- Custom ---
        "WinluxDrawIconA"=>fn winlux_draw_icon_a, "WinluxDrawImageA"=>fn winlux_draw_image_a,
    }
}

#[cfg(test)]
mod display_name_tests {
    #[test]
    fn screen_device_names_are_not_printers() {
        assert!(super::is_display_name("DISPLAY"));
        assert!(super::is_display_name("\\\\.\\DISPLAY1"));
        assert!(super::is_display_name("\\\\.\\display12"));
        assert!(!super::is_display_name("\\\\.\\DISPLAY"));
        assert!(!super::is_display_name("Microsoft Print to PDF"));
    }
}

#[cfg(test)]
mod object_type_tests {
    /// GetObjectType d'un HDC : OBJ_MEMDC pour un DC mémoire, OBJ_DC pour
    /// celui d'une fenêtre. System.Drawing (WinForms) refuse un type 0 (#666).
    #[test]
    fn type_d_un_dc() {
        let mem = super::create_compatible_dc(0);
        assert_eq!(super::get_object_type(mem), 10);
        let win = crate::dlls::gui::create_dc(0x4242);
        assert_eq!(super::get_object_type(win), 3);
        crate::dlls::gui::free_dc(win);
        crate::dlls::gui::free_dc(mem);
        assert_eq!(super::get_object_type(win), 0);
    }
}

#[cfg(test)]
mod round_rect_region_tests {
    use super::*;

    /// #1077 : la région à coins arrondis couvre son rectangle englobant.
    #[test]
    fn region_a_coins_arrondis() {
        let rgn = create_round_rect_rgn(0, 0, 300, 200, 16, 16);
        assert_ne!(rgn, 0);
        let mut r = Rect::default();
        unsafe {
            assert_ne!(get_rgn_box(rgn, &mut r), REGION_ERROR);
        }
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 300, 200));
    }
}

#[cfg(test)]
mod foreign_window_tests {
    use super::*;

    /// #583 : GetDCOrgEx existe ; un DC mémoire a son origine en (0, 0).
    #[test]
    fn origine_d_un_dc_memoire() {
        assert!(exports().contains_key("GetDCOrgEx"));
        let hdc = create_compatible_dc(0);
        let mut pt = gui::Point { x: 7, y: 7 };
        assert_eq!(unsafe { get_dc_org_ex(hdc, &mut pt) }, 1);
        assert_eq!((pt.x, pt.y), (0, 0));
        assert_eq!(unsafe { get_dc_org_ex(0, &mut pt) }, 0);
    }
    use crate::dlls::gui_shared::{self, Foreign};

    /// #1345 : le processus GPU de Chromium peint les surgissants du
    /// navigateur par GetDC sur leur HWND, puis BitBlt depuis une DIB.
    /// Winlux refusait le DC (erreur 1400) et rien ne s'affichait.
    #[test]
    fn dessin_gdi_sur_la_fenetre_d_un_autre_processus() {
        let hwnd = gui::alloc_hwnd();
        // Le processus parent du test joue le navigateur : il est vivant.
        let other = unsafe { libc::getppid() } as u32;
        let xid = 0x1c0_0042;
        if !gui_shared::publish_for_test(
            hwnd,
            Foreign {
                pid: other,
                tid: 7,
                xid,
                ..Default::default()
            },
        ) {
            eprintln!("annuaire des fenêtres indisponible : test sauté");
            return;
        }
        gui::FOREIGN_PAINTS.with(|p| p.borrow_mut().clear());
        let dc = crate::dlls::user32::get_dc(hwnd);
        assert_ne!(dc, 0, "GetDC sur une fenêtre étrangère");

        let mem = create_compatible_dc(0);
        let bitmap = create_compatible_bitmap(mem, 4, 3);
        select_object(mem, bitmap);
        assert_eq!(bit_blt(dc, 10, 20, 4, 3, mem, 0, 0, 0x00CC_0020), 1);
        let painted = gui::FOREIGN_PAINTS.with(|p| p.borrow().clone());
        assert_eq!(painted.len(), 1);
        let (to, rect, count) = painted[0];
        assert_eq!(to, xid);
        assert_eq!(
            (rect.left, rect.top, rect.right, rect.bottom),
            (10, 20, 14, 23)
        );
        assert_eq!(count, 12);

        // Une fenêtre inconnue reste refusée.
        assert_eq!(crate::dlls::user32::get_dc(0x7ffe_fff0), 0);

        unsafe { crate::dlls::user32::release_dc(hwnd, dc) };
        delete_dc(mem);
        delete_object(bitmap);
        gui_shared::withdraw_for_test(hwnd, other);
    }

    /// #1609 : le journal Direct2D décrit le DC où une image est présentée.
    #[test]
    fn journal_d2d_decrit_un_dc_memoire() {
        let mem = create_compatible_dc(0);
        let bitmap = create_compatible_bitmap(mem, 5, 2);
        select_object(mem, bitmap);
        let d = gui::describe_dc(mem);
        assert!(d.starts_with("fenêtre 0x0 bitmap "), "{d}");
        assert!(d.contains("(5x2 dib false)"), "{d}");
        assert!(gui::describe_dc(0x7ffe_fff4).ends_with("inconnu"));
        delete_dc(mem);
        delete_object(bitmap);
    }

    /// #1357 : un surgissant d'un autre processus peint depuis une DIB
    /// 32 bits à alpha reçoit une forme X qui découpe la marge transparente.
    #[test]
    fn surgissant_etranger_decoupe_selon_l_alpha() {
        let hwnd = gui::alloc_hwnd();
        let other = unsafe { libc::getppid() } as u32;
        let xid = 0x1c0_0077;
        if !gui_shared::publish_for_test(
            hwnd,
            Foreign {
                pid: other,
                tid: 7,
                xid,
                style: 0x8400_0000, // WS_POPUP | WS_CLIPSIBLINGS
                ex_style: 0,
                ..Default::default()
            },
        ) {
            return;
        }
        FOREIGN_SHAPES.with(|v| v.borrow_mut().clear());
        unsafe {
            let info = BitmapInfoHeader {
                size: 40,
                width: 4,
                height: -2, // de haut en bas
                planes: 1,
                bit_count: 32,
                compression: 0,
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let dib = create_dib_section(0, &info, 0, &mut bits, 0, 0);
            assert_ne!(dib, 0);
            // Colonne de gauche transparente (marge), le reste opaque.
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, 8);
            for (i, p) in px.iter_mut().enumerate() {
                *p = if i % 4 == 0 { 0 } else { 0xFF20_4060 };
            }
            let mem = create_compatible_dc(0);
            select_object(mem, dib);
            let dc = crate::dlls::user32::get_dc(hwnd);
            assert_eq!(bit_blt(dc, 0, 0, 4, 2, mem, 0, 0, 0x00CC_0020), 1);
            let shapes = FOREIGN_SHAPES.with(|v| v.borrow().clone());
            assert_eq!(shapes.len(), 1);
            let (to, rects) = &shapes[0];
            assert_eq!(*to, xid);
            let rects = rects.as_ref().expect("forme partielle");
            assert!(rects.iter().all(|r| r.left >= 1 && r.right <= 4));
            // Même image : la forme n'est pas renvoyée.
            assert_eq!(bit_blt(dc, 0, 0, 4, 2, mem, 0, 0, 0x00CC_0020), 1);
            assert_eq!(FOREIGN_SHAPES.with(|v| v.borrow().len()), 1);
            crate::dlls::user32::release_dc(hwnd, dc);
            delete_dc(mem);
            delete_object(dib);
        }
        gui_shared::withdraw_for_test(hwnd, other);
    }
}
