//! Avis de chargement de DLL (Forgejo #41) : `LdrRegisterDllNotification`
//! et `LdrUnregisterDllNotification`.
//!
//! Microsoft.ReactNative.dll (OneDrive) cherche LdrRegisterDllNotification
//! par GetProcAddress pendant son initialisation et appelle le résultat
//! sans le vérifier : sans elle, l'appel partait à l'adresse 0.
//!
//! Source : documentation publique Microsoft Learn de
//! LdrRegisterDllNotification, LdrUnregisterDllNotification,
//! LdrDllNotification (LDR_DLL_NOTIFICATION_REASON_LOADED (1),
//! _UNLOADED (2), LDR_DLL_LOADED_NOTIFICATION_DATA : Flags, FullDllName,
//! BaseDllName, DllBase, SizeOfImage).

use std::sync::Mutex;

const STATUS_SUCCESS: u32 = 0;
const STATUS_INVALID_PARAMETER: u32 = 0xC000_000D;
pub const REASON_LOADED: u32 = 1;

/// Rappels inscrits : (témoin, fonction, contexte).
static CALLBACKS: Mutex<Vec<(usize, usize, usize)>> = Mutex::new(Vec::new());

fn callbacks() -> std::sync::MutexGuard<'static, Vec<(usize, usize, usize)>> {
    CALLBACKS.lock().unwrap_or_else(|e| e.into_inner())
}

pub unsafe extern "win64" fn ldr_register_dll_notification(
    flags: u32,
    function: usize,
    context: usize,
    cookie: *mut usize,
) -> u32 {
    if flags != 0 || function == 0 || cookie.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0x1000);
    let id = NEXT.fetch_add(0x10, std::sync::atomic::Ordering::Relaxed);
    callbacks().push((id, function, context));
    *cookie = id;
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn ldr_unregister_dll_notification(cookie: usize) -> u32 {
    let mut cbs = callbacks();
    let before = cbs.len();
    cbs.retain(|(id, _, _)| *id != cookie);
    if cbs.len() == before {
        STATUS_INVALID_PARAMETER
    } else {
        STATUS_SUCCESS
    }
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[repr(C)]
struct LoadedData {
    flags: u32,
    full_name: *const UnicodeString,
    base_name: *const UnicodeString,
    base: usize,
    size: u32,
}

/// Prévient les rappels inscrits qu'une DLL vient d'être chargée (1) ou
/// va être déchargée (2). Le chemin est donné sous sa forme Windows.
pub fn notify(reason: u32, full_name: &str, base_name: &str, base: usize, size: usize) {
    let list = callbacks().clone();
    if list.is_empty() {
        return;
    }
    let full: Vec<u16> = full_name.encode_utf16().chain(std::iter::once(0)).collect();
    let short: Vec<u16> = base_name.encode_utf16().chain(std::iter::once(0)).collect();
    let us = |w: &Vec<u16>| UnicodeString {
        length: ((w.len() - 1) * 2) as u16,
        maximum_length: (w.len() * 2) as u16,
        buffer: w.as_ptr(),
    };
    let (full_us, short_us) = (us(&full), us(&short));
    let data = LoadedData {
        flags: 0,
        full_name: &full_us,
        base_name: &short_us,
        base,
        size: size as u32,
    };
    for (_, function, context) in list {
        unsafe {
            let f: unsafe extern "win64" fn(u32, *const LoadedData, usize) =
                std::mem::transmute(function);
            f(reason, &data, context);
        }
    }
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "LdrRegisterDllNotification" => fn ldr_register_dll_notification,
        "LdrUnregisterDllNotification" => fn ldr_unregister_dll_notification,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: Mutex<Vec<(u32, String, usize, usize)>> = Mutex::new(Vec::new());

    unsafe extern "win64" fn on_dll(reason: u32, data: *const LoadedData, context: usize) {
        let d = &*data;
        let name = &*d.base_name;
        let units = std::slice::from_raw_parts(name.buffer, name.length as usize / 2);
        SEEN.lock()
            .unwrap()
            .push((reason, String::from_utf16_lossy(units), d.base, context));
    }

    #[test]
    fn avis_de_chargement_de_dll() {
        unsafe {
            let mut cookie = 0usize;
            assert_eq!(
                ldr_register_dll_notification(1, on_dll as usize, 7, &mut cookie),
                STATUS_INVALID_PARAMETER
            );
            assert_eq!(
                ldr_register_dll_notification(0, on_dll as usize, 7, &mut cookie),
                STATUS_SUCCESS
            );
            notify(
                REASON_LOADED,
                "C:\\x\\essai.dll",
                "essai.dll",
                0x1000,
                0x2000,
            );
            assert_eq!(ldr_unregister_dll_notification(cookie), STATUS_SUCCESS);
            assert_eq!(
                ldr_unregister_dll_notification(cookie),
                STATUS_INVALID_PARAMETER
            );
            notify(REASON_LOADED, "C:\\x\\autre.dll", "autre.dll", 0x3000, 0x10);
        }
        let seen = SEEN.lock().unwrap();
        assert_eq!(seen.as_slice(), &[(1, "essai.dll".to_string(), 0x1000, 7)]);
    }
}
