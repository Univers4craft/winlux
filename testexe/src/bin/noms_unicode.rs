//! File names outside Latin-1 seen by a real .exe: emoji (UTF-16 surrogate
//! pairs), right-to-left scripts, CJK, ANSI API with the code page, names that
//! fit Windows' 255 UTF-16 units but not Linux's 255 bytes, lone surrogates.
//!
//! Runs in the current directory, in a scratch folder it removes at the end.
#![no_std]
#![no_main]

use core::ptr::null_mut;
use winlux_testexe::*;

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetACP() -> u32;
}

struct W {
    buf: [u16; 1024],
    len: usize,
}

impl W {
    fn new() -> W {
        W { buf: [0; 1024], len: 0 }
    }
    fn of(s: &str) -> W {
        let mut w = W::new();
        w.push(s);
        w
    }
    fn push(&mut self, s: &str) -> &mut W {
        for c in s.encode_utf16() {
            self.unit(c);
        }
        self
    }
    fn unit(&mut self, c: u16) -> &mut W {
        self.buf[self.len] = c;
        self.len += 1;
        self.buf[self.len] = 0;
        self
    }
    fn ptr(&self) -> *const u16 {
        self.buf.as_ptr()
    }
    fn slice(&self) -> &[u16] {
        &self.buf[..self.len]
    }
}

fn wlen(p: &[u16]) -> usize {
    p.iter().position(|&c| c == 0).unwrap_or(p.len())
}

unsafe fn write_file(path: &W, data: &[u8]) -> bool {
    let h = CreateFileW(path.ptr(), 0x4000_0000, 0, null_mut(), 2, 0x80, null_mut());
    if h as usize == usize::MAX {
        return false;
    }
    let mut n = 0;
    let ok = WriteFile(h, data.as_ptr(), data.len() as u32, &mut n, null_mut()) != 0;
    CloseHandle(h);
    ok && n == data.len() as u32
}

unsafe fn read_back(path: &W, want: &[u8]) -> bool {
    let h = CreateFileW(path.ptr(), 0x8000_0000, 1, null_mut(), 3, 0x80, null_mut());
    if h as usize == usize::MAX {
        return false;
    }
    let mut buf = [0u8; 64];
    let mut n = 0;
    let ok = ReadFile(h, buf.as_mut_ptr(), 64, &mut n, null_mut()) != 0;
    CloseHandle(h);
    ok && &buf[..n as usize] == want
}

/// The folder listing gives back exactly `name` (same UTF-16 units).
unsafe fn listed(dir: &W, name: &W) -> bool {
    let mut pattern = W::new();
    pattern.push_w(dir).push("\\*");
    let mut data: Win32FindDataW = core::mem::zeroed();
    let h = FindFirstFileW(pattern.ptr(), &mut data);
    if h as usize == usize::MAX {
        return false;
    }
    let mut found = false;
    loop {
        let n = wlen(&data.file_name);
        if &data.file_name[..n] == name.slice() {
            found = true;
        }
        if FindNextFileW(h, &mut data) == 0 {
            break;
        }
    }
    FindClose(h);
    found
}

impl W {
    fn push_w(&mut self, w: &W) -> &mut W {
        for &c in w.slice() {
            self.unit(c);
        }
        self
    }
}

