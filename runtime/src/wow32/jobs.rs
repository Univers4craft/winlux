//! Versions x86 de SetInformationJobObject et QueryInformationJobObject.
//!
//! Les limites d'un job contiennent des SIZE_T et un ULONG_PTR : la
//! structure JOBOBJECT_BASIC_LIMIT_INFORMATION fait 48 octets pour un
//! programme x86 (64 en 64 bits), JOBOBJECT_EXTENDED_LIMIT_INFORMATION 112
//! (144). Passée telle quelle, la version 64 bits refusait la structure
//! x86, trop courte (ERROR_BAD_LENGTH). Le moteur Chromium du lanceur
//! Minecraft range son service réseau dans un job : faute de job, chaque
//! lancement de ce service était abandonné avant CreateProcess, et le
//! navigateur le relançait en boucle.

use crate::dlls::jobs as native;

const CLASS_BASIC_LIMIT: u32 = 2;
const CLASS_PROCESS_ID_LIST: u32 = 3;
const CLASS_EXTENDED_LIMIT: u32 = 9;

const BASIC32: usize = 48;
const EXTENDED32: usize = 112;
const BASIC64: usize = 64;
const EXTENDED64: usize = 144;

/// Champs de JOBOBJECT_BASIC_LIMIT_INFORMATION : (décalage x86, décalage
/// 64 bits, taille x86, taille 64 bits). Les tailles différentes sont les
/// SIZE_T et ULONG_PTR, étendus sans signe.
const BASIC_FIELDS: [(usize, usize, usize, usize); 9] = [
    (0, 0, 8, 8),   // PerProcessUserTimeLimit
    (8, 8, 8, 8),   // PerJobUserTimeLimit
    (16, 16, 4, 4), // LimitFlags
    (20, 24, 4, 8), // MinimumWorkingSetSize
    (24, 32, 4, 8), // MaximumWorkingSetSize
    (28, 40, 4, 4), // ActiveProcessLimit
    (32, 48, 4, 8), // Affinity
    (36, 56, 4, 4), // PriorityClass
    (40, 60, 4, 4), // SchedulingClass
];

/// Reste de JOBOBJECT_EXTENDED_LIMIT_INFORMATION après la partie de base :
/// IO_COUNTERS (48 octets partout), puis quatre SIZE_T.
fn extended_fields() -> Vec<(usize, usize, usize, usize)> {
    let mut v = BASIC_FIELDS.to_vec();
    v.push((BASIC32, BASIC64, 48, 48));
    for i in 0..4 {
        v.push((BASIC32 + 48 + 4 * i, BASIC64 + 48 + 8 * i, 4, 8));
    }
    v
}

fn fields(class: u32) -> Option<(Vec<(usize, usize, usize, usize)>, usize, usize)> {
    match class {
        CLASS_BASIC_LIMIT => Some((BASIC_FIELDS.to_vec(), BASIC32, BASIC64)),
        CLASS_EXTENDED_LIMIT => Some((extended_fields(), EXTENDED32, EXTENDED64)),
        _ => None,
    }
}

/// Structure x86 → disposition 64 bits.
fn widen_limits(class: u32, x86: &[u8]) -> Vec<u8> {
    let (f, _, size64) = fields(class).expect("classe de limites");
    let mut out = vec![0u8; size64];
    for (o32, o64, n32, _) in f {
        out[o64..o64 + n32].copy_from_slice(&x86[o32..o32 + n32]);
    }
    out
}

/// Disposition 64 bits → structure x86 (SIZE_T tronqués à 32 bits).
fn narrow_limits(class: u32, wide: &[u8]) -> Vec<u8> {
    let (f, size32, _) = fields(class).expect("classe de limites");
    let mut out = vec![0u8; size32];
    for (o32, o64, n32, _) in f {
        out[o32..o32 + n32].copy_from_slice(&wide[o64..o64 + n32]);
    }
    out
}

/// `SetInformationJobObject` d'un programme x86.
pub extern "win64" fn set_information_job_object(
    job: usize,
    class: u32,
    info: u32,
    len: u32,
) -> u32 {
    let Some((_, size32, _)) = fields(class) else {
        return unsafe {
            native::set_information_job_object(job, class, info as usize as *const u8, len) as u32
        };
    };
    if info == 0 || (len as usize) < size32 {
        crate::process::set_last_error(24); // ERROR_BAD_LENGTH
        return 0;
    }
    let x86 = unsafe { std::slice::from_raw_parts(info as usize as *const u8, size32) };
    let wide = widen_limits(class, x86);
    unsafe {
        native::set_information_job_object(job, class, wide.as_ptr(), wide.len() as u32) as u32
    }
}

