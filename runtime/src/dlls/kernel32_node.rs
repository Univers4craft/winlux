//! Fonctions de kernel32/ntdll demandées par les runtimes JavaScript
//! compilés pour Windows (Bun, Node.js/libuv), et en premier lieu par
//! l'exécutable Windows de Claude Code (`claude.exe`, un binaire Bun).
//!
//! Chaque fonction suit la documentation publique de Microsoft et
//! s'appuie sur l'équivalent Linux : futex pour WaitOnAddress, la pile
//! décrite dans le TEB pour GetCurrentThreadStackLimits, etc.
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

/// TEB->DeallocationStack : bas de la réservation de la pile.
const TEB_DEALLOCATION_STACK: usize = 0x1478;

/// `GetCurrentThreadStackLimits(PULONG_PTR low, PULONG_PTR high)`.
/// JavaScriptCore borne sa pile avec ces valeurs : des zéros lui font
/// croire à un débordement de pile immédiat.
pub unsafe extern "win64" fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize) {
    let teb = crate::process::teb();
    let (mut lo, mut hi) = (0usize, 0usize);
    if teb != 0 {
        hi = *((teb + crate::process::TEB_STACK_BASE) as *const usize);
        lo = *((teb + TEB_DEALLOCATION_STACK) as *const usize);
        if lo == 0 {
            lo = *((teb + crate::process::TEB_STACK_LIMIT) as *const usize);
        }
    }
    if hi == 0 {
        // Pas de TEB : on décrit la pile pthread courante.
        let mut attr: libc::pthread_attr_t = std::mem::zeroed();
        let (mut addr, mut size) = (std::ptr::null_mut(), 0usize);
        if libc::pthread_getattr_np(libc::pthread_self(), &mut attr) == 0 {
            libc::pthread_attr_getstack(&attr, &mut addr, &mut size);
            libc::pthread_attr_destroy(&mut attr);
        }
        lo = addr as usize;
        hi = lo + size;
    }
    if !low.is_null() {
        *low = lo;
    }
    if !high.is_null() {
        *high = hi;
    }
}

/// `DebugBreak` : lève EXCEPTION_BREAKPOINT comme sous Windows. Sans
/// débogueur, le gestionnaire de plantage de Winlux la rapporte.
pub unsafe extern "win64" fn DebugBreak() {
    eprintln!("winlux: le programme a appelé DebugBreak (point d'arrêt explicite)");
    std::arch::asm!("int3");
}

// ---- WaitOnAddress / WakeByAddress* (synch-l1-2-0) -----------------------

fn futex_word(addr: usize) -> (usize, u32, u32) {
    // Le futex Linux travaille sur des mots de 32 bits alignés ; on attend
    // sur le mot qui contient l'adresse, et on compare la valeur exacte
    // (1, 2, 4 ou 8 octets) avant chaque attente.
    let word = addr & !3;
    (word, (addr - word) as u32, 0)
}

unsafe fn same_value(addr: usize, compare: usize, size: usize) -> bool {
    match size {
        1 => *(addr as *const u8) == *(compare as *const u8),
        2 => (addr as *const u16).read_unaligned() == (compare as *const u16).read_unaligned(),
        4 => (addr as *const u32).read_unaligned() == (compare as *const u32).read_unaligned(),
        8 => (addr as *const u64).read_unaligned() == (compare as *const u64).read_unaligned(),
        _ => false,
    }
}

/// `WaitOnAddress(addr, compare, size, ms)` : TRUE au réveil, FALSE avec
/// ERROR_TIMEOUT à l'expiration. Les réveils parasites sont permis par la
/// documentation (l'appelant revérifie toujours sa condition).
pub unsafe extern "win64" fn WaitOnAddress(
    addr: usize,
    compare: usize,
    size: usize,
    ms: u32,
) -> i32 {
    if addr == 0 || compare == 0 || !matches!(size, 1 | 2 | 4 | 8) {
        crate::process::set_last_error(87);
        return 0;
    }
    if !same_value(addr, compare, size) {
        return 1;
    }
    let (word, _, _) = futex_word(addr);
    let current = (*(word as *const AtomicU32)).load(Ordering::SeqCst);
    // Revérifie après la lecture du mot pour ne pas rater un changement.
    if !same_value(addr, compare, size) {
        return 1;
    }
    // Trace des fils : une attente sans délai sur WaitOnAddress est d'abord
    // bornée à 5 s, notée si elle dure, puis reprise sans délai (#430). Un
    // réveil sans changement est permis à l'appelant, qui revérifie.
    if ms == u32::MAX && crate::dlls::fil_trace::active() {
        let limit = crate::dlls::fil_trace::LONG_WAIT;
        let ts = libc::timespec {
            tv_sec: limit.as_secs() as libc::time_t,
            tv_nsec: 0,
        };
        let start = std::time::Instant::now();
        let rc = libc::syscall(
            libc::SYS_futex,
            word as *const u32,
            libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
            current,
            &ts as *const libc::timespec,
        );
        if !(rc != 0 && *libc::__errno_location() == libc::ETIMEDOUT) {
            return 1;
        }
        let what = format!("WaitOnAddress 0x{addr:x} ({size} octets)");
        crate::dlls::fil_trace::note_long_wait(&what);
        let current = (*(word as *const AtomicU32)).load(Ordering::SeqCst);
        if same_value(addr, compare, size) {
            libc::syscall(
                libc::SYS_futex,
                word as *const u32,
                libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
                current,
                std::ptr::null::<libc::timespec>(),
            );
        }
        crate::dlls::fil_trace::note_long_wait_end(&what, start.elapsed());
        return 1;
    }
    let ts;
    let tsp = if ms == u32::MAX {
        std::ptr::null()
    } else {
        ts = libc::timespec {
            tv_sec: (ms / 1000) as libc::time_t,
            tv_nsec: ((ms % 1000) as libc::c_long) * 1_000_000,
        };
        &ts as *const libc::timespec
    };
    let rc = libc::syscall(
        libc::SYS_futex,
        word as *const u32,
        libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
        current,
        tsp,
    );
    if rc != 0 && *libc::__errno_location() == libc::ETIMEDOUT {
        crate::process::set_last_error(1460); // ERROR_TIMEOUT
        return 0;
    }
    1
}

unsafe fn wake(addr: usize, count: i32) {
    if addr == 0 {
        return;
    }
    let (word, _, _) = futex_word(addr);
    libc::syscall(
        libc::SYS_futex,
        word as *const u32,
        libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG,
        count,
    );
}

pub unsafe extern "win64" fn WakeByAddressSingle(addr: usize) {
    // Plusieurs adresses peuvent partager un mot de 32 bits : réveiller
    // tous les attentifs de ce mot reste correct (réveils parasites admis).
    wake(addr, i32::MAX);
}
pub unsafe extern "win64" fn WakeByAddressAll(addr: usize) {
    wake(addr, i32::MAX);
}

/// `RtlWaitOnAddress(addr, compare, size, PLARGE_INTEGER timeout)` :
/// NTSTATUS, délai NT (négatif = relatif en unités de 100 ns, NULL = infini).
pub unsafe extern "win64" fn RtlWaitOnAddress(
    addr: usize,
    compare: usize,
    size: usize,
    timeout: *const i64,
) -> u32 {
    let ms = if timeout.is_null() {
        u32::MAX
    } else {
        let t = *timeout;
        if t < 0 {
            ((-t) / 10_000).min(u32::MAX as i64 - 1) as u32
        } else {
            0
        }
    };
    if WaitOnAddress(addr, compare, size, ms) != 0 {
        0
    } else {
        0x102 // STATUS_TIMEOUT
    }
}

// ---- Mémoire --------------------------------------------------------------

/// `VirtualUnlock` : comme sous Windows, déverrouiller des pages qui ne
/// sont pas verrouillées échoue avec ERROR_NOT_LOCKED. JavaScriptCore s'en
/// sert après MEM_RESET pour rendre des pages au système : on les libère
/// réellement avec madvise(MADV_DONTNEED) n'est pas sûr (contenu perdu
/// alors que l'appelant peut les relire) ; on se contente du code d'erreur.
pub unsafe extern "win64" fn VirtualUnlock(addr: usize, size: usize) -> i32 {
    if addr != 0 && size != 0 && libc::munlock(addr as *const c_void, size) == 0 {
        return 1;
    }
    crate::process::set_last_error(158); // ERROR_NOT_LOCKED
    0
}