unsafe fn round_trip(dir: &W, name: &str, label: &str) {
    let leaf = W::of(name);
    let mut path = W::new();
    path.push_w(dir).push("\\").push_w(&leaf);
    let ok = write_file(&path, b"unicode") && read_back(&path, b"unicode") && listed(dir, &leaf);
    check!(ok, label);
    DeleteFileW(path.ptr());
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let dir = W::of("noms-unicode-essai");
        RemoveDirectoryW(dir.ptr());
        check!(CreateDirectoryW(dir.ptr(), null_mut()) != 0, "scratch folder created");

        // 1. Emoji: each one is a surrogate pair in UTF-16.
        round_trip(&dir, "fête 🎉 photo 😀.txt", "emoji name written, read and listed");
        // 2. Right-to-left scripts, with a mark that changes direction.
        round_trip(&dir, "שלום עולם.txt", "Hebrew name");
        round_trip(&dir, "مرحبا \u{200f}بالعالم.txt", "Arabic name with RLM");
        // 3. CJK.
        round_trip(&dir, "日本語のファイル名・テスト.txt", "Japanese name");
        round_trip(&dir, "中文文件名测试.txt", "Chinese name");
        round_trip(&dir, "한국어 파일.txt", "Korean name");

        // 4. Emoji folder, then a file inside it, then a rename.
        let mut sub = W::new();
        sub.push_w(&dir).push("\\📁 dossier");
        let mut a = W::new();
        a.push_w(&sub).push("\\a.txt");
        let mut b = W::new();
        b.push_w(&sub).push("\\✅ fini 👍.txt");
        let ok = CreateDirectoryW(sub.ptr(), null_mut()) != 0
            && write_file(&a, b"x")
            && MoveFileW(a.ptr(), b.ptr()) != 0
            && GetFileAttributesW(b.ptr()) != u32::MAX
            && GetFileAttributesW(a.ptr()) == u32::MAX;
        check!(ok, "emoji folder and rename to an emoji name");
        DeleteFileW(b.ptr());
        DeleteFileW(a.ptr());
        check!(RemoveDirectoryW(sub.ptr()) != 0, "emoji folder removed");

        // 5. ANSI API: "café.txt" in the ANSI code page (1252: é = 0xE9)
        //    must be the same file as L"café.txt".
        let acp = GetACP();
        if acp == 1252 {
            let h = CreateFileA(
                b"noms-unicode-essai\\caf\xe9.txt\0".as_ptr() as *const _,
                0x4000_0000,
                0,
                null_mut(),
                2,
                0x80,
                null_mut(),
            );
            let made = h as usize != usize::MAX;
            if made {
                CloseHandle(h);
            }
            let mut w = W::new();
            w.push_w(&dir).push("\\café.txt");
            check!(made && GetFileAttributesW(w.ptr()) != u32::MAX && listed(&dir, &W::of("café.txt")), "CreateFileA with code page 1252 é");
            DeleteFileW(w.ptr());
        } else {
            check!(true, "CreateFileA skipped (code page is not 1252)");
        }

        // 6. 120 kanji: 120 UTF-16 units (fine for Windows) but 360 bytes in
        //    UTF-8, over Linux's 255-byte limit. Either it works, or it fails
        //    cleanly with ERROR_FILENAME_EXCED_RANGE (206), never another code.
        let mut long = W::new();
        long.push_w(&dir).push("\\");
        for _ in 0..120 {
            long.push("漢");
        }
        long.push(".txt");
        let h = CreateFileW(long.ptr(), 0x4000_0000, 0, null_mut(), 2, 0x80, null_mut());
        let err = GetLastError();
        let worked = h as usize != usize::MAX;
        if worked {
            CloseHandle(h);
            DeleteFileW(long.ptr());
        }
        out(b"  info   long CJK name: ");
        out(if worked { b"created\n" } else { b"refused\n" });
        check!(worked || err == 206, "long CJK name: created, or ERROR_FILENAME_EXCED_RANGE");

        // 7. Lone surrogate: allowed by Windows, impossible to store as UTF-8.
        //    It must not crash nor create a file under another name.
        let mut lone = W::new();
        lone.push_w(&dir).push("\\x").unit(0xD800).push(".txt");
        let h = CreateFileW(lone.ptr(), 0x4000_0000, 0, null_mut(), 2, 0x80, null_mut());
        let worked = h as usize != usize::MAX;
        if worked {
            CloseHandle(h);
        }
        let mut leaf = W::new();
        leaf.push("x").unit(0xD800).push(".txt");
        check!(!worked || listed(&dir, &leaf), "lone surrogate: refused, or listed under the same name");
        DeleteFileW(lone.ptr());

        check!(RemoveDirectoryW(dir.ptr()) != 0, "scratch folder empty and removed");
    }
    finish()
}
