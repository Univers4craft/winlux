//! CryptProtectData et CryptUnprotectData des programmes x86.
//!
//! DATA_BLOB vaut { DWORD cbData; BYTE *pbData; } (dpapi.h public) : 8
//! octets en x86, 16 en x64. La version 64 bits lisait le pointeur des
//! données à +8, au-delà du DATA_BLOB x86 : le moteur Chromium du lanceur
//! Minecraft (cookies et mots de passe chiffrés au démarrage) plantait
//! dans une copie depuis l'adresse 0. La description rendue par
//! CryptUnprotectData (LPWSTR*) revenait aussi sur 8 octets.
//!
//! Chaque blob est recopié à la disposition 64 bits, puis le résultat
//! (mémoire de LocalAlloc, sous 4 Go dans un processus x86) est rendu à la
//! disposition x86.

use crate::dlls::dpapi::{self as dp, DataBlob};

unsafe fn rd(a: u32, off: u32) -> u32 {
    ((a + off) as usize as *const u32).read_unaligned()
}
unsafe fn wr(a: u32, off: u32, v: u32) {
    ((a + off) as usize as *mut u32).write_unaligned(v)
}

/// DATA_BLOB x86 → 64 bits (`None` pour un pointeur nul).
unsafe fn blob64(p: u32) -> Option<DataBlob> {
    (p != 0).then(|| DataBlob {
        cb: rd(p, 0),
        pb: rd(p, 4) as usize as *mut u8,
    })
}

fn ptr(b: &Option<DataBlob>) -> *const DataBlob {
    b.as_ref()
        .map_or(std::ptr::null(), |b| b as *const DataBlob)
}

unsafe fn put32(out: u32, b: &DataBlob) {
    wr(out, 0, b.cb);
    wr(out, 4, b.pb as usize as u32);
}

extern "win64" fn protect(
    input: u32,
    desc: u32,
    entropy: u32,
    reserved: u32,
    prompt: u32,
    flags: u32,
    output: u32,
) -> i32 {
    unsafe {
        let (i, e) = (blob64(input), blob64(entropy));
        let mut o = DataBlob {
            cb: 0,
            pb: std::ptr::null_mut(),
        };
        let out = if output == 0 {
            std::ptr::null_mut()
        } else {
            &mut o as *mut DataBlob
        };
        let r = dp::CryptProtectData(
            ptr(&i),
            desc as usize as *const u16,
            ptr(&e),
            reserved as usize,
            prompt as usize,
            flags,
            out,
        );
        if r != 0 {
            put32(output, &o);
        }
        r
    }
}

extern "win64" fn unprotect(
    input: u32,
    desc_out: u32,
    entropy: u32,
    reserved: u32,
    prompt: u32,
    flags: u32,
    output: u32,
) -> i32 {
    unsafe {
        let (i, e) = (blob64(input), blob64(entropy));
        let mut o = DataBlob {
            cb: 0,
            pb: std::ptr::null_mut(),
        };
        let mut desc: *mut u16 = std::ptr::null_mut();
        let out = if output == 0 {
            std::ptr::null_mut()
        } else {
            &mut o as *mut DataBlob
        };
        let d = if desc_out == 0 {
            std::ptr::null_mut()
        } else {
            &mut desc as *mut *mut u16
        };
        let r = dp::CryptUnprotectData(
            ptr(&i),
            d,
            ptr(&e),
            reserved as usize,
            prompt as usize,
            flags,
            out,
        );
        if r != 0 {
            put32(output, &o);
            if desc_out != 0 {
                wr(desc_out, 0, desc as usize as u32);
            }
        }
        r
    }
}

pub fn override_for(func: &str) -> Option<(usize, &'static str)> {
    Some(match func {
        "CryptProtectData" => (protect as *const () as usize, "iiiiiii>i"),
        "CryptUnprotectData" => (unprotect as *const () as usize, "iiiiiii>i"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn low(len: usize) -> u32 {
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                -1,
                0,
            )
        };
        assert_ne!(p, libc::MAP_FAILED);
        p as usize as u32
    }

    /// Aller-retour avec des DATA_BLOB x86 suivis d'une garde. Le tas des
    /// tests n'est pas forcément sous 4 Go : seul le chemin des
    /// structures est vérifié ici, la relecture passe par le blob 64 bits.
    #[test]
    fn blobs_x86_lus_et_ecrits_sur_8_octets() {
        let mem = low(4096);
        unsafe {
            let data = b"secret";
            std::ptr::copy_nonoverlapping(data.as_ptr(), (mem + 256) as usize as *mut u8, 6);
            // Entrée à +0, sortie à +16 suivie d'une garde à +24.
            wr(mem, 0, 6);
            wr(mem, 4, mem + 256);
            wr(mem, 24, 0x5a5a_5a5a);
            let b = blob64(mem).unwrap();
            assert_eq!((b.cb, b.pb as usize as u32), (6, mem + 256));
            put32(
                mem + 16,
                &DataBlob {
                    cb: 9,
                    pb: 0x1234_5678 as *mut u8,
                },
            );
            assert_eq!(
                (rd(mem, 16), rd(mem, 20), rd(mem, 24)),
                (9, 0x1234_5678, 0x5a5a_5a5a)
            );
            assert!(blob64(0).is_none());
        }
        assert!(override_for("CryptProtectData").is_some());
        assert!(override_for("CryptUnprotectData").is_some());
        assert!(override_for("CryptProtectMemory").is_none());
    }
}