// ---- Fichiers -------------------------------------------------------------

const FSCTL_GET_REPARSE_POINT: u32 = 0x0009_00A8;

/// `DeviceIoControl` : appareils virtuels des pilotes constructeurs
/// (vdev.rs), rapports HID, FSCTL_GET_REPARSE_POINT (cible d'un lien
/// symbolique), volumes et disques (devio.rs).
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn DeviceIoControl(
    h: usize,
    code: u32,
    inb: *const u8,
    inl: u32,
    outb: *mut u8,
    outl: u32,
    returned: *mut u32,
    ov: *mut c_void,
) -> i32 {
    use crate::dlls::devio;
    if !returned.is_null() {
        *returned = 0;
    }
    // Fin immédiate : OVERLAPPED.Internal / InternalHigh, puis l'événement.
    let finish = |n: u32, status: usize| {
        if !returned.is_null() {
            *returned = n;
        }
        if !ov.is_null() {
            (ov as *mut usize).write(status);
            (ov as *mut usize).add(1).write(n as usize);
            let ev = (ov as *const usize).add(3).read();
            if ev != 0 {
                crate::dlls::kernel32::set_event(ev);
            }
        }
    };
    // Appareil virtuel d'un pilote constructeur (#1533).
    if let Some(r) =
        crate::dlls::vdev::device_io_control(h, code, inb, inl, outb, outl, returned, ov)
    {
        return r;
    }
    // Rapports HID par code de contrôle (hidapi, outils de manettes).
    match code {
        devio::IOCTL_HID_GET_FEATURE | devio::IOCTL_HID_GET_INPUT_REPORT => {
            let f = if code == devio::IOCTL_HID_GET_FEATURE {
                crate::dlls::hid::HidD_GetFeature
            } else {
                crate::dlls::hid::HidD_GetInputReport
            };
            if f(h, outb, outl) == 0 {
                return 0;
            }
            finish(outl, 0);
            return 1;
        }
        devio::IOCTL_HID_SET_FEATURE | devio::IOCTL_HID_SET_OUTPUT_REPORT => {
            let f = if code == devio::IOCTL_HID_SET_FEATURE {
                crate::dlls::hid::HidD_SetFeature
            } else {
                crate::dlls::hid::HidD_SetOutputReport
            };
            if f(h, inb as *mut u8, inl) == 0 {
                return 0;
            }
            finish(0, 0);
            return 1;
        }
        _ => {}
    }
    let Some(fd) = crate::dlls::kernel32::fd_of_handle(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if code == FSCTL_GET_REPARSE_POINT {
        let mut iosb = [0u64; 2];
        let st = crate::dlls::ntdll_file::reparse_point_of_fd(
            fd,
            outb,
            outl,
            iosb.as_mut_ptr() as *mut c_void,
        );
        if st == 0 {
            finish(iosb[1] as u32, 0);
            return 1;
        }
        crate::process::set_last_error(if st == 0xC000_0023 { 122 } else { 4390 });
        return 0;
    }
    let input = if inb.is_null() || inl == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(inb, inl as usize)
    };
    let (data, error) = match devio::control(fd, code, input, outl as usize) {
        devio::Reply::Data(d) => (d, 0),
        devio::Reply::Header(d) => (d, devio::header_error(code)),
        devio::Reply::Error(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    if data.len() > outl as usize || (!data.is_empty() && outb.is_null()) {
        crate::process::set_last_error(devio::ERROR_BUFFER);
        return 0;
    }
    if !data.is_empty() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), outb, data.len());
    }
    if error != 0 {
        // ERROR_MORE_DATA : réponse partielle, STATUS_BUFFER_OVERFLOW.
        finish(data.len() as u32, 0x8000_0005);
        crate::process::set_last_error(error);
        return 0;
    }
    finish(data.len() as u32, 0);
    crate::process::set_last_error(0);
    1
}

/// `ReOpenFile` : nouveau handle sur le même fichier, éventuellement en
/// mode asynchrone (FILE_FLAG_OVERLAPPED), utilisé par libuv pour ses tubes.
pub unsafe extern "win64" fn ReOpenFile(h: usize, _access: u32, _share: u32, flags: u32) -> usize {
    let h = crate::dlls::kernel32::canon_std(h);
    let copy = match h as isize {
        -12..=-10 => {
            let fd = libc::fcntl((-(h as isize) - 10) as i32, libc::F_DUPFD_CLOEXEC, 3);
            if fd < 0 {
                None
            } else {
                Some(crate::dlls::kernel32::insert_file(
                    std::os::unix::io::FromRawFd::from_raw_fd(fd),
                ))
            }
        }
        _ => crate::dlls::kernel32::duplicate_handle_impl(h),
    };
    match copy {
        Some(n) => {
            if flags & 0x4000_0000 != 0 {
                crate::dlls::kernel32::mark_overlapped_handle(n);
            }
            n
        }
        None => {
            crate::process::set_last_error(6);
            usize::MAX
        }
    }
}

/// `SetFileCompletionNotificationModes` : pris en charge pour les sockets
/// (libuv rend sinon ERROR_INVALID_FUNCTION à Node, « connect EISDIR »,
/// #1155). Pour un fichier ou un tube, libuv accepte ERROR_INVALID_FUNCTION
/// et continue sans.
pub unsafe extern "win64" fn SetFileCompletionNotificationModes(h: usize, flags: u8) -> i32 {
    if crate::dlls::ws2_32::set_completion_modes(h, flags) {
        return 1;
    }
    // \Device\Afd : mio y pose FILE_SKIP_SET_EVENT_ON_HANDLE ; les
    // sondages ne signalent de toute façon pas le handle (#1766).
    if crate::dlls::afd::is_afd(h) {
        return 1;
    }
    crate::process::set_last_error(1);
    0
}

/// CancelSynchronousIo : interrompt la lecture synchrone de tube en attente
/// dans le fil désigné, qui échoue avec ERROR_OPERATION_ABORTED ; sans
/// lecture en attente, ERROR_NOT_FOUND (#644).
pub unsafe extern "win64" fn CancelSynchronousIo(thread: usize) -> i32 {
    let tid = if thread == usize::MAX - 1 {
        crate::dlls::kernel32::get_current_thread_id()
    } else {
        match crate::dlls::kernel32::thread_id_of_handle(thread) {
            Some(t) => t,
            None => {
                crate::process::set_last_error(6);
                return 0;
            }
        }
    };
    if crate::dlls::kernel32::cancel_sync_pipe_wait(tid) {
        return 1;
    }
    crate::process::set_last_error(1168); // ERROR_NOT_FOUND
    0
}

