//! VirtualAlloc2 (kernelbase, memoryapi.h) : réservation avec des
//! paramètres étendus. Le runtime msys2 de Git pour Windows la cherche par
//! GetProcAddress au démarrage et s'arrête sans elle.
//!
//! Microsoft Learn (VirtualAlloc2, MEM_EXTENDED_PARAMETER,
//! MEM_ADDRESS_REQUIREMENTS) : `VirtualAlloc2(Process, BaseAddress, Size,
//! AllocationType, PageProtection, ExtendedParameters, ParameterCount)`.
//! Un paramètre étendu fait 16 octets : son type dans les 8 bits bas du
//! premier mot, puis une valeur ou un pointeur. Le type
//! MemExtendedParameterAddressRequirements (1) désigne une
//! MEM_ADDRESS_REQUIREMENTS : adresse de début la plus basse, adresse de
//! fin la plus haute et alignement (0 : la granularité, 64 Kio). Le nœud
//! NUMA (2) et les autres types sont sans effet dans Winlux.

use std::ffi::c_void;

const MEM_TOP_DOWN: u32 = 0x10_0000;
const GRANULARITY: usize = 0x1_0000;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_ENOUGH_MEMORY: u32 = 8;
const ADDRESS_REQUIREMENTS: u8 = 1;

/// Bornes demandées : [bas, haut] (haut compris), alignement.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Requirements {
    lowest: usize,
    highest: usize,
    alignment: usize,
}