/// `QueryInformationJobObject` d'un programme x86.
pub extern "win64" fn query_information_job_object(
    job: usize,
    class: u32,
    info: u32,
    len: u32,
    ret_len: u32,
) -> u32 {
    let set_ret = |n: usize| {
        if ret_len != 0 {
            unsafe { (ret_len as usize as *mut u32).write_unaligned(n as u32) }
        }
    };
    if let Some((_, size32, size64)) = fields(class) {
        if info == 0 || (len as usize) < size32 {
            crate::process::set_last_error(24);
            return 0;
        }
        let mut wide = vec![0u8; size64];
        let ok = unsafe {
            native::query_information_job_object(
                job,
                class,
                wide.as_mut_ptr(),
                size64 as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return 0;
        }
        let x86 = narrow_limits(class, &wide);
        unsafe {
            std::ptr::copy_nonoverlapping(x86.as_ptr(), info as usize as *mut u8, size32);
        }
        set_ret(size32);
        return 1;
    }
    if class == CLASS_PROCESS_ID_LIST {
        // Deux DWORD puis des ULONG_PTR : 4 octets par processus en x86.
        if info == 0 || len < 12 {
            crate::process::set_last_error(24);
            return 0;
        }
        let room = (len as usize - 8) / 4;
        let mut wide = vec![0u8; 8 + 8 * room.max(1)];
        let mut got = 0u32;
        let ok = unsafe {
            native::query_information_job_object(
                job,
                class,
                wide.as_mut_ptr(),
                wide.len() as u32,
                &mut got,
            )
        };
        let shown = u32::from_le_bytes(wide[4..8].try_into().unwrap()) as usize;
        let out = info as usize;
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), out as *mut u8, 8);
            for i in 0..shown.min(room) {
                let pid = u64::from_le_bytes(wide[8 + 8 * i..16 + 8 * i].try_into().unwrap());
                ((out + 8 + 4 * i) as *mut u32).write_unaligned(pid as u32);
            }
        }
        set_ret(8 + 4 * shown.min(room));
        return ok as u32;
    }
    let ret = if ret_len == 0 {
        std::ptr::null_mut()
    } else {
        ret_len as usize as *mut u32
    };
    unsafe {
        native::query_information_job_object(job, class, info as usize as *mut u8, len, ret) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limites_x86_elargies_puis_relues() {
        let mem = super::super::alloc_low(4096, false);
        let job = unsafe { crate::dlls::jobs::create_job_object_w(0, std::ptr::null()) };
        assert_ne!(job, 0);
        // JOBOBJECT_EXTENDED_LIMIT_INFORMATION x86 : KILL_ON_JOB_CLOSE,
        // Affinity et ProcessMemoryLimit posés.
        let x86 = mem as *mut u8;
        unsafe {
            std::ptr::write_bytes(x86, 0, EXTENDED32);
            (mem as *mut u8)
                .add(16)
                .cast::<u32>()
                .write_unaligned(0x2000);
            (mem as *mut u8).add(32).cast::<u32>().write_unaligned(0xf);
            (mem as *mut u8)
                .add(96)
                .cast::<u32>()
                .write_unaligned(0x1234_5000);
        }
        // Taille x86 acceptée (la version 64 bits la refusait : 112 < 144).
        assert_eq!(set_information_job_object(job, 9, mem as u32, 112), 1);
        let mut wide = vec![0u8; EXTENDED64];
        unsafe {
            assert_eq!(
                native::query_information_job_object(
                    job,
                    9,
                    wide.as_mut_ptr(),
                    144,
                    std::ptr::null_mut()
                ),
                1
            );
        }
        assert_eq!(u32::from_le_bytes(wide[16..20].try_into().unwrap()), 0x2000);
        assert_eq!(u64::from_le_bytes(wide[48..56].try_into().unwrap()), 0xf);
        assert_eq!(
            u64::from_le_bytes(wide[112..120].try_into().unwrap()),
            0x1234_5000
        );
        // Relu en x86 : 112 octets, sans écrire au-delà.
        let out = mem + 1024;
        let ret = mem + 2048;
        unsafe { std::ptr::write_bytes(out as *mut u8, 0x5a, 200) };
        assert_eq!(
            query_information_job_object(job, 9, out as u32, 112, ret as u32),
            1
        );
        unsafe {
            assert_eq!((ret as *const u32).read(), 112);
            assert_eq!(((out + 16) as *const u32).read(), 0x2000);
            assert_eq!(((out + 32) as *const u32).read(), 0xf);
            assert_eq!(((out + 96) as *const u32).read(), 0x1234_5000);
            assert_eq!(*((out + 112) as *const u8), 0x5a);
        }
        // Limites de base (48 octets en x86).
        assert_eq!(
            query_information_job_object(job, 2, out as u32, 48, ret as u32),
            1
        );
        unsafe { assert_eq!((ret as *const u32).read(), 48) };
        assert_eq!(set_information_job_object(job, 9, mem as u32, 100), 0);
    }

    #[test]
    fn substitution_x86_declaree() {
        let (f, sig) =
            super::super::override_for("KERNEL32.dll", "SetInformationJobObject").unwrap();
        assert_eq!(
            (f, sig),
            (set_information_job_object as *const () as usize, "iiii>i")
        );
        let (f, sig) =
            super::super::override_for("kernel32.dll", "QueryInformationJobObject").unwrap();
        assert_eq!(
            (f, sig),
            (
                query_information_job_object as *const () as usize,
                "iiiii>i"
            )
        );
    }
}