/// `LockFileEx` / `UnlockFileEx` : verrous de plage POSIX (fcntl).
pub unsafe extern "win64" fn LockFileEx(
    h: usize,
    flags: u32,
    _reserved: u32,
    len_lo: u32,
    len_hi: u32,
    ov: *mut c_void,
) -> i32 {
    file_lock(h, flags, len_lo, len_hi, ov, true)
}
pub unsafe extern "win64" fn UnlockFileEx(
    h: usize,
    _reserved: u32,
    len_lo: u32,
    len_hi: u32,
    ov: *mut c_void,
) -> i32 {
    file_lock(h, 0, len_lo, len_hi, ov, false)
}
unsafe fn file_lock(
    h: usize,
    flags: u32,
    len_lo: u32,
    len_hi: u32,
    ov: *mut c_void,
    lock: bool,
) -> i32 {
    let Some(fd) = crate::dlls::kernel32::fd_of_handle(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let offset = if ov.is_null() {
        0
    } else {
        let lo = (ov as *const u32).add(4).read() as u64;
        let hi = (ov as *const u32).add(5).read() as u64;
        (hi << 32) | lo
    };
    let len = ((len_hi as u64) << 32) | len_lo as u64;
    let mut fl: libc::flock = std::mem::zeroed();
    fl.l_type = if !lock {
        libc::F_UNLCK
    } else if flags & 2 != 0 {
        libc::F_WRLCK
    } else {
        libc::F_RDLCK
    } as i16;
    fl.l_whence = libc::SEEK_SET as i16;
    fl.l_start = offset.min(i64::MAX as u64) as i64;
    fl.l_len = if len >= i64::MAX as u64 {
        0
    } else {
        len as i64
    };
    let cmd = if lock && flags & 1 == 0 {
        libc::F_OFD_SETLKW
    } else {
        libc::F_OFD_SETLK
    };
    if libc::fcntl(fd, cmd, &fl) != 0 {
        let e = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        if e == libc::EBADF && lock && flags & 2 != 0 {
            // Verrou exclusif sur un fichier ouvert en lecture seule :
            // Windows l'accepte, POSIX non ; on prend un verrou partagé.
            fl.l_type = libc::F_RDLCK as i16;
            if libc::fcntl(fd, cmd, &fl) == 0 {
                return 1;
            }
        }
        crate::process::set_last_error(if lock { 33 } else { 158 }); // LOCK_VIOLATION / NOT_LOCKED
        return 0;
    }
    if !ov.is_null() {
        (ov as *mut usize).write(0);
    }
    1
}

/// `SetFileInformationByHandle` : classes Win32 → classes NT équivalentes.
pub unsafe extern "win64" fn SetFileInformationByHandle(
    h: usize,
    class: u32,
    buf: *const u8,
    len: u32,
) -> i32 {
    let nt = match class {
        0 => 4,   // FileBasicInfo
        3 => 10,  // FileRenameInfo
        4 => 13,  // FileDispositionInfo
        5 => 19,  // FileAllocationInfo
        6 => 20,  // FileEndOfFileInfo
        21 => 64, // FileDispositionInfoEx
        22 => 65, // FileRenameInfoEx
        _ => {
            crate::process::set_last_error(87);
            return 0;
        }
    };
    let mut iosb = [0u64; 2];
    let st = crate::dlls::ntdll_file::NtSetInformationFile(
        h,
        iosb.as_mut_ptr() as *mut c_void,
        buf,
        len,
        nt,
    );
    if st != 0 {
        crate::process::set_last_error(crate::dlls::ntdll::rtl_nt_status_to_dos_error(st as i32));
        return 0;
    }
    1
}

pub unsafe extern "win64" fn CreateDirectoryExW(
    _template: *const u16,
    path: *const u16,
    sa: usize,
) -> i32 {
    crate::dlls::kernel32::create_directory_w(path, sa)
}

pub unsafe extern "win64" fn GetDiskFreeSpaceW(
    root: *const u16,
    sectors_per_cluster: *mut u32,
    bytes_per_sector: *mut u32,
    free_clusters: *mut u32,
    total_clusters: *mut u32,
) -> i32 {
    let path = if root.is_null() {
        "C:\\".to_string()
    } else {
        crate::dlls::wstr(root)
    };
    let Some((avail, total, _)) = crate::dlls::kernel32::disk_free(&path) else {
        crate::process::set_last_error(3);
        return 0;
    };
    let cluster = 4096u64;
    let put = |p: *mut u32, v: u64| {
        if !p.is_null() {
            *p = v.min(u32::MAX as u64) as u32;
        }
    };
    put(sectors_per_cluster, 8);
    put(bytes_per_sector, 512);
    put(free_clusters, avail / cluster);
    put(total_clusters, total / cluster);
    1
}
pub unsafe extern "win64" fn GetDiskFreeSpaceA(
    root: *const u8,
    spc: *mut u32,
    bps: *mut u32,
    free: *mut u32,
    total: *mut u32,
) -> i32 {
    let w: Vec<u16> = if root.is_null() {
        vec![0]
    } else {
        crate::dlls::cstr(root)
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    };
    GetDiskFreeSpaceW(
        if root.is_null() {
            std::ptr::null()
        } else {
            w.as_ptr()
        },
        spc,
        bps,
        free,
        total,
    )
}

// ---- Attentes enregistrées et file de travail ------------------------------

/// État d'une attente enregistrée. L'annulation et le début d'un rappel se
/// font sous le même verrou : après `UnregisterWait(Ex)`, aucun rappel qui
/// n'avait pas commencé ne part plus (#852 : Chromium libère l'objet
/// surveillé juste après et le rappel tardif lisait un pointeur nul).
#[derive(Default)]
struct WaitState {
    cancelled: bool,
    /// Un rappel est en cours sur le thread d'attente.
    running: bool,
    thread: Option<std::thread::ThreadId>,
    /// Objet attendu (trace des longues attentes, #430).
    object: usize,
}

/// Attentes inscrites par RegisterWaitForSingleObject encore actives :
/// (identifiant, objet attendu). Pour la trace des longues attentes (#430).
pub(crate) fn registered_wait_objects() -> Vec<(usize, usize)> {
    let waits = crate::dlls::lock(&WAITS);
    let mut out: Vec<(usize, usize)> = waits
        .iter()
        .flat_map(|m| m.iter())
        .filter_map(|(id, w)| {
            let s = crate::dlls::lock(&w.state);
            (!s.cancelled).then_some((*id, s.object))
        })
        .collect();
    out.sort_unstable();
    out
}

#[derive(Default)]
struct RegisteredWait {
    state: std::sync::Mutex<WaitState>,
    idle: std::sync::Condvar,
}

impl RegisteredWait {
    fn cancelled(&self) -> bool {
        crate::dlls::lock(&self.state).cancelled
    }

    /// Attend la fin du rappel en cours, sauf depuis ce rappel lui-même.
    fn wait_idle(&self) {
        let mut s = crate::dlls::lock(&self.state);
        if s.thread == Some(std::thread::current().id()) {
            return;
        }
        while s.running {
            s = self
                .idle
                .wait(s)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

static WAITS: std::sync::Mutex<
    Option<std::collections::HashMap<usize, std::sync::Arc<RegisteredWait>>>,
> = std::sync::Mutex::new(None);
static NEXT_WAIT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0x5741_0000);

/// Un thread Winlux prêt à exécuter du code Windows (TEB, GS). Son TEB et
/// ses blocs TLS sont libérés à la fin : Chromium enregistre et retire des
/// centaines d'attentes par seconde, et chacune laissait sinon ses
/// mappages derrière elle (#1361).
pub(super) fn spawn_windows_thread(f: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            crate::process::init_thread();
            f();
            crate::process::free_current_teb();
        })
        .is_ok()
}

/// `RegisterWaitForSingleObject` : libuv l'utilise pour apprendre la fin
/// de chaque processus enfant. Un thread attend l'objet puis appelle
/// `callback(context, timed_out)`.
pub unsafe extern "win64" fn RegisterWaitForSingleObject(
    out: *mut usize,
    object: usize,
    callback: usize,
    context: usize,
    ms: u32,
    flags: u32,
) -> i32 {
    if out.is_null() || callback == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let id = NEXT_WAIT.fetch_add(4, Ordering::Relaxed);
    let w = std::sync::Arc::new(RegisteredWait::default());
    crate::dlls::lock(&w.state).object = object;
    crate::dlls::lock(&WAITS)
        .get_or_insert_with(std::collections::HashMap::new)
        .insert(id, w.clone());
    let once = flags & 0x8 != 0; // WT_EXECUTEONLYONCE
    let ok = spawn_windows_thread(move || {
        crate::dlls::lock(&w.state).thread = Some(std::thread::current().id());
        let cb: extern "win64" fn(usize, u8) = std::mem::transmute(callback);
        loop {
            // Attente par tranches pour pouvoir être annulée.
            let mut waited = 0u32;
            let result = loop {
                if w.cancelled() {
                    break None;
                }
                let slice = if ms == u32::MAX {
                    100
                } else {
                    (ms - waited).min(100)
                };
                let r = crate::dlls::kernel32::wait_for_single_object(object, slice);
                if r != 0x102 {
                    break Some(r);
                }
                waited = waited.saturating_add(slice);
                if ms != u32::MAX && waited >= ms {
                    break Some(0x102);
                }
            };
            let Some(r) = result else { break };
            if r == u32::MAX {
                crate::dlls::fil_trace::note_iocp(format_args!(
                    "attente inscrite 0x{id:x} sur 0x{object:x} : attente en échec, rappel jamais appelé"
                ));
                break;
            }
            {
                let mut s = crate::dlls::lock(&w.state);
                if s.cancelled {
                    break;
                }
                s.running = true;
            }
            crate::dlls::fil_trace::note_iocp(format_args!(
                "attente inscrite 0x{id:x} sur 0x{object:x} ({}) : rappel{}",
                crate::dlls::kernel32::describe_handle(object),
                if r == 0x102 { " (délai écoulé)" } else { "" }
            ));
            cb(context, (r == 0x102) as u8);
            let cancelled = {
                let mut s = crate::dlls::lock(&w.state);
                s.running = false;
                s.cancelled
            };
            w.idle.notify_all();
            if once || cancelled {
                break;
            }
        }
    });
    if !ok {
        crate::dlls::lock(&WAITS).as_mut().map(|m| m.remove(&id));
        crate::process::set_last_error(8);
        return 0;
    }
    *out = id;
    1
}

unsafe fn unregister(id: usize, completion: usize) -> i32 {
    let Some(w) = crate::dlls::lock(&WAITS)
        .as_mut()
        .and_then(|m| m.remove(&id))
    else {
        crate::process::set_last_error(6);
        return 0;
    };
    let running = {
        let mut s = crate::dlls::lock(&w.state);
        s.cancelled = true;
        s.running
    };
    if completion == usize::MAX {
        // INVALID_HANDLE_VALUE : attendre la fin d'un rappel en cours.
        w.wait_idle();
    } else if completion != 0 {
        // L'événement est signalé quand plus aucun rappel ne tourne.
        if running {
            let signaled = spawn_windows_thread(move || {
                w.wait_idle();
                crate::dlls::kernel32::set_event(completion);
            });
            if !signaled {
                crate::dlls::kernel32::set_event(completion);
            }
        } else {
            crate::dlls::kernel32::set_event(completion);
        }
    }
    1
}
pub unsafe extern "win64" fn UnregisterWait(id: usize) -> i32 {
    unregister(id, 0)
}
pub unsafe extern "win64" fn UnregisterWaitEx(id: usize, completion: usize) -> i32 {
    unregister(id, completion)
}

/// `QueueUserWorkItem(fn, context, flags)`.
pub unsafe extern "win64" fn QueueUserWorkItem(func: usize, context: usize, _flags: u32) -> i32 {
    if func == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let ok = spawn_windows_thread(move || {
        let f: extern "win64" fn(usize) -> u32 = std::mem::transmute(func);
        f(context);
    });
    if !ok {
        crate::process::set_last_error(8);
        return 0;
    }
    1
}

/// FindVolumeClose : la recherche de volumes n'a rien à libérer.
pub unsafe extern "win64" fn find_volume_close(_find: usize) -> i32 {
    1
}

// ---- Processus -----------------------------------------------------------

pub unsafe extern "win64" fn ProcessIdToSessionId(_pid: u32, session: *mut u32) -> i32 {
    if session.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    *session = 1;
    1
}

/// PROCESS_MEMORY_COUNTERS(_EX) depuis /proc/self/status.
pub unsafe extern "win64" fn K32GetProcessMemoryInfo(
    _process: usize,
    counters: *mut u8,
    cb: u32,
) -> i32 {
    if counters.is_null() || cb < 72 {
        crate::process::set_last_error(122);
        return 0;
    }
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let field = |name: &str| -> usize {
        status
            .lines()
            .find(|l| l.starts_with(name))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
            * 1024
    };
    let (rss, peak, vm) = (field("VmRSS:"), field("VmHWM:"), field("VmSize:"));
    std::ptr::write_bytes(counters, 0, cb as usize);
    let put = |off: usize, v: usize| (counters.add(off) as *mut usize).write_unaligned(v);
    (counters as *mut u32).write_unaligned(cb.min(80));
    put(8, peak); // PeakWorkingSetSize
    put(16, rss); // WorkingSetSize
    put(56, vm); // PagefileUsage
    put(64, vm); // PeakPagefileUsage
    if cb >= 80 {
        put(72, vm); // PrivateUsage
    }
    1
}

pub unsafe extern "win64" fn GetProcessIoCounters(_process: usize, counters: *mut u8) -> i32 {
    if counters.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    std::ptr::write_bytes(counters, 0, 48);
    let io = std::fs::read_to_string("/proc/self/io").unwrap_or_default();
    let get = |k: &str| {
        io.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let put = |off: usize, v: u64| (counters.add(off) as *mut u64).write_unaligned(v);
    put(0, get("syscr:"));
    put(8, get("syscw:"));
    put(24, get("rchar:"));
    put(32, get("wchar:"));
    1
}

/// Instantané des processus (CreateToolhelp32Snapshot / Process32*W) lu
/// dans /proc : sert à retrouver et terminer l'arbre des processus enfants.
struct Snapshot {
    procs: Vec<(u32, u32, u32, String)>, // pid, ppid, threads, nom
    pos: usize,
}
static SNAPSHOTS: std::sync::Mutex<Option<std::collections::HashMap<usize, Snapshot>>> =
    std::sync::Mutex::new(None);
static NEXT_SNAP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0x534E_0000);

/// Un processus vu dans /proc, sous son nom Windows.
pub(crate) struct ProcessRecord {
    pub pid: u32,
    pub ppid: u32,
    /// Identifiants des fils (/proc/PID/task).
    pub threads: Vec<u32>,
    /// « PaintDotNet.exe » pour un programme lancé par Winlux, sinon le nom
    /// Linux suivi de « .exe ».
    pub name: String,
    /// Départ, temps utilisateur et noyau, en tops d'horloge depuis le
    /// démarrage (/proc/PID/stat).
    pub start_ticks: u64,
    pub user_ticks: u64,
    pub kernel_ticks: u64,
    pub virtual_bytes: u64,
    pub resident_bytes: u64,
}

/// Nom Windows d'un processus : pour un processus Winlux (même exécutable
/// que le nôtre), le fichier .exe passé en premier argument.
fn windows_name(pid: u32, comm: &str, runtime: Option<&std::path::Path>) -> String {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
    if exe.is_some() && exe.as_deref() == runtime {
        if let Ok(cmdline) = std::fs::read(format!("/proc/{pid}/cmdline")) {
            if let Some(arg) = cmdline.split(|b| *b == 0).nth(1) {
                let arg = String::from_utf8_lossy(arg);
                let file = arg.rsplit(['/', '\\']).next().unwrap_or("");
                if !arg.starts_with("--") && !file.is_empty() {
                    return file.to_string();
                }
            }
        }
    }
    if comm.to_ascii_lowercase().ends_with(".exe") {
        comm.to_string()
    } else {
        format!("{comm}.exe")
    }
}

/// Processus du système, lus dans /proc (Toolhelp, NtQuerySystemInformation).
pub(crate) fn system_processes() -> Vec<ProcessRecord> {
    let runtime = std::fs::read_link("/proc/self/exe").ok();
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as u64;
    let mut procs = Vec::new();
    let Ok(rd) = std::fs::read_dir("/proc") else {
        return procs;
    };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else {
            continue;
        };
        let comm = &stat[open + 1..close];
        // Champs après « (comm) » : état (0), ppid (1), utime (11), stime
        // (12), num_threads (17), starttime (19), vsize (20), rss (21).
        let rest: Vec<&str> = stat[close + 1..].split_whitespace().collect();
        let num = |k: usize| rest.get(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let mut threads: Vec<u32> = std::fs::read_dir(format!("/proc/{pid}/task"))
            .map(|t| {
                t.flatten()
                    .filter_map(|t| t.file_name().to_str().and_then(|n| n.parse().ok()))
                    .collect()
            })
            .unwrap_or_default();
        if threads.is_empty() {
            threads.push(pid);
        }
        threads.sort_unstable();
        procs.push(ProcessRecord {
            pid,
            ppid: num(1) as u32,
            threads,
            name: windows_name(pid, comm, runtime.as_deref()),
            start_ticks: num(19),
            user_ticks: num(11),
            kernel_ticks: num(12),
            virtual_bytes: num(20),
            resident_bytes: num(21) * page,
        });
    }
    procs.sort_by_key(|p| p.pid);
    procs
}

pub unsafe extern "win64" fn CreateToolhelp32Snapshot(flags: u32, _pid: u32) -> usize {
    if flags & 0x2 == 0 {
        // Seuls les processus (TH32CS_SNAPPROCESS) sont décrits.
        crate::process::set_last_error(50);
        return usize::MAX;
    }
    let procs = system_processes()
        .into_iter()
        .map(|p| (p.pid, p.ppid, p.threads.len() as u32, p.name))
        .collect();
    let id = NEXT_SNAP.fetch_add(4, Ordering::Relaxed);
    crate::dlls::lock(&SNAPSHOTS)
        .get_or_insert_with(std::collections::HashMap::new)
        .insert(id, Snapshot { procs, pos: 0 });
    id
}

unsafe fn process_entry(snap: usize, entry: *mut u8, first: bool) -> i32 {
    let mut g = crate::dlls::lock(&SNAPSHOTS);
    let Some(s) = g.as_mut().and_then(|m| m.get_mut(&snap)) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if first {
        s.pos = 0;
    }
    if entry.is_null() || (entry as *const u32).read_unaligned() < 304 {
        crate::process::set_last_error(24); // ERROR_BAD_LENGTH
        return 0;
    }
    let Some((pid, ppid, threads, name)) = s.procs.get(s.pos).cloned() else {
        crate::process::set_last_error(18); // ERROR_NO_MORE_FILES
        return 0;
    };
    s.pos += 1;
    // PROCESSENTRY32W : dwSize, cntUsage, th32ProcessID, th32DefaultHeapID,
    // th32ModuleID, cntThreads, th32ParentProcessID, pcPriClassBase,
    // dwFlags, szExeFile[260].
    std::ptr::write_bytes(entry.add(4), 0, 300);
    (entry.add(8) as *mut u32).write_unaligned(pid);
    (entry.add(28) as *mut u32).write_unaligned(threads);
    (entry.add(32) as *mut u32).write_unaligned(ppid);
    (entry.add(36) as *mut i32).write_unaligned(8);
    let w: Vec<u16> = name.encode_utf16().take(259).collect();
    std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, entry.add(44), w.len() * 2);
    1
}
pub unsafe extern "win64" fn Process32FirstW(snap: usize, entry: *mut u8) -> i32 {
    process_entry(snap, entry, true)
}
pub unsafe extern "win64" fn Process32NextW(snap: usize, entry: *mut u8) -> i32 {
    process_entry(snap, entry, false)
}
/// Fermeture d'un instantané (appelée par CloseHandle).
pub(crate) fn close_snapshot(h: usize) -> bool {
    crate::dlls::lock(&SNAPSHOTS)
        .as_mut()
        .is_some_and(|m| m.remove(&h).is_some())
}

