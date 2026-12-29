//! Fonctions de ntdll importées par le runtime msys2 de Git pour Windows
//! (msys-2.0.dll) et encore absentes de Winlux : répertoire courant,
//! sémaphores, minuteurs, événements, verrous de fichier et de mémoire,
//! tâches (job objects), jeton, registre, chaînes Unicode.
//!
//! Sources : Microsoft Learn (ntifs.h, wdm.h, ntddk.h et winternl.h pour
//! les routines Nt, Zw et Rtl de même nom, et leurs équivalents Win32).
//! Liste des fonctions : table des imports de msys-2.0.dll (msys2, logiciel
//! libre), lue avec `objdump -p` par le banc. Les routines s'appuient sur
//! les fonctions Win32 de Winlux et traduisent la dernière erreur en
//! NTSTATUS. Les paramètres BOOLEAN font un octet.

use std::ffi::c_void;

const STATUS_SUCCESS: i32 = 0;
const STATUS_OBJECT_NAME_EXISTS: i32 = 0x4000_0000;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;
const STATUS_NO_MORE_ENTRIES: i32 = 0x8000_001Au32 as i32;
const STATUS_UNSUCCESSFUL: i32 = 0xC000_0001u32 as i32;
const STATUS_NOT_IMPLEMENTED: i32 = 0xC000_0002u32 as i32;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
const STATUS_INVALID_HANDLE: i32 = 0xC000_0008u32 as i32;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
const STATUS_NO_MEMORY: i32 = 0xC000_0017u32 as i32;
const STATUS_ACCESS_DENIED: i32 = 0xC000_0022u32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
const STATUS_NOT_LOCKED: i32 = 0xC000_002Au32 as i32;
const STATUS_INVALID_INFO_CLASS: i32 = 0xC000_0003u32 as i32;
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035u32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
const STATUS_EAS_NOT_SUPPORTED: i32 = 0xC000_004Fu32 as i32;
const STATUS_LOCK_NOT_GRANTED: i32 = 0xC000_0055u32 as i32;
const STATUS_RANGE_NOT_LOCKED: i32 = 0xC000_007Eu32 as i32;
const STATUS_NOT_SUPPORTED: i32 = 0xC000_00BBu32 as i32;

const OBJ_OPENIF: u32 = 0x80;

/// Adresse d'une fonction intégrée de Winlux, sous sa forme exportée.
fn builtin(dll: &str, name: &str) -> Option<usize> {
    crate::dlls::lookup(dll, name)
}

macro_rules! call {
    ($dll:expr, $name:expr, fn($($t:ty),*) -> $r:ty, $($a:expr),*) => {{
        match builtin($dll, $name) {
            Some(f) => {
                let f: unsafe extern "win64" fn($($t),*) -> $r = std::mem::transmute(f);
                Some(f($($a),*))
            }
            None => None,
        }
    }};
}

/// Dernière erreur Win32 → NTSTATUS.
fn status_from_last_error() -> i32 {
    match crate::process::last_error() {
        0 => STATUS_UNSUCCESSFUL,
        2 | 3 => STATUS_OBJECT_NAME_NOT_FOUND,
        5 => STATUS_ACCESS_DENIED,
        6 => STATUS_INVALID_HANDLE,
        8 | 14 => STATUS_NO_MEMORY,
        24 => STATUS_INFO_LENGTH_MISMATCH,
        33 => STATUS_LOCK_NOT_GRANTED,
        50 => STATUS_NOT_SUPPORTED,
        122 => STATUS_BUFFER_TOO_SMALL,
        158 => STATUS_RANGE_NOT_LOCKED,
        183 => STATUS_OBJECT_NAME_COLLISION,
        _ => STATUS_INVALID_PARAMETER,
    }
}

fn status(ok: bool) -> i32 {
    if ok {
        STATUS_SUCCESS
    } else {
        status_from_last_error()
    }
}

// --- UNICODE_STRING (x64 : Length u16, MaximumLength u16, Buffer +8) -----

unsafe fn us_len(s: *const u8) -> usize {
    std::ptr::read_unaligned(s as *const u16) as usize
}
unsafe fn us_max(s: *const u8) -> usize {
    std::ptr::read_unaligned(s.add(2) as *const u16) as usize
}
unsafe fn us_buf(s: *const u8) -> *mut u16 {
    std::ptr::read_unaligned(s.add(8) as *const *mut u16)
}
unsafe fn us_units(s: *const u8) -> Vec<u16> {
    let (n, b) = (us_len(s) / 2, us_buf(s));
    if b.is_null() || n == 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(b, n).to_vec()
}
unsafe fn us_set(s: *mut u8, len: usize, max: usize, buf: *mut u16) {
    std::ptr::write_unaligned(s as *mut u16, len as u16);
    std::ptr::write_unaligned(s.add(2) as *mut u16, max as u16);
    std::ptr::write_unaligned(s.add(8) as *mut *mut u16, buf);
}

/// Nom d'un objet lu dans OBJECT_ATTRIBUTES, avec son répertoire racine,
/// sous la forme que les fonctions Win32 de Winlux reçoivent ; None pour un
/// objet anonyme.
unsafe fn object_name(attrs: *const u8) -> Result<Option<Vec<u16>>, i32> {
    if attrs.is_null() {
        return Ok(None);
    }
    let root = std::ptr::read_unaligned(attrs.add(0x8) as *const usize);
    let name = std::ptr::read_unaligned(attrs.add(0x10) as *const *const u8);
    if root == 0 && (name.is_null() || us_len(name) == 0) {
        return Ok(None);
    }
    let text = crate::dlls::object_directory::requested_name(attrs)?;
    let mut w: Vec<u16> = text.encode_utf16().collect();
    w.push(0);
    Ok(Some(w))
}

unsafe fn attrs_flags(attrs: *const u8) -> u32 {
    if attrs.is_null() {
        0
    } else {
        std::ptr::read_unaligned(attrs.add(0x18) as *const u32)
    }
}

/// Fin d'une création nommée : objet déjà là → STATUS_OBJECT_NAME_EXISTS
/// avec OBJ_OPENIF, STATUS_OBJECT_NAME_COLLISION sinon.
unsafe fn created(handle: *mut usize, h: usize, attrs: *const u8, named: bool) -> i32 {
    if h == 0 {
        return status_from_last_error();
    }
    if named && crate::process::last_error() == 183 {
        if attrs_flags(attrs) & OBJ_OPENIF == 0 {
            crate::dlls::kernel32::close_handle(h);
            return STATUS_OBJECT_NAME_COLLISION;
        }
        *handle = h;
        return STATUS_OBJECT_NAME_EXISTS;
    }
    *handle = h;
    STATUS_SUCCESS
}

fn name_ptr(n: &Option<Vec<u16>>) -> *const u16 {
    n.as_ref().map_or(std::ptr::null(), |v| v.as_ptr())
}

// --- Répertoire courant ----------------------------------------------------

