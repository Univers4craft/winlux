//! Chargement différé servi par le système (Forgejo #38) :
//! `ResolveDelayLoadedAPI` et `DelayLoadFailureHook`
//! (api-ms-win-core-delayload-l1-1-0/1).
//!
//! Un binaire lié pour que le système résolve ses imports différés (sans
//! `__delayLoadHelper2` à lui, ainsi Microsoft.ReactNative.dll de OneDrive)
//! appelle ResolveDelayLoadedAPI au premier appel d'une fonction différée.
//! Sans elle, l'appel partait à l'adresse 0.
//!
//! Sources : documentation publique Microsoft Learn de ResolveDelayLoadedAPI,
//! DelayLoadFailureHook, DELAYLOAD_INFO, DELAYLOAD_PROC_DESCRIPTOR,
//! PDELAYLOAD_FAILURE_DLL_CALLBACK, et la page « Linker support for
//! delay-loaded DLLs » (descripteur ImgDelayDescr, codes dliFailLoadLib (3)
//! et dliFailGetProc (4)) ; format PE/COFF publié (IMAGE_DELAYLOAD_DESCRIPTOR).

const ERROR_MOD_NOT_FOUND: u32 = 126;
const ERROR_PROC_NOT_FOUND: u32 = 127;
const DLI_FAIL_LOAD_LIB: u32 = 3;
const DLI_FAIL_GET_PROC: u32 = 4;

/// DELAYLOAD_INFO (x64, 72 octets).
#[repr(C)]
struct DelayLoadInfo {
    size: u32,
    descriptor: usize,
    thunk: usize,
    dll: usize,
    by_name: u32,
    proc_name: usize,
    module: usize,
    unused: usize,
    last_error: u32,
}

unsafe fn rd32(at: usize) -> u32 {
    std::ptr::read_unaligned(at as *const u32)
}

/// Adresse d'un champ du descripteur : RVA (attribut 1), sinon adresse.
unsafe fn field(parent: usize, attrs: u32, value: u32) -> usize {
    if value == 0 {
        0
    } else if attrs & 1 != 0 {
        parent + value as usize
    } else {
        value as usize
    }
}

unsafe fn cstr(at: usize) -> String {
    std::ffi::CStr::from_ptr(at as *const std::ffi::c_char)
        .to_string_lossy()
        .into_owned()
}

/// Fonction de repli rendue quand l'import reste introuvable : elle
/// échoue proprement (0, ERROR_PROC_NOT_FOUND) au lieu de sauter à 0.
unsafe extern "win64" fn unresolved() -> usize {
    crate::process::set_last_error(ERROR_PROC_NOT_FOUND);
    0
}

/// DelayLoadFailureHook(dll, proc) : adresse de la fonction de repli.
pub unsafe extern "win64" fn delay_load_failure_hook(dll: *const u8, proc: *const u8) -> usize {
    let dll = if dll.is_null() {
        String::new()
    } else {
        cstr(dll as usize)
    };
    // `proc` est un nom, ou un ordinal (pointeur < 0x10000).
    let proc = if (proc as usize) < 0x10000 {
        format!("#{}", proc as usize)
    } else {
        cstr(proc as usize)
    };
    crate::log_warn!(
        "loader",
        "chargement différé : {dll}!{proc} introuvable, fonction de repli (ERROR_PROC_NOT_FOUND)"
    );
    unresolved as *const () as usize
}

