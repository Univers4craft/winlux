//! Compléments de kernel32 : console, pages de code, environnement en bloc,
//! répertoires système, exceptions non gérées, chaînes `lstr*` et
//! diagnostics. Ce sont les appels qu'émettent le code de démarrage de
//! MinGW-w64 et les programmes console courants.

use std::ffi::c_void;
use std::io::Write;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

const STD_OUTPUT: usize = (-11isize) as usize;
const STD_ERROR: usize = (-12isize) as usize;
const STD_INPUT: usize = (-10isize) as usize;

static ERROR_MODE: AtomicU32 = AtomicU32::new(0);
thread_local! { static THREAD_ERROR_MODE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) }; }
pub extern "win64" fn get_error_mode() -> u32 {
    ERROR_MODE.load(Ordering::SeqCst)
}
pub extern "win64" fn set_error_mode(mode: u32) -> u32 {
    // SEM_NOALIGNMENTFAULTEXCEPT is sticky for the lifetime of the process.
    ERROR_MODE
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |previous| {
            Some(mode | (previous & 4))
        })
        .unwrap()
}
pub extern "win64" fn get_thread_error_mode() -> u32 {
    // Sans fermeture, comme dans gui.rs (#1408).
    THREAD_ERROR_MODE.with(|value| match value.get() {
        Some(mode) => mode,
        None => get_error_mode(),
    })
}
pub unsafe extern "win64" fn set_thread_error_mode(mode: u32, previous: *mut u32) -> i32 {
    if mode & !(1 | 2 | 0x8000) != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if !previous.is_null() {
        *previous = get_thread_error_mode();
    }
    THREAD_ERROR_MODE.with(|value| value.set(Some(mode)));
    1
}
/// Réglages de rapport d'erreurs du processus (#2202) : WerSetFlags les
/// mémorise, WerGetFlags les rend, les deux avec S_OK comme le documente
/// werapi.h. Aucun rapport n'est envoyé, faute de service WER.
static WER_FLAGS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub unsafe extern "win64" fn wer_get_flags(_process: usize, flags: *mut u32) -> i32 {
    if flags.is_null() {
        return 0x80004003u32 as i32;
    }
    *flags = WER_FLAGS.load(std::sync::atomic::Ordering::Relaxed);
    0
}
pub extern "win64" fn wer_set_flags(flags: u32) -> i32 {
    WER_FLAGS.store(flags, std::sync::atomic::Ordering::Relaxed);
    0
}
/// Réglages WerSetFlags du processus, lus au plantage (#3183).
pub fn wer_flags() -> u32 {
    WER_FLAGS.load(std::sync::atomic::Ordering::Relaxed)
}

fn is_console(h: usize) -> bool {
    let h = super::kernel32::canon_std(h);
    h == STD_OUTPUT || h == STD_ERROR || h == STD_INPUT
}

fn write_std(h: usize, bytes: &[u8]) -> bool {
    let h = super::kernel32::canon_std(h);
    if h == STD_ERROR {
        let _ = std::io::stdout().flush();
        std::io::stderr().write_all(bytes).is_ok()
    } else {
        std::io::stdout()
            .write_all(bytes)
            .and_then(|_| std::io::stdout().flush())
            .is_ok()
    }
}

// ---------- Console ----------

pub unsafe extern "win64" fn write_console_a(
    h: usize,
    buf: *const u8,
    n: u32,
    written: *mut u32,
    _reserved: usize,
) -> i32 {
    if !is_console(h) || super::kernel32::canon_std(h) == STD_INPUT {
        crate::process::set_last_error(6);
        return 0;
    }
    if n != 0 && buf.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let bytes = if n == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(buf, n as usize)
    };
    // Les octets sont dans la page de code de la console (OEM de la locale,
    // 850 en Europe de l'Ouest, sauf SetConsoleOutputCP) : on les convertit
    // pour le terminal Linux, qui attend de l'UTF-8.
    let cp = get_console_output_cp();
    let text = if cp == 65001 {
        bytes.to_vec()
    } else {
        crate::intl::codepage::decode(cp, bytes, false)
            .unwrap_or_else(|_| crate::dlls::decode_ansi(bytes))
            .into_bytes()
    };
    if !write_std(h, &text) {
        crate::process::set_last_error(232);
        return 0;
    }
    if !written.is_null() {
        *written = n;
    }
    1
}

static CONSOLE_MODE_IN: AtomicU32 = AtomicU32::new(0x1f7);
static CONSOLE_MODE_OUT: AtomicU32 = AtomicU32::new(0x3);
/// 0 : page OEM de la locale (valeur par défaut de la console Windows).
static CONSOLE_CP: AtomicU32 = AtomicU32::new(0);
static CONSOLE_OUTPUT_CP: AtomicU32 = AtomicU32::new(0);

pub unsafe extern "win64" fn get_console_mode(h: usize, mode: *mut u32) -> i32 {
    let h = super::kernel32::canon_std(h);
    if mode.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let fd = match h {
        STD_INPUT => 0,
        STD_OUTPUT => 1,
        STD_ERROR => 2,
        _ => {
            crate::process::set_last_error(6);
            return 0;
        }
    };
    // Une sortie redirigée vers un fichier n'est pas une console.
    if libc::isatty(fd) != 1 {
        crate::process::set_last_error(6);
        return 0;
    }
    *mode = if h == STD_INPUT {
        CONSOLE_MODE_IN.load(Ordering::Relaxed)
    } else {
        CONSOLE_MODE_OUT.load(Ordering::Relaxed)
    };
    1
}
pub extern "win64" fn set_console_mode(h: usize, mode: u32) -> i32 {
    let h = super::kernel32::canon_std(h);
    match h {
        STD_INPUT => {
            CONSOLE_MODE_IN.store(mode, Ordering::Relaxed);
            super::console_input::apply_input_mode(mode);
        }
        STD_OUTPUT | STD_ERROR => CONSOLE_MODE_OUT.store(mode, Ordering::Relaxed),
        _ => {
            crate::process::set_last_error(6);
            return 0;
        }
    }
    1
}
pub extern "win64" fn get_console_cp() -> u32 {
    match CONSOLE_CP.load(Ordering::Relaxed) {
        0 => crate::intl::codepage::resolve(crate::intl::codepage::CP_OEMCP),
        cp => cp,
    }
}
pub extern "win64" fn get_console_output_cp() -> u32 {
    match CONSOLE_OUTPUT_CP.load(Ordering::Relaxed) {
        0 => crate::intl::codepage::resolve(crate::intl::codepage::CP_OEMCP),
        cp => cp,
    }
}
pub extern "win64" fn set_console_cp(cp: u32) -> i32 {
    if !crate::intl::codepage::is_valid(cp) {
        return 0;
    }
    CONSOLE_CP.store(cp, Ordering::Relaxed);
    1
}
pub extern "win64" fn set_console_output_cp(cp: u32) -> i32 {
    if !crate::intl::codepage::is_valid(cp) {
        return 0;
    }
    CONSOLE_OUTPUT_CP.store(cp, Ordering::Relaxed);
    1
}
pub extern "win64" fn set_console_ctrl_handler(_handler: usize, _add: i32) -> i32 {
    1
}
pub unsafe extern "win64" fn set_console_title_a(_title: *const u8) -> i32 {
    1
}
pub unsafe extern "win64" fn set_console_title_w(_title: *const u16) -> i32 {
    1
}
pub extern "win64" fn get_console_window() -> usize {
    0
}
pub extern "win64" fn alloc_console() -> i32 {
    0
}
pub extern "win64" fn free_console() -> i32 {
    1
}
pub extern "win64" fn attach_console(_pid: u32) -> i32 {
    0
}

/// `CONSOLE_SCREEN_BUFFER_INFO` : taille de la fenêtre du terminal Linux.
pub unsafe extern "win64" fn get_console_screen_buffer_info(h: usize, info: *mut u16) -> i32 {
    let h = super::kernel32::canon_std(h);
    if info.is_null() || !(h == STD_OUTPUT || h == STD_ERROR) {
        crate::process::set_last_error(6);
        return 0;
    }
    let fd = if h == STD_ERROR { 2 } else { 1 };
    let mut ws: libc::winsize = std::mem::zeroed();
    if libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) != 0 {
        crate::process::set_last_error(6);
        return 0;
    }
    let (cols, rows) = (ws.ws_col.max(1), ws.ws_row.max(1));
    let fields: [u16; 11] = [cols, rows, 0, 0, 0x7, 0, 0, cols - 1, rows - 1, cols, rows];
    std::ptr::copy_nonoverlapping(fields.as_ptr(), info, fields.len());
    1
}
pub extern "win64" fn set_console_text_attribute(h: usize, _attr: u16) -> i32 {
    is_console(h) as i32
}

// ---------- Pages de code ----------

// GetACP, GetOEMCP, IsValidCodePage, GetCPInfo : voir crate::intl::api.
pub extern "win64" fn is_dbcs_lead_byte(b: u8) -> i32 {
    is_dbcs_lead_byte_ex(0, b)
}
pub extern "win64" fn is_dbcs_lead_byte_ex(cp: u32, b: u8) -> i32 {
    crate::intl::dbcs::is_lead_byte(crate::intl::codepage::resolve(cp), b) as i32
}
// ---------- Environnement en un bloc ----------

pub(crate) fn environment_block() -> Vec<String> {
    let mut vars: Vec<String> = std::env::vars_os()
        .map(|(k, v)| format!("{}={}", k.to_string_lossy(), v.to_string_lossy()))
        .collect();
    vars.sort_by_key(|s| s.to_ascii_uppercase());
    vars
}
pub extern "win64" fn get_environment_strings_w() -> *mut u16 {
    let mut w: Vec<u16> = Vec::new();
    for s in environment_block() {
        w.extend(s.encode_utf16());
        w.push(0);
    }
    w.push(0);
    if w.len() == 1 {
        w.push(0);
    }
    Box::leak(w.into_boxed_slice()).as_mut_ptr()
}
pub extern "win64" fn get_environment_strings_a() -> *mut u8 {
    let mut b: Vec<u8> = Vec::new();
    for s in environment_block() {
        b.extend(crate::dlls::encode_ansi(&s));
        b.push(0);
    }
    b.push(0);
    if b.len() == 1 {
        b.push(0);
    }
    Box::leak(b.into_boxed_slice()).as_mut_ptr()
}
pub unsafe extern "win64" fn free_environment_strings_w(p: *mut u16) -> i32 {
    if p.is_null() {
        return 0;
    }
    let mut n = 0;
    while *p.add(n) != 0 || *p.add(n + 1) != 0 {
        n += 1;
    }
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n + 2)));
    1
}
pub unsafe extern "win64" fn free_environment_strings_a(p: *mut u8) -> i32 {
    if p.is_null() {
        return 0;
    }
    let mut n = 0;
    while *p.add(n) != 0 || *p.add(n + 1) != 0 {
        n += 1;
    }
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n + 2)));
    1
}

// ---------- Répertoires système ----------

pub unsafe extern "win64" fn get_system_directory_a(buf: *mut u8, size: u32) -> u32 {
    crate::dlls::put_a("C:\\Windows\\System32", buf, size)
}
pub unsafe extern "win64" fn get_system_directory_w(buf: *mut u16, size: u32) -> u32 {
    crate::dlls::put_w("C:\\Windows\\System32", buf, size)
}
pub unsafe extern "win64" fn get_windows_directory_a(buf: *mut u8, size: u32) -> u32 {
    crate::dlls::put_a("C:\\Windows", buf, size)
}
pub unsafe extern "win64" fn get_windows_directory_w(buf: *mut u16, size: u32) -> u32 {
    crate::dlls::put_w("C:\\Windows", buf, size)
}

// ---------- Exceptions non gérées et diagnostics ----------

static UNHANDLED_FILTER: AtomicUsize = AtomicUsize::new(0);

/// Mémorise le filtre de dernier recours et renvoie le précédent.
pub extern "win64" fn set_unhandled_exception_filter(filter: usize) -> usize {
    UNHANDLED_FILTER.swap(filter, Ordering::AcqRel)
}
pub extern "win64" fn unhandled_exception_filter(_info: usize) -> i32 {
    1
} // EXCEPTION_EXECUTE_HANDLER

pub fn current_unhandled_filter() -> usize {
    UNHANDLED_FILTER.load(Ordering::Acquire)
}

