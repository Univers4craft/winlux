//! Banc : coût de WM_PRINTCLIENT des contrôles communs dans un DC mémoire.
//!
//! Notepad++ peint ses onglets et sa barre d'état par WM_PRINT dans un
//! bitmap hors écran à chaque redimensionnement. En VM, un seul de ces
//! appels prenait de 30 à 145 ms quand la fenêtre était agrandie. Ce
//! programme crée une barre d'onglets, une barre d'état et une barre
//! d'outils de 1 366 px et affiche, pour chacune, la durée moyenne d'un
//! WM_PRINTCLIENT (en microsecondes), puis la durée d'une recopie à
//! l'écran (BitBlt + ReleaseDC) d'une image mémoire de 1 366 × 600 pixels,
//! comme celle que Notepad++ et Scintilla font à chaque agrandissement.

#![no_std]
#![no_main]

use winlux_testexe::*;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const TCM_INSERTITEMA: u32 = 0x1307;
const SB_SETPARTS: u32 = 0x0404;
const SB_SETTEXTA: u32 = 0x0401;
const WM_PRINTCLIENT: u32 = 0x0318;
const PRF_CLIENT: isize = 0x4;
const LARGEUR: i32 = 1366;

#[link(name = "user32", kind = "raw-dylib")]
extern "C" {
    fn SendMessageA(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize;
}

#[repr(C)]
struct TcItemA {
    mask: u32,
    state: u32,
    state_mask: u32,
    text: *const u8,
    text_max: i32,
    image: i32,
    lparam: isize,
}

unsafe extern "win64" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    DefWindowProcA(hwnd, msg, wparam, lparam)
}

fn out_num(v: i64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    let mut n = v.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out(&buf[i..]);
}

unsafe fn mesure(nom: &[u8], ctl: Handle, hauteur: i32) {
    let ecran = GetDC(ctl);
    let mem = CreateCompatibleDC(ecran);
    let bmp = CreateCompatibleBitmap(ecran, LARGEUR, hauteur);
    let ancien = SelectObject(mem, bmp);
    let (mut f, mut t0, mut t1) = (0i64, 0i64, 0i64);
    QueryPerformanceFrequency(&mut f);
    const N: i64 = 20;
    QueryPerformanceCounter(&mut t0);
    for _ in 0..N {
        SendMessageW(ctl, WM_PRINTCLIENT, mem as usize, PRF_CLIENT);
    }
    QueryPerformanceCounter(&mut t1);
    SelectObject(mem, ancien);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(ctl, ecran);
    out(nom);
    out(b" : ");
    out_num((t1 - t0) * 1_000_000 / f.max(1) / N);
    out(b" us par WM_PRINTCLIENT\n");
}