/// RtlGetCurrentDirectory_U(BufferLength, Buffer) : longueur en octets du
/// répertoire courant (sans le zéro final) quand il tient dans le tampon ;
/// sinon la taille nécessaire, zéro final compris, et rien n'est écrit.
///
/// Le runtime msys2 lit aussi les octets du code de cette fonction pour y
/// retrouver une structure interne de ntdll (« FAST_CWD ») ; ce code est le
/// nôtre, il n'y trouve rien et prend son chemin de repli, qui passe par
/// les fonctions publiques ci-dessous.
pub unsafe extern "win64" fn rtl_get_current_directory_u(len: u32, buf: *mut u16) -> u32 {
    // GetCurrentDirectoryW rend le nombre de caractères écrits, ou la
    // taille nécessaire zéro compris : les deux cas de la routine native.
    crate::dlls::kernel32::get_current_directory_w(len / 2, buf) * 2
}

/// RtlSetCurrentDirectory_U(PathName).
pub unsafe extern "win64" fn rtl_set_current_directory_u(path: *const u8) -> i32 {
    if path.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let mut w = us_units(path);
    w.push(0);
    if crate::dlls::kernel32::set_current_directory_w(w.as_ptr()) != 0 {
        return STATUS_SUCCESS;
    }
    match crate::process::last_error() {
        2 | 3 => STATUS_OBJECT_PATH_NOT_FOUND,
        _ => status_from_last_error(),
    }
}

// --- Temps -----------------------------------------------------------------

pub unsafe extern "win64" fn nt_query_system_time(out: *mut u64) -> i32 {
    if out.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let mut t = 0u64;
    crate::dlls::kernel32::get_system_time_as_file_time(&mut t);
    std::ptr::write_unaligned(out, t);
    STATUS_SUCCESS
}

/// Résolution de l'horloge en unités de 100 ns : la plus grossière
/// (15,625 ms, la valeur par défaut des PC), la plus fine (0,5 ms) et la
/// courante.
pub unsafe extern "win64" fn nt_query_timer_resolution(
    coarsest: *mut u32,
    finest: *mut u32,
    current: *mut u32,
) -> i32 {
    if coarsest.is_null() || finest.is_null() || current.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    *coarsest = 156_250;
    *finest = 5_000;
    *current = 156_250;
    STATUS_SUCCESS
}

// --- Chaînes Unicode -------------------------------------------------------

/// RtlAppendUnicodeToString(Destination, Source) : ajoute une chaîne
/// terminée par zéro ; STATUS_BUFFER_TOO_SMALL si elle ne tient pas.
pub unsafe extern "win64" fn rtl_append_unicode_to_string(dst: *mut u8, src: *const u16) -> i32 {
    if dst.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if src.is_null() {
        return STATUS_SUCCESS;
    }
    let mut n = 0;
    while *src.add(n) != 0 {
        n += 1;
    }
    let (len, max, buf) = (us_len(dst), us_max(dst), us_buf(dst));
    if len + 2 * n > max || (n > 0 && buf.is_null()) {
        return STATUS_BUFFER_TOO_SMALL;
    }
    std::ptr::copy(src, buf.add(len / 2), n);
    let new = len + 2 * n;
    if new + 2 <= max {
        *buf.add(new / 2) = 0;
    }
    std::ptr::write_unaligned(dst as *mut u16, new as u16);
    STATUS_SUCCESS
}

fn upcase(c: u16) -> u16 {
    crate::dlls::ntdll_securite::rtl_upcase_unicode_char(c)
}

fn downcase(c: u16) -> u16 {
    let Some(ch) = char::from_u32(c as u32) else {
        return c;
    };
    let mut low = ch.to_lowercase();
    match (low.next(), low.next()) {
        (Some(l), None) if (l as u32) <= 0xFFFF => l as u32 as u16,
        _ => c,
    }
}

/// RtlPrefixUnicodeString(String1, String2, CaseInSensitive) : String1
/// est-elle le début de String2 ?
pub unsafe extern "win64" fn rtl_prefix_unicode_string(
    a: *const u8,
    b: *const u8,
    nocase: u8,
) -> u8 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    let (p, s) = (us_units(a), us_units(b));
    if p.len() > s.len() {
        return 0;
    }
    p.iter().zip(&s).all(|(&x, &y)| {
        if nocase != 0 {
            upcase(x) == upcase(y)
        } else {
            x == y
        }
    }) as u8
}

unsafe fn convert_case(dst: *mut u8, src: *const u8, allocate: u8, f: fn(u16) -> u16) -> i32 {
    if dst.is_null() || src.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let units: Vec<u16> = us_units(src).into_iter().map(f).collect();
    let bytes = units.len() * 2;
    let buf = if allocate != 0 {
        let p = crate::dlls::kernel32::heap_alloc(0, 0, bytes.max(2)) as *mut u16;
        if p.is_null() {
            return STATUS_NO_MEMORY;
        }
        us_set(dst, 0, bytes, p);
        p
    } else {
        if us_max(dst) < bytes {
            return STATUS_BUFFER_OVERFLOW;
        }
        us_buf(dst)
    };
    if bytes > 0 {
        std::ptr::copy(units.as_ptr(), buf, units.len());
    }
    std::ptr::write_unaligned(dst as *mut u16, bytes as u16);
    STATUS_SUCCESS
}

/// RtlUpcaseUnicodeString(Destination, Source, AllocateDestinationString).
pub unsafe extern "win64" fn rtl_upcase_unicode_string(
    dst: *mut u8,
    src: *const u8,
    alloc: u8,
) -> i32 {
    convert_case(dst, src, alloc, upcase)
}

/// RtlDowncaseUnicodeString(Destination, Source, AllocateDestinationString).
pub unsafe extern "win64" fn rtl_downcase_unicode_string(
    dst: *mut u8,
    src: *const u8,
    alloc: u8,
) -> i32 {
    convert_case(dst, src, alloc, downcase)
}

// --- Descripteur de sécurité -------------------------------------------------

/// RtlSetControlSecurityDescriptor(SecurityDescriptor, ControlBitsOfInterest,
/// ControlBitsToSet).
pub unsafe extern "win64" fn rtl_set_control_security_descriptor(
    sd: *mut u8,
    interest: u16,
    set: u16,
) -> i32 {
    if sd.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let ok = crate::dlls::chromium_win32::SetSecurityDescriptorControl(sd, interest, set);
    if ok != 0 {
        STATUS_SUCCESS
    } else {
        0xC000_0079u32 as i32 // STATUS_INVALID_SECURITY_DESCR
    }
}

// --- Sémaphores, minuteurs, événements --------------------------------------

/// NtCreateSemaphore(SemaphoreHandle, DesiredAccess, ObjectAttributes,
/// InitialCount, MaximumCount).
pub unsafe extern "win64" fn nt_create_semaphore(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
    initial: i32,
    maximum: i32,
) -> i32 {
    if handle.is_null() || maximum <= 0 || initial < 0 || initial > maximum {
        return STATUS_INVALID_PARAMETER;
    }
    let name = match object_name(attrs) {
        Ok(n) => n,
        Err(s) => return s,
    };
    crate::process::set_last_error(0);
    let h = call!(
        "kernel32",
        "CreateSemaphoreW",
        fn(usize, i32, i32, *const u16) -> usize,
        0,
        initial,
        maximum,
        name_ptr(&name)
    )
    .unwrap_or(0);
    created(handle, h, attrs, name.is_some())
}

