//! Test PE (#1684) : une vraie feuille de propriétés ouverte par
//! PropertySheetW, comme la boîte « Options » d'un programme témoin. Deux
//! pages décrites par des modèles en mémoire (PSP_DLGINDIRECT) : « Général »
//! porte une case à cocher qui signale un changement (PSM_CHANGED),
//! « Avancé » un simple texte. Le programme écrit, au fil des
//! notifications PSN_*, des lignes lues par
//! `scripts/test-feuille-proprietes.sh`, qui clique sous Xvfb :
//!
//! - `coords case=X,Y onglet2=X,Y appliquer=X,Y ok=X,Y` : centres, en
//!   coordonnées d'écran, de la case, du second onglet et des boutons ;
//! - `setactive N`, `killactive N`, `apply N coche=C` : notifications reçues
//!   par la page N ;
//! - `change appliquer=E` : état du bouton Appliquer juste après PSM_CHANGED ;
//! - `resultat=R` : valeur rendue par PropertySheetW.
//!
//! Sans feuille (PropertySheetW qui rend 0 sans rien ouvrir), seule la ligne
//! `resultat=0` sort.

#![no_std]
#![no_main]

use winlux_testexe::*;

#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetParent(hwnd: Handle) -> Handle;
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn IsDlgButtonChecked(hwnd: Handle, id: i32) -> u32;
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
}

#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn PropertySheetW(header: *const PropSheetHeader) -> isize;
}

const WM_INITDIALOG: u32 = 0x0110;
const WM_COMMAND: u32 = 0x0111;
const WM_NOTIFY: u32 = 0x004E;
const WM_TIMER: u32 = 0x0113;
const PSM_CHANGED: u32 = 0x0400 + 104;
const PSM_GETTABCONTROL: u32 = 0x0400 + 116;
const TCM_GETITEMRECT: u32 = 0x130A;
const PSN_SETACTIVE: i32 = -200;
const PSN_KILLACTIVE: i32 = -201;
const PSN_APPLY: i32 = -202;
const PSH_PROPSHEETPAGE: u32 = 0x8;
const PSP_DLGINDIRECT: u32 = 0x1;
const PSP_USETITLE: u32 = 0x8;
const DWLP_MSGRESULT: i32 = 0;
/// Identifiant du bouton Appliquer dans le cadre de la feuille.
const ID_APPLY_NOW: i32 = 0x3021;
const IDOK: i32 = 1;
const ID_CASE: i32 = 100;

/// PROPSHEETPAGEW jusqu'à pcRefParent (ordre des champs de windows-rs).
#[repr(C)]
struct PropSheetPage {
    size: u32,
    flags: u32,
    instance: Handle,
    template: *const u8,
    icon: Handle,
    title: *const u16,
    dlg_proc: usize,
    param: isize,
    callback: usize,
    ref_parent: *mut u32,
}

/// PROPSHEETHEADERW jusqu'à pfnCallback (ordre des champs de windows-rs).
#[repr(C)]
struct PropSheetHeader {
    size: u32,
    flags: u32,
    parent: Handle,
    instance: Handle,
    icon: Handle,
    caption: *const u16,
    pages: u32,
    start: usize, // union nStartPage / pStartPage
    ppsp: *const PropSheetPage,
    callback: usize,
}

#[repr(C)]
struct NmHdr {
    from: Handle,
    id: usize,
    code: i32,
}

#[repr(C, align(4))]
struct Template([u16; 128]);

static mut GENERAL: Template = Template([0; 128]);
static mut AVANCE: Template = Template([0; 128]);

/// Écrit `s` en UTF-16 terminé par un zéro à partir de `i`.
unsafe fn put_str(t: &mut [u16; 128], mut i: usize, s: &str) -> usize {
    for u in s.encode_utf16() {
        t[i] = u;
        i += 1;
    }
    t[i] = 0;
    i + 1
}

unsafe fn put_u32(t: &mut [u16; 128], i: usize, v: u32) -> usize {
    t[i] = v as u16;
    t[i + 1] = (v >> 16) as u16;
    i + 2
}

/// DLGTEMPLATE d'une page de 200x80 DLU, police MS Shell Dlg 8, un
/// contrôle (classe Button 0x80 ou Static 0x82).
unsafe fn page_template(t: &mut [u16; 128], title: &str, class: u16, style: u32, text: &str) {
    // DS_SETFONT | DS_3DLOOK | WS_CHILD | WS_CAPTION (retirés par la feuille).
    let mut i = put_u32(t, 0, 0x40C0_0044);
    i = put_u32(t, i, 0);
    t[i] = 1; // un contrôle
    i += 1;
    for v in [0u16, 0, 200, 80] {
        t[i] = v;
        i += 1;
    }
    t[i] = 0; // pas de menu
    t[i + 1] = 0; // classe par défaut
    i = put_str(t, i + 2, title);
    t[i] = 8;
    i = put_str(t, i + 1, "MS Shell Dlg");
    if i % 2 == 1 {
        i += 1; // alignement DWORD
    }
    i = put_u32(t, i, style);
    i = put_u32(t, i, 0);
    for v in [10u16, 10, 150, 12] {
        t[i] = v;
        i += 1;
    }
    t[i] = ID_CASE as u16;
    t[i + 1] = 0xFFFF;
    t[i + 2] = class;
    i = put_str(t, i + 3, text);
    t[i] = 0; // pas de données
}

fn wide(s: &str, buf: &mut [u16; 32]) -> *const u16 {
    let mut i = 0;
    for u in s.encode_utf16() {
        buf[i] = u;
        i += 1;
    }
    buf[i] = 0;
    buf.as_ptr()
}

