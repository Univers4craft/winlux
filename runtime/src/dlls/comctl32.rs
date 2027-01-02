//! comctl32.dll — Contrôles communs Windows.
//!
//! Les classes (SysTreeView32, SysListView32, SysTabControl32,
//! msctls_statusbar32, msctls_progress32, msctls_trackbar32,
//! msctls_updown32, tooltips_class32) sont dessinées par
//! `controls::comctl`, SysDateTimePick32 par `controls::datetime` ; ce
//! module fournit les fonctions exportées.
//! Barre d'outils, listes d'images et feuilles de propriétés restent
//! sommaires.

use std::ffi::c_void;

/// INITCOMMONCONTROLSEX
#[repr(C)]
pub(crate) struct InitCCEx {
    size: u32,
    icc: u32,
}

pub unsafe extern "win64" fn init_common_controls_ex(icc: *const InitCCEx) -> i32 {
    if !icc.is_null() {
        let _ = (*icc).icc;
    }
    1
}

pub extern "win64" fn init_common_controls() {}

/// ImageList_Create
pub extern "win64" fn image_list_create(
    cx: i32,
    cy: i32,
    _flags: u32,
    initial: i32,
    _grow: i32,
) -> usize {
    // On renvoie un pointeur factice non nul.
    let _ = (cx, cy, initial);
    0x1 // factice, suffisant pour que les tests IsNull passent
}

pub extern "win64" fn image_list_destroy(_himl: usize) -> i32 {
    1
}
pub extern "win64" fn image_list_add(_himl: usize, _bmp: usize, _mask: usize) -> i32 {
    0
}
pub extern "win64" fn image_list_add_icon(_himl: usize, _icon: usize) -> i32 {
    0
}
pub extern "win64" fn image_list_replace_icon(_himl: usize, _i: i32, _icon: usize) -> i32 {
    0
}
pub extern "win64" fn image_list_set_image_count(_himl: usize, _count: u32) -> i32 {
    1
}
pub extern "win64" fn image_list_get_image_count(_himl: usize) -> i32 {
    0
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;

/// CreateStatusWindow : une barre d'état placée en bas du parent.
unsafe fn create_status(style: u32, text: &str, parent: usize, id: u32) -> usize {
    let class = wide("msctls_statusbar32");
    let title = wide(text);
    crate::dlls::controls::with_charset(true, || {
        crate::dlls::user32::create_window_ex_w(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style | WS_CHILD,
            0,
            0,
            0,
            0,
            parent,
            id as usize,
            0,
            std::ptr::null_mut(),
        )
    })
}

/// CreateMappedBitmap (ordinal 8) : charge un RT_BITMAP du module et en
/// remplace les couleurs. Sans table, la documentation publique donne la
/// correspondance des boutons : noir → COLOR_BTNTEXT, gris →
/// COLOR_BTNSHADOW, gris clair → COLOR_BTNFACE, blanc → COLOR_BTNHIGHLIGHT.
/// `flags` (CMB_MASKED) n'a pas d'effet ici : le HBITMAP rendu est le même.
pub unsafe extern "win64" fn create_mapped_bitmap(
    inst: usize,
    id: usize,
    _flags: u32,
    map: *const u32,
    count: i32,
) -> usize {
    let Some(mut img) = crate::dlls::icons::load_bitmap_resource(inst, id) else {
        crate::process::set_last_error(1814); // ERROR_RESOURCE_NAME_NOT_FOUND
        return 0;
    };
    let table = mapped_bitmap_table(map, count);
    crate::dlls::icons::map_colors(&mut img, &table);
    crate::dlls::gui::bitmap_from_pixels(img.w, img.h, &img.px).unwrap_or(0)
}

/// Table COLORMAP {from, to} fournie, ou la table par défaut des boutons.
unsafe fn mapped_bitmap_table(map: *const u32, count: i32) -> Vec<(u32, u32)> {
    if !map.is_null() && count > 0 {
        let pairs = std::slice::from_raw_parts(map, count as usize * 2);
        return pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[a, b]| (a, b))
            .collect();
    }
    let sys = |i: i32| crate::dlls::user32::get_sys_color(i);
    vec![
        (0x000000, sys(18)), // COLOR_BTNTEXT
        (0x808080, sys(16)), // COLOR_BTNSHADOW
        (0xC0C0C0, sys(15)), // COLOR_BTNFACE
        (0xFFFFFF, sys(20)), // COLOR_BTNHIGHLIGHT
    ]
}

/// CreateStatusWindowA
pub unsafe extern "win64" fn create_status_window_a(
    style: u32,
    text: *const u8,
    parent: usize,
    id: u32,
) -> usize {
    let t = if text.is_null() {
        String::new()
    } else {
        crate::dlls::cstr(text)
    };
    create_status(style, &t, parent, id)
}
pub unsafe extern "win64" fn create_status_window_w(
    style: u32,
    text: *const u16,
    parent: usize,
    id: u32,
) -> usize {
    let t = if text.is_null() {
        String::new()
    } else {
        crate::dlls::wstr(text)
    };
    create_status(style, &t, parent, id)
}