/// NtOpenSemaphore(SemaphoreHandle, DesiredAccess, ObjectAttributes).
pub unsafe extern "win64" fn nt_open_semaphore(
    handle: *mut usize,
    access: u32,
    attrs: *const u8,
) -> i32 {
    open_named(handle, access, attrs, "OpenSemaphoreW")
}

unsafe fn open_named(handle: *mut usize, access: u32, attrs: *const u8, func: &str) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let name = match object_name(attrs) {
        Ok(Some(n)) => n,
        Ok(None) => return STATUS_OBJECT_NAME_NOT_FOUND,
        Err(s) => return s,
    };
    let h = call!(
        "kernel32",
        func,
        fn(u32, i32, *const u16) -> usize,
        access,
        0,
        name.as_ptr()
    )
    .unwrap_or(0);
    if h == 0 {
        return STATUS_OBJECT_NAME_NOT_FOUND;
    }
    *handle = h;
    STATUS_SUCCESS
}

/// NtQuerySemaphore : classe 0, SEMAPHORE_BASIC_INFORMATION { CurrentCount,
/// MaximumCount }.
pub unsafe extern "win64" fn nt_query_semaphore(
    h: usize,
    class: u32,
    info: *mut i32,
    len: u32,
    ret: *mut u32,
) -> i32 {
    if class != 0 {
        return STATUS_INVALID_INFO_CLASS;
    }
    if len < 8 || info.is_null() {
        return STATUS_INFO_LENGTH_MISMATCH;
    }
    let Some((count, max)) = crate::dlls::kernel32::semaphore_state(h) else {
        return STATUS_INVALID_HANDLE;
    };
    std::ptr::write_unaligned(info, count);
    std::ptr::write_unaligned(info.add(1), max);
    if !ret.is_null() {
        *ret = 8;
    }
    STATUS_SUCCESS
}

/// NtQueryEvent : classe 0, EVENT_BASIC_INFORMATION { EventType (0 :
/// réinitialisation manuelle, 1 : automatique), EventState }.
pub unsafe extern "win64" fn nt_query_event(
    h: usize,
    class: u32,
    info: *mut i32,
    len: u32,
    ret: *mut u32,
) -> i32 {
    if class != 0 {
        return STATUS_INVALID_INFO_CLASS;
    }
    if len < 8 || info.is_null() {
        return STATUS_INFO_LENGTH_MISMATCH;
    }
    let Some((manual, signaled)) = crate::dlls::kernel32::event_state(h) else {
        return STATUS_INVALID_HANDLE;
    };
    std::ptr::write_unaligned(info, if manual { 0 } else { 1 });
    std::ptr::write_unaligned(info.add(1), signaled as i32);
    if !ret.is_null() {
        *ret = 8;
    }
    STATUS_SUCCESS
}

/// NtCreateTimer(TimerHandle, DesiredAccess, ObjectAttributes, TimerType) :
/// 0 NotificationTimer (manuel), 1 SynchronizationTimer (automatique).
pub unsafe extern "win64" fn nt_create_timer(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
    kind: u32,
) -> i32 {
    if handle.is_null() || kind > 1 {
        return STATUS_INVALID_PARAMETER;
    }
    let name = match object_name(attrs) {
        Ok(n) => n,
        Err(s) => return s,
    };
    crate::process::set_last_error(0);
    let h = call!(
        "kernel32",
        "CreateWaitableTimerW",
        fn(usize, i32, *const u16) -> usize,
        0,
        (kind == 0) as i32,
        name_ptr(&name)
    )
    .unwrap_or(0);
    created(handle, h, attrs, name.is_some())
}

/// NtSetTimer(TimerHandle, DueTime, TimerApcRoutine, TimerContext,
/// ResumeTimer, Period, PreviousState) : la routine APC a la même forme que
/// celle de SetWaitableTimer.
pub unsafe extern "win64" fn nt_set_timer(
    h: usize,
    due: *const i64,
    apc: usize,
    ctx: usize,
    resume: u8,
    period: i32,
    previous: *mut u8,
) -> i32 {
    if due.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if !previous.is_null() {
        *previous = 0;
    }
    let ok = call!(
        "kernel32",
        "SetWaitableTimer",
        fn(usize, *const i64, i32, usize, usize, i32) -> i32,
        h,
        due,
        period,
        apc,
        ctx,
        resume as i32
    )
    .unwrap_or(0);
    status(ok != 0)
}

/// NtCancelTimer(TimerHandle, CurrentState).
pub unsafe extern "win64" fn nt_cancel_timer(h: usize, current: *mut u8) -> i32 {
    if !current.is_null() {
        *current = 0;
    }
    let ok = call!("kernel32", "CancelWaitableTimer", fn(usize) -> i32, h).unwrap_or(0);
    status(ok != 0)
}

/// NtQueryTimer : classe 0, TIMER_BASIC_INFORMATION { RemainingTime,
/// TimerState }. Winlux ne tient pas le temps restant à part : il est
/// rendu nul, minuteur non signalé.
pub unsafe extern "win64" fn nt_query_timer(
    h: usize,
    class: u32,
    info: *mut u8,
    len: u32,
    ret: *mut u32,
) -> i32 {
    if class != 0 {
        return STATUS_INVALID_INFO_CLASS;
    }
    if len < 16 || info.is_null() {
        return STATUS_INFO_LENGTH_MISMATCH;
    }
    if h == 0 {
        return STATUS_INVALID_HANDLE;
    }
    std::ptr::write_bytes(info, 0, 16);
    if !ret.is_null() {
        *ret = 16;
    }
    STATUS_SUCCESS
}

// --- Verrous de fichier et de mémoire -----------------------------------------

unsafe fn set_iosb(iosb: *mut u8, st: i32, info: usize) {
    if !iosb.is_null() {
        std::ptr::write_unaligned(iosb as *mut i64, st as i64);
        std::ptr::write_unaligned(iosb.add(8) as *mut usize, info);
    }
}

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    event: usize,
}

fn overlapped_at(offset: u64) -> Overlapped {
    Overlapped {
        internal: 0,
        internal_high: 0,
        offset: offset as u32,
        offset_high: (offset >> 32) as u32,
        event: 0,
    }
}

/// NtLockFile(FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
/// ByteOffset, Length, Key, FailImmediately, ExclusiveLock) : verrou posé de
/// façon synchrone ; l'événement éventuel est signalé à la fin.
pub unsafe extern "win64" fn nt_lock_file(
    h: usize,
    event: usize,
    _apc: usize,
    _apc_ctx: usize,
    iosb: *mut u8,
    offset: *const u64,
    length: *const u64,
    _key: u32,
    fail_now: u8,
    exclusive: u8,
) -> i32 {
    if offset.is_null() || length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let len = std::ptr::read_unaligned(length);
    let mut ov = overlapped_at(std::ptr::read_unaligned(offset));
    let flags = (fail_now != 0) as u32 | if exclusive != 0 { 2 } else { 0 };
    let ok = call!(
        "kernel32",
        "LockFileEx",
        fn(usize, u32, u32, u32, u32, *mut Overlapped) -> i32,
        h,
        flags,
        0,
        len as u32,
        (len >> 32) as u32,
        &mut ov
    )
    .unwrap_or(0);
    let st = if ok != 0 {
        STATUS_SUCCESS
    } else {
        match crate::process::last_error() {
            6 => STATUS_INVALID_HANDLE,
            _ => STATUS_LOCK_NOT_GRANTED,
        }
    };
    set_iosb(iosb, st, 0);
    if event != 0 {
        crate::dlls::kernel32::set_event(event);
    }
    st
}

