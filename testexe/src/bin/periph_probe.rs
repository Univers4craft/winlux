//! Ce qu'un .exe voit du matériel à un instant donné : lecteurs, écrans,
//! batterie, réseau, manettes (XInput et winmm), cartes son, imprimantes et
//! caméras (avicap32). Sert au banc de branchements simulés : on lance la
//! sonde avant et après chaque branchement et on compare les lignes.
#![no_std]
#![no_main]

use core::ptr::{null, null_mut};
use winlux_testexe::*;

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(
        root: *const u16,
        name: *mut u16,
        name_len: u32,
        serial: *mut u32,
        max_comp: *mut u32,
        flags: *mut u32,
        fs: *mut u16,
        fs_len: u32,
    ) -> i32;
    fn GetSystemPowerStatus(status: *mut [u8; 12]) -> i32;
    fn GetCommandLineA() -> *const u8;
    fn Sleep(ms: u32);
}

#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemMetrics(index: i32) -> i32;
    fn ChangeDisplaySettingsW(mode: *const u8, flags: u32) -> i32;
}

#[link(name = "xinput1_4", kind = "raw-dylib")]
extern "system" {
    fn XInputGetState(user: u32, state: *mut [u8; 16]) -> u32;
}

#[link(name = "winmm", kind = "raw-dylib")]
extern "system" {
    fn joyGetNumDevs() -> u32;
    fn joyGetPosEx(id: u32, info: *mut [u32; 13]) -> u32;
    fn waveOutGetNumDevs() -> u32;
    fn waveInGetNumDevs() -> u32;
}

#[link(name = "winspool.drv", kind = "raw-dylib", modifiers = "+verbatim")]
extern "system" {
    fn EnumPrintersW(
        flags: u32,
        name: *const u16,
        level: u32,
        buf: *mut u8,
        size: u32,
        needed: *mut u32,
        returned: *mut u32,
    ) -> i32;
}

#[link(name = "avicap32", kind = "raw-dylib")]
extern "system" {
    fn capGetDriverDescriptionW(
        index: u32,
        name: *mut u16,
        name_len: i32,
        ver: *mut u16,
        ver_len: i32,
    ) -> i32;
}

#[link(name = "wininet", kind = "raw-dylib")]
extern "system" {
    fn InternetGetConnectedState(flags: *mut u32, reserved: u32) -> i32;
}

static mut PRINTERS: [u8; 8192] = [0; 8192];

/// `periph_probe suivi N` : relit XInput, winmm et les lecteurs chaque
/// seconde pendant N secondes, dans le même processus, pour voir les
/// branchements à chaud tels qu'un jeu déjà lancé les verrait.
unsafe fn follow() -> bool {
    let line = GetCommandLineA();
    let mut len = 0;
    while *line.add(len) != 0 {
        len += 1;
    }
    let s = core::slice::from_raw_parts(line, len);
    let Some(pos) = s.windows(6).position(|w| w == b"suivi ") else {
        return false;
    };
    let mut secs = 0u32;
    for &c in &s[pos + 6..] {
        if !c.is_ascii_digit() {
            break;
        }
        secs = secs * 10 + (c - b'0') as u32;
    }
    for t in 0..secs {
        let mut st = [0u8; 16];
        let r = XInputGetState(0, &mut st);
        let mut info = [0u32; 13];
        info[0] = 52;
        info[1] = 0xff;
        let j = joyGetPosEx(0, &mut info);
        printf(
            c"t=%u xinput0=%u boutons=0x%04x joy0=%u lecteurs=0x%x\n".as_ptr(),
            t,
            r,
            u16::from_le_bytes([st[4], st[5]]) as u32,
            j,
            GetLogicalDrives(),
        );
        Sleep(1000);
    }
    true
}

