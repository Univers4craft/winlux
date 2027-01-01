//! Test PE (#928) : chemin clavier de PuTTY. PuTTY n'appelle pas
//! TranslateMessage pour ses touches : sur WM_KEYDOWN il lit
//! GetKeyboardState puis ToUnicodeEx ; seul VK_PACKET (caractère sans
//! touche, Learn « Virtual-Key Codes » et KEYBDINPUT) passe par
//! TranslateMessage, sur un message reconstruit avec lParam & 0xdfff.
//!
//! Le script `scripts/test-clavier-putty.sh` tape « é » par xdotool, qui
//! pose ce keysym sur un keycode libre : il n'a pas de touche dans la
//! disposition. Le test réussit si le programme reçoit le WM_CHAR « é ».

#![no_std]
#![no_main]

use winlux_testexe::*;

#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn ToUnicodeEx(
        vk: u32,
        scan: u32,
        state: *const u8,
        buf: *mut u16,
        n: i32,
        flags: u32,
        hkl: usize,
    ) -> i32;
    fn GetKeyboardLayout(thread: u32) -> usize;
}

const WM_KEYDOWN: u32 = 0x0100;
const WM_CHAR: u32 = 0x0102;
const VK_PACKET: usize = 0xE7;
static mut GOT_E_ACUTE: bool = false;

unsafe extern "win64" fn wnd_proc(hwnd: Handle, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_KEYDOWN && wparam & 0xFFFF == VK_PACKET {
        printf(c"WM_KEYDOWN VK_PACKET wParam=%08X\n".as_ptr(), wparam as u32);
        let m = Msg {
            hwnd,
            message: WM_KEYDOWN,
            wparam,
            lparam: lparam & 0xdfff,
            ..core::mem::zeroed()
        };
        TranslateMessage(&m);
        return 0;
    }
    if msg == WM_KEYDOWN {
        let mut state = [0u8; 256];
        GetKeyboardState(state.as_mut_ptr());
        let scan = ((lparam as usize >> 16) & 0x1FF) as u32;
        let mut buf = [0u16; 8];
        let r = ToUnicodeEx(
            wparam as u32,
            scan,
            state.as_ptr(),
            buf.as_mut_ptr(),
            8,
            0,
            GetKeyboardLayout(0),
        );
        printf(
            c"WM_KEYDOWN vk=%02X scan=%03X ToUnicodeEx=%d U+%04X\n".as_ptr(),
            wparam as u32,
            scan,
            r,
            buf[0] as u32,
        );
        if r == 1 && buf[0] == 0xE9 {
            GOT_E_ACUTE = true;
        }
        return 0;
    }
    if msg == WM_CHAR {
        printf(c"WM_CHAR U+%04X\n".as_ptr(), wparam as u32);
        if wparam == 0xE9 {
            GOT_E_ACUTE = true;
        }
        return 0;
    }
    DefWindowProcA(hwnd, msg, wparam, lparam)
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
            class_name: c"WinluxClavierPutty".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        check!(RegisterClassExA(&wc) != 0, "RegisterClassExA");
        let win = CreateWindowExA(
            0,
            c"WinluxClavierPutty".as_ptr(),
            c"ClavierPutty".as_ptr(),
            0x00CF_0000 | WS_VISIBLE,
            100,
            100,
            400,
            200,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        check!(!win.is_null(), "fenetre creee");
        SetFocus(win);
        let start = GetTickCount();
        let mut msg: Msg = core::mem::zeroed();
        while GetTickCount().wrapping_sub(start) < 20000 && !GOT_E_ACUTE {
            while PeekMessageA(&mut msg, core::ptr::null_mut(), 0, 0, 1) != 0 {
                DispatchMessageA(&msg);
            }
            Sleep(10);
        }
        check!(GOT_E_ACUTE, "le e accent aigu tape arrive au programme");
        DestroyWindow(win);
        ExitProcess(if FAILURES == 0 { 0 } else { 1 });
    }
}