/// NtUnlockFile(FileHandle, IoStatusBlock, ByteOffset, Length, Key).
pub unsafe extern "win64" fn nt_unlock_file(
    h: usize,
    iosb: *mut u8,
    offset: *const u64,
    length: *const u64,
    _key: u32,
) -> i32 {
    if offset.is_null() || length.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let len = std::ptr::read_unaligned(length);
    let mut ov = overlapped_at(std::ptr::read_unaligned(offset));
    let ok = call!(
        "kernel32",
        "UnlockFileEx",
        fn(usize, u32, u32, u32, *mut Overlapped) -> i32,
        h,
        0,
        len as u32,
        (len >> 32) as u32,
        &mut ov
    )
    .unwrap_or(0);
    let st = if ok != 0 {
        STATUS_SUCCESS
    } else {
        match crate::process::last_error() {
            6 => STATUS_INVALID_HANDLE,
            _ => STATUS_RANGE_NOT_LOCKED,
        }
    };
    set_iosb(iosb, st, 0);
    st
}

/// NtLockVirtualMemory(ProcessHandle, BaseAddress, RegionSize, MapType).
pub unsafe extern "win64" fn nt_lock_virtual_memory(
    _process: usize,
    base: *mut usize,
    size: *mut usize,
    _map: u32,
) -> i32 {
    if base.is_null() || size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let ok = call!(
        "kernel32",
        "VirtualLock",
        fn(usize, usize) -> i32,
        *base,
        *size
    )
    .unwrap_or(0);
    status(ok != 0)
}

/// NtUnlockVirtualMemory(ProcessHandle, BaseAddress, RegionSize, MapType).
pub unsafe extern "win64" fn nt_unlock_virtual_memory(
    _process: usize,
    base: *mut usize,
    size: *mut usize,
    _map: u32,
) -> i32 {
    if base.is_null() || size.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let ok = call!(
        "kernel32",
        "VirtualUnlock",
        fn(usize, usize) -> i32,
        *base,
        *size
    )
    .unwrap_or(0);
    if ok != 0 {
        STATUS_SUCCESS
    } else {
        STATUS_NOT_LOCKED
    }
}

// --- Attributs étendus, quotas, volume, transactions ---------------------------

/// NtQueryEaFile / NtSetEaFile : les fichiers de Winlux n'ont pas
/// d'attributs étendus, comme un volume FAT.
pub unsafe extern "win64" fn nt_ea_not_supported(h: usize, iosb: *mut u8) -> i32 {
    let _ = h;
    set_iosb(iosb, STATUS_EAS_NOT_SUPPORTED, 0);
    STATUS_EAS_NOT_SUPPORTED
}

/// Quotas de disque et changement des informations d'un volume : non pris
/// en charge par les volumes de Winlux.
pub unsafe extern "win64" fn nt_volume_not_supported(_h: usize, iosb: *mut u8) -> i32 {
    set_iosb(iosb, STATUS_NOT_SUPPORTED, 0);
    STATUS_NOT_SUPPORTED
}

/// NtCreateTransaction : pas de transactions de fichiers (TxF) dans Winlux.
pub extern "win64" fn nt_create_transaction() -> i32 {
    STATUS_NOT_SUPPORTED
}

/// NtCommitTransaction / NtRollbackTransaction : aucune transaction ne
/// peut exister.
pub extern "win64" fn nt_end_transaction(_h: usize, _wait: u8) -> i32 {
    STATUS_INVALID_HANDLE
}