pub unsafe extern "win64" fn GetThreadDescription(_thread: usize, out: *mut *mut u16) -> i32 {
    if out.is_null() {
        return 0x8007_0057u32 as i32;
    }
    let p = crate::dlls::kernel32_misc::local_alloc(0x40, 2) as *mut u16;
    *out = p;
    0
}

pub unsafe extern "win64" fn NeedCurrentDirectoryForExePathW(_name: *const u16) -> i32 {
    1
}

/// `GetComputerNameExW` : nom d'hôte Linux pour tous les formats (pas de
/// domaine Active Directory).
pub unsafe extern "win64" fn GetComputerNameExW(kind: u32, buf: *mut u16, size: *mut u32) -> i32 {
    if size.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let name = match kind {
        2 | 6 => String::new(), // DnsDomain / PhysicalDnsDomain
        _ => crate::dlls::kernel32::get_hostname_string(),
    };
    let w: Vec<u16> = name.encode_utf16().collect();
    if buf.is_null() || (*size as usize) <= w.len() {
        *size = w.len() as u32 + 1;
        crate::process::set_last_error(234); // ERROR_MORE_DATA
        return 0;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, w.len());
    *buf.add(w.len()) = 0;
    *size = w.len() as u32;
    1
}

pub unsafe extern "win64" fn HeapCompact(_heap: usize, _flags: u32) -> usize {
    1 << 20
}
pub unsafe extern "win64" fn HeapQueryInformation(
    _heap: usize,
    class: u32,
    info: *mut u32,
    len: usize,
    ret: *mut usize,
) -> i32 {
    if class != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if !ret.is_null() {
        *ret = 4;
    }
    if info.is_null() || len < 4 {
        crate::process::set_last_error(24);
        return 0;
    }
    *info = 2; // tas à faible fragmentation
    1
}

