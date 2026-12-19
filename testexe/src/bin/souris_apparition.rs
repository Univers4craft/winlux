//! Test PE : une fenêtre qui apparaît sous un pointeur immobile reçoit
//! WM_MOUSEMOVE, avec la position du pointeur dans sa zone client (Learn,
//! « WM_MOUSEMOVE » : le message part quand le curseur bouge ; Windows le
//! produit aussi quand une fenêtre apparaît sous lui). OpenTTD 15.3 ne lit
//! la position de la souris que dans ce message : sans lui, ses premiers
//! clics tombaient ailleurs.
//!
//! Le script `scripts/test-souris-apparition.sh` place le pointeur au
//! milieu de l'écran avant de lancer la suite, puis ne le bouge plus.

#![no_std]
#![no_main]

use winlux_testexe::*;

const WM_MOUSEMOVE: u32 = 0x0200;
static mut MOVES: u32 = 0;
static mut LAST: isize = -1;

unsafe extern "win64" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_MOUSEMOVE {
        MOVES += 1;
        LAST = lparam;
    }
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
            class_name: c"WinluxSourisApparition".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        check!(RegisterClassExA(&wc) != 0, "RegisterClassExA");
        // Fenêtre popup qui couvre l'écran : le pointeur est forcément dedans.
        let w = GetSystemMetrics(0);
        let h = GetSystemMetrics(1);
        let win = CreateWindowExA(
            0,
            c"WinluxSourisApparition".as_ptr(),
            c"Souris".as_ptr(),
            0x8000_0000 | WS_VISIBLE, // WS_POPUP
            0,
            0,
            w,
            h,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        check!(!win.is_null(), "fenetre creee");
        pump(1500);
        out(if MOVES > 0 { b"WM_MOUSEMOVE recu\n" } else { b"aucun WM_MOUSEMOVE\n" });
        check!(MOVES > 0, "WM_MOUSEMOVE a l'apparition sous le pointeur");
        let (x, y) = ((LAST & 0xFFFF) as i32, ((LAST >> 16) & 0xFFFF) as i32);
        check!(
            (x - w / 2).abs() <= 2 && (y - h / 2).abs() <= 2,
            "position du pointeur dans le message"
        );
        DestroyWindow(win);
        ExitProcess(if FAILURES == 0 { 0 } else { 1 });
    }
}