thread_local! {
    static TRANSACTION: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// RtlGetCurrentTransaction : transaction du fil (aucune par défaut).
pub extern "win64" fn rtl_get_current_transaction() -> usize {
    TRANSACTION.with(|t| t.get())
}

/// RtlSetCurrentTransaction(TransactionHandle) : LOGICAL vrai.
pub extern "win64" fn rtl_set_current_transaction(h: usize) -> u32 {
    TRANSACTION.with(|t| t.set(h));
    1
}

// --- Tâches (job objects) ---------------------------------------------------

/// NtCreateJobObject(JobHandle, DesiredAccess, ObjectAttributes).
pub unsafe extern "win64" fn nt_create_job_object(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let name = match object_name(attrs) {
        Ok(n) => n,
        Err(s) => return s,
    };
    crate::process::set_last_error(0);
    let h = call!(
        "kernel32",
        "CreateJobObjectW",
        fn(usize, *const u16) -> usize,
        0,
        name_ptr(&name)
    )
    .unwrap_or(0);
    created(handle, h, attrs, name.is_some())
}

/// NtOpenJobObject(JobHandle, DesiredAccess, ObjectAttributes).
pub unsafe extern "win64" fn nt_open_job_object(
    handle: *mut usize,
    access: u32,
    attrs: *const u8,
) -> i32 {
    open_named(handle, access, attrs, "OpenJobObjectW")
}

pub unsafe extern "win64" fn nt_assign_process_to_job_object(job: usize, process: usize) -> i32 {
    let ok = call!(
        "kernel32",
        "AssignProcessToJobObject",
        fn(usize, usize) -> i32,
        job,
        process
    )
    .unwrap_or(0);
    status(ok != 0)
}

pub unsafe extern "win64" fn nt_query_information_job_object(
    job: usize,
    class: u32,
    info: *mut c_void,
    len: u32,
    ret: *mut u32,
) -> i32 {
    let ok = call!(
        "kernel32",
        "QueryInformationJobObject",
        fn(usize, u32, *mut c_void, u32, *mut u32) -> i32,
        job,
        class,
        info,
        len,
        ret
    )
    .unwrap_or(0);
    status(ok != 0)
}

pub unsafe extern "win64" fn nt_set_information_job_object(
    job: usize,
    class: u32,
    info: *mut c_void,
    len: u32,
) -> i32 {
    let ok = call!(
        "kernel32",
        "SetInformationJobObject",
        fn(usize, u32, *mut c_void, u32) -> i32,
        job,
        class,
        info,
        len
    )
    .unwrap_or(0);
    status(ok != 0)
}

// --- Jeton et contrôle d'accès ------------------------------------------------

/// NtAccessCheck(SecurityDescriptor, ClientToken, DesiredAccess,
/// GenericMapping, PrivilegeSet, PrivilegeSetLength, GrantedAccess,
/// AccessStatus) : AccessCheck de Winlux, résultat en NTSTATUS.
pub unsafe extern "win64" fn nt_access_check(
    sd: *const u8,
    token: usize,
    desired: u32,
    mapping: *const c_void,
    privileges: *mut c_void,
    privileges_len: *mut u32,
    granted: *mut u32,
    access_status: *mut i32,
) -> i32 {
    if granted.is_null() || access_status.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let mut ok = 0i32;
    let done = call!(
        "advapi32",
        "AccessCheck",
        fn(*const u8, usize, u32, *const c_void, *mut c_void, *mut u32, *mut u32, *mut i32) -> i32,
        sd,
        token,
        desired,
        mapping,
        privileges,
        privileges_len,
        granted,
        &mut ok
    )
    .unwrap_or(0);
    if done == 0 {
        return status_from_last_error();
    }
    *access_status = if ok != 0 {
        STATUS_SUCCESS
    } else {
        STATUS_ACCESS_DENIED
    };
    STATUS_SUCCESS
}

/// NtPrivilegeCheck(ClientToken, RequiredPrivileges, Result) : Winlux ne
/// restreint aucun privilège (voir NtAdjustPrivilegesToken).
pub unsafe extern "win64" fn nt_privilege_check(
    _token: usize,
    _privileges: *mut c_void,
    result: *mut u8,
) -> i32 {
    if result.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    *result = 1;
    STATUS_SUCCESS
}

/// NtDuplicateToken(ExistingTokenHandle, DesiredAccess, ObjectAttributes,
/// EffectiveOnly, TokenType, NewTokenHandle) : le niveau d'emprunt
/// d'identité vient de SecurityQualityOfService (+0x28), sinon
/// SecurityImpersonation.
pub unsafe extern "win64" fn nt_duplicate_token(
    existing: usize,
    access: u32,
    attrs: *const u8,
    _effective_only: u8,
    kind: u32,
    out: *mut usize,
) -> i32 {
    if out.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let mut level = 2u32;
    if !attrs.is_null() {
        let qos = std::ptr::read_unaligned(attrs.add(0x28) as *const *const u32);
        if !qos.is_null() {
            level = std::ptr::read_unaligned(qos.add(1));
        }
    }
    let ok = call!(
        "advapi32",
        "DuplicateTokenEx",
        fn(usize, u32, usize, u32, u32, *mut usize) -> i32,
        existing,
        access,
        0,
        level,
        kind,
        out
    )
    .unwrap_or(0);
    status(ok != 0)
}

// --- Registre ------------------------------------------------------------------

const HKEY_CURRENT_USER: usize = 0x8000_0001;
const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
const HKEY_USERS: usize = 0x8000_0003;
const RTL_REGISTRY_HANDLE: u32 = 0x4000_0000;
const RTL_REGISTRY_OPTIONAL: u32 = 0x8000_0000;
const KEY_READ: u32 = 0x2_0019;

/// Clé racine et chemin Win32 d'un chemin du registre natif
/// (`\Registry\Machine\…`, `\Registry\User\…`).
fn native_key(path: &str) -> Option<(usize, String)> {
    let lower = path.to_ascii_lowercase();
    for (prefix, root) in [
        ("\\registry\\machine", HKEY_LOCAL_MACHINE),
        ("\\registry\\user", HKEY_USERS),
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.is_empty() || rest.starts_with('\\') {
                let rest = &path[prefix.len()..];
                return Some((root, rest.trim_start_matches('\\').to_string()));
            }
        }
    }
    None
}

/// Clé désignée par RelativeTo et Path (Learn, RtlQueryRegistryValues).
unsafe fn open_relative(relative: u32, path: *const u16) -> Result<(usize, bool), i32> {
    if relative & RTL_REGISTRY_HANDLE != 0 {
        return Ok((path as usize, false));
    }
    let text = if path.is_null() {
        String::new()
    } else {
        let mut n = 0;
        while *path.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(path, n))
    };
    let join = |base: &str| {
        if text.is_empty() {
            base.to_string()
        } else {
            format!("{base}\\{text}")
        }
    };
    let (root, sub) = match relative & 0xFFFF {
        0 => native_key(&text).ok_or(STATUS_OBJECT_PATH_NOT_FOUND)?,
        1 => (
            HKEY_LOCAL_MACHINE,
            join("System\\CurrentControlSet\\Services"),
        ),
        2 => (
            HKEY_LOCAL_MACHINE,
            join("System\\CurrentControlSet\\Control"),
        ),
        3 => (
            HKEY_LOCAL_MACHINE,
            join("Software\\Microsoft\\Windows NT\\CurrentVersion"),
        ),
        4 => (HKEY_LOCAL_MACHINE, join("Hardware\\DeviceMap")),
        5 => (HKEY_CURRENT_USER, text.clone()),
        _ => return Err(STATUS_INVALID_PARAMETER),
    };
    let wide: Vec<u16> = sub.encode_utf16().chain(Some(0)).collect();
    let mut key = 0usize;
    let r = call!(
        "advapi32",
        "RegOpenKeyExW",
        fn(usize, *const u16, u32, u32, *mut usize) -> u32,
        root,
        wide.as_ptr(),
        0,
        KEY_READ,
        &mut key
    )
    .unwrap_or(2);
    if r != 0 {
        return Err(STATUS_OBJECT_NAME_NOT_FOUND);
    }
    Ok((key, true))
}

unsafe fn close_key(key: usize) {
    let _ = call!("advapi32", "RegCloseKey", fn(usize) -> u32, key);
}

/// RtlCheckRegistryKey(RelativeTo, Path).
pub unsafe extern "win64" fn rtl_check_registry_key(relative: u32, path: *const u16) -> i32 {
    match open_relative(relative, path) {
        Ok((key, owned)) => {
            if owned {
                close_key(key);
            }
            STATUS_SUCCESS
        }
        Err(s) => s,
    }
}

const RTL_QUERY_REGISTRY_SUBKEY: u32 = 0x01;
const RTL_QUERY_REGISTRY_TOPKEY: u32 = 0x02;
const RTL_QUERY_REGISTRY_REQUIRED: u32 = 0x04;
const RTL_QUERY_REGISTRY_NOVALUE: u32 = 0x08;
const RTL_QUERY_REGISTRY_DIRECT: u32 = 0x20;
const REG_NONE: u32 = 0;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;
const REG_MULTI_SZ: u32 = 7;

type QueryRoutine = unsafe extern "win64" fn(*const u16, u32, *const u8, u32, usize, usize) -> i32;

/// Une valeur lue : (type, octets).
unsafe fn read_value(key: usize, name: *const u16) -> Option<(u32, Vec<u8>)> {
    let (mut kind, mut len) = (0u32, 0u32);
    let r = call!(
        "advapi32",
        "RegQueryValueExW",
        fn(usize, *const u16, usize, *mut u32, *mut u8, *mut u32) -> u32,
        key,
        name,
        0,
        &mut kind,
        std::ptr::null_mut(),
        &mut len
    )?;
    if r != 0 {
        return None;
    }
    let mut data = vec![0u8; len as usize];
    let r = call!(
        "advapi32",
        "RegQueryValueExW",
        fn(usize, *const u16, usize, *mut u32, *mut u8, *mut u32) -> u32,
        key,
        name,
        0,
        &mut kind,
        data.as_mut_ptr(),
        &mut len
    )?;
    if r != 0 {
        return None;
    }
    data.truncate(len as usize);
    Some((kind, data))
}