/// `GetNamedPipeClientProcessId` / `GetNamedPipeServerProcessId` : le pid
/// du processus à l'autre bout du tube (sdk-api). Nos tubes sont des
/// sockets Unix : SO_PEERCRED donne le processus qui s'est connecté (client
/// d'un autre processus) ou celui qui a créé la paire (instance locale ou
/// cédée à un enfant). Crashpad refusait chaque enfant de Chromium, qui
/// recevait le pid du gestionnaire lui-même (#3230).
pub unsafe extern "win64" fn GetNamedPipeProcessId(pipe: usize, pid: *mut u32) -> i32 {
    if pid.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    *pid = crate::dlls::kernel32::fd_of_handle(pipe)
        .and_then(peer_pid)
        .unwrap_or_else(|| libc::getpid() as u32);
    1
}

/// Pid du processus à l'autre bout d'une socket Unix.
fn peer_pid(fd: i32) -> Option<u32> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY : cred et len sont à nous et de la bonne taille.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    (rc == 0 && cred.pid > 0).then_some(cred.pid as u32)
}

pub unsafe extern "win64" fn fail_not_supported() -> i32 {
    crate::process::set_last_error(50);
    0
}
pub unsafe extern "win64" fn fail_no_more_files() -> usize {
    crate::process::set_last_error(18);
    usize::MAX
}

/// `ProcThreadAttributeList` : liste maison (en-tête « WLXA », capacité,
/// nombre, puis triplets attribut/valeur/taille). CreateProcess y lit la
/// pseudo-console (PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE) et les handles
/// hérités (PROC_THREAD_ATTRIBUTE_HANDLE_LIST) ; les autres attributs
/// (parent…) sont gardés et ignorés.
const ATTRIBUTE_MAGIC: u32 = 0x4158_4C57; // « WLXA »
const ATTRIBUTE_ENTRY: usize = 24;
pub const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
pub const PROC_THREAD_ATTRIBUTE_HANDLE_LIST: usize = 0x0002_0002;

fn attribute_list_size(count: u32) -> usize {
    16 + (count.max(1) as usize) * ATTRIBUTE_ENTRY
}

pub unsafe extern "win64" fn InitializeProcThreadAttributeList(
    list: *mut u8,
    count: u32,
    _flags: u32,
    size: *mut usize,
) -> i32 {
    if size.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let needed = attribute_list_size(count).max(64);
    if list.is_null() || *size < needed {
        *size = needed;
        crate::process::set_last_error(122);
        return 0;
    }
    std::ptr::write_bytes(list, 0, needed);
    let capacity = ((needed - 16) / ATTRIBUTE_ENTRY) as u32;
    std::ptr::write_unaligned(list as *mut u32, ATTRIBUTE_MAGIC);
    std::ptr::write_unaligned(list.add(4) as *mut u32, capacity);
    1
}
pub unsafe extern "win64" fn UpdateProcThreadAttribute(
    list: usize,
    _flags: u32,
    attr: usize,
    value: usize,
    size: usize,
    _prev: usize,
    _ret: usize,
) -> i32 {
    let list = list as *mut u8;
    if list.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    if std::ptr::read_unaligned(list as *const u32) != ATTRIBUTE_MAGIC {
        crate::process::set_last_error(87);
        return 0;
    }
    let capacity = std::ptr::read_unaligned(list.add(4) as *const u32);
    let used = std::ptr::read_unaligned(list.add(8) as *const u32);
    if used >= capacity {
        crate::process::set_last_error(122);
        return 0;
    }
    // PSEUDOCONSOLE : la valeur est le HPCON lui-même ; ailleurs un pointeur.
    let entry = list.add(16 + used as usize * ATTRIBUTE_ENTRY);
    std::ptr::write_unaligned(entry as *mut usize, attr);
    std::ptr::write_unaligned(entry.add(8) as *mut usize, value);
    std::ptr::write_unaligned(entry.add(16) as *mut usize, size);
    std::ptr::write_unaligned(list.add(8) as *mut u32, used + 1);
    1
}

