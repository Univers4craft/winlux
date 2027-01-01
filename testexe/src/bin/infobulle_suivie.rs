//! Test PE (#938) : infobulle en mode suivi, montrée par le programme.
//! C'est la suite d'appels de WinForms (ToolTip.Show, utilisé par les
//! barres ToolStrip de Paint.NET) : une fenêtre tooltips_class32 créée
//! avec TTS_ALWAYSTIP | TTS_NOPREFIX seuls (ni WS_POPUP ni ExStyle, #1714)
//! et possédée par la fenêtre du programme, un outil TTF_TRACK | TTF_ABSOLUTE
//! (TTM_ADDTOOLW), puis TTM_TRACKPOSITION et TTM_TRACKACTIVATE(TRUE).
//!
//! Réussit si l'infobulle est visible, à la position demandée et à la
//! taille que rend TTM_GETBUBBLESIZE, puis cachée par
//! TTM_TRACKACTIVATE(FALSE). `scripts/test-infobulle-suivie.sh` en prend
//! une capture pendant les quatre secondes où elle reste affichée.

#![no_std]
#![no_main]

use winlux_testexe::*;

#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn IsWindowVisible(hwnd: Handle) -> i32;
}

#[repr(C)]
struct ToolInfoW {
    cb_size: u32,
    flags: u32,
    hwnd: Handle,
    id: usize,
    rect: Rect,
    hinst: Handle,
    text: *const u16,
    param: isize,
    reserved: usize,
}

const TTM_ADDTOOLW: u32 = 0x0432;
const TTM_TRACKACTIVATE: u32 = 0x0411;
const TTM_TRACKPOSITION: u32 = 0x0412;
const TTM_GETBUBBLESIZE: u32 = 0x041E;
const TTF_TRACK: u32 = 0x0020;
const TTF_ABSOLUTE: u32 = 0x0080;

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
            wnd_proc: DefWindowProcA as *const () as usize,
            cls_extra: 0,
            wnd_extra: 0,
            instance: core::ptr::null_mut(),
            icon: core::ptr::null_mut(),
            cursor: core::ptr::null_mut(),
            background: GetSysColorBrush(15),
            menu_name: core::ptr::null(),
            class_name: c"WinluxInfobulleSuivie".as_ptr(),
            icon_sm: core::ptr::null_mut(),
        };
        check!(RegisterClassExA(&wc) != 0, "RegisterClassExA");
        let win = CreateWindowExA(
            0,
            c"WinluxInfobulleSuivie".as_ptr(),
            c"InfobulleSuivie".as_ptr(),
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
        // Comme WinForms (ToolTip.CreateParams) : TTS_ALWAYSTIP |
        // TTS_NOPREFIX seuls, ExStyle 0, possédée par la fenêtre du
        // programme. L'infobulle doit quand même être WS_POPUP et
        // WS_EX_TOOLWINDOW (#1714).
        let tip = CreateWindowExA(
            0,
            c"tooltips_class32".as_ptr(),
            core::ptr::null(),
            0x3,
            0,
            0,
            0,
            0,
            win,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        );
        check!(!tip.is_null(), "infobulle creee");
        check!(
            GetWindowLongA(tip, -16) as u32 & 0x8000_0000 != 0,
            "infobulle WS_POPUP"
        );
        check!(
            GetWindowLongA(tip, -20) as u32 & 0x80 != 0,
            "infobulle WS_EX_TOOLWINDOW"
        );
        // « Rectangle » en UTF-16.
        let text: [u16; 10] = [
            b'R' as u16,
            b'e' as u16,
            b'c' as u16,
            b't' as u16,
            b'a' as u16,
            b'n' as u16,
            b'g' as u16,
            b'l' as u16,
            b'e' as u16,
            0,
        ];
        let mut ti = ToolInfoW {
            cb_size: core::mem::size_of::<ToolInfoW>() as u32,
            flags: TTF_TRACK | TTF_ABSOLUTE,
            hwnd: win,
            id: 1,
            rect: core::mem::zeroed(),
            hinst: core::ptr::null_mut(),
            text: text.as_ptr(),
            param: 0,
            reserved: 0,
        };
        let lp = &mut ti as *mut ToolInfoW as isize;
        check!(SendMessageW(tip, TTM_ADDTOOLW, 0, lp) == 1, "TTM_ADDTOOLW");
        pump(300);
        SendMessageW(tip, TTM_TRACKPOSITION, 0, (180 << 16) | 160);
        SendMessageW(tip, TTM_TRACKACTIVATE, 1, lp);
        pump(300);
        let visible = IsWindowVisible(tip) != 0;
        let mut r: Rect = core::mem::zeroed();
        GetWindowRect(tip, &mut r);
        let size = SendMessageW(tip, TTM_GETBUBBLESIZE, 0, lp);
        printf(
            c"infobulle visible=%d rect=(%d,%d %dx%d) bulle=%dx%d\n".as_ptr(),
            visible as i32,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            (size & 0xFFFF) as i32,
            ((size >> 16) & 0xFFFF) as i32,
        );
        check!(visible, "infobulle affichee apres TTM_TRACKACTIVATE");
        check!(
            r.left == 160 && r.top == 180,
            "infobulle a la position suivie"
        );
        check!(
            r.right - r.left == (size & 0xFFFF) as i32
                && r.bottom - r.top == ((size >> 16) & 0xFFFF) as i32,
            "taille de TTM_GETBUBBLESIZE"
        );
        let mut c: Rect = core::mem::zeroed();
        GetClientRect(tip, &mut c);
        check!(
            c.right == r.right - r.left && c.bottom == r.bottom - r.top,
            "infobulle sans cadre (zone client = bulle)"
        );
        // Laissée affichée pour la capture du script.
        pump(4000);
        SendMessageW(tip, TTM_TRACKACTIVATE, 0, lp);
        pump(200);
        check!(IsWindowVisible(tip) == 0, "infobulle cachee");
        DestroyWindow(tip);
        DestroyWindow(win);
        ExitProcess(if FAILURES == 0 { 0 } else { 1 });
    }
}
