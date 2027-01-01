//! Test PE (#1724) : cadre d'une fenêtre quand le gestionnaire de fenêtres
//! démarre après le programme. Une première fenêtre est créée sans
//! gestionnaire ; après une pause (pendant laquelle le script lance
//! openbox), une seconde fenêtre de même taille est créée. Le programme
//! écrit, pour chacune, AdjustWindowRectEx(WS_OVERLAPPEDWINDOW), la taille
//! de la fenêtre et celle de sa zone client ; lu par
//! `scripts/test-cadre-gestionnaire-tardif.sh`.
//!
//! Variable WINLUX_TEST_PAUSE_MS : durée de la pause (5000 par défaut).

#![no_std]
#![no_main]

use winlux_testexe::*;

#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn AdjustWindowRectEx(r: *mut Rect, style: u32, menu: i32, ex: u32) -> i32;
}

unsafe fn pump(ms: u32) {
    let start = GetTickCount();
    let mut msg: Msg = core::mem::zeroed();
    while GetTickCount().wrapping_sub(start) < ms {
        while PeekMessageA(&mut msg, core::ptr::null_mut(), 0, 0, 1) != 0 {
            DispatchMessageA(&msg);
        }
        Sleep(10);
    }
}

unsafe fn report(tag: &core::ffi::CStr, w: Handle) {
    let mut r: Rect = core::mem::zeroed();
    AdjustWindowRectEx(&mut r, 0x00CF_0000, 0, 0);
    let mut wr: Rect = core::mem::zeroed();
    let mut cr: Rect = core::mem::zeroed();
    GetWindowRect(w, &mut wr);
    GetClientRect(w, &mut cr);
    printf(
        c"%s adjust=%d,%d,%d,%d window=%dx%d client=%dx%d\n".as_ptr(),
        tag.as_ptr(),
        r.left,
        r.top,
        r.right,
        r.bottom,
        wr.right - wr.left,
        wr.bottom - wr.top,
        cr.right,
        cr.bottom,
    );
}

unsafe fn make(name: &core::ffi::CStr) -> Handle {
    CreateWindowExA(
        0,
        c"WinluxCadreTardif".as_ptr(),
        name.as_ptr(),
        0x00CF_0000 | WS_VISIBLE,
        100,
        100,
        400,
        300,
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
        core::ptr::null_mut(),
    )
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let wc = WndClassExA {
            size: core::mem::size_of::<WndClassExA>() as u32,
            style: 0,
            wnd_proc: DefWindowProcA as *const () as usize,
            cls_extra: 0,
            wnd_extra: 0,
            instance: core::ptr::null_mut(),
            icon: core::ptr::null_mut(),
            cursor: core::ptr::null_mut(),
            background: GetSysColorBrush(15),
            menu_name: core::ptr::null(),
            class_name: c"WinluxCadreTardif".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        RegisterClassExA(&wc);
        let mut pause = 5000u32;
        let mut value = [0u8; 16];
        let n = GetEnvironmentVariableA(
            c"WINLUX_TEST_PAUSE_MS".as_ptr(),
            value.as_mut_ptr().cast(),
            value.len() as u32,
        ) as usize;
        if n > 0 && n < value.len() {
            pause = value[..n]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .fold(0u32, |a, c| a * 10 + (c - b'0') as u32);
        }
        let first = make(c"Avant");
        pump(1000);
        report(c"first", first);
        pump(pause);
        let second = make(c"Apres");
        pump(1500);
        report(c"second", second);
        ExitProcess(0)
    }
}
