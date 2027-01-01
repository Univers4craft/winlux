//! ntdll : fonctions Nt* et Rtl* du noyau NT, couche basse utilisée par
//! kernel32, msvcrt et de nombreuses applications Windows. Le runtime Winlux
//! en fournit des implémentations natives Linux ou des stubs raisonnables.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

// ---------- Constantes NTSTATUS ----------

const STATUS_SUCCESS: i32 = 0;
const STATUS_NOT_IMPLEMENTED: i32 = 0xC000_0002u32 as i32;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
const STATUS_INVALID_HANDLE: i32 = 0xC000_0008u32 as i32;
const STATUS_PENDING: u32 = 0x103;
const STATUS_OBJECT_NAME_INVALID: i32 = 0xC000_0033u32 as i32;
const STATUS_TIMEOUT: i32 = 0x0000_0102u32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
const STATUS_ACCESS_DENIED: i32 = 0xC000_0022u32 as i32;
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035u32 as i32;
const STATUS_UNSUCCESSFUL: i32 = 0xC000_0001u32 as i32;
const STATUS_INVALID_INFO_CLASS: i32 = 0xC000_0003u32 as i32;

use super::lock;

// ============================================================
//  Fonctions Rtl* existantes (inchangées)
// ============================================================

pub unsafe extern "win64" fn rtl_get_current_peb() -> usize {
    crate::process::peb()
}
pub extern "win64" fn rtl_get_current_teb() -> usize {
    crate::process::teb()
}
pub extern "win64" fn rtl_get_last_win32_error() -> u32 {
    crate::process::last_error()
}
pub extern "win64" fn rtl_set_last_win32_error(code: u32) {
    crate::process::set_last_error(code);
}

/// RtlGetVersion : Learn documente une seule valeur de retour,
/// STATUS_SUCCESS. Contrairement à GetVersionExW, la taille annoncée dans
/// `dwOSVersionInfoSize` n'est pas un motif de refus : Avalonia déclare
/// `szCSDVersion` en chaîne ANSI de 128 octets (structure de 148 octets) et
/// lève « RtlGetVersion failed! » au moindre code d'échec, ce qui empêchait
/// ShareX 22.5 de démarrer. On remplit les champs qui tiennent dans la taille
/// annoncée, sans jamais écrire au-delà ; RTL_OSVERSIONINFOEXW (284 octets)
/// reçoit en plus ses champs étendus (poste de travail, sans service pack).
pub unsafe extern "win64" fn rtl_get_version(info: *mut u16) -> i32 {
    if info.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let bytes = info as *mut u8;
    let size = std::ptr::read_unaligned(bytes as *const u32) as usize;
    // dwMajorVersion, dwMinorVersion, dwBuildNumber, dwPlatformId : les
    // mêmes valeurs que GetVersionExW.
    for (i, v) in [10u32, 0, 19045, 2].into_iter().enumerate() {
        let off = 4 + 4 * i;
        if off + 4 <= size {
            std::ptr::write_unaligned(bytes.add(off) as *mut u32, v);
        }
    }
    // szCSDVersion[128] (WCHAR) : vide, effacé dans la limite de la taille.
    if size > 20 {
        std::ptr::write_bytes(bytes.add(20), 0, (size - 20).min(256));
    }
    // Champs de RTL_OSVERSIONINFOEXW : wServicePackMajor/Minor, wSuiteMask,
    // wProductType (VER_NT_WORKSTATION), wReserved.
    if size >= 284 {
        std::ptr::write_unaligned(bytes.add(276) as *mut u16, 0);
        std::ptr::write_unaligned(bytes.add(278) as *mut u16, 0);
        std::ptr::write_unaligned(bytes.add(280) as *mut u16, 0x0100); // VER_SUITE_SINGLEUSERTS
        *bytes.add(282) = 1; // VER_NT_WORKSTATION
        *bytes.add(283) = 0;
    }
    STATUS_SUCCESS
}

/// RtlGetNtVersionNumbers : non documentée par Microsoft. Forme décrite par
/// Geoff Chappell (geoffchappell.com, « RtlGetNtVersionNumbers ») : trois
/// pointeurs facultatifs (majeur, mineur, build), sans valeur de retour. Les
/// 16 bits bas du build sont le numéro de build, les 4 bits hauts le type de
/// build, 0xF pour une version commerciale (Dennis Babkin, dennisbabkin.com,
/// « How to get the true OS version »). Appelée par le runtime msys2 de Git
/// pour Windows (mintty, cygpath). Les numéros sont ceux de GetVersionExW,
/// pour que les deux voies annoncent la même version.
pub unsafe extern "win64" fn rtl_get_nt_version_numbers(
    major: *mut u32,
    minor: *mut u32,
    build: *mut u32,
) {
    let mut info = [0u16; 142];
    std::ptr::write_unaligned(info.as_mut_ptr() as *mut u32, 284);
    crate::dlls::kernel32::get_version_ex_w(info.as_mut_ptr());
    let lire = |i: usize| std::ptr::read_unaligned(info.as_ptr().add(i) as *const u32);
    if !major.is_null() {
        std::ptr::write_unaligned(major, lire(2));
    }
    if !minor.is_null() {
        std::ptr::write_unaligned(minor, lire(4));
    }
    if !build.is_null() {
        std::ptr::write_unaligned(build, 0xF000_0000 | (lire(6) & 0xFFFF));
    }
}

/// Famille d'appareil rendue par RtlConvertDeviceFamilyInfoToString (#2222) :
/// valeur « Windows.Desktop » documentée pour AnalyticsVersionInfo.DeviceFamily
/// (« Desktop PCs and tablets »).
const DEVICE_FAMILY: &str = "Windows.Desktop";
/// Forme d'appareil : « Unknown », valeur 0 de la table DeviceForm documentée
/// (Microsoft-Windows-Deployment), Winlux ne la connaît pas.
const DEVICE_FORM: &str = "Unknown";

/// RtlConvertDeviceFamilyInfoToString (#2222). Tailles en octets
/// (`_Out_writes_bytes_`), zéro final compris. Choix non documenté, nommé
/// comme tel : si un tampon manque ou est trop court, les deux tailles
/// requises sont écrites, rien n'est copié et STATUS_BUFFER_TOO_SMALL est
/// rendu.
pub unsafe extern "win64" fn rtl_convert_device_family_info_to_string(
    family_size: *mut u32,
    form_size: *mut u32,
    family: *mut u16,
    form: *mut u16,
) -> u32 {
    if family_size.is_null() || form_size.is_null() {
        return STATUS_INVALID_PARAMETER as u32;
    }
    let family_w: Vec<u16> = DEVICE_FAMILY.encode_utf16().chain(Some(0)).collect();
    let form_w: Vec<u16> = DEVICE_FORM.encode_utf16().chain(Some(0)).collect();
    let need_family = (family_w.len() * 2) as u32;
    let need_form = (form_w.len() * 2) as u32;
    let fits = !family.is_null()
        && !form.is_null()
        && *family_size >= need_family
        && *form_size >= need_form;
    *family_size = need_family;
    *form_size = need_form;
    if !fits {
        return STATUS_BUFFER_TOO_SMALL as u32;
    }
    std::ptr::copy_nonoverlapping(family_w.as_ptr(), family, family_w.len());
    std::ptr::copy_nonoverlapping(form_w.as_ptr(), form, form_w.len());
    STATUS_SUCCESS as u32
}

pub extern "win64" fn rtl_nt_status_to_dos_error(status: i32) -> u32 {
    // Facilité FACILITY_NTWIN32 (7) : le champ code est une erreur Win32
    // ([MS-ERREF] 2.3). libuv range ainsi l'erreur d'un ReadFile bloquant
    // (0xC007006D pour ERROR_BROKEN_PIPE) et la relit par cette fonction ;
    // sans ce cas, VSCodium voyait « read UNKNOWN » au lieu d'une fin de
    // fichier (#739).
    let s = status as u32;
    if s >> 30 != 0 && (s >> 16) & 0x0FFF == 7 {
        return s & 0xFFFF;
    }
    match s {
        0 => 0,
        0x0000_0102 => 258,   // WAIT_TIMEOUT
        0xC000_0005 => 998,   // STATUS_ACCESS_VIOLATION → ERROR_NOACCESS
        0xC000_0008 => 6,     // STATUS_INVALID_HANDLE
        0xC000_000D => 87,    // STATUS_INVALID_PARAMETER
        0xC000_0022 => 5,     // STATUS_ACCESS_DENIED
        0xC000_0023 => 122,   // STATUS_BUFFER_TOO_SMALL
        0xC000_0034 => 2,     // STATUS_OBJECT_NAME_NOT_FOUND → ERROR_FILE_NOT_FOUND
        0xC000_0035 => 3,     // STATUS_OBJECT_PATH_NOT_FOUND → ERROR_PATH_NOT_FOUND
        0xC000_003A => 3,     // STATUS_OBJECT_PATH_NOT_FOUND
        0xC000_0094 => 534,   // STATUS_FLOAT_MULTIPLE_TRAPS
        0xC000_00BA => 32,    // STATUS_SHARING_VIOLATION
        0xC000_0135 => 126,   // STATUS_DLL_NOT_FOUND
        0x0000_0103 => 997,   // STATUS_PENDING → ERROR_IO_PENDING
        0xC000_0001 => 31,    // STATUS_UNSUCCESSFUL → ERROR_GEN_FAILURE
        0xC000_0002 => 1,     // STATUS_NOT_IMPLEMENTED → ERROR_INVALID_FUNCTION
        0xC000_0003 => 87,    // STATUS_INVALID_INFO_CLASS
        0xC000_0010 => 1,     // STATUS_INVALID_DEVICE_REQUEST
        0xC000_0011 => 38,    // STATUS_END_OF_FILE → ERROR_HANDLE_EOF
        0xC000_0017 => 8,     // STATUS_NO_MEMORY
        0xC000_0033 => 123,   // STATUS_OBJECT_NAME_INVALID
        0xC000_0043 => 32,    // STATUS_SHARING_VIOLATION
        0xC000_007F => 112,   // STATUS_DISK_FULL
        0xC000_00B1 => 232,   // STATUS_PIPE_CLOSING → ERROR_NO_DATA
        0xC000_00B5 => 121,   // STATUS_IO_TIMEOUT → ERROR_SEM_TIMEOUT
        0xC000_00BB => 50,    // STATUS_NOT_SUPPORTED
        0xC000_0101 => 145,   // STATUS_DIRECTORY_NOT_EMPTY
        0xC000_0103 => 267,   // STATUS_NOT_A_DIRECTORY → ERROR_DIRECTORY
        0xC000_0120 => 995,   // STATUS_CANCELLED → ERROR_OPERATION_ABORTED
        0xC000_014B => 109,   // STATUS_PIPE_BROKEN → ERROR_BROKEN_PIPE
        0xC000_020D => 10054, // STATUS_CONNECTION_RESET
        0xC000_0236 => 1225,  // STATUS_CONNECTION_REFUSED
        0xC000_023C => 1231,  // STATUS_NETWORK_UNREACHABLE
        0xC000_023D => 1232,  // STATUS_HOST_UNREACHABLE
        0xC000_0241 => 1236,  // STATUS_CONNECTION_ABORTED
        0xC000_0275 => 4390,  // STATUS_NOT_A_REPARSE_POINT
        0x8000_0005 => 234,   // STATUS_BUFFER_OVERFLOW → ERROR_MORE_DATA
        0x8000_0006 => 18,    // STATUS_NO_MORE_FILES
        _ => 317,             // ERROR_MR_MID_NOT_FOUND
    }
}

pub unsafe extern "win64" fn rtl_allocate_heap(
    _heap: usize,
    flags: u32,
    size: usize,
) -> *mut c_void {
    crate::dlls::kernel32::heap_alloc(0, flags, size)
}
pub unsafe extern "win64" fn rtl_free_heap(_heap: usize, _flags: u32, p: *mut c_void) -> u8 {
    crate::dlls::kernel32::heap_free(0, 0, p) as u8
}
/// RtlDisownModuleHeapAllocation(HeapHandle, Address) -> NTSTATUS
/// (#2121). Signature d'après WIL (microsoft/wil, licence MIT,
/// result_macros.h, `ProcessHeapAlloc`) : un module déclare qu'un bloc du
/// tas qu'il garde jusqu'à la fin du processus n'est pas une fuite, pour
/// les détecteurs de fuites par module. Winlux n'en a pas : le bloc reste
/// valide et intact, l'appel réussit.
pub extern "win64" fn rtl_disown_module_heap_allocation(_heap: usize, _address: usize) -> i32 {
    0 // STATUS_SUCCESS
}
pub unsafe extern "win64" fn rtl_reallocate_heap(
    _heap: usize,
    flags: u32,
    p: *mut c_void,
    size: usize,
) -> *mut c_void {
    crate::dlls::kernel32::heap_realloc(0, flags, p, size)
}

pub unsafe extern "win64" fn rtl_init_unicode_string(dst: *mut u8, src: *const u16) {
    if dst.is_null() {
        return;
    }
    let (len, max, buf) = if src.is_null() {
        (0u16, 0u16, std::ptr::null())
    } else {
        let n = crate::printf::wide_len(src)
            .saturating_mul(2)
            .min((u16::MAX - 2) as usize) as u16;
        (n, n.saturating_add(2), src)
    };
    std::ptr::write_unaligned(dst as *mut u16, len);
    std::ptr::write_unaligned(dst.add(2) as *mut u16, max);
    std::ptr::write_unaligned(dst.add(8) as *mut *const u16, buf);
}

pub unsafe extern "win64" fn rtl_random_ex(seed: *mut u32) -> u32 {
    if seed.is_null() {
        return 0;
    }
    let mut x = *seed;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    if x == 0 {
        x = 0x9e37_79b9;
    }
    *seed = x;
    x & 0x7fff_ffff
}

// ============================================================
//  UNICODE_STRING / ANSI_STRING helpers
// ============================================================

/// Layout de UNICODE_STRING / ANSI_STRING (16 octets sur x64).
/// Offset 0: Length (u16), Offset 2: MaximumLength (u16),
/// Offset 4: padding (4 bytes on x64), Offset 8: Buffer (*const u8/u16).
unsafe fn ustr_len(p: *const u8) -> u16 {
    std::ptr::read_unaligned(p as *const u16)
}
unsafe fn ustr_max(p: *const u8) -> u16 {
    std::ptr::read_unaligned(p.add(2) as *const u16)
}
unsafe fn ustr_buf(p: *const u8) -> *const u8 {
    std::ptr::read_unaligned(p.add(8) as *const *const u8)
}
unsafe fn ustr_buf_w(p: *const u8) -> *const u16 {
    std::ptr::read_unaligned(p.add(8) as *const *const u16)
}
unsafe fn ustr_set_len(p: *mut u8, len: u16) {
    std::ptr::write_unaligned(p as *mut u16, len);
}
unsafe fn ustr_set_max(p: *mut u8, max: u16) {
    std::ptr::write_unaligned(p.add(2) as *mut u16, max);
}
unsafe fn ustr_set_buf(p: *mut u8, buf: *const u8) {
    std::ptr::write_unaligned(p.add(8) as *mut *const u8, buf);
}

/// `RtlInitAnsiString` : initialise une ANSI_STRING à partir d'un *const c_char.
pub unsafe extern "win64" fn rtl_init_ansi_string(dst: *mut u8, src: *const u8) {
    if dst.is_null() {
        return;
    }
    if src.is_null() {
        ustr_set_len(dst, 0);
        ustr_set_max(dst, 0);
        ustr_set_buf(dst, std::ptr::null());
    } else {
        let n = crate::printf::narrow_len(src).min((u16::MAX - 1) as usize) as u16;
        ustr_set_len(dst, n);
        ustr_set_max(dst, n + 1);
        ustr_set_buf(dst, src);
    }
}

/// `RtlFreeAnsiString` : libère le tampon alloué par RtlUnicodeStringToAnsiString.
pub unsafe extern "win64" fn rtl_free_ansi_string(s: *mut u8) {
    if s.is_null() {
        return;
    }
    let buf = ustr_buf(s);
    if !buf.is_null() {
        crate::dlls::kernel32::heap_free(0, 0, buf as *mut c_void);
        ustr_set_buf(s, std::ptr::null());
        ustr_set_len(s, 0);
        ustr_set_max(s, 0);
    }
}

/// `RtlFreeUnicodeString` : libère le tampon alloué par RtlAnsiStringToUnicodeString.
pub unsafe extern "win64" fn rtl_free_unicode_string(s: *mut u8) {
    if s.is_null() {
        return;
    }
    let buf = ustr_buf(s);
    if !buf.is_null() {
        crate::dlls::kernel32::heap_free(0, 0, buf as *mut c_void);
        ustr_set_buf(s, std::ptr::null());
        ustr_set_len(s, 0);
        ustr_set_max(s, 0);
    }
}

/// `RtlDuplicateUnicodeString(Flags, Source, Destination)` : copie dans un
/// tampon pris sur le tas du processus (libéré par RtlFreeUnicodeString).
/// Flags : 1 = RTL_DUPLICATE_UNICODE_STRING_NULL_TERMINATE, 2 =
/// RTL_DUPLICATE_UNICODE_STRING_ALLOCATE_NULL_STRING (documentation
/// Microsoft Learn). Lanceur de Firefox (#407).
pub unsafe extern "win64" fn rtl_duplicate_unicode_string(
    flags: u32,
    src: *const u8,
    dst: *mut u8,
) -> i32 {
    if dst.is_null() || flags & !3 != 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let len = if src.is_null() { 0 } else { ustr_len(src) };
    if (src.is_null() || len == 0) && flags & 2 == 0 {
        ustr_set_len(dst, 0);
        ustr_set_max(dst, 0);
        ustr_set_buf(dst, std::ptr::null());
        return STATUS_SUCCESS;
    }
    let term = flags & 1 != 0;
    let max = len as usize + if term { 2 } else { 0 };
    if max > u16::MAX as usize {
        return STATUS_INVALID_PARAMETER;
    }
    let p = crate::dlls::kernel32::heap_alloc(0, 0, max.max(2)) as *mut u16;
    if p.is_null() {
        return 0xC000_0017u32 as i32; // STATUS_NO_MEMORY
    }
    if len > 0 {
        std::ptr::copy_nonoverlapping(ustr_buf_w(src), p, len as usize / 2);
    }
    if term {
        *p.add(len as usize / 2) = 0;
    }
    ustr_set_len(dst, len);
    ustr_set_max(dst, max as u16);
    ustr_set_buf(dst, p as *const u8);
    STATUS_SUCCESS
}

/// `LdrLoadDll(SearchPath, DllCharacteristics, DllName, DllHandle)` :
/// charge une DLL comme LoadLibraryExW. Le lanceur de Firefox intercepte
/// cette fonction de ntdll pour sa liste de DLL bloquées ; il lit la
/// table d'exports et abandonne si elle manque (#407).
pub unsafe extern "win64" fn ldr_load_dll(
    _search_path: *const u16,
    _characteristics: *const u32,
    name: *const u8,
    handle: *mut usize,
) -> i32 {
    if name.is_null() || handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let n = ustr_len(name) as usize / 2;
    let buf = ustr_buf_w(name);
    if buf.is_null() || n == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut w: Vec<u16> = std::slice::from_raw_parts(buf, n).to_vec();
    w.push(0);
    let h = crate::dlls::kernel32::load_library_ex_w(w.as_ptr(), 0, 0);
    *handle = h;
    if h == 0 {
        0xC000_0135u32 as i32 // STATUS_DLL_NOT_FOUND
    } else {
        STATUS_SUCCESS
    }
}

