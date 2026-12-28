//! Test PE : une fenêtre principale à barre de menus garde sa taille quand
//! un programme la fixe puis la relit par le calcul de la LCL de Lazarus
//! (LazPaint, #627).
//!
//! Le programme veut une zone client de 739x597. Il calcule la taille de la
//! fenêtre ainsi : AdjustWindowRectEx sans menu donne les bords, et le haut
//! (barre de titre et menus) vaut ClientToScreen(0,0).y - GetWindowRect.top.
//! Il pose cette taille par SetWindowPos, la relit par GetWindowInfo
//! (rcWindow), et en retire le même écart. Sous Windows, la zone client
//! relue est celle demandée, avant comme après l'affichage (Learn,
//! « AdjustWindowRectEx », « GetWindowInfo », « ClientToScreen »).
//!
//! GetClientRect doit aussi rendre 739x597 : sous la barre de menus, et
//! à l'intérieur du cadre avant même l'affichage.
//!
//! La suite affiche chaque relecture et échoue si la taille dérive.

#![no_std]
#![no_main]

use winlux_testexe::*;

#[link(name = "user32", kind = "raw-dylib")]
extern "C" {
    fn AdjustWindowRectEx(rect: *mut Rect, style: u32, menu: i32, ex_style: u32) -> i32;
    fn ClientToScreen(hwnd: Handle, pt: *mut Point) -> i32;
    fn CreateMenu() -> Handle;
    fn AppendMenuA(menu: Handle, flags: u32, id: usize, text: *const core::ffi::c_char) -> i32;
    fn SetMenu(hwnd: Handle, menu: Handle) -> i32;
    fn GetWindowInfo(hwnd: Handle, info: *mut WindowInfo) -> i32;
}

#[repr(C)]
struct WindowInfo {
    size: u32,
    window: Rect,
    client: Rect,
    style: u32,
    ex_style: u32,
    status: u32,
    border_x: u32,
    border_y: u32,
    atom: u16,
    version: u16,
}

const STYLE: u32 = 0x06CF_0000; // WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_CLIPSIBLINGS
const EX_STYLE: u32 = 0x0001_0000; // WS_EX_CONTROLPARENT
const WANT_W: i32 = 739;
const WANT_H: i32 = 597;

unsafe extern "win64" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    DefWindowProcA(hwnd, msg, wparam, lparam)
}

unsafe fn pump(ms: u32) {
    let start = GetTickCount();
    let mut msg: Msg = core::mem::zeroed();
    while GetTickCount().wrapping_sub(start) < ms {
        while PeekMessageA(&mut msg, core::ptr::null_mut(), 0, 0, 1) != 0 {
            TranslateMessage(&msg);
            DispatchMessageA(&msg);
        }
        Sleep(10);
    }
}

fn out_num(v: i32) {
    let mut buf = [0u8; 12];
    let mut i = buf.len();
    let neg = v < 0;
    let mut n = (v as i64).unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    if neg {
        i -= 1;
        buf[i] = b'-';
    }
    out(&buf[i..]);
}

/// Écart entre la taille de la fenêtre et sa zone client, calculé comme
/// la LCL : bords par AdjustWindowRectEx sans menu, haut par ClientToScreen.
unsafe fn non_client(hwnd: Handle) -> (i32, i32) {
    let mut sr = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    AdjustWindowRectEx(&mut sr, STYLE, 0, EX_STYLE);
    let mut win: Rect = core::mem::zeroed();
    GetWindowRect(hwnd, &mut win);
    let mut origin = Point { x: 0, y: 0 };
    ClientToScreen(hwnd, &mut origin);
    let top = origin.y - win.top;
    if top > 0 {
        sr.top = -top;
    }
    (sr.right - sr.left, sr.bottom - sr.top)
}

/// Zone client relue comme la LCL : rcWindow de GetWindowInfo moins l'écart.
unsafe fn read_back(hwnd: Handle) -> (i32, i32) {
    let mut info: WindowInfo = core::mem::zeroed();
    info.size = core::mem::size_of::<WindowInfo>() as u32;
    GetWindowInfo(hwnd, &mut info);
    let (dx, dy) = non_client(hwnd);
    (
        info.window.right - info.window.left - dx,
        info.window.bottom - info.window.top - dy,
    )
}

unsafe fn set_client(hwnd: Handle, w: i32, h: i32) {
    let (dx, dy) = non_client(hwnd);
    SetWindowPos(hwnd, core::ptr::null_mut(), 100, 100, w + dx, h + dy, 0x0014);
}

unsafe fn report(step: &str, hwnd: Handle) -> bool {
    let (w, h) = read_back(hwnd);
    let mut c: Rect = core::mem::zeroed();
    GetClientRect(hwnd, &mut c);
    out(step.as_bytes());
    out(b" : relu ");
    out_num(w);
    out(b"x");
    out_num(h);
    out(b", GetClientRect ");
    out_num(c.right);
    out(b"x");
    out_num(c.bottom);
    out(b"\n");
    // GetClientRect : la zone client voulue, cachée comme affichée.
    w == WANT_W && h == WANT_H && c.right == WANT_W && c.bottom == WANT_H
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
            class_name: c"WinluxCadreMenu".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        check!(RegisterClassExA(&wc) != 0, "RegisterClassExA");
        let main = CreateWindowExA(
            EX_STYLE,
            c"WinluxCadreMenu".as_ptr(),
            c"Cadre et menu".as_ptr(),
            STYLE,
            100,
            100,
            300,
            200,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        check!(!main.is_null(), "fenetre principale");
        let menu = CreateMenu();
        AppendMenuA(menu, 0, 1, c"&Fichier".as_ptr());
        AppendMenuA(menu, 0, 2, c"&Edition".as_ptr());
        check!(SetMenu(main, menu) != 0, "SetMenu");

        // Avant l'affichage : la LCL pose et relit la taille plusieurs fois.
        let mut ok = true;
        for _ in 0..3 {
            set_client(main, WANT_W, WANT_H);
            pump(200);
            ok &= report("cachee", main);
        }
        check!(ok, "taille relue avant l'affichage = taille voulue (#627)");

        ShowWindow(main, 1);
        pump(1000);
        check!(report("affichee", main), "taille relue apres l'affichage = taille voulue (#627)");
        set_client(main, WANT_W, WANT_H);
        pump(500);
        check!(report("reposee", main), "taille relue apres un nouveau SetWindowPos (#627)");

        DestroyWindow(main);
        ExitProcess(if FAILURES == 0 { 0 } else { 1 });
    }
}