/// Écrit une valeur dans EntryContext (RTL_QUERY_REGISTRY_DIRECT) : ULONG
/// pour REG_DWORD, UNICODE_STRING pour les chaînes (tampon alloué s'il est
/// nul), tampon de -N octets (premier LONG négatif) pour le reste.
unsafe fn store_direct(ctx: *mut u8, kind: u32, data: &[u8]) -> i32 {
    if ctx.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    match kind {
        REG_DWORD if data.len() >= 4 => {
            std::ptr::copy_nonoverlapping(data.as_ptr(), ctx, 4);
            STATUS_SUCCESS
        }
        REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ => {
            let mut bytes = data.len() & !1;
            // Longueur sans le zéro final.
            if bytes >= 2 && data[bytes - 2] == 0 && data[bytes - 1] == 0 {
                bytes -= 2;
            }
            let mut buf = us_buf(ctx);
            if buf.is_null() {
                buf = crate::dlls::kernel32::heap_alloc(0, 0, bytes + 2) as *mut u16;
                if buf.is_null() {
                    return STATUS_NO_MEMORY;
                }
                us_set(ctx, 0, bytes + 2, buf);
            } else if us_max(ctx) < bytes {
                return STATUS_BUFFER_TOO_SMALL;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), buf as *mut u8, bytes);
            if us_max(ctx) >= bytes + 2 {
                *buf.add(bytes / 2) = 0;
            }
            std::ptr::write_unaligned(ctx as *mut u16, bytes as u16);
            STATUS_SUCCESS
        }
        _ => {
            let size = std::ptr::read_unaligned(ctx as *const i32);
            if size >= 0 || ((-size) as usize) < data.len() {
                return STATUS_BUFFER_TOO_SMALL;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), ctx, data.len());
            STATUS_SUCCESS
        }
    }
}

/// Noms des valeurs d'une clé.
unsafe fn value_names(key: usize) -> Vec<Vec<u16>> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut name = [0u16; 16384];
        let mut len = name.len() as u32;
        let r = call!(
            "advapi32",
            "RegEnumValueW",
            fn(usize, u32, *mut u16, *mut u32, usize, usize, usize, usize) -> u32,
            key,
            i,
            name.as_mut_ptr(),
            &mut len,
            0,
            0,
            0,
            0
        )
        .unwrap_or(259);
        if r != 0 {
            break;
        }
        out.push(
            name[..len as usize]
                .iter()
                .copied()
                .chain(Some(0))
                .collect(),
        );
    }
    out
}

/// RtlQueryRegistryValues(RelativeTo, Path, QueryTable, Context,
/// Environment) (Learn, wdm.h). Prend en charge SUBKEY, TOPKEY, REQUIRED,
/// NOVALUE, DIRECT, la routine de rappel (une valeur nommée, ou toutes les
/// valeurs de la clé quand Name est nul) et les valeurs par défaut.
pub unsafe extern "win64" fn rtl_query_registry_values(
    relative: u32,
    path: *const u16,
    table: *const u8,
    context: usize,
    _environment: usize,
) -> i32 {
    if table.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let (base, owned) = match open_relative(relative, path) {
        Ok(k) => k,
        Err(s) => {
            return if relative & RTL_REGISTRY_OPTIONAL != 0 {
                STATUS_SUCCESS
            } else {
                s
            };
        }
    };
    let mut key = base;
    let mut sub_owned = false;
    let mut result = STATUS_SUCCESS;
    let mut entry = table;
    loop {
        let routine = std::ptr::read_unaligned(entry as *const usize);
        let flags = std::ptr::read_unaligned(entry.add(8) as *const u32);
        let name = std::ptr::read_unaligned(entry.add(16) as *const *const u16);
        let ectx = std::ptr::read_unaligned(entry.add(24) as *const usize);
        let def_type = std::ptr::read_unaligned(entry.add(32) as *const u32);
        let def_data = std::ptr::read_unaligned(entry.add(40) as *const *const u8);
        let def_len = std::ptr::read_unaligned(entry.add(48) as *const u32);
        entry = entry.add(56);
        if routine == 0 && name.is_null() {
            break;
        }
        if flags & (RTL_QUERY_REGISTRY_TOPKEY | RTL_QUERY_REGISTRY_SUBKEY) != 0 {
            if sub_owned {
                close_key(key);
                sub_owned = false;
            }
            key = base;
        }
        if flags & RTL_QUERY_REGISTRY_SUBKEY != 0 && !name.is_null() {
            let mut k = 0usize;
            let r = call!(
                "advapi32",
                "RegOpenKeyExW",
                fn(usize, *const u16, u32, u32, *mut usize) -> u32,
                base,
                name,
                0,
                KEY_READ,
                &mut k
            )
            .unwrap_or(2);
            if r != 0 {
                if flags & RTL_QUERY_REGISTRY_REQUIRED != 0 {
                    result = STATUS_OBJECT_NAME_NOT_FOUND;
                    break;
                }
                continue;
            }
            key = k;
            sub_owned = true;
            if routine == 0 {
                continue;
            }
        }
        let call_routine = |vname: *const u16, kind: u32, data: &[u8]| -> i32 {
            if routine == 0 {
                return STATUS_SUCCESS;
            }
            let f: QueryRoutine = std::mem::transmute(routine);
            f(vname, kind, data.as_ptr(), data.len() as u32, context, ectx)
        };
        if flags & RTL_QUERY_REGISTRY_NOVALUE != 0 {
            result = call_routine(name, REG_NONE, &[]);
        } else if name.is_null() || flags & RTL_QUERY_REGISTRY_SUBKEY != 0 {
            for n in value_names(key) {
                if let Some((kind, data)) = read_value(key, n.as_ptr()) {
                    result = call_routine(n.as_ptr(), kind, &data);
                    if result < 0 {
                        break;
                    }
                }
            }
        } else {
            let value = read_value(key, name).or_else(|| {
                if def_type == REG_NONE {
                    return None;
                }
                let len = if def_len == 0 && def_type == REG_SZ && !def_data.is_null() {
                    let mut n = 0;
                    while *(def_data as *const u16).add(n) != 0 {
                        n += 1;
                    }
                    2 * n + 2
                } else {
                    def_len as usize
                };
                let data = if def_data.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(def_data, len).to_vec()
                };
                Some((def_type, data))
            });
            match value {
                Some((kind, data)) => {
                    result = if flags & RTL_QUERY_REGISTRY_DIRECT != 0 {
                        store_direct(ectx as *mut u8, kind, &data)
                    } else {
                        call_routine(name, kind, &data)
                    };
                }
                None if flags & RTL_QUERY_REGISTRY_REQUIRED != 0 => {
                    result = STATUS_OBJECT_NAME_NOT_FOUND;
                }
                None => {}
            }
        }
        if result < 0 {
            break;
        }
    }
    if sub_owned {
        close_key(key);
    }
    if owned {
        close_key(base);
    }
    result
}

// --- Informations de débogage d'un processus ------------------------------------