/// Exception que ni les gestionnaires du programme ni son filtre de dernier
/// recours n'ont prise en charge : diagnostic puis arrêt avec son code, comme
/// le ferait Windows.
pub fn report_unhandled(code: u32, flags: u32, args: &[usize]) -> ! {
    crate::wow32::dump_history_at_exit(&format!("exception 0x{code:08X} non gérée"));
    let detail = if args.is_empty() {
        String::new()
    } else {
        format!(
            " (arguments : {})",
            args.iter()
                .map(|v| format!("0x{v:x}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let _ = std::io::stdout().flush();
    // Fil fautif (#2405), même forme que le rapport de faute.
    eprintln!(
        "winlux: fil {} @{:.6}",
        unsafe { libc::syscall(libc::SYS_gettid) },
        crate::dlls::fil_trace::monotonic()
    );
    eprintln!(
        "\nwinlux: exception Windows 0x{code:08X} non gérée par le programme{}{detail}",
        if flags & 1 != 0 {
            ", non continuable"
        } else {
            ""
        }
    );
    if code == 0xE06D_7363 {
        eprintln!("winlux: il s'agit d'une exception C++ MSVC qu'aucun bloc catch n'a rattrapée");
        if let Some(text) = unsafe { cxx_thrown_value(args) } {
            eprintln!("winlux: objet lancé : {text}");
        }
    }
    print_debug_tail();
    // Chargement différé (0xC06D007E/7F) : la DLL ou la fonction manquante
    // n'apparaissait nulle part (#2624).
    if let Some(what) = unsafe { delay_load_failure(code, args, crate::wow32::active()) } {
        eprintln!("winlux: chargement différé impossible : {what}");
        crate::log_error!("seh", "chargement différé impossible : {what}");
        // Toutes les fonctions que le module importe en différé de cette DLL,
        // lues dans son descripteur : un seul passage les fait connaître
        // toutes, au lieu d'un 0xC06D007F par fonction manquante (#2627).
        if let Some(names) = unsafe { delay_import_list(args, crate::wow32::active()) } {
            eprintln!("winlux: imports différés de cette DLL : {names}");
            crate::log_error!("seh", "imports différés de cette DLL : {names}");
        }
    }
    crate::log_error!("seh", "exception 0x{code:08X} non gérée");
    // Entrée [CRASH] dans tous les cas, boîte affichée ou non (#3183).
    let marked = crate::dlls::kernel32::crash_marked();
    crate::crash::record_unhandled_exception(code, detail.trim(), marked);
    // Plantage, pas une sortie voulue : winlux-open le signalera (#2272).
    crate::dlls::kernel32::record_crash();
    offer_crash_box(code);
    crate::dlls::kernel32::flush_and_exit(code as i32)
}

/// Sans lanceur qui l'affiche (processus enfant, lancement direct),
/// Windows montre sa boîte « a cessé de fonctionner » sauf si le programme
/// l'a refusée (SetErrorMode, WerSetFlags) ; un plantage ne disparaît plus
/// sans un mot (#3183). Appelée pour les exceptions logicielles ci-dessus et
/// pour les fautes matérielles par seh_hw, avant leur rapport par crash.rs
/// (#735).
pub fn offer_crash_box(code: u32) {
    let marked = crate::dlls::kernel32::crash_marked();
    let display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if crate::crash::crash_box_wanted(marked, display, get_thread_error_mode(), wer_flags()) {
        crate::crash::show_crash_box(code);
    }
}
/// DLL (et fonction) qu'un programme n'a pas pu charger en différé.
/// L'assistant de chargement différé de MSVC lève 0xC06D007E (module
/// introuvable) ou 0xC06D007F (procédure introuvable) avec pour seul argument
/// l'adresse de sa `DelayLoadInfo` (Microsoft Learn, « Error handling and
/// notification » et « Structure and constant definitions » des DLL à
/// chargement différé ; delayimp.h de mingw-w64). Champs : cb, pidd, ppfn,
/// szDll, dlp { fImportByName, szProcName | dwOrdinal }, hmodCur, pfnCur,
/// dwLastError — soit 36 octets en x86 et 72 en x64.
pub(crate) unsafe fn delay_load_failure(code: u32, args: &[usize], x86: bool) -> Option<String> {
    if !matches!(code, 0xC06D_007E | 0xC06D_007F) || args.is_empty() || args[0] == 0 {
        return None;
    }
    let info = args[0];
    let (ptr, size, dll, by_name, proc_name, last_error) = if x86 {
        (4, 36, 12, 16, 20, 32)
    } else {
        (8, 72, 24, 32, 40, 64)
    };
    let read_u32 = |at: usize| std::ptr::read_unaligned((info + at) as *const u32);
    let read_ptr = |at: usize| {
        if ptr == 4 {
            read_u32(at) as usize
        } else {
            std::ptr::read_unaligned((info + at) as *const usize)
        }
    };
    if read_u32(0) as usize != size {
        return None;
    }
    let text = |at: usize| {
        std::ffi::CStr::from_ptr(at as *const std::ffi::c_char)
            .to_string_lossy()
            .into_owned()
    };
    let name = read_ptr(dll);
    let mut out = if name == 0 {
        "DLL sans nom".to_string()
    } else {
        format!("« {} »", text(name))
    };
    let proc = read_ptr(proc_name);
    if read_u32(by_name) != 0 && proc != 0 {
        out.push_str(&format!(", fonction « {} »", text(proc)));
    } else if read_u32(by_name) == 0 {
        out.push_str(&format!(", ordinal {}", proc & 0xffff));
    }
    out.push_str(&format!(", erreur {}", read_u32(last_error)));
    Some(out)
}
/// Fonctions qu'un module importe en différé d'une DLL, d'après le
/// descripteur (`pidd`) de la `DelayLoadInfo`. Descripteur : grAttrs,
/// rvaDLLName, rvaHmod, rvaIAT, rvaINT, … (« Delay-Load Directory Table » du
/// format PE sur Microsoft Learn ; `ImgDelayDescr` de delayimp.h de
/// mingw-w64). grAttrs & 1 (dlattrRva) : adresses relatives, sinon
/// adresses virtuelles (anciens éditeurs de liens). Chaque entrée de l'INT
/// est un mot de 4 octets (x86) ou 8 (x64) : bit de poids fort = ordinal,
/// sinon RVA d'un IMAGE_IMPORT_BY_NAME (indice sur 2 octets puis le nom).
pub(crate) unsafe fn delay_import_list(args: &[usize], x86: bool) -> Option<String> {
    let info = *args.first()?;
    let pidd_at = if x86 { 4 } else { 8 };
    let pidd = if x86 {
        std::ptr::read_unaligned((info + pidd_at) as *const u32) as usize
    } else {
        std::ptr::read_unaligned((info + pidd_at) as *const usize)
    };
    if pidd == 0 {
        return None;
    }
    // try_lock : le fil fautif peut tenir la liste des modules.
    let (base, size) = {
        let modules = crate::loader::MODULES.try_lock().ok()?;
        let m = modules.iter().find(|m| m.contains(pidd))?;
        (m.base, m.size)
    };
    delay_import_names(base, size, pidd, x86).map(|names| names.join(", "))
}
/// Parmi les fonctions que le module importe en différé de cette DLL,
/// celles que la DLL déjà chargée (`hmodCur` de la `DelayLoadInfo`) ne sert
/// pas : ce que le programme demandera ensuite, connu en une seule passe.
/// x64 seulement (hmodCur à +48) ; rien si la DLL n'a pas été chargée.
pub(crate) unsafe fn delay_imports_missing(args: &[usize], x86: bool) -> Option<Vec<String>> {
    if x86 {
        return None;
    }
    let info = *args.first()?;
    let hmod = std::ptr::read_unaligned((info + 48) as *const usize);
    let pidd = std::ptr::read_unaligned((info + 8) as *const usize);
    if hmod == 0 || pidd == 0 {
        return None;
    }
    let (base, size) = {
        let modules = crate::loader::MODULES.try_lock().ok()?;
        let m = modules.iter().find(|m| m.contains(pidd))?;
        (m.base, m.size)
    };
    let names = delay_import_names(base, size, pidd, false)?;
    let saved = crate::dlls::kernel32::get_last_error();
    let missing = names
        .into_iter()
        .filter(|name| {
            let found = match name.strip_prefix('#') {
                Some(ordinal) => ordinal.parse::<usize>().is_ok_and(|o| {
                    crate::dlls::kernel32::get_proc_address(hmod, o as *const u8) != 0
                }),
                None => {
                    let c = std::ffi::CString::new(name.as_str()).unwrap_or_default();
                    crate::dlls::kernel32::get_proc_address(hmod, c.as_ptr() as *const u8) != 0
                }
            };
            !found
        })
        .collect();
    crate::process::set_last_error(saved);
    Some(missing)
}
/// Noms (ou « #ordinal ») de l'INT d'un descripteur d'import différé situé
/// dans l'image [base, base + size). Toute adresse hors de l'image arrête
/// la lecture.
unsafe fn delay_import_names(
    base: usize,
    size: usize,
    pidd: usize,
    x86: bool,
) -> Option<Vec<String>> {
    let inside = |at: usize, len: usize| {
        at >= base && at.checked_add(len).is_some_and(|end| end <= base + size)
    };
    let rd32 = |at: usize| std::ptr::read_unaligned(at as *const u32);
    if !inside(pidd, 20) {
        return None;
    }
    let rva = rd32(pidd) & 1 != 0;
    let to_addr = |value: usize| if rva { base + value } else { value };
    let int = to_addr(rd32(pidd + 16) as usize);
    let step = if x86 { 4 } else { 8 };
    let mut names = Vec::new();
    let mut at = int;
    while names.len() < 400 && inside(at, step) {
        let thunk = if x86 {
            rd32(at) as u64
        } else {
            std::ptr::read_unaligned(at as *const u64)
        };
        if thunk == 0 {
            return Some(names);
        }
        let ordinal_bit = if x86 { 1u64 << 31 } else { 1u64 << 63 };
        if thunk & ordinal_bit != 0 {
            names.push(format!("#{}", thunk & 0xffff));
        } else {
            let name = to_addr(thunk as usize) + 2;
            if !inside(name, 1) {
                return None;
            }
            let max = base + size - name;
            let bytes = std::slice::from_raw_parts(name as *const u8, max.min(256));
            let end = bytes.iter().position(|&b| b == 0)?;
            names.push(String::from_utf8_lossy(&bytes[..end]).into_owned());
        }
        at += step;
    }
    (!names.is_empty()).then_some(names)
}
/// Type (nom décoré) et valeur d'une exception C++ MSVC x64 : `throw hr;` de
/// 7-Zip ou `throw "message";` deviennent lisibles dans le journal.
/// args = [magie, objet, ThrowInfo, base de l'image].
unsafe fn cxx_thrown_value(args: &[usize]) -> Option<String> {
    if args.len() < 4 || args[0] != 0x1993_0520 || args[2] == 0 || args[3] == 0 {
        return None;
    }
    let (object, info, base) = (args[1], args[2], args[3]);
    let rva = |at: usize| unsafe { std::ptr::read_unaligned(at as *const i32) } as usize;
    let array = base + rva(info + 12);
    if unsafe { std::ptr::read_unaligned(array as *const i32) } < 1 {
        return None;
    }
    let catchable = base + rva(array + 4);
    let name_at = (base + rva(catchable + 4) + 16) as *const std::ffi::c_char;
    let name = unsafe { std::ffi::CStr::from_ptr(name_at) }
        .to_string_lossy()
        .into_owned();
    if object == 0 {
        return Some(name);
    }
    let value = match name.as_str() {
        ".H" | ".J" | ".K" => {
            let v = unsafe { std::ptr::read_unaligned(object as *const u32) };
            format!(" = 0x{v:08X} ({})", v as i32)
        }
        ".PEBD" | ".PEAD" => {
            let text = unsafe { std::ptr::read_unaligned(object as *const usize) };
            if text == 0 {
                String::new()
            } else {
                let c = unsafe { std::ffi::CStr::from_ptr(text as *const std::ffi::c_char) };
                format!(" = {:?}", c.to_string_lossy())
            }
        }
        _ => String::new(),
    };
    Some(format!("{name}{value}"))
}
pub extern "win64" fn is_debugger_present() -> i32 {
    0
}
/// Derniers messages OutputDebugString, rappelés sur stderr quand le
/// programme s'arrête sur abort() ou une exception non gérée : Qt y écrit la
/// raison de son qFatal (VLC), d'autres bibliothèques leur dernière erreur.
static DEBUG_TAIL: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
const DEBUG_TAIL_LEN: usize = 20;

fn debug_string(text: String) {
    let text = text.trim_end().to_string();
    if text.is_empty() {
        return;
    }
    let line = format!("winlux[debug]: {text}");
    if std::env::var_os("WINLUX_TRACE").is_some() {
        eprintln!("{line}");
    } else {
        crate::log_info!("debug", "OutputDebugString : {text}");
    }
    // Journal d'API (WINLUX_APITRACE) : Crashpad y écrit pourquoi il arrête
    // un processus.
    crate::thunks::api_note(&line);
    push_tail(&mut crate::dlls::lock(&DEBUG_TAIL), text);
}

/// Ajoute une ligne à la file des derniers messages, bornée à
/// DEBUG_TAIL_LEN (la plus ancienne part).
fn push_tail(tail: &mut std::collections::VecDeque<String>, text: String) {
    if tail.len() == DEBUG_TAIL_LEN {
        tail.pop_front();
    }
    tail.push_back(text);
}

/// Affiche (une fois) les derniers messages OutputDebugString du programme.
pub fn print_debug_tail() {
    let tail: Vec<String> = crate::dlls::lock(&DEBUG_TAIL).drain(..).collect();
    if tail.is_empty() {
        return;
    }
    eprintln!("winlux: derniers messages de débogage du programme (OutputDebugString) :");
    for line in tail {
        eprintln!("winlux:   {line}");
    }
}

pub unsafe extern "win64" fn output_debug_string_a(s: *const u8) {
    if !s.is_null() {
        debug_string(crate::dlls::cstr(s));
    }
}
pub unsafe extern "win64" fn output_debug_string_w(s: *const u16) {
    if !s.is_null() {
        debug_string(crate::dlls::wstr(s));
    }
}
/// GetFirmwareType : FirmwareTypeUefi (2) quand le noyau a démarré par UEFI
/// (/sys/firmware/efi présent), FirmwareTypeBios (1) sinon (#1999).
pub unsafe extern "win64" fn get_firmware_type(out: *mut u32) -> i32 {
    if out.is_null() {
        crate::dlls::kernel32::set_last_error(87); // ERROR_INVALID_PARAMETER
        return 0;
    }
    *out = firmware_type();
    1
}
fn firmware_type() -> u32 {
    if std::path::Path::new("/sys/firmware/efi").is_dir() {
        2
    } else {
        1
    }
}
/// Fonctionnalités processeur (PF_*) : on répond pour celles qu'impose x86-64
/// et on interroge CPUID pour les autres.
pub extern "win64" fn is_processor_feature_present(feature: u32) -> i32 {
    #[cfg(target_arch = "x86_64")]
    {
        let f = |name: &str| match name {
            "sse3" => std::arch::is_x86_feature_detected!("sse3"),
            "avx" => std::arch::is_x86_feature_detected!("avx"),
            "avx2" => std::arch::is_x86_feature_detected!("avx2"),
            "rdrand" => std::arch::is_x86_feature_detected!("rdrand"),
            "cmpxchg16b" => std::arch::is_x86_feature_detected!("cmpxchg16b"),
            "ssse3" => std::arch::is_x86_feature_detected!("ssse3"),
            "sse4.1" => std::arch::is_x86_feature_detected!("sse4.1"),
            "sse4.2" => std::arch::is_x86_feature_detected!("sse4.2"),
            "avx512f" => std::arch::is_x86_feature_detected!("avx512f"),
            _ => false,
        };
        return match feature {
            3 | 6 | 7 | 8 | 10 | 12 | 13 | 17 | 23 => 1, // MMX, SSE, SSE2, RDTSC, NX, cmpxchg64, fastfail…
            14 => f("cmpxchg16b") as i32,
            28 => f("rdrand") as i32,
            // PF_SSSE3, PF_SSE4_1, PF_SSE4_2 (Photoshop l'exige), PF_AVX512F (#1195).
            36 => f("ssse3") as i32,
            37 => f("sse4.1") as i32,
            38 => f("sse4.2") as i32,
            41 => f("avx512f") as i32,
            39 => f("avx") as i32,
            40 => f("avx2") as i32,
            _ => 0,
        };
    }
    #[allow(unreachable_code)]
    0
}
pub extern "win64" fn switch_to_thread() -> i32 {
    std::thread::yield_now();
    1
}
pub extern "win64" fn exit_thread(code: u32) -> ! {
    // Le handle du thread est signalé et son code enregistré, pour que
    // WaitForSingleObject(hThread) rende la main et que GetExitCodeThread
    // lise `code` ; puis retour au pont de thread (voir kernel32).
    crate::dlls::kernel32::exit_current_thread(code)
}

// ---------- Chaînes « lstr » ----------

pub unsafe extern "win64" fn lstrlen_a(s: *const u8) -> i32 {
    if s.is_null() {
        0
    } else {
        crate::printf::narrow_len(s) as i32
    }
}
pub unsafe extern "win64" fn lstrlen_w(s: *const u16) -> i32 {
    if s.is_null() {
        0
    } else {
        crate::printf::wide_len(s) as i32
    }
}
pub unsafe extern "win64" fn lstrcpy_a(d: *mut u8, s: *const u8) -> *mut u8 {
    if d.is_null() || s.is_null() {
        return std::ptr::null_mut();
    }
    let n = crate::printf::narrow_len(s);
    std::ptr::copy(s, d, n + 1);
    d
}
pub unsafe extern "win64" fn lstrcpy_w(d: *mut u16, s: *const u16) -> *mut u16 {
    if d.is_null() || s.is_null() {
        return std::ptr::null_mut();
    }
    let n = crate::printf::wide_len(s);
    std::ptr::copy(s, d, n + 1);
    d
}
pub unsafe extern "win64" fn lstrcat_a(d: *mut u8, s: *const u8) -> *mut u8 {
    if d.is_null() || s.is_null() {
        return std::ptr::null_mut();
    }
    lstrcpy_a(d.add(crate::printf::narrow_len(d)), s);
    d
}
pub unsafe extern "win64" fn lstrcat_w(d: *mut u16, s: *const u16) -> *mut u16 {
    if d.is_null() || s.is_null() {
        return std::ptr::null_mut();
    }
    lstrcpy_w(d.add(crate::printf::wide_len(d)), s);
    d
}
fn compare(a: String, b: String, fold: bool) -> i32 {
    let (a, b) = if fold {
        (a.to_lowercase(), b.to_lowercase())
    } else {
        (a, b)
    };
    a.cmp(&b) as i32
}
pub unsafe extern "win64" fn lstrcmp_a(a: *const u8, b: *const u8) -> i32 {
    compare(crate::dlls::cstr(a), crate::dlls::cstr(b), false)
}
pub unsafe extern "win64" fn lstrcmpi_a(a: *const u8, b: *const u8) -> i32 {
    compare(crate::dlls::cstr(a), crate::dlls::cstr(b), true)
}
pub unsafe extern "win64" fn lstrcmp_w(a: *const u16, b: *const u16) -> i32 {
    compare(crate::dlls::wstr(a), crate::dlls::wstr(b), false)
}
pub unsafe extern "win64" fn lstrcmpi_w(a: *const u16, b: *const u16) -> i32 {
    compare(crate::dlls::wstr(a), crate::dlls::wstr(b), true)
}

// ---------- Messages d'erreur système ----------

/// Textes rédigés par Winlux (salle blanche, voir AGENTS.md) : seul le
/// code d'erreur vient de l'API Windows, jamais le libellé.
fn system_message(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "Opération terminée sans erreur.",
        2 => "Fichier introuvable.",
        3 => "Dossier introuvable.",
        5 => "Accès non autorisé.",
        6 => "Handle invalide.",
        8 => "Mémoire insuffisante pour terminer l’opération.",
        32 => "Fichier déjà ouvert par un autre programme.",
        80 => "Ce fichier existe déjà.",
        87 => "Paramètre invalide.",
        122 => "Tampon trop petit pour le résultat.",
        126 => "Bibliothèque (DLL) introuvable.",
        127 => "Fonction absente de la bibliothèque.",
        183 => "Un élément de ce nom existe déjà.",
        267 => "Ce nom ne désigne pas un dossier.",
        // HRESULT de COM et d'OLE Automation les plus courants (#1838).
        0x8000_4001 => "Fonction non implémentée.",
        0x8000_4002 => "Interface non prise en charge.",
        0x8000_4003 => "Pointeur non valide.",
        0x8000_4005 => "Erreur non précisée.",
        0x8002_0003 => "Membre introuvable.",
        0x8002_0006 => "Nom inconnu.",
        0x8002_801D => "Bibliothèque de types non inscrite.",
        0x8002_802B => "Élément introuvable.",
        0x8002_9C4A => "Impossible de charger la bibliothèque de types.",
        0x8004_0154 => "Classe non inscrite.",
        // HRESULT_FROM_WIN32 (0x8007xxxx) : le texte du code Win32 contenu,
        // comme sous Windows (7-Zip passe ainsi ses erreurs, #483).
        c if c & 0xFFFF_0000 == 0x8007_0000 => return system_message(c & 0xFFFF),
        _ => return None,
    })
}

/// Les mêmes messages en anglais, pour un appel qui demande explicitement
/// LANG_ENGLISH (libuv, donc Node et Electron, le fait pour ses erreurs de
/// chargement de module : un texte français en ANSI devenait
/// « Biblioth?que » dans le journal de Discord, #1820). Textes de Winlux.
fn system_message_english(code: u32) -> Option<&'static str> {
    Some(match code {
        0 => "The operation completed without error.",
        2 => "File not found.",
        3 => "Folder not found.",
        5 => "Access is not allowed.",
        6 => "Invalid handle.",
        8 => "Not enough memory to complete the operation.",
        32 => "The file is already open in another program.",
        80 => "This file already exists.",
        87 => "Invalid parameter.",
        122 => "The buffer is too small for the result.",
        126 => "Library (DLL) not found.",
        127 => "Function missing from the library.",
        183 => "An item with this name already exists.",
        267 => "This name is not a folder.",
        // Les mêmes HRESULT de COM qu'en français (#1842).
        0x8000_4001 => "Function not implemented.",
        0x8000_4002 => "Interface not supported.",
        0x8000_4003 => "Invalid pointer.",
        0x8000_4005 => "Unspecified error.",
        0x8002_0003 => "Member not found.",
        0x8002_0006 => "Unknown name.",
        0x8002_801D => "Type library not registered.",
        0x8002_802B => "Element not found.",
        0x8002_9C4A => "Cannot load the type library.",
        0x8004_0154 => "Class not registered.",
        c if c & 0xFFFF_0000 == 0x8007_0000 => return system_message_english(c & 0xFFFF),
        _ => return None,
    })
}

/// LANG_ENGLISH (0x09) demandé explicitement dans dwLanguageId.
fn wants_english(lang: u32) -> bool {
    lang & 0x3FF == 0x09
}

const FORMAT_MESSAGE_ALLOCATE_BUFFER: u32 = 0x100;
const FORMAT_MESSAGE_IGNORE_INSERTS: u32 = 0x200;
const FORMAT_MESSAGE_FROM_STRING: u32 = 0x400;
const FORMAT_MESSAGE_FROM_HMODULE: u32 = 0x800;
const FORMAT_MESSAGE_FROM_SYSTEM: u32 = 0x1000;
/// Type de ressource des tables de messages (RT_MESSAGETABLE).
const RT_MESSAGETABLE: usize = 11;
/// ERROR_MR_MID_NOT_FOUND : le numéro manque dans la table du module.
const ERROR_MR_MID_NOT_FOUND: u32 = 317;

/// Texte du message `code` dans une table de messages, telle que la décrit
/// winnt.h : MESSAGE_RESOURCE_DATA (nombre de blocs, puis des blocs
/// LowId, HighId, OffsetToEntries), chaque bloc menant à des
/// MESSAGE_RESOURCE_ENTRY (Length, Flags, Text) mis bout à bout ; Flags vaut
/// 1 pour un texte UTF-16, 0 pour un texte ANSI.
fn message_from_table(data: &[u8], code: u32) -> Option<String> {
    let rd16 = |o: usize| Some(u16::from_le_bytes(data.get(o..o + 2)?.try_into().ok()?));
    let rd32 = |o: usize| Some(u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?));
    let blocks = rd32(0)? as usize;
    for i in 0..blocks.min(data.len() / 12) {
        let at = 4 + i * 12;
        let (low, high) = (rd32(at)?, rd32(at + 4)?);
        if code < low || code > high {
            continue;
        }
        let mut off = rd32(at + 8)? as usize;
        for _ in low..code {
            let len = rd16(off)? as usize;
            if len == 0 {
                return None;
            }
            off += len;
        }
        let len = rd16(off)? as usize;
        let text = data.get(off + 4..off + len.max(4))?;
        let s = if rd16(off + 2)? & 1 != 0 {
            let units: Vec<u16> = text
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            crate::dlls::decode_ansi(text)
        };
        // L'entrée est complétée par des zéros jusqu'à un multiple de 4.
        return Some(s.trim_end_matches('\0').to_string());
    }
    None
}

