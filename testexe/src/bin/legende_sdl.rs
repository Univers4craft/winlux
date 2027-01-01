//! Test PE (#1056) : fenêtre sans cadre à la manière de SDL (Steam). Elle
//! garde toute sa surface au WM_NCCALCSIZE et répond elle-même à
//! WM_NCHITTEST d'après le point ramené dans sa zone client
//! (ScreenToClient) : bord du haut (HTTOP) sur ses 8 premiers pixels,
//! barre de titre (HTCAPTION) jusqu'à 40, zone client dessous. Sa barre de
//! titre est donc bien là : le cadre du gestionnaire doit partir.
//! `scripts/test-legende-sdl.sh` lit _NET_FRAME_EXTENTS sous openbox.

#![no_std]
#![no_main]

use winlux_testexe::*;

const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_FRAMECHANGED: u32 = 0x0020;

unsafe extern "system" fn wndproc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    match msg {
        // WM_NCCALCSIZE : toute la fenêtre est zone client.
        0x0083 if wparam != 0 => 0,
        // WM_NCHITTEST
        0x0084 => {
            let mut p = Point {
                x: (lparam & 0xFFFF) as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut p);
            if p.y >= 0 && p.y < 8 {
                12 // HTTOP
            } else if p.y >= 8 && p.y < 40 {
                2 // HTCAPTION
            } else {
                1 // HTCLIENT
            }
        }
        _ => DefWindowProcA(hwnd, msg, wparam, lparam),
    }
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let wc = WndClassExA {
            size: core::mem::size_of::<WndClassExA>() as u32,
            style: 0,
            wnd_proc: wndproc as *const () as usize,
            cls_extra: 0,
            wnd_extra: 0,
            instance: core::ptr::null_mut(),
            icon: core::ptr::null_mut(),
            cursor: core::ptr::null_mut(),
            background: GetSysColorBrush(15),
            menu_name: core::ptr::null(),
            class_name: c"WinluxLegendeSdl".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        RegisterClassExA(&wc);
        let w = CreateWindowExA(
            0,
            c"WinluxLegendeSdl".as_ptr(),
            c"LegendeSdl".as_ptr(),
            0x00CF_0000,
            100,
            100,
            500,
            350,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        SetWindowPos(
            w,
            core::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
        ShowWindow(w, 5);
        let start = GetTickCount();
        let mut msg: Msg = core::mem::zeroed();
        while GetTickCount().wrapping_sub(start) < 4000 {
            while PeekMessageA(&mut msg, core::ptr::null_mut(), 0, 0, 1) != 0 {
                DispatchMessageA(&msg);
            }
            Sleep(10);
        }
        printf(c"fini\n".as_ptr());
        ExitProcess(0)
    }
}