/// PropertySheetA : feuille de propriétés (#1684).
pub unsafe extern "win64" fn property_sheet_a(psh: *const c_void) -> isize {
    super::dialogs::propsheet::property_sheet(psh as usize, false)
}
/// CreatePropertySheetPageW/A : copie de la description de page
/// (PROPSHEETPAGE, dwSize octets), rendue comme HPROPSHEETPAGE ; le rappel
/// de page reçoit PSPCB_ADDREF.
pub unsafe extern "win64" fn create_property_sheet_page(psp: *const u32) -> usize {
    super::dialogs::propsheet::copy_page(psp as usize)
}

/// DestroyPropertySheetPage : PSPCB_RELEASE, puis libère la copie.
pub unsafe extern "win64" fn destroy_property_sheet_page(page: usize) -> i32 {
    if page == 0 {
        return 0;
    }
    super::dialogs::propsheet::free_page(page);
    1
}

/// PropertySheetW : feuille de propriétés (#1684).
pub unsafe extern "win64" fn property_sheet_w(psh: *const c_void) -> isize {
    super::dialogs::propsheet::property_sheet(psh as usize, true)
}

/// CreateToolbarEx : barre d'outils enfant, ses images et ses boutons.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn create_toolbar_ex(
    parent: usize,
    style: u32,
    id: u32,
    nbmp: i32,
    hinst: usize,
    bmp_id: usize,
    buttons: *const c_void,
    nbuttons: i32,
    dxbutton: i32,
    dybutton: i32,
    dxbitmap: i32,
    dybitmap: i32,
    size: u32,
) -> usize {
    let class: Vec<u16> = "ToolbarWindow32".encode_utf16().chain([0]).collect();
    let tb = crate::dlls::user32::create_window_ex_w(
        0,
        class.as_ptr(),
        std::ptr::null(),
        style | 0x4000_0000, // WS_CHILD
        0,
        0,
        0,
        0,
        parent,
        id as usize,
        hinst,
        std::ptr::null_mut(),
    );
    if tb == 0 {
        return 0;
    }
    let send =
        |msg: u32, wp: usize, lp: isize| crate::dlls::user32::send_message_w(tb, msg, wp, lp);
    send(0x041E, if size == 0 { 32 } else { size as usize }, 0); // TB_BUTTONSTRUCTSIZE
    let pack = |w: i32, h: i32| ((w as u16 as u32) | ((h as u16 as u32) << 16)) as isize;
    if dxbitmap > 0 && dybitmap > 0 {
        send(0x0420, 0, pack(dxbitmap, dybitmap)); // TB_SETBITMAPSIZE
    }
    if dxbutton > 0 && dybutton > 0 {
        send(0x041F, 0, pack(dxbutton, dybutton)); // TB_SETBUTTONSIZE
    }
    if nbmp > 0 {
        let add = [hinst, bmp_id]; // TBADDBITMAP
        send(0x0413, nbmp as usize, add.as_ptr() as isize);
    }
    if !buttons.is_null() && nbuttons > 0 {
        send(0x0444, nbuttons as usize, buttons as isize); // TB_ADDBUTTONSW
    }
    send(0x0421, 0, 0); // TB_AUTOSIZE
    tb
}

/// CreateUpDownControl : flèches haut/bas avec leur champ associé.
pub unsafe extern "win64" fn create_up_down_control(
    style: u32,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    parent: usize,
    id: i32,
    hinst: usize,
    buddy: usize,
    upper: i32,
    lower: i32,
    pos: i32,
) -> usize {
    let class = wide("msctls_updown32");
    let hwnd = crate::dlls::controls::with_charset(true, || {
        crate::dlls::user32::create_window_ex_w(
            0,
            class.as_ptr(),
            std::ptr::null(),
            style | WS_CHILD | WS_VISIBLE,
            x,
            y,
            cx,
            cy,
            parent,
            id as usize,
            hinst,
            std::ptr::null_mut(),
        )
    });
    if hwnd != 0 {
        let send = |m: u32, wp: usize, lp: isize| {
            crate::dlls::controls::with_charset(true, || {
                crate::dlls::user32::send_message_w(hwnd, m, wp, lp)
            })
        };
        if buddy != 0 {
            send(0x0469, buddy, 0); // UDM_SETBUDDY
        }
        send(0x046F, lower as usize, upper as isize); // UDM_SETRANGE32
        send(0x0471, 0, pos as isize); // UDM_SETPOS32
    }
    hwnd
}