/// `FormatMessage` : messages système (`FROM_SYSTEM`) ou chaîne de format
/// applicative (`FROM_STRING`) dont les insertions `%1`…`%99` (avec un
/// format optionnel `!s!`, `!d!`, `!x!`…) sont lues dans `args`. Sans `args`
/// (pointeur nul) ou avec `IGNORE_INSERTS`, les insertions sont copiées
/// telles quelles au lieu de déréférencer un pointeur nul ; `%n`, `%r`,
/// `%t`, `%%`, `%!`, `%.` et `%0` sont toujours interprétés.
unsafe fn format_message(
    flags: u32,
    source: usize,
    code: u32,
    lang: u32,
    args: usize,
    wide: bool,
) -> Result<String, u32> {
    if flags & FORMAT_MESSAGE_FROM_STRING != 0 {
        if source == 0 {
            return Err(87);
        }
        let template = if wide {
            crate::dlls::wstr(source as *const u16)
        } else {
            crate::dlls::cstr(source as *const u8)
        };
        return Ok(expand_inserts(&template, flags, args, wide));
    }
    // Table de messages d'un module (#1798) : les assistants des
    // redistribuables VC++ 2008 y lisent tous leurs textes, dans la DLL de
    // ressources de la langue (install.res.1036.dll). Module nul : le
    // programme lui-même. Absent de la table, le message est cherché parmi
    // ceux du système si FROM_SYSTEM est aussi demandé.
    if flags & FORMAT_MESSAGE_FROM_HMODULE != 0 {
        let table = super::resource::resource_bytes(source, 1, RT_MESSAGETABLE);
        if let Some(text) = table.and_then(|t| message_from_table(t, code)) {
            return Ok(expand_inserts(&text, flags, args, wide));
        }
        if flags & FORMAT_MESSAGE_FROM_SYSTEM == 0 {
            return Err(ERROR_MR_MID_NOT_FOUND);
        }
    }
    if flags & FORMAT_MESSAGE_FROM_SYSTEM == 0 {
        return Err(87);
    }
    if wants_english(lang) {
        return Ok(format!(
            "{}\r\n",
            system_message_english(code)
                .map(str::to_string)
                .unwrap_or_else(|| if code >= 0x8000_0000 {
                    format!("Windows error 0x{code:08X}.")
                } else {
                    format!("Windows error {code}.")
                })
        ));
    }
    Ok(format!(
        "{}\r\n",
        system_message(code)
            .map(str::to_string)
            .unwrap_or_else(|| if code >= 0x8000_0000 {
                // HRESULT : en hexadécimal, comme on le cherche.
                format!("Erreur Windows 0x{code:08X}.")
            } else {
                format!("Erreur Windows {code}.")
            })
    ))
}