unsafe fn copie(main: Handle) {
    const H: i32 = 600;
    let (mut f, mut t0, mut t1) = (0i64, 0i64, 0i64);
    QueryPerformanceFrequency(&mut f);
    const N: i64 = 20;
    let mut phases = [0i64; 4];
    let mut t = 0i64;
    let mut top = |k: usize, t: &mut i64| {
        let mut n = 0i64;
        QueryPerformanceCounter(&mut n);
        if k < 4 {
            phases[k] += n - *t;
        }
        *t = n;
    };
    QueryPerformanceCounter(&mut t0);
    for i in 0..N {
        top(9, &mut t);
        let ecran = GetDC(main);
        let mem = CreateCompatibleDC(ecran);
        let bmp = CreateCompatibleBitmap(ecran, LARGEUR, H);
        let ancien = SelectObject(mem, bmp);
        let pinceau = CreateSolidBrush(0x00F0_E0D0 + i as u32);
        top(0, &mut t);
        let r = Rect { left: 0, top: 0, right: LARGEUR, bottom: H };
        FillRect(mem, &r, pinceau);
        top(1, &mut t);
        BitBlt(ecran, 0, 0, LARGEUR, H, mem, 0, 0, 0x00CC_0020);
        top(2, &mut t);
        SelectObject(mem, ancien);
        DeleteObject(pinceau);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(main, ecran);
        top(3, &mut t);
    }
    QueryPerformanceCounter(&mut t1);
    let noms: [&[u8]; 4] = [b"creation ", b"FillRect ", b"BitBlt ", b"ReleaseDC "];
    for k in 0..4 {
        out(noms[k]);
        out_num(phases[k] * 1_000_000 / f.max(1) / N);
        out(b" us, ");
    }
    out(b"recopie 1366x600 : ");
    out_num((t1 - t0) * 1_000_000 / f.max(1) / N);
    out(b" us par BitBlt + ReleaseDC\n");
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let wc = WndClassExA {
            size: core::mem::size_of::<WndClassExA>() as u32,
            style: 0,
            wnd_proc: wnd_proc as *const () as usize,
            cls_extra: 0,
            wnd_extra: 0,
            instance: core::ptr::null_mut(),
            icon: core::ptr::null_mut(),
            cursor: core::ptr::null_mut(),
            background: GetSysColorBrush(15),
            menu_name: core::ptr::null(),
            class_name: c"WinluxPrintBench".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        RegisterClassExA(&wc);
        let main = CreateWindowExA(
            0,
            c"WinluxPrintBench".as_ptr(),
            c"Banc WM_PRINTCLIENT".as_ptr(),
            0x00CF_0000 | WS_VISIBLE,
            0,
            0,
            LARGEUR,
            700,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        let onglets = CreateWindowExA(
            0,
            c"SysTabControl32".as_ptr(),
            c"".as_ptr(),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            LARGEUR,
            30,
            main,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        let noms: [&[u8]; 8] = [
            b"new 1\0",
            b"change.log\0",
            b"config.xml\0",
            b"langs.model.xml\0",
            b"license.txt\0",
            b"readme.txt\0",
            b"stylers.model.xml\0",
            b"shortcuts.xml\0",
        ];
        for (i, n) in noms.iter().enumerate() {
            let item = TcItemA {
                mask: 1,
                state: 0,
                state_mask: 0,
                text: n.as_ptr(),
                text_max: 0,
                image: -1,
                lparam: 0,
            };
            SendMessageA(onglets, TCM_INSERTITEMA, i, &item as *const _ as isize);
        }
        let etat = CreateWindowExA(
            0,
            c"msctls_statusbar32".as_ptr(),
            c"".as_ptr(),
            WS_CHILD | WS_VISIBLE,
            0,
            670,
            LARGEUR,
            22,
            main,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        let parts: [i32; 6] = [340, 560, 820, 1000, 1200, -1];
        SendMessageA(etat, SB_SETPARTS, 6, parts.as_ptr() as isize);
        let textes: [&[u8]; 6] = [
            b"Normal text file\0",
            b"length : 1 132    lines : 21\0",
            b"Ln : 21    Col : 1    Pos : 1 133\0",
            b"Windows (CR LF)\0",
            b"UTF-8\0",
            b"INS\0",
        ];
        for (i, t) in textes.iter().enumerate() {
            SendMessageA(etat, SB_SETTEXTA, i, t.as_ptr() as isize);
        }
        let outils = CreateWindowExA(
            0,
            c"ToolbarWindow32".as_ptr(),
            c"".as_ptr(),
            WS_CHILD | WS_VISIBLE,
            0,
            32,
            LARGEUR,
            28,
            main,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        let mut msg: Msg = core::mem::zeroed();
        for _ in 0..30 {
            while PeekMessageA(&mut msg, core::ptr::null_mut(), 0, 0, 1) != 0 {
                TranslateMessage(&msg);
                DispatchMessageA(&msg);
            }
            Sleep(10);
        }
        mesure(b"onglets (8)", onglets, 30);
        mesure(b"barre d'etat (6 parties)", etat, 22);
        mesure(b"barre d'outils (vide)", outils, 28);
        mesure(b"fenetre principale", main, 700);
        copie(main);
        ExitProcess(0);
    }
}