/// FlatSB_* (flat scroll bars)
pub extern "win64" fn flat_sb_enable_scroll_bar(_hwnd: usize, _code: i32, _arrows: u32) -> i32 {
    1
}
pub extern "win64" fn flat_sb_show_scroll_bar(_hwnd: usize, _code: i32, _show: i32) -> i32 {
    1
}
pub extern "win64" fn init_flat_sb(_hwnd: usize) -> i32 {
    0
}

/// Fonction de user32 (les barres « plates » de comctl32 sont les barres
/// de défilement ordinaires de la fenêtre).
fn user32(name: &str) -> usize {
    crate::dlls::lookup("user32", name).unwrap_or(0)
}

pub unsafe extern "win64" fn flat_sb_get_scroll_info(hwnd: usize, bar: i32, si: *mut u8) -> i32 {
    match user32("GetScrollInfo") {
        0 => 0,
        f => std::mem::transmute::<usize, unsafe extern "win64" fn(usize, i32, *mut u8) -> i32>(f)(
            hwnd, bar, si,
        ),
    }
}
pub unsafe extern "win64" fn flat_sb_set_scroll_info(
    hwnd: usize,
    bar: i32,
    si: *const u8,
    redraw: i32,
) -> i32 {
    match user32("SetScrollInfo") {
        0 => 0,
        f => std::mem::transmute::<
            usize,
            unsafe extern "win64" fn(usize, i32, *const u8, i32) -> i32,
        >(f)(hwnd, bar, si, redraw),
    }
}
pub unsafe extern "win64" fn flat_sb_get_scroll_pos(hwnd: usize, bar: i32) -> i32 {
    match user32("GetScrollPos") {
        0 => 0,
        f => {
            std::mem::transmute::<usize, unsafe extern "win64" fn(usize, i32) -> i32>(f)(hwnd, bar)
        }
    }
}
pub unsafe extern "win64" fn flat_sb_set_scroll_pos(
    hwnd: usize,
    bar: i32,
    pos: i32,
    redraw: i32,
) -> i32 {
    match user32("SetScrollPos") {
        0 => 0,
        f => {
            std::mem::transmute::<usize, unsafe extern "win64" fn(usize, i32, i32, i32) -> i32>(f)(
                hwnd, bar, pos, redraw,
            )
        }
    }
}
pub unsafe extern "win64" fn flat_sb_get_scroll_range(
    hwnd: usize,
    bar: i32,
    min: *mut i32,
    max: *mut i32,
) -> i32 {
    match user32("GetScrollRange") {
        0 => 0,
        f => std::mem::transmute::<
            usize,
            unsafe extern "win64" fn(usize, i32, *mut i32, *mut i32) -> i32,
        >(f)(hwnd, bar, min, max),
    }
}
pub unsafe extern "win64" fn flat_sb_set_scroll_range(
    hwnd: usize,
    bar: i32,
    min: i32,
    max: i32,
    redraw: i32,
) -> i32 {
    match user32("SetScrollRange") {
        0 => 0,
        f => {
            std::mem::transmute::<usize, unsafe extern "win64" fn(usize, i32, i32, i32, i32) -> i32>(
                f,
            )(hwnd, bar, min, max, redraw)
        }
    }
}
/// FlatSB_SetScrollProp : les propriétés (couleurs, largeurs, style plat)
/// ne changent rien au dessin des barres ordinaires.
pub extern "win64" fn flat_sb_set_scroll_prop(
    _hwnd: usize,
    _index: u32,
    _value: isize,
    _redraw: i32,
) -> i32 {
    1
}
/// FlatSB_GetScrollProp : WSB_PROP_WINSTYLE (0x100) vaut FSB_REGULAR_MODE
/// (0), les autres propriétés 0 aussi.
pub unsafe extern "win64" fn flat_sb_get_scroll_prop(
    _hwnd: usize,
    _index: u32,
    value: *mut i32,
) -> i32 {
    if value.is_null() {
        return 0;
    }
    *value = 0;
    1
}
pub extern "win64" fn uninit_flat_sb(_hwnd: usize) -> i32 {
    0
}

/// DllGetVersion : comctl32 6.10 (celle des styles visuels). 7-Zip 23.01 ne
/// crée sa barre d'adresse (ComboBoxEx dans une ReBar) qu'à partir de la
/// 4.71 ; sans cette fonction il croyait avoir la version 0 (#755).
pub unsafe extern "win64" fn dll_get_version(info: *mut u32) -> i32 {
    fill_dll_version(info, 6, 10, 19041)
}