const FORMAT_MESSAGE_ARGUMENT_ARRAY: u32 = 0x2000;

/// Valeur du n-ième argument d'insertion. Avec ARGUMENT_ARRAY, `args` est un
/// tableau de DWORD_PTR ; sinon, c'est un `va_list *` : le pointeur qu'il
/// désigne mène aux arguments. Les cases font 8 octets pour du code x64 et
/// 4 pour un programme 32 bits : lues sur 8, elles collaient deux adresses
/// et Setup.exe des vcredist 2010 plantait dans FormatMessageW.
unsafe fn insert_arg(args: usize, index: usize, flags: u32) -> Option<usize> {
    insert_arg_sized(args, index, flags, crate::wow32::active())
}

unsafe fn insert_arg_sized(args: usize, index: usize, flags: u32, x86: bool) -> Option<usize> {
    if args == 0 || index == 0 {
        return None;
    }
    let read = |at: usize| -> usize {
        if x86 {
            (at as *const u32).read_unaligned() as usize
        } else {
            (at as *const usize).read_unaligned()
        }
    };
    let slot = if x86 { 4 } else { 8 };
    let base = if flags & FORMAT_MESSAGE_ARGUMENT_ARRAY != 0 {
        args
    } else {
        read(args)
    };
    if base == 0 {
        return None;
    }
    Some(read(base + (index - 1) * slot))
}

