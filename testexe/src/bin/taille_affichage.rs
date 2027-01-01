//! Test PE (#1725) : les WM_SIZE d'une fenêtre de premier niveau à son
//! affichage sous un gestionnaire de fenêtres. Une fenêtre
//! WS_OVERLAPPEDWINDOW de 400x300 est créée visible ; chaque WM_SIZE reçu
//! est noté, puis le programme écrit la liste et sa zone client finale.
//! Aucun WM_SIZE ne doit donner la taille extérieure (cadre compris) :
//! `scripts/test-taille-affichage.sh` le vérifie sous openbox.

#![no_std]
#![no_main]

use winlux_testexe::*;

static mut SIZES: [(u16, u16); 32] = [(0, 0); 32];
static mut COUNT: usize = 0;

unsafe extern "system" fn wndproc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_SIZE {
        let n = COUNT;
        if n < 32 {
            SIZES[n] = ((lparam & 0xFFFF) as u16, ((lparam >> 16) & 0xFFFF) as u16);
            COUNT = n + 1;
        }
    }
    DefWindowProcA(hwnd, msg, wparam, lparam)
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
            class_name: c"WinluxTailleAffichage".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        RegisterClassExA(&wc);
        let w = CreateWindowExA(
            0,
            c"WinluxTailleAffichage".as_ptr(),
            c"Taille".as_ptr(),
            0x00CF_0000 | WS_VISIBLE,
            100,
            100,
            400,
            300,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        pump(1500);
        let mut cr: Rect = core::mem::zeroed();
        GetClientRect(w, &mut cr);
        printf(c"client=%dx%d sizes=".as_ptr(), cr.right, cr.bottom);
        let n = COUNT;
        let mut i = 0;
        while i < n {
            let (sw, sh) = SIZES[i];
            printf(c" %dx%d".as_ptr(), sw as i32, sh as i32);
            i += 1;
        }
        printf(c" fin\n".as_ptr());
        ExitProcess(0)
    }
}