unsafe fn line(fmt: &core::ffi::CStr, a: i32, b: i32) {
    let mut buf = [0u8; 160];
    let n = sprintf(buf.as_mut_ptr().cast(), fmt.as_ptr(), a, b);
    out(&buf[..n.max(0) as usize]);
}

unsafe fn centre(h: Handle) -> (i32, i32) {
    let mut r: Rect = core::mem::zeroed();
    GetWindowRect(h, &mut r);
    ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
}

unsafe fn coords(page: Handle) {
    let sheet = GetParent(page);
    let (cx, cy) = centre(GetDlgItem(page, ID_CASE));
    let tab = SendMessageW(sheet, PSM_GETTABCONTROL, 0, 0) as Handle;
    let mut item: Rect = core::mem::zeroed();
    SendMessageW(tab, TCM_GETITEMRECT, 1, &mut item as *mut Rect as isize);
    let mut tr: Rect = core::mem::zeroed();
    GetWindowRect(tab, &mut tr);
    let (ax, ay) = centre(GetDlgItem(sheet, ID_APPLY_NOW));
    let (ox, oy) = centre(GetDlgItem(sheet, IDOK));
    let mut buf = [0u8; 160];
    let n = sprintf(
        buf.as_mut_ptr().cast(),
        c"coords case=%d,%d onglet2=%d,%d appliquer=%d,%d ok=%d,%d\n".as_ptr(),
        cx,
        cy,
        tr.left + (item.left + item.right) / 2,
        tr.top + (item.top + item.bottom) / 2,
        ax,
        ay,
        ox,
        oy,
    );
    out(&buf[..n.max(0) as usize]);
}

unsafe fn notify(page: Handle, n: i32, lp: isize) -> isize {
    let hdr = &*(lp as *const NmHdr);
    match hdr.code {
        PSN_SETACTIVE => {
            line(c"setactive %d\n", n, 0);
            if n == 1 {
                // Les coordonnées sont lues une fois la feuille affichée.
                SetTimer(page, 1, 700, 0);
            }
        }
        PSN_KILLACTIVE => line(c"killactive %d\n", n, 0),
        PSN_APPLY => {
            let c = if n == 1 {
                IsDlgButtonChecked(page, ID_CASE) as i32
            } else {
                -1
            };
            line(c"apply %d coche=%d\n", n, c);
        }
        _ => return 0,
    }
    SetWindowLongPtrW(page, DWLP_MSGRESULT, 0);
    1
}

unsafe fn page_proc(page: Handle, msg: u32, wp: usize, lp: isize, n: i32) -> isize {
    match msg {
        WM_INITDIALOG => 1,
        WM_NOTIFY => notify(page, n, lp),
        WM_TIMER => {
            KillTimer(page, wp);
            coords(page);
            1
        }
        WM_COMMAND if n == 1 && wp & 0xFFFF == ID_CASE as usize => {
            let sheet = GetParent(page);
            SendMessageW(sheet, PSM_CHANGED, page as usize, 0);
            let apply = IsWindowEnabled(GetDlgItem(sheet, ID_APPLY_NOW));
            line(c"change appliquer=%d\n", apply, 0);
            1
        }
        _ => 0,
    }
}

extern "system" fn general_proc(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
    unsafe { page_proc(h, m, wp, lp, 1) }
}

extern "system" fn avance_proc(h: Handle, m: u32, wp: usize, lp: isize) -> isize {
    unsafe { page_proc(h, m, wp, lp, 2) }
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let general = &mut *core::ptr::addr_of_mut!(GENERAL);
        let avance = &mut *core::ptr::addr_of_mut!(AVANCE);
        // BS_AUTOCHECKBOX | WS_TABSTOP | WS_VISIBLE | WS_CHILD ; SS_LEFT.
        page_template(
            &mut general.0,
            "Général",
            0x80,
            0x5001_0003,
            "Activer l'option",
        );
        page_template(
            &mut avance.0,
            "Avancé",
            0x82,
            0x5000_0000,
            "Rien à régler ici",
        );
        let mut t1 = [0u16; 32];
        let mut t2 = [0u16; 32];
        let mut cap = [0u16; 32];
        let pages = [
            PropSheetPage {
                size: core::mem::size_of::<PropSheetPage>() as u32,
                flags: PSP_DLGINDIRECT | PSP_USETITLE,
                instance: core::ptr::null_mut(),
                template: general.0.as_ptr().cast(),
                icon: core::ptr::null_mut(),
                title: wide("Général", &mut t1),
                dlg_proc: general_proc as *const () as usize,
                param: 0,
                callback: 0,
                ref_parent: core::ptr::null_mut(),
            },
            PropSheetPage {
                size: core::mem::size_of::<PropSheetPage>() as u32,
                flags: PSP_DLGINDIRECT | PSP_USETITLE,
                instance: core::ptr::null_mut(),
                template: avance.0.as_ptr().cast(),
                icon: core::ptr::null_mut(),
                title: wide("Avancé", &mut t2),
                dlg_proc: avance_proc as *const () as usize,
                param: 0,
                callback: 0,
                ref_parent: core::ptr::null_mut(),
            },
        ];
        let header = PropSheetHeader {
            size: core::mem::size_of::<PropSheetHeader>() as u32,
            flags: PSH_PROPSHEETPAGE,
            parent: core::ptr::null_mut(),
            instance: core::ptr::null_mut(),
            icon: core::ptr::null_mut(),
            caption: wide("Options témoin", &mut cap),
            pages: 2,
            start: 0,
            ppsp: pages.as_ptr(),
            callback: 0,
        };
        let r = PropertySheetW(&header);
        line(c"resultat=%d\n", r as i32, 0);
        ExitProcess(0)
    }
}