unsafe fn expand_inserts(template: &str, flags: u32, args: usize, wide: bool) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        let Some(&next) = chars.get(i) else {
            break;
        };
        match next {
            '0' => break,
            'n' => {
                out.push_str("\r\n");
                i += 1;
            }
            'r' => {
                out.push('\r');
                i += 1;
            }
            't' => {
                out.push('\t');
                i += 1;
            }
            '%' | '!' | '.' => {
                out.push(next);
                i += 1;
            }
            '1'..='9' => {
                let start = i;
                let mut n = 0usize;
                while i < chars.len() && i - start < 2 && chars[i].is_ascii_digit() {
                    n = n * 10 + chars[i].to_digit(10).unwrap_or(0) as usize;
                    i += 1;
                }
                let mut spec = String::new();
                if chars.get(i) == Some(&'!') {
                    let mut j = i + 1;
                    while j < chars.len() && chars[j] != '!' {
                        spec.push(chars[j]);
                        j += 1;
                    }
                    if j < chars.len() {
                        i = j + 1;
                    } else {
                        spec.clear();
                    }
                }
                let verbatim = flags & FORMAT_MESSAGE_IGNORE_INSERTS != 0 || args == 0;
                match insert_arg(args, n, flags).filter(|_| !verbatim) {
                    Some(value) => out.push_str(&format_insert(value, &spec, wide)),
                    None => {
                        out.push('%');
                        out.extend(chars[start..start + n.to_string().len()].iter());
                        if !spec.is_empty() {
                            out.push('!');
                            out.push_str(&spec);
                            out.push('!');
                        }
                    }
                }
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    out
}

/// Une insertion formatée : chaîne (`s`, par défaut), ou entier selon le
/// format printf réduit (`d`, `i`, `u`, `x`, `X`, `c`, modificateurs `l`/`ll`
/// et largeur ignorée pour l'essentiel).
unsafe fn format_insert(value: usize, spec: &str, wide: bool) -> String {
    let conv = spec
        .chars()
        .rev()
        .find(|c| c.is_ascii_alphabetic())
        .unwrap_or('s');
    match conv {
        's' | 'S' if value == 0 => "(null)".to_string(),
        's' => {
            if wide != (conv == 'S') {
                crate::dlls::wstr(value as *const u16)
            } else {
                crate::dlls::cstr(value as *const u8)
            }
        }
        'S' => {
            if wide {
                crate::dlls::cstr(value as *const u8)
            } else {
                crate::dlls::wstr(value as *const u16)
            }
        }
        'c' | 'C' => char::from_u32(value as u32).unwrap_or('?').to_string(),
        'd' | 'i' => {
            if spec.contains("ll") || spec.contains("I64") {
                (value as i64).to_string()
            } else {
                (value as i32).to_string()
            }
        }
        'u' => {
            if spec.contains("ll") || spec.contains("I64") {
                (value as u64).to_string()
            } else {
                (value as u32).to_string()
            }
        }
        'x' => {
            if spec.contains("ll") || spec.contains("I64") {
                format!("{:x}", value as u64)
            } else {
                format!("{:x}", value as u32)
            }
        }
        'X' => {
            if spec.contains("ll") || spec.contains("I64") {
                format!("{:X}", value as u64)
            } else {
                format!("{:X}", value as u32)
            }
        }
        'p' => format!("{value:016X}"),
        _ => crate::dlls::cstr(value as *const u8),
    }
}
pub unsafe extern "win64" fn format_message_a(
    flags: u32,
    src: usize,
    code: u32,
    lang: u32,
    buf: *mut u8,
    size: u32,
    args: usize,
) -> u32 {
    let text = match format_message(flags, src, code, lang, args, false) {
        Ok(text) => text,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let mut bytes = crate::dlls::encode_ansi(&text);
    let n = bytes.len() as u32;
    bytes.push(0);
    if flags & FORMAT_MESSAGE_ALLOCATE_BUFFER != 0 {
        if buf.is_null() {
            return 0;
        }
        let p = crate::dlls::kernel32::heap_alloc(0, 0, bytes.len()) as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        crate::wow32::write_ptr(buf as usize, p as usize);
        return n;
    }
    if buf.is_null() || size < n + 1 {
        crate::process::set_last_error(122);
        return 0;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    n
}
pub unsafe extern "win64" fn format_message_w(
    flags: u32,
    src: usize,
    code: u32,
    lang: u32,
    buf: *mut u16,
    size: u32,
    args: usize,
) -> u32 {
    let text = match format_message(flags, src, code, lang, args, true) {
        Ok(text) => text,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let n = w.len() as u32 - 1;
    if flags & FORMAT_MESSAGE_ALLOCATE_BUFFER != 0 {
        if buf.is_null() {
            return 0;
        }
        let p = crate::dlls::kernel32::heap_alloc(0, 0, w.len() * 2) as *mut u16;
        std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
        crate::wow32::write_ptr(buf as usize, p as usize);
        return n;
    }
    if buf.is_null() || size < n + 1 {
        crate::process::set_last_error(122);
        return 0;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, w.len());
    n
}
/// LocalAlloc : mémoire du tas du processus ; LMEM_ZEROINIT (0x40) la met à
/// zéro. LMEM_MOVEABLE renvoie aussi un pointeur, que LocalLock rend tel quel.
pub unsafe extern "win64" fn local_alloc(flags: u32, size: usize) -> *mut c_void {
    let heap_flags = if flags & 0x40 != 0 { 8 } else { 0 };
    crate::dlls::kernel32::heap_alloc(0, heap_flags, size.max(1))
}
pub unsafe extern "win64" fn local_realloc(p: *mut c_void, size: usize, flags: u32) -> *mut c_void {
    if p.is_null() {
        return local_alloc(flags, size);
    }
    let heap_flags = if flags & 0x40 != 0 { 8 } else { 0 };
    crate::dlls::kernel32::heap_realloc(0, heap_flags, p, size.max(1))
}
pub extern "win64" fn local_lock(p: *mut c_void) -> *mut c_void {
    p
}
pub extern "win64" fn local_unlock(_p: *mut c_void) -> i32 {
    0
}
pub unsafe extern "win64" fn local_size(p: *mut c_void) -> usize {
    if p.is_null() {
        return 0;
    }
    crate::dlls::kernel32::heap_size(0, 0, p)
}
pub unsafe extern "win64" fn local_free(p: *mut c_void) -> *mut c_void {
    if !p.is_null() {
        crate::dlls::kernel32::heap_free(0, 0, p);
    }
    std::ptr::null_mut()
}

// ---------- Locale ----------

// GetUserDefaultLCID, GetUserDefaultUILanguage… : voir crate::intl::api.

/// Winlux n'exécute pas d'applications empaquetées (MSIX/AppX) : les API de
/// paquet répondent `APPMODEL_ERROR_NO_PACKAGE`, ce que les programmes
/// classiques reçoivent aussi sous Windows.
const APPMODEL_ERROR_NO_PACKAGE: u32 = 15700;
/// Identité de paquet MSIX du programme courant (lancé depuis
/// `C:\Program Files\WindowsApps\<PackageFullName>`), lue une fois.
pub(crate) fn current_package() -> Option<&'static (crate::setup::msix::Package, String)> {
    static PACKAGE: std::sync::OnceLock<Option<(crate::setup::msix::Package, String)>> =
        std::sync::OnceLock::new();
    PACKAGE
        .get_or_init(|| {
            let exe = crate::loader::main_module()?.path;
            let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
            crate::setup::msix::package_of(&exe)
        })
        .as_ref()
}

/// Copie `text` (UTF-16, terminé par zéro) dans un tampon de `*len`
/// caractères, à la manière des fonctions de l'identité de paquet.
unsafe fn package_string(len: *mut u32, buf: *mut u16, text: Option<String>) -> u32 {
    if len.is_null() {
        return 87; // ERROR_INVALID_PARAMETER
    }
    let Some(text) = text else {
        return APPMODEL_ERROR_NO_PACKAGE;
    };
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let needed = wide.len() as u32;
    if buf.is_null() || *len < needed {
        *len = needed;
        return 122; // ERROR_INSUFFICIENT_BUFFER
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), buf, wide.len());
    *len = needed;
    0
}

/// Valeur Windows de l'architecture d'un paquet.
fn package_arch(arch: &str) -> u32 {
    match arch {
        "x86" => 0,
        "arm" => 5,
        "x64" => 9,
        "arm64" => 12,
        _ => 11, // neutral
    }
}

/// `AppPolicyGetThreadInitializationType` (appmodel.h ; kernel32 d'après
/// `api_location` de sdk-api et le kernel32.def de mingw-w64, #3096) : un
/// programme de bureau n'a aucune initialisation WinRT à faire au début d'un
/// fil, `AppPolicyThreadInitializationType_None` (0). Jeton ou pointeur nul :
/// ERROR_INVALID_PARAMETER, comme le dit Learn.
pub unsafe extern "win64" fn app_policy_get_thread_initialization_type(
    process_token: usize,
    policy: *mut u32,
) -> u32 {
    if process_token == 0 || policy.is_null() {
        return 87; // ERROR_INVALID_PARAMETER
    }
    *policy = 0; // AppPolicyThreadInitializationType_None
    0
}

/// `AppPolicyGetWindowingModel` (appmodel.h, Learn) : un programme de
/// bureau non empaqueté a le modèle `AppPolicyWindowingModel_ClassicDesktop`
/// (2). Jeton ou pointeur nul : ERROR_INVALID_PARAMETER (Forgejo #38).
pub unsafe extern "win64" fn app_policy_get_windowing_model(
    process_token: usize,
    policy: *mut u32,
) -> u32 {
    if process_token == 0 || policy.is_null() {
        return 87;
    }
    *policy = 2;
    0
}

/// `GetCurrentPackageId` : structure PACKAGE_ID (48 octets en 64 bits)
/// suivie de ses chaînes, dans le même tampon.
pub unsafe extern "win64" fn get_current_package_id(len: *mut u32, buf: *mut u8) -> u32 {
    if len.is_null() {
        return 87; // ERROR_INVALID_PARAMETER
    }
    let Some((pkg, _)) = current_package() else {
        return APPMODEL_ERROR_NO_PACKAGE;
    };
    let strings = [
        pkg.name.clone(),
        pkg.publisher.clone(),
        pkg.resource_id.clone(),
        pkg.publisher_id(),
    ];
    let wide: Vec<Vec<u16>> = strings
        .iter()
        .map(|s| s.encode_utf16().chain(std::iter::once(0)).collect())
        .collect();
    let needed = 48 + wide.iter().map(|w| w.len() * 2).sum::<usize>();
    if buf.is_null() || (*len as usize) < needed {
        *len = needed as u32;
        return 122; // ERROR_INSUFFICIENT_BUFFER
    }
    let mut v = pkg
        .version
        .split('.')
        .map(|n| n.parse::<u16>().unwrap_or(0));
    let (major, minor, build, revision) = (
        v.next().unwrap_or(0) as u64,
        v.next().unwrap_or(0) as u64,
        v.next().unwrap_or(0) as u64,
        v.next().unwrap_or(0) as u64,
    );
    std::ptr::write_bytes(buf, 0, 48);
    (buf.add(4) as *mut u32).write_unaligned(package_arch(&pkg.arch));
    (buf.add(8) as *mut u64).write_unaligned(major << 48 | minor << 32 | build << 16 | revision);
    let mut at = 48usize;
    for (i, w) in wide.iter().enumerate() {
        let dst = buf.add(at);
        std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, dst, w.len() * 2);
        (buf.add(16 + i * 8) as *mut usize).write_unaligned(dst as usize);
        at += w.len() * 2;
    }
    *len = needed as u32;
    0
}
pub unsafe extern "win64" fn get_current_package_full_name(len: *mut u32, buf: *mut u16) -> u32 {
    package_string(len, buf, current_package().map(|(p, _)| p.full_name()))
}
pub unsafe extern "win64" fn get_current_package_family_name(len: *mut u32, buf: *mut u16) -> u32 {
    package_string(len, buf, current_package().map(|(p, _)| p.family_name()))
}
/// `GetCurrentApplicationUserModelId` : `Famille!IdApplication`.
pub unsafe extern "win64" fn get_current_application_user_model_id(
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    let id = current_package().map(|(p, _)| {
        let exe = crate::loader::main_module()
            .map(|m| m.name.to_ascii_lowercase())
            .unwrap_or_default();
        let app = p
            .apps
            .iter()
            .find(|a| a.executable.to_ascii_lowercase().ends_with(&exe))
            .or(p.apps.first())
            .map(|a| a.id.clone())
            .unwrap_or_else(|| "App".into());
        format!("{}!{app}", p.family_name())
    });
    package_string(len, buf, id)
}
pub unsafe extern "win64" fn get_current_package_path(len: *mut u32, buf: *mut u16) -> u32 {
    package_string(len, buf, current_package().map(|(_, dir)| dir.clone()))
}

// --- Reste du contrat api-ms-win-appmodel-runtime (Spotify #1832) ---------
// Sources : documentation publique de Microsoft (appmodel.h, PACKAGE_ID,
// noms complets et noms de famille de paquet).

const ERROR_NOT_FOUND: u32 = 1168;
const ERROR_NOT_SUPPORTED: u32 = 50;

/// Pseudo-handle du processus courant, seul processus dont Winlux connaît
/// l'identité de paquet.
fn is_current_process(process: usize) -> bool {
    process == usize::MAX
}

pub unsafe extern "win64" fn get_package_full_name(
    process: usize,
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    if !is_current_process(process) {
        return if len.is_null() {
            87
        } else {
            APPMODEL_ERROR_NO_PACKAGE
        };
    }
    get_current_package_full_name(len, buf)
}

pub unsafe extern "win64" fn get_package_id(process: usize, len: *mut u32, buf: *mut u8) -> u32 {
    if !is_current_process(process) {
        return if len.is_null() {
            87
        } else {
            APPMODEL_ERROR_NO_PACKAGE
        };
    }
    get_current_package_id(len, buf)
}

pub unsafe extern "win64" fn get_application_user_model_id(
    process: usize,
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    if !is_current_process(process) {
        return if len.is_null() {
            87
        } else {
            APPMODEL_ERROR_NO_PACKAGE
        };
    }
    get_current_application_user_model_id(len, buf)
}

/// `GetCurrentPackageInfo` : sans paquet, APPMODEL_ERROR_NO_PACKAGE ; le
/// graphe des dépendances d'un paquet n'est pas encore décrit.
pub unsafe extern "win64" fn get_current_package_info(
    _flags: u32,
    len: *mut u32,
    _buf: *mut u8,
    count: *mut u32,
) -> u32 {
    if len.is_null() {
        return 87;
    }
    if !count.is_null() {
        *count = 0;
    }
    if current_package().is_none() {
        APPMODEL_ERROR_NO_PACKAGE
    } else {
        ERROR_NOT_SUPPORTED
    }
}

/// `GetPackagePath` : dossier du paquet courant quand l'identifiant le nomme.
pub unsafe extern "win64" fn get_package_path(
    id: *const u8,
    _reserved: u32,
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    if id.is_null() || len.is_null() {
        return 87;
    }
    let name = wide_at(*(id.add(16) as *const usize) as *const u16);
    match current_package() {
        Some((p, dir)) if p.name == name => package_string(len, buf, Some(dir.clone())),
        _ => ERROR_NOT_FOUND,
    }
}

/// Aucun paquet installé n'est inscrit auprès d'un catalogue Windows.
pub unsafe extern "win64" fn open_package_info_by_full_name(
    name: *const u16,
    _reserved: u32,
    reference: *mut usize,
) -> u32 {
    if name.is_null() || reference.is_null() {
        return 87;
    }
    *reference = 0;
    ERROR_NOT_FOUND
}

pub unsafe extern "win64" fn get_package_info(
    reference: usize,
    _flags: u32,
    len: *mut u32,
    _buf: *mut u8,
    count: *mut u32,
) -> u32 {
    if !count.is_null() {
        *count = 0;
    }
    if reference == 0 || len.is_null() {
        return 87;
    }
    ERROR_NOT_FOUND
}

pub extern "win64" fn close_package_info(_reference: usize) -> u32 {
    0
}

/// `GetPackagesByPackageFamily` : aucun paquet de cette famille.
pub unsafe extern "win64" fn get_packages_by_package_family(
    family: *const u16,
    count: *mut u32,
    _names: *mut usize,
    buffer_len: *mut u32,
    _buffer: *mut u16,
) -> u32 {
    if family.is_null() || count.is_null() || buffer_len.is_null() {
        return 87;
    }
    *count = 0;
    *buffer_len = 0;
    0
}

unsafe fn wide_at(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// Nom complet `Nom_Version_Arch_IdRessource_IdEditeur` découpé en ses cinq
/// parties.
fn split_full_name(full: &str) -> Option<[&str; 5]> {
    let parts: Vec<&str> = full.split('_').collect();
    let [name, version, arch, resource, publisher] = parts[..] else {
        return None;
    };
    if name.is_empty() || version.split('.').count() != 4 || publisher.len() != 13 {
        return None;
    }
    Some([name, version, arch, resource, publisher])
}

fn arch_name(arch: u32) -> Option<&'static str> {
    Some(match arch {
        0 => "x86",
        5 => "arm",
        9 => "x64",
        11 => "neutral",
        12 => "arm64",
        _ => return None,
    })
}

pub unsafe extern "win64" fn package_family_name_from_full_name(
    full: *const u16,
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    if full.is_null() || len.is_null() {
        return 87;
    }
    let full = wide_at(full);
    let Some([name, _, _, _, publisher]) = split_full_name(&full) else {
        return 87;
    };
    package_string(len, buf, Some(format!("{name}_{publisher}")))
}

pub unsafe extern "win64" fn package_name_and_publisher_id_from_family_name(
    family: *const u16,
    name_len: *mut u32,
    name: *mut u16,
    publisher_len: *mut u32,
    publisher: *mut u16,
) -> u32 {
    if family.is_null() || name_len.is_null() || publisher_len.is_null() {
        return 87;
    }
    let family = wide_at(family);
    let Some((n, p)) = family
        .rsplit_once('_')
        .filter(|(n, p)| !n.is_empty() && p.len() == 13)
    else {
        return 87;
    };
    let a = package_string(name_len, name, Some(n.to_string()));
    let b = package_string(publisher_len, publisher, Some(p.to_string()));
    if a != 0 {
        a
    } else {
        b
    }
}

/// Champs d'une PACKAGE_ID 64 bits : (nom, version, arch, ressource,
/// identifiant d'éditeur calculé depuis l'éditeur).
unsafe fn read_package_id(id: *const u8) -> Option<(String, String, &'static str, String, String)> {
    if id.is_null() {
        return None;
    }
    let arch = arch_name((id.add(4) as *const u32).read_unaligned())?;
    let v = (id.add(8) as *const u64).read_unaligned();
    let version = format!(
        "{}.{}.{}.{}",
        v >> 48,
        (v >> 32) & 0xffff,
        (v >> 16) & 0xffff,
        v & 0xffff
    );
    let field =
        |i: usize| wide_at((id.add(16 + i * 8) as *const usize).read_unaligned() as *const u16);
    let name = field(0);
    let publisher = field(1);
    if name.is_empty() || publisher.is_empty() {
        return None;
    }
    Some((
        name,
        version,
        arch,
        field(2),
        crate::setup::msix::publisher_id(&publisher),
    ))
}

pub unsafe extern "win64" fn package_family_name_from_id(
    id: *const u8,
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    if len.is_null() {
        return 87;
    }
    let Some((name, _, _, _, publisher)) = read_package_id(id) else {
        return 87;
    };
    package_string(len, buf, Some(format!("{name}_{publisher}")))
}

pub unsafe extern "win64" fn package_full_name_from_id(
    id: *const u8,
    len: *mut u32,
    buf: *mut u16,
) -> u32 {
    if len.is_null() {
        return 87;
    }
    let Some((name, version, arch, resource, publisher)) = read_package_id(id) else {
        return 87;
    };
    package_string(
        len,
        buf,
        Some(format!("{name}_{version}_{arch}_{resource}_{publisher}")),
    )
}

/// `PackageIdFromFullName` : PACKAGE_ID et ses chaînes dans le même tampon ;
/// l'éditeur n'est pas connu depuis le seul nom complet (pointeur nul),
/// l'identifiant d'éditeur l'est.
pub unsafe extern "win64" fn package_id_from_full_name(
    full: *const u16,
    _flags: u32,
    len: *mut u32,
    buf: *mut u8,
) -> u32 {
    if full.is_null() || len.is_null() {
        return 87;
    }
    let full = wide_at(full);
    let Some([name, version, arch, resource, publisher]) = split_full_name(&full) else {
        return 87;
    };
    let arch = match arch {
        "x86" => 0u32,
        "arm" => 5,
        "x64" => 9,
        "neutral" => 11,
        "arm64" => 12,
        _ => return 87,
    };
    let mut v = version
        .split('.')
        .map(|n| n.parse::<u64>().unwrap_or(0) & 0xffff);
    let packed = v.next().unwrap_or(0) << 48
        | v.next().unwrap_or(0) << 32
        | v.next().unwrap_or(0) << 16
        | v.next().unwrap_or(0);
    // Ordre de PACKAGE_ID : name (16), publisher (24), resourceId (32),
    // publisherId (40).
    let strings: [(usize, Option<&str>); 4] = [
        (16, Some(name)),
        (24, None),
        (32, (!resource.is_empty()).then_some(resource)),
        (40, Some(publisher)),
    ];
    let wide: Vec<(usize, Vec<u16>)> = strings
        .iter()
        .filter_map(|(o, s)| s.map(|s| (*o, s.encode_utf16().chain(std::iter::once(0)).collect())))
        .collect();
    let needed = 48 + wide.iter().map(|(_, w)| w.len() * 2).sum::<usize>();
    if buf.is_null() || (*len as usize) < needed {
        *len = needed as u32;
        return 122;
    }
    std::ptr::write_bytes(buf, 0, 48);
    (buf.add(4) as *mut u32).write_unaligned(arch);
    (buf.add(8) as *mut u64).write_unaligned(packed);
    let mut at = 48usize;
    for (offset, w) in &wide {
        let dst = buf.add(at);
        std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, dst, w.len() * 2);
        (buf.add(*offset) as *mut usize).write_unaligned(dst as usize);
        at += w.len() * 2;
    }
    *len = needed as u32;
    0
}