/// (valeur, taille) d'un attribut d'une liste remplie par UpdateProcThreadAttribute.
unsafe fn attribute_entry(list: usize, attr: usize) -> Option<(usize, usize)> {
    let list = list as *const u8;
    if list.is_null() || std::ptr::read_unaligned(list as *const u32) != ATTRIBUTE_MAGIC {
        return None;
    }
    let used = std::ptr::read_unaligned(list.add(8) as *const u32) as usize;
    (0..used).find_map(|index| {
        let entry = list.add(16 + index * ATTRIBUTE_ENTRY);
        (std::ptr::read_unaligned(entry as *const usize) == attr).then(|| {
            (
                std::ptr::read_unaligned(entry.add(8) as *const usize),
                std::ptr::read_unaligned(entry.add(16) as *const usize),
            )
        })
    })
}

/// Valeur d'un attribut d'une liste remplie par UpdateProcThreadAttribute.
pub(crate) unsafe fn proc_thread_attribute(list: usize, attr: usize) -> Option<usize> {
    attribute_entry(list, attr).map(|(value, _)| value)
}

/// Handles de `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`, s'il y en a.
pub(crate) unsafe fn attribute_handle_list(list: usize) -> Option<Vec<usize>> {
    let (ptr, size) = attribute_entry(list, PROC_THREAD_ATTRIBUTE_HANDLE_LIST)?;
    let n = size / 8;
    if ptr == 0 || n > 4096 {
        return None;
    }
    Some(
        (0..n)
            .map(|i| std::ptr::read_unaligned((ptr + i * 8) as *const usize))
            .collect(),
    )
}
pub unsafe extern "win64" fn DeleteProcThreadAttributeList(_list: usize) {}

pub unsafe extern "win64" fn FreeLibraryAndExitThread(module: usize, code: u32) {
    crate::dlls::kernel32::free_library(module);
    crate::dlls::kernel32::exit_current_thread(code);
}

/// `GenerateConsoleCtrlEvent(CTRL_C/CTRL_BREAK, groupe)`.
pub unsafe extern "win64" fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32 {
    let sig = if event == 0 {
        libc::SIGINT
    } else {
        libc::SIGQUIT
    };
    let target = if group == 0 { 0 } else { -(group as i32) };
    (libc::kill(target, sig) == 0) as i32
}

// ---------- Fonctions encore importées par Claude Code (Bun) ----------

/// `GetModuleHandleExA` : comme la variante W.
pub unsafe extern "win64" fn GetModuleHandleExA(
    flags: u32,
    module: *const u8,
    out: *mut usize,
) -> i32 {
    if flags & 4 != 0 || module.is_null() {
        return crate::dlls::kernel32::get_module_handle_ex_w(flags, module as *const u16, out);
    }
    let w: Vec<u16> = crate::dlls::cstr(module)
        .encode_utf16()
        .chain(Some(0))
        .collect();
    crate::dlls::kernel32::get_module_handle_ex_w(flags, w.as_ptr(), out)
}

fn is_current_process(h: usize) -> bool {
    h == usize::MAX || crate::dlls::kernel32::is_current_process_handle(h)
}

/// `K32EnumProcessModules` (processus courant) : base de chaque module.
pub unsafe extern "win64" fn K32EnumProcessModules(
    process: usize,
    modules: *mut usize,
    cb: u32,
    needed: *mut u32,
) -> i32 {
    if !is_current_process(process) {
        crate::process::set_last_error(5);
        return 0;
    }
    let list = crate::loader::list_modules();
    // HMODULE de 4 octets pour un programme x86 : une case de 8 octets
    // donnait au programme la liste « base, 0, base, 0… » (#763, WinSCP).
    let size = crate::wow32::pointer_size();
    if !needed.is_null() {
        *needed = (list.len() * size) as u32;
    }
    if !modules.is_null() {
        for (i, m) in list.iter().take(cb as usize / size).enumerate() {
            crate::wow32::write_ptr(modules as usize + i * size, m.base);
        }
    }
    1
}

unsafe fn copy_wide(text: &str, buf: *mut u16, size: u32) -> u32 {
    if buf.is_null() || size == 0 {
        crate::process::set_last_error(122);
        return 0;
    }
    let w: Vec<u16> = text.encode_utf16().collect();
    let n = w.len().min(size as usize - 1);
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, n);
    *buf.add(n) = 0;
    n as u32
}

/// `K32GetModuleBaseNameW(processus, module, tampon, taille)`.
pub unsafe extern "win64" fn K32GetModuleBaseNameW(
    process: usize,
    module: usize,
    buf: *mut u16,
    size: u32,
) -> u32 {
    if !is_current_process(process) {
        crate::process::set_last_error(5);
        return 0;
    }
    let m = if module == 0 {
        crate::loader::main_module()
    } else {
        crate::loader::find_module_by_addr(module)
    };
    match m {
        Some(m) => copy_wide(&m.name, buf, size),
        None => {
            crate::process::set_last_error(126);
            0
        }
    }
}

/// `K32GetModuleFileNameExW(processus, module, tampon, taille)`.
pub unsafe extern "win64" fn K32GetModuleFileNameExW(
    process: usize,
    module: usize,
    buf: *mut u16,
    size: u32,
) -> u32 {
    if !is_current_process(process) {
        crate::process::set_last_error(5);
        return 0;
    }
    crate::dlls::kernel32::get_module_file_name_w(module, buf, size)
}

/// `GetNamedPipeHandleStateA` : tube en mode octets, bloquant, une instance.
pub unsafe extern "win64" fn GetNamedPipeHandleStateA(
    _pipe: usize,
    state: *mut u32,
    instances: *mut u32,
    max_collection: *mut u32,
    timeout: *mut u32,
    user: *mut u8,
    user_size: u32,
) -> i32 {
    for (p, v) in [
        (state, 0u32),
        (instances, 1),
        (max_collection, 0),
        (timeout, 0),
    ] {
        if !p.is_null() {
            *p = v;
        }
    }
    if !user.is_null() && user_size > 0 {
        *user = 0;
    }
    1
}

static CONSOLE_TITLE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// `GetConsoleTitleW(tampon, taille)`.
pub unsafe extern "win64" fn GetConsoleTitleW(buf: *mut u16, size: u32) -> u32 {
    let t = crate::dlls::lock(&CONSOLE_TITLE).clone();
    let t = if t.is_empty() {
        "Winlux".to_string()
    } else {
        t
    };
    copy_wide(&t, buf, size)
}

/// `FreeResource` : obsolète, ne fait rien et rend FALSE comme Windows.
pub extern "win64" fn FreeResource(_h: usize) -> i32 {
    0
}

/// `RtlFillMemory(destination, longueur, octet)`.
pub unsafe extern "win64" fn RtlFillMemory(dest: *mut u8, len: usize, fill: u8) {
    if !dest.is_null() {
        std::ptr::write_bytes(dest, fill, len);
    }
}

/// `RtlZeroMemory(Destination, Length)` : met `Length` octets à zéro
/// (Learn, « RtlZeroMemory macro ») (#3349).
pub unsafe extern "win64" fn RtlZeroMemory(dest: *mut u8, len: usize) {
    if !dest.is_null() {
        std::ptr::write_bytes(dest, 0, len);
    }
}