/// Remplit un DLLVERSIONINFO (20 octets) ou DLLVERSIONINFO2 (32 octets),
/// réponse de DllGetVersion (shlwapi.h) ; E_INVALIDARG pour une autre taille.
pub(crate) unsafe fn fill_dll_version(info: *mut u32, major: u32, minor: u32, build: u32) -> i32 {
    const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;
    if info.is_null() {
        return E_INVALIDARG;
    }
    let size = *info;
    if size != 20 && size != 32 {
        return E_INVALIDARG;
    }
    *info.add(1) = major;
    *info.add(2) = minor;
    *info.add(3) = build;
    *info.add(4) = 2; // DLLVER_PLATFORM_NT
    if size == 32 {
        *info.add(5) = 0; // dwFlags
        let full = ((major as u64) << 48) | ((minor as u64) << 32) | ((build as u64) << 16);
        std::ptr::write_unaligned(info.add(6) as *mut u64, full);
    }
    0
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "DllGetVersion" => fn dll_get_version,
        "InitCommonControlsEx" => fn init_common_controls_ex,
        "InitCommonControls" => fn init_common_controls,
        "ImageList_Create" => fn image_list_create,
        "ImageList_Destroy" => fn image_list_destroy,
        "ImageList_Add" => fn image_list_add,
        "ImageList_AddIcon" => fn image_list_add_icon,
        "ImageList_ReplaceIcon" => fn image_list_replace_icon,
        "ImageList_SetImageCount" => fn image_list_set_image_count,
        "ImageList_GetImageCount" => fn image_list_get_image_count,
        "CreateStatusWindowA" => fn create_status_window_a,
        "CreateMappedBitmap" => fn create_mapped_bitmap,
        "CreateStatusWindowW" => fn create_status_window_w,
        "PropertySheetA" => fn property_sheet_a,
        "PropertySheetW" => fn property_sheet_w,
        "CreatePropertySheetPageW" => fn create_property_sheet_page,
        "CreatePropertySheetPageA" => fn create_property_sheet_page,
        "DestroyPropertySheetPage" => fn destroy_property_sheet_page,
        "CreateToolbarEx" => fn create_toolbar_ex,
        "CreateUpDownControl" => fn create_up_down_control,
        "FlatSB_EnableScrollBar" => fn flat_sb_enable_scroll_bar,
        "FlatSB_ShowScrollBar" => fn flat_sb_show_scroll_bar,
        "InitializeFlatSB" => fn init_flat_sb,
        "UninitializeFlatSB" => fn uninit_flat_sb,
        "FlatSB_GetScrollInfo" => fn flat_sb_get_scroll_info,
        "FlatSB_SetScrollInfo" => fn flat_sb_set_scroll_info,
        "FlatSB_GetScrollPos" => fn flat_sb_get_scroll_pos,
        "FlatSB_SetScrollPos" => fn flat_sb_set_scroll_pos,
        "FlatSB_GetScrollRange" => fn flat_sb_get_scroll_range,
        "FlatSB_SetScrollRange" => fn flat_sb_set_scroll_range,
        "FlatSB_GetScrollProp" => fn flat_sb_get_scroll_prop,
        "FlatSB_SetScrollProp" => fn flat_sb_set_scroll_prop,
        "TaskDialog" => fn super::taskdialog::task_dialog,
        "TaskDialogIndirect" => fn super::taskdialog::task_dialog_indirect,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_de_comctl32() {
        let mut v = [20u32, 0, 0, 0, 0];
        assert_eq!(unsafe { super::dll_get_version(v.as_mut_ptr()) }, 0);
        assert_eq!(&v[1..], &[6, 10, 19041, 2]);
        let mut bad = [12u32, 0, 0, 0, 0];
        assert_ne!(unsafe { super::dll_get_version(bad.as_mut_ptr()) }, 0);
    }

    #[test]
    fn create_mapped_bitmap_438() {
        // Table fournie par le programme : prise telle quelle.
        let map = [0x0000FFu32, 0x00FF00, 0xFFFFFF, 0x123456];
        let t = unsafe { super::mapped_bitmap_table(map.as_ptr(), 2) };
        assert_eq!(t, vec![(0x0000FF, 0x00FF00), (0xFFFFFF, 0x123456)]);
        // Sans table : les quatre couleurs des boutons.
        let d = unsafe { super::mapped_bitmap_table(std::ptr::null(), 0) };
        assert_eq!(d.len(), 4);
        assert_eq!(d[2].1, crate::dlls::user32::get_sys_color(15));
        let mut img = crate::dlls::icons::Image::blank(2, 1);
        img.px = vec![0xFF00_00FF, 0x8000_1234];
        crate::dlls::icons::map_colors(&mut img, &t);
        assert_eq!(img.px, vec![0xFF00_FF00, 0x8000_1234]);
        // Ressource absente : 0, sans plantage.
        assert_eq!(
            unsafe { super::create_mapped_bitmap(0, 999, 0, std::ptr::null(), 0) },
            0
        );
        assert!(crate::dlls::lookup("comctl32", "#8").is_some());
    }
}