/// IsWow64Process : Winlux exécute les programmes 64 bits nativement, sans
/// couche WOW64.
pub unsafe extern "win64" fn is_wow64_process(_process: usize, wow64: *mut i32) -> i32 {
    if wow64.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    *wow64 = 0;
    1
}

/// LCMapStringEx : variante de LCMapStringW nommant la locale par son nom.
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn lc_map_string_ex(
    _locale: *const u16,
    flags: u32,
    src: *const u16,
    src_count: i32,
    dst: *mut u16,
    dst_count: i32,
    _version: *mut c_void,
    _reserved: *mut c_void,
    _sort: isize,
) -> i32 {
    crate::dlls::kernel32::lc_map_string_w(0x0400, flags, src, src_count, dst, dst_count)
}

/// GetFinalPathNameByHandleW : chemin Windows du fichier ouvert, au format
/// `\\?\C:\…` par défaut ou sans préfixe avec VOLUME_NAME_NONE (4).
/// Version ANSI : même chemin, converti dans la page de codes du système.
pub unsafe extern "win64" fn get_final_path_name_by_handle_a(
    handle: usize,
    buf: *mut u8,
    len: u32,
    flags: u32,
) -> u32 {
    let mut wide = vec![0u16; 32768];
    let n = get_final_path_name_by_handle_w(handle, wide.as_mut_ptr(), wide.len() as u32, flags);
    if n == 0 {
        return 0;
    }
    let bytes = crate::dlls::encode_ansi(&String::from_utf16_lossy(&wide[..n as usize]));
    if buf.is_null() || (len as usize) <= bytes.len() {
        return bytes.len() as u32 + 1;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    *buf.add(bytes.len()) = 0;
    bytes.len() as u32
}

pub unsafe extern "win64" fn get_final_path_name_by_handle_w(
    handle: usize,
    buf: *mut u16,
    len: u32,
    flags: u32,
) -> u32 {
    let fd = crate::dlls::kernel32::handle_to_fd(handle);
    let target = if fd < 0 {
        None
    } else {
        std::fs::read_link(format!("/proc/self/fd/{fd}")).ok()
    };
    let Some(target) = target else {
        crate::process::set_last_error(6); // ERROR_INVALID_HANDLE
        return 0;
    };
    let win = crate::paths::to_windows(&target);
    let text = if flags & 4 != 0 {
        win.get(2..).unwrap_or(&win).to_string()
    } else {
        format!("\\\\?\\{win}")
    };
    let wide: Vec<u16> = text.encode_utf16().collect();
    if buf.is_null() || (len as usize) <= wide.len() {
        return wide.len() as u32 + 1;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), buf, wide.len());
    *buf.add(wide.len()) = 0;
    wide.len() as u32
}

/// SetProcessDEPPolicy : la DEP est toujours active sous Linux (NX).
pub extern "win64" fn set_process_dep_policy(_flags: u32) -> i32 {
    1
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "SetProcessDEPPolicy" => fn set_process_dep_policy,
        "GetErrorMode" => fn get_error_mode, "SetErrorMode" => fn set_error_mode,
        "GetThreadErrorMode" => fn get_thread_error_mode, "SetThreadErrorMode" => fn set_thread_error_mode,
        "WerGetFlags" => fn wer_get_flags, "WerSetFlags" => fn wer_set_flags,
        "WriteConsoleA" => fn write_console_a, "GetConsoleMode" => fn get_console_mode, "SetConsoleMode" => fn set_console_mode,
        "GetConsoleCP" => fn get_console_cp, "GetConsoleOutputCP" => fn get_console_output_cp,
        "SetConsoleCP" => fn set_console_cp, "SetConsoleOutputCP" => fn set_console_output_cp,
        "SetConsoleCtrlHandler" => fn set_console_ctrl_handler, "SetConsoleTitleA" => fn set_console_title_a, "SetConsoleTitleW" => fn set_console_title_w,
        "GetConsoleWindow" => fn get_console_window, "AllocConsole" => fn alloc_console, "FreeConsole" => fn free_console, "AttachConsole" => fn attach_console,
        "GetConsoleScreenBufferInfo" => fn get_console_screen_buffer_info, "SetConsoleTextAttribute" => fn set_console_text_attribute,
        "IsDBCSLeadByte" => fn is_dbcs_lead_byte, "IsDBCSLeadByteEx" => fn is_dbcs_lead_byte_ex,
        "GetEnvironmentStringsW" => fn get_environment_strings_w, "GetEnvironmentStrings" => fn get_environment_strings_a,
        "GetEnvironmentStringsA" => fn get_environment_strings_a,
        "FreeEnvironmentStringsW" => fn free_environment_strings_w, "FreeEnvironmentStringsA" => fn free_environment_strings_a,
        "GetSystemDirectoryA" => fn get_system_directory_a, "GetSystemDirectoryW" => fn get_system_directory_w,
        "GetWindowsDirectoryA" => fn get_windows_directory_a, "GetWindowsDirectoryW" => fn get_windows_directory_w,
        // Même dossier pour la session (Learn) ; CPU-Z s'arrêtait dessus (#1057).
        "GetSystemWindowsDirectoryA" => fn get_windows_directory_a,
        "SetUnhandledExceptionFilter" => fn set_unhandled_exception_filter, "UnhandledExceptionFilter" => fn unhandled_exception_filter,
        "IsDebuggerPresent" => fn is_debugger_present,
        "OutputDebugStringA" => fn output_debug_string_a, "OutputDebugStringW" => fn output_debug_string_w,
        "IsProcessorFeaturePresent" => fn is_processor_feature_present, "GetFirmwareType" => fn get_firmware_type, "SwitchToThread" => fn switch_to_thread, "ExitThread" => fn exit_thread,
        "lstrlenA" => fn lstrlen_a, "lstrlenW" => fn lstrlen_w, "lstrcpyA" => fn lstrcpy_a, "lstrcpyW" => fn lstrcpy_w,
        "lstrcatA" => fn lstrcat_a, "lstrcatW" => fn lstrcat_w, "lstrcmpA" => fn lstrcmp_a, "lstrcmpiA" => fn lstrcmpi_a,
        "lstrcmpW" => fn lstrcmp_w, "lstrcmpiW" => fn lstrcmpi_w,
        "FormatMessageA" => fn format_message_a, "FormatMessageW" => fn format_message_w, "LocalFree" => fn local_free,
        "LocalAlloc" => fn local_alloc, "LocalReAlloc" => fn local_realloc, "LocalLock" => fn local_lock,
        "LocalUnlock" => fn local_unlock, "LocalSize" => fn local_size,
        "AppPolicyGetThreadInitializationType" => fn app_policy_get_thread_initialization_type,
        "AppPolicyGetWindowingModel" => fn app_policy_get_windowing_model,
        "GetCurrentPackageId" => fn get_current_package_id,
        "GetCurrentPackageFullName" => fn get_current_package_full_name,
        "GetCurrentPackageFamilyName" => fn get_current_package_family_name,
        "GetCurrentApplicationUserModelId" => fn get_current_application_user_model_id,
        "GetCurrentPackagePath" => fn get_current_package_path,
        "GetPackageFullName" => fn get_package_full_name,
        "GetPackageId" => fn get_package_id,
        "GetApplicationUserModelId" => fn get_application_user_model_id,
        "GetCurrentPackageInfo" => fn get_current_package_info,
        "GetPackagePath" => fn get_package_path,
        "OpenPackageInfoByFullName" => fn open_package_info_by_full_name,
        "GetPackageInfo" => fn get_package_info,
        "ClosePackageInfo" => fn close_package_info,
        "GetPackagesByPackageFamily" => fn get_packages_by_package_family,
        "PackageFamilyNameFromFullName" => fn package_family_name_from_full_name,
        "PackageNameAndPublisherIdFromFamilyName" => fn package_name_and_publisher_id_from_family_name,
        "PackageFamilyNameFromId" => fn package_family_name_from_id,
        "PackageFullNameFromId" => fn package_full_name_from_id,
        "PackageIdFromFullName" => fn package_id_from_full_name,
        "IsWow64Process" => fn is_wow64_process, "LCMapStringEx" => fn lc_map_string_ex,
        "GetFinalPathNameByHandleW" => fn get_final_path_name_by_handle_w,
        "GetFinalPathNameByHandleA" => fn get_final_path_name_by_handle_a,
    }
}

#[cfg(test)]
mod tests {
    /// Variable qui fait de `plantage_enfant` le processus enfant (#3183) :
    /// `simple`, `sem` (SetErrorMode SEM_NOGPFAULTERRORBOX) ou `wer`
    /// (WerSetFlags WER_FAULT_REPORTING_NO_UI).
    const PLANTAGE_ENFANT: &str = "WINLUX_TEST_PLANTAGE_ENFANT";

    /// Partie enfant : exception 0xC06D007F non gérée, comme l'enfant 32 bits
    /// de l'outil de déploiement d'Office. Ne fait rien dans l'exécuteur.
    #[test]
    fn plantage_enfant() {
        let Some(mode) = std::env::var_os(PLANTAGE_ENFANT) else {
            return;
        };
        crate::dlls::kernel32::crash_mark_file_init();
        match mode.to_str() {
            Some("sem") => {
                super::set_error_mode(2);
            }
            Some("wer") => {
                super::wer_set_flags(0x20);
            }
            _ => {}
        }
        super::report_unhandled(0xC06D_007F, 1, &[]);
    }

    struct Issue {
        status: std::process::ExitStatus,
        journal: String,
        offre: bool,
        boite: Option<String>,
        marque: Option<String>,
    }

    /// Lance `plantage_enfant` dans un processus neuf, avec un faux python3
    /// qui note ses arguments au lieu d'ouvrir la boîte.
    fn planter(cas: &str, mode: &str, affichage: bool, marque: bool) -> Issue {
        use std::os::unix::fs::PermissionsExt;
        let dir =
            std::env::temp_dir().join(format!("winlux-plantage-{}-{cas}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bin = dir.join("bin");
        let journal = dir.join("journal");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&journal).unwrap();
        std::fs::set_permissions(&journal, std::fs::Permissions::from_mode(0o700)).unwrap();
        let boite = dir.join("boite.txt");
        let python = bin.join("python3");
        std::fs::write(
            &python,
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$WINLUX_TEST_BOITE.tmp\"\nmv \"$WINLUX_TEST_BOITE.tmp\" \"$WINLUX_TEST_BOITE\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mark = dir.join("marque");
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "dlls::kernel32_misc::tests::plantage_enfant",
            "--test-threads=1",
        ])
        .env(PLANTAGE_ENFANT, mode)
        .env("WINLUX_JOURNAL_DIR", &journal)
        .env("WINLUX_TEST_BOITE", &boite)
        .env("WINLUX_LANG", "fr")
        .env("PATH", path)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WINLUX_CRASH_MARK_FILE")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        if affichage {
            cmd.env("DISPLAY", ":3183");
        } else {
            cmd.env_remove("DISPLAY");
        }
        if marque {
            cmd.env("WINLUX_CRASH_MARK_FILE", &mark);
        }
        let mut child = cmd.spawn().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break st;
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{cas} : processus enfant bloqué plus de 60 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        // La boîte est lancée sans être attendue : on lui laisse le temps
        // d'écrire, et autant dans les cas où elle ne doit pas venir.
        let attente = std::time::Instant::now()
            + std::time::Duration::from_secs(if affichage && mode == "simple" && !marque {
                15
            } else {
                2
            });
        while !boite.exists() && std::time::Instant::now() < attente {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let issue = Issue {
            status,
            journal: std::fs::read_to_string(journal.join("crash.log")).unwrap_or_default(),
            offre: journal.join("crash-offer").exists(),
            boite: std::fs::read_to_string(&boite).ok(),
            marque: std::fs::read_to_string(&mark).ok(),
        };
        let _ = std::fs::remove_dir_all(&dir);
        issue
    }