/// `RtlAnsiStringToUnicodeString` : convertit une ANSI_STRING en UNICODE_STRING.
pub unsafe extern "win64" fn rtl_ansi_string_to_unicode_string(
    dst: *mut u8,
    src: *const u8,
    alloc: u8,
) -> i32 {
    if dst.is_null() || src.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let ansi_len = ustr_len(src) as usize;
    let ansi_buf = ustr_buf(src);
    let text = if ansi_len == 0 || ansi_buf.is_null() {
        String::new()
    } else {
        crate::dlls::decode_ansi(std::slice::from_raw_parts(ansi_buf, ansi_len))
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    let byte_len = wide.len().saturating_mul(2);
    if byte_len > u16::MAX as usize - 2 {
        return STATUS_BUFFER_TOO_SMALL;
    }
    let uni_len = byte_len as u16;
    let uni_max = uni_len + 2;
    if alloc != 0 {
        let p = crate::dlls::kernel32::heap_alloc(0, 0, uni_max as usize) as *mut u16;
        if p.is_null() {
            return 0xC000_0017u32 as i32;
        } // STATUS_NO_MEMORY
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        *p.add(wide.len()) = 0;
        ustr_set_len(dst, uni_len);
        ustr_set_max(dst, uni_max);
        ustr_set_buf(dst, p as *const u8);
    } else {
        let existing_max = ustr_max(dst);
        if (existing_max as usize) < uni_max as usize {
            return STATUS_BUFFER_TOO_SMALL;
        }
        let p = ustr_buf(dst) as *mut u16;
        if p.is_null() {
            return STATUS_INVALID_PARAMETER;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        *p.add(wide.len()) = 0;
        ustr_set_len(dst, uni_len);
    }
    STATUS_SUCCESS
}

/// `RtlUnicodeStringToAnsiString` : convertit une UNICODE_STRING en ANSI_STRING.
pub unsafe extern "win64" fn rtl_unicode_string_to_ansi_string(
    dst: *mut u8,
    src: *const u8,
    alloc: u8,
) -> i32 {
    if dst.is_null() || src.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let uni_len = ustr_len(src) as usize / 2;
    let uni_buf = ustr_buf_w(src);
    let text = if uni_len == 0 || uni_buf.is_null() {
        String::new()
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(uni_buf, uni_len))
    };
    let ansi = crate::dlls::encode_ansi(&text);
    let byte_len = ansi.len();
    if byte_len > u16::MAX as usize - 1 {
        return STATUS_BUFFER_TOO_SMALL;
    }
    let ansi_len = byte_len as u16;
    let ansi_max = ansi_len + 1;
    if alloc != 0 {
        let p = crate::dlls::kernel32::heap_alloc(0, 0, ansi_max as usize) as *mut u8;
        if p.is_null() {
            return 0xC000_0017u32 as i32;
        }
        std::ptr::copy_nonoverlapping(ansi.as_ptr(), p, ansi.len());
        *p.add(ansi.len()) = 0;
        ustr_set_len(dst, ansi_len);
        ustr_set_max(dst, ansi_max);
        ustr_set_buf(dst, p);
    } else {
        let existing_max = ustr_max(dst);
        if (existing_max as usize) < ansi_max as usize {
            return STATUS_BUFFER_TOO_SMALL;
        }
        let p = ustr_buf(dst) as *mut u8;
        if p.is_null() {
            return STATUS_INVALID_PARAMETER;
        }
        std::ptr::copy_nonoverlapping(ansi.as_ptr(), p, ansi.len());
        *p.add(ansi.len()) = 0;
        ustr_set_len(dst, ansi_len);
    }
    STATUS_SUCCESS
}

/// `RtlUnicodeToMultiByteSize` : calcule la taille nécessaire pour la conversion.
pub unsafe extern "win64" fn rtl_unicode_to_multibyte_size(
    result_size: *mut u32,
    unicode: *const u16,
    byte_count: u32,
) -> i32 {
    if result_size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let char_count = byte_count as usize / 2;
    if char_count == 0 || unicode.is_null() {
        *result_size = 0;
        return STATUS_SUCCESS;
    }
    let text = String::from_utf16_lossy(std::slice::from_raw_parts(unicode, char_count));
    let ansi = crate::dlls::encode_ansi(&text);
    *result_size = ansi.len() as u32;
    STATUS_SUCCESS
}

/// `RtlMultiByteToUnicodeSize` : calcule la taille nécessaire pour la conversion.
pub unsafe extern "win64" fn rtl_multibyte_to_unicode_size(
    result_size: *mut u32,
    multibyte: *const u8,
    byte_count: u32,
) -> i32 {
    if result_size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if byte_count == 0 || multibyte.is_null() {
        *result_size = 0;
        return STATUS_SUCCESS;
    }
    let text = crate::dlls::decode_ansi(std::slice::from_raw_parts(multibyte, byte_count as usize));
    let wide_count: usize = text.encode_utf16().count();
    *result_size = (wide_count * 2) as u32;
    STATUS_SUCCESS
}

/// `RtlCompareUnicodeString` : comparaison lexicographique.
pub unsafe extern "win64" fn rtl_compare_unicode_string(
    s1: *const u8,
    s2: *const u8,
    case_insensitive: u8,
) -> i32 {
    if s1.is_null() || s2.is_null() {
        return 0;
    }
    let get_str = |p: *const u8| -> String {
        let len = ustr_len(p) as usize / 2;
        let buf = ustr_buf_w(p);
        if len == 0 || buf.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(buf, len))
        }
    };
    let (a, b) = (get_str(s1), get_str(s2));
    if case_insensitive != 0 {
        a.to_uppercase().cmp(&b.to_uppercase()) as i32
    } else {
        a.cmp(&b) as i32
    }
}

/// `RtlEqualUnicodeString` : test d'égalité.
pub unsafe extern "win64" fn rtl_equal_unicode_string(
    s1: *const u8,
    s2: *const u8,
    case_insensitive: u8,
) -> u8 {
    (rtl_compare_unicode_string(s1, s2, case_insensitive) == 0) as u8
}

/// `RtlCopyUnicodeString` : copie src → dst.
pub unsafe extern "win64" fn rtl_copy_unicode_string(dst: *mut u8, src: *const u8) {
    if dst.is_null() {
        return;
    }
    if src.is_null() {
        ustr_set_len(dst, 0);
        return;
    }
    let src_len = ustr_len(src);
    let src_buf = ustr_buf_w(src);
    let dst_max = ustr_max(dst);
    let dst_buf = ustr_buf(dst) as *mut u16;
    if dst_buf.is_null() || dst_max == 0 {
        ustr_set_len(dst, 0);
        return;
    }
    let copy_bytes = src_len.min(dst_max.saturating_sub(2));
    let copy_chars = copy_bytes as usize / 2;
    if copy_chars > 0 && !src_buf.is_null() {
        std::ptr::copy_nonoverlapping(src_buf, dst_buf, copy_chars);
    }
    if (copy_bytes + 2) <= dst_max {
        *dst_buf.add(copy_chars) = 0;
    }
    ustr_set_len(dst, copy_bytes);
}

/// `RtlAppendUnicodeStringToString` : dst += src.
pub unsafe extern "win64" fn rtl_append_unicode_string_to_string(
    dst: *mut u8,
    src: *const u8,
) -> i32 {
    if dst.is_null() || src.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let src_len = ustr_len(src) as usize;
    let dst_len = ustr_len(dst) as usize;
    let dst_max = ustr_max(dst) as usize;
    let new_len = dst_len + src_len;
    if new_len + 2 > dst_max {
        return STATUS_BUFFER_TOO_SMALL;
    }
    let dst_buf = ustr_buf(dst) as *mut u8;
    let src_buf = ustr_buf(src);
    if dst_buf.is_null() || src_buf.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    std::ptr::copy_nonoverlapping(src_buf, dst_buf.add(dst_len), src_len);
    // Null-terminate
    std::ptr::write_bytes(dst_buf.add(new_len), 0, 2);
    ustr_set_len(dst, new_len as u16);
    STATUS_SUCCESS
}

/// `RtlHashUnicodeString` : hash d'une UNICODE_STRING.
pub unsafe extern "win64" fn rtl_hash_unicode_string(
    string: *const u8,
    case_insensitive: u8,
    _algorithm: u32,
    hash_value: *mut u32,
) -> i32 {
    if string.is_null() || hash_value.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let len = ustr_len(string) as usize / 2;
    let buf = ustr_buf_w(string);
    let mut hash = 0u32;
    if len > 0 && !buf.is_null() {
        for i in 0..len {
            let mut ch = *buf.add(i) as u32;
            if case_insensitive != 0 {
                ch = char::from_u32(ch)
                    .unwrap_or(char::REPLACEMENT_CHARACTER)
                    .to_uppercase()
                    .next()
                    .unwrap_or(char::REPLACEMENT_CHARACTER) as u32;
            }
            hash = hash.wrapping_mul(65599).wrapping_add(ch);
        }
    }
    *hash_value = hash;
    STATUS_SUCCESS
}

// ============================================================
//  Heap (Rtl)
// ============================================================

pub unsafe extern "win64" fn rtl_create_heap(
    _flags: u32,
    _base: *mut c_void,
    _reserve: usize,
    _commit: usize,
    _lock: *mut c_void,
    _params: *mut c_void,
) -> usize {
    // On renvoie le heap global du processus.
    crate::dlls::kernel32::process_heap()
}

pub unsafe extern "win64" fn rtl_destroy_heap(_heap: usize) -> usize {
    // Pas de destruction réelle (heap global).
    0
}

pub unsafe extern "win64" fn rtl_size_heap(_heap: usize, _flags: u32, p: *const c_void) -> usize {
    if p.is_null() {
        return usize::MAX;
    }
    // Pas de suivi de taille individualisé ; renvoie 0 (le programme doit
    // connaître la taille allouée).
    0
}

// ============================================================
//  Critical sections (Rtl) — délèguent à kernel32
// ============================================================