/// `periph_probe ecran` : passe en 1024x768 comme un jeu en plein écran
/// (CDS_FULLSCREEN), relit la taille pendant 8 s, puis rétablit le mode.
unsafe fn fullscreen_mode() -> bool {
    let line = GetCommandLineA();
    let mut len = 0;
    while *line.add(len) != 0 {
        len += 1;
    }
    let s = core::slice::from_raw_parts(line, len);
    if !s.windows(5).any(|w| w == b"ecran") {
        return false;
    }
    let mut dm = [0u8; 220];
    dm[68..70].copy_from_slice(&220u16.to_le_bytes());
    dm[72..76].copy_from_slice(&0x0018_0000u32.to_le_bytes());
    dm[172..176].copy_from_slice(&1024u32.to_le_bytes());
    dm[176..180].copy_from_slice(&768u32.to_le_bytes());
    let r = ChangeDisplaySettingsW(dm.as_ptr(), 4);
    printf(c"ChangeDisplaySettings 1024x768 -> %d\n".as_ptr(), r);
    for t in 0..16u32 {
        printf(
            c"t=%u.%u s ecran=%dx%d\n".as_ptr(),
            t / 2,
            (t % 2) * 5,
            GetSystemMetrics(0),
            GetSystemMetrics(1),
        );
        Sleep(500);
    }
    let r = ChangeDisplaySettingsW(null(), 0);
    printf(c"retour au mode du registre -> %d\n".as_ptr(), r);
    true
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        if fullscreen_mode() {
            ExitProcess(0)
        }
        if follow() {
            ExitProcess(0)
        }
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let root = [b'A' as u16 + i as u16, b':' as u16, b'\\' as u16, 0];
            let mut name = [0u16; 64];
            let mut fs = [0u16; 32];
            let mut serial = 0u32;
            let ok = GetVolumeInformationW(
                root.as_ptr(),
                name.as_mut_ptr(),
                64,
                &mut serial,
                null_mut(),
                null_mut(),
                fs.as_mut_ptr(),
                32,
            );
            printf(
                c"lecteur %c: type=%u volume=%d nom=\"%ls\" fs=%ls\n".as_ptr(),
                (b'A' + i as u8) as i32,
                GetDriveTypeW(root.as_ptr()),
                ok,
                name.as_ptr(),
                fs.as_ptr(),
            );
        }
        printf(
            c"ecrans=%d principal=%dx%d virtuel=%dx%d\n".as_ptr(),
            GetSystemMetrics(80),
            GetSystemMetrics(0),
            GetSystemMetrics(1),
            GetSystemMetrics(78),
            GetSystemMetrics(79),
        );
        let mut p = [0u8; 12];
        let ok = GetSystemPowerStatus(&mut p);
        printf(
            c"alimentation ok=%d secteur=%u drapeaux=0x%02x pourcent=%u eco=%u\n".as_ptr(),
            ok,
            p[0] as u32,
            p[1] as u32,
            p[2] as u32,
            p[3] as u32,
        );
        let mut flags = 0u32;
        let net = InternetGetConnectedState(&mut flags, 0);
        printf(c"reseau connecte=%d drapeaux=0x%x\n".as_ptr(), net, flags);
        for user in 0..4u32 {
            let mut st = [0u8; 16];
            let r = XInputGetState(user, &mut st);
            if r == 0 {
                let buttons = u16::from_le_bytes([st[4], st[5]]);
                let lx = i16::from_le_bytes([st[8], st[9]]);
                printf(
                    c"xinput %u: branchee boutons=0x%04x lx=%d\n".as_ptr(),
                    user,
                    buttons as u32,
                    lx as i32,
                );
            } else {
                printf(c"xinput %u: absente (%u)\n".as_ptr(), user, r);
            }
        }
        let n = joyGetNumDevs();
        let mut seen = 0;
        for id in 0..n.min(16) {
            let mut info = [0u32; 13];
            info[0] = 52;
            info[1] = 0xff; // JOY_RETURNALL
            if joyGetPosEx(id, &mut info) == 0 {
                printf(
                    c"joystick %u: x=%u y=%u boutons=0x%x\n".as_ptr(),
                    id,
                    info[2],
                    info[3],
                    info[8],
                );
                seen += 1;
            }
        }
        printf(c"joysticks emplacements=%u branches=%d\n".as_ptr(), n, seen);
        printf(
            c"son sorties=%u entrees=%u\n".as_ptr(),
            waveOutGetNumDevs(),
            waveInGetNumDevs(),
        );
        let mut needed = 0u32;
        let mut count = 0u32;
        let buf = core::ptr::addr_of_mut!(PRINTERS) as *mut u8;
        let ok = EnumPrintersW(6, null(), 4, buf, 8192, &mut needed, &mut count);
        printf(c"imprimantes ok=%d nombre=%u\n".as_ptr(), ok, count);
        if ok != 0 {
            for i in 0..count as usize {
                let entry = buf.add(i * 24) as *const *const u16;
                printf(c"  imprimante \"%ls\"\n".as_ptr(), *entry);
            }
        }
        for i in 0..10u32 {
            let mut name = [0u16; 128];
            let mut ver = [0u16; 64];
            if capGetDriverDescriptionW(i, name.as_mut_ptr(), 128, ver.as_mut_ptr(), 64) != 0 {
                printf(
                    c"camera %u: \"%ls\" %ls\n".as_ptr(),
                    i,
                    name.as_ptr(),
                    ver.as_ptr(),
                );
            }
        }
        out(b"fin\n");
        ExitProcess(0)
    }
}