    fn entree_ecrite(cas: &str, i: &Issue) {
        // Code de sortie 0xC06D007F : Linux n'en garde que l'octet bas.
        assert_eq!(i.status.code(), Some(0x7F), "{cas} : {:?}", i.status);
        let entree = i
            .journal
            .lines()
            .find(|l| l.starts_with("[CRASH] "))
            .unwrap_or_else(|| panic!("{cas} : aucune entrée [CRASH] : {:?}", i.journal));
        assert!(
            entree.contains("exception=UNHANDLED_EXCEPTION") && entree.contains("code=0xC06D007F"),
            "{cas} : {entree}"
        );
    }

    /// #3183 : un enfant qui plante sur une exception non gérée montre la
    /// boîte « a cessé de fonctionner » quand rien d'autre ne l'affiche ;
    /// l'entrée [CRASH] est écrite dans tous les cas.
    #[test]
    fn plantage_non_gere_boite_et_journal_3183() {
        let i = planter("affiche", "simple", true, false);
        entree_ecrite("affiche", &i);
        let boite = i
            .boite
            .expect("boîte attendue : affichage présent, aucun lanceur, aucun refus");
        assert!(boite.contains("C06D007F"), "{boite}");
        assert!(boite.contains("crash.log"), "{boite}");
        assert!(boite.contains("a cessé de fonctionner"), "{boite}");
        assert!(
            !boite.contains("http"),
            "la boîte n'envoie ni ne propose rien : {boite}"
        );
        assert!(!i.offre, "sans lanceur, pas de proposition de signalement");

        let i = planter("sans-affichage", "simple", false, false);
        entree_ecrite("sans-affichage", &i);
        assert_eq!(i.boite, None, "sans affichage : strictement silencieux");

        let i = planter("sem", "sem", true, false);
        entree_ecrite("sem", &i);
        assert_eq!(i.boite, None, "SEM_NOGPFAULTERRORBOX refuse la boîte");

        let i = planter("wer", "wer", true, false);
        entree_ecrite("wer", &i);
        assert_eq!(i.boite, None, "WER_FAULT_REPORTING_NO_UI refuse la boîte");

        let i = planter("marque", "simple", true, true);
        entree_ecrite("marque", &i);
        assert_eq!(i.boite, None, "winlux-open affiche lui-même ce plantage");
        assert_eq!(
            i.marque.as_deref(),
            Some("exception\n"),
            "marque de winlux-open"
        );
        assert!(i.offre, "le lanceur attend la proposition de signalement");
    }

    #[test]
    fn quatre_conditions_de_la_boite_3183() {
        use crate::crash::crash_box_wanted as voulu;
        assert!(voulu(false, true, 0, 0));
        assert!(!voulu(true, true, 0, 0), "marque winlux-open");
        assert!(!voulu(false, false, 0, 0), "aucun affichage");
        assert!(!voulu(false, true, 2, 0), "SEM_NOGPFAULTERRORBOX");
        assert!(
            !voulu(false, true, 2 | 1 | 0x8000, 0),
            "SEM_NOGPFAULTERRORBOX parmi d'autres"
        );
        assert!(
            voulu(false, true, 1 | 0x8000, 0),
            "SEM_FAILCRITICALERRORS seul n'y touche pas"
        );
        assert!(!voulu(false, true, 0, 0x20), "WER_FAULT_REPORTING_NO_UI");
        assert!(
            voulu(false, true, 0, 0x1),
            "un autre drapeau WER n'y touche pas"
        );
    }

    #[test]
    fn texte_de_la_boite_3183() {
        for lang in ["fr", "en_US.UTF-8", "de", "es", "it"] {
            let (titre, texte, bouton) = crate::crash::crash_box_text(
                lang,
                "setup.exe",
                0xC06D_007F,
                Some("/run/winlux/journal-1000/crash.log"),
            );
            assert!(!titre.is_empty() && !bouton.is_empty());
            assert!(
                texte.contains("setup.exe") && texte.contains("0xC06D007F"),
                "{lang} : {texte}"
            );
            assert!(
                texte.contains("/run/winlux/journal-1000/crash.log"),
                "{lang} : {texte}"
            );
            assert!(texte.contains("\n\n"), "{lang} : tête puis détail");
            let (_, sans, _) = crate::crash::crash_box_text(lang, "setup.exe", 0xC000_0005, None);
            assert!(
                sans.contains("0xC0000005") && !sans.contains("{log}"),
                "{lang} : {sans}"
            );
        }
    }