pub unsafe extern "win64" fn rtl_initialize_critical_section(cs: *mut c_void) -> i32 {
    crate::dlls::kernel32::initialize_critical_section(cs);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_initialize_critical_section_ex(
    cs: *mut c_void,
    spin: u32,
    flags: u32,
) -> i32 {
    if crate::dlls::kernel32::initialize_critical_section_ex(cs, spin, flags) != 0 {
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_PARAMETER
    }
}

pub unsafe extern "win64" fn rtl_enter_critical_section(cs: *mut c_void) -> i32 {
    crate::dlls::kernel32::enter_critical_section(cs);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_leave_critical_section(cs: *mut c_void) -> i32 {
    crate::dlls::kernel32::leave_critical_section(cs);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_try_enter_critical_section(cs: *mut c_void) -> i32 {
    crate::dlls::kernel32::try_enter_critical_section(cs)
}

pub unsafe extern "win64" fn rtl_delete_critical_section(cs: *mut c_void) -> i32 {
    crate::dlls::kernel32::delete_critical_section(cs);
    STATUS_SUCCESS
}

// ============================================================
//  Pointer encoding / decoding
// ============================================================

static POINTER_COOKIE: OnceLock<usize> = OnceLock::new();

fn pointer_cookie() -> usize {
    *POINTER_COOKIE.get_or_init(|| {
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as usize)
            .unwrap_or(0x5A5A_5A5A_5A5A_5A5A);
        seed ^= seed >> 17;
        seed ^= seed << 31;
        seed ^= seed >> 8;
        if seed == 0 {
            seed = 0xDEAD_BEEF_CAFE_BABE;
        }
        seed
    })
}

pub extern "win64" fn rtl_encode_pointer(ptr: *mut c_void) -> *mut c_void {
    rtl_pointer_xor(ptr as usize) as *mut c_void
}

pub extern "win64" fn rtl_decode_pointer(ptr: *mut c_void) -> *mut c_void {
    rtl_pointer_xor(ptr as usize) as *mut c_void
}

/// Programme x86 : valeur codée sur 32 bits (#1642).
fn rtl_pointer_xor(ptr: usize) -> usize {
    let v = ptr ^ pointer_cookie();
    if crate::wow32::active() {
        v as u32 as usize
    } else {
        v
    }
}

// ============================================================
//  SEH : voir seh.rs
// ============================================================

pub use super::seh::{rtl_capture_context, rtl_lookup_function_entry, rtl_virtual_unwind};

/// `RtlPcToFileHeader` : trouve le module contenant l'adresse.
pub unsafe extern "win64" fn rtl_pc_to_file_header(
    pc: *const c_void,
    base: *mut *const c_void,
) -> *const c_void {
    if base.is_null() {
        return std::ptr::null();
    }
    let modules = crate::loader::MODULES.lock().unwrap();
    for module in modules.iter() {
        if module.contains(pc as usize) {
            *base = module.base as *const c_void;
            return *base;
        }
    }
    *base = std::ptr::null();
    std::ptr::null()
}

// ============================================================
//  Performance counter
// ============================================================

pub unsafe extern "win64" fn rtl_query_performance_counter(counter: *mut i64) -> u8 {
    if counter.is_null() {
        return 0;
    }
    let mut ts: libc::timespec = std::mem::zeroed();
    libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    // Un programme x86 passe un LARGE_INTEGER aligné sur 4 octets seulement.
    counter.write_unaligned(ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64);
    1
}

pub unsafe extern "win64" fn rtl_query_performance_frequency(freq: *mut i64) -> u8 {
    if freq.is_null() {
        return 0;
    }
    freq.write_unaligned(1_000_000_000); // nanoseconds
    1
}

// ============================================================
//  SList (Singly-Linked Interlocked Lists) — lock-free stack
// ============================================================

/// SLIST_HEADER sur x64 : 16 octets, deux mots machine.
/// Mot 0 : Alignment (contient Next pointer et Depth)
/// Mot 1 : Region (séquence)
///
/// On simplifie : mot 0 = pointeur vers le premier nœud (ou 0),
/// mot 1 bits [0..15] = profondeur, bits [16..47] = séquence.
pub unsafe extern "win64" fn rtl_initialize_slist_head(head: *mut u8) {
    if head.is_null() {
        return;
    }
    std::ptr::write_bytes(head, 0, 2 * crate::wow32::pointer_size());
}

pub unsafe extern "win64" fn rtl_interlocked_push_entry_slist(
    head: *mut u8,
    entry: *mut u8,
) -> *mut u8 {
    if head.is_null() || entry.is_null() {
        return std::ptr::null_mut();
    }
    // On sérialise avec un verrou global (SList lock-free réel nécessiterait
    // CMPXCHG16B sur l'en-tête de 128 bits ; ici c'est suffisant).
    slist_push(head, entry)
}

pub unsafe extern "win64" fn rtl_interlocked_pop_entry_slist(head: *mut u8) -> *mut u8 {
    if head.is_null() {
        return std::ptr::null_mut();
    }
    slist_pop(head)
}

pub unsafe extern "win64" fn rtl_interlocked_flush_slist(head: *mut u8) -> *mut u8 {
    if head.is_null() {
        return std::ptr::null_mut();
    }
    slist_flush(head)
}

pub unsafe extern "win64" fn rtl_query_depth_slist(head: *const u8) -> u16 {
    if head.is_null() {
        return 0;
    }
    slist_depth(head)
}

static SLIST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

// SLIST_HEADER : 16 octets en 64 bits (Next, puis Depth:16 | Sequence:16
// au décalage 8) ; 8 octets en x86 (Next sur 4 octets, Depth et Sequence
// au décalage 4). L'entrée commence par son pointeur Next dans les deux cas.
fn slist_meta_offset() -> usize {
    crate::wow32::pointer_size()
}

unsafe fn slist_push(head: *mut u8, entry: *mut u8) -> *mut u8 {
    let _guard = lock(SLIST_LOCK.get_or_init(|| Mutex::new(())));
    let old_next = crate::wow32::read_ptr(head as usize);
    crate::wow32::write_ptr(entry as usize, old_next);
    crate::wow32::write_ptr(head as usize, entry as usize);
    let at = head.add(slist_meta_offset()) as *mut u32;
    let meta = std::ptr::read_unaligned(at);
    let depth = (meta & 0xFFFF) + 1;
    let seq = ((meta >> 16) + 1) & 0xFFFF;
    std::ptr::write_unaligned(at, depth | (seq << 16));
    old_next as *mut u8
}

unsafe fn slist_pop(head: *mut u8) -> *mut u8 {
    let _guard = lock(SLIST_LOCK.get_or_init(|| Mutex::new(())));
    let first = crate::wow32::read_ptr(head as usize);
    if first == 0 {
        return std::ptr::null_mut();
    }
    let next = crate::wow32::read_ptr(first);
    crate::wow32::write_ptr(head as usize, next);
    let at = head.add(slist_meta_offset()) as *mut u32;
    let meta = std::ptr::read_unaligned(at);
    let depth = (meta & 0xFFFF).saturating_sub(1);
    let seq = ((meta >> 16) + 1) & 0xFFFF;
    std::ptr::write_unaligned(at, depth | (seq << 16));
    first as *mut u8
}

unsafe fn slist_flush(head: *mut u8) -> *mut u8 {
    let _guard = lock(SLIST_LOCK.get_or_init(|| Mutex::new(())));
    let first = crate::wow32::read_ptr(head as usize);
    let size = 2 * crate::wow32::pointer_size();
    std::ptr::write_bytes(head, 0, size);
    first as *mut u8
}

unsafe fn slist_depth(head: *const u8) -> u16 {
    let meta = std::ptr::read_unaligned(head.add(slist_meta_offset()) as *const u32);
    (meta & 0xFFFF) as u16
}

// ============================================================
//  SRW Locks (Slim Reader/Writer Locks)
// ============================================================
//
// Un seul état pour kernel32 et ntdll : les Rtl* délèguent à
// l'implémentation de kernel32 (attente bloquante, table indexée par
// l'adresse du SRWLOCK). Un programme qui mélange AcquireSRWLockExclusive et
// RtlReleaseSRWLockExclusive voit donc le même verrou.

// --- Rtl : exécution unique (RTL_RUN_ONCE) ---
// Même objet et même rappel que INIT_ONCE de kernel32 (le rappel rend une
// valeur non nulle en cas de succès) ; seules les réponses changent : un
// NTSTATUS au lieu d'un BOOL. Firefox 146 l'appelle dès son lanceur.

const RUN_ONCE_PENDING: i32 = 0x103;

pub extern "win64" fn rtl_run_once_initialize(run_once: usize) {
    super::kernel32::init_once_initialize(run_once);
}

pub unsafe extern "win64" fn rtl_run_once_execute_once(
    run_once: usize,
    callback: usize,
    parameter: usize,
    context: *mut usize,
) -> i32 {
    if super::kernel32::init_once_execute_once(run_once, callback, parameter, context) != 0 {
        0
    } else {
        STATUS_UNSUCCESSFUL
    }
}

pub extern "win64" fn rtl_run_once_begin_initialize(
    run_once: usize,
    flags: u32,
    context: *mut usize,
) -> i32 {
    let mut pending = 0;
    match super::kernel32::init_once_begin_initialize(run_once, flags, &mut pending, context) {
        0 => STATUS_UNSUCCESSFUL,
        _ if pending != 0 => RUN_ONCE_PENDING,
        _ => 0,
    }
}

pub extern "win64" fn rtl_run_once_complete(run_once: usize, flags: u32, context: usize) -> i32 {
    if super::kernel32::init_once_complete(run_once, flags, context) != 0 {
        0
    } else {
        STATUS_UNSUCCESSFUL
    }
}

pub unsafe extern "win64" fn rtl_initialize_srw_lock(lock_ptr: *mut c_void) {
    if lock_ptr.is_null() {
        return;
    }
    super::kernel32::initialize_srw_lock(lock_ptr as usize);
}

pub unsafe extern "win64" fn rtl_acquire_srw_lock_exclusive(lock_ptr: *mut c_void) {
    if lock_ptr.is_null() {
        return;
    }
    super::kernel32::acquire_srw_lock_exclusive(lock_ptr as usize);
}

pub unsafe extern "win64" fn rtl_release_srw_lock_exclusive(lock_ptr: *mut c_void) {
    if lock_ptr.is_null() {
        return;
    }
    super::kernel32::release_srw_lock_exclusive(lock_ptr as usize);
}

pub unsafe extern "win64" fn rtl_acquire_srw_lock_shared(lock_ptr: *mut c_void) {
    if lock_ptr.is_null() {
        return;
    }
    super::kernel32::acquire_srw_lock_shared(lock_ptr as usize);
}

pub unsafe extern "win64" fn rtl_release_srw_lock_shared(lock_ptr: *mut c_void) {
    if lock_ptr.is_null() {
        return;
    }
    super::kernel32::release_srw_lock_shared(lock_ptr as usize);
}

pub unsafe extern "win64" fn rtl_try_acquire_srw_lock_exclusive(lock_ptr: *mut c_void) -> u8 {
    if lock_ptr.is_null() {
        return 0;
    }
    super::kernel32::try_acquire_srw_lock_exclusive(lock_ptr as usize)
}

pub unsafe extern "win64" fn rtl_try_acquire_srw_lock_shared(lock_ptr: *mut c_void) -> u8 {
    if lock_ptr.is_null() {
        return 0;
    }
    super::kernel32::try_acquire_srw_lock_shared(lock_ptr as usize)
}

// ============================================================
//  Condition Variables
// ============================================================
// Même table que kernel32 (InitializeConditionVariable & co.).

pub unsafe extern "win64" fn rtl_initialize_condition_variable(cv: *mut c_void) {
    if cv.is_null() {
        return;
    }
    super::kernel32::initialize_condition_variable(cv as usize);
}

/// `RtlSleepConditionVariableSRW` : attend la condition en relâchant le SRW lock.
pub unsafe extern "win64" fn rtl_sleep_condition_variable_srw(
    cv: *mut c_void,
    srw: *mut c_void,
    timeout: u32,
    flags: u32,
) -> i32 {
    if cv.is_null() || srw.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let shared = flags & 1 != 0;
    let srw = srw as usize;
    let timed_out = super::kernel32::condvar_sleep(
        cv as usize,
        timeout,
        || {
            if shared {
                super::kernel32::release_srw_lock_shared(srw)
            } else {
                super::kernel32::release_srw_lock_exclusive(srw)
            }
        },
        || {
            if shared {
                super::kernel32::acquire_srw_lock_shared(srw)
            } else {
                super::kernel32::acquire_srw_lock_exclusive(srw)
            }
        },
    );
    if timed_out {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    }
}

/// `RtlSleepConditionVariableCS` : même chose avec une section critique.
pub unsafe extern "win64" fn rtl_sleep_condition_variable_cs(
    cv: *mut c_void,
    cs: *mut c_void,
    timeout: u32,
) -> i32 {
    if cv.is_null() || cs.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let timed_out = super::kernel32::condvar_sleep(
        cv as usize,
        timeout,
        || super::kernel32::leave_critical_section(cs),
        || super::kernel32::enter_critical_section(cs),
    );
    if timed_out {
        STATUS_TIMEOUT
    } else {
        STATUS_SUCCESS
    }
}

pub unsafe extern "win64" fn rtl_wake_condition_variable(cv: *mut c_void) {
    if cv.is_null() {
        return;
    }
    super::kernel32::wake_condition_variable(cv as usize);
}

pub unsafe extern "win64" fn rtl_wake_all_condition_variable(cv: *mut c_void) {
    if cv.is_null() {
        return;
    }
    super::kernel32::wake_all_condition_variable(cv as usize);
}
// ============================================================
//  Fiber Local Storage (FLS)
// ============================================================

static FLS_NEXT: AtomicU32 = AtomicU32::new(0);
static FLS_DATA: OnceLock<Mutex<HashMap<(u64, u32), usize>>> = OnceLock::new();
// Thread-id + slot → value.

fn fls_thread_key() -> u64 {
    // Utilise l'id du thread comme clé.
    let id = std::thread::current().id();
    // Extraire un u64 de ThreadId via Debug (hack stable).
    let s = format!("{id:?}");
    s.chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

/// `RtlFlsAlloc` : alloue un slot FLS, renvoie son index.
pub unsafe extern "win64" fn rtl_fls_alloc(_callback: usize, index: *mut u32) -> i32 {
    if index.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let slot = FLS_NEXT.fetch_add(1, Ordering::Relaxed);
    if slot >= 4096 {
        return 0xC000_0017u32 as i32;
    } // STATUS_NO_MEMORY
    *index = slot;
    STATUS_SUCCESS
}

/// `RtlFlsFree` : libère un slot FLS.
pub unsafe extern "win64" fn rtl_fls_free(index: u32) -> i32 {
    let mut table = lock(FLS_DATA.get_or_init(|| Mutex::new(HashMap::new())));
    table.retain(|&(_, s), _| s != index);
    STATUS_SUCCESS
}

/// `RtlFlsGetValue` : lit la valeur FLS du thread courant.
pub unsafe extern "win64" fn rtl_fls_get_value(index: u32) -> usize {
    let key = (fls_thread_key(), index);
    let table = lock(FLS_DATA.get_or_init(|| Mutex::new(HashMap::new())));
    table.get(&key).copied().unwrap_or(0)
}

/// `RtlFlsSetValue` : écrit la valeur FLS du thread courant.
pub unsafe extern "win64" fn rtl_fls_set_value(index: u32, value: usize) -> i32 {
    let key = (fls_thread_key(), index);
    let mut table = lock(FLS_DATA.get_or_init(|| Mutex::new(HashMap::new())));
    table.insert(key, value);
    STATUS_SUCCESS
}

// ============================================================
//  Misc Rtl
// ============================================================

/// `RtlSetProcessIsCritical` : stub (marque le processus comme critique).
pub unsafe extern "win64" fn rtl_set_process_is_critical(
    _new: u8,
    _old: *mut u8,
    _need_scb: u8,
) -> i32 {
    STATUS_SUCCESS
}

// ============================================================
//  Nt* functions — noyau NT
// ============================================================

/// `NtClose` : ferme un handle du noyau.
pub unsafe extern "win64" fn nt_close(handle: usize) -> i32 {
    if crate::dlls::advapi32::close_native_key(handle)
        || crate::dlls::kernel32::close_handle(handle) != 0
    {
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_HANDLE
    }
}

/// Allocate the current user's registry path, released with RtlFreeUnicodeString.
pub unsafe extern "win64" fn rtl_format_current_user_key_path(out: *mut u8) -> i32 {
    if out.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let text: Vec<u16> = crate::dlls::advapi32::native_current_user_key_path()
        .encode_utf16()
        .collect();
    let size = (text.len() + 1) * 2;
    let buffer = crate::dlls::kernel32::heap_alloc(0, 0, size) as *mut u16;
    if buffer.is_null() {
        return 0xC000_0017u32 as i32;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
    *buffer.add(text.len()) = 0;
    ustr_set_len(out, (text.len() * 2) as u16);
    ustr_set_max(out, size as u16);
    ustr_set_buf(out, buffer.cast());
    STATUS_SUCCESS
}

/// Open an existing persistent registry key; never create missing settings.
pub unsafe extern "win64" fn nt_open_key(out: *mut usize, access: u32, attrs: *const u8) -> i32 {
    if out.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let (root, text) = match registry_object_name(attrs) {
        Ok(value) => value,
        Err(status) => return status,
    };
    registry_status(crate::dlls::advapi32::open_native_key(
        root, &text, access, out,
    ))
}

unsafe fn registry_object_name(attrs: *const u8) -> Result<(usize, String), i32> {
    if attrs.is_null() {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if std::ptr::read_unaligned(attrs.cast::<u32>()) < 48 {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let root = std::ptr::read_unaligned(attrs.add(8).cast::<usize>());
    let name = std::ptr::read_unaligned(attrs.add(16).cast::<*const u8>());
    if name.is_null() || !ustr_len(name).is_multiple_of(2) || ustr_len(name) > ustr_max(name) {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let length = ustr_len(name) as usize / 2;
    if length != 0 && ustr_buf_w(name).is_null() {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let text = if length == 0 {
        String::new()
    } else {
        match String::from_utf16(std::slice::from_raw_parts(ustr_buf_w(name), length)) {
            Ok(text) => text,
            Err(_) => return Err(STATUS_INVALID_PARAMETER),
        }
    };
    Ok((root, text))
}

fn registry_status(error: i32) -> i32 {
    match error {
        0 => STATUS_SUCCESS,
        2 => 0xC000_0034u32 as i32,
        5 => 0xC000_0022u32 as i32,
        6 => STATUS_INVALID_HANDLE,
        // ERROR_NO_MORE_ITEMS → STATUS_NO_MORE_ENTRIES (fin d'énumération).
        259 => 0x8000_001Au32 as i32,
        _ => STATUS_INVALID_PARAMETER,
    }
}

pub unsafe extern "win64" fn nt_create_key(
    out: *mut usize,
    access: u32,
    attrs: *const u8,
    _title: u32,
    class: *const u8,
    options: u32,
    disposition: *mut u32,
) -> i32 {
    if out.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    // Volatile keys, backup/restore semantics and class metadata need separate support.
    if options != 0 || !class.is_null() && ustr_len(class) != 0 {
        return STATUS_NOT_IMPLEMENTED;
    }
    let (root, text) = match registry_object_name(attrs) {
        Ok(value) => value,
        Err(status) => return status,
    };
    registry_status(crate::dlls::advapi32::create_native_key(
        root,
        &text,
        access,
        out,
        disposition,
    ))
}

pub unsafe extern "win64" fn nt_open_key_ex(
    out: *mut usize,
    access: u32,
    attrs: *const u8,
    options: u32,
) -> i32 {
    if options != 0 {
        return STATUS_NOT_IMPLEMENTED;
    }
    nt_open_key(out, access, attrs)
}

/// Texte d'un UNICODE_STRING de nom de valeur (vide accepté).
unsafe fn value_name(name: *const u8) -> Result<(Vec<u16>, String), i32> {
    if name.is_null() || !ustr_len(name).is_multiple_of(2) || ustr_len(name) > ustr_max(name) {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let count = ustr_len(name) as usize / 2;
    if count != 0 && ustr_buf_w(name).is_null() {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let wide = if count == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(ustr_buf_w(name), count).to_vec()
    };
    let text = String::from_utf16(&wide).map_err(|_| STATUS_INVALID_PARAMETER)?;
    Ok((wide, text))
}

/// Copie une structure d'information NT calculée d'avance : longueur
/// requise toujours rendue, STATUS_BUFFER_TOO_SMALL sous l'en-tête fixe,
/// STATUS_BUFFER_OVERFLOW (données partielles) au-delà.
unsafe fn put_info(
    result: &[u8],
    header: usize,
    info: *mut u8,
    length: u32,
    result_length: *mut u32,
) -> i32 {
    let Ok(required) = u32::try_from(result.len()) else {
        return STATUS_NO_MEMORY;
    };
    if result_length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    *result_length = required;
    if (length as usize) < header {
        return STATUS_BUFFER_TOO_SMALL;
    }
    if info.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    std::ptr::copy_nonoverlapping(result.as_ptr(), info, result.len().min(length as usize));
    if (length as usize) < result.len() {
        0x8000_0005u32 as i32
    } else {
        STATUS_SUCCESS
    }
}

fn put_wide(out: &mut [u8], at: usize, wide: &[u16]) {
    for (index, unit) in wide.iter().enumerate() {
        out[at + index * 2..at + index * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
}

/// KEY_VALUE_BASIC (0), _FULL (1) et _PARTIAL (2)_INFORMATION, d'après
/// ddk/wdm.h de mingw-w64. Rend (octets, taille de l'en-tête fixe).
fn value_info(wide: &[u16], kind: u32, data: &[u8], class: u32) -> Result<(Vec<u8>, usize), i32> {
    if class > 2 {
        return Err(STATUS_INVALID_INFO_CLASS);
    }
    let header = if class == 1 { 20 } else { 12 };
    let name_size = wide.len() * 2;
    let data_offset = (header + name_size + 3) & !3;
    let required = match class {
        0 => header + name_size,
        1 => data_offset + data.len(),
        _ => header + data.len(),
    };
    let mut result = vec![0u8; required];
    result[4..8].copy_from_slice(&kind.to_le_bytes());
    match class {
        0 => result[8..12].copy_from_slice(&(name_size as u32).to_le_bytes()),
        1 => {
            result[8..12].copy_from_slice(&(data_offset as u32).to_le_bytes());
            result[12..16].copy_from_slice(&(data.len() as u32).to_le_bytes());
            result[16..20].copy_from_slice(&(name_size as u32).to_le_bytes());
            result[data_offset..].copy_from_slice(data);
        }
        _ => {
            result[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
            result[12..].copy_from_slice(data);
        }
    }
    if class < 2 {
        put_wide(&mut result, header, wide);
    }
    Ok((result, header))
}

pub unsafe extern "win64" fn nt_query_value_key(
    handle: usize,
    name: *const u8,
    info_class: u32,
    info: *mut u8,
    length: u32,
    result_length: *mut u32,
) -> i32 {
    if result_length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let (wide, text) = match value_name(name) {
        Ok(v) => v,
        Err(status) => return status,
    };
    if info_class > 2 {
        return STATUS_INVALID_INFO_CLASS;
    }
    let (kind, data) = match crate::dlls::advapi32::query_native_value(handle, &text) {
        Ok(value) => value,
        Err(error) => return registry_status(error),
    };
    match value_info(&wide, kind, &data, info_class) {
        Ok((result, header)) => put_info(&result, header, info, length, result_length),
        Err(status) => status,
    }
}

/// `NtSetValueKey` : chrome_elf.dll (steamwebhelper, Chromium) écrit ainsi
/// ses réglages très tôt, sans passer par advapi32 (#1635).
pub unsafe extern "win64" fn nt_set_value_key(
    handle: usize,
    name: *const u8,
    _title_index: u32,
    kind: u32,
    data: *const u8,
    size: u32,
) -> i32 {
    let (_, text) = match value_name(name) {
        Ok(v) => v,
        Err(status) => return status,
    };
    if data.is_null() && size != 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let bytes = if size == 0 {
        Vec::new()
    } else {
        std::slice::from_raw_parts(data, size as usize).to_vec()
    };
    registry_status(crate::dlls::advapi32::set_native_value(
        handle, &text, kind, bytes,
    ))
}

pub unsafe extern "win64" fn nt_delete_value_key(handle: usize, name: *const u8) -> i32 {
    match value_name(name) {
        Ok((_, text)) => registry_status(crate::dlls::advapi32::delete_native_value(handle, &text)),
        Err(status) => status,
    }
}

pub unsafe extern "win64" fn nt_delete_key(handle: usize) -> i32 {
    registry_status(crate::dlls::advapi32::delete_native_key(handle))
}

pub unsafe extern "win64" fn nt_flush_key(handle: usize) -> i32 {
    registry_status(crate::dlls::advapi32::reg_flush_key(handle))
}

/// KEY_BASIC (0), KEY_NODE (1) et KEY_NAME (3)_INFORMATION d'un nom de clé
/// (ddk/wdm.h ; KEY_NAME_INFORMATION d'après sa documentation publique).
fn key_name_info(wide: &[u16], last_write: u64, class: u32) -> Result<(Vec<u8>, usize), i32> {
    let name_size = wide.len() * 2;
    let (header, name_len_at) = match class {
        0 => (16, 12),
        1 => (24, 20),
        3 => (4, 0),
        _ => return Err(STATUS_INVALID_INFO_CLASS),
    };
    let mut result = vec![0u8; header + name_size];
    if class != 3 {
        result[0..8].copy_from_slice(&last_write.to_le_bytes());
    }
    if class == 1 {
        // Pas de classe : ClassOffset = -1, ClassLength = 0.
        result[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    }
    result[name_len_at..name_len_at + 4].copy_from_slice(&(name_size as u32).to_le_bytes());
    put_wide(&mut result, header, wide);
    Ok((result, header))
}

pub unsafe extern "win64" fn nt_enumerate_key(
    handle: usize,
    index: u32,
    info_class: u32,
    info: *mut u8,
    length: u32,
    result_length: *mut u32,
) -> i32 {
    if result_length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if !matches!(info_class, 0 | 1 | 3) {
        return STATUS_INVALID_INFO_CLASS;
    }
    let (name, stamp) = match crate::dlls::advapi32::native_subkey_at(handle, index) {
        Ok(v) => v,
        Err(error) => return registry_status(error),
    };
    let wide: Vec<u16> = name.encode_utf16().collect();
    match key_name_info(&wide, stamp, info_class) {
        Ok((result, header)) => put_info(&result, header, info, length, result_length),
        Err(status) => status,
    }
}

pub unsafe extern "win64" fn nt_enumerate_value_key(
    handle: usize,
    index: u32,
    info_class: u32,
    info: *mut u8,
    length: u32,
    result_length: *mut u32,
) -> i32 {
    if result_length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if info_class > 2 {
        return STATUS_INVALID_INFO_CLASS;
    }
    let (name, kind, data) = match crate::dlls::advapi32::native_value_at(handle, index) {
        Ok(v) => v,
        Err(error) => return registry_status(error),
    };
    let wide: Vec<u16> = name.encode_utf16().collect();
    match value_info(&wide, kind, &data, info_class) {
        Ok((result, header)) => put_info(&result, header, info, length, result_length),
        Err(status) => status,
    }
}

/// NtNotifyChangeKey / NtNotifyChangeMultipleKeys : abonnement aux
/// changements d'une clé. Avec un événement, il passe par l'abonnement de
/// RegNotifyChangeKeyValue (l'événement est signalé au prochain changement).
/// Sans événement, l'appelant attend une APC (GIO de GIMP, #8 suite) : la
/// demande reste en attente sans jamais être livrée, faute de file d'APC
/// pour ces E/S ; le programme continue, sans être prévenu des changements.
/// Une seule clé surveillée : `subkey_count` > 1 est refusé.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn nt_notify_change_multiple_keys(
    key: usize,
    subkey_count: u32,
    _subkeys: usize,
    event: usize,
    _apc_routine: usize,
    _apc_context: usize,
    // IO_STATUS_BLOCK { Status/Pointer, Information } : deux champs de la
    // taille d'un pointeur. En `*mut usize`, le pont x86 en faisait une seule
    // case et Information ne revenait pas au programme (#1755).
    io_status: *mut c_void,
    filter: u32,
    watch_tree: u8,
    _buffer: usize,
    _buffer_size: u32,
    asynchronous: u8,
) -> i32 {
    const REG_LEGAL_CHANGE_FILTER: u32 = 0x1000_000F;
    if subkey_count > 1 || filter & !REG_LEGAL_CHANGE_FILTER != 0 || filter == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    if !crate::dlls::advapi32::key_handle_valid(key) {
        return STATUS_INVALID_HANDLE;
    }
    if asynchronous == 0 || event != 0 {
        let r = crate::dlls::advapi32::reg_notify_change_key_value(
            key,
            watch_tree as i32,
            filter,
            event,
            (asynchronous != 0) as i32,
        );
        if r != 0 {
            return STATUS_INVALID_PARAMETER;
        }
    }
    let status = if asynchronous == 0 { 0 } else { STATUS_PENDING };
    if !io_status.is_null() {
        let at = io_status as usize;
        crate::dlls::legacy_com::put_ptr(at, status as usize);
        crate::dlls::legacy_com::put_ptr(at + crate::dlls::legacy_com::ptr_size(), 0);
    }
    status as i32
}

#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn nt_notify_change_key(
    key: usize,
    event: usize,
    apc_routine: usize,
    apc_context: usize,
    io_status: *mut c_void,
    filter: u32,
    watch_tree: u8,
    buffer: usize,
    buffer_size: u32,
    asynchronous: u8,
) -> i32 {
    nt_notify_change_multiple_keys(
        key,
        0,
        0,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        buffer_size,
        asynchronous,
    )
}

pub unsafe extern "win64" fn nt_query_key(
    handle: usize,
    info_class: u32,
    info: *mut u8,
    length: u32,
    result_length: *mut u32,
) -> i32 {
    if result_length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if !matches!(info_class, 0..=3) {
        return STATUS_INVALID_INFO_CLASS;
    }
    let k = match crate::dlls::advapi32::native_key_info(handle) {
        Ok(k) => k,
        Err(error) => return registry_status(error),
    };
    let built = if info_class == 2 {
        // KEY_FULL_INFORMATION, sans classe.
        let mut r = vec![0u8; 44];
        r[0..8].copy_from_slice(&k.last_write.to_le_bytes());
        r[8..12].copy_from_slice(&0u32.to_le_bytes());
        r[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        for (at, v) in [
            (16, 0),
            (20, k.sub_keys),
            (24, k.max_sub_key_len),
            (28, 0),
            (32, k.values),
            (36, k.max_value_name_len),
            (40, k.max_value_len),
        ] {
            r[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        Ok((r, 44))
    } else {
        // Basic et Node portent le dernier composant, Name le chemin complet.
        let name = if info_class == 3 {
            k.full_name.as_str()
        } else {
            k.full_name.rsplit('\\').next().unwrap_or("")
        };
        let wide: Vec<u16> = name.encode_utf16().collect();
        key_name_info(&wide, k.last_write, info_class)
    };
    match built {
        Ok((result, header)) => put_info(&result, header, info, length, result_length),
        Err(status) => status,
    }
}

/// Extract a Windows path from OBJECT_ATTRIBUTES (offset 0x10 → UNICODE_STRING).
unsafe fn oa_path(attrs: *const c_void) -> Option<String> {
    if attrs.is_null() {
        return None;
    }
    let obj_name_ptr = *((attrs as *const u8).add(0x10) as *const *const u8);
    if obj_name_ptr.is_null() {
        return None;
    }
    let len = ustr_len(obj_name_ptr) as usize / 2;
    let buf = ustr_buf_w(obj_name_ptr);
    if buf.is_null() || len == 0 {
        return None;
    }
    let wchars = std::slice::from_raw_parts(buf, len);
    let s = String::from_utf16_lossy(wchars);
    let s = s.strip_prefix("\\??\\").unwrap_or(&s);
    let s = s.strip_prefix("\\DosDevices\\").unwrap_or(s);
    let s = s.strip_prefix("\\\\?\\").unwrap_or(s);
    Some(s.to_string())
}

/// Map NT disposition to Rust OpenOptions.
unsafe fn apply_disposition(o: &mut std::fs::OpenOptions, disp: u32) {
    match disp {
        0 => {
            o.create(true).truncate(true);
        }
        1 => {}
        2 => {
            o.create_new(true);
        }
        3 => {
            o.create(true);
        }
        4 => {
            o.truncate(true);
        }
        5 => {
            o.create(true).truncate(true);
        }
        _ => {}
    }
}

/// Option de création FILE_DELETE_ON_CLOSE (winternl.h).
const FILE_DELETE_ON_CLOSE: u32 = 0x0000_1000;

/// `NtCreateFile` : ouvre ou crée un fichier via un chemin NT.
pub unsafe extern "win64" fn nt_create_file(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
    io: *mut c_void,
    _alloc: *const c_void,
    _file_attrs: u32,
    _share: u32,
    disposition: u32,
    options: u32,
    _ea: *const c_void,
    _ea_len: u32,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(win_path) = oa_path(attrs) else {
        return STATUS_INVALID_PARAMETER;
    };
    // Pilote AFD des sockets (mio/tokio, #1766).
    if super::afd::is_afd_path(&win_path) {
        return super::afd::open(handle, io);
    }
    // OBJECT_ATTRIBUTES.RootDirectory (+0x8) : nom relatif à un dossier
    // ouvert. `remove_dir_all` de la bibliothèque Rust ouvre ainsi chaque
    // entrée du dossier à effacer (#1885).
    let root = *((attrs as *const u8).add(8) as *const usize);
    // Un nom relatif ne remonte pas et ne repart pas de la racine :
    // Windows refuse « \x » et « .. » avec STATUS_OBJECT_NAME_INVALID.
    if root != 0
        && (win_path.starts_with(['\\', '/'])
            || win_path.split(['\\', '/']).any(|c| c == ".." || c == "."))
    {
        return STATUS_OBJECT_NAME_INVALID;
    }
    let linux_path = if root != 0 {
        let Some(base) =
            super::kernel32::fd_of_handle(root).and_then(super::ntdll_file::path_of_fd)
        else {
            return STATUS_INVALID_HANDLE;
        };
        base.join(win_path.replace('\\', "/"))
    } else {
        crate::paths::to_linux(&win_path)
    };
    let want_read = access & 0x8000_0000 != 0 || access & 1 != 0 || access & 0x0008_0000 != 0;
    let mut want_write = access & 0x4000_0000 != 0 || access & 2 != 0 || access & 0x0004_0000 != 0;
    // Un dossier s'ouvre en lecture seule sous Linux.
    if want_write && disposition == 1 && linux_path.is_dir() {
        want_write = false;
    }
    let mut o = std::fs::OpenOptions::new();
    o.read(want_read || !want_write).write(want_write);
    apply_disposition(&mut o, disposition);
    match o.open(&linux_path) {
        Ok(f) => {
            let h = super::kernel32::insert_file(f);
            *handle = h;
            // FILE_DELETE_ON_CLOSE : effacé à la fermeture du handle.
            if options & FILE_DELETE_ON_CLOSE != 0 {
                crate::trace!(
                    "NtCreateFile({}) : effacé à la fermeture",
                    linux_path.display()
                );
                crate::dlls::doomed::register(h, linux_path);
            }
            if !io.is_null() {
                (io as *mut u64).write(0);
                (io as *mut u64).add(1).write(disposition as u64);
            }
            STATUS_SUCCESS
        }
        Err(e) => {
            use std::io::ErrorKind;
            match e.kind() {
                ErrorKind::NotFound => STATUS_OBJECT_NAME_NOT_FOUND,
                ErrorKind::AlreadyExists => STATUS_OBJECT_NAME_COLLISION,
                ErrorKind::PermissionDenied => STATUS_ACCESS_DENIED,
                _ => STATUS_UNSUCCESSFUL,
            }
        }
    }
}

/// `NtOpenFile` : ouvre un fichier existant via un chemin NT.
pub unsafe extern "win64" fn nt_open_file(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
    io: *mut c_void,
    _share: u32,
    _options: u32,
) -> i32 {
    nt_create_file(
        handle,
        access,
        attrs,
        io,
        std::ptr::null(),
        0,
        0,
        1, // FILE_OPEN
        _options,
        std::ptr::null(),
        0,
    )
}

/// `NtSetInformationProcess` : réglages du processus (DEP, priorité
/// d'E/S, atténuations…) acceptés sans effet ; Linux en décide.
pub unsafe extern "win64" fn nt_set_information_process(
    _handle: usize,
    _info_class: u32,
    _info: *const c_void,
    _length: u32,
) -> u32 {
    0
}

/// `NtQueryInformationProcess` : stub minimal.
pub unsafe extern "win64" fn nt_query_information_process(
    handle: usize,
    info_class: u32,
    info: *mut c_void,
    length: u32,
    return_length: *mut u32,
) -> i32 {
    match info_class {
        0 => {
            // ProcessBasicInformation : PEB, PID et PID du parent.
            // Disposition (winternl.h) : ExitStatus, PebBaseAddress,
            // AffinityMask, BasePriority, UniqueProcessId,
            // InheritedFromUniqueProcessId ; 48 octets en x64, 24 pour un
            // programme 32 bits, où ULONG_PTR et les pointeurs font 4 octets
            // (#2542).
            let x86 = crate::wow32::pointer_size() == 4;
            let size: u32 = if x86 { 24 } else { 48 };
            if length < size {
                return STATUS_BUFFER_TOO_SMALL;
            }
            if info.is_null() {
                return STATUS_INVALID_PARAMETER;
            }
            std::ptr::write_bytes(info as *mut u8, 0, size as usize);
            // Un autre processus Windows de Winlux : son PEB est à l'adresse
            // fixe (crashpad, bac à sable de Chromium le lisent ensuite par
            // ReadProcessMemory).
            // PID gardé après la fin de l'enfant, comme GetProcessId (#650).
            let other = crate::dlls::kernel32::process_id_of(handle)
                .filter(|&pid| pid != std::process::id() as i32);
            let (peb, pid) = match other {
                Some(pid) => (crate::process::PEB_FIXED, pid as u32),
                None => (crate::process::peb(), std::process::id()),
            };
            let ppid = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|st| {
                    let rest = &st[st.rfind(')')? + 1..];
                    rest.split_whitespace().nth(1)?.parse::<usize>().ok()
                })
                .unwrap_or(0);
            let base = info as *mut u8;
            if x86 {
                // PEB x86 du programme lui-même ; celui d'un autre processus
                // n'est pas connu ici : 0, que Chromium traite en échec.
                let peb32 = if other.is_none() {
                    crate::wow32::peb32() as u32
                } else {
                    0
                };
                std::ptr::write_unaligned(base.add(4) as *mut u32, peb32);
                std::ptr::write_unaligned(base.add(16) as *mut u32, pid);
                std::ptr::write_unaligned(base.add(20) as *mut u32, ppid as u32);
            } else {
                std::ptr::write_unaligned(base.add(8) as *mut usize, peb);
                std::ptr::write_unaligned(base.add(16) as *mut usize, pid as usize);
                std::ptr::write_unaligned(base.add(40) as *mut usize, ppid);
            }
            if !return_length.is_null() {
                *return_length = size;
            }
            STATUS_SUCCESS
        }
        7 => {
            // ProcessDebugPort : 0 = pas de débogueur.
            if length < 8 {
                return STATUS_BUFFER_TOO_SMALL;
            }
            if info.is_null() {
                return STATUS_INVALID_PARAMETER;
            }
            std::ptr::write_unaligned(info as *mut usize, 0);
            if !return_length.is_null() {
                *return_length = 8;
            }
            STATUS_SUCCESS
        }
        29 => {
            // ProcessImageFileName : stub avec un chemin factice.
            if info.is_null() || length < 16 {
                return STATUS_BUFFER_TOO_SMALL;
            }
            std::ptr::write_bytes(info as *mut u8, 0, length as usize);
            if !return_length.is_null() {
                *return_length = 0;
            }
            STATUS_SUCCESS
        }
        58 if crate::dlls::kernel32::process_os_pid(handle)
            .is_none_or(|pid| pid == std::process::id() as i32) =>
        {
            // ProcessHandleTable du processus courant : une liste de ULONG.
            // Les handles de Winlux ne sont pas des objets du noyau et aucun
            // n'est de ceux que la fermeture des handles du bac à sable de
            // Chromium recherche (port de csrss, sections nommées) : la liste
            // rendue est vide. Sans cette classe, chaque renderer s'arrêtait
            // aussitôt (SBOX_FATAL_CLOSEHANDLES, code 7010, #1352).
            if !return_length.is_null() {
                *return_length = 0;
            }
            STATUS_SUCCESS
        }
        _ => STATUS_NOT_IMPLEMENTED,
    }
}

/// `NtQueryInformationThread` : stub.
pub unsafe extern "win64" fn nt_query_information_thread(
    handle: usize,
    info_class: u32,
    info: *mut c_void,
    length: u32,
    return_length: *mut u32,
) -> i32 {
    match info_class {
        0 => {
            // ThreadBasicInformation, 48 octets en x64 : ExitStatus (et
            // remplissage), TebBaseAddress, ClientId (UniqueProcess,
            // UniqueThread), AffinityMask, Priority, BasePriority. Disposition
            // de crashpad (util/win/process_structs.h, Apache 2.0), qui lit
            // ainsi le TEB de chaque fil d'un processus planté (#2024).
            let Some((status, teb, pid, tid, prio)) =
                crate::dlls::kernel32::thread_basic_info(handle)
            else {
                return STATUS_INVALID_HANDLE;
            };
            let cpus = std::thread::available_parallelism()
                .map_or(1, |n| n.get())
                .min(64);
            let mask = if cpus == 64 {
                u64::MAX
            } else {
                (1u64 << cpus) - 1
            };
            let mut b = Vec::with_capacity(48);
            b.extend_from_slice(&(status as u64).to_le_bytes());
            b.extend_from_slice(&(teb as u64).to_le_bytes());
            b.extend_from_slice(&(pid as u64).to_le_bytes());
            b.extend_from_slice(&(tid as u64).to_le_bytes());
            b.extend_from_slice(&mask.to_le_bytes());
            // Priorité : classe normale (8) plus la priorité relative.
            b.extend_from_slice(&(8 + prio).to_le_bytes());
            b.extend_from_slice(&prio.to_le_bytes());
            write_info(info, length, return_length, &b)
        }
        _ => STATUS_NOT_IMPLEMENTED,
    }
}

/// `NtSetInformationThread` : stub (souvent appelé pour changer la priorité).
pub unsafe extern "win64" fn nt_set_information_thread(
    _handle: usize,
    _info_class: u32,
    _info: *const c_void,
    _length: u32,
) -> i32 {
    STATUS_SUCCESS // Silently succeed
}

/// Copie `bytes` dans le tampon de sortie d'une requête Nt* : taille
/// requise dans `return_length`, STATUS_INFO_LENGTH_MISMATCH si trop petit.
unsafe fn write_info(info: *mut c_void, length: u32, return_length: *mut u32, bytes: &[u8]) -> i32 {
    if !return_length.is_null() {
        *return_length = bytes.len() as u32;
    }
    if (length as usize) < bytes.len() {
        return STATUS_INFO_LENGTH_MISMATCH;
    }
    if info.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), info as *mut u8, bytes.len());
    STATUS_SUCCESS
}

/// `NtQuerySystemInformation` : SystemBasicInformation (0),
/// SystemProcessorInformation (1), SystemTimeOfDayInformation (3),
/// SystemProcessInformation (5), SystemProcessorPerformanceInformation (8)
/// et SystemProcessIdInformation (88), avec les dispositions publiques de
/// winternl.h.
pub unsafe extern "win64" fn nt_query_system_information(
    info_class: u32,
    info: *mut c_void,
    length: u32,
    return_length: *mut u32,
) -> i32 {
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get());
    match info_class {
        0 => {
            // SYSTEM_BASIC_INFORMATION (64 octets).
            let mut sys: crate::dlls::kernel32::SystemInfo = std::mem::zeroed();
            crate::dlls::kernel32::get_system_info(&mut sys);
            let pages = libc::sysconf(libc::_SC_PHYS_PAGES).max(0) as u32;
            let mut b = Vec::with_capacity(64);
            b.extend_from_slice(&0u32.to_le_bytes()); // Reserved
            b.extend_from_slice(&156_250u32.to_le_bytes()); // TimerResolution (15,625 ms)
            b.extend_from_slice(&4096u32.to_le_bytes()); // PageSize
            b.extend_from_slice(&pages.to_le_bytes()); // NumberOfPhysicalPages
            b.extend_from_slice(&0u32.to_le_bytes()); // LowestPhysicalPageNumber
            b.extend_from_slice(&pages.to_le_bytes()); // HighestPhysicalPageNumber
            b.extend_from_slice(&65536u32.to_le_bytes()); // AllocationGranularity
            b.extend_from_slice(&(sys.minimum_application_address as u64).to_le_bytes());
            b.extend_from_slice(&(sys.maximum_application_address as u64).to_le_bytes());
            b.extend_from_slice(&(sys.active_processor_mask as u64).to_le_bytes());
            b.push(cpus.min(255) as u8); // NumberOfProcessors
            b.resize(64, 0);
            write_info(info, length, return_length, &b)
        }
        1 => {
            // SYSTEM_PROCESSOR_INFORMATION (12 octets) : AMD64, niveau 6.
            let mut b = Vec::with_capacity(12);
            b.extend_from_slice(&9u16.to_le_bytes()); // PROCESSOR_ARCHITECTURE_AMD64
            b.extend_from_slice(&6u16.to_le_bytes()); // ProcessorLevel
            b.extend_from_slice(&0u16.to_le_bytes()); // ProcessorRevision
            b.extend_from_slice(&(cpus.min(u16::MAX as usize) as u16).to_le_bytes());
            b.extend_from_slice(&0u32.to_le_bytes()); // ProcessorFeatureBits
            write_info(info, length, return_length, &b)
        }
        3 => {
            // SYSTEM_TIMEOFDAY_INFORMATION (48 octets) : démarrage, heure,
            // biais de fuseau en unités de 100 ns.
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| (d.as_nanos() / 100) as i64)
                + crate::intl::tz::FILETIME_UNIX_EPOCH;
            let uptime = crate::dlls::kernel32::get_tick_count64() as i64 * 10_000;
            let boot = now - uptime;
            let mut b = Vec::with_capacity(48);
            b.extend_from_slice(&boot.to_le_bytes()); // BootTime
            b.extend_from_slice(&now.to_le_bytes()); // CurrentTime
            b.extend_from_slice(&0i64.to_le_bytes()); // TimeZoneBias
            b.extend_from_slice(&0u32.to_le_bytes()); // TimeZoneId
            b.extend_from_slice(&0u32.to_le_bytes()); // Reserved
            b.extend_from_slice(&0u64.to_le_bytes()); // BootTimeBias
            b.extend_from_slice(&0u64.to_le_bytes()); // SleepTimeBias
            write_info(info, length, return_length, &b)
        }
        8 => {
            // SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION : 48 octets par
            // processeur, temps en unités de 100 ns depuis /proc/stat.
            let stat = std::fs::read_to_string("/proc/stat").unwrap_or_default();
            let hz = libc::sysconf(libc::_SC_CLK_TCK).max(1) as i64;
            let mut b = Vec::with_capacity(48 * cpus);
            for i in 0..cpus {
                let prefix = format!("cpu{i} ");
                let fields: Vec<i64> = stat
                    .lines()
                    .find(|l| l.starts_with(&prefix))
                    .map(|l| {
                        l.split_whitespace()
                            .skip(1)
                            .filter_map(|f| f.parse().ok())
                            .collect()
                    })
                    .unwrap_or_default();
                let get = |k: usize| fields.get(k).copied().unwrap_or(0) * 10_000_000 / hz;
                let (user, nice, system, idle, irq, softirq) =
                    (get(0), get(1), get(2), get(3), get(5), get(6));
                // Comme sous Windows, KernelTime inclut IdleTime.
                b.extend_from_slice(&idle.to_le_bytes()); // IdleTime
                b.extend_from_slice(&(system + idle + irq + softirq).to_le_bytes()); // KernelTime
                b.extend_from_slice(&(user + nice).to_le_bytes()); // UserTime
                b.extend_from_slice(&softirq.to_le_bytes()); // DpcTime
                b.extend_from_slice(&irq.to_le_bytes()); // InterruptTime
                b.extend_from_slice(&0u32.to_le_bytes()); // InterruptCount
                b.extend_from_slice(&0u32.to_le_bytes()); // remplissage
            }
            write_info(info, length, return_length, &b)
        }
        // Dispositions 64 bits seulement : un programme 32 bits garde
        // STATUS_NOT_IMPLEMENTED.
        5 | 88 if crate::wow32::pointer_size() != 8 => STATUS_NOT_IMPLEMENTED,
        5 => {
            let b = process_information(info as usize);
            write_info(info, length, return_length, &b)
        }
        88 => process_id_information(info, length, return_length),
        _ => {
            if !return_length.is_null() {
                *return_length = 0;
            }
            STATUS_NOT_IMPLEMENTED
        }
    }
}

/// FILETIME (100 ns depuis 1601) du démarrage de la machine (/proc/stat).
fn boot_filetime() -> i64 {
    let btime = std::fs::read_to_string("/proc/stat")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix("btime ")
                .and_then(|v| v.trim().parse::<i64>().ok())
        })
        .unwrap_or(0);
    btime * 10_000_000 + crate::intl::tz::FILETIME_UNIX_EPOCH
}

/// SystemProcessInformation (5) : une SYSTEM_PROCESS_INFORMATION de 256
/// octets par processus (disposition x64 publique, celle que lit
/// System.Diagnostics.Process de .NET), suivie d'une
/// SYSTEM_THREAD_INFORMATION de 80 octets par fil, puis du nom en UTF-16.
/// `base` est l'adresse où le tableau sera copié : ImageName.Buffer pointe
/// dedans.
fn process_information(base: usize) -> Vec<u8> {
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as i64;
    let to_100ns = |ticks: u64| ticks as i64 * 10_000_000 / hz;
    let boot = boot_filetime();
    let procs = crate::dlls::kernel32_node::system_processes();
    let mut b: Vec<u8> = Vec::new();
    for (index, p) in procs.iter().enumerate() {
        let start = b.len();
        let name: Vec<u16> = p.name.encode_utf16().collect();
        let name_at = 256 + 80 * p.threads.len();
        let size = (name_at + name.len() * 2 + 2).next_multiple_of(8);
        b.resize(start + size, 0);
        let e = &mut b[start..start + size];
        let put = |e: &mut [u8], at: usize, v: &[u8]| e[at..at + v.len()].copy_from_slice(v);
        let next = if index + 1 == procs.len() {
            0
        } else {
            size as u32
        };
        let created = boot + to_100ns(p.start_ticks);
        put(e, 0, &next.to_le_bytes()); // NextEntryOffset
        put(e, 4, &(p.threads.len() as u32).to_le_bytes()); // NumberOfThreads
        put(e, 32, &created.to_le_bytes()); // CreateTime
        put(e, 40, &to_100ns(p.user_ticks).to_le_bytes()); // UserTime
        put(e, 48, &to_100ns(p.kernel_ticks).to_le_bytes()); // KernelTime
        let bytes = (name.len() * 2) as u16;
        put(e, 56, &bytes.to_le_bytes()); // ImageName.Length
        put(e, 58, &(bytes + 2).to_le_bytes()); // ImageName.MaximumLength
        put(e, 64, &((base + start + name_at) as u64).to_le_bytes()); // ImageName.Buffer
        put(e, 72, &8i32.to_le_bytes()); // BasePriority (normale)
        put(e, 80, &(p.pid as u64).to_le_bytes()); // UniqueProcessId
        put(e, 88, &(p.ppid as u64).to_le_bytes()); // InheritedFromUniqueProcessId
        put(e, 100, &1u32.to_le_bytes()); // SessionId
        put(e, 112, &p.virtual_bytes.to_le_bytes()); // PeakVirtualSize
        put(e, 120, &p.virtual_bytes.to_le_bytes()); // VirtualSize
        put(e, 136, &p.resident_bytes.to_le_bytes()); // PeakWorkingSetSize
        put(e, 144, &p.resident_bytes.to_le_bytes()); // WorkingSetSize
        put(e, 184, &p.virtual_bytes.to_le_bytes()); // PagefileUsage
        put(e, 192, &p.virtual_bytes.to_le_bytes()); // PeakPagefileUsage
        put(e, 200, &p.resident_bytes.to_le_bytes()); // PrivatePageCount
        for (i, tid) in p.threads.iter().enumerate() {
            let t = 256 + 80 * i;
            put(e, t + 16, &created.to_le_bytes()); // CreateTime
            put(e, t + 40, &(p.pid as u64).to_le_bytes()); // ClientId.UniqueProcess
            put(e, t + 48, &(*tid as u64).to_le_bytes()); // ClientId.UniqueThread
            put(e, t + 56, &8i32.to_le_bytes()); // Priority
            put(e, t + 60, &8i32.to_le_bytes()); // BasePriority
            put(e, t + 68, &5u32.to_le_bytes()); // ThreadState : Waiting
        }
        for (i, c) in name.iter().enumerate() {
            put(e, name_at + 2 * i, &c.to_le_bytes());
        }
    }
    b
}

/// SystemProcessIdInformation (88) : nom d'un processus par son
/// identifiant. L'appelant fournit { ProcessId, ImageName } avec son propre
/// tampon ; trop court, MaximumLength reçoit la taille nécessaire.
unsafe fn process_id_information(info: *mut c_void, length: u32, return_length: *mut u32) -> i32 {
    if !return_length.is_null() {
        *return_length = 24;
    }
    if (length as usize) < 24 {
        return STATUS_INFO_LENGTH_MISMATCH;
    }
    if info.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let at = info as *mut u8;
    let pid = (at as *const u64).read_unaligned() as u32;
    let Some(p) = crate::dlls::kernel32_node::system_processes()
        .into_iter()
        .find(|p| p.pid == pid)
    else {
        return STATUS_INVALID_PARAMETER;
    };
    let name: Vec<u16> = p.name.encode_utf16().collect();
    let bytes = (name.len() * 2) as u16;
    let max = (at.add(10) as *const u16).read_unaligned();
    if max < bytes + 2 {
        (at.add(10) as *mut u16).write_unaligned(bytes + 2);
        return STATUS_INFO_LENGTH_MISMATCH;
    }
    let buffer = (at.add(16) as *const usize).read_unaligned() as *mut u16;
    if buffer.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    std::ptr::copy_nonoverlapping(name.as_ptr(), buffer, name.len());
    *buffer.add(name.len()) = 0;
    (at.add(8) as *mut u16).write_unaligned(bytes);
    STATUS_SUCCESS
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    /// GIO (GIMP) surveille une clé par NtNotifyChangeMultipleKeys avec
    /// une APC et sans événement : la demande part en attente.
    #[test]
    fn nt_notify_change_multiple_keys_attend() {
        let hkcu = crate::registry::HKEY_CURRENT_USER;
        let mut io = [7usize; 2];
        unsafe {
            assert_eq!(
                nt_notify_change_multiple_keys(
                    hkcu,
                    0,
                    0,
                    0,
                    1,
                    0,
                    io.as_mut_ptr().cast(),
                    4,
                    1,
                    0,
                    0,
                    1
                ),
                STATUS_PENDING as i32
            );
            assert_eq!(io, [STATUS_PENDING as usize, 0]);
            assert_eq!(
                nt_notify_change_multiple_keys(
                    0x1234,
                    0,
                    0,
                    0,
                    1,
                    0,
                    io.as_mut_ptr().cast(),
                    4,
                    1,
                    0,
                    0,
                    1
                ),
                STATUS_INVALID_HANDLE
            );
            assert_eq!(
                nt_notify_change_key(hkcu, 0, 1, 0, io.as_mut_ptr().cast(), 0, 1, 0, 0, 1),
                STATUS_INVALID_PARAMETER
            );
            assert_eq!(
                nt_notify_change_multiple_keys(
                    hkcu,
                    2,
                    0,
                    0,
                    1,
                    0,
                    io.as_mut_ptr().cast(),
                    4,
                    1,
                    0,
                    0,
                    1
                ),
                STATUS_INVALID_PARAMETER
            );
        }
    }

    #[test]
    fn nt_memory_queries_and_protection_use_real_pages_and_validate_handles() {
        let _teb = crate::process::test_teb();
        unsafe {
            let process = crate::dlls::kernel32::get_current_process();
            let allocation =
                crate::dlls::kernel32::virtual_alloc(std::ptr::null_mut(), 8192, 0x3000, 4);
            assert!(!allocation.is_null());
            crate::process::set_last_error(1234);
            let mut base = (allocation as *mut u8).add(7).cast();
            let mut size = 2;
            let mut old = 0;
            assert_eq!(
                nt_protect_virtual_memory(0, &mut base, &mut size, 2, &mut old),
                STATUS_INVALID_HANDLE
            );
            assert_eq!(size, 2);
            assert_eq!(
                nt_protect_virtual_memory(process, &mut base, &mut size, 2, &mut old),
                0
            );
            assert_eq!(base, allocation);
            assert_eq!(size, 4096);
            assert_eq!(old, 4);
            assert_eq!(crate::dlls::kernel32::get_last_error(), 1234);
            let mut info: crate::dlls::kernel32::MemoryBasicInformation = std::mem::zeroed();
            let mut length = 0;
            assert_eq!(
                nt_query_virtual_memory(
                    process,
                    allocation,
                    0,
                    (&mut info as *mut crate::dlls::kernel32::MemoryBasicInformation).cast(),
                    std::mem::size_of_val(&info),
                    &mut length
                ),
                0
            );
            assert_eq!(info.protect, 2);
            assert_eq!(info.region_size, 4096);
            assert_eq!(length, std::mem::size_of_val(&info));
            assert_eq!(
                nt_query_virtual_memory(
                    process,
                    allocation,
                    99,
                    std::ptr::null_mut(),
                    0,
                    &mut length
                ),
                0xC000_0003u32 as i32
            );
            assert_ne!(
                nt_protect_virtual_memory(process, &mut base, &mut size, 0, &mut old),
                0
            );
            assert_eq!(
                nt_protect_virtual_memory(process, &mut base, &mut size, 4, &mut old),
                0
            );
            *(allocation as *mut u8) = 42;
            assert_eq!(old, 2);
            assert_eq!(
                crate::dlls::kernel32::virtual_free(allocation, 0, 0x8000),
                1
            );
        }
    }
}

/// Query the current process' real Windows memory map (MemoryBasicInformation).
pub unsafe extern "win64" fn nt_query_virtual_memory(
    handle: usize,
    addr: *const c_void,
    info_class: u32,
    info: *mut c_void,
    length: usize,
    return_length: *mut usize,
) -> i32 {
    // Autre processus : ses régions viennent de /proc/<pid>/maps (#1729).
    let current = crate::dlls::kernel32::is_current_process_handle(handle);
    if !current && crate::dlls::kernel32::process_os_pid(handle).is_none() {
        return STATUS_INVALID_HANDLE;
    }
    if info_class != 0 {
        return 0xC000_0003u32 as i32; // STATUS_INVALID_INFO_CLASS
    }
    // Programme x86 : MEMORY_BASIC_INFORMATION de 28 octets, comme pour
    // NtQuerySection (#1650) ; la disposition 64 bits (48 octets) lui
    // rendait STATUS_INFO_LENGTH_MISMATCH.
    let x86 = crate::dlls::legacy_com::x86();
    let required = if x86 {
        28
    } else {
        std::mem::size_of::<crate::dlls::kernel32::MemoryBasicInformation>()
    };
    if !return_length.is_null() {
        *return_length = required;
    }
    if length < required {
        return 0xC000_0004u32 as i32;
    }
    if info.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let previous = crate::dlls::kernel32::get_last_error();
    let result = match (x86, current) {
        (true, true) => {
            crate::wow32::virtual_query32(addr as usize as u32, info as usize as u32, length as u32)
                as usize
        }
        (true, false) => crate::wow32::virtual_query_ex32(
            handle as u32,
            addr as usize as u32,
            info as usize as u32,
            length as u32,
        ) as usize,
        (false, true) => crate::dlls::kernel32::virtual_query(addr, info.cast(), length),
        (false, false) => {
            crate::dlls::kernel32::virtual_query_ex(handle, addr, info.cast(), length)
        }
    };
    crate::process::set_last_error(previous);
    if result == 0 {
        STATUS_INVALID_PARAMETER
    } else {
        STATUS_SUCCESS
    }
}

/// `NtDelayExecution` : dort pendant le délai spécifié.
/// Le délai est en unités de 100 ns ; un délai négatif est relatif.
pub unsafe extern "win64" fn nt_delay_execution(_alertable: u8, delay: *const i64) -> i32 {
    if delay.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let d = *delay;
    let ms = if d < 0 {
        ((-d) / 10_000) as u64
    } else {
        (d / 10_000) as u64
    };
    std::thread::sleep(std::time::Duration::from_millis(ms));
    STATUS_SUCCESS
}

/// `NtAllocateVirtualMemory` : délègue à VirtualAlloc.
pub unsafe extern "win64" fn nt_allocate_virtual_memory(
    _process: usize,
    base: *mut *mut c_void,
    _zero_bits: usize,
    size: *mut usize,
    alloc_type: u32,
    protect: u32,
) -> i32 {
    if base.is_null() || size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let result = crate::dlls::kernel32::virtual_alloc(*base, *size, alloc_type, protect);
    if result.is_null() {
        return 0xC000_0017u32 as i32;
    } // STATUS_NO_MEMORY
    *base = result;
    STATUS_SUCCESS
}

/// `NtFreeVirtualMemory` : délègue à VirtualFree.
pub unsafe extern "win64" fn nt_free_virtual_memory(
    _process: usize,
    base: *mut *mut c_void,
    size: *mut usize,
    free_type: u32,
) -> i32 {
    if base.is_null() || size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let result = crate::dlls::kernel32::virtual_free(*base, *size, free_type);
    if result != 0 {
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_PARAMETER
    }
}

/// Apply page protections, returning the aligned range only on success.
pub unsafe extern "win64" fn nt_protect_virtual_memory(
    process: usize,
    base: *mut *mut c_void,
    size: *mut usize,
    new_protect: u32,
    old_protect: *mut u32,
) -> i32 {
    if !crate::dlls::kernel32::is_current_process_handle(process) {
        return STATUS_INVALID_HANDLE;
    }
    if base.is_null() || size.is_null() || old_protect.is_null() || *size == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let start = *base as usize & !4095;
    let Some(end) = (*base as usize)
        .checked_add(*size)
        .and_then(|end| end.checked_add(4095))
        .map(|end| end & !4095)
    else {
        return STATUS_INVALID_PARAMETER;
    };
    let previous = crate::dlls::kernel32::get_last_error();
    let result = crate::dlls::kernel32::virtual_protect(*base, *size, new_protect, old_protect);
    let error = crate::dlls::kernel32::get_last_error();
    crate::process::set_last_error(previous);
    if result == 0 {
        return match error {
            487 => 0xC000_0018u32 as i32,
            8 => 0xC000_0017u32 as i32,
            _ => STATUS_INVALID_PARAMETER,
        };
    }
    *base = start as *mut c_void;
    *size = end - start;
    STATUS_SUCCESS
}

/// `NtReadVirtualMemory` : copie de la mémoire du processus courant.
pub unsafe extern "win64" fn nt_read_virtual_memory(
    _process: usize,
    base: *const c_void,
    buffer: *mut c_void,
    size: usize,
    bytes_read: *mut usize,
) -> i32 {
    if base.is_null() || buffer.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    std::ptr::copy_nonoverlapping(base as *const u8, buffer as *mut u8, size);
    if !bytes_read.is_null() {
        *bytes_read = size;
    }
    STATUS_SUCCESS
}

/// `NtWriteVirtualMemory` : écriture dans la mémoire du processus courant.
pub unsafe extern "win64" fn nt_write_virtual_memory(
    _process: usize,
    base: *mut c_void,
    buffer: *const c_void,
    size: usize,
    bytes_written: *mut usize,
) -> i32 {
    if base.is_null() || buffer.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    std::ptr::copy_nonoverlapping(buffer as *const u8, base as *mut u8, size);
    if !bytes_written.is_null() {
        *bytes_written = size;
    }
    STATUS_SUCCESS
}

const STATUS_OBJECT_NAME_EXISTS: i32 = 0x4000_0000;
const STATUS_NO_MEMORY: i32 = 0xC000_0017u32 as i32;
const STATUS_CONFLICTING_ADDRESSES: i32 = 0xC000_0018u32 as i32;
const STATUS_MAPPED_FILE_SIZE_ZERO: i32 = 0xC000_011Eu32 as i32;
const STATUS_NOT_SUPPORTED: i32 = 0xC000_00BBu32 as i32;
const OBJ_OPENIF: u32 = 0x80;

/// Code Win32 d'une section refusée → NTSTATUS.
fn section_status(err: u32) -> i32 {
    match err {
        2 => STATUS_OBJECT_NAME_NOT_FOUND,
        5 => STATUS_ACCESS_DENIED,
        6 => STATUS_INVALID_HANDLE,
        8 => STATUS_NO_MEMORY,
        487 => STATUS_CONFLICTING_ADDRESSES,
        1006 => STATUS_MAPPED_FILE_SIZE_ZERO,
        _ => STATUS_INVALID_PARAMETER,
    }
}

/// `OBJECT_ATTRIBUTES.Attributes` (décalage 0x18).
unsafe fn oa_attributes(attrs: *const c_void) -> u32 {
    if attrs.is_null() {
        0
    } else {
        std::ptr::read_unaligned((attrs as *const u8).add(0x18) as *const u32)
    }
}

/// `NtCreateSection` : section anonyme ou adossée à un fichier, nommée ou
/// non, sur le moteur de CreateFileMapping (#20) : un nom
/// `\Sessions\N\BaseNamedObjects\X` désigne la même section que `X` pour
/// CreateFileMapping, dans ce processus et dans les autres du compte.
pub unsafe extern "win64" fn nt_create_section(
    handle: *mut usize,
    _access: u32,
    attrs: *const c_void,
    max_size: *const c_void,
    protect: u32,
    _alloc: u32,
    file: usize,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let size = if max_size.is_null() {
        0
    } else {
        std::ptr::read_unaligned(max_size as *const u64)
    };
    let name = oa_path(attrs);
    let named = name.is_some();
    match crate::dlls::mmap::nt_create(file, protect, size, name) {
        Ok((h, existed)) if existed && named => {
            if oa_attributes(attrs) & OBJ_OPENIF != 0 {
                *handle = h;
                STATUS_OBJECT_NAME_EXISTS
            } else {
                crate::dlls::kernel32::close_handle(h);
                STATUS_OBJECT_NAME_COLLISION
            }
        }
        Ok((h, _)) => {
            *handle = h;
            STATUS_SUCCESS
        }
        Err(e) => section_status(e),
    }
}

/// `NtOpenSection` : section nommée existante.
pub unsafe extern "win64" fn nt_open_section(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(name) = oa_path(attrs) else {
        return STATUS_INVALID_PARAMETER;
    };
    match crate::dlls::mmap::nt_open(name, access) {
        0 => STATUS_OBJECT_NAME_NOT_FOUND,
        h => {
            *handle = h;
            STATUS_SUCCESS
        }
    }
}

/// `NtMapViewOfSection` : vue dans le processus courant (une vue dans un
/// autre processus n'est pas prise en charge).
pub unsafe extern "win64" fn nt_map_view_of_section(
    section: usize,
    process: usize,
    base: *mut *mut c_void,
    _zero_bits: usize,
    _commit: usize,
    offset: *mut c_void,
    size: *mut usize,
    _inherit: u32,
    _alloc: u32,
    protect: u32,
) -> i32 {
    if base.is_null() || size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if !crate::dlls::kernel32::is_current_process_handle(process) {
        return STATUS_NOT_SUPPORTED;
    }
    let off = if offset.is_null() {
        0
    } else {
        std::ptr::read_unaligned(offset as *const u64)
    };
    match crate::dlls::mmap::nt_map(section, protect, off, *size, *base as usize) {
        Ok((addr, len)) => {
            *base = addr as *mut c_void;
            *size = len;
            STATUS_SUCCESS
        }
        Err(e) => section_status(e),
    }
}

/// `NtUnmapViewOfSection` : retire une vue de section du processus courant.
pub unsafe extern "win64" fn nt_unmap_view_of_section(_process: usize, base: *mut c_void) -> i32 {
    crate::dlls::mmap::unmap_view_of_file(base as usize);
    STATUS_SUCCESS
}

/// `NtQueryPerformanceCounter` : horloge monotone haute résolution.
pub unsafe extern "win64" fn nt_query_performance_counter(
    counter: *mut i64,
    frequency: *mut i64,
) -> i32 {
    if counter.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let mut ts: libc::timespec = std::mem::zeroed();
    libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    *counter = ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64;
    if !frequency.is_null() {
        *frequency = 1_000_000_000;
    }
    STATUS_SUCCESS
}

/// `NtTerminateProcess` : termine le processus courant.
pub unsafe extern "win64" fn nt_terminate_process(_handle: usize, code: u32) -> i32 {
    crate::dlls::kernel32::flush_and_exit(code as i32)
}

/// `NtDuplicateObject` : duplique un handle dans le même processus.
pub unsafe extern "win64" fn nt_duplicate_object(
    _src_process: usize,
    src_handle: usize,
    _tgt_process: usize,
    tgt_handle: *mut usize,
    _access: u32,
    _attrs: u32,
    options: u32,
) -> i32 {
    const DUPLICATE_CLOSE_SOURCE: u32 = 0x01;
    if tgt_handle.is_null() && options & DUPLICATE_CLOSE_SOURCE == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    if let Some(obj) = super::kernel32::lookup_sync(src_handle) {
        if !tgt_handle.is_null() {
            let new_h = super::kernel32::add_sync(obj, None);
            *tgt_handle = new_h;
        }
        if options & DUPLICATE_CLOSE_SOURCE != 0 {
            super::kernel32::close_handle(src_handle);
        }
        return STATUS_SUCCESS;
    }
    let dup_result = super::kernel32::duplicate_handle_impl(src_handle);
    if let Some(new_h) = dup_result {
        if !tgt_handle.is_null() {
            *tgt_handle = new_h;
        }
        if options & DUPLICATE_CLOSE_SOURCE != 0 {
            super::kernel32::close_handle(src_handle);
        }
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_HANDLE
    }
}

/// `NtCreateEvent` : stub.
pub unsafe extern "win64" fn nt_create_event(
    handle: *mut usize,
    _access: u32,
    _attrs: *const c_void,
    event_type: u32,
    initial_state: u8,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let h = crate::dlls::kernel32::create_event_a(
        0,
        if event_type == 1 { 1 } else { 0 },
        initial_state as i32,
        std::ptr::null(),
    );
    if h == 0 {
        return STATUS_INVALID_HANDLE;
    }
    *handle = h;
    STATUS_SUCCESS
}

/// `NtSetEvent` : signale un événement.
pub unsafe extern "win64" fn nt_set_event(handle: usize, _previous: *mut i32) -> i32 {
    if crate::dlls::kernel32::set_event(handle) != 0 {
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_HANDLE
    }
}

/// `NtResetEvent` : remet l'événement à non signalé.
pub unsafe extern "win64" fn nt_reset_event(handle: usize, _previous: *mut i32) -> i32 {
    if crate::dlls::kernel32::reset_event(handle) != 0 {
        STATUS_SUCCESS
    } else {
        STATUS_INVALID_HANDLE
    }
}

/// `NtWaitForSingleObject` : attend un objet du noyau.
pub unsafe extern "win64" fn nt_wait_for_single_object(
    handle: usize,
    _alertable: u8,
    timeout: *const i64,
) -> i32 {
    let ms = if timeout.is_null() {
        u32::MAX
    } else {
        let d = *timeout;
        if d < 0 {
            ((-d) / 10_000).min(u32::MAX as i64) as u32
        } else if d == 0 {
            0
        } else {
            (d / 10_000).min(u32::MAX as i64) as u32
        }
    };
    let result = crate::dlls::kernel32::wait_for_single_object(handle, ms);
    match result {
        0 => STATUS_SUCCESS,     // WAIT_OBJECT_0
        0x102 => STATUS_TIMEOUT, // WAIT_TIMEOUT
        _ => STATUS_INVALID_HANDLE,
    }
}

/// Délai NT (centaines de ns, négatif = relatif) en millisecondes.
unsafe fn timeout_ms(timeout: *const i64) -> u32 {
    if timeout.is_null() {
        return u32::MAX;
    }
    let d = *timeout;
    (d.unsigned_abs() / 10_000).min(u32::MAX as u64 - 1) as u32
}

/// `NtSignalAndWaitForSingleObject(HandleToSignal, HandleToWait, BOOLEAN
/// Alertable, PLARGE_INTEGER Timeout)` (signature : `nt_internals.h` du bac
/// à sable de Chromium, BSD) : l'équivalent NT de SignalObjectAndWait, que
/// nous servons déjà. Le bac à sable d'Acrobat la résout dans ntdll avant
/// de préparer son moteur de rendu (#3327).
pub unsafe extern "win64" fn nt_signal_and_wait_for_single_object(
    to_signal: usize,
    to_wait: usize,
    alertable: u8,
    timeout: *const i64,
) -> i32 {
    let r = crate::dlls::kernel32::signal_object_and_wait(
        to_signal,
        to_wait,
        timeout_ms(timeout),
        alertable as i32,
    );
    match r {
        0 => STATUS_SUCCESS,
        0x102 => STATUS_TIMEOUT,
        _ => STATUS_INVALID_HANDLE,
    }
}

/// `RtlCreateUserThread(Process, SecurityDescriptor, BOOLEAN
/// CreateSuspended, ZeroBits, MaximumStackSize, CommittedStackSize,
/// StartAddress, Parameter, PHANDLE Thread, PCLIENT_ID ClientId)`
/// (signature : `nt_internals.h` de Chromium, BSD ; importée par son bac à
/// sable, #3327). Un fil du processus courant passe par CreateThread ; un
/// autre processus n'est pas servi : STATUS_NOT_IMPLEMENTED, journalisé
/// une fois avec file:line.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn rtl_create_user_thread(
    process: usize,
    _security: usize,
    suspended: u8,
    _zero_bits: u32,
    max_stack: usize,
    committed_stack: usize,
    start: usize,
    param: usize,
    thread: *mut usize,
    // CLIENT_ID { UniqueProcess, UniqueThread } : deux champs de la taille
    // d'un pointeur. En `*mut usize`, le pont x86 en faisait une seule case
    // et UniqueThread ne revenait pas au programme (#1755).
    client_id: *mut c_void,
) -> i32 {
    let own = process == usize::MAX
        || crate::dlls::kernel32::get_process_id(process) == std::process::id();
    if !own {
        static VU: std::sync::Once = std::sync::Once::new();
        VU.call_once(|| {
            eprintln!(
                "winlux[ntdll] RtlCreateUserThread dans un autre processus : STATUS_NOT_IMPLEMENTED ({}:{})",
                file!(),
                line!()
            )
        });
        return STATUS_NOT_IMPLEMENTED;
    }
    if start == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut tid = 0u32;
    let h = crate::dlls::kernel32::create_thread(
        0,
        max_stack.max(committed_stack),
        start,
        param,
        if suspended != 0 { 4 } else { 0 },
        &mut tid,
    );
    if h == 0 {
        return status_of_last_error(STATUS_UNSUCCESSFUL);
    }
    if !thread.is_null() {
        *thread = h;
    }
    if !client_id.is_null() {
        let at = client_id as usize;
        crate::dlls::legacy_com::put_ptr(at, std::process::id() as usize);
        crate::dlls::legacy_com::put_ptr(at + crate::dlls::legacy_com::ptr_size(), tid as usize);
    }
    STATUS_SUCCESS
}

/// `NtFlushBuffersFile` : stub (flush un fichier par handle).
pub unsafe extern "win64" fn nt_flush_buffers_file(_handle: usize, _io: *mut c_void) -> i32 {
    STATUS_SUCCESS
}

/// `NtQueryAttributesFile` : récupère les attributs basiques d'un fichier.
pub unsafe extern "win64" fn nt_query_attributes_file(
    attrs: *const c_void,
    info: *mut c_void,
) -> i32 {
    let Some(win_path) = oa_path(attrs) else {
        return STATUS_INVALID_PARAMETER;
    };
    let linux_path = crate::paths::to_linux(&win_path);
    let meta = match std::fs::metadata(&linux_path) {
        Ok(m) => m,
        Err(_) => return STATUS_OBJECT_NAME_NOT_FOUND,
    };
    if !info.is_null() {
        let buf = info as *mut u8;
        std::ptr::write_bytes(buf, 0, 40);
        let file_attrs: u32 = if meta.is_dir() { 0x10 } else { 0x80 };
        std::ptr::write_unaligned(buf.add(32) as *mut u32, file_attrs);
    }
    STATUS_SUCCESS
}

// ============================================================
//  Ouvertures par identifiant ou par nom (#767)
// ============================================================
//
// Le bac à sable de Chromium intercepte toujours NtOpenThread, NtOpenProcess,
// NtOpenProcessToken(Ex) et NtOpenThreadToken(Ex) dans ses enfants : il les
// cherche dans la table d'exports de ntdll avant de créer le premier
// processus de rendu, et abandonne si l'une manque.

const STATUS_INVALID_CID: i32 = 0xC000_000Bu32 as i32;
const STATUS_NO_TOKEN: i32 = 0xC000_007Cu32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
/// OBJECT_ATTRIBUTES.Attributes : OBJ_INHERIT.
const OBJ_INHERIT: u32 = 0x2;

unsafe fn oa_inherit(attrs: *const c_void) -> i32 {
    if attrs.is_null() {
        return 0;
    }
    let a = std::ptr::read_unaligned((attrs as *const u8).add(0x18) as *const u32);
    (a & OBJ_INHERIT != 0) as i32
}

/// Code NTSTATUS de la dernière erreur Win32 posée par l'appel délégué.
fn status_of_last_error(default: i32) -> i32 {
    match crate::process::last_error() {
        5 => STATUS_ACCESS_DENIED,
        6 => STATUS_INVALID_HANDLE,
        2 => STATUS_OBJECT_NAME_NOT_FOUND,
        3 => STATUS_OBJECT_PATH_NOT_FOUND,
        1008 => STATUS_NO_TOKEN,
        _ => default,
    }
}

/// `NtOpenProcess` : CLIENT_ID.UniqueProcess désigne le processus.
pub unsafe extern "win64" fn nt_open_process(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
    cid: *const usize,
) -> i32 {
    if handle.is_null() || cid.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let h = crate::dlls::kernel32::open_process(access, oa_inherit(attrs), *cid as u32);
    if h == 0 {
        *handle = 0;
        return status_of_last_error(STATUS_INVALID_CID);
    }
    *handle = h;
    STATUS_SUCCESS
}

/// `NtOpenThread` : CLIENT_ID.UniqueThread désigne le thread.
pub unsafe extern "win64" fn nt_open_thread(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
    cid: *const usize,
) -> i32 {
    if handle.is_null() || cid.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let h = crate::dlls::kernel32::open_thread(access, oa_inherit(attrs), *cid.add(1) as u32);
    if h == 0 {
        *handle = 0;
        return status_of_last_error(STATUS_INVALID_CID);
    }
    *handle = h;
    STATUS_SUCCESS
}

/// `NtOpenProcessToken`.
pub unsafe extern "win64" fn nt_open_process_token(
    process: usize,
    access: u32,
    token: *mut usize,
) -> i32 {
    if token.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if crate::dlls::security::OpenProcessToken(process, access, token) != 0 {
        STATUS_SUCCESS
    } else {
        status_of_last_error(STATUS_UNSUCCESSFUL)
    }
}

/// `NtOpenProcessTokenEx` : les attributs du handle ne changent rien ici.
pub unsafe extern "win64" fn nt_open_process_token_ex(
    process: usize,
    access: u32,
    _attributes: u32,
    token: *mut usize,
) -> i32 {
    nt_open_process_token(process, access, token)
}

/// `NtQueryInformationToken` (Learn, ntifs.h) : `(TokenHandle,
/// TokenInformationClass, TokenInformation, TokenInformationLength,
/// ReturnLength) -> NTSTATUS`, la même lecture que GetTokenInformation
/// (#3310 : 28e interception du courtier d'Acrobat).
/// Learn : STATUS_BUFFER_TOO_SMALL avec la taille requise dans
/// ReturnLength ; une classe non servie rend STATUS_INVALID_INFO_CLASS.
pub unsafe extern "win64" fn nt_query_information_token(
    token: usize,
    class: u32,
    info: *mut u8,
    len: u32,
    ret: *mut u32,
) -> i32 {
    crate::process::set_last_error(0);
    if crate::dlls::security::GetTokenInformation(token, class, info, len, ret) != 0 {
        return STATUS_SUCCESS;
    }
    match crate::process::last_error() {
        122 => STATUS_BUFFER_TOO_SMALL,
        87 => STATUS_INVALID_INFO_CLASS,
        _ => status_of_last_error(STATUS_UNSUCCESSFUL),
    }
}

/// `NtOpenThreadToken` : STATUS_NO_TOKEN si le thread n'emprunte aucune
/// identité, comme sous Windows.
pub unsafe extern "win64" fn nt_open_thread_token(
    thread: usize,
    _access: u32,
    _open_as_self: u8,
    token: *mut usize,
) -> i32 {
    if token.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if crate::dlls::security::open_thread_token(thread, token) != 0 {
        STATUS_SUCCESS
    } else {
        status_of_last_error(STATUS_NO_TOKEN)
    }
}

/// `NtOpenThreadTokenEx`.
pub unsafe extern "win64" fn nt_open_thread_token_ex(
    thread: usize,
    access: u32,
    open_as_self: u8,
    _attributes: u32,
    token: *mut usize,
) -> i32 {
    nt_open_thread_token(thread, access, open_as_self, token)
}

/// NtImpersonateAnonymousToken(ThreadHandle) : comme ImpersonateAnonymousToken
/// d'advapi32, l'emprunt d'identité ne change pas l'utilisateur Linux et
/// il est noté comme ImpersonateSelf (SecurityAnonymous). Le courtier du
/// bac à sable de Chromium (Thunderbird, Firefox : #405) intercepte cette
/// fonction ; il lit la table d'exports de ntdll et s'arrête si elle
/// manque (service_resolver.cc, ResolveTarget).
pub unsafe extern "win64" fn nt_impersonate_anonymous_token(_thread: usize) -> i32 {
    match crate::dlls::lookup("advapi32", "ImpersonateSelf") {
        Some(f) => {
            let f: unsafe extern "win64" fn(u32) -> i32 = std::mem::transmute(f);
            if f(0) != 0 {
                STATUS_SUCCESS
            } else {
                STATUS_ACCESS_DENIED
            }
        }
        None => STATUS_SUCCESS,
    }
}

/// Nom d'objet noyau tel que l'attend kernel32 (« Global\… », « Local\… »
/// ou nu) à partir de son chemin NT (« \BaseNamedObjects\… »,
/// « \Sessions\1\BaseNamedObjects\… »).
fn object_name_for_kernel32(nt: &str) -> String {
    match nt.find("BaseNamedObjects\\") {
        Some(i) => {
            let rest = &nt[i + "BaseNamedObjects\\".len()..];
            if nt.starts_with("\\BaseNamedObjects") {
                format!("Global\\{rest}")
            } else {
                rest.to_string()
            }
        }
        None => nt.to_string(),
    }
}

/// `NtOpenEvent` : ouverture d'un événement nommé.
pub unsafe extern "win64" fn nt_open_event(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(nt) = oa_path(attrs) else {
        return STATUS_INVALID_PARAMETER;
    };
    let mut w: Vec<u16> = object_name_for_kernel32(&nt).encode_utf16().collect();
    w.push(0);
    let h = crate::dlls::kernel32_ext::open_event_w(access, oa_inherit(attrs), w.as_ptr());
    if h == 0 {
        *handle = 0;
        return status_of_last_error(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    *handle = h;
    STATUS_SUCCESS
}

/// `NtOpenMutant` : ouverture d'un mutex nommé (#3252). Exportée par ntdll
/// (mingw-w64, ntdll.def.in). Learn ne la documente pas. **Inférence
/// nommée** : elle a la forme de ZwOpenEvent (Learn, wdm.h) et l'effet
/// d'OpenMutexW sur le nom désigné par OBJECT_ATTRIBUTES.
pub unsafe extern "win64" fn nt_open_mutant(
    handle: *mut usize,
    access: u32,
    attrs: *const c_void,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let Some(nt) = oa_path(attrs) else {
        return STATUS_INVALID_PARAMETER;
    };
    let mut w: Vec<u16> = object_name_for_kernel32(&nt).encode_utf16().collect();
    w.push(0);
    let h = crate::dlls::kernel32_legacy::open_mutex_w(access, oa_inherit(attrs), w.as_ptr());
    if h == 0 {
        *handle = 0;
        return status_of_last_error(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    *handle = h;
    STATUS_SUCCESS
}

/// `NtCreateMutant` : création (ou ouverture, si le nom existe déjà) d'un
/// mutex, nommé ou non (#3270). Exportée par ntdll (mingw-w64,
/// ntdll.def.in). Learn ne la documente pas. **Inférence nommée** : elle a
/// la forme de ZwCreateEvent (Learn, wdm.h) avec un seul BOOLEAN,
/// `(PHANDLE, ACCESS_MASK, POBJECT_ATTRIBUTES optionnel, BOOLEAN
/// InitialOwner) -> NTSTATUS`, et l'effet de CreateMutexW (Learn).
pub unsafe extern "win64" fn nt_create_mutant(
    handle: *mut usize,
    _access: u32,
    attrs: *const c_void,
    initial_owner: u8,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let name: Option<Vec<u16>> = oa_path(attrs).map(|nt| {
        object_name_for_kernel32(&nt)
            .encode_utf16()
            .chain([0])
            .collect()
    });
    crate::process::set_last_error(0);
    let h = crate::dlls::kernel32::create_mutex_w(
        0,
        (initial_owner != 0) as i32,
        name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()),
    );
    if h == 0 {
        *handle = 0;
        return status_of_last_error(STATUS_INVALID_PARAMETER);
    }
    *handle = h;
    // ERROR_ALREADY_EXISTS : Windows rend STATUS_OBJECT_NAME_EXISTS, un
    // succès (Learn, « Using NTSTATUS Values » : sévérité informative).
    if crate::process::last_error() == 183 {
        return STATUS_OBJECT_NAME_EXISTS;
    }
    STATUS_SUCCESS
}

/// `NtQueryFullAttributesFile` : FILE_NETWORK_OPEN_INFORMATION (56 octets).
pub unsafe extern "win64" fn nt_query_full_attributes_file(
    attrs: *const c_void,
    info: *mut c_void,
) -> i32 {
    let Some(win_path) = oa_path(attrs) else {
        return STATUS_INVALID_PARAMETER;
    };
    let meta = match std::fs::metadata(crate::paths::to_linux(&win_path)) {
        Ok(m) => m,
        Err(_) => return STATUS_OBJECT_NAME_NOT_FOUND,
    };
    if !info.is_null() {
        use std::os::unix::fs::MetadataExt;
        // FILETIME : centaines de nanosecondes depuis 1601.
        let ft = |secs: i64, nsec: i64| ((secs + 11_644_473_600) * 10_000_000 + nsec / 100) as u64;
        let b = info as *mut u8;
        std::ptr::write_bytes(b, 0, 56);
        let w64 = |off: usize, v: u64| std::ptr::write_unaligned(b.add(off) as *mut u64, v);
        w64(0, ft(meta.ctime(), meta.ctime_nsec()));
        w64(8, ft(meta.atime(), meta.atime_nsec()));
        w64(16, ft(meta.mtime(), meta.mtime_nsec()));
        w64(24, ft(meta.ctime(), meta.ctime_nsec()));
        let size = if meta.is_dir() { 0 } else { meta.len() };
        w64(32, (size + 4095) & !4095);
        w64(40, size);
        let file_attrs: u32 = if meta.is_dir() { 0x10 } else { 0x80 };
        std::ptr::write_unaligned(b.add(48) as *mut u32, file_attrs);
    }
    STATUS_SUCCESS
}

/// `NtRaiseHardError` : affiche un message d'erreur fatal.
pub unsafe extern "win64" fn nt_raise_hard_error(
    status: i32,
    _num_params: u32,
    _unicode_mask: u32,
    _params: *const usize,
    _option: u32,
    _response: *mut u32,
) -> i32 {
    eprintln!("winlux: NtRaiseHardError status=0x{:08X}", status as u32);
    STATUS_SUCCESS
}

/// Mode de compatibilité des fichiers « placeholder » du processus
/// (PHCM_*, Microsoft Learn) : 0 défaut de l'application, 1 placeholders
/// déguisés en fichiers ordinaires, 2 placeholders exposés. Winlux n'a
/// pas de fichiers à la demande : le mode est seulement retenu (WinDirStat,
/// #1089).
static PLACEHOLDER_MODE: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(1);

/// RtlSetProcessPlaceholderCompatibilityMode : rend l'ancien mode, ou
/// PHCM_ERROR_INVALID_PARAMETER (-1) pour un mode inconnu.
extern "win64" fn rtl_set_process_placeholder_compatibility_mode(mode: i8) -> i8 {
    if !(0..=2).contains(&mode) {
        return -1;
    }
    PLACEHOLDER_MODE.swap(mode, std::sync::atomic::Ordering::Relaxed)
}

extern "win64" fn rtl_query_process_placeholder_compatibility_mode() -> i8 {
    PLACEHOLDER_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

// ============================================================
//  Table d'exports
// ============================================================

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        // --- Rtl : existants ---
        "RtlGetCurrentPeb" => fn rtl_get_current_peb,
        "RtlGetCurrentTeb" => fn rtl_get_current_teb,
        "RtlGetLastWin32Error" => fn rtl_get_last_win32_error,
        "RtlSetLastWin32Error" => fn rtl_set_last_win32_error,
        "RtlGetVersion" => fn rtl_get_version,
        "RtlGetNtVersionNumbers" => fn rtl_get_nt_version_numbers,
        "RtlSetProcessPlaceholderCompatibilityMode" => fn rtl_set_process_placeholder_compatibility_mode,
        "RtlQueryProcessPlaceholderCompatibilityMode" => fn rtl_query_process_placeholder_compatibility_mode,
        "RtlConvertDeviceFamilyInfoToString" => fn rtl_convert_device_family_info_to_string,
        "RtlNtStatusToDosError" => fn rtl_nt_status_to_dos_error,
        "RtlAllocateHeap" => fn rtl_allocate_heap,
        "RtlFreeHeap" => fn rtl_free_heap,
        "RtlDisownModuleHeapAllocation" => fn rtl_disown_module_heap_allocation,
        "RtlReAllocateHeap" => fn rtl_reallocate_heap,
        "RtlInitUnicodeString" => fn rtl_init_unicode_string,
        "RtlDuplicateUnicodeString" => fn rtl_duplicate_unicode_string,
        "LdrLoadDll" => fn ldr_load_dll,
        "RtlFormatCurrentUserKeyPath" => fn rtl_format_current_user_key_path,
        "RtlRandomEx" => fn rtl_random_ex,
        // --- Rtl : strings ---
        "RtlInitAnsiString" => fn rtl_init_ansi_string,
        "RtlFreeAnsiString" => fn rtl_free_ansi_string,
        "RtlFreeUnicodeString" => fn rtl_free_unicode_string,
        "RtlAnsiStringToUnicodeString" => fn rtl_ansi_string_to_unicode_string,
        "RtlUnicodeStringToAnsiString" => fn rtl_unicode_string_to_ansi_string,
        "RtlUnicodeToMultiByteSize" => fn rtl_unicode_to_multibyte_size,
        "RtlMultiByteToUnicodeSize" => fn rtl_multibyte_to_unicode_size,
        "RtlCompareUnicodeString" => fn rtl_compare_unicode_string,
        "RtlEqualUnicodeString" => fn rtl_equal_unicode_string,
        "RtlCopyUnicodeString" => fn rtl_copy_unicode_string,
        "RtlAppendUnicodeStringToString" => fn rtl_append_unicode_string_to_string,
        "RtlHashUnicodeString" => fn rtl_hash_unicode_string,
        // --- Rtl : heap ---
        "RtlCreateHeap" => fn rtl_create_heap,
        "RtlDestroyHeap" => fn rtl_destroy_heap,
        "RtlSizeHeap" => fn rtl_size_heap,
        // --- Rtl : critical sections ---
        "RtlInitializeCriticalSection" => fn rtl_initialize_critical_section,
        "RtlInitializeCriticalSectionEx" => fn rtl_initialize_critical_section_ex,
        "RtlEnterCriticalSection" => fn rtl_enter_critical_section,
        "RtlLeaveCriticalSection" => fn rtl_leave_critical_section,
        "RtlTryEnterCriticalSection" => fn rtl_try_enter_critical_section,
        "RtlDeleteCriticalSection" => fn rtl_delete_critical_section,
        // --- Rtl : pointer encoding ---
        "RtlEncodePointer" => fn rtl_encode_pointer,
        "RtlDecodePointer" => fn rtl_decode_pointer,
        // --- Rtl : SEH ---
        "RtlPcToFileHeader" => fn rtl_pc_to_file_header,
        // --- Rtl : VEH ---
        // --- Rtl : performance counter ---
        "RtlQueryPerformanceCounter" => fn rtl_query_performance_counter,
        "RtlQueryPerformanceFrequency" => fn rtl_query_performance_frequency,
        // --- Rtl : SList ---
        "RtlInitializeSListHead" => fn rtl_initialize_slist_head,
        "RtlInterlockedPushEntrySList" => fn rtl_interlocked_push_entry_slist,
        "RtlInterlockedPopEntrySList" => fn rtl_interlocked_pop_entry_slist,
        "RtlInterlockedFlushSList" => fn rtl_interlocked_flush_slist,
        "RtlQueryDepthSList" => fn rtl_query_depth_slist,
        "RtlRunOnceInitialize" => fn rtl_run_once_initialize,
        "RtlRunOnceExecuteOnce" => fn rtl_run_once_execute_once,
        "RtlRunOnceBeginInitialize" => fn rtl_run_once_begin_initialize,
        "RtlRunOnceComplete" => fn rtl_run_once_complete,
        // --- Rtl : SRW Locks ---
        "RtlInitializeSRWLock" => fn rtl_initialize_srw_lock,
        "RtlAcquireSRWLockExclusive" => fn rtl_acquire_srw_lock_exclusive,
        "RtlReleaseSRWLockExclusive" => fn rtl_release_srw_lock_exclusive,
        "RtlAcquireSRWLockShared" => fn rtl_acquire_srw_lock_shared,
        "RtlReleaseSRWLockShared" => fn rtl_release_srw_lock_shared,
        "RtlTryAcquireSRWLockExclusive" => fn rtl_try_acquire_srw_lock_exclusive,
        "RtlTryAcquireSRWLockShared" => fn rtl_try_acquire_srw_lock_shared,
        // --- Rtl : Condition Variables ---
        "RtlInitializeConditionVariable" => fn rtl_initialize_condition_variable,
        "RtlSleepConditionVariableSRW" => fn rtl_sleep_condition_variable_srw,
        "RtlSleepConditionVariableCS" => fn rtl_sleep_condition_variable_cs,
        "RtlWakeConditionVariable" => fn rtl_wake_condition_variable,
        "RtlWakeAllConditionVariable" => fn rtl_wake_all_condition_variable,
        // --- Rtl : FLS ---
        "RtlFlsAlloc" => fn rtl_fls_alloc,
        "RtlFlsFree" => fn rtl_fls_free,
        "RtlFlsGetValue" => fn rtl_fls_get_value,
        "RtlFlsSetValue" => fn rtl_fls_set_value,
        // --- Rtl : misc ---
        "RtlSetProcessIsCritical" => fn rtl_set_process_is_critical,
        // --- Nt* ---
        "NtClose" => fn nt_close,
        "NtOpenKey" => fn nt_open_key,
        "NtOpenKeyEx" => fn nt_open_key_ex,
        "NtCreateKey" => fn nt_create_key,
        "NtQueryValueKey" => fn nt_query_value_key,
        "NtSetValueKey" => fn nt_set_value_key,
        "ZwSetValueKey" => fn nt_set_value_key,
        "NtDeleteValueKey" => fn nt_delete_value_key,
        "ZwDeleteValueKey" => fn nt_delete_value_key,
        "NtFlushKey" => fn nt_flush_key,
        "ZwFlushKey" => fn nt_flush_key,
        "NtEnumerateKey" => fn nt_enumerate_key,
        "ZwEnumerateKey" => fn nt_enumerate_key,
        "NtEnumerateValueKey" => fn nt_enumerate_value_key,
        "ZwEnumerateValueKey" => fn nt_enumerate_value_key,
        "NtQueryKey" => fn nt_query_key,
        "NtNotifyChangeKey" => fn nt_notify_change_key,
        "ZwNotifyChangeKey" => fn nt_notify_change_key,
        "NtNotifyChangeMultipleKeys" => fn nt_notify_change_multiple_keys,
        "ZwNotifyChangeMultipleKeys" => fn nt_notify_change_multiple_keys,
        "ZwQueryKey" => fn nt_query_key,
        "NtCreateFile" => fn nt_create_file,
        "NtOpenFile" => fn nt_open_file,
        "NtQueryInformationProcess" => fn nt_query_information_process,
        "NtSetInformationProcess" => fn nt_set_information_process,
        "ZwSetInformationProcess" => fn nt_set_information_process,
        "NtQueryInformationThread" => fn nt_query_information_thread,
        "NtSetInformationThread" => fn nt_set_information_thread,
        "NtQuerySystemInformation" => fn nt_query_system_information,
        "NtQueryVirtualMemory" => fn nt_query_virtual_memory,
        "NtDelayExecution" => fn nt_delay_execution,
        "NtAllocateVirtualMemory" => fn nt_allocate_virtual_memory,
        "NtFreeVirtualMemory" => fn nt_free_virtual_memory,
        "NtProtectVirtualMemory" => fn nt_protect_virtual_memory,
        "NtReadVirtualMemory" => fn nt_read_virtual_memory,
        "NtWriteVirtualMemory" => fn nt_write_virtual_memory,
        "NtCreateSection" => fn nt_create_section,
        "NtMapViewOfSection" => fn nt_map_view_of_section,
        "NtOpenSection" => fn nt_open_section,
        "NtUnmapViewOfSection" => fn nt_unmap_view_of_section,
        "NtQueryPerformanceCounter" => fn nt_query_performance_counter,
        "NtTerminateProcess" => fn nt_terminate_process,
        "NtDuplicateObject" => fn nt_duplicate_object,
        "NtCreateEvent" => fn nt_create_event,
        "NtSetEvent" => fn nt_set_event,
        "NtResetEvent" => fn nt_reset_event,
        "NtWaitForSingleObject" => fn nt_wait_for_single_object,
        "NtFlushBuffersFile" => fn nt_flush_buffers_file,
        "NtQueryAttributesFile" => fn nt_query_attributes_file,
        "NtQueryFullAttributesFile" => fn nt_query_full_attributes_file,
        "NtOpenProcess" => fn nt_open_process,
        "NtOpenThread" => fn nt_open_thread,
        "NtCreateLowBoxToken" => fn crate::dlls::security::nt_create_low_box_token,
        "NtOpenProcessToken" => fn nt_open_process_token,
        "NtQueryInformationToken" => fn nt_query_information_token,
        "NtSignalAndWaitForSingleObject" => fn nt_signal_and_wait_for_single_object,
        "RtlCreateUserThread" => fn rtl_create_user_thread,
        // Fonctions de la CRT que ntdll exporte : le bac à sable de Chromium
        // les résout dans la table d'exports de ntdll (#3327).
        "_strnicmp" => fn crate::dlls::crt::strnicmp,
        "strlen" => fn crate::dlls::msvcrt::strlen,
        "wcslen" => fn crate::dlls::crt::wcslen,
        "memcpy" => fn crate::dlls::msvcrt::memcpy,
        // Recherché juste après memcpy par le même courtier (Acrobat, i20, #3367).
        "_wcsnicmp" => fn crate::dlls::crt_ucrt::wcsnicmp,
        "NtOpenProcessTokenEx" => fn nt_open_process_token_ex,
        "NtOpenThreadToken" => fn nt_open_thread_token,
        "NtOpenThreadTokenEx" => fn nt_open_thread_token_ex,
        "NtOpenEvent" => fn nt_open_event,
        "NtOpenMutant" => fn nt_open_mutant,
        "NtCreateMutant" => fn nt_create_mutant,
        "NtRaiseHardError" => fn nt_raise_hard_error,
        "NtImpersonateAnonymousToken" => fn nt_impersonate_anonymous_token,
    }
}

#[cfg(test)]
mod rtl_get_version_tests {
    use super::*;

    fn dword(b: &[u8], off: usize) -> u32 {
        u32::from_le_bytes(b[off..off + 4].try_into().unwrap())
    }

    /// Structure d'Avalonia (148 octets, szCSDVersion en ANSI) : succès,
    /// version remplie, rien d'écrit après la taille annoncée.
    #[test]
    fn structure_courte_acceptee_sans_debordement() {
        let mut buf = vec![0xAAu8; 300];
        buf[0..4].copy_from_slice(&148u32.to_le_bytes());
        let status = unsafe { rtl_get_version(buf.as_mut_ptr().cast()) };
        assert_eq!(status, STATUS_SUCCESS);
        assert_eq!(dword(&buf, 4), 10);
        assert_eq!(dword(&buf, 8), 0);
        assert_eq!(dword(&buf, 12), 19045);
        assert_eq!(dword(&buf, 16), 2);
        assert!(buf[20..148].iter().all(|&b| b == 0));
        assert!(buf[148..].iter().all(|&b| b == 0xAA));
    }

    /// RTL_OSVERSIONINFOEXW : champs étendus d'un poste de travail.
    #[test]
    fn structure_etendue() {
        let mut buf = vec![0xAAu8; 284];
        buf[0..4].copy_from_slice(&284u32.to_le_bytes());
        assert_eq!(
            unsafe { rtl_get_version(buf.as_mut_ptr().cast()) },
            STATUS_SUCCESS
        );
        assert_eq!(dword(&buf, 4), 10);
        assert_eq!(buf[282], 1);
        assert_eq!(u16::from_le_bytes([buf[276], buf[277]]), 0);
    }

    #[test]
    fn pointeur_nul_refuse() {
        assert_eq!(
            unsafe { rtl_get_version(std::ptr::null_mut()) },
            STATUS_INVALID_PARAMETER
        );
    }
}

#[cfg(test)]
mod section_tests {

    /// RtlRunOnceExecuteOnce : le rappel n'est appelé qu'une fois, son
    /// contexte est rendu, et un échec donne STATUS_UNSUCCESSFUL.
    #[test]
    fn rtl_run_once_execute_once_une_seule_fois() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static APPELS: AtomicUsize = AtomicUsize::new(0);
        extern "win64" fn reussit(_ro: usize, _p: usize, ctx: *mut usize) -> u32 {
            APPELS.fetch_add(1, Ordering::SeqCst);
            unsafe { *ctx = 0x40 };
            1
        }
        extern "win64" fn echoue(_ro: usize, _p: usize, _ctx: *mut usize) -> u32 {
            0
        }
        let mut once = 0usize;
        let ro = &mut once as *mut usize as usize;
        rtl_run_once_initialize(ro);
        let mut ctx = 0usize;
        for _ in 0..2 {
            let st = unsafe { rtl_run_once_execute_once(ro, reussit as usize, 0, &mut ctx) };
            assert_eq!(st, 0);
        }
        assert_eq!(APPELS.load(Ordering::SeqCst), 1);
        assert_eq!(ctx, 0x40);
        let mut autre = 0usize;
        let ro2 = &mut autre as *mut usize as usize;
        let st =
            unsafe { rtl_run_once_execute_once(ro2, echoue as usize, 0, std::ptr::null_mut()) };
        assert_eq!(st, STATUS_UNSUCCESSFUL);
    }

    use super::*;

    /// UNICODE_STRING (16 octets) + OBJECT_ATTRIBUTES (48 octets).
    fn attributes(name: &[u16], attributes: u32) -> (Vec<u8>, Vec<u8>) {
        let mut us = vec![0u8; 16];
        us[0..2].copy_from_slice(&((name.len() * 2) as u16).to_le_bytes());
        us[2..4].copy_from_slice(&((name.len() * 2) as u16).to_le_bytes());
        us[8..16].copy_from_slice(&(name.as_ptr() as u64).to_le_bytes());
        let mut oa = vec![0u8; 48];
        oa[0..4].copy_from_slice(&48u32.to_le_bytes());
        oa[16..24].copy_from_slice(&(us.as_ptr() as u64).to_le_bytes());
        oa[24..28].copy_from_slice(&attributes.to_le_bytes());
        (us, oa)
    }

    #[test]
    fn sections_nommees_de_ntdll_et_de_kernel32() {
        let _teb = crate::process::test_teb();
        unsafe {
            let name: Vec<u16> = format!(
                "\\Sessions\\1\\BaseNamedObjects\\winlux-section-{}",
                std::process::id()
            )
            .encode_utf16()
            .collect();
            let (_us, oa) = attributes(&name, 0);
            let size: u64 = 8192;
            let mut h = 0usize;
            let st = nt_create_section(
                &mut h,
                0xF001F,
                oa.as_ptr().cast(),
                (&size as *const u64).cast(),
                4,
                0x0800_0000,
                0,
            );
            assert_eq!(st, STATUS_SUCCESS);
            // Même nom sans OBJ_OPENIF : collision ; avec : le même objet.
            let mut again = 0usize;
            let st = nt_create_section(
                &mut again,
                0xF001F,
                oa.as_ptr().cast(),
                (&size as *const u64).cast(),
                4,
                0x0800_0000,
                0,
            );
            assert_eq!(st, STATUS_OBJECT_NAME_COLLISION);
            let (_us2, oa_openif) = attributes(&name, OBJ_OPENIF);
            let st = nt_create_section(
                &mut again,
                0xF001F,
                oa_openif.as_ptr().cast(),
                (&size as *const u64).cast(),
                4,
                0x0800_0000,
                0,
            );
            assert_eq!(st, STATUS_OBJECT_NAME_EXISTS);
            // Vue par ntdll, relue par une vue de kernel32 sur le nom court.
            let mut base: *mut c_void = std::ptr::null_mut();
            let mut len = 0usize;
            let st = nt_map_view_of_section(
                h,
                usize::MAX,
                &mut base,
                0,
                0,
                std::ptr::null_mut(),
                &mut len,
                1,
                0,
                4,
            );
            assert_eq!(st, STATUS_SUCCESS);
            assert!(len >= 8192, "{len}");
            *(base as *mut u32) = 0x5EC7_1011;
            let short: Vec<u16> = format!("Local\\winlux-section-{}", std::process::id())
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let k = crate::dlls::mmap::open_file_mapping_w(4, 0, short.as_ptr());
            assert_ne!(k, 0);
            let view = crate::dlls::mmap::map_view_of_file(k, 4, 0, 0, 0) as *const u32;
            assert_eq!(*view, 0x5EC7_1011);
            let mut opened = 0usize;
            assert_eq!(
                nt_open_section(&mut opened, 4, oa.as_ptr().cast()),
                STATUS_SUCCESS
            );
            assert_eq!(nt_unmap_view_of_section(usize::MAX, base), STATUS_SUCCESS);
            crate::dlls::mmap::unmap_view_of_file(view as usize);
            for x in [h, again, k, opened] {
                assert_eq!(nt_close(x), STATUS_SUCCESS);
            }
            let mut none = 0usize;
            assert_eq!(
                nt_open_section(&mut none, 4, oa.as_ptr().cast()),
                STATUS_OBJECT_NAME_NOT_FOUND
            );
            // Section anonyme sans taille : refusée.
            let mut anon = 0usize;
            assert_eq!(
                nt_create_section(
                    &mut anon,
                    0xF001F,
                    std::ptr::null(),
                    std::ptr::null(),
                    4,
                    0x0800_0000,
                    0
                ),
                STATUS_INVALID_PARAMETER
            );
        }
    }
}

#[cfg(test)]
mod process_information_tests {
    use super::*;

    /// ProcessBasicInformation x64 : PID et PID du parent (#2542).
    #[test]
    fn informations_de_base_x64_avec_le_parent() {
        let mut buf = [0u8; 48];
        let mut ret = 0u32;
        let st = unsafe {
            nt_query_information_process(
                usize::MAX,
                0,
                buf.as_mut_ptr() as *mut c_void,
                48,
                &mut ret,
            )
        };
        assert_eq!(st, STATUS_SUCCESS);
        assert_eq!(ret, 48);
        let rd = |o: usize| u64::from_le_bytes(buf[o..o + 8].try_into().unwrap());
        assert_eq!(rd(16), std::process::id() as u64);
        assert_eq!(rd(40), unsafe { libc::getppid() } as u64);
    }

    /// #2542 : ProcessBasicInformation d'un programme 32 bits, 24 octets
    /// (Google Update : base::GetParentProcessId, puis CHECK(parent) dans
    /// GetCommandLineForPid). Avant, 24 < 48 était refusé et le parent
    /// valait 0. Vérifié dans un processus neuf (ce test relancé seul), le
    /// seul où le drapeau « programme x86 » peut être levé.
    #[test]
    fn informations_de_base_x86_avec_le_parent() {
        const ENFANT: &str = "WINLUX_TEST_PBI_X86";
        if std::env::var_os(ENFANT).is_some() {
            crate::wow32::force_active_for_test();
            let mut buf = [0xAAu8; 32];
            let mut ret = 0u32;
            let st = unsafe {
                nt_query_information_process(
                    usize::MAX,
                    0,
                    buf.as_mut_ptr() as *mut c_void,
                    24,
                    &mut ret,
                )
            };
            let rd = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap());
            let ok = st == STATUS_SUCCESS
                && ret == 24
                && rd(16) == std::process::id()
                && rd(20) == unsafe { libc::getppid() } as u32
                && buf[24..].iter().all(|&b| b == 0xAA);
            unsafe { libc::_exit(if ok { 0 } else { 1 }) };
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "dlls::ntdll::process_information_tests::informations_de_base_x86_avec_le_parent",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(ENFANT, "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let fin = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if std::time::Instant::now() > fin {
                let _ = child.kill();
                let _ = child.wait();
                panic!("le test x86 relancé n'a pas fini en 60 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(0), "ProcessBasicInformation x86");
    }

    /// Bac à sable de Chromium (#1352) : ProcessHandleTable sur soi-même
    /// réussit avec une liste vide, sinon le renderer se termine en 7010.
    #[test]
    fn table_des_handles_du_processus_courant_vide() {
        let mut buf = [0u32; 16];
        let mut ret = 0xffu32;
        let st = unsafe {
            nt_query_information_process(
                usize::MAX,
                58,
                buf.as_mut_ptr() as *mut c_void,
                64,
                &mut ret,
            )
        };
        assert_eq!(st, STATUS_SUCCESS);
        assert_eq!(ret, 0);
    }

    /// Process.GetProcesses de .NET (#1162) : la liste chaînée contient ce
    /// processus, ses fils et un nom lisible dans le tampon de l'appelant.
    #[test]
    fn liste_des_processus_comme_la_lit_dotnet() {
        unsafe {
            let mut needed = 0u32;
            assert_eq!(
                nt_query_system_information(5, std::ptr::null_mut(), 0, &mut needed),
                STATUS_INFO_LENGTH_MISMATCH
            );
            assert!(needed >= 256);
            // Marge : d'autres processus peuvent naître entre les deux appels.
            let mut buf = vec![0u64; (needed as usize + 65536) / 8];
            let len = (buf.len() * 8) as u32;
            let base = buf.as_mut_ptr() as *mut u8;
            assert_eq!(
                nt_query_system_information(5, base as *mut c_void, len, &mut needed),
                STATUS_SUCCESS
            );
            let me = libc::getpid() as u64;
            let mut at = 0usize;
            let mut mine = None;
            loop {
                let e = base.add(at);
                let pid = (e.add(80) as *const u64).read();
                let threads = (e.add(4) as *const u32).read();
                let name_len = (e.add(56) as *const u16).read() as usize;
                let name_ptr = (e.add(64) as *const usize).read();
                assert!(name_ptr >= base as usize && name_ptr < base as usize + needed as usize);
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(
                    name_ptr as *const u16,
                    name_len / 2,
                ));
                if pid == me {
                    assert!(threads >= 1);
                    let tid = (e.add(256 + 48) as *const u64).read();
                    let pid_of_thread = (e.add(256 + 40) as *const u64).read();
                    assert_eq!(pid_of_thread, me);
                    assert!(tid > 0);
                    assert!(!name.is_empty());
                    mine = Some(name);
                }
                let next = (e as *const u32).read() as usize;
                if next == 0 {
                    break;
                }
                at += next;
            }
            let mine = mine.expect("le processus courant doit être listé");

            // SystemProcessIdInformation : même nom pour le même PID.
            let mut text = [0u16; 4];
            let mut q = [0u8; 24];
            (q.as_mut_ptr() as *mut u64).write_unaligned(me);
            (q.as_mut_ptr().add(10) as *mut u16).write_unaligned(8);
            (q.as_mut_ptr().add(16) as *mut usize).write_unaligned(text.as_mut_ptr() as usize);
            let want = (mine.encode_utf16().count() * 2 + 2) as u16;
            if want > 8 {
                assert_eq!(
                    nt_query_system_information(
                        88,
                        q.as_mut_ptr() as *mut c_void,
                        24,
                        std::ptr::null_mut()
                    ),
                    STATUS_INFO_LENGTH_MISMATCH
                );
                assert_eq!((q.as_ptr().add(10) as *const u16).read_unaligned(), want);
            }
            let mut big = vec![0u16; want as usize / 2];
            (q.as_mut_ptr().add(10) as *mut u16).write_unaligned(want);
            (q.as_mut_ptr().add(16) as *mut usize).write_unaligned(big.as_mut_ptr() as usize);
            assert_eq!(
                nt_query_system_information(
                    88,
                    q.as_mut_ptr() as *mut c_void,
                    24,
                    std::ptr::null_mut()
                ),
                STATUS_SUCCESS
            );
            let n = (q.as_ptr().add(8) as *const u16).read_unaligned() as usize / 2;
            assert_eq!(String::from_utf16_lossy(&big[..n]), mine);
        }
    }
}

/// Fonctions de la CRT que ntdll.dll exporte sous Windows x64 : noms de
/// mingw-w64 `mingw-w64-crt/lib-common/ntdllcrt.def.in` (domaine public),
/// sans les entrées propres à i386/ARM ni les données (`_fltused`). Ceux que
/// notre CRT sert vont dans la table d'exports de l'image ntdll
/// (`dlls::add_ntdll_crt`) : un programme qui lit la table lui-même (courtier
/// du bac à sable Chromium, BSD) les trouve, comme GetProcAddress les
/// trouvait déjà par le repli vers msvcrt (#3389). Triée.
pub const CRT_REEXPORTS: &[&str] = &[
    "__C_specific_handler",
    "__isascii",
    "__iscsym",
    "__iscsymf",
    "__misaligned_access",
    "__toascii",
    "_atoi64",
    "_errno",
    "_i64toa",
    "_i64toa_s",
    "_i64tow",
    "_i64tow_s",
    "_itoa",
    "_itoa_s",
    "_itow",
    "_itow_s",
    "_lfind",
    "_local_unwind",
    "_ltoa",
    "_ltoa_s",
    "_ltow",
    "_ltow_s",
    "_makepath_s",
    "_memccpy",
    "_memicmp",
    "_setjmp",
    "_setjmpex",
    "_snprintf",
    "_snprintf_s",
    "_snscanf_s",
    "_snwprintf",
    "_snwprintf_s",
    "_snwscanf_s",
    "_splitpath",
    "_splitpath_s",
    "_strcmpi",
    "_stricmp",
    "_strlwr",
    "_strlwr_s",
    "_strnicmp",
    "_strnset_s",
    "_strset_s",
    "_strupr",
    "_strupr_s",
    "_swprintf",
    "_tolower",
    "_toupper",
    "_ui64toa",
    "_ui64toa_s",
    "_ui64tow",
    "_ui64tow_s",
    "_ultoa",
    "_ultoa_s",
    "_ultow",
    "_ultow_s",
    "_vscprintf",
    "_vscwprintf",
    "_vsnprintf",
    "_vsnprintf_s",
    "_vsnwprintf",
    "_vsnwprintf_s",
    "_vswprintf",
    "_wcsicmp",
    "_wcslwr",
    "_wcslwr_s",
    "_wcsnicmp",
    "_wcsnset_s",
    "_wcsset_s",
    "_wcstoi64",
    "_wcstoui64",
    "_wcsupr",
    "_wcsupr_s",
    "_wmakepath_s",
    "_wsplitpath_s",
    "_wtoi",
    "_wtoi64",
    "_wtol",
    "abs",
    "atan",
    "atan2",
    "atoi",
    "atol",
    "bsearch",
    "bsearch_s",
    "ceil",
    "cos",
    "fabs",
    "floor",
    "isalnum",
    "isalpha",
    "iscntrl",
    "isdigit",
    "isgraph",
    "islower",
    "isprint",
    "ispunct",
    "isspace",
    "isupper",
    "iswalnum",
    "iswalpha",
    "iswascii",
    "iswctype",
    "iswdigit",
    "iswgraph",
    "iswlower",
    "iswprint",
    "iswspace",
    "iswxdigit",
    "isxdigit",
    "labs",
    "log",
    "longjmp",
    "mbstowcs",
    "memchr",
    "memcmp",
    "memcpy",
    "memcpy_s",
    "memmove",
    "memmove_s",
    "memset",
    "pow",
    "qsort",
    "qsort_s",
    "sin",
    "sprintf",
    "sprintf_s",
    "sqrt",
    "sscanf",
    "sscanf_s",
    "strcat",
    "strcat_s",
    "strchr",
    "strcmp",
    "strcpy",
    "strcpy_s",
    "strcspn",
    "strlen",
    "strlwr",
    "strncat",
    "strncat_s",
    "strncmp",
    "strncpy",
    "strncpy_s",
    "strnlen",
    "strpbrk",
    "strrchr",
    "strspn",
    "strstr",
    "strtok_s",
    "strtol",
    "strtoul",
    "swprintf",
    "swprintf_s",
    "swscanf_s",
    "tan",
    "tolower",
    "toupper",
    "towlower",
    "towupper",
    "vsprintf",
    "vsprintf_s",
    "vswprintf_s",
    "wcscat",
    "wcscat_s",
    "wcschr",
    "wcscmp",
    "wcscpy",
    "wcscpy_s",
    "wcscspn",
    "wcslen",
    "wcslwr",
    "wcsncat",
    "wcsncat_s",
    "wcsncmp",
    "wcsncpy",
    "wcsncpy_s",
    "wcsnlen",
    "wcspbrk",
    "wcsrchr",
    "wcsspn",
    "wcsstr",
    "wcstok_s",
    "wcstol",
    "wcstombs",
    "wcstoul",
];

#[cfg(test)]
mod ouvertures_tests {
    use super::*;

    /// Fonctions que le bac à sable de Chromium intercepte dans chaque enfant
    /// (#767) : toutes exportées par ntdll, avec un relais de service.
    /// NtCreateMutant crée un mutex nommé ou non ; un nom existant rend
    /// STATUS_OBJECT_NAME_EXISTS avec un handle, et NtOpenMutant le
    /// retrouve (#3270).
    /// Les imports de ntdll que le bac à sable de Chromium (BSD) résout
    /// dans la table d'exports : `InitGlobalNt` de `policy_broker.cc`
    /// (60.0.3112.113) et de `sandbox_nt_util.cc` (actuel), plus ceux
    /// observés chez Acrobat (passe i19, #3327).
    #[test]
    fn imports_ntdll_du_bac_a_sable_3327() {
        let e = &crate::dlls::builtins()
            .iter()
            .find(|b| b.name == "ntdll")
            .expect("ntdll intégrée")
            .exports;
        for name in [
            "NtAllocateVirtualMemory",
            "NtCreateFile",
            "NtCreateSection",
            "NtClose",
            "NtDuplicateObject",
            "NtFreeVirtualMemory",
            "NtMapViewOfSection",
            "NtOpenThread",
            "NtOpenProcessTokenEx",
            "NtProtectVirtualMemory",
            "NtQueryAttributesFile",
            "NtQueryFullAttributesFile",
            "NtQueryInformationProcess",
            "NtQueryObject",
            "NtQuerySection",
            "NtQueryVirtualMemory",
            "NtSetInformationFile",
            "NtSignalAndWaitForSingleObject",
            "NtUnmapViewOfSection",
            "NtWaitForSingleObject",
            "NtOpenDirectoryObject",
            "RtlAllocateHeap",
            "RtlAnsiStringToUnicodeString",
            "RtlCompareUnicodeString",
            "RtlCreateHeap",
            "RtlCreateUserThread",
            "RtlDestroyHeap",
            "RtlFreeHeap",
            "RtlNtStatusToDosError",
            "_strnicmp",
            "strlen",
            "wcslen",
            "memcpy",
        ] {
            assert!(e.contains_key(name), "{name} absent de la table de ntdll");
        }
    }

    /// #3389 : toute la CRT que ntdll exporte sous Windows et que notre CRT
    /// sert est dans la table d'exports de l'image ntdll, lue comme le
    /// courtier du bac à sable de Chromium la lit ; ce qui n'est servi
    /// nulle part n'y est pas (pas d'export inventé).
    #[test]
    fn crt_de_ntdll_dans_l_image_3389() {
        assert!(super::CRT_REEXPORTS.windows(2).all(|w| w[0] < w[1]));
        let base = crate::dlls::module_handle("ntdll").expect("ntdll");
        let rd32 = |a: usize| unsafe { (a as *const u32).read_unaligned() } as usize;
        let pe = base + rd32(base + 0x3c);
        assert_eq!(rd32(pe), 0x4550);
        let dir = base + rd32(pe + 24 + 112);
        let noms: Vec<&[u8]> = (0..rd32(dir + 24))
            .map(|i| {
                let p = base + rd32(base + rd32(dir + 32) + 4 * i);
                unsafe { std::ffi::CStr::from_ptr(p as *const std::ffi::c_char) }.to_bytes()
            })
            .collect();
        let dans_l_image = |n: &str| noms.binary_search(&n.as_bytes()).is_ok();
        // Acrobat, passe i21 : cherché juste après _wcsnicmp.
        assert!(
            dans_l_image("swprintf_s"),
            "ntdll!swprintf_s absent de l'image"
        );
        for &n in super::CRT_REEXPORTS {
            let servi = crate::dlls::lookup("msvcrt", n).is_some();
            assert_eq!(
                dans_l_image(n),
                servi,
                "ntdll!{n} : image et repli divergent"
            );
        }
    }

    /// #3367 : `_wcsnicmp` est dans la table d'exports de l'image ntdll, lue
    /// comme le courtier du bac à sable de Chromium la lit (en-têtes PE,
    /// répertoire d'exports, recherche par nom) et non par GetProcAddress
    /// ni par le repli de `lookup` vers la CRT, qui le trouvaient déjà.
    #[test]
    fn wcsnicmp_dans_l_image_ntdll_3367() {
        let base = crate::dlls::module_handle("ntdll").expect("ntdll");
        let rd32 = |a: usize| unsafe { (a as *const u32).read_unaligned() } as usize;
        let rd16 = |a: usize| unsafe { (a as *const u16).read_unaligned() } as usize;
        assert_eq!(rd16(base), 0x5A4D);
        let pe = base + rd32(base + 0x3c);
        assert_eq!(rd32(pe), 0x4550);
        let dir = base + rd32(pe + 24 + 112);
        let noms: Vec<&[u8]> = (0..rd32(dir + 24))
            .map(|i| {
                let p = base + rd32(base + rd32(dir + 32) + 4 * i);
                unsafe { std::ffi::CStr::from_ptr(p as *const std::ffi::c_char) }.to_bytes()
            })
            .collect();
        // La table est triée : le courtier y cherche par dichotomie.
        assert!(
            noms.windows(2).all(|w| w[0] < w[1]),
            "table de ntdll non triée"
        );
        for name in ["_wcsnicmp", "_strnicmp", "memcpy", "wcslen", "strlen"] {
            assert!(
                noms.binary_search(&name.as_bytes()).is_ok(),
                "ntdll!{name} absent de la table de l'image"
            );
        }
        // Et le nom mène à la fonction : comparaison sans casse bornée.
        let a: Vec<u16> = "AbCdX\0".encode_utf16().collect();
        let b: Vec<u16> = "aBcDy\0".encode_utf16().collect();
        let f = crate::dlls::lookup("ntdll", "_wcsnicmp").expect("_wcsnicmp");
        let f: unsafe extern "win64" fn(*const u16, *const u16, usize) -> i32 =
            unsafe { std::mem::transmute(f) };
        assert_eq!(unsafe { f(a.as_ptr(), b.as_ptr(), 4) }, 0);
        assert!(unsafe { f(a.as_ptr(), b.as_ptr(), 5) } < 0);
    }

    #[test]
    fn nt_signal_and_wait_et_rtl_create_user_thread_3327() {
        let _teb = crate::process::test_teb();
        unsafe {
            use crate::dlls::kernel32::{create_event_w, wait_for_single_object};
            // Signale le premier événement, attend le second déjà signalé.
            let a = create_event_w(0, 1, 0, std::ptr::null());
            let b = create_event_w(0, 1, 1, std::ptr::null());
            let zero = 0i64;
            assert_eq!(
                nt_signal_and_wait_for_single_object(a, b, 0, &zero),
                STATUS_SUCCESS
            );
            assert_eq!(wait_for_single_object(a, 0), 0, "le premier est signalé");
            // Attente sur un événement non signalé : délai écoulé.
            let c = create_event_w(0, 1, 0, std::ptr::null());
            let court = -10_000i64; // 1 ms
            assert_eq!(
                nt_signal_and_wait_for_single_object(a, c, 0, &court),
                STATUS_TIMEOUT
            );

            // RtlCreateUserThread dans le processus courant.
            static VU: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            unsafe extern "win64" fn fil(p: usize) -> u32 {
                VU.store(p, std::sync::atomic::Ordering::SeqCst);
                0
            }
            let mut h = 0usize;
            let mut cid = [0usize; 2];
            let st = rtl_create_user_thread(
                usize::MAX,
                0,
                0,
                0,
                0,
                0,
                fil as usize,
                0x3327,
                &mut h,
                cid.as_mut_ptr().cast(),
            );
            assert_eq!(st, STATUS_SUCCESS);
            assert_ne!(h, 0);
            assert_eq!(cid[0], std::process::id() as usize);
            assert_ne!(cid[1], 0);
            assert_eq!(wait_for_single_object(h, 5000), 0);
            assert_eq!(VU.load(std::sync::atomic::Ordering::SeqCst), 0x3327);
        }
    }

    #[test]
    fn nt_query_information_token_lit_le_jeton_3310() {
        let _teb = crate::process::test_teb();
        unsafe {
            let mut token = 0usize;
            assert_eq!(
                nt_open_process_token(usize::MAX, 0x8, &mut token),
                STATUS_SUCCESS
            );
            // TokenUser (1) : taille requise d'abord, puis la lecture.
            let mut besoin = 0u32;
            assert_eq!(
                nt_query_information_token(token, 1, std::ptr::null_mut(), 0, &mut besoin),
                STATUS_BUFFER_TOO_SMALL
            );
            assert!(besoin >= 16, "taille requise {besoin}");
            let mut buf = vec![0u8; besoin as usize];
            let mut lu = 0u32;
            assert_eq!(
                nt_query_information_token(token, 1, buf.as_mut_ptr(), besoin, &mut lu),
                STATUS_SUCCESS
            );
            assert_eq!(lu, besoin);
            // TOKEN_USER : le pointeur de SID désigne le tampon lui-même.
            let sid = std::ptr::read_unaligned(buf.as_ptr() as *const usize);
            assert!(sid >= buf.as_ptr() as usize && sid < buf.as_ptr() as usize + buf.len());
            assert_eq!(
                nt_query_information_token(token, 0xFFFF, buf.as_mut_ptr(), besoin, &mut lu),
                STATUS_INVALID_INFO_CLASS
            );
        }
    }

    #[test]
    fn nt_create_mutant_cree_un_mutex_3270() {
        // GetLastError (183 si le nom existait) vit dans le TEB.
        let _teb = crate::process::test_teb();
        let nom = format!("winlux-3270-{}", std::process::id());
        let nt: Vec<u16> = format!("\\Sessions\\1\\BaseNamedObjects\\{nom}")
            .encode_utf16()
            .collect();
        let mut us = [0u8; 16];
        let octets = (nt.len() * 2) as u16;
        us[0..2].copy_from_slice(&octets.to_le_bytes());
        us[2..4].copy_from_slice(&octets.to_le_bytes());
        us[8..16].copy_from_slice(&(nt.as_ptr() as u64).to_le_bytes());
        let mut oa = [0u8; 0x30];
        oa[0..4].copy_from_slice(&0x30u32.to_le_bytes());
        oa[0x10..0x18].copy_from_slice(&(us.as_ptr() as u64).to_le_bytes());
        let (mut cree, mut encore, mut ouvert, mut anonyme) = (0usize, 0usize, 0usize, 0usize);
        let st_cree = unsafe { nt_create_mutant(&mut cree, 0x001F_0001, oa.as_ptr().cast(), 1) };
        let st_encore =
            unsafe { nt_create_mutant(&mut encore, 0x001F_0001, oa.as_ptr().cast(), 0) };
        let st_ouvert = unsafe { nt_open_mutant(&mut ouvert, 0x0010_0000, oa.as_ptr().cast()) };
        let st_anonyme =
            unsafe { nt_create_mutant(&mut anonyme, 0x001F_0001, std::ptr::null(), 0) };
        let st_nul = unsafe { nt_create_mutant(std::ptr::null_mut(), 0, std::ptr::null(), 0) };
        eprintln!(
            "      création {st_cree:#x}, recréation {st_encore:#x}, ouverture {st_ouvert:#x}, \
             anonyme {st_anonyme:#x}, handle nul {st_nul:#x}"
        );
        assert_eq!(st_cree, STATUS_SUCCESS);
        assert_ne!(cree, 0);
        assert_eq!(st_encore, STATUS_OBJECT_NAME_EXISTS);
        assert_ne!(encore, 0);
        assert_eq!(st_ouvert, STATUS_SUCCESS);
        assert_ne!(ouvert, 0);
        assert_eq!(st_anonyme, STATUS_SUCCESS);
        assert_ne!(anonyme, 0);
        assert_eq!(st_nul, STATUS_INVALID_PARAMETER);
        assert!(exports().contains_key("NtCreateMutant"));
    }

    /// NtOpenMutant ouvre un mutex nommé créé par CreateMutexW, et rend
    /// STATUS_OBJECT_NAME_NOT_FOUND pour un nom absent (#3252).
    #[test]
    fn nt_open_mutant_ouvre_un_mutex_nomme_3252() {
        let nom = format!("winlux-3252-{}", std::process::id());
        let w: Vec<u16> = nom.encode_utf16().chain([0]).collect();
        let cree = unsafe { crate::dlls::kernel32::create_mutex_w(0, 0, w.as_ptr()) };
        assert_ne!(cree, 0);
        let ouvrir = |nt: &str| -> (i32, usize) {
            let buf: Vec<u16> = nt.encode_utf16().collect();
            let mut us = [0u8; 16];
            let octets = (buf.len() * 2) as u16;
            us[0..2].copy_from_slice(&octets.to_le_bytes());
            us[2..4].copy_from_slice(&octets.to_le_bytes());
            us[8..16].copy_from_slice(&(buf.as_ptr() as u64).to_le_bytes());
            let mut oa = [0u8; 0x30];
            oa[0..4].copy_from_slice(&0x30u32.to_le_bytes());
            oa[0x10..0x18].copy_from_slice(&(us.as_ptr() as u64).to_le_bytes());
            let mut h = 0usize;
            let st = unsafe { nt_open_mutant(&mut h, 0x0010_0000, oa.as_ptr().cast()) };
            (st, h)
        };
        let (st, h) = ouvrir(&format!("\\Sessions\\1\\BaseNamedObjects\\{nom}"));
        eprintln!("      NtOpenMutant({nom}) = {st:#x}, handle {h:#x}");
        assert_eq!(st, STATUS_SUCCESS);
        assert_ne!(h, 0);
        let (absent, h2) = ouvrir("\\Sessions\\1\\BaseNamedObjects\\winlux-3252-absent");
        assert_eq!(absent, STATUS_OBJECT_NAME_NOT_FOUND);
        assert_eq!(h2, 0);
        assert!(exports().contains_key("NtOpenMutant"));
    }

    /// #407 : le lanceur de Firefox cherche LdrLoadDll et
    /// RtlDuplicateUnicodeString dans la table d'exports de ntdll.
    #[test]
    fn ldr_load_dll_et_copie_de_chaine_407() {
        let e = exports();
        assert!(e.contains_key("LdrLoadDll"));
        assert!(e.contains_key("RtlDuplicateUnicodeString"));
        unsafe {
            let nom: Vec<u16> = "kernel32.dll".encode_utf16().chain([0]).collect();
            let mut us = [0u8; 16];
            rtl_init_unicode_string(us.as_mut_ptr(), nom.as_ptr());
            let mut h = 0usize;
            assert_eq!(
                ldr_load_dll(std::ptr::null(), std::ptr::null(), us.as_ptr(), &mut h),
                STATUS_SUCCESS
            );
            assert_ne!(h, 0);
            let mut copie = [0u8; 16];
            assert_eq!(
                rtl_duplicate_unicode_string(1, us.as_ptr(), copie.as_mut_ptr()),
                STATUS_SUCCESS
            );
            assert_eq!(ustr_len(copie.as_ptr()), 24);
            assert_eq!(ustr_max(copie.as_ptr()), 26);
            let b = ustr_buf_w(copie.as_ptr());
            assert_eq!(*b.add(12), 0);
            assert_eq!(std::slice::from_raw_parts(b, 12), &nom[..12]);
            rtl_free_unicode_string(copie.as_mut_ptr());
            assert_eq!(
                rtl_duplicate_unicode_string(3, std::ptr::null(), copie.as_mut_ptr()),
                STATUS_SUCCESS
            );
            assert_eq!(ustr_len(copie.as_ptr()), 0);
            assert!(!ustr_buf(copie.as_ptr()).is_null());
            rtl_free_unicode_string(copie.as_mut_ptr());
        }
    }

    #[test]
    fn interceptions_de_base_du_bac_a_sable() {
        let e = &crate::dlls::builtins()
            .iter()
            .find(|b| b.name == "ntdll")
            .expect("ntdll intégrée")
            .exports;
        for name in [
            "NtOpenThread",
            "NtOpenProcess",
            "NtOpenProcessToken",
            "NtOpenProcessTokenEx",
            "NtSetInformationThread",
            "NtOpenThreadToken",
            "NtOpenThreadTokenEx",
            "NtMapViewOfSection",
            "NtUnmapViewOfSection",
            "NtCreateFile",
            "NtOpenFile",
            "NtQueryAttributesFile",
            "NtQueryFullAttributesFile",
            "NtSetInformationFile",
            "NtCreateKey",
            "NtOpenKey",
            "NtOpenKeyEx",
            "NtCreateEvent",
            "NtOpenEvent",
            "NtOpenMutant",
            "NtCreateMutant",
            "NtCreateSection",
            "NtAddAtom",
            "NtAddAtomEx",
            "NtFindAtom",
            "NtDeleteAtom",
            "NtQueryInformationAtom",
            "NtQueryInformationToken",
            // Les 27 noms cherchés par le courtier d'Acrobat (passe i17, #3304).
            "NtOpenSection",
            "NtDeleteValueKey",
            // Courtier de Thunderbird et Firefox (#405).
            "NtImpersonateAnonymousToken",
        ] {
            assert!(e.contains_key(name), "{name} absent de ntdll");
        }
        unsafe {
            let mut h = 0usize;
            let pid = libc::getpid() as usize;
            let tid = libc::syscall(libc::SYS_gettid) as usize;
            assert_eq!(
                nt_open_process(&mut h, 0x1000, std::ptr::null(), [pid, 0].as_ptr()),
                STATUS_SUCCESS
            );
            assert_ne!(h, 0);
            let mut t = 0usize;
            assert_eq!(
                nt_open_thread(&mut t, 0x40, std::ptr::null(), [0, tid].as_ptr()),
                STATUS_SUCCESS
            );
            assert_ne!(t, 0);
            let mut tok = 0usize;
            assert_eq!(nt_open_process_token(h, 8, &mut tok), STATUS_SUCCESS);
            assert_ne!(tok, 0);
            let mut none = 1usize;
            assert_eq!(
                nt_open_thread_token_ex(t, 8, 1, 0, &mut none),
                STATUS_NO_TOKEN
            );
            assert_eq!(none, 0);
        }
        assert_eq!(
            object_name_for_kernel32("\\Sessions\\1\\BaseNamedObjects\\evt"),
            "evt"
        );
        assert_eq!(
            object_name_for_kernel32("\\BaseNamedObjects\\evt"),
            "Global\\evt"
        );
    }
}

#[cfg(test)]
mod disown_tests {
    /// #2121 : WIL résout RtlDisownModuleHeapAllocation par GetProcAddress
    /// et l'appelle sur chaque bloc gardé ; le bloc reste utilisable.
    #[test]
    fn bloc_desavoue_reste_valide() {
        let f = crate::dlls::lookup("ntdll", "RtlDisownModuleHeapAllocation")
            .expect("ntdll!RtlDisownModuleHeapAllocation");
        let f: extern "win64" fn(usize, usize) -> i32 = unsafe { std::mem::transmute(f) };
        let mut bloc = vec![7u8; 32];
        assert_eq!(f(0, bloc.as_mut_ptr() as usize), 0);
        assert!(bloc.iter().all(|&b| b == 7));
    }
}

#[cfg(test)]
mod tests_famille_appareil_2222 {
    use super::*;

    /// #2222 : la fonction est exportée, rend les tailles requises en octets
    /// sur un tampon trop court, puis les deux chaînes.
    #[test]
    fn famille_et_forme_d_appareil_2222() {
        assert!(exports().contains_key("RtlConvertDeviceFamilyInfoToString"));
        let (mut a, mut b) = (0u32, 0u32);
        let r = unsafe {
            rtl_convert_device_family_info_to_string(
                &mut a,
                &mut b,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(r, STATUS_BUFFER_TOO_SMALL as u32);
        assert_eq!((a, b), (32, 16));
        let mut fam = [0xFFFFu16; 16];
        let mut forme = [0xFFFFu16; 8];
        let r = unsafe {
            rtl_convert_device_family_info_to_string(
                &mut a,
                &mut b,
                fam.as_mut_ptr(),
                forme.as_mut_ptr(),
            )
        };
        assert_eq!(r, 0);
        assert_eq!(String::from_utf16_lossy(&fam[..15]), "Windows.Desktop");
        assert_eq!(fam[15], 0);
        assert_eq!(String::from_utf16_lossy(&forme[..7]), "Unknown");
        assert_eq!(forme[7], 0);
    }
}

#[cfg(test)]
mod tests_numeros_de_version_nt {
    use super::*;

    /// Git Bash (msys2) appelle RtlGetNtVersionNumbers au démarrage : elle doit
    /// être exportée, rendre les numéros de GetVersionExW avec 0xF dans les
    /// 4 bits hauts du build, et accepter des pointeurs nuls.
    #[test]
    fn numeros_de_version_nt() {
        assert!(exports().contains_key("RtlGetNtVersionNumbers"));
        let (mut maj, mut min, mut build) = (0u32, 7u32, 0u32);
        unsafe { rtl_get_nt_version_numbers(&mut maj, &mut min, &mut build) };
        assert_eq!((maj, min), (10, 0));
        assert_eq!(build & 0xF000_0000, 0xF000_0000);
        assert_eq!(build & 0xFFFF, 19045);
        let mut seul = 0u32;
        unsafe {
            rtl_get_nt_version_numbers(std::ptr::null_mut(), std::ptr::null_mut(), &mut seul)
        };
        assert_eq!(seul, build);
        unsafe {
            rtl_get_nt_version_numbers(
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
    }
}

#[cfg(test)]
mod tests_facilite_win32_739 {
    #[test]
    fn mode_de_compatibilite_des_placeholders() {
        let avant = super::rtl_query_process_placeholder_compatibility_mode();
        assert_eq!(
            super::rtl_set_process_placeholder_compatibility_mode(2),
            avant
        );
        assert_eq!(super::rtl_query_process_placeholder_compatibility_mode(), 2);
        assert_eq!(super::rtl_set_process_placeholder_compatibility_mode(7), -1);
        assert_eq!(
            super::rtl_set_process_placeholder_compatibility_mode(avant),
            2
        );
    }

    use super::rtl_nt_status_to_dos_error as f;

    #[test]
    fn statut_de_facilite_win32_rend_l_erreur_win32() {
        assert_eq!(f(0xC007_006Du32 as i32), 109); // ERROR_BROKEN_PIPE
        assert_eq!(f(0xC007_00E8u32 as i32), 232); // ERROR_NO_DATA
        assert_eq!(f(0x8007_0005u32 as i32), 5);
        assert_eq!(f(0xC000_014Bu32 as i32), 109);
        assert_eq!(f(0x0007_006D), 317); // pas une erreur : inconnu
    }
}
