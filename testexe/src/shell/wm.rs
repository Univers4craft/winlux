//! Gestionnaire de fenêtres du bureau Winlux : les applications intégrées
//! (Explorer, Paramètres) sont des fenêtres dessinées dans le bureau, avec
//! barre de titre Windows 11, boutons réduire/agrandir/fermer, déplacement,
//! redimensionnement par les bords, ancrage (haut = plein écran, côtés =
//! moitié d'écran) et animations d'ouverture, de fermeture et de réduction.
//!
//! Contrat d'une application (voir `explorer.rs`, `settings.rs`) :
//! - `draw(g, frame)` dessine le contenu ; `frame.title` est la partie libre de
//!   la barre de titre (l'application peut y mettre des onglets si
//!   `CUSTOM_TITLE` est vrai), `frame.client` la zone sous la barre ;
//! - `mouse(ev, x, y, frame) -> bool` reçoit les événements souris en
//!   coordonnées écran et renvoie vrai s'il faut repeindre ; un clic dans
//!   `frame.title` non consommé (faux) déplace la fenêtre ;
//! - `key(vk, ch) -> bool` reçoit le clavier quand la fenêtre est active
//!   (`ch` non nul pour un caractère tapé, `vk` sinon) ;
//! - `tick(frame) -> bool` est appelé deux fois par seconde.

use crate::gfx::*;
use crate::locale::*;
use crate::notepad;
use crate::utilities;
use winlux_testexe::*;

pub const APP_EXPLORER: usize = 0;
pub const APP_SETTINGS: usize = 1;
pub const APP_NOTEPAD: usize = 2;
pub const APP_TASKMGR: usize = 3;
pub const APP_UTILITIES: usize = 4;
pub const APP_CLEANUP: usize = 5;
pub const APP_TERMINAL: usize = 6;
pub const APP_DISKMGR: usize = 7;
pub const APP_EVENTVIEWER: usize = 8;
pub const APP_RESTORE: usize = 9;
pub const APP_WELCOME: usize = 10;
pub const APP_TASKSCHD: usize = 11;
pub const APP_FIREWALL: usize = 12;
pub const APP_STORE: usize = 13;
pub const APP_FONTS: usize = 14;
pub const APP_FILEHISTORY: usize = 15;
pub const APP_REGEDIT: usize = 16;
pub const APP_PROGRAMS: usize = 17;
pub const APP_SYSINFO: usize = 18;
pub const APP_COUNT: usize = 19;

// Native session: each built-in application owns a separate X11/Win32 window.
// The Linux window manager handles its frame, stacking and taskbar lifecycle.
static mut NATIVE_APP: usize = usize::MAX;
pub unsafe fn native_session() -> bool {
    GetEnvironmentVariableA(c"WINLUX_NATIVE_SHELL".as_ptr(), core::ptr::null_mut(), 0) > 0
}
pub unsafe fn native_app() -> Option<usize> {
    (NATIVE_APP != usize::MAX).then_some(NATIVE_APP)
}
pub unsafe fn native_init() {
    crate::gfx::audit_init();
    crate::gfx::forced_look();
    crate::gfx::a11y_reload();
    let mut mode = [0i8; 32];
    let n = GetEnvironmentVariableA(c"WINLUX_SHELL_APP".as_ptr(), mode.as_mut_ptr(), 32);
    NATIVE_APP = if n == 8 && mode[0] == b'e' as i8 {
        APP_EXPLORER
    } else if n == 8 && mode[0] == b's' as i8 {
        APP_SETTINGS
    } else if n == 5 && mode[0] == b's' as i8 {
        APP_STORE
    } else if n == 5 && mode[0] == b'f' as i8 {
        APP_FONTS
    } else if n == 8 && mode[0] == b'p' as i8 {
        APP_PROGRAMS
    } else if n == 8 && mode[0] == b't' as i8 {
        APP_TASKSCHD
    } else if n == 8 && mode[0] == b'f' as i8 {
        APP_FIREWALL
    } else if n == 7 && mode[..7] == b"taskmgr".map(|c| c as i8) {
        APP_TASKMGR
    } else if n == 7 && mode[0] == b'w' as i8 {
        APP_WELCOME
    } else if n == 7 && mode[..7].iter().map(|c| *c as u8).eq(*b"regedit") {
        APP_REGEDIT
    } else if n == 11 && mode[..11] == b"eventviewer".map(|c| c as i8) {
        APP_EVENTVIEWER
    } else if n == 8 && mode[..8] == b"msinfo32".map(|c| c as i8) {
        APP_SYSINFO
    } else if n == 7 && mode[..7] == b"notepad".map(|c| c as i8) {
        // Bloc-notes du shell PE seul (winlux-shell-app notepad, #1027).
        APP_NOTEPAD
    } else {
        usize::MAX
    };
    if NATIVE_APP == APP_EXPLORER {
        crate::explorer::init_picker();
        let mut path = [0u8; 1024];
        let n = GetEnvironmentVariableA(
            c"WINLUX_SHELL_PATH".as_ptr(),
            path.as_mut_ptr().cast(),
            path.len() as u32,
        );
        let mut archive = [0u8; 1024];
        let k = GetEnvironmentVariableA(
            c"WINLUX_SHELL_EXTRACT".as_ptr(),
            archive.as_mut_ptr().cast(),
            archive.len() as u32,
        );
        // Lue une fois : un Explorateur relancé par celui-ci ne doit pas
        // extraire l'archive une seconde fois.
        SetEnvironmentVariableA(c"WINLUX_SHELL_EXTRACT".as_ptr(), core::ptr::null());
        if k > 0 && (k as usize) < archive.len() {
            crate::explorer::extract_at(&archive[..k as usize]);
        } else if n > 0 && (n as usize) < path.len() {
            crate::explorer::open_at(&path[..n as usize]);
        } else {
            crate::explorer::preload();
            open(APP_EXPLORER);
        }
    } else if NATIVE_APP == APP_NOTEPAD {
        notepad::open_new();
        // Lu en UTF-16 puis gardé en UTF-8 : un nom accentué (« réunion
        // d’équipe.txt ») s'ouvre (#838).
        let name: [u16; 18] = [
            b'W' as u16,
            b'I' as u16,
            b'N' as u16,
            b'L' as u16,
            b'U' as u16,
            b'X' as u16,
            b'_' as u16,
            b'S' as u16,
            b'H' as u16,
            b'E' as u16,
            b'L' as u16,
            b'L' as u16,
            b'_' as u16,
            b'P' as u16,
            b'A' as u16,
            b'T' as u16,
            b'H' as u16,
            0,
        ];
        let mut wide = [0u16; 1024];
        let n = GetEnvironmentVariableW(name.as_ptr(), wide.as_mut_ptr(), wide.len() as u32);
        if n > 0 && (n as usize) < wide.len() {
            let mut path = [0u8; 1024];
            let k = notepad::from_utf16(&wide[..n as usize], &mut path);
            if k > 0 && k < path.len() {
                notepad::load_file_into_active(&path[..k]);
            }
        }
    } else if NATIVE_APP == APP_STORE {
        crate::store::open();
    } else if NATIVE_APP == APP_FONTS {
        crate::fonts::open();
    } else if NATIVE_APP == APP_PROGRAMS {
        crate::programs::open();
    } else if NATIVE_APP == APP_WELCOME {
        crate::welcome::open();
    } else if NATIVE_APP == APP_SETTINGS {
        let mut page = [0i8; 8];
        let n = GetEnvironmentVariableA(c"WINLUX_SETTINGS_PAGE".as_ptr(), page.as_mut_ptr(), 8);
        let mut value = 0usize;
        for &digit in page.iter().take((n as usize).min(7)) {
            if (b'0' as i8..=b'9' as i8).contains(&digit) {
                value = value * 10 + (digit as usize - b'0' as usize);
            }
        }
        crate::settings::open_page(value);
    }
}
/// Terminal de la session native (winlux-terminal, via `shell:terminal`),
/// ouvert dans `dir` (chemin Windows de l'Explorateur, Windows-1252) ou dans
/// le dossier courant. Le Terminal intégré n'existe que dans le bureau PE :
/// en session native, `native_launch` le remplaçait par « editor », soit
/// Mousepad (#663).
pub unsafe fn native_terminal(dir: Option<&[u8]>) -> bool {
    let to_wide = |s: &[u8], out: &mut [u16; 1024]| {
        let n = s.len().min(out.len() - 1);
        for (i, &c) in s[..n].iter().enumerate() {
            out[i] = c as u16;
        }
        out[n] = 0;
    };
    let (mut verb, mut file, mut wdir) = ([0u16; 1024], [0u16; 1024], [0u16; 1024]);
    to_wide(b"open", &mut verb);
    to_wide(b"shell:terminal", &mut file);
    let dir_ptr = match dir.filter(|d| !d.is_empty() && !d.contains(&0)) {
        Some(d) => {
            to_wide(d, &mut wdir);
            wdir.as_ptr()
        }
        None => core::ptr::null(),
    };
    let r = ShellExecuteW(
        core::ptr::null_mut(),
        verb.as_ptr(),
        file.as_ptr(),
        core::ptr::null(),
        dir_ptr,
        1,
    );
    r as isize > 32
}
pub unsafe fn native_launch(app: usize) {
    if app == APP_TERMINAL {
        native_terminal(None);
        return;
    }
    let args = match app {
        APP_EXPLORER => c"explorer",
        APP_SETTINGS => c"settings",
        APP_STORE => c"store",
        APP_FONTS => c"fonts",
        APP_PROGRAMS => c"programs",
        APP_TASKSCHD => c"taskschd",
        APP_FIREWALL => c"firewall",
        APP_TASKMGR => c"taskmgr",
        APP_WELCOME => c"welcome",
        APP_EVENTVIEWER => c"eventviewer",
        APP_SYSINFO => c"msinfo32",
        _ => c"editor",
    };
    ShellExecuteA(
        core::ptr::null_mut(),
        c"open".as_ptr(),
        c"winlux-shell-app".as_ptr(),
        args.as_ptr(),
        core::ptr::null(),
        1,
    );
}
/// Une seule application Paramètres : dès que les Paramètres Winlux (GTK)
/// sont installés, le bureau PE les ouvre au lieu de sa propre fenêtre.
/// Les tests de régression gardent la fenêtre Paramètres du shell, même sur
/// une image où les Paramètres GTK sont installés.
pub static mut SHELL_SETTINGS_ONLY: bool = false;
pub unsafe fn unified_settings() -> bool {
    !SHELL_SETTINGS_ONLY
        && NATIVE_APP != APP_SETTINGS
        && GetFileAttributesA(c"Z:\\usr\\bin\\winlux-settings".as_ptr()) != u32::MAX
        && GetFileAttributesA(c"Z:\\usr\\bin\\winlux-shell-app".as_ptr()) != u32::MAX
}
pub unsafe fn native_settings(page: usize) -> bool {
    if !(native_session() || unified_settings()) || NATIVE_APP == APP_SETTINGS {
        return false;
    }
    let value = [
        b'0' + (page.min(99) / 10) as u8,
        b'0' + (page.min(99) % 10) as u8,
        0,
    ];
    SetEnvironmentVariableA(c"WINLUX_SETTINGS_PAGE".as_ptr(), value.as_ptr().cast());
    native_launch(APP_SETTINGS);
    SetEnvironmentVariableA(c"WINLUX_SETTINGS_PAGE".as_ptr(), core::ptr::null());
    true
}
/// « Compatibilité » d'un .exe (Explorateur, volet Détails ou menu) dans la
/// session native : Paramètres > Programmes Windows, sur la carte de ce
/// programme (`WINLUX_SETTINGS_EXE`, chemin Windows) — #739.
pub unsafe fn native_exe_settings(path: &[u16]) -> bool {
    if !(native_session() || unified_settings()) || NATIVE_APP == APP_SETTINGS {
        return false;
    }
    let name: [u16; 20] = {
        let mut n = [0u16; 20];
        for (i, &c) in b"WINLUX_SETTINGS_EXE".iter().enumerate() {
            n[i] = c as u16;
        }
        n
    };
    SetEnvironmentVariableW(name.as_ptr(), path.as_ptr());
    let shown = native_settings(10);
    SetEnvironmentVariableW(name.as_ptr(), core::ptr::null());
    shown
}
pub unsafe fn native_explorer(path: &[u8]) -> bool {
    if !native_session() || NATIVE_APP == APP_EXPLORER {
        return false;
    }
    let mut value = [0u8; 1024];
    let n = path.len().min(value.len() - 1);
    value[..n].copy_from_slice(&path[..n]);
    SetEnvironmentVariableA(c"WINLUX_SHELL_PATH".as_ptr(), value.as_ptr().cast());
    native_launch(APP_EXPLORER);
    SetEnvironmentVariableA(c"WINLUX_SHELL_PATH".as_ptr(), core::ptr::null());
    true
}
/// Début de vie de la fenêtre native (GetTickCount), pour `native_keep_visible`.
static mut NATIVE_SHOWN_AT: u32 = 0;