    #[test]
    fn imports_differes_listes() {
        // Image factice : descripteur RVA à +0x10, INT x86 à +0x40 (deux
        // noms, un ordinal, fin), IMAGE_IMPORT_BY_NAME à +0x80 et +0xA0.
        let mut image = vec![0u8; 0x100];
        let put32 = |img: &mut Vec<u8>, at: usize, v: u32| {
            img[at..at + 4].copy_from_slice(&v.to_le_bytes())
        };
        put32(&mut image, 0x10, 1);
        put32(&mut image, 0x10 + 16, 0x40);
        put32(&mut image, 0x40, 0x80);
        put32(&mut image, 0x44, 0xA0);
        put32(&mut image, 0x48, 0x8000_0007);
        image[0x82..0x82 + 14].copy_from_slice(b"WsCreateError\0");
        image[0xA2..0xA2 + 12].copy_from_slice(b"WsFreeError\0");
        let base = image.as_ptr() as usize;
        let got = unsafe { super::delay_import_names(base, image.len(), base + 0x10, true) };
        assert_eq!(
            got,
            Some(vec![
                "WsCreateError".into(),
                "WsFreeError".into(),
                "#7".into()
            ])
        );
        // INT hors de l'image : rien.
        put32(&mut image, 0x10 + 16, 0x1000);
        let base = image.as_ptr() as usize;
        assert!(
            unsafe { super::delay_import_names(base, image.len(), base + 0x10, true) }.is_none()
        );
    }
    #[test]
    fn chargement_differe_nomme_la_dll() {
        // DelayLoadInfo x86 (36 octets) : szDll à +12, dlp à +16/+20,
        // dwLastError à +32.
        // Chaînes et structure sous 4 Gio, comme dans un processus x86.
        let low = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                4096,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                -1,
                0,
            )
        };
        assert_ne!(low, libc::MAP_FAILED);
        let base = low as usize;
        assert!(base + 4096 <= u32::MAX as usize);
        let dll = b"absente.dll\0";
        let func = b"Fonction\0";
        unsafe {
            std::ptr::copy_nonoverlapping(dll.as_ptr(), (base + 256) as *mut u8, dll.len());
            std::ptr::copy_nonoverlapping(func.as_ptr(), (base + 512) as *mut u8, func.len());
            let x86 = base as *mut u32;
            *x86 = 36;
            *x86.add(3) = (base + 256) as u32;
            *x86.add(4) = 1;
            *x86.add(5) = (base + 512) as u32;
            *x86.add(8) = 126;
        }
        let got = unsafe { super::delay_load_failure(0xC06D_007E, &[base], true) };
        assert_eq!(
            got.as_deref(),
            Some("« absente.dll », fonction « Fonction », erreur 126")
        );
        unsafe { libc::munmap(low, 4096) };
        // x64 (72 octets) : szDll à +24, dlp à +32/+40, dwLastError à +64.
        let mut x64 = [0usize; 9];
        x64[0] = 72;
        x64[3] = dll.as_ptr() as usize;
        x64[4] = 0;
        x64[5] = 12;
        x64[8] = 127;
        let got =
            unsafe { super::delay_load_failure(0xC06D_007F, &[x64.as_ptr() as usize], false) };
        assert_eq!(
            got.as_deref(),
            Some("« absente.dll », ordinal 12, erreur 127")
        );
        // Taille inattendue ou autre code : rien.
        x64[0] = 40;
        assert!(
            unsafe { super::delay_load_failure(0xC06D_007F, &[x64.as_ptr() as usize], false) }
                .is_none()
        );
        assert!(unsafe { super::delay_load_failure(0xC000_0005, &[0], false) }.is_none());
    }
    /// Teams (#2202) : WerSetFlags puis WerGetFlags rendent S_OK et les drapeaux.
    #[test]
    fn drapeaux_wer_2202() {
        unsafe {
            assert_eq!(
                super::wer_get_flags(usize::MAX, std::ptr::null_mut()),
                0x80004003u32 as i32
            );
            assert_eq!(super::wer_set_flags(4), 0);
            let mut f = 0xFFFF_FFFFu32;
            assert_eq!(super::wer_get_flags(usize::MAX, &mut f), 0);
            assert_eq!(f, 4);
            assert_eq!(super::wer_set_flags(0), 0);
            assert_eq!(super::wer_get_flags(usize::MAX, &mut f), 0);
            assert_eq!(f, 0);
        }
    }

    /// Steam, utility storage (#1999) : BIOS ou UEFI selon le démarrage.
    #[test]
    fn type_de_micrologiciel() {
        unsafe {
            let mut t = 0u32;
            assert_eq!(super::get_firmware_type(&mut t), 1);
            let attendu = if std::path::Path::new("/sys/firmware/efi").is_dir() {
                2
            } else {
                1
            };
            assert_eq!(t, attendu);
        }
    }

    /// Spotify et Acrobat (#1832) : noms de paquet et réponse sans paquet.
    #[test]
    fn noms_de_paquet_appmodel() {
        unsafe {
            let w = |t: &str| t.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
            let mut len = 0u32;
            assert_eq!(
                super::get_package_full_name(1234, &mut len, std::ptr::null_mut()),
                super::APPMODEL_ERROR_NO_PACKAGE
            );
            let full = w("Contoso.App_1.2.3.4_x64__8wekyb3d8bbwe");
            let mut buf = [0u16; 128];
            len = 128;
            assert_eq!(
                super::package_family_name_from_full_name(
                    full.as_ptr(),
                    &mut len,
                    buf.as_mut_ptr()
                ),
                0
            );
            assert_eq!(
                String::from_utf16_lossy(&buf[..len as usize - 1]),
                "Contoso.App_8wekyb3d8bbwe"
            );
            let (mut nl, mut pl) = (128u32, 128u32);
            let mut pbuf = [0u16; 128];
            let family = w("Contoso.App_8wekyb3d8bbwe");
            assert_eq!(
                super::package_name_and_publisher_id_from_family_name(
                    family.as_ptr(),
                    &mut nl,
                    buf.as_mut_ptr(),
                    &mut pl,
                    pbuf.as_mut_ptr()
                ),
                0
            );
            assert_eq!(
                String::from_utf16_lossy(&pbuf[..pl as usize - 1]),
                "8wekyb3d8bbwe"
            );
            let mut id = vec![0u8; 512];
            len = 512;
            assert_eq!(
                super::package_id_from_full_name(full.as_ptr(), 0, &mut len, id.as_mut_ptr()),
                0
            );
            assert_eq!((id.as_ptr().add(4) as *const u32).read_unaligned(), 9);
            assert_eq!(
                (id.as_ptr().add(8) as *const u64).read_unaligned(),
                1 << 48 | 2 << 32 | 3 << 16 | 4
            );
            assert_eq!((id.as_ptr().add(24) as *const usize).read_unaligned(), 0);
            let mut r = 1usize;
            assert_eq!(
                super::open_package_info_by_full_name(full.as_ptr(), 0, &mut r),
                1168
            );
            assert_eq!(r, 0);
        }
    }

    #[test]
    fn hresult_win32_donne_le_texte_du_code_contenu() {
        assert_eq!(system_message(0x8007_0005), system_message(5));
        assert!(system_message(0x8007_010B).is_some());
        assert_eq!(system_message(0x8000_1234), None);
    }

    use super::*;

    #[test]
    fn instructions_sse4_et_avx512_suivent_cpuid() {
        // #1195 : chaque constante répond comme CPUID, présente ou non.
        for (pf, name) in [
            (36u32, "ssse3"),
            (37, "sse4.1"),
            (38, "sse4.2"),
            (41, "avx512f"),
        ] {
            let cpu = match name {
                "ssse3" => std::arch::is_x86_feature_detected!("ssse3"),
                "sse4.1" => std::arch::is_x86_feature_detected!("sse4.1"),
                "sse4.2" => std::arch::is_x86_feature_detected!("sse4.2"),
                _ => std::arch::is_x86_feature_detected!("avx512f"),
            };
            assert_eq!(is_processor_feature_present(pf), cpu as i32, "{name}");
        }
        // Numéro inconnu : absent.
        assert_eq!(is_processor_feature_present(999), 0);
    }

    #[test]
    fn texte_de_debogage_accepte() {
        unsafe {
            output_debug_string_a(std::ptr::null());
            output_debug_string_w(std::ptr::null());
            output_debug_string_a(b"crashpad: dump ok\n\0".as_ptr());
            let w: Vec<u16> = "Claude\n".encode_utf16().chain(Some(0)).collect();
            output_debug_string_w(w.as_ptr());
        }
    }

    #[test]
    fn error_mode_has_process_state_sticky_alignment_and_thread_isolation() {
        struct Restore(u32);
        impl Drop for Restore {
            fn drop(&mut self) {
                ERROR_MODE.store(self.0, Ordering::SeqCst);
            }
        }
        let _restore = Restore(get_error_mode());
        set_error_mode(1);
        assert_eq!(set_error_mode(5), 1);
        assert_eq!(set_error_mode(0), 5);
        assert_eq!(get_error_mode(), 4);
        let previous_thread = THREAD_ERROR_MODE.with(|mode| mode.replace(None));
        let mut previous = 99;
        assert_eq!(unsafe { set_thread_error_mode(2, &mut previous) }, 1);
        assert_eq!(previous, 4);
        assert_eq!(get_thread_error_mode(), 2);
        assert_eq!(
            std::thread::spawn(|| get_thread_error_mode())
                .join()
                .unwrap(),
            4
        );
        assert_eq!(unsafe { set_thread_error_mode(4, std::ptr::null_mut()) }, 0);
        assert_eq!(get_thread_error_mode(), 2);
        THREAD_ERROR_MODE.with(|mode| mode.set(previous_thread));
    }

    #[test]
    fn bloc_d_environnement_double_zero() {
        std::env::set_var("WINLUX_BLOC_TEST", "oui");
        unsafe {
            let p = get_environment_strings_w();
            let mut found = false;
            let mut at = 0;
            loop {
                let n = crate::printf::wide_len(p.add(at));
                if n == 0 {
                    break;
                }
                if crate::dlls::wstr(p.add(at)) == "WINLUX_BLOC_TEST=oui" {
                    found = true;
                }
                at += n + 1;
            }
            assert!(found);
            assert_eq!(free_environment_strings_w(p), 1);
        }
    }

    #[test]
    fn chemin_final_d_un_handle_et_wow64() {
        let dir = std::env::temp_dir().join(format!("winlux-final-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hostfxr.dll");
        std::fs::write(&file, b"MZ").unwrap();
        let win = crate::paths::to_windows(&file);
        let w: Vec<u16> = win.encode_utf16().chain([0]).collect();
        unsafe {
            let h = crate::dlls::kernel32::create_file_w(w.as_ptr(), 0x8000_0000, 1, 0, 3, 0x80, 0);
            assert_ne!(h, usize::MAX);
            let need = get_final_path_name_by_handle_w(h, std::ptr::null_mut(), 0, 0);
            let mut buf = vec![0u16; need as usize];
            let n = get_final_path_name_by_handle_w(h, buf.as_mut_ptr(), need, 0);
            assert_eq!(n + 1, need);
            let got = crate::dlls::wstr(buf.as_ptr());
            assert!(got.starts_with("\\\\?\\"), "{got}");
            assert!(got.ends_with("hostfxr.dll"), "{got}");
            crate::dlls::kernel32::close_handle(h);
            let mut wow = 7;
            assert_eq!(is_wow64_process(0, &mut wow), 1);
            assert_eq!(wow, 0);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn politique_d_initialisation_des_fils_3096() {
        let mut policy = 7u32;
        unsafe {
            // GetCurrentProcessToken() vaut le pseudo-handle -4.
            assert_eq!(
                app_policy_get_thread_initialization_type(-4isize as usize, &mut policy),
                0
            );
            assert_eq!(policy, 0, "AppPolicyThreadInitializationType_None");
            assert_eq!(
                app_policy_get_thread_initialization_type(0, &mut policy),
                87
            );
            assert_eq!(
                app_policy_get_thread_initialization_type(-4isize as usize, std::ptr::null_mut()),
                87
            );
        }
        assert!(crate::dlls::builtins()
            .iter()
            .find(|b| b.name == "kernel32")
            .expect("kernel32 intégrée")
            .exports
            .contains_key("AppPolicyGetThreadInitializationType"));
    }

    #[test]
    fn pas_de_paquet_msix() {
        let mut len = 0u32;
        unsafe {
            assert_eq!(
                get_current_package_id(&mut len, std::ptr::null_mut()),
                15700
            );
            assert_eq!(
                get_current_package_id(std::ptr::null_mut(), std::ptr::null_mut()),
                87
            );
            assert_eq!(
                get_current_package_full_name(&mut len, std::ptr::null_mut()),
                15700
            );
        }
    }

    #[test]
    fn filtre_d_exception_et_pages_de_code() {
        let old = set_unhandled_exception_filter(0x1234);
        assert_eq!(set_unhandled_exception_filter(old), 0x1234);
        assert_eq!(set_console_output_cp(12345), 0);
    }

    #[test]
    fn chaines_lstr_et_messages() {
        unsafe {
            let mut buf = [0u8; 16];
            lstrcpy_a(buf.as_mut_ptr(), b"Win\0".as_ptr());
            lstrcat_a(buf.as_mut_ptr(), b"lux\0".as_ptr());
            assert_eq!(lstrlen_a(buf.as_ptr()), 6);
            assert_eq!(lstrcmpi_a(buf.as_ptr(), b"WINLUX\0".as_ptr()), 0);
            let mut msg = [0u16; 128];
            let n = format_message_w(
                FORMAT_MESSAGE_FROM_SYSTEM,
                0,
                2,
                0,
                msg.as_mut_ptr(),
                128,
                0,
            );
            assert!(n > 0);
            assert!(crate::dlls::wstr(msg.as_ptr()).starts_with("Fichier introuvable"));
            // #1820 : LANG_ENGLISH demandé (libuv) → texte anglais, en ASCII.
            let mut ansi = [0u8; 128];
            let n = format_message_a(
                FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
                0,
                126,
                0x0409,
                ansi.as_mut_ptr(),
                128,
                0,
            );
            assert!(n > 0);
            let text = crate::dlls::cstr(ansi.as_ptr());
            assert!(text.starts_with("Library (DLL) not found"), "{text}");
            assert!(ansi[..n as usize].is_ascii());
        }
    }

    /// #1798 : table de messages d'un module (RT_MESSAGETABLE), en deux
    /// blocs, un texte UTF-16 et un texte ANSI, complétés par des zéros.
    #[test]
    fn table_de_messages() {
        fn entry(text: &str, unicode: bool) -> Vec<u8> {
            let mut body: Vec<u8> = if unicode {
                text.encode_utf16().flat_map(u16::to_le_bytes).collect()
            } else {
                text.as_bytes().to_vec()
            };
            while (body.len() + 4) % 4 != 0 || body.last() != Some(&0) {
                body.push(0);
            }
            let mut e = ((body.len() + 4) as u16).to_le_bytes().to_vec();
            e.extend_from_slice(&(unicode as u16).to_le_bytes());
            e.extend(body);
            e
        }
        let mut entries = entry("Bienvenue %1\r\n", true);
        entries.extend(entry("Suivant", true));
        let third = entries.len();
        entries.extend(entry("Annuler", false));
        let head = 4 + 2 * 12;
        let mut t = 2u32.to_le_bytes().to_vec();
        for (low, high, off) in [(0x1270u32, 0x1271u32, 0usize), (0x12c8, 0x12c8, third)] {
            t.extend_from_slice(&low.to_le_bytes());
            t.extend_from_slice(&high.to_le_bytes());
            t.extend_from_slice(&((head + off) as u32).to_le_bytes());
        }
        t.extend(entries);
        assert_eq!(
            super::message_from_table(&t, 0x1270).as_deref(),
            Some("Bienvenue %1\r\n")
        );
        assert_eq!(
            super::message_from_table(&t, 0x1271).as_deref(),
            Some("Suivant")
        );
        assert_eq!(
            super::message_from_table(&t, 0x12c8).as_deref(),
            Some("Annuler")
        );
        assert_eq!(super::message_from_table(&t, 0x1272), None);
        assert_eq!(super::message_from_table(&t[..10], 0x1270), None);
        // Module sans table, sans FROM_SYSTEM : ERROR_MR_MID_NOT_FOUND.
        let _teb = crate::process::test_teb();
        unsafe {
            let mut out = 0usize;
            let n = format_message_w(
                0x800 | FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_IGNORE_INSERTS,
                0,
                0x1270,
                0,
                (&mut out as *mut usize).cast(),
                0,
                0,
            );
            assert_eq!(n, 0);
            assert_eq!(crate::process::last_error(), 317);
        }
    }

    /// #1838 : un HRESULT de COM a un texte, sinon il est écrit en
    /// hexadécimal (et non « Erreur Windows 2147647517 »).
    #[test]
    fn messages_des_hresult() {
        unsafe {
            for (code, lang, debut) in [
                (0x8002_801Du32, 0u32, "Bibliothèque de types non inscrite"),
                (0x8004_0154, 0, "Classe non inscrite"),
                (0x8000_1234, 0, "Erreur Windows 0x80001234"),
                // #1842 : en anglais aussi (LANG_ENGLISH demandé).
                (0x8002_801D, 0x0409, "Type library not registered"),
                (0x8004_0154, 0x0409, "Class not registered"),
                (0x8000_1234, 0x0409, "Windows error 0x80001234"),
            ] {
                let mut msg = [0u16; 128];
                let n = format_message_w(
                    FORMAT_MESSAGE_FROM_SYSTEM,
                    0,
                    code,
                    lang,
                    msg.as_mut_ptr(),
                    128,
                    0,
                );
                assert!(n > 0);
                let texte = crate::dlls::wstr(msg.as_ptr());
                assert!(texte.starts_with(debut), "{code:#x} : {texte}");
            }
        }
    }

    /// Arguments d'insertion en tableau ou en `va_list *`, en cases de 8
    /// octets (x64) ou de 4 (programme 32 bits, Setup.exe des vcredist 2010).
    #[test]
    fn arguments_d_insertion_selon_l_architecture() {
        unsafe {
            let tab64: [usize; 2] = [0x1111, 0x2222];
            let a = tab64.as_ptr() as usize;
            assert_eq!(
                insert_arg_sized(a, 2, FORMAT_MESSAGE_ARGUMENT_ARRAY, false),
                Some(0x2222)
            );
            let va64 = a;
            let pva64 = &va64 as *const usize as usize;
            assert_eq!(insert_arg_sized(pva64, 1, 0, false), Some(0x1111));
            let tab32: [u32; 3] = [0x0a, 0x0b, 0x0c];
            let b = tab32.as_ptr() as usize;
            assert_eq!(
                insert_arg_sized(b, 3, FORMAT_MESSAGE_ARGUMENT_ARRAY, true),
                Some(0x0c)
            );
            // va_list 32 bits : un pointeur de 4 octets vers les cases.
            let va32: [u32; 2] = [b as u32, 0xdead_beef];
            if b <= u32::MAX as usize {
                assert_eq!(
                    insert_arg_sized(va32.as_ptr() as usize, 2, 0, true),
                    Some(0x0b)
                );
            }
            assert_eq!(insert_arg_sized(0, 1, 0, true), None);
        }
    }

    #[test]
    fn output_debug_string_garde_les_derniers_messages() {
        // La file globale est commune à tous les tests : le test n'y vérifie
        // que ses propres lignes, marquées (#2666).
        let id = format!("{}-{:?}", std::process::id(), std::thread::current().id());
        let premiere = format!("qt.qpa.plugin: Could not load {id}");
        let w: Vec<u16> = format!("{premiere}\r\n")
            .encode_utf16()
            .chain([0])
            .collect();
        unsafe { output_debug_string_w(w.as_ptr()) };
        let deuxieme = format!("deuxieme {id}\0");
        unsafe { output_debug_string_a(deuxieme.as_ptr()) };
        let deuxieme = deuxieme.trim_end_matches('\0').to_string();
        let tail: Vec<String> = crate::dlls::lock(&DEBUG_TAIL).iter().cloned().collect();
        assert!(tail.contains(&premiere), "{tail:?}");
        assert!(tail.contains(&deuxieme), "{tail:?}");
        print_debug_tail();
        let tail: Vec<String> = crate::dlls::lock(&DEBUG_TAIL).iter().cloned().collect();
        assert!(!tail.contains(&premiere) && !tail.contains(&deuxieme));
        // File bornée, sur une file à soi : les 20 dernières restent.
        let mut locale = std::collections::VecDeque::new();
        for n in 0..DEBUG_TAIL_LEN + 5 {
            push_tail(&mut locale, format!("m{n}"));
        }
        assert_eq!(locale.len(), DEBUG_TAIL_LEN);
        assert_eq!(locale.front().map(String::as_str), Some("m5"));
        assert_eq!(
            locale.back().cloned(),
            Some(format!("m{}", DEBUG_TAIL_LEN + 4))
        );
    }
}