/// ResolveDelayLoadedAPI(ParentModuleBase, DelayloadDescriptor,
/// FailureDllHook, FailureSystemHook, ThunkAddress, Flags).
pub unsafe extern "win64" fn resolve_delay_loaded_api(
    parent: usize,
    descriptor: *const u32,
    dll_hook: usize,
    system_hook: usize,
    thunk: *mut usize,
    _flags: u32,
) -> usize {
    if parent == 0 || descriptor.is_null() || thunk.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let d = descriptor as usize;
    let attrs = rd32(d);
    let dll_at = field(parent, attrs, rd32(d + 4));
    let hmod_at = field(parent, attrs, rd32(d + 8));
    let iat = field(parent, attrs, rd32(d + 12));
    let int = field(parent, attrs, rd32(d + 16));
    if dll_at == 0 || iat == 0 || int == 0 || (thunk as usize) < iat {
        crate::process::set_last_error(87);
        return 0;
    }
    let index = (thunk as usize - iat) / 8;
    let entry = std::ptr::read_unaligned((int + index * 8) as *const u64);
    let by_name = entry & (1 << 63) == 0;
    let proc: usize = if by_name {
        field(parent, attrs, entry as u32) + 2
    } else {
        (entry & 0xFFFF) as usize
    };

    let mut module = if hmod_at != 0 {
        std::ptr::read_unaligned(hmod_at as *const usize)
    } else {
        0
    };
    let mut reason = 0;
    if module == 0 {
        module = super::kernel32::load_library_a(dll_at as *const u8);
        if module == 0 {
            reason = DLI_FAIL_LOAD_LIB;
        } else if hmod_at != 0 {
            std::ptr::write_unaligned(hmod_at as *mut usize, module);
        }
    }
    let mut func = 0;
    if module != 0 {
        func = super::kernel32::get_proc_address(module, proc as *const u8);
        if func == 0 {
            reason = DLI_FAIL_GET_PROC;
        }
    }
    if func == 0 {
        let last_error = if reason == DLI_FAIL_LOAD_LIB {
            ERROR_MOD_NOT_FOUND
        } else {
            ERROR_PROC_NOT_FOUND
        };
        crate::log_warn!(
            "loader",
            "ResolveDelayLoadedAPI : {}!{} {}",
            cstr(dll_at),
            if by_name {
                cstr(proc)
            } else {
                format!("#{proc}")
            },
            if reason == DLI_FAIL_LOAD_LIB {
                "DLL introuvable"
            } else {
                "fonction introuvable"
            }
        );
        if dll_hook != 0 {
            let mut info = DelayLoadInfo {
                size: std::mem::size_of::<DelayLoadInfo>() as u32,
                descriptor: d,
                thunk: thunk as usize,
                dll: dll_at,
                by_name: by_name as u32,
                proc_name: proc,
                module,
                unused: 0,
                last_error,
            };
            let hook: unsafe extern "win64" fn(u32, *mut DelayLoadInfo) -> usize =
                std::mem::transmute(dll_hook);
            func = hook(reason, &mut info);
        }
        if func == 0 {
            func = if system_hook != 0 {
                let hook: unsafe extern "win64" fn(usize, usize) -> usize =
                    std::mem::transmute(system_hook);
                hook(dll_at, proc)
            } else {
                delay_load_failure_hook(dll_at as *const u8, proc as *const u8)
            };
        }
        crate::process::set_last_error(last_error);
    }
    if func != 0 {
        std::ptr::write_unaligned(thunk, func);
    }
    func
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "ResolveDelayLoadedAPI" => fn resolve_delay_loaded_api,
        "DelayLoadFailureHook" => fn delay_load_failure_hook,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Image fictive : descripteur, nom de DLL, IAT et INT dans un tampon,
    /// adresses relatives à son début.
    #[test]
    fn resolution_differee_d_une_fonction_de_kernel32() {
        let mut img = vec![0u8; 512];
        let put32 = |img: &mut Vec<u8>, at: usize, v: u32| {
            img[at..at + 4].copy_from_slice(&v.to_le_bytes())
        };
        // Descripteur à 0 : attributs RVA, nom 64, module 96, IAT 128, INT 160.
        put32(&mut img, 0, 1);
        put32(&mut img, 4, 64);
        put32(&mut img, 8, 96);
        put32(&mut img, 12, 128);
        put32(&mut img, 16, 160);
        img[64..77].copy_from_slice(b"kernel32.dll\0");
        // INT : deux entrées par nom (indice + nom à 200 et 240).
        img[160..168].copy_from_slice(&200u64.to_le_bytes());
        img[168..176].copy_from_slice(&240u64.to_le_bytes());
        img[202..218].copy_from_slice(b"GetLastError\0\0\0\0");
        img[242..262].copy_from_slice(b"FonctionInexistante\0");
        let base = img.as_mut_ptr() as usize;
        unsafe {
            let f = resolve_delay_loaded_api(
                base,
                base as *const u32,
                0,
                0,
                (base + 128) as *mut usize,
                0,
            );
            assert_ne!(f, 0);
            assert_eq!(std::ptr::read_unaligned((base + 128) as *const usize), f);
            assert_ne!(std::ptr::read_unaligned((base + 96) as *const usize), 0);
            // Introuvable : la fonction de repli, jamais 0.
            let g = resolve_delay_loaded_api(
                base,
                base as *const u32,
                0,
                0,
                (base + 136) as *mut usize,
                0,
            );
            assert_eq!(g, unresolved as *const () as usize);
        }
    }
}