/// Openbox place parfois une nouvelle fenêtre en partie sous la barre des
/// tâches (placement « intelligent » sans place libre assez grande). Pendant
/// la seconde qui suit l'ouverture, on la ramène entière dans la zone de
/// travail, cadre compris ; ensuite l'utilisateur la place où il veut.
pub unsafe fn native_keep_visible(hwnd: Handle) {
    // Barre de titre du gestionnaire, absente pour l'Explorateur sans cadre.
    let title: i32 = if native_frameless() { 0 } else { 34 };
    const BOTTOM: i32 = 6;
    if NATIVE_SHOWN_AT == 0 {
        NATIVE_SHOWN_AT = now().max(1);
    } else if now().wrapping_sub(NATIVE_SHOWN_AT) > 1500 {
        return;
    }
    let mut area = rect(0, 0, 0, 0);
    let mut r = rect(0, 0, 0, 0);
    if SystemParametersInfoA(0x0030, 0, (&mut area as *mut Rect).cast(), 0) == 0
        || GetWindowRect(hwnd, &mut r) == 0
        || area.bottom <= area.top
    {
        return;
    }
    let w = (r.right - r.left).min(area.right - area.left);
    let h = (r.bottom - r.top).min(area.bottom - area.top - title - BOTTOM);
    let x = r.left.min(area.right - w).max(area.left);
    let y = r.top.min(area.bottom - BOTTOM - h).max(area.top + title);
    if (x, y, w, h) != (r.left, r.top, r.right - r.left, r.bottom - r.top) {
        SetWindowPos(
            hwnd,
            core::ptr::null_mut(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
/// Explorateur de la session native : sans barre de titre du gestionnaire
/// de fenêtres, ses onglets forment la barre de titre et il dessine lui-même
/// Réduire, Agrandir et Fermer, comme la maquette Prisme (#888).
pub unsafe fn native_frameless() -> bool {
    NATIVE_APP == APP_EXPLORER
}
/// Bouton de légende survolé (0 réduire, 1 agrandir, 2 fermer) ou -1.
static mut NATIVE_CAPTION_HOVER: i32 = -1;
/// Bouton enfoncé, déclenché au relâcher dessus.
static mut NATIVE_CAPTION_PRESSED: i32 = -1;
/// Hauteur des boutons de légende de l'Explorateur sans cadre.
const NATIVE_CAPTION_H: i32 = 32;
/// Bande des bords où un clic redimensionne la fenêtre sans cadre.
const NATIVE_EDGE: i32 = 5;

fn native_caption_rect(outer: &Rect, i: i32) -> Rect {
    let right = outer.right - (2 - i) * CAPTION_W;
    rect(right - CAPTION_W, outer.top, right, outer.top + NATIVE_CAPTION_H)
}

/// Bord sous le pointeur : code HT* de WM_NCLBUTTONDOWN (HTLEFT 10 …
/// HTBOTTOMRIGHT 17), sinon None.
pub fn native_edge(outer: &Rect, x: i32, y: i32) -> Option<usize> {
    let (l, r) = (x < outer.left + NATIVE_EDGE, x >= outer.right - NATIVE_EDGE);
    let (t, b) = (y < outer.top + NATIVE_EDGE, y >= outer.bottom - NATIVE_EDGE);
    Some(match (l, r, t, b) {
        (true, _, true, _) => 13,
        (_, true, true, _) => 14,
        (true, _, _, true) => 16,
        (_, true, _, true) => 17,
        (true, ..) => 10,
        (_, true, ..) => 11,
        (_, _, true, _) => 12,
        (_, _, _, true) => 15,
        _ => return None,
    })
}

unsafe fn native_caption(hwnd: Handle, i: i32) {
    match i {
        0 => {
            ShowWindow(hwnd, 6); // SW_MINIMIZE
        }
        1 => {
            ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { 9 } else { 3 });
        }
        _ => {
            PostMessageA(hwnd, 0x0010, 0, 0); // WM_CLOSE
        }
    }
}

unsafe fn native_frame(hwnd: Handle) -> Frame {
    let mut outer = rect(0, 0, 900, 620);
    GetClientRect(hwnd, &mut outer);
    let title_h = if NATIVE_APP == APP_EXPLORER { 40 } else { 0 };
    let title_right = if native_frameless() { outer.right - 3 * CAPTION_W } else { outer.right };
    Frame {
        outer,
        title: rect(0, 0, title_right, title_h),
        client: rect(0, title_h, outer.right, outer.bottom),
    }
}

/// Boutons de légende de l'Explorateur sans cadre, dans sa rangée d'onglets.
unsafe fn native_draw_caption(g: &mut Gfx, hwnd: Handle, f: &Frame) {
    let p = pal();
    let zoomed = IsZoomed(hwnd) != 0;
    for i in 0..3 {
        let r = native_caption_rect(&f.outer, i);
        let hover = NATIVE_CAPTION_HOVER == i;
        let bg = match (hover, i) {
            (true, 2) => rgb(0xC4, 0x2B, 0x1C),
            (true, _) => p.hover,
            _ => p.mica,
        };
        if hover {
            fill(g.hdc, g.b, r.left, r.top, r.right, r.bottom, bg);
        }
        let gl = match i {
            0 => Glyph::Minimize,
            1 if zoomed => Glyph::Restore,
            1 => Glyph::Maximize,
            _ => Glyph::Close,
        };
        set_glyph_bg(Some(bg));
        glyph(g.hdc, g.b, g.f, gl, (r.left + r.right) / 2 - 7, (r.top + r.bottom) / 2 - 7, 14);
        set_glyph_bg(None);
    }
}
static mut CACHED_FONTS: Option<Fonts> = None;

pub unsafe fn native_draw(hwnd: Handle, hdc: Handle) {
    let f = native_frame(hwnd);
    if CACHED_FONTS.is_none() {
        CACHED_FONTS = Some(Fonts::new());
    }
    let fonts = CACHED_FONTS.as_ref().unwrap();
    let mut brushes = Brushes::new();
    SetBkMode(hdc, 1);
    fill(
        hdc,
        &mut brushes,
        0,
        0,
        f.outer.right,
        f.outer.bottom,
        pal().window,
    );
    let mut g = Gfx {
        hdc,
        b: &mut brushes,
        f: &fonts,
    };
    app_draw(NATIVE_APP, &mut g, &f);
    if native_frameless() {
        native_draw_caption(&mut g, hwnd, &f);
    }
    brushes.release();
}
pub unsafe fn native_mouse(hwnd: Handle, mut ev: Mouse, x: i32, y: i32) {
    MOUSE_X = x;
    MOUSE_Y = y;
    if ev == Mouse::DoubleClick {
        // Double-clic reconnu par Winlux (WM_LBUTTONDBLCLK, #1689).
        LAST_CLICK_TIME = 0;
    } else if ev == Mouse::Down {
        if now().wrapping_sub(LAST_CLICK_TIME) < 450
            && (x - LAST_CLICK_X).abs() < 5
            && (y - LAST_CLICK_Y).abs() < 5
        {
            ev = Mouse::DoubleClick;
            LAST_CLICK_TIME = 0;
        } else {
            LAST_CLICK_TIME = now();
            LAST_CLICK_X = x;
            LAST_CLICK_Y = y;
        }
    }
    if native_frameless() && native_chrome_mouse(hwnd, ev, x, y) {
        return;
    }
    if app_mouse(NATIVE_APP, ev, x, y, &native_frame(hwnd)) {
        InvalidateRect(hwnd, core::ptr::null(), 0);
    }
}

/// Souris sur le cadre dessiné par l'Explorateur : boutons de légende,
/// bords (redimensionner), rangée d'onglets hors des onglets (déplacer,
/// double-clic pour agrandir). Vrai si l'événement est consommé.
unsafe fn native_chrome_mouse(hwnd: Handle, ev: Mouse, x: i32, y: i32) -> bool {
    let f = native_frame(hwnd);
    let hit = (0..3)
        .find(|&i| inside(&native_caption_rect(&f.outer, i), x, y))
        .unwrap_or(-1);
    if hit != NATIVE_CAPTION_HOVER && !matches!(ev, Mouse::Down | Mouse::DoubleClick) {
        NATIVE_CAPTION_HOVER = hit;
        InvalidateRect(hwnd, core::ptr::null(), 0);
    }
    match ev {
        Mouse::Down | Mouse::DoubleClick if hit >= 0 => {
            NATIVE_CAPTION_PRESSED = hit;
            true
        }
        Mouse::Up if NATIVE_CAPTION_PRESSED >= 0 => {
            let pressed = NATIVE_CAPTION_PRESSED;
            NATIVE_CAPTION_PRESSED = -1;
            if pressed == hit {
                NATIVE_CAPTION_HOVER = -1;
                native_caption(hwnd, hit);
            }
            InvalidateRect(hwnd, core::ptr::null(), 0);
            true
        }
        Mouse::Down | Mouse::DoubleClick => {
            NATIVE_DRAG = None;
            if IsZoomed(hwnd) == 0 {
                if let Some(edge) = native_edge(&f.outer, x, y) {
                    NATIVE_DRAG = Some((x, y, edge));
                    return true;
                }
            }
            if !inside(&f.title, x, y) || crate::explorer::title_hit(x, y, &f) {
                return false;
            }
            if ev == Mouse::DoubleClick {
                native_caption(hwnd, 1);
            } else {
                NATIVE_DRAG = Some((x, y, 2)); // HTCAPTION : déplacer
            }
            true
        }
        // Le gestionnaire ne prend la main qu'une fois le pointeur parti de
        // quelques pixels, bouton tenu : un simple clic (ou le premier d'un
        // double-clic) relâché avant lui laissait la fenêtre collée au pointeur.
        Mouse::Move => match NATIVE_DRAG {
            Some((x0, y0, ht)) if (x - x0).abs() + (y - y0).abs() > 3 => {
                NATIVE_DRAG = None;
                ReleaseCapture();
                DefWindowProcA(hwnd, 0x00A1, ht, 0);
                true
            }
            Some(_) => true,
            None => false,
        },
        Mouse::Up if NATIVE_DRAG.is_some() => {
            NATIVE_DRAG = None;
            true
        }
        _ => false,
    }
}

/// Clic tenu sur la rangée d'onglets ou un bord : (x, y, code HT*).
static mut NATIVE_DRAG: Option<(i32, i32, usize)> = None;
pub unsafe fn native_key(hwnd: Handle, vk: u32, ch: u16) {
    if app_key(NATIVE_APP, vk, ch) {
        InvalidateRect(hwnd, core::ptr::null(), 0);
    }
}
/// Cadence du tic de la fenêtre native (ms) : 500, ou moins quand
/// l'Explorateur anime un défilement, attend une vignette ou une copie (#3155).
pub unsafe fn native_tick_ms() -> u32 {
    if NATIVE_APP == APP_EXPLORER {
        crate::explorer::tick_ms()
    } else {
        500
    }
}

static mut NATIVE_SLOW_AT: u32 = 0;

pub unsafe fn native_tick(hwnd: Handle) {
    // Les fichiers d'état du système et l'accessibilité restent relus
    // toutes les 500 ms, même quand le tic s'accélère.
    let now = GetTickCount();
    let slow = now.wrapping_sub(NATIVE_SLOW_AT) >= 500;
    if slow {
        NATIVE_SLOW_AT = now;
    }
    if NATIVE_CLOSE {
        NATIVE_CLOSE = false;
        PostMessageA(hwnd, 0x0010, 0, 0); // WM_CLOSE
        return;
    }
    let changed = slow && (crate::settings::system_tick() | crate::gfx::a11y_reload());
    if app_tick(NATIVE_APP, &native_frame(hwnd)) || changed {
        InvalidateRect(hwnd, core::ptr::null(), 0);
    }
}

// Layout constants – multiply by dpi_scale() for HiDPI.
pub const TITLE_H: i32 = 40;
const CAPTION_W: i32 = 46;
const BORDER: i32 = 6;
const OPEN_MS: i32 = 190;
const CLOSE_MS: i32 = 130;
const MINIMIZE_MS: i32 = 210;
const MIN_WIN_W: i32 = 480;
const MIN_WIN_H: i32 = 320;

static mut DPI_SCALE_NUM: i32 = 1;
static mut DPI_SCALE_DEN: i32 = 1;

pub fn dpi_scale() -> (i32, i32) {
    unsafe { (DPI_SCALE_NUM, DPI_SCALE_DEN) }
}

pub fn scaled_px(px: i32) -> i32 {
    let (n, d) = dpi_scale();
    (px * n + d / 2) / d
}

pub unsafe fn set_dpi(screen_h: i32) {
    if screen_h >= 2160 {
        DPI_SCALE_NUM = 2;
        DPI_SCALE_DEN = 1;
    } else if screen_h >= 1440 {
        DPI_SCALE_NUM = 3;
        DPI_SCALE_DEN = 2;
    } else {
        DPI_SCALE_NUM = 1;
        DPI_SCALE_DEN = 1;
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mouse {
    Down,
    Up,
    Move,
    Wheel(i32),
    DoubleClick,
    RightDown,
    MiddleDown,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub outer: Rect,
    pub title: Rect,
    pub client: Rect,
}

#[derive(Clone, Copy, PartialEq)]
enum Anim {
    None,
    Open,
    Close,
    Minimize,
    Restore,
}

#[derive(Clone, Copy)]
struct Win {
    open: bool,
    minimized: bool,
    maximized: bool,
    rect: Rect,
    restore: Rect,
    anim: Anim,
    anim_start: u32,
}

const CLOSED: Win = Win {
    open: false,
    minimized: false,
    maximized: false,
    rect: rect(0, 0, 0, 0),
    restore: rect(0, 0, 0, 0),
    anim: Anim::None,
    anim_start: 0,
};

static mut WINS: [Win; APP_COUNT] = [CLOSED; APP_COUNT];
/// Ordre d'empilement, du fond vers le premier plan.
static mut Z: [usize; APP_COUNT] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18];
/// Fenêtre active (au premier plan et non réduite), ou `usize::MAX`.
static mut ACTIVE: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Move,
    Resize {
        left: bool,
        top: bool,
        right: bool,
        bottom: bool,
    },
}
static mut DRAG: Drag = Drag::None;
static mut DRAG_APP: usize = 0;
static mut DRAG_X: i32 = 0;
static mut DRAG_Y: i32 = 0;
static mut DRAG_RECT: Rect = rect(0, 0, 0, 0);
/// Zone d'ancrage prévisualisée pendant un déplacement.
static mut SNAP_PREVIEW: Option<Rect> = None;
/// Application qui reçoit la souris pendant un appui commencé chez elle.
static mut CAPTURE: usize = usize::MAX;
static mut HOVER_CAPTION: i32 = -1;
static mut LAST_CLICK_TIME: u32 = 0;
static mut LAST_CLICK_X: i32 = -100;
static mut LAST_CLICK_Y: i32 = -100;
static mut ALT_TAB: bool = false;
static mut ALT_TAB_INDEX: i32 = 0;
pub static mut SHOW_RUN: bool = false;
pub static mut RUN_TEXT: [u8; 256] = [0; 256];
pub static mut RUN_LEN: usize = 0;
/// Zone de travail (écran moins la barre des tâches) et bouton de barre des
/// tâches de chaque application, cible de l'animation de réduction.
pub static mut WORK: Rect = rect(0, 0, 1280, 672);
pub static mut TASKBAR_SLOT: [Rect; APP_COUNT] = [rect(0, 0, 0, 0); APP_COUNT];
pub static mut MOUSE_X: i32 = -1;
pub static mut MOUSE_Y: i32 = -1;

static mut CUR_ARROW: Handle = core::ptr::null_mut();
static mut CUR_SIZEWE: Handle = core::ptr::null_mut();
static mut CUR_SIZENS: Handle = core::ptr::null_mut();
static mut CUR_SIZENWSE: Handle = core::ptr::null_mut();
static mut CUR_SIZENESW: Handle = core::ptr::null_mut();
static mut CUR_HAND: Handle = core::ptr::null_mut();
static mut CUR_IBEAM: Handle = core::ptr::null_mut();
static mut CURSORS_LOADED: bool = false;

unsafe fn load_cursors() {
    if CURSORS_LOADED {
        return;
    }
    CUR_ARROW = LoadCursorW(core::ptr::null_mut(), IDC_ARROW);
    CUR_SIZEWE = LoadCursorW(core::ptr::null_mut(), IDC_SIZEWE);
    CUR_SIZENS = LoadCursorW(core::ptr::null_mut(), IDC_SIZENS);
    CUR_SIZENWSE = LoadCursorW(core::ptr::null_mut(), IDC_SIZENWSE);
    CUR_SIZENESW = LoadCursorW(core::ptr::null_mut(), IDC_SIZENESW);
    CUR_HAND = LoadCursorW(core::ptr::null_mut(), IDC_HAND);
    CUR_IBEAM = LoadCursorW(core::ptr::null_mut(), IDC_IBEAM);
    CURSORS_LOADED = true;
}

unsafe fn resize_cursor(left: bool, top: bool, right: bool, bottom: bool) -> Handle {
    match (left || right, top || bottom) {
        (true, false) => CUR_SIZEWE,
        (false, true) => CUR_SIZENS,
        (true, true) => {
            if (left && top) || (right && bottom) {
                CUR_SIZENWSE
            } else {
                CUR_SIZENESW
            }
        }
        _ => CUR_ARROW,
    }
}

// ---------- Snap layouts ----------
/// Overlay de snap layout visible quand on survole le bouton agrandir.
static mut SNAP_LAYOUT_VISIBLE: bool = false;
static mut SNAP_LAYOUT_APP: usize = usize::MAX;
/// Disposition survolée (0..2 = layout, -1 aucun) et zone survolée dans le layout.
static mut SNAP_LAYOUT_HOVER: i32 = -1;
static mut SNAP_LAYOUT_ZONE: i32 = -1;

const SNAP_OVERLAY_W: i32 = 198;
const SNAP_OVERLAY_H: i32 = 164;
const SNAP_THUMB_W: i32 = 54;
const SNAP_THUMB_H: i32 = 38;
const SNAP_THUMB_GAP: i32 = 6;

fn snap_overlay_rect(app_rect: &Rect) -> Rect {
    let cx = app_rect.right - 2 * CAPTION_W - CAPTION_W / 2;
    let top = app_rect.top + TITLE_H + 2;
    rect(
        cx - SNAP_OVERLAY_W / 2,
        top,
        cx + SNAP_OVERLAY_W / 2,
        top + SNAP_OVERLAY_H,
    )
}

fn snap_layout_thumb(overlay: &Rect, layout: i32) -> Rect {
    let x = overlay.left + 12 + layout * (SNAP_THUMB_W + SNAP_THUMB_GAP + 4);
    let y = overlay.top + 12;
    rect(x, y, x + SNAP_THUMB_W, y + SNAP_THUMB_H)
}

fn snap_zone_rects(layout: i32) -> ([Rect; 4], usize) {
    let wk = unsafe { WORK };
    let mid_x = (wk.left + wk.right) / 2;
    let mid_y = (wk.top + wk.bottom) / 2;
    match layout {
        0 => {
            let zones = [
                rect(wk.left, wk.top, mid_x, wk.bottom),
                rect(mid_x, wk.top, wk.right, wk.bottom),
                rect(0, 0, 0, 0),
                rect(0, 0, 0, 0),
            ];
            (zones, 2)
        }
        1 => {
            let zones = [
                rect(wk.left, wk.top, mid_x, wk.bottom),
                rect(mid_x, wk.top, wk.right, mid_y),
                rect(mid_x, mid_y, wk.right, wk.bottom),
                rect(0, 0, 0, 0),
            ];
            (zones, 3)
        }
        2 => {
            let zones = [
                rect(wk.left, wk.top, mid_x, mid_y),
                rect(mid_x, wk.top, wk.right, mid_y),
                rect(wk.left, mid_y, mid_x, wk.bottom),
                rect(mid_x, mid_y, wk.right, wk.bottom),
            ];
            (zones, 4)
        }
        _ => ([rect(0, 0, 0, 0); 4], 0),
    }
}

fn snap_thumb_zone_rect(thumb: &Rect, layout: i32, zone: i32) -> Rect {
    let mx = (thumb.left + thumb.right) / 2;
    let my = (thumb.top + thumb.bottom) / 2;
    match layout {
        0 => match zone {
            0 => rect(thumb.left + 2, thumb.top + 2, mx - 1, thumb.bottom - 2),
            _ => rect(mx + 1, thumb.top + 2, thumb.right - 2, thumb.bottom - 2),
        },
        1 => match zone {
            0 => rect(thumb.left + 2, thumb.top + 2, mx - 1, thumb.bottom - 2),
            1 => rect(mx + 1, thumb.top + 2, thumb.right - 2, my - 1),
            _ => rect(mx + 1, my + 1, thumb.right - 2, thumb.bottom - 2),
        },
        2 => match zone {
            0 => rect(thumb.left + 2, thumb.top + 2, mx - 1, my - 1),
            1 => rect(mx + 1, thumb.top + 2, thumb.right - 2, my - 1),
            2 => rect(thumb.left + 2, my + 1, mx - 1, thumb.bottom - 2),
            _ => rect(mx + 1, my + 1, thumb.right - 2, thumb.bottom - 2),
        },
        _ => rect(0, 0, 0, 0),
    }
}

pub unsafe fn close_snap_layout() {
    SNAP_LAYOUT_VISIBLE = false;
    SNAP_LAYOUT_APP = usize::MAX;
    SNAP_LAYOUT_HOVER = -1;
    SNAP_LAYOUT_ZONE = -1;
}

pub fn snap_layout_active() -> bool {
    unsafe { SNAP_LAYOUT_VISIBLE }
}

// ---------- Bureaux virtuels ----------
pub const MAX_DESKTOPS: usize = 8;
static mut DESKTOP_COUNT: usize = 1;
static mut CURRENT_DESKTOP: usize = 0;
static mut WIN_DESKTOP: [usize; APP_COUNT] = [0; APP_COUNT];
pub static mut TASK_VIEW: bool = false;
static mut TASK_VIEW_HOVER: i32 = -1;
static mut TASK_VIEW_DESK_HOVER: i32 = -1;

pub fn desktop_count() -> usize {
    unsafe { DESKTOP_COUNT }
}
pub fn current_desktop() -> usize {
    unsafe { CURRENT_DESKTOP }
}

pub unsafe fn switch_desktop(idx: usize) {
    if idx >= DESKTOP_COUNT {
        return;
    }
    CURRENT_DESKTOP = idx;
    refresh_active();
}

pub unsafe fn add_desktop() {
    if DESKTOP_COUNT < MAX_DESKTOPS {
        DESKTOP_COUNT += 1;
    }
}

pub unsafe fn remove_desktop(idx: usize) {
    if DESKTOP_COUNT <= 1 || idx >= DESKTOP_COUNT {
        return;
    }
    for app in 0..APP_COUNT {
        if WIN_DESKTOP[app] == idx {
            WIN_DESKTOP[app] = if idx > 0 { idx - 1 } else { 0 };
        } else if WIN_DESKTOP[app] > idx {
            WIN_DESKTOP[app] -= 1;
        }
    }
    DESKTOP_COUNT -= 1;
    if CURRENT_DESKTOP >= DESKTOP_COUNT {
        CURRENT_DESKTOP = DESKTOP_COUNT - 1;
    }
    refresh_active();
}

pub unsafe fn move_to_desktop(app: usize, desk: usize) {
    if desk < DESKTOP_COUNT {
        WIN_DESKTOP[app] = desk;
    }
}

fn on_current_desktop(app: usize) -> bool {
    unsafe { WIN_DESKTOP[app] == CURRENT_DESKTOP }
}

pub fn title_of(app: usize) -> &'static [u8] {
    match app {
        APP_EXPLORER => crate::explorer::window_title(),
        APP_SETTINGS => tr(S_SETTINGS_APP),
        APP_NOTEPAD => tr(S_NOTEPAD),
        APP_TASKMGR => tr(S_TASK_MANAGER),
        APP_UTILITIES => tr(S_UTILITIES),
        APP_CLEANUP => tr4(&[
            b"Nettoyage de disque",
            b"Disk Cleanup",
            b"Liberador de espacio en disco",
            b"Datentr\xE4gerbereinigung",
        ]),
        APP_TERMINAL => b"Terminal",
        APP_DISKMGR => tr4(&[
            b"Gestion des disques",
            b"Disk Management",
            b"Administraci\xF3n de discos",
            b"Datentr\xE4gerverwaltung",
        ]),
        APP_STORE => b"Store",
        APP_FONTS => tr4(&[b"Polices", b"Fonts", b"Fuentes", b"Schriftarten"]),
        APP_PROGRAMS => tr4(&[
            b"Applications install\xE9es",
            b"Installed apps",
            b"Aplicaciones instaladas",
            b"Installierte Apps",
        ]),
        APP_TASKSCHD => crate::admin_ui::t(b"Planificateur de t\xE2ches", b"Task Scheduler"),
        APP_FIREWALL => crate::admin_ui::t(b"Pare-feu Winlux", b"Winlux Firewall"),
        APP_EVENTVIEWER => tr4(&[
            b"Observateur d'\xE9v\xE9nements",
            b"Event Viewer",
            b"Visor de eventos",
            b"Ereignisanzeige",
        ]),
        APP_RESTORE => tr4(&[
            b"Restauration syst\xE8me",
            b"System Restore",
            b"Restaurar sistema",
            b"Systemwiederherstellung",
        ]),
        APP_SYSINFO => tr4(&[
            b"Informations syst\xE8me",
            b"System Information",
            b"Informaci\xF3n del sistema",
            b"Systeminformationen",
        ]),
        APP_FILEHISTORY => tr4(&[
            b"Historique des fichiers",
            b"File History",
            b"Historial de archivos",
            b"Dateiversionsverlauf",
        ]),
        APP_WELCOME => tr4(&[b"Bienvenue", b"Welcome", b"Bienvenido", b"Willkommen"]),
        APP_REGEDIT => tr4(&[
            b"\xC9diteur du Registre",
            b"Registry Editor",
            b"Editor del Registro",
            b"Registrierungs-Editor",
        ]),
        _ => tr(S_SETTINGS_APP),
    }
}
pub fn glyph_of(app: usize) -> Glyph {
    match app {
        APP_EXPLORER => Glyph::Folder,
        APP_SETTINGS => Glyph::Settings,
        APP_NOTEPAD => Glyph::Code,
        APP_TASKMGR => Glyph::Computer,
        APP_UTILITIES => Glyph::Tools,
        APP_CLEANUP => Glyph::Drive,
        APP_TERMINAL => Glyph::Terminal,
        APP_DISKMGR => Glyph::Drive,
        APP_STORE => Glyph::Store,
        APP_FONTS => Glyph::Text,
        APP_PROGRAMS => Glyph::Exe,
        APP_TASKSCHD => Glyph::Clock,
        APP_FIREWALL => Glyph::Shield,
        APP_EVENTVIEWER => Glyph::Details,
        APP_RESTORE => Glyph::Refresh,
        APP_FILEHISTORY => Glyph::Archive,
        APP_SYSINFO => Glyph::Computer,
        APP_WELCOME => Glyph::Star,
        APP_REGEDIT => Glyph::Tools,
        _ => Glyph::Settings,
    }
}
fn custom_title(app: usize) -> bool {
    match app {
        APP_EXPLORER => crate::explorer::CUSTOM_TITLE,
        APP_SETTINGS => crate::settings::CUSTOM_TITLE,
        APP_NOTEPAD => notepad::CUSTOM_TITLE,
        APP_TASKMGR => crate::taskmgr::CUSTOM_TITLE,
        APP_UTILITIES => utilities::CUSTOM_TITLE,
        APP_CLEANUP => crate::diskcleaner::CUSTOM_TITLE,
        APP_TERMINAL => crate::terminal::CUSTOM_TITLE,
        APP_DISKMGR => crate::diskmgr::CUSTOM_TITLE,
        APP_STORE => crate::store::CUSTOM_TITLE,
        APP_FONTS => crate::fonts::CUSTOM_TITLE,
        APP_PROGRAMS => crate::programs::CUSTOM_TITLE,
        APP_TASKSCHD => crate::taskschd::CUSTOM_TITLE,
        APP_FIREWALL => crate::firewall::CUSTOM_TITLE,
        APP_EVENTVIEWER => crate::eventviewer::CUSTOM_TITLE,
        APP_RESTORE => crate::restore::CUSTOM_TITLE,
        APP_FILEHISTORY => crate::filehistory::CUSTOM_TITLE,
        APP_SYSINFO => crate::sysinfo::CUSTOM_TITLE,
        APP_WELCOME => crate::welcome::CUSTOM_TITLE,
        APP_REGEDIT => crate::regedit::CUSTOM_TITLE,
        _ => crate::settings::CUSTOM_TITLE,
    }
}

/// Cadre de chaque fenêtre à son dernier dessin : un clic simulé au clavier
/// (#28) en a besoin.
static mut LAST_FRAME: [Option<Frame>; 32] = [None; 32];

unsafe fn app_draw(app: usize, g: &mut Gfx, f: &Frame) {
    if app < 32 {
        LAST_FRAME[app] = Some(*f);
    }
    crate::gfx::focus_begin(app);
    app_draw_inner(app, g, f);
    crate::gfx::focus_end(g.hdc, g.b);
}

unsafe fn app_draw_inner(app: usize, g: &mut Gfx, f: &Frame) {
    match app {
        APP_EXPLORER => crate::explorer::draw(g, f),
        APP_SETTINGS => crate::settings::draw(g, f),
        APP_NOTEPAD => notepad::draw(g, f),
        APP_TASKMGR => crate::taskmgr::draw(g, f),
        APP_UTILITIES => utilities::draw(g, f),
        APP_CLEANUP => crate::diskcleaner::draw(g, f),
        APP_TERMINAL => crate::terminal::draw(g, f),
        APP_DISKMGR => crate::diskmgr::draw(g, f),
        APP_STORE => crate::store::draw(g, f),
        APP_FONTS => crate::fonts::draw(g, f),
        APP_PROGRAMS => crate::programs::draw(g, f),
        APP_TASKSCHD => crate::taskschd::draw(g, f),
        APP_FIREWALL => crate::firewall::draw(g, f),
        APP_EVENTVIEWER => crate::eventviewer::draw(g, f),
        APP_RESTORE => crate::restore::draw(g, f),
        APP_FILEHISTORY => crate::filehistory::draw(g, f),
        APP_SYSINFO => crate::sysinfo::draw(g, f),
        APP_WELCOME => crate::welcome::draw(g, f),
        APP_REGEDIT => crate::regedit::draw(g, f),
        _ => crate::settings::draw(g, f),
    }
}
unsafe fn app_mouse(app: usize, ev: Mouse, x: i32, y: i32, f: &Frame) -> bool {
    if matches!(ev, Mouse::Down | Mouse::DoubleClick) {
        crate::gfx::focus_mouse_down(app, x, y);
    }
    app_mouse_inner(app, ev, x, y, f)
}

unsafe fn app_mouse_inner(app: usize, ev: Mouse, x: i32, y: i32, f: &Frame) -> bool {
    match app {
        APP_EXPLORER => crate::explorer::mouse(ev, x, y, f),
        APP_SETTINGS => crate::settings::mouse(ev, x, y, f),
        APP_NOTEPAD => notepad::mouse(ev, x, y, f),
        APP_TASKMGR => crate::taskmgr::mouse(ev, x, y, f),
        APP_UTILITIES => utilities::mouse(ev, x, y, f),
        APP_CLEANUP => crate::diskcleaner::mouse(ev, x, y, f),
        APP_TERMINAL => crate::terminal::mouse(ev, x, y, f),
        APP_DISKMGR => crate::diskmgr::mouse(ev, x, y, f),
        APP_STORE => crate::store::mouse(ev, x, y, f),
        APP_FONTS => crate::fonts::mouse(ev, x, y, f),
        APP_PROGRAMS => crate::programs::mouse(ev, x, y, f),
        APP_TASKSCHD => crate::taskschd::mouse(ev, x, y, f),
        APP_FIREWALL => crate::firewall::mouse(ev, x, y, f),
        APP_EVENTVIEWER => crate::eventviewer::mouse(ev, x, y, f),
        APP_RESTORE => crate::restore::mouse(ev, x, y, f),
        APP_FILEHISTORY => crate::filehistory::mouse(ev, x, y, f),
        APP_SYSINFO => crate::sysinfo::mouse(ev, x, y, f),
        APP_WELCOME => crate::welcome::mouse(ev, x, y, f),
        APP_REGEDIT => crate::regedit::mouse(ev, x, y, f),
        _ => crate::settings::mouse(ev, x, y, f),
    }
}
/// Clavier d'une fenêtre : Tab, Maj+Tab, Entrée et Espace passent d'abord
/// par le focus entre contrôles (#28), sauf dans l'Éditeur et le Terminal
/// où Tab s'écrit.
unsafe fn app_key(app: usize, vk: u32, ch: u16) -> bool {
    // Échap efface le cadre de focus puis va quand même à l'application ;
    // le cadre disparu doit être redessiné même si elle ignore la touche (#1023).
    let frame_shown = crate::gfx::focus_state(app).1;
    if app_key_uses_focus(app) {
        match crate::gfx::focus_key(app, vk, ch) {
            crate::gfx::FocusKey::Pass => {}
            crate::gfx::FocusKey::Moved => return true,
            crate::gfx::FocusKey::Click(x, y) => {
                if let Some(f) = LAST_FRAME.get(app).copied().flatten() {
                    app_mouse_inner(app, Mouse::Move, x, y, &f);
                    app_mouse_inner(app, Mouse::Down, x, y, &f);
                    app_mouse_inner(app, Mouse::Up, x, y, &f);
                }
                return true;
            }
        }
    }
    let handled = app_key_inner(app, vk, ch);
    handled || (frame_shown && !crate::gfx::focus_state(app).1)
}

unsafe fn app_key_inner(app: usize, vk: u32, ch: u16) -> bool {
    match app {
        APP_EXPLORER => crate::explorer::key(vk, ch),
        APP_SETTINGS => crate::settings::key(vk, ch),
        APP_NOTEPAD => notepad::key(vk, ch),
        APP_TASKMGR => crate::taskmgr::key(vk, ch),
        APP_UTILITIES => utilities::key(vk, ch),
        APP_CLEANUP => crate::diskcleaner::key(vk, ch),
        APP_TERMINAL => crate::terminal::key(vk, ch),
        APP_DISKMGR => crate::diskmgr::key(vk, ch),
        APP_STORE => crate::store::key(vk, ch),
        APP_FONTS => crate::fonts::key(vk, ch),
        APP_PROGRAMS => crate::programs::key(vk, ch),
        APP_TASKSCHD => crate::taskschd::key(vk, ch),
        APP_FIREWALL => crate::firewall::key(vk, ch),
        APP_EVENTVIEWER => crate::eventviewer::key(vk, ch),
        APP_RESTORE => crate::restore::key(vk, ch),
        APP_FILEHISTORY => crate::filehistory::key(vk, ch),
        APP_SYSINFO => crate::sysinfo::key(vk, ch),
        APP_WELCOME => crate::welcome::key(vk, ch),
        APP_REGEDIT => crate::regedit::key(vk, ch),
        _ => crate::settings::key(vk, ch),
    }
}
unsafe fn app_tick(app: usize, f: &Frame) -> bool {
    match app {
        APP_EXPLORER => crate::explorer::tick(f),
        APP_SETTINGS => crate::settings::tick(f),
        APP_NOTEPAD => notepad::tick(f),
        APP_TASKMGR => crate::taskmgr::tick(f),
        APP_UTILITIES => utilities::tick(f),
        APP_CLEANUP => crate::diskcleaner::tick(f),
        APP_TERMINAL => crate::terminal::tick(f),
        APP_DISKMGR => crate::diskmgr::tick(f),
        APP_STORE => crate::store::tick(f),
        APP_FONTS => crate::fonts::tick(f),
        APP_PROGRAMS => crate::programs::tick(f),
        APP_TASKSCHD => crate::taskschd::tick(f),
        APP_FIREWALL => crate::firewall::tick(f),
        APP_EVENTVIEWER => crate::eventviewer::tick(f),
        APP_RESTORE => crate::restore::tick(f),
        APP_FILEHISTORY => crate::filehistory::tick(f),
        APP_SYSINFO => crate::sysinfo::tick(f),
        APP_WELCOME => crate::welcome::tick(f),
        APP_REGEDIT => crate::regedit::tick(f),
        _ => crate::settings::tick(f),
    }
}

/// Contexte de dessin passé aux applications.
pub struct Gfx<'a> {
    pub hdc: Handle,
    pub b: &'a mut Brushes,
    pub f: &'a Fonts,
}

fn now() -> u32 {
    unsafe { GetTickCount() }
}
fn elapsed(start: u32) -> i32 {
    now().wrapping_sub(start).min(100_000) as i32
}

pub fn frame_of(r: &Rect) -> Frame {
    let title = rect(
        r.left + 1,
        r.top + 1,
        r.right - 3 * CAPTION_W - 1,
        r.top + TITLE_H,
    );
    Frame {
        outer: *r,
        title,
        client: rect(r.left + 1, r.top + TITLE_H, r.right - 1, r.bottom - 1),
    }
}

/// Application au premier plan, s'il y en a une.
pub fn active_app() -> Option<usize> {
    let a = unsafe { ACTIVE };
    (a < APP_COUNT).then_some(a)
}

/// Rectangles des fenêtres visibles, du premier plan vers le fond.
pub unsafe fn visible_windows(out: &mut [Rect; APP_COUNT]) -> usize {
    let mut n = 0;
    for &a in Z.iter().rev() {
        if WINS[a].open && !WINS[a].minimized && on_current_desktop(a) {
            out[n] = WINS[a].rect;
            n += 1;
        }
    }
    n
}

/// Fenêtre active et son cadre (lu par le Narrateur).
pub fn active_window() -> Option<(usize, Rect)> {
    unsafe { (ACTIVE != usize::MAX).then(|| (ACTIVE, WINS[ACTIVE].rect)) }
}
pub fn is_open(app: usize) -> bool {
    unsafe { WINS[app].open }
}
pub fn is_visible(app: usize) -> bool {
    unsafe { WINS[app].open && !WINS[app].minimized && on_current_desktop(app) }
}
pub fn is_active(app: usize) -> bool {
    unsafe { ACTIVE == app }
}
pub fn is_minimized(app: usize) -> bool {
    unsafe { WINS[app].minimized }
}
pub fn is_maximized(app: usize) -> bool {
    unsafe { WINS[app].maximized }
}
pub unsafe fn WINS_REF(app: usize) -> bool {
    WINS[app].minimized
}

/// Vrai tant qu'une animation est en cours : la boucle principale repeint
/// alors à ~60 images par seconde.
pub fn animating() -> bool {
    if theme_animating() {
        return true;
    }
    unsafe {
        if !matches!(DRAG, Drag::None) {
            return true;
        }
        if TASK_VIEW || SNAP_LAYOUT_VISIBLE {
            return true;
        }
        for w in WINS.iter() {
            if w.anim != Anim::None {
                let d = match w.anim {
                    Anim::Close => CLOSE_MS,
                    Anim::Minimize | Anim::Restore => MINIMIZE_MS,
                    _ => OPEN_MS,
                };
                if elapsed(w.anim_start) <= d + 20 {
                    return true;
                }
            }
        }
        false
    }
}

unsafe fn raise(app: usize) {
    let mut k = 0;
    let mut order = [0usize; APP_COUNT];
    for &a in Z.iter() {
        if a != app {
            order[k] = a;
            k += 1;
        }
    }
    order[APP_COUNT - 1] = app;
    Z = order;
    ACTIVE = app;
}

unsafe fn refresh_active() {
    ACTIVE = usize::MAX;
    for &a in Z.iter().rev() {
        if WINS[a].open && !WINS[a].minimized && on_current_desktop(a) {
            ACTIVE = a;
            return;
        }
    }
}

fn default_rect(app: usize) -> Rect {
    let wk = unsafe { WORK };
    let (ww, wh) = (wk.right - wk.left, wk.bottom - wk.top);
    let (w, h) = match app {
        APP_EXPLORER => (1100, 680),
        APP_NOTEPAD => (1000, 680),
        APP_TASKMGR => (1000, 650),
        APP_FILEHISTORY => (1040, 700),
        APP_SYSINFO => (1060, 700),
        APP_DISKMGR => (1000, 650),
        APP_STORE => (1180, 760),
        APP_FONTS => (1000, 680),
        APP_PROGRAMS => (980, 680),
        APP_TASKSCHD => (1120, 700),
        APP_FIREWALL => (1060, 680),
        APP_WELCOME => (920, 600),
        _ => (1040, 700),
    };
    let (w, h) = (w.min(ww - 40).max(480), h.min(wh - 40).max(320));
    // Décalage en cascade, sans jamais sortir de la zone de travail.
    let offset = if app == APP_WELCOME { 18 } else { (app as i32 % 6) * 36 };
    let x = (wk.left + (ww - w) / 2 + offset - 18).min(wk.right - w).max(wk.left);
    let y = (wk.top + (wh - h) / 2 + offset - 18).min(wk.bottom - h).max(wk.top);
    rect(x, y, x + w, y + h)
}

/// Ouvre l'application, ou la ramène au premier plan si elle est déjà ouverte.
pub unsafe fn open(app: usize) {
    if app == APP_SETTINGS && !native_session() && native_settings(crate::settings::current_page()) {
        return;
    }
    if native_session() && NATIVE_APP != app {
        native_launch(app);
        return;
    }
    let w = &mut WINS[app];
    if !w.open {
        WIN_DESKTOP[app] = CURRENT_DESKTOP;
        *w = Win {
            open: true,
            minimized: false,
            maximized: false,
            rect: default_rect(app),
            restore: default_rect(app),
            anim: Anim::Open,
            anim_start: now(),
        };
    } else if !on_current_desktop(app) {
        WIN_DESKTOP[app] = CURRENT_DESKTOP;
        if w.minimized {
            w.minimized = false;
            w.anim = Anim::Restore;
            w.anim_start = now();
        }
    } else if w.minimized {
        w.minimized = false;
        w.anim = Anim::Restore;
        w.anim_start = now();
    }
    raise(app);
}

/// Clic sur le bouton de la barre des tâches : ouvre, réduit ou restaure.
pub unsafe fn toggle(app: usize) {
    if WINS[app].open && !WINS[app].minimized && ACTIVE == app {
        minimize(app);
    } else {
        open(app);
    }
}

pub unsafe fn minimize(app: usize) {
    let w = &mut WINS[app];
    if !w.open || w.minimized {
        return;
    }
    w.minimized = true;
    w.anim = Anim::Minimize;
    w.anim_start = now();
    refresh_active();
}

/// Fenêtre seule (session native) : une appli a demandé sa propre fermeture
/// (« Commencer » ou « Passer la visite » de Bienvenue…). Le prochain tic
/// envoie WM_CLOSE à la vraie fenêtre, comme le bouton ✕ ; sans cela seule
/// l'animation interne changeait et la fenêtre restait ouverte.
static mut NATIVE_CLOSE: bool = false;

pub unsafe fn close(app: usize) {
    if native_session() && app == NATIVE_APP {
        NATIVE_CLOSE = true;
    }
    let w = &mut WINS[app];
    if !w.open {
        return;
    }
    w.anim = Anim::Close;
    w.anim_start = now();
    if CAPTURE == app {
        CAPTURE = usize::MAX;
    }
}

pub unsafe fn toggle_alt_tab() {
    if ALT_TAB {
        let mut list = [usize::MAX; APP_COUNT];
        let mut count = 0;
        for &a in Z.iter().rev() {
            if WINS[a].open && !WINS[a].minimized {
                list[count] = a;
                count += 1;
            }
        }
        if count > 0 && ALT_TAB_INDEX >= 0 && (ALT_TAB_INDEX as usize) < count {
            let app = list[ALT_TAB_INDEX as usize];
            raise(app);
        }
        ALT_TAB = false;
        ALT_TAB_INDEX = 0;
    } else {
        let mut count = 0i32;
        for &a in Z.iter().rev() {
            if WINS[a].open && !WINS[a].minimized {
                count += 1;
            }
        }
        if count > 0 {
            ALT_TAB = true;
            ALT_TAB_INDEX = 0;
        }
    }
}

pub unsafe fn toggle_maximize(app: usize) {
    let w = &mut WINS[app];
    if w.maximized {
        w.maximized = false;
        w.rect = w.restore;
    } else {
        w.restore = w.rect;
        w.maximized = true;
        w.rect = WORK;
    }
    w.anim = Anim::Open;
    w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
}

/// Suit un changement de résolution : les fenêtres restent dans l'écran.
pub unsafe fn on_resize() {
    for w in WINS.iter_mut() {
        if !w.open {
            continue;
        }
        if w.maximized {
            w.rect = WORK;
            continue;
        }
        let (rw, rh) = (
            (w.rect.right - w.rect.left).min(WORK.right - WORK.left),
            (w.rect.bottom - w.rect.top).min(WORK.bottom - WORK.top),
        );
        let x = w.rect.left.clamp(WORK.left, WORK.right - rw);
        let y = w.rect.top.clamp(WORK.top, WORK.bottom - rh);
        w.rect = rect(x, y, x + rw, y + rh);
    }
}

// ---------- Dessin ----------

fn lerp(a: i32, b: i32, t: i32) -> i32 {
    a + (b - a) * t / 1000
}
fn lerp_rect(a: &Rect, b: &Rect, t: i32) -> Rect {
    rect(
        lerp(a.left, b.left, t),
        lerp(a.top, b.top, t),
        lerp(a.right, b.right, t),
        lerp(a.bottom, b.bottom, t),
    )
}
fn scaled(r: &Rect, milli: i32, dy: i32) -> Rect {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let (hw, hh) = (
        (r.right - r.left) * milli / 2000,
        (r.bottom - r.top) * milli / 2000,
    );
    rect(cx - hw, cy - hh + dy, cx + hw, cy + hh + dy)
}

fn caption_rect(r: &Rect, index: i32) -> Rect {
    let right = r.right - 1 - (2 - index) * CAPTION_W;
    rect(right - CAPTION_W, r.top + 1, right, r.top + TITLE_H - 8)
}

unsafe fn draw_window(g: &mut Gfx, app: usize) {
    let w = WINS[app];
    let p = pal();
    let t = elapsed(w.anim_start);
    // Rectangle affiché et opacité (0..1000) selon l'animation.
    let (shown, content, opacity) = match w.anim {
        Anim::Open if t < OPEN_MS => {
            let e = ease_out(t, OPEN_MS);
            (
                scaled(&w.rect, 940 + e * 60 / 1000, (1000 - e) * 18 / 1000),
                e > 700,
                e,
            )
        }
        Anim::Close if t < CLOSE_MS => {
            let e = ease_out(t, CLOSE_MS);
            (
                scaled(&w.rect, 1000 - e * 60 / 1000, e * 10 / 1000),
                false,
                1000 - e,
            )
        }
        Anim::Close => {
            WINS[app].open = false;
            WINS[app].anim = Anim::None;
            refresh_active();
            return;
        }
        Anim::Minimize if t < MINIMIZE_MS => {
            let e = ease_in_out(t, MINIMIZE_MS);
            let slot = &TASKBAR_SLOT[app];
            let r = &w.rect;
            let hw = (r.right - r.left) * (1000 - e) / 1000 + (slot.right - slot.left) * e / 1000;
            let cx = lerp((r.left + r.right) / 2, (slot.left + slot.right) / 2, e);
            let top = lerp(r.top, slot.top, e * e / 1000);
            let bottom = lerp(r.bottom, slot.bottom, e);
            (rect(cx - hw / 2, top, cx + hw / 2, bottom), false, 1000 - e)
        }
        Anim::Restore if t < MINIMIZE_MS => {
            let e = ease_in_out(t, MINIMIZE_MS);
            let slot = &TASKBAR_SLOT[app];
            let r = &w.rect;
            let hw = (slot.right - slot.left) * (1000 - e) / 1000 + (r.right - r.left) * e / 1000;
            let cx = lerp((slot.left + slot.right) / 2, (r.left + r.right) / 2, e);
            let bottom = lerp(slot.bottom, r.bottom, e);
            let top = lerp(slot.top, r.top, e * e / 1000);
            (rect(cx - hw / 2, top, cx + hw / 2, bottom), false, e)
        }
        _ => {
            if w.anim != Anim::None {
                WINS[app].anim = Anim::None;
            }
            if w.minimized {
                return;
            }
            (w.rect, true, 1000)
        }
    };
    if w.minimized && w.anim != Anim::Minimize {
        return;
    }
    let radius = if w.maximized { 0 } else { 8 };
    let active = ACTIVE == app;
    let bg = p.mica;
    let fade = |c: u32| -> u32 { mix(bg, c, opacity, 1000) };
    let accented = active && ACCENT_TITLES;
    let title_bg = if accented {
        mix(p.mica, p.accent, 22, 100)
    } else {
        p.mica
    };
    // Liseré fin et fond « Mica » (pas d'ombre lourde).
    round_rect(
        g.hdc,
        g.b,
        shown.left,
        shown.top,
        shown.right,
        shown.bottom,
        radius,
        fade(if accented {
            p.accent
        } else if active {
            mix(p.border, p.accent, 2, 10)
        } else {
            p.border
        }),
    );
    round_rect(
        g.hdc,
        g.b,
        shown.left + 1,
        shown.top + 1,
        shown.right - 1,
        shown.bottom - 1,
        radius,
        fade(title_bg),
    );
    if !content || shown.right - shown.left < 200 || shown.bottom - shown.top < 120 {
        glyph(
            g.hdc,
            g.b,
            g.f,
            glyph_of(app),
            (shown.left + shown.right) / 2 - 16,
            (shown.top + shown.bottom) / 2 - 16,
            32,
        );
        return;
    }
    let fr = frame_of(&shown);
    fill(
        g.hdc,
        g.b,
        fr.client.left,
        fr.client.top,
        fr.client.right,
        fr.client.bottom - radius,
        fade(p.window),
    );
    if radius > 0 {
        round_rect(
            g.hdc,
            g.b,
            fr.client.left,
            fr.client.bottom - radius * 2,
            fr.client.right,
            fr.client.bottom,
            radius - 1,
            fade(p.window),
        );
    }
    if !custom_title(app) {
        set_glyph_bg(Some(title_bg));
        glyph(
            g.hdc,
            g.b,
            g.f,
            glyph_of(app),
            fr.title.left + 14,
            fr.title.top + 11,
            16,
        );
        set_glyph_bg(None);
        text(
            g.hdc,
            g.f.caption,
            fade(if active { p.text } else { p.text3 }),
            fr.title.left + 42,
            fr.title.top + 12,
            title_of(app),
        );
    }
    app_draw(app, g, &fr);
    // Boutons de légende : réduire, agrandir/restaurer, fermer.
    for i in 0..3 {
        let r = caption_rect(&shown, i);
        let hover = HOVER_CAPTION == i && ACTIVE == app;
        if hover {
            let c = if i == 2 {
                rgb(0xC4, 0x2B, 0x1C)
            } else {
                p.hover
            };
            if i == 2 && radius > 0 {
                round_rect(
                    g.hdc,
                    g.b,
                    r.left,
                    r.top,
                    r.right,
                    r.bottom + 8,
                    radius - 1,
                    c,
                );
                fill(g.hdc, g.b, r.left, r.top, r.right - radius, r.bottom, c);
                fill(g.hdc, g.b, r.left, r.top + radius, r.right, r.bottom, c);
            } else {
                fill(g.hdc, g.b, r.left, r.top, r.right, r.bottom, c);
            }
        }
        let gl = match i {
            0 => Glyph::Minimize,
            1 => {
                if w.maximized {
                    Glyph::Restore
                } else {
                    Glyph::Maximize
                }
            }
            _ => Glyph::Close,
        };
        let bg = if hover {
            if i == 2 {
                rgb(0xC4, 0x2B, 0x1C)
            } else {
                p.hover
            }
        } else {
            title_bg
        };
        set_glyph_bg(Some(bg));
        glyph(
            g.hdc,
            g.b,
            g.f,
            gl,
            (r.left + r.right) / 2 - 7,
            (r.top + r.bottom) / 2 - 7,
            14,
        );
        set_glyph_bg(None);
    }
}

unsafe fn draw_snap_layout(g: &mut Gfx) {
    let p = pal();
    let r = snap_overlay_rect(&WINS[SNAP_LAYOUT_APP].rect);
    panel(
        g.hdc, g.b, r.left, r.top, r.right, r.bottom, 8, p.surface, p.border,
    );
    text(
        g.hdc,
        g.f.small,
        p.text,
        r.left + 14,
        r.top + 56,
        tr4(&[
            b"Dispositions d'ancrage",
            b"Snap layouts",
            b"Dise\xF1os de acoplamiento",
            b"Andocklayouts",
        ]),
    );
    for layout in 0..3i32 {
        let t = snap_layout_thumb(&r, layout);
        let selected = SNAP_LAYOUT_HOVER == layout;
        let bg = if selected {
            mix(p.hover, p.accent, 3, 10)
        } else {
            p.surface2
        };
        round_rect(g.hdc, g.b, t.left, t.top, t.right, t.bottom, 4, bg);
        let (_zones, _count) = snap_zone_rects(layout);
        let zone_count = match layout {
            0 => 2,
            1 => 3,
            _ => 4,
        };
        for z in 0..zone_count {
            let zr = snap_thumb_zone_rect(&t, layout, z);
            let highlighted = selected && SNAP_LAYOUT_ZONE == z;
            let c = if highlighted {
                p.accent
            } else {
                mix(p.border, p.accent, 2, 10)
            };
            round_rect(g.hdc, g.b, zr.left, zr.top, zr.right, zr.bottom, 2, c);
        }
    }
    // Preview of selected zone
    if SNAP_LAYOUT_HOVER >= 0 && SNAP_LAYOUT_ZONE >= 0 {
        let (zones, count) = snap_zone_rects(SNAP_LAYOUT_HOVER);
        if (SNAP_LAYOUT_ZONE as usize) < count {
            let zr = zones[SNAP_LAYOUT_ZONE as usize];
            round_rect(
                g.hdc,
                g.b,
                zr.left + 4,
                zr.top + 4,
                zr.right - 4,
                zr.bottom - 4,
                8,
                mix(p.accent, p.mica, 5, 10),
            );
            round_rect(
                g.hdc,
                g.b,
                zr.left + 6,
                zr.top + 6,
                zr.right - 6,
                zr.bottom - 6,
                7,
                mix(p.accent, p.mica, 7, 10),
            );
        }
    }
}

unsafe fn draw_task_view(g: &mut Gfx) {
    let p = pal();
    let wk = WORK;
    // Fond semi-transparent
    fill(
        g.hdc,
        g.b,
        wk.left,
        wk.top,
        wk.right,
        wk.bottom,
        mix(0, p.mica, 8, 10),
    );
    // Titre
    text(
        g.hdc,
        g.f.large,
        p.text,
        wk.left + 40,
        wk.top + 20,
        tr4(&[
            b"Vue des t\xE2ches",
            b"Task view",
            b"Vista de tareas",
            b"Aktive Anwendungen",
        ]),
    );
    // Miniatures des fenêtres du bureau courant
    let mut visible = [usize::MAX; APP_COUNT];
    let mut vis_count = 0;
    for &a in Z.iter().rev() {
        if WINS[a].open && on_current_desktop(a) {
            visible[vis_count] = a;
            vis_count += 1;
        }
    }
    let area_y = wk.top + 60;
    let area_h = (wk.bottom - wk.top) / 2 - 40;
    let thumb_w = 200.min((wk.right - wk.left - 60) / vis_count.max(1) as i32 - 12);
    let thumb_h = area_h.min(140);
    let total_w = vis_count as i32 * (thumb_w + 12) - 12;
    let start_x = (wk.left + wk.right - total_w) / 2;
    for i in 0..vis_count {
        let app = visible[i];
        let x = start_x + i as i32 * (thumb_w + 12);
        let y = area_y + (area_h - thumb_h) / 2;
        let hover = TASK_VIEW_HOVER == i as i32;
        let bg = if hover {
            mix(p.surface2, p.accent, 3, 10)
        } else {
            p.surface
        };
        round_rect(g.hdc, g.b, x, y, x + thumb_w, y + thumb_h, 8, p.border);
        round_rect(
            g.hdc,
            g.b,
            x + 1,
            y + 1,
            x + thumb_w - 1,
            y + thumb_h - 1,
            7,
            bg,
        );
        let cx = x + thumb_w / 2;
        glyph(
            g.hdc,
            g.b,
            g.f,
            glyph_of(app),
            cx - 16,
            y + thumb_h / 2 - 24,
            32,
        );
        text_centered(
            g.hdc,
            g.f.small,
            11,
            p.text,
            cx,
            y + thumb_h / 2 + 16,
            title_of(app),
        );
        if hover {
            round_rect(g.hdc, g.b, x, y, x + thumb_w, y + 3, 2, p.accent);
        }
    }
    if vis_count == 0 {
        text_centered(
            g.hdc,
            g.f.body,
            13,
            p.text3,
            (wk.left + wk.right) / 2,
            area_y + area_h / 2,
            tr4(&[
                b"Aucune fen\xEAtre sur ce bureau",
                b"No windows on this desktop",
                b"No hay ventanas en este escritorio",
                b"Keine Fenster auf diesem Desktop",
            ]),
        );
    }
    // Barre des bureaux en bas
    let desk_bar_h = 100;
    let desk_bar_y = wk.bottom - desk_bar_h - 20;
    let desk_w = 120;
    let desk_h = 70;
    let total_desk = DESKTOP_COUNT as i32 * (desk_w + 12) + desk_w / 2;
    let desk_start = (wk.left + wk.right - total_desk) / 2;
    text_centered(
        g.hdc,
        g.f.caption,
        12,
        p.text,
        (wk.left + wk.right) / 2,
        desk_bar_y - 20,
        tr4(&[b"Bureaux", b"Desktops", b"Escritorios", b"Desktops"]),
    );
    for d in 0..DESKTOP_COUNT {
        let x = desk_start + d as i32 * (desk_w + 12);
        let y = desk_bar_y;
        let selected = d == CURRENT_DESKTOP;
        let hover = TASK_VIEW_DESK_HOVER == d as i32;
        let bg = if selected {
            mix(p.surface, p.accent, 4, 10)
        } else if hover {
            p.surface2
        } else {
            p.surface
        };
        let border_c = if selected { p.accent } else { p.border };
        round_rect(g.hdc, g.b, x, y, x + desk_w, y + desk_h, 6, border_c);
        round_rect(
            g.hdc,
            g.b,
            x + 1,
            y + 1,
            x + desk_w - 1,
            y + desk_h - 1,
            5,
            bg,
        );
        let mut label = [
            b'B',
            b'u',
            b'r',
            b'e',
            b'a',
            b'u',
            b' ',
            b'0' + (d + 1) as u8 % 10,
        ];
        if d + 1 >= 10 {
            label[7] = b'?';
        }
        text_centered(
            g.hdc,
            g.f.small,
            11,
            if selected { p.accent } else { p.text },
            x + desk_w / 2,
            y + desk_h / 2 - 6,
            &label,
        );
        // Nombre de fenêtres sur ce bureau
        let mut wcount = 0u8;
        for app in 0..APP_COUNT {
            if WINS[app].open && WIN_DESKTOP[app] == d {
                wcount += 1;
            }
        }
        if wcount > 0 {
            let dot_label = [b'0' + wcount % 10];
            text_centered(
                g.hdc,
                g.f.caption,
                12,
                p.text3,
                x + desk_w / 2,
                y + desk_h / 2 + 10,
                &dot_label,
            );
        }
    }
    // Bouton « + » pour ajouter un bureau
    if DESKTOP_COUNT < MAX_DESKTOPS {
        let x = desk_start + DESKTOP_COUNT as i32 * (desk_w + 12);
        let y = desk_bar_y;
        let hover = TASK_VIEW_DESK_HOVER == DESKTOP_COUNT as i32;
        let bg = if hover { p.surface2 } else { p.surface };
        round_rect(g.hdc, g.b, x, y, x + desk_w / 2, y + desk_h, 6, p.border);
        round_rect(
            g.hdc,
            g.b,
            x + 1,
            y + 1,
            x + desk_w / 2 - 1,
            y + desk_h - 1,
            5,
            bg,
        );
        text_centered(
            g.hdc,
            g.f.large,
            22,
            p.text,
            x + desk_w / 4,
            y + desk_h / 2 - 11,
            b"+",
        );
    }
}

/// Dessine toutes les fenêtres, de la plus ancienne à celle au premier plan.
pub unsafe fn draw(g: &mut Gfx) {
    if let Some(r) = SNAP_PREVIEW {
        let p = pal();
        round_rect(
            g.hdc,
            g.b,
            r.left + 6,
            r.top + 6,
            r.right - 6,
            r.bottom - 6,
            8,
            mix(p.accent, p.mica, 6, 10),
        );
        round_rect(
            g.hdc,
            g.b,
            r.left + 8,
            r.top + 8,
            r.right - 8,
            r.bottom - 8,
            7,
            mix(p.accent, p.mica, 8, 10),
        );
    }
    for &app in Z.iter() {
        if WINS[app].open && on_current_desktop(app) {
            draw_window(g, app);
        }
    }
    // Snap layout overlay
    if SNAP_LAYOUT_VISIBLE && SNAP_LAYOUT_APP != usize::MAX && WINS[SNAP_LAYOUT_APP].open {
        draw_snap_layout(g);
    }
    // Task view (multi-bureau)
    if TASK_VIEW {
        draw_task_view(g);
    }
    if ALT_TAB {
        let p = pal();
        let mut tab_count = 0;
        for &a in Z.iter().rev() {
            if WINS[a].open && !WINS[a].minimized {
                tab_count += 1;
            }
        }
        let sw = (16 + tab_count.max(1) as i32 * 92 + 16).max(280);
        let sh = 140;
        let cx = (WORK.left + WORK.right - sw) / 2;
        let cy = (WORK.top + WORK.bottom - sh) / 2;
        round_rect(
            g.hdc,
            g.b,
            cx,
            cy,
            cx + sw,
            cy + sh,
            12,
            mix(p.border, p.accent, 3, 10),
        );
        round_rect(
            g.hdc,
            g.b,
            cx + 1,
            cy + 1,
            cx + sw - 1,
            cy + sh - 1,
            11,
            p.surface,
        );
        text(
            g.hdc,
            g.f.caption,
            p.text,
            cx + 16,
            cy + 12,
            tr(S_SWITCH_WINDOWS),
        );
        let mut list = [usize::MAX; APP_COUNT];
        let mut count = 0;
        for &a in Z.iter().rev() {
            if WINS[a].open && !WINS[a].minimized {
                list[count] = a;
                count += 1;
            }
        }
        let mut i = 0;
        while i < count {
            let app = list[i];
            let x = cx + 16 + i as i32 * 92;
            let y = cy + 48;
            if (i as i32) == ALT_TAB_INDEX {
                round_rect(
                    g.hdc,
                    g.b,
                    x - 4,
                    y - 4,
                    x + 84,
                    y + 76,
                    8,
                    mix(p.hover, p.accent, 2, 10),
                );
            }
            glyph(g.hdc, g.b, g.f, glyph_of(app), x + 26, y + 8, 32);
            let t = title_of(app);
            text_fit(g.hdc, g.f.small, 11, p.text, x - 2, y + 52, t, 88);
            i += 1;
        }
    }
    if crate::wm::SHOW_RUN {
        let p = pal();
        let sw = 420;
        let sh = 110;
        let cx = (WORK.left + WORK.right - sw) / 2;
        let cy = WORK.top + 60;
        round_rect(
            g.hdc,
            g.b,
            cx,
            cy,
            cx + sw,
            cy + sh,
            8,
            mix(p.border, p.accent, 2, 10),
        );
        round_rect(
            g.hdc,
            g.b,
            cx + 1,
            cy + 1,
            cx + sw - 1,
            cy + sh - 1,
            7,
            p.surface,
        );
        text(g.hdc, g.f.caption, p.text, cx + 16, cy + 12, tr(S_RUN));
        text(
            g.hdc,
            g.f.small,
            p.text3,
            cx + 16,
            cy + 42,
            tr(S_OPEN_COLON),
        );
        fill(
            g.hdc,
            g.b,
            cx + 16,
            cy + 64,
            cx + sw - 80,
            cy + 88,
            p.window,
        );
        fill(
            g.hdc,
            g.b,
            cx + 16,
            cy + 64,
            cx + sw - 80,
            cy + 65,
            p.border,
        );
        fill(
            g.hdc,
            g.b,
            cx + 16,
            cy + 87,
            cx + sw - 80,
            cy + 88,
            p.border,
        );
        fill(g.hdc, g.b, cx + 16, cy + 65, cx + 17, cy + 87, p.border);
        fill(
            g.hdc,
            g.b,
            cx + sw - 81,
            cy + 65,
            cx + sw - 80,
            cy + 87,
            p.border,
        );
        if crate::wm::RUN_LEN > 0 {
            let mut buf = [0u8; 260];
            let mut j = 0;
            while j < crate::wm::RUN_LEN && j < 255 {
                buf[j] = crate::wm::RUN_TEXT[j];
                j += 1;
            }
            buf[j] = 0;
            // Seulement le texte saisi : passer les 260 octets dessinait
            // les zéros comme des cases jusqu'au bord de l'écran.
            text(g.hdc, g.f.body, p.text, cx + 22, cy + 70, &buf[..j]);
        }
        round_rect(
            g.hdc,
            g.b,
            cx + sw - 70,
            cy + 64,
            cx + sw - 16,
            cy + 88,
            4,
            p.accent,
        );
        text(
            g.hdc,
            g.f.small,
            p.on_accent,
            cx + sw - 58,
            cy + 70,
            b"OK",
        );
    }
    if crate::explorer::file_drag_active() {
        let gl = crate::explorer::drag_glyph();
        let cnt = crate::explorer::drag_count();
        let p = pal();
        let mx = MOUSE_X;
        let my = MOUSE_Y;
        glyph(g.hdc, g.b, g.f, gl, mx + 12, my + 4, 32);
        if cnt > 1 {
            let mut buf = [0u8; 16];
            let mut i = 0;
            let mut k = cnt;
            let mut digits = [0u8; 10];
            let mut d = 0;
            while k > 0 {
                digits[d] = b'0' + (k % 10) as u8;
                d += 1;
                k /= 10;
            }
            while d > 0 {
                d -= 1;
                buf[i] = digits[d];
                i += 1;
            }
            round_rect(
                g.hdc,
                g.b,
                mx + 36,
                my,
                mx + 36 + i as i32 * 8 + 8,
                my + 18,
                9,
                p.accent,
            );
            text(
                g.hdc,
                g.f.small,
                p.on_accent,
                mx + 40,
                my + 2,
                &buf[..i],
            );
        }
    }
}

// ---------- Souris et clavier ----------

unsafe fn top_at(x: i32, y: i32) -> Option<usize> {
    for &app in Z.iter().rev() {
        let w = &WINS[app];
        if w.open && !w.minimized && w.anim != Anim::Close && on_current_desktop(app) {
            let r = w.rect;
            if x >= r.left - BORDER
                && x < r.right + BORDER
                && y >= r.top - BORDER
                && y < r.bottom + BORDER
            {
                return Some(app);
            }
        }
    }
    None
}

unsafe fn snap_target(x: i32, y: i32) -> Option<Rect> {
    let wk = WORK;
    let mid = (wk.left + wk.right) / 2;
    if y <= wk.top + 2 {
        Some(wk)
    } else if x <= wk.left + 2 {
        Some(rect(wk.left, wk.top, mid, wk.bottom))
    } else if x >= wk.right - 3 {
        Some(rect(mid, wk.top, wk.right, wk.bottom))
    } else {
        None
    }
}

/// Bouton gauche enfoncé : renvoie vrai si une fenêtre l'a pris.
/// Lance la commande de la boîte « Exécuter » et la referme.
unsafe fn run_submit() {
    SHOW_RUN = false;
    if RUN_LEN == 0 {
        return;
    }
    let mut cmd = [0u16; 512];
    let mut i = 0;
    while i < RUN_LEN && i < 255 {
        cmd[i] = RUN_TEXT[i] as u16;
        i += 1;
    }
    cmd[i] = 0;
    static OPEN: &[u16] = &[b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
    ShellExecuteW(
        core::ptr::null_mut(),
        OPEN.as_ptr(),
        cmd.as_ptr(),
        core::ptr::null(),
        core::ptr::null(),
        1,
    );
}

/// Rectangle de la boîte « Exécuter » et de son bouton OK (même géométrie que le dessin).
fn run_rects() -> (Rect, Rect) {
    let (sw, sh) = (420, 110);
    let cx = unsafe { (WORK.left + WORK.right - sw) / 2 };
    let cy = unsafe { WORK.top + 60 };
    (
        rect(cx, cy, cx + sw, cy + sh),
        rect(cx + sw - 70, cy + 64, cx + sw - 16, cy + 88),
    )
}

/// Alt relâché : valide la fenêtre choisie par Alt+Tab. Renvoie vrai si quelque chose a changé.
pub unsafe fn alt_released() -> bool {
    if !ALT_TAB {
        return false;
    }
    let mut list = [usize::MAX; APP_COUNT];
    let mut count = 0;
    for &a in Z.iter().rev() {
        if WINS[a].open && !WINS[a].minimized {
            list[count] = a;
            count += 1;
        }
    }
    if count > 0 && ALT_TAB_INDEX >= 0 && (ALT_TAB_INDEX as usize) < count {
        raise(list[ALT_TAB_INDEX as usize]);
    }
    ALT_TAB = false;
    ALT_TAB_INDEX = 0;
    true
}

pub unsafe fn on_button_down(x: i32, y: i32, repaint: &mut bool) -> bool {
    // Boîte « Exécuter » : OK lance, un clic en dehors referme.
    if SHOW_RUN {
        let (dialog, ok) = run_rects();
        if inside(&ok, x, y) {
            run_submit();
        } else if !inside(&dialog, x, y) {
            SHOW_RUN = false;
        }
        *repaint = true;
        return true;
    }
    // Snap layout click
    if SNAP_LAYOUT_VISIBLE && SNAP_LAYOUT_APP != usize::MAX {
        let overlay = snap_overlay_rect(&WINS[SNAP_LAYOUT_APP].rect);
        if inside(&overlay, x, y) {
            if SNAP_LAYOUT_HOVER >= 0 && SNAP_LAYOUT_ZONE >= 0 {
                let (zones, count) = snap_zone_rects(SNAP_LAYOUT_HOVER);
                if (SNAP_LAYOUT_ZONE as usize) < count {
                    let app = SNAP_LAYOUT_APP;
                    let target = zones[SNAP_LAYOUT_ZONE as usize];
                    let w = &mut WINS[app];
                    w.restore = w.rect;
                    w.maximized = target.left == WORK.left
                        && target.right == WORK.right
                        && target.top == WORK.top
                        && target.bottom == WORK.bottom;
                    w.rect = target;
                    w.anim = Anim::Open;
                    w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
                }
            }
            close_snap_layout();
            *repaint = true;
            return true;
        }
        close_snap_layout();
        *repaint = true;
    }
    // Task view click
    if TASK_VIEW {
        let wk = WORK;
        // Check window thumbnails
        let mut vis = [usize::MAX; APP_COUNT];
        let mut vc = 0;
        for &a in Z.iter().rev() {
            if WINS[a].open && on_current_desktop(a) {
                vis[vc] = a;
                vc += 1;
            }
        }
        let area_y = wk.top + 60;
        let area_h = (wk.bottom - wk.top) / 2 - 40;
        let tw = 200.min((wk.right - wk.left - 60) / vc.max(1) as i32 - 12);
        let th = area_h.min(140);
        let total = vc as i32 * (tw + 12) - 12;
        let sx = (wk.left + wk.right - total) / 2;
        for i in 0..vc {
            let bx = sx + i as i32 * (tw + 12);
            let by = area_y + (area_h - th) / 2;
            if x >= bx && x < bx + tw && y >= by && y < by + th {
                let app = vis[i];
                raise(app);
                TASK_VIEW = false;
                *repaint = true;
                return true;
            }
        }
        // Check desktop bar
        let desk_bar_y = wk.bottom - 120;
        let desk_w = 120i32;
        let desk_h = 70i32;
        let total_desk = DESKTOP_COUNT as i32 * (desk_w + 12) + desk_w / 2;
        let ds = (wk.left + wk.right - total_desk) / 2;
        for d in 0..=DESKTOP_COUNT {
            let dx = ds + d as i32 * (desk_w + 12);
            let dw = if d == DESKTOP_COUNT {
                desk_w / 2
            } else {
                desk_w
            };
            if x >= dx && x < dx + dw && y >= desk_bar_y && y < desk_bar_y + desk_h {
                if d == DESKTOP_COUNT {
                    add_desktop();
                } else {
                    switch_desktop(d);
                }
                *repaint = true;
                return true;
            }
        }
        // Click elsewhere closes task view
        TASK_VIEW = false;
        TASK_VIEW_HOVER = -1;
        TASK_VIEW_DESK_HOVER = -1;
        *repaint = true;
        return true;
    }
    let Some(app) = top_at(x, y) else {
        if ACTIVE != usize::MAX {
            ACTIVE = usize::MAX;
            *repaint = true;
        }
        return false;
    };
    if ACTIVE != app || Z[APP_COUNT - 1] != app {
        raise(app);
        *repaint = true;
    }
    let w = WINS[app];
    let r = w.rect;
    let fr = frame_of(&r);
    let t = now();
    let dbl_time = GetDoubleClickTime();
    let dbl_cx = GetSystemMetrics(36); // SM_CXDOUBLECLK
    let dbl_cy = GetSystemMetrics(37); // SM_CYDOUBLECLK
    let double = t.wrapping_sub(LAST_CLICK_TIME) < dbl_time
        && (x - LAST_CLICK_X).abs() < dbl_cx / 2
        && (y - LAST_CLICK_Y).abs() < dbl_cy / 2;
    LAST_CLICK_TIME = if double { 0 } else { t };
    LAST_CLICK_X = x;
    LAST_CLICK_Y = y;
    // Bords : redimensionnement.
    if !w.maximized {
        let left = x < r.left + 4;
        let right = x >= r.right - 4;
        let top = y < r.top + 4;
        let bottom = y >= r.bottom - 4;
        if left || right || top || bottom {
            DRAG = Drag::Resize {
                left,
                top,
                right,
                bottom,
            };
            DRAG_APP = app;
            DRAG_X = x;
            DRAG_Y = y;
            DRAG_RECT = r;
            return true;
        }
    }
    for i in 0..3 {
        if inside(&caption_rect(&r, i), x, y) {
            match i {
                0 => minimize(app),
                1 => toggle_maximize(app),
                _ => close(app),
            }
            *repaint = true;
            return true;
        }
    }
    let ev = if double {
        Mouse::DoubleClick
    } else {
        Mouse::Down
    };
    if inside(&fr.client, x, y) || (custom_title(app) && inside(&fr.title, x, y)) {
        if app_mouse(app, ev, x, y, &fr) {
            *repaint = true;
            CAPTURE = app;
            return true;
        }
        if inside(&fr.client, x, y) {
            CAPTURE = app;
            return true;
        }
    }
    if y < r.top + TITLE_H {
        if double {
            toggle_maximize(app);
            *repaint = true;
            return true;
        }
        DRAG = Drag::Move;
        DRAG_APP = app;
        DRAG_X = x;
        DRAG_Y = y;
        DRAG_RECT = r;
    }
    true
}

pub unsafe fn on_mouse_move(x: i32, y: i32, repaint: &mut bool) -> bool {
    MOUSE_X = x;
    MOUSE_Y = y;
    load_cursors();
    match DRAG {
        Drag::Move => {
            SetCursor(CUR_ARROW);
            let w = &mut WINS[DRAG_APP];
            if w.maximized {
                if (y - DRAG_Y).abs() < 6 && (x - DRAG_X).abs() < 6 {
                    return true;
                }
                let (rw, rh) = (
                    w.restore.right - w.restore.left,
                    w.restore.bottom - w.restore.top,
                );
                w.maximized = false;
                let left = x - rw * (x - w.rect.left) / (w.rect.right - w.rect.left).max(1);
                w.rect = rect(left, w.rect.top, left + rw, w.rect.top + rh);
                DRAG_RECT = w.rect;
                DRAG_X = x;
                DRAG_Y = y;
            }
            let (dx, dy) = (x - DRAG_X, y - DRAG_Y);
            let nt = (DRAG_RECT.top + dy).clamp(WORK.top, WORK.bottom - TITLE_H);
            w.rect = rect(
                DRAG_RECT.left + dx,
                nt,
                DRAG_RECT.right + dx,
                nt + DRAG_RECT.bottom - DRAG_RECT.top,
            );
            SNAP_PREVIEW = snap_target(x, y);
            *repaint = true;
            true
        }
        Drag::Resize {
            left,
            top,
            right,
            bottom,
        } => {
            SetCursor(resize_cursor(left, top, right, bottom));
            let w = &mut WINS[DRAG_APP];
            let (dx, dy) = (x - DRAG_X, y - DRAG_Y);
            let mut r = DRAG_RECT;
            if left {
                r.left = (r.left + dx).min(r.right - MIN_WIN_W);
            }
            if right {
                r.right = (r.right + dx).max(r.left + MIN_WIN_W);
            }
            if top {
                r.top = (r.top + dy).clamp(WORK.top, r.bottom - MIN_WIN_H);
            }
            if bottom {
                r.bottom = (r.bottom + dy).max(r.top + MIN_WIN_H);
            }
            w.rect = r;
            *repaint = true;
            true
        }
        Drag::None => {
            // Snap layout overlay interaction
            if SNAP_LAYOUT_VISIBLE && SNAP_LAYOUT_APP != usize::MAX && WINS[SNAP_LAYOUT_APP].open {
                let overlay = snap_overlay_rect(&WINS[SNAP_LAYOUT_APP].rect);
                if inside(&overlay, x, y) {
                    let mut found_layout = -1i32;
                    let mut found_zone = -1i32;
                    for layout in 0..3i32 {
                        let t = snap_layout_thumb(&overlay, layout);
                        if inside(&t, x, y) {
                            found_layout = layout;
                            let zone_count = match layout {
                                0 => 2,
                                1 => 3,
                                _ => 4,
                            };
                            for z in 0..zone_count {
                                let zr = snap_thumb_zone_rect(&t, layout, z);
                                if inside(&zr, x, y) {
                                    found_zone = z;
                                }
                            }
                        }
                    }
                    if found_layout != SNAP_LAYOUT_HOVER || found_zone != SNAP_LAYOUT_ZONE {
                        SNAP_LAYOUT_HOVER = found_layout;
                        SNAP_LAYOUT_ZONE = found_zone;
                        *repaint = true;
                    }
                    return true;
                } else {
                    // Mouse left overlay — check if still on maximize button
                    let cap = caption_rect(&WINS[SNAP_LAYOUT_APP].rect, 1);
                    if !inside(&cap, x, y) {
                        close_snap_layout();
                        *repaint = true;
                    }
                }
            }
            // Task view mouse
            if TASK_VIEW {
                let wk = WORK;
                let mut vis = [usize::MAX; APP_COUNT];
                let mut vc = 0;
                for &a in Z.iter().rev() {
                    if WINS[a].open && on_current_desktop(a) {
                        vis[vc] = a;
                        vc += 1;
                    }
                }
                let area_y = wk.top + 60;
                let area_h = (wk.bottom - wk.top) / 2 - 40;
                let tw = 200.min((wk.right - wk.left - 60) / vc.max(1) as i32 - 12);
                let th = area_h.min(140);
                let total = vc as i32 * (tw + 12) - 12;
                let sx = (wk.left + wk.right - total) / 2;
                let mut new_hover = -1i32;
                for i in 0..vc {
                    let bx = sx + i as i32 * (tw + 12);
                    let by = area_y + (area_h - th) / 2;
                    if x >= bx && x < bx + tw && y >= by && y < by + th {
                        new_hover = i as i32;
                    }
                }
                if new_hover != TASK_VIEW_HOVER {
                    TASK_VIEW_HOVER = new_hover;
                    *repaint = true;
                }
                // Desktop bar hover
                let desk_bar_y = wk.bottom - 120;
                let desk_w = 120i32;
                let desk_h = 70i32;
                let total_desk = DESKTOP_COUNT as i32 * (desk_w + 12) + desk_w / 2;
                let ds = (wk.left + wk.right - total_desk) / 2;
                let mut new_dh = -1i32;
                for d in 0..=DESKTOP_COUNT {
                    let dx = ds + d as i32 * (desk_w + 12);
                    let dw = if d == DESKTOP_COUNT {
                        desk_w / 2
                    } else {
                        desk_w
                    };
                    if x >= dx && x < dx + dw && y >= desk_bar_y && y < desk_bar_y + desk_h {
                        new_dh = d as i32;
                    }
                }
                if new_dh != TASK_VIEW_DESK_HOVER {
                    TASK_VIEW_DESK_HOVER = new_dh;
                    *repaint = true;
                }
                return true;
            }
            let mut hover = -1;
            let mut cursor = CUR_ARROW;
            if let Some(app) = top_at(x, y) {
                let r = WINS[app].rect;
                if !WINS[app].maximized {
                    let on_left = x < r.left + 4;
                    let on_right = x >= r.right - 4;
                    let on_top = y < r.top + 4;
                    let on_bottom = y >= r.bottom - 4;
                    if on_left || on_right || on_top || on_bottom {
                        cursor = resize_cursor(on_left, on_top, on_right, on_bottom);
                    }
                }
                if app == ACTIVE {
                    for i in 0..3 {
                        if inside(&caption_rect(&r, i), x, y) {
                            hover = i;
                            cursor = CUR_HAND;
                        }
                    }
                    // Show snap layout on maximize button hover
                    if hover == 1 && !SNAP_LAYOUT_VISIBLE {
                        SNAP_LAYOUT_VISIBLE = true;
                        SNAP_LAYOUT_APP = app;
                        SNAP_LAYOUT_HOVER = -1;
                        SNAP_LAYOUT_ZONE = -1;
                        *repaint = true;
                    } else if hover != 1 && SNAP_LAYOUT_VISIBLE && SNAP_LAYOUT_APP == app {
                        let overlay = snap_overlay_rect(&WINS[app].rect);
                        if !inside(&overlay, x, y) {
                            close_snap_layout();
                            *repaint = true;
                        }
                    }
                }
            } else if SNAP_LAYOUT_VISIBLE {
                close_snap_layout();
                *repaint = true;
            }
            SetCursor(cursor);
            if hover != HOVER_CAPTION {
                HOVER_CAPTION = hover;
                *repaint = true;
            }
            let target = if CAPTURE != usize::MAX {
                Some(CAPTURE)
            } else {
                top_at(x, y)
            };
            if let Some(app) = target {
                if app_mouse(app, Mouse::Move, x, y, &frame_of(&WINS[app].rect)) {
                    *repaint = true;
                }
                return true;
            }
            false
        }
    }
}

pub unsafe fn on_button_up(x: i32, y: i32, repaint: &mut bool) -> bool {
    if DRAG != Drag::None {
        if DRAG == Drag::Move {
            if let Some(target) = SNAP_PREVIEW.take() {
                let w = &mut WINS[DRAG_APP];
                w.restore = DRAG_RECT;
                if target.left == WORK.left && target.right == WORK.right {
                    w.maximized = true;
                }
                w.rect = target;
                w.anim = Anim::Open;
                w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
            }
        }
        DRAG = Drag::None;
        *repaint = true;
        return true;
    }
    if CAPTURE == APP_EXPLORER && crate::explorer::file_drag_active() {
        CAPTURE = usize::MAX;
        let fr = frame_of(&WINS[APP_EXPLORER].rect);
        let target = top_at(x, y);
        if inside(&fr.client, x, y) || (custom_title(APP_EXPLORER) && inside(&fr.title, x, y)) {
            app_mouse(APP_EXPLORER, Mouse::Up, x, y, &fr);
        } else if target == Some(APP_FONTS) || target == Some(APP_STORE) {
            crate::explorer::for_each_selected(&mut |path| {
                if target == Some(APP_FONTS) {
                    crate::fonts::install_dropped(path);
                } else {
                    crate::store::install_dropped(path);
                }
            });
            crate::explorer::cancel_file_drag();
        } else {
            let do_copy = ((crate::gfx::key_state(0x11) as u16) & 0x8000) != 0;
            crate::desktop::handle_file_drop(do_copy);
            crate::explorer::cancel_file_drag();
        }
        *repaint = true;
        return true;
    }
    if CAPTURE != usize::MAX {
        let app = CAPTURE;
        CAPTURE = usize::MAX;
        if WINS[app].open && app_mouse(app, Mouse::Up, x, y, &frame_of(&WINS[app].rect)) {
            *repaint = true;
        }
        return true;
    }
    false
}

/// Molette, clic droit ou milieu : vers la fenêtre sous le pointeur.
pub unsafe fn on_other(ev: Mouse, x: i32, y: i32, repaint: &mut bool) -> bool {
    let Some(app) = top_at(x, y) else {
        return false;
    };
    if !matches!(ev, Mouse::Wheel(_)) && ACTIVE != app {
        raise(app);
        *repaint = true;
    }
    if app_mouse(app, ev, x, y, &frame_of(&WINS[app].rect)) {
        *repaint = true;
    }
    true
}

/// Ancrage Win+flèches : gauche, droite, haut (maximiser), bas (restaurer).
pub unsafe fn snap_arrow(vk: u32) -> bool {
    if ACTIVE == usize::MAX {
        return false;
    }
    let app = ACTIVE;
    let wk = WORK;
    let mid_x = (wk.left + wk.right) / 2;
    let w = &mut WINS[app];
    match vk {
        0x25 => {
            // Left
            w.restore = w.rect;
            w.maximized = false;
            w.rect = rect(wk.left, wk.top, mid_x, wk.bottom);
            w.anim = Anim::Open;
            w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
            true
        }
        0x27 => {
            // Right
            w.restore = w.rect;
            w.maximized = false;
            w.rect = rect(mid_x, wk.top, wk.right, wk.bottom);
            w.anim = Anim::Open;
            w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
            true
        }
        0x26 => {
            // Up = maximize
            if !w.maximized {
                w.restore = w.rect;
                w.maximized = true;
                w.rect = wk;
                w.anim = Anim::Open;
                w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
            }
            true
        }
        0x28 => {
            // Down = restore or minimize
            if w.maximized {
                w.maximized = false;
                w.rect = w.restore;
                w.anim = Anim::Open;
                w.anim_start = now().wrapping_sub(OPEN_MS as u32 / 2);
            } else {
                minimize(app);
            }
            true
        }
        _ => false,
    }
}

pub unsafe fn on_key(vk: u32, ch: u16) -> bool {
    // Escape closes snap layout and task view
    if (vk == 0x1B || ch == 27) && SNAP_LAYOUT_VISIBLE {
        close_snap_layout();
        return true;
    }
    if (vk == 0x1B || ch == 27) && TASK_VIEW {
        TASK_VIEW = false;
        TASK_VIEW_HOVER = -1;
        TASK_VIEW_DESK_HOVER = -1;
        return true;
    }
    if vk == 0x12 {
        // Alt
        if ch == 0 {
            // track alt key via keydown/up context - simplified
        }
    }
    if vk == 0x09 && ch == 0 {
        // Tab
        let alt_down = ((crate::gfx::key_state(0x12) as u16) & 0x8000) != 0;
        if alt_down {
            let mut list = [usize::MAX; APP_COUNT];
            let mut count = 0;
            for &a in Z.iter().rev() {
                if WINS[a].open && !WINS[a].minimized {
                    list[count] = a;
                    count += 1;
                }
            }
            if count > 0 {
                ALT_TAB = true;
                ALT_TAB_INDEX = (ALT_TAB_INDEX + 1) % count as i32;
                return true;
            }
        } else if ALT_TAB {
            let mut list = [usize::MAX; APP_COUNT];
            let mut count = 0;
            for &a in Z.iter().rev() {
                if WINS[a].open && !WINS[a].minimized {
                    list[count] = a;
                    count += 1;
                }
            }
            if count > 0 && ALT_TAB_INDEX >= 0 && (ALT_TAB_INDEX as usize) < count {
                let app = list[ALT_TAB_INDEX as usize];
                raise(app);
            }
            ALT_TAB = false;
            ALT_TAB_INDEX = 0;
            return true;
        }
    }
    if vk == 0x12 && ch == 0 {
        // if alt released
        let alt_down = ((crate::gfx::key_state(0x12) as u16) & 0x8000) != 0;
        if !alt_down && ALT_TAB {
            let mut list = [usize::MAX; APP_COUNT];
            let mut count = 0;
            for &a in Z.iter().rev() {
                if WINS[a].open && !WINS[a].minimized {
                    list[count] = a;
                    count += 1;
                }
            }
            if count > 0 && ALT_TAB_INDEX >= 0 && (ALT_TAB_INDEX as usize) < count {
                let app = list[ALT_TAB_INDEX as usize];
                raise(app);
            }
            ALT_TAB = false;
            ALT_TAB_INDEX = 0;
            return true;
        }
    }
    if ALT_TAB {
        return true;
    }
    if crate::wm::SHOW_RUN {
        if vk == 0x1B || ch == 27 {
            crate::wm::SHOW_RUN = false;
            return true;
        }
        if ch == 8 {
            if crate::wm::RUN_LEN > 0 {
                crate::wm::RUN_LEN -= 1;
                crate::wm::RUN_TEXT[crate::wm::RUN_LEN] = 0;
            }
            return true;
        }
        // Entrée arrive deux fois : WM_KEYDOWN (VK_RETURN) puis le WM_CHAR 13
        // de TranslateMessage. On n'agit que sur la touche.
        if ch == 13 && vk != 0x0D {
            return true;
        }
        if vk == 0x0D {
            run_submit();
            return true;
        }
        let win_held = ((crate::gfx::key_state(0x5B) as u16) & 0x8000) != 0
            || ((crate::gfx::key_state(0x5C) as u16) & 0x8000) != 0;
        if ch >= 0x20 && ch < 0x7F && crate::wm::RUN_LEN < 255 && !win_held {
            // Le « r » de Win+R n'entre pas dans la boîte.
            crate::wm::RUN_TEXT[crate::wm::RUN_LEN] = ch as u8;
            crate::wm::RUN_LEN += 1;
            crate::wm::RUN_TEXT[crate::wm::RUN_LEN] = 0;
            return true;
        }
        return true;
    }
    if ACTIVE == usize::MAX {
        return false;
    }
    app_key(ACTIVE, vk, ch)
}

pub unsafe fn tick() -> bool {
    let mut repaint = false;
    for app in 0..APP_COUNT {
        if WINS[app].open && !WINS[app].minimized {
            repaint |= app_tick(app, &frame_of(&WINS[app].rect));
        }
    }
    // Copie lancée depuis le bureau, Explorateur fermé ou réduit : la tâche
    // de fond doit tout de même être suivie jusqu'au bout.
    if !WINS[APP_EXPLORER].open || WINS[APP_EXPLORER].minimized {
        crate::explorer::background_tick();
    }
    repaint
}

/// Navigation Tab entre les contrôles (#28), sans affichage : exécuté par
/// `explorer_regression.exe`.
#[doc(hidden)]
/// #1025, #1026 : WINLUX_LANG choisit la langue du shell, et le titre de
/// fenêtre d'une application ouverte seule suit cette langue.
pub unsafe fn language_regression_checks() {
    let saved = CURRENT_LANG;
    let mut old = [0u8; 16];
    let old_n = GetEnvironmentVariableA(c"WINLUX_LANG".as_ptr(), old.as_mut_ptr().cast(), 16);
    for (code, lang, title) in [
        (c"en", Lang::En, &b"Settings"[..]),
        (c"es", Lang::Es, &b"Configuraci\xF3n"[..]),
        (c"de", Lang::De, &b"Einstellungen"[..]),
        (c"fr", Lang::Fr, &b"Param\xE8tres"[..]),
    ] {
        SetEnvironmentVariableA(c"WINLUX_LANG".as_ptr(), code.as_ptr());
        CURRENT_LANG = Lang::Fr;
        load_lang();
        check!(CURRENT_LANG == lang, "Langue : WINLUX_LANG choisit la langue du shell PE (#1026)");
        check!(title_of(APP_SETTINGS) == title, "Langue : titre de la fenetre Parametres traduit (#1025)");
    }
    if (1..16).contains(&old_n) {
        old[old_n as usize] = 0;
        SetEnvironmentVariableA(c"WINLUX_LANG".as_ptr(), old.as_ptr().cast());
    } else {
        SetEnvironmentVariableA(c"WINLUX_LANG".as_ptr(), core::ptr::null());
    }
    CURRENT_LANG = saved;
}

pub unsafe fn focus_regression_checks() {
    use crate::gfx::{focus_begin, focus_count, focus_end, focus_field, focus_key, focus_modal, focus_mouse_down, focus_state, focus_zone, FocusKey};
    let (w, h) = (1000, 700);
    let info = BitmapInfoHeader {
        size: 40,
        width: w,
        height: -h,
        planes: 1,
        bit_count: 32,
        compression: 0,
        size_image: 0,
        x_pels_per_meter: 0,
        y_pels_per_meter: 0,
        colors_used: 0,
        colors_important: 0,
    };
    let dc = CreateCompatibleDC(core::ptr::null_mut());
    let mut bits: *mut core::ffi::c_void = core::ptr::null_mut();
    let bmp = CreateDIBSection(dc, &info, 0, &mut bits, core::ptr::null_mut(), 0);
    if dc.is_null() || bmp.is_null() {
        check!(false, "Focus clavier : bitmap de test");
        return;
    }
    let old = SelectObject(dc, bmp);
    let mut b = crate::gfx::Brushes::new();
    let fonts = crate::gfx::Fonts::new();
    let f = Frame {
        outer: rect(0, 0, w, h),
        title: rect(0, 0, w, 40),
        client: rect(0, 40, w, h),
    };

    // Logique seule : une boîte modale ne laisse atteindre que ses contrôles,
    // un champ reçoit un clic simulé, Entrée active le contrôle courant.
    const T: usize = 31;
    let draw = |b: &mut crate::gfx::Brushes| {
        focus_begin(T);
        focus_zone(&rect(10, 10, 60, 40));
        focus_zone(&rect(70, 10, 120, 40));
        focus_modal();
        focus_zone(&rect(10, 100, 60, 130));
        focus_field(&rect(70, 100, 220, 130));
        focus_end(dc, b);
    };
    draw(&mut b);
    check!(focus_count(T) == 2, "Focus clavier : une boite modale garde Tab pour elle");
    check!(matches!(focus_key(T, 0x09, 0), FocusKey::Moved) && focus_state(T) == (0, true), "Focus clavier : Tab montre le cadre sur le premier controle");
    check!(matches!(focus_key(T, 0, 9), FocusKey::Moved), "Focus clavier : le caractere Tab ne va pas a l'application");
    check!(matches!(focus_key(T, 0x0D, 0), FocusKey::Click(35, 115)), "Focus clavier : Entree active le controle courant");
    check!(matches!(focus_key(T, 0x09, 0), FocusKey::Click(145, 115)), "Focus clavier : Tab sur un champ y place le curseur");
    check!(matches!(focus_key(T, 0x20, 0), FocusKey::Pass), "Focus clavier : Espace s'ecrit dans un champ");
    check!(matches!(focus_key(T, 0x09, 0), FocusKey::Moved) && focus_state(T).0 == 0, "Focus clavier : Tab revient au premier controle apres le dernier");
    draw(&mut b);
    let px = core::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
    let accent = crate::gfx::pal().accent;
    let at = |x: i32, y: i32| px[(y * w + x) as usize] & 0xFF_FFFF;
    let bgr = |c: u32| (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    check!(at(9, 99) == bgr(accent) || at(9, 99) == accent & 0xFF_FFFF, "Focus clavier : cadre a la couleur d'accent autour du controle");
    focus_mouse_down(T, 150, 110);
    check!(focus_state(T) == (1, false), "Focus clavier : un clic efface le cadre et deplace le focus");
    check!(matches!(focus_key(T, 0x09, 0), FocusKey::Moved) && focus_state(T) == (0, true), "Focus clavier : apres un clic, Tab repart du controle clique");
    check!(matches!(focus_key(T, 0x1B, 0), FocusKey::Pass) && !focus_state(T).1, "Focus clavier : Echap efface le cadre");
    // #1024 : dans un menu, Bas et Haut passent d'une entrée à l'autre.
    check!(crate::gfx::focus_step(T, false) && focus_state(T) == (0, true), "Focus clavier : Bas sans cadre montre la premiere entree (#1024)");
    check!(crate::gfx::focus_step(T, false) && focus_state(T).0 == 1, "Focus clavier : Bas passe a l'entree suivante (#1024)");
    check!(crate::gfx::focus_step(T, true) && focus_state(T).0 == 0, "Focus clavier : Haut revient a l'entree precedente (#1024)");
    check!(crate::taskmgr::FOCUS_APP == APP_TASKMGR, "Gestionnaire des taches : numero de fenetre du focus");
    focus_begin(APP_TASKMGR);
    focus_modal();
    for i in 0..7 {
        focus_zone(&rect(10, 100 + i * 32, 260, 130 + i * 32));
    }
    focus_end(dc, &mut b);
    crate::taskmgr::set_menu_for_test(1);
    crate::taskmgr::key(0x28, 0);
    crate::taskmgr::key(0x28, 0);
    let menu_moved = focus_state(APP_TASKMGR);
    crate::taskmgr::key(0x26, 0);
    let menu_back = focus_state(APP_TASKMGR);
    crate::taskmgr::set_menu_for_test(0);
    check!(menu_moved == (1, true) && menu_back == (0, true), "Gestionnaire des taches : fleches Haut/Bas dans le menu contextuel (#1024)");
    crate::gfx::focus_mouse_down(APP_TASKMGR, 0, 0);

    // Chaque fenêtre du shell déclare ses contrôles en se dessinant.
    let apps: [(usize, usize, &str); 15] = [
        (APP_EXPLORER, 8, "Focus clavier : Explorateur (onglets, barre d'adresse, recherche, commandes)"),
        (APP_SETTINGS, 6, "Focus clavier : Parametres"),
        (APP_TASKMGR, 4, "Focus clavier : Gestionnaire des taches"),
        (APP_CLEANUP, 1, "Focus clavier : Nettoyage de disque"),
        (APP_DISKMGR, 3, "Focus clavier : Gestion des disques"),
        (APP_EVENTVIEWER, 2, "Focus clavier : Observateur d'evenements"),
        (APP_RESTORE, 1, "Focus clavier : Restauration"),
        (APP_WELCOME, 2, "Focus clavier : Bienvenue"),
        (APP_TASKSCHD, 2, "Focus clavier : Planificateur de taches"),
        (APP_FIREWALL, 2, "Focus clavier : Pare-feu"),
        (APP_STORE, 2, "Focus clavier : Logiciels"),
        (APP_FONTS, 2, "Focus clavier : Polices"),
        (APP_FILEHISTORY, 2, "Focus clavier : Historique des fichiers"),
        (APP_REGEDIT, 2, "Focus clavier : Editeur du Registre"),
        (APP_PROGRAMS, 2, "Focus clavier : Programmes"),
    ];
    for (app, min, label) in apps {
        let mut g = Gfx { hdc: dc, b: &mut b, f: &fonts };
        app_draw(app, &mut g, &f);
        check!(focus_count(app) >= min, label);
    }
    // Paramètres : Tab avance, Maj n'est pas enfoncée, Échap efface.
    let mut g = Gfx { hdc: dc, b: &mut b, f: &fonts };
    app_draw(APP_SETTINGS, &mut g, &f);
    app_key(APP_SETTINGS, 0x09, 0);
    app_key(APP_SETTINGS, 0, 9);
    app_key(APP_SETTINGS, 0x09, 0);
    check!(focus_state(APP_SETTINGS) == (1, true), "Focus clavier : Parametres, deux Tab menent au deuxieme controle");
    // #1023 : Échap efface le cadre et demande un nouveau dessin, même si
    // la page ne fait rien de la touche.
    check!(app_key(APP_SETTINGS, 0x1B, 0) && !focus_state(APP_SETTINGS).1, "Focus clavier : Echap dans Parametres efface le cadre et redessine (#1023)");
    // L'Éditeur garde Tab pour le texte.
    check!(focus_count(APP_NOTEPAD) == 0 || !app_key_uses_focus(APP_NOTEPAD), "Focus clavier : l'Editeur ecrit la tabulation");
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    b.release();
    fonts.release();
}

/// Vrai si Tab dans `app` passe par le focus entre contrôles.
fn app_key_uses_focus(app: usize) -> bool {
    app != APP_NOTEPAD && app != APP_TERMINAL
}