/// `RtlSecureZeroMemory(ptr, cnt)` : comme RtlZeroMemory, sans que
/// l'écriture puisse être retirée par l'optimiseur ; rend `ptr` (Learn,
/// « RtlSecureZeroMemory function ») (#3349).
pub unsafe extern "win64" fn RtlSecureZeroMemory(dest: *mut u8, len: usize) -> *mut u8 {
    if !dest.is_null() {
        for i in 0..len {
            std::ptr::write_volatile(dest.add(i), 0);
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
    dest
}

/// `RtlCopyMemory(Destination, Source, Length)` (Learn, « RtlCopyMemory
/// macro ») : les zones ne doivent pas se chevaucher ; une copie qui
/// tolère le chevauchement reste correcte dans ce cas (#3349).
pub unsafe extern "win64" fn RtlCopyMemory(dest: *mut u8, src: *const u8, len: usize) {
    if len != 0 && !dest.is_null() && !src.is_null() {
        std::ptr::copy(src, dest, len);
    }
}

/// `RtlMoveMemory(Destination, Source, Length)` : copie qui accepte des
/// zones qui se chevauchent (Learn, « RtlMoveMemory function ») (#3349).
pub unsafe extern "win64" fn RtlMoveMemory(dest: *mut u8, src: *const u8, len: usize) {
    if len != 0 && !dest.is_null() && !src.is_null() {
        std::ptr::copy(src, dest, len);
    }
}

/// `RtlCompareMemory(Source1, Source2, Length)` : nombre d'octets égaux
/// depuis le début, jusqu'à la première différence ; `Length` si tout est
/// égal (Learn, « RtlCompareMemory function ») (#3349).
pub unsafe extern "win64" fn RtlCompareMemory(a: *const u8, b: *const u8, len: usize) -> usize {
    if len == 0 || a.is_null() || b.is_null() {
        return 0;
    }
    (0..len).take_while(|&i| *a.add(i) == *b.add(i)).count()
}

/// `RtlCaptureStackBackTrace` : pas de pile remontée (0 trame), ce que
/// les appelants (diagnostics) acceptent.
pub unsafe extern "win64" fn RtlCaptureStackBackTrace(
    _skip: u32,
    _count: u32,
    _frames: *mut usize,
    hash: *mut u32,
) -> u16 {
    if !hash.is_null() {
        *hash = 0;
    }
    0
}

/// Objets du noyau sans équivalent : STATUS_NOT_SUPPORTED.
pub extern "win64" fn nt_not_supported() -> u32 {
    0xC000_00BB
}

pub fn kernel32_exports() -> crate::dlls::Exports {
    crate::exports! {
        "GetCurrentThreadStackLimits" => fn GetCurrentThreadStackLimits,
        "DebugBreak" => fn DebugBreak,
        "WaitOnAddress" => fn WaitOnAddress,
        "WakeByAddressSingle" => fn WakeByAddressSingle,
        "WakeByAddressAll" => fn WakeByAddressAll,
        "VirtualUnlock" => fn VirtualUnlock,
        "DeviceIoControl" => fn DeviceIoControl,
        "ReOpenFile" => fn ReOpenFile,
        "SetFileCompletionNotificationModes" => fn SetFileCompletionNotificationModes,
        "CancelSynchronousIo" => fn CancelSynchronousIo,
        "LockFileEx" => fn LockFileEx,
        "UnlockFileEx" => fn UnlockFileEx,
        "SetFileInformationByHandle" => fn SetFileInformationByHandle,
        "CreateDirectoryExW" => fn CreateDirectoryExW,
        "GetDiskFreeSpaceW" => fn GetDiskFreeSpaceW,
        "GetDiskFreeSpaceA" => fn GetDiskFreeSpaceA,
        "RegisterWaitForSingleObject" => fn RegisterWaitForSingleObject,
        "UnregisterWait" => fn UnregisterWait,
        "UnregisterWaitEx" => fn UnregisterWaitEx,
        "QueueUserWorkItem" => fn QueueUserWorkItem,
        "CreateTimerQueue" => fn super::timer_queue::create_timer_queue,
        "CreateTimerQueueTimer" => fn super::timer_queue::create_timer_queue_timer,
        "SetTimerQueueTimer" => fn super::timer_queue::set_timer_queue_timer,
        "ChangeTimerQueueTimer" => fn super::timer_queue::change_timer_queue_timer,
        "DeleteTimerQueueTimer" => fn super::timer_queue::delete_timer_queue_timer,
        "CancelTimerQueueTimer" => fn super::timer_queue::cancel_timer_queue_timer,
        "DeleteTimerQueueEx" => fn super::timer_queue::delete_timer_queue_ex,
        "DeleteTimerQueue" => fn super::timer_queue::delete_timer_queue,
        "CreateJobObjectW" => fn super::jobs::create_job_object_w,
        "CreateJobObjectA" => fn super::jobs::create_job_object_a,
        "AssignProcessToJobObject" => fn super::jobs::assign_process_to_job_object,
        "SetInformationJobObject" => fn super::jobs::set_information_job_object,
        "ProcessIdToSessionId" => fn ProcessIdToSessionId,
        "K32GetProcessMemoryInfo" => fn K32GetProcessMemoryInfo,
        "GetProcessMemoryInfo" => fn K32GetProcessMemoryInfo,
        "GetProcessIoCounters" => fn GetProcessIoCounters,
        "CreateToolhelp32Snapshot" => fn CreateToolhelp32Snapshot,
        "Process32FirstW" => fn Process32FirstW,
        "Process32NextW" => fn Process32NextW,
        "GetThreadDescription" => fn GetThreadDescription,
        "NeedCurrentDirectoryForExePathW" => fn NeedCurrentDirectoryForExePathW,
        "GetComputerNameExW" => fn GetComputerNameExW,
        "HeapCompact" => fn HeapCompact,
        "HeapQueryInformation" => fn HeapQueryInformation,
        "GetNamedPipeClientProcessId" => fn GetNamedPipeProcessId,
        "GetNamedPipeServerProcessId" => fn GetNamedPipeProcessId,
        "InitializeProcThreadAttributeList" => fn InitializeProcThreadAttributeList,
        "UpdateProcThreadAttribute" => fn UpdateProcThreadAttribute,
        "DeleteProcThreadAttributeList" => fn DeleteProcThreadAttributeList,
        "FreeLibraryAndExitThread" => fn FreeLibraryAndExitThread,
        "GenerateConsoleCtrlEvent" => fn GenerateConsoleCtrlEvent,
        "ReadFileEx" => fn fail_not_supported,
        "WriteFileEx" => fn fail_not_supported,
        "OpenFileById" => fn fail_no_more_files,
        "FindFirstVolumeW" => fn fail_no_more_files,
        "FindNextVolumeW" => fn fail_not_supported,
        "FindVolumeClose" => fn find_volume_close,
        // Variantes ANSI et points de montage : aucun volume à parcourir
        // (Rufus les demande toutes au démarrage, #1059).
        "FindFirstVolumeA" => fn fail_no_more_files,
        "FindNextVolumeA" => fn fail_not_supported,
        "FindFirstVolumeMountPointA" => fn fail_no_more_files,
        "FindFirstVolumeMountPointW" => fn fail_no_more_files,
        "FindNextVolumeMountPointA" => fn fail_not_supported,
        "FindNextVolumeMountPointW" => fn fail_not_supported,
        "FindVolumeMountPointClose" => fn find_volume_close,
        "QueryDosDeviceW" => fn fail_not_supported,
        "WaitNamedPipeW" => fn crate::dlls::named_pipes::wait_named_pipe_w,
        "Thread32First" => fn fail_not_supported,
        "Thread32Next" => fn fail_not_supported,
        "OpenThread" => fn crate::dlls::kernel32::open_thread,
        "SuspendThread" => fn crate::dlls::kernel32::suspend_thread,
        "GetThreadContext" => fn crate::dlls::kernel32::get_thread_context,
        "BeginUpdateResourceW" => fn fail_not_supported,
        "UpdateResourceW" => fn fail_not_supported,
        "EndUpdateResourceW" => fn fail_not_supported,
        "GetModuleHandleExA" => fn GetModuleHandleExA,
        "K32EnumProcessModules" => fn K32EnumProcessModules,
        "EnumProcessModules" => fn K32EnumProcessModules,
        "K32GetModuleBaseNameW" => fn K32GetModuleBaseNameW,
        "K32GetModuleFileNameExW" => fn K32GetModuleFileNameExW,
        "GetNamedPipeHandleStateA" => fn GetNamedPipeHandleStateA,
        "GetNamedPipeHandleStateW" => fn GetNamedPipeHandleStateA,
        "GetConsoleTitleW" => fn GetConsoleTitleW,
        "FreeResource" => fn FreeResource,
        "RtlCaptureStackBackTrace" => fn RtlCaptureStackBackTrace,
    }
}

/// NtAdjustPrivilegesToken : comme AdjustTokenPrivileges, tous les
/// privilèges demandés sont accordés (STATUS_SUCCESS) (#1059, Rufus).
pub unsafe extern "win64" fn NtAdjustPrivilegesToken(
    _token: usize,
    _disable_all: u8,
    _new: usize,
    _len: u32,
    _prev: usize,
    ret: *mut u32,
) -> i32 {
    if !ret.is_null() {
        *ret = 0;
    }
    0
}

pub fn ntdll_exports() -> crate::dlls::Exports {
    crate::exports! {
        "NtAdjustPrivilegesToken" => fn NtAdjustPrivilegesToken,
        "RtlWaitOnAddress" => fn RtlWaitOnAddress,
        "RtlWakeAddressSingle" => fn WakeByAddressSingle,
        "RtlWakeAddressAll" => fn WakeByAddressAll,
        "DbgBreakPoint" => fn DebugBreak,
        "RtlFillMemory" => fn RtlFillMemory,
        "RtlZeroMemory" => fn RtlZeroMemory,
        "RtlSecureZeroMemory" => fn RtlSecureZeroMemory,
        "RtlCopyMemory" => fn RtlCopyMemory,
        "RtlMoveMemory" => fn RtlMoveMemory,
        "RtlCompareMemory" => fn RtlCompareMemory,
        // Même chemin qu'ExitProcess, qui réaligne la pile (#1059).
        "RtlExitUserProcess" => fn crate::dlls::kernel32::exit_process,
        "RtlCaptureStackBackTrace" => fn RtlCaptureStackBackTrace,
        "NtQuerySecurityObject" => fn nt_not_supported,
        "NtSetSecurityObject" => fn nt_not_supported,
        "NtOpenDirectoryObject" => fn crate::dlls::object_directory::nt_open_directory_object,
        "NtCreateNamedPipeFile" => fn nt_not_supported,
    }
}

#[cfg(test)]
mod fils_windows_tests {
    /// #3349 : les cinq Rtl*Memory que kernel32 exporte se résolvent par
    /// GetProcAddress et font ce que dit Learn.
    #[test]
    fn rtl_memoire_sur_kernel32_3349() {
        for n in [
            "RtlZeroMemory",
            "RtlSecureZeroMemory",
            "RtlCopyMemory",
            "RtlMoveMemory",
            "RtlCompareMemory",
        ] {
            assert!(crate::dlls::kernel32_proc(n, false).is_some(), "{n}");
        }
        let mut z = [7u8; 8];
        unsafe { super::RtlZeroMemory(z.as_mut_ptr(), 5) };
        assert_eq!(z, [0, 0, 0, 0, 0, 7, 7, 7]);
        let mut s = [9u8; 4];
        let p = s.as_mut_ptr();
        assert_eq!(unsafe { super::RtlSecureZeroMemory(p, 4) }, p);
        assert_eq!(s, [0; 4]);
        let src = [1u8, 2, 3, 4];
        let mut d = [0u8; 4];
        unsafe { super::RtlCopyMemory(d.as_mut_ptr(), src.as_ptr(), 4) };
        assert_eq!(d, src);
        let mut m = [1u8, 2, 3, 4, 5, 6];
        let mp = m.as_mut_ptr();
        unsafe { super::RtlMoveMemory(mp.add(2), mp, 4) };
        assert_eq!(m, [1, 2, 1, 2, 3, 4]);
        let a = [1u8, 2, 3, 4];
        let b = [1u8, 2, 9, 4];
        assert_eq!(
            unsafe { super::RtlCompareMemory(a.as_ptr(), b.as_ptr(), 4) },
            2
        );
        assert_eq!(
            unsafe { super::RtlCompareMemory(a.as_ptr(), a.as_ptr(), 4) },
            4
        );
        assert_eq!(
            unsafe { super::RtlCompareMemory(a.as_ptr(), b.as_ptr(), 0) },
            0
        );
    }

    /// Un thread de la réserve (RegisterWaitForSingleObject,
    /// QueueUserWorkItem, minuteries) rend son TEB en finissant (#1361).
    #[test]
    fn thread_de_reserve_libere_son_teb() {
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(super::spawn_windows_thread(move || {
            let tid = unsafe { libc::gettid() };
            let teb = crate::process::teb();
            tx.send((teb, tid, crate::process::teb_of_tid(tid) == Some(teb)))
                .unwrap();
        }));
        let (teb, tid, annuaire) = rx.recv().unwrap();
        assert_ne!(teb, 0);
        // Une fois libérée, l'adresse peut resservir aussitôt au TEB d'un
        // fil d'un autre test lancé en parallèle : on retient le premier
        // instant où elle n'est plus connue, sans la relire après (#1024).
        let fin = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut libere = false;
        while std::time::Instant::now() < fin {
            // L'annuaire relie le TEB à l'identifiant du fil : une adresse
            // reprise aussitôt par un autre fil n'y porte plus ce tid.
            let parti = if annuaire {
                crate::process::teb_of_tid(tid) != Some(teb)
            } else {
                !crate::process::teb_known(teb)
            };
            if parti {
                libere = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(libere, "TEB jamais libéré");
    }
}

#[cfg(test)]
mod pid_client_tube_tests {
    use std::os::fd::{AsRawFd, OwnedFd};

    /// #3230 : GetNamedPipeClientProcessId rend le pid du processus client,
    /// pas celui de l'appelant. Crashpad compare ce pid à celui que
    /// l'enfant déclare et coupait sinon la connexion (erreur 109).
    #[test]
    fn pid_du_client_d_un_tube_venu_d_un_autre_processus_3230() {
        let _teb = crate::process::test_teb();
        let dir = std::env::temp_dir().join(format!("winlux-3230-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        // Adresse préparée avant fork : l'enfant n'alloue rien.
        let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
        for (d, s) in addr.sun_path.iter_mut().zip(path.to_str().unwrap().bytes()) {
            *d = s as libc::c_char;
        }
        let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
        // SAFETY : l'enfant n'appelle que socket, connect, read et _exit.
        let child = unsafe { libc::fork() };
        assert!(child >= 0);
        if child == 0 {
            unsafe {
                let s = libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0);
                libc::connect(s, (&addr as *const libc::sockaddr_un).cast(), len);
                let mut b = [0u8; 1];
                libc::read(s, b.as_mut_ptr().cast(), 1);
                libc::_exit(0);
            }
        }
        let (stream, _) = listener.accept().unwrap();
        let h = crate::dlls::kernel32::insert_file(std::fs::File::from(OwnedFd::from(stream)));
        let mut pid = 0u32;
        assert_eq!(unsafe { super::GetNamedPipeProcessId(h, &mut pid) }, 1);
        assert_eq!(pid, child as u32, "pid du client");
        assert_ne!(pid, std::process::id());
        let fd = crate::dlls::kernel32::fd_of_handle(h).unwrap();
        unsafe {
            libc::write(fd, b"x".as_ptr().cast(), 1);
            libc::waitpid(child, std::ptr::null_mut(), 0);
        }
        // Instance locale : le client est ce processus.
        let server = crate::dlls::named_pipes::create(
            &format!("\\\\.\\pipe\\winlux-3230-{}", std::process::id()),
            3,
            6,
            1,
            0,
        );
        assert_ne!(server, usize::MAX);
        let mut pid = 0u32;
        assert_eq!(unsafe { super::GetNamedPipeProcessId(server, &mut pid) }, 1);
        assert_eq!(pid, std::process::id());
        let _ = listener.as_raw_fd();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests_attentes_inscrites_430 {
    unsafe extern "win64" fn rien(_: usize, _: u8) {}

    /// Une attente inscrite apparaît avec son objet, puis disparaît une fois
    /// retirée.
    #[test]
    fn attente_inscrite_listee_avec_son_objet() {
        let ev = unsafe { crate::dlls::kernel32::create_event_w(0, 1, 0, std::ptr::null()) };
        let mut id = 0usize;
        let ok = unsafe {
            super::RegisterWaitForSingleObject(&mut id, ev, rien as usize, 0, u32::MAX, 8)
        };
        assert_eq!(ok, 1);
        assert!(super::registered_wait_objects().contains(&(id, ev)));
        assert_eq!(unsafe { super::UnregisterWaitEx(id, usize::MAX) }, 1);
        assert!(!super::registered_wait_objects().contains(&(id, ev)));
        crate::dlls::kernel32::close_handle(ev);
    }
}