/// RtlCreateQueryDebugBuffer(MaximumCommit, UseEventPair) : tampon nul de
/// la taille demandée (64 Kio par défaut), libéré par
/// RtlDestroyQueryDebugBuffer.
pub unsafe extern "win64" fn rtl_create_query_debug_buffer(
    size: u32,
    _event_pair: u8,
) -> *mut c_void {
    let n = if size == 0 { 0x1_0000 } else { size as usize };
    crate::dlls::kernel32::heap_alloc(0, 8, n) // HEAP_ZERO_MEMORY
}

/// RtlQueryProcessDebugInformation : Winlux ne fournit pas la liste des
/// tas et des modules d'un processus par cette voie.
pub extern "win64" fn rtl_query_process_debug_information(
    _pid: usize,
    _flags: u32,
    _buffer: usize,
) -> i32 {
    STATUS_NOT_IMPLEMENTED
}

pub unsafe extern "win64" fn rtl_destroy_query_debug_buffer(buffer: *mut c_void) -> i32 {
    if !buffer.is_null() {
        crate::dlls::kernel32::heap_free(0, 0, buffer);
    }
    STATUS_SUCCESS
}

// --- Répertoires d'objets -------------------------------------------------------

/// NtQueryDirectoryObject : les répertoires d'objets de Winlux ne
/// s'énumèrent pas ; l'énumération s'arrête aussitôt.
pub unsafe extern "win64" fn nt_query_directory_object(
    h: usize,
    _buffer: *mut c_void,
    _len: u32,
    _single: u8,
    _restart: u8,
    _context: *mut u32,
    ret: *mut u32,
) -> i32 {
    if !crate::dlls::object_directory::is_directory(h) {
        return STATUS_INVALID_HANDLE;
    }
    if !ret.is_null() {
        *ret = 0;
    }
    STATUS_NO_MORE_ENTRIES
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "RtlGetCurrentDirectory_U" => fn rtl_get_current_directory_u,
        "RtlSetCurrentDirectory_U" => fn rtl_set_current_directory_u,
        "NtQuerySystemTime" => fn nt_query_system_time,
        "NtQueryTimerResolution" => fn nt_query_timer_resolution,
        "RtlAppendUnicodeToString" => fn rtl_append_unicode_to_string,
        "RtlPrefixUnicodeString" => fn rtl_prefix_unicode_string,
        "RtlUpcaseUnicodeString" => fn rtl_upcase_unicode_string,
        "RtlDowncaseUnicodeString" => fn rtl_downcase_unicode_string,
        "RtlSetControlSecurityDescriptor" => fn rtl_set_control_security_descriptor,
        "NtCreateSemaphore" => fn nt_create_semaphore,
        "NtOpenSemaphore" => fn nt_open_semaphore,
        "NtQuerySemaphore" => fn nt_query_semaphore,
        "NtQueryEvent" => fn nt_query_event,
        "NtCreateTimer" => fn nt_create_timer,
        "NtSetTimer" => fn nt_set_timer,
        "NtCancelTimer" => fn nt_cancel_timer,
        "NtQueryTimer" => fn nt_query_timer,
        "NtLockFile" => fn nt_lock_file,
        "NtUnlockFile" => fn nt_unlock_file,
        "NtLockVirtualMemory" => fn nt_lock_virtual_memory,
        "NtUnlockVirtualMemory" => fn nt_unlock_virtual_memory,
        "NtQueryEaFile" => fn nt_ea_not_supported,
        "NtSetEaFile" => fn nt_ea_not_supported,
        "NtQueryQuotaInformationFile" => fn nt_volume_not_supported,
        "NtSetQuotaInformationFile" => fn nt_volume_not_supported,
        "NtSetVolumeInformationFile" => fn nt_volume_not_supported,
        "NtCreateTransaction" => fn nt_create_transaction,
        "NtCommitTransaction" => fn nt_end_transaction,
        "NtRollbackTransaction" => fn nt_end_transaction,
        "RtlGetCurrentTransaction" => fn rtl_get_current_transaction,
        "RtlSetCurrentTransaction" => fn rtl_set_current_transaction,
        "NtCreateJobObject" => fn nt_create_job_object,
        "NtOpenJobObject" => fn nt_open_job_object,
        "NtAssignProcessToJobObject" => fn nt_assign_process_to_job_object,
        "NtQueryInformationJobObject" => fn nt_query_information_job_object,
        "NtSetInformationJobObject" => fn nt_set_information_job_object,
        "NtAccessCheck" => fn nt_access_check,
        "NtPrivilegeCheck" => fn nt_privilege_check,
        "NtDuplicateToken" => fn nt_duplicate_token,
        "RtlCheckRegistryKey" => fn rtl_check_registry_key,
        "RtlQueryRegistryValues" => fn rtl_query_registry_values,
        "RtlCreateQueryDebugBuffer" => fn rtl_create_query_debug_buffer,
        "RtlQueryProcessDebugInformation" => fn rtl_query_process_debug_information,
        "RtlDestroyQueryDebugBuffer" => fn rtl_destroy_query_debug_buffer,
        "NtQueryDirectoryObject" => fn nt_query_directory_object,
        "NtCreateSymbolicLinkObject" => fn crate::dlls::object_directory::nt_create_symbolic_link_object,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn us(text: &mut Vec<u16>) -> [u8; 16] {
        let mut s = [0u8; 16];
        unsafe {
            us_set(
                s.as_mut_ptr(),
                text.len() * 2,
                text.len() * 2,
                text.as_mut_ptr(),
            )
        };
        s
    }

    /// Répertoire courant lu en octets, taille nécessaire quand le tampon
    /// manque, puis changé et relu.
    #[test]
    fn repertoire_courant_natif() {
        unsafe {
            let mut buf = [0u16; 512];
            let n = rtl_get_current_directory_u(1024, buf.as_mut_ptr());
            assert!(n > 0 && n % 2 == 0);
            let here = String::from_utf16_lossy(&buf[..n as usize / 2]);
            assert_eq!(rtl_get_current_directory_u(2, buf.as_mut_ptr()), n + 2);
            let mut same: Vec<u16> = here.encode_utf16().collect();
            let s = us(&mut same);
            assert_eq!(rtl_set_current_directory_u(s.as_ptr()), STATUS_SUCCESS);
            let mut nowhere: Vec<u16> = "C:\\pas\\de\\dossier\\ici".encode_utf16().collect();
            let s = us(&mut nowhere);
            assert_ne!(rtl_set_current_directory_u(s.as_ptr()), STATUS_SUCCESS);
        }
    }

    #[test]
    fn chaines_unicode() {
        unsafe {
            let mut store = [0u16; 8];
            let mut d = [0u8; 16];
            us_set(d.as_mut_ptr(), 0, 16, store.as_mut_ptr());
            let ab: Vec<u16> = "ab\0".encode_utf16().collect();
            assert_eq!(
                rtl_append_unicode_to_string(d.as_mut_ptr(), ab.as_ptr()),
                STATUS_SUCCESS
            );
            assert_eq!(
                rtl_append_unicode_to_string(d.as_mut_ptr(), ab.as_ptr()),
                STATUS_SUCCESS
            );
            assert_eq!(
                us_units(d.as_ptr()),
                "abab".encode_utf16().collect::<Vec<_>>()
            );
            let long: Vec<u16> = "cdefg\0".encode_utf16().collect();
            assert_eq!(
                rtl_append_unicode_to_string(d.as_mut_ptr(), long.as_ptr()),
                STATUS_BUFFER_TOO_SMALL
            );

            let mut pre: Vec<u16> = "\\??\\c:".encode_utf16().collect();
            let mut full: Vec<u16> = "\\??\\C:\\Windows".encode_utf16().collect();
            let (p, f) = (us(&mut pre), us(&mut full));
            assert_eq!(rtl_prefix_unicode_string(p.as_ptr(), f.as_ptr(), 1), 1);
            assert_eq!(rtl_prefix_unicode_string(p.as_ptr(), f.as_ptr(), 0), 0);
            assert_eq!(rtl_prefix_unicode_string(f.as_ptr(), p.as_ptr(), 1), 0);

            let mut up = [0u8; 16];
            assert_eq!(
                rtl_upcase_unicode_string(up.as_mut_ptr(), f.as_ptr(), 1),
                STATUS_SUCCESS
            );
            assert_eq!(
                String::from_utf16_lossy(&us_units(up.as_ptr())),
                "\\??\\C:\\WINDOWS"
            );
            crate::dlls::ntdll::rtl_free_unicode_string(up.as_mut_ptr());
            let mut small = [0u16; 2];
            let mut down = [0u8; 16];
            us_set(down.as_mut_ptr(), 0, 4, small.as_mut_ptr());
            assert_eq!(
                rtl_downcase_unicode_string(down.as_mut_ptr(), f.as_ptr(), 0),
                STATUS_BUFFER_OVERFLOW
            );
            let mut ok = [0u16; 16];
            us_set(down.as_mut_ptr(), 0, 32, ok.as_mut_ptr());
            assert_eq!(
                rtl_downcase_unicode_string(down.as_mut_ptr(), f.as_ptr(), 0),
                STATUS_SUCCESS
            );
            assert_eq!(
                String::from_utf16_lossy(&us_units(down.as_ptr())),
                "\\??\\c:\\windows"
            );
        }
    }

    /// Sémaphore et événement anonymes interrogés, minuteur armé puis
    /// annulé, heure et résolution.
    #[test]
    fn semaphore_evenement_minuteur() {
        unsafe {
            let mut h = 0usize;
            assert_eq!(
                nt_create_semaphore(&mut h, 0, std::ptr::null(), 2, 5),
                STATUS_SUCCESS
            );
            let mut info = [0i32; 2];
            let mut ret = 0u32;
            assert_eq!(
                nt_query_semaphore(h, 0, info.as_mut_ptr(), 8, &mut ret),
                STATUS_SUCCESS
            );
            assert_eq!((info, ret), ([2, 5], 8));
            assert_eq!(
                nt_query_semaphore(h, 0, info.as_mut_ptr(), 4, &mut ret),
                STATUS_INFO_LENGTH_MISMATCH
            );
            assert_eq!(
                nt_create_semaphore(&mut h, 0, std::ptr::null(), 6, 5),
                STATUS_INVALID_PARAMETER
            );

            let e = crate::dlls::kernel32::create_event_a(0, 1, 1, std::ptr::null());
            assert_eq!(
                nt_query_event(e, 0, info.as_mut_ptr(), 8, &mut ret),
                STATUS_SUCCESS
            );
            assert_eq!(info, [0, 1]);
            assert_eq!(
                nt_query_event(h, 0, info.as_mut_ptr(), 8, &mut ret),
                STATUS_INVALID_HANDLE
            );

            let mut t = 0usize;
            assert_eq!(
                nt_create_timer(&mut t, 0, std::ptr::null(), 0),
                STATUS_SUCCESS
            );
            let due: i64 = -10_000_000;
            let mut prev = 9u8;
            assert_eq!(nt_set_timer(t, &due, 0, 0, 0, 0, &mut prev), STATUS_SUCCESS);
            assert_eq!(prev, 0);
            assert_eq!(nt_cancel_timer(t, std::ptr::null_mut()), STATUS_SUCCESS);

            let mut now = 0u64;
            assert_eq!(nt_query_system_time(&mut now), STATUS_SUCCESS);
            assert!(now > 130_000_000_000_000_000);
            let (mut a, mut b, mut c) = (0, 0, 0);
            assert_eq!(
                nt_query_timer_resolution(&mut a, &mut b, &mut c),
                STATUS_SUCCESS
            );
            assert!(b <= c && c <= a);
        }
    }

    /// Lien symbolique d'objet créé puis retrouvé par son nom.
    #[test]
    fn lien_symbolique_cree() {
        unsafe {
            let mut name: Vec<u16> = "\\EssaiLienMsys".encode_utf16().collect();
            let mut target: Vec<u16> = "\\??\\C:\\cible".encode_utf16().collect();
            let n = us(&mut name);
            let t = us(&mut target);
            let mut attrs = [0u8; 48];
            std::ptr::write_unaligned(attrs.as_mut_ptr().add(0x10) as *mut *const u8, n.as_ptr());
            let mut h = 0usize;
            assert_eq!(
                crate::dlls::object_directory::nt_create_symbolic_link_object(
                    &mut h,
                    0,
                    attrs.as_ptr(),
                    t.as_ptr()
                ),
                STATUS_SUCCESS
            );
            assert_eq!(
                crate::dlls::object_directory::nt_create_symbolic_link_object(
                    &mut h,
                    0,
                    attrs.as_ptr(),
                    t.as_ptr()
                ),
                STATUS_OBJECT_NAME_COLLISION
            );
            let mut h2 = 0usize;
            assert_eq!(
                crate::dlls::object_directory::nt_open_symbolic_link_object(
                    &mut h2,
                    0,
                    attrs.as_ptr()
                ),
                STATUS_SUCCESS
            );
            let mut out = [0u16; 32];
            let mut o = [0u8; 16];
            us_set(o.as_mut_ptr(), 0, 64, out.as_mut_ptr());
            assert_eq!(
                crate::dlls::object_directory::nt_query_symbolic_link_object(
                    h2,
                    o.as_mut_ptr(),
                    std::ptr::null_mut()
                ),
                STATUS_SUCCESS
            );
            assert_eq!(
                String::from_utf16_lossy(&us_units(o.as_ptr())),
                "\\??\\C:\\cible"
            );
        }
    }

    #[test]
    fn transactions_et_debogage() {
        assert_eq!(rtl_get_current_transaction(), 0);
        assert_eq!(rtl_set_current_transaction(0x44), 1);
        assert_eq!(rtl_get_current_transaction(), 0x44);
        rtl_set_current_transaction(0);
        assert_eq!(nt_create_transaction(), STATUS_NOT_SUPPORTED);
        unsafe {
            let b = rtl_create_query_debug_buffer(0, 0);
            assert!(!b.is_null());
            assert_eq!(*(b as *const u64), 0);
            assert_eq!(rtl_destroy_query_debug_buffer(b), STATUS_SUCCESS);
        }
    }
}