unsafe fn requirements(params: *const u8, count: u32) -> Result<Option<Requirements>, u32> {
    if count == 0 {
        return Ok(None);
    }
    if params.is_null() {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let mut found = None;
    for i in 0..count as usize {
        let p = params.add(i * 16);
        let kind = *p;
        if kind != ADDRESS_REQUIREMENTS {
            continue;
        }
        let req = std::ptr::read_unaligned(p.add(8) as *const *const usize);
        if req.is_null() {
            continue;
        }
        let lowest = std::ptr::read_unaligned(req);
        let highest = std::ptr::read_unaligned(req.add(1));
        let alignment = std::ptr::read_unaligned(req.add(2));
        let alignment = if alignment == 0 {
            GRANULARITY
        } else {
            alignment
        };
        if !alignment.is_power_of_two() || alignment < GRANULARITY {
            return Err(ERROR_INVALID_PARAMETER);
        }
        let highest = if highest == 0 { usize::MAX } else { highest };
        if highest <= lowest {
            return Err(ERROR_INVALID_PARAMETER);
        }
        found = Some(Requirements {
            lowest,
            highest,
            alignment,
        });
    }
    Ok(found)
}

/// Plages occupées du processus, lues dans /proc/self/maps, triées.
fn occupied() -> Vec<(usize, usize)> {
    let text = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let mut v: Vec<(usize, usize)> = text
        .lines()
        .filter_map(|l| {
            let range = l.split_whitespace().next()?;
            let (a, b) = range.split_once('-')?;
            Some((
                usize::from_str_radix(a, 16).ok()?,
                usize::from_str_radix(b, 16).ok()?,
            ))
        })
        .collect();
    v.sort_unstable();
    v
}

/// Adresses candidates, alignées, où `size` octets tiennent entre les
/// plages occupées et à l'intérieur de [lowest, highest]. Du bas vers le
/// haut, ou du haut vers le bas avec MEM_TOP_DOWN.
fn candidates(
    busy: &[(usize, usize)],
    req: Requirements,
    size: usize,
    top_down: bool,
) -> Vec<usize> {
    let align_up = |x: usize| {
        x.checked_add(req.alignment - 1)
            .map(|v| v & !(req.alignment - 1))
    };
    let limit = req.highest.saturating_add(1);
    let mut gaps = Vec::new();
    let mut cursor = req.lowest;
    for &(a, b) in busy
        .iter()
        .chain(std::iter::once(&(usize::MAX, usize::MAX)))
    {
        if b <= cursor {
            continue;
        }
        let gap_end = a.min(limit);
        if gap_end > cursor {
            gaps.push((cursor, gap_end));
        }
        cursor = cursor.max(b);
        if cursor >= limit {
            break;
        }
    }
    let mut out = Vec::new();
    for (start, end) in gaps {
        if top_down {
            if let Some(last) = end.checked_sub(size) {
                let at = last & !(req.alignment - 1);
                if at >= start {
                    out.push(at);
                }
            }
        } else if let Some(at) = align_up(start) {
            if at.checked_add(size).is_some_and(|e| e <= end) {
                out.push(at);
            }
        }
    }
    if top_down {
        out.reverse();
    }
    out
}

pub unsafe extern "win64" fn virtual_alloc2(
    process: usize,
    base: *mut c_void,
    size: usize,
    kind: u32,
    protect: u32,
    params: *const u8,
    count: u32,
) -> *mut c_void {
    let req = match requirements(params, count) {
        Ok(r) => r,
        Err(e) => {
            crate::process::set_last_error(e);
            return std::ptr::null_mut();
        }
    };
    let top_down = kind & MEM_TOP_DOWN != 0;
    let kind = kind & !MEM_TOP_DOWN;
    let Some(addr) = crate::dlls::lookup("kernel32", "VirtualAllocEx") else {
        crate::process::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
        return std::ptr::null_mut();
    };
    let virtual_alloc_ex: unsafe extern "win64" fn(usize, usize, usize, u32, u32) -> usize =
        std::mem::transmute(addr);
    let alloc = |at: usize| virtual_alloc_ex(process, at, size, kind, protect) as *mut c_void;
    let Some(req) = req.filter(|_| base.is_null()) else {
        return alloc(base as usize);
    };
    if size == 0 {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return std::ptr::null_mut();
    }
    let rounded = (size + GRANULARITY - 1) & !(GRANULARITY - 1);
    for at in candidates(&occupied(), req, rounded, top_down) {
        let p = alloc(at);
        if !p.is_null() {
            return p;
        }
    }
    crate::process::set_last_error(ERROR_NOT_ENOUGH_MEMORY);
    std::ptr::null_mut()
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "VirtualAlloc2" => fn virtual_alloc2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trous_entre_les_plages_occupees() {
        let busy = [(0x10_0000, 0x20_0000), (0x40_0000, 0x50_0000)];
        let req = Requirements {
            lowest: 0x8_0000,
            highest: 0x5F_FFFF,
            alignment: GRANULARITY,
        };
        assert_eq!(
            candidates(&busy, req, 0x10_0000, false),
            vec![0x20_0000, 0x50_0000]
        );
        assert_eq!(
            candidates(&busy, req, 0x10_0000, true),
            vec![0x50_0000, 0x30_0000]
        );
        // Le premier trou (0x80000–0x100000) est trop petit pour 1 Mio,
        // mais pas pour 64 Kio.
        assert_eq!(candidates(&busy, req, GRANULARITY, false)[0], 0x8_0000);
    }

    /// Réservation dans une plage imposée par MEM_ADDRESS_REQUIREMENTS,
    /// comme le runtime msys2, puis sans paramètre étendu.
    #[test]
    fn reservation_dans_une_plage() {
        const MEM_RESERVE: u32 = 0x2000;
        const MEM_COMMIT: u32 = 0x1000;
        const MEM_RELEASE: u32 = 0x8000;
        let req: [usize; 3] = [0x7_0000_0000, 0x7_FFFF_FFFF, 0];
        let mut param = [0u8; 16];
        param[0] = ADDRESS_REQUIREMENTS;
        param[8..16].copy_from_slice(&(req.as_ptr() as usize).to_le_bytes());
        unsafe {
            let p = virtual_alloc2(
                usize::MAX,
                std::ptr::null_mut(),
                0x20_0000,
                MEM_RESERVE | MEM_COMMIT | MEM_TOP_DOWN,
                0x04,
                param.as_ptr(),
                1,
            );
            assert!(!p.is_null());
            let a = p as usize;
            assert!((0x7_0000_0000..0x8_0000_0000).contains(&a), "{a:#x}");
            assert_eq!(a % GRANULARITY, 0);
            *(p as *mut u64) = 42;
            assert_eq!(crate::dlls::kernel32::virtual_free(p, 0, MEM_RELEASE), 1);

            let q = virtual_alloc2(
                usize::MAX,
                std::ptr::null_mut(),
                4096,
                MEM_RESERVE | MEM_COMMIT,
                0x04,
                std::ptr::null(),
                0,
            );
            assert!(!q.is_null());
            assert_eq!(crate::dlls::kernel32::virtual_free(q, 0, MEM_RELEASE), 1);

            // Alignement plus petit que la granularité : refusé.
            let mauvais: [usize; 3] = [0, 0, 0x1000];
            param[8..16].copy_from_slice(&(mauvais.as_ptr() as usize).to_le_bytes());
            let r = virtual_alloc2(
                usize::MAX,
                std::ptr::null_mut(),
                4096,
                MEM_RESERVE,
                0x04,
                param.as_ptr(),
                1,
            );
            assert!(r.is_null());
        }
    }
}
