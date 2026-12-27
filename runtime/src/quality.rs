#![allow(dead_code)]
//! Qualité et stabilisation : crash handler amélioré, journalisation
//! structurée et sauvegarde/restauration de session.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Journal structuré
// ---------------------------------------------------------------------------

const JOURNAL_RING_CAP: usize = 1000;
const FLUSH_THRESHOLD: usize = 100;
const FLUSH_INTERVAL_MS: u64 = 5_000;

pub struct JournalEntry {
    pub timestamp_ms: u64,
    pub level: String,
    pub component: String,
    pub message: String,
}

struct JournalState {
    ring: VecDeque<JournalEntry>,
    last_flush_ms: u64,
    /// Ouvert au premier vidage qui a une ligne à écrire, jamais avant : un
    /// processus qui n'écrit rien ne laisse aucun fichier vide (#3322).
    file: Option<std::fs::File>,
    /// Chemin préparé à l'initialisation, pour qu'un vidage depuis le
    /// gestionnaire de plantage ouvre le fichier sans allouer.
    path: Option<std::ffi::CString>,
}

static JOURNAL: Mutex<Option<JournalState>> = Mutex::new(None);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn journal_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("WINLUX_JOURNAL") {
        return std::path::PathBuf::from(p);
    }
    let pid = unsafe { libc::getpid() };
    std::path::PathBuf::from(format!("/tmp/winlux-journal-{pid}.log"))
}

fn new_journal_state(path: &std::path::Path) -> JournalState {
    use std::os::unix::ffi::OsStrExt;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    JournalState {
        ring: VecDeque::with_capacity(JOURNAL_RING_CAP),
        last_flush_ms: now_ms(),
        file: None,
        path: std::ffi::CString::new(path.as_os_str().as_bytes()).ok(),
    }
}

fn init_journal() {
    let state = new_journal_state(&journal_path());
    let mut guard = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(state);
}

/// Ouvre le journal au moment d'y écrire la première ligne. `libc::open` sur
/// un chemin déjà converti : utilisable depuis le gestionnaire de plantage.
fn open_journal_file(state: &mut JournalState) -> bool {
    use std::os::unix::io::FromRawFd;
    if state.file.is_none() {
        let Some(path) = state.path.as_ref() else {
            return false;
        };
        let fd = unsafe {
            libc::open(
                path.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_CLOEXEC,
                0o666 as libc::c_uint,
            )
        };
        if fd < 0 {
            return false;
        }
        state.file = Some(unsafe { std::fs::File::from_raw_fd(fd) });
    }
    true
}

pub fn journal(level: &str, component: &str, msg: &str) {
    let ts = now_ms();
    let entry = JournalEntry {
        timestamp_ms: ts,
        level: level.to_string(),
        component: component.to_string(),
        message: msg.to_string(),
    };
    let mut guard = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
    let state = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    state.ring.push_back(entry);
    if state.ring.len() > JOURNAL_RING_CAP {
        state.ring.pop_front();
    }
    let should_flush =
        state.ring.len() >= FLUSH_THRESHOLD || (ts - state.last_flush_ms) >= FLUSH_INTERVAL_MS;
    if should_flush {
        flush_locked(state);
    }
}

fn flush_locked(state: &mut JournalState) {
    if state.ring.is_empty() {
        state.last_flush_ms = now_ms();
        return;
    }
    if !open_journal_file(state) {
        return;
    }
    let file = match state.file.as_mut() {
        Some(f) => f,
        None => return,
    };
    for entry in state.ring.iter() {
        let _ = writeln!(
            file,
            "{} [{}] {}: {}",
            entry.timestamp_ms, entry.level, entry.component, entry.message
        );
    }
    let _ = file.flush();
    state.ring.clear();
    state.last_flush_ms = now_ms();
}

pub fn flush_journal() {
    let mut guard = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(state) = guard.as_mut() {
        flush_locked(state);
    }
}

// ---------------------------------------------------------------------------
// Crash handler amélioré
// ---------------------------------------------------------------------------

/// Dossier des dumps : `WINLUX_CRASH_DIR`, sinon un dossier propre à
/// l'utilisateur, `$XDG_STATE_HOME/winlux/crashes` ou
/// `~/.local/state/winlux/crashes`. Jamais un dossier partagé comme /tmp :
/// un dump contient registres, carte mémoire et mots de pile (#638).
fn crash_dir() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("WINLUX_CRASH_DIR").filter(|p| !p.is_empty()) {
        return Some(std::path::PathBuf::from(p));
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|p| std::path::Path::new(p).is_absolute())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|p| std::path::Path::new(p).is_absolute())
                .map(|h| std::path::PathBuf::from(h).join(".local/state"))
        })?;
    Some(state.join("winlux/crashes"))
}

/// Prépare le dossier des dumps hors du gestionnaire de signal : créé en
/// 0700 au besoin, puis ouvert sans suivre de lien. Il doit appartenir à
/// l'utilisateur courant ; s'il est ouvert à d'autres, il est ramené à 0700.
/// Sinon : pas de dossier, donc pas de dump (#638).
fn prepare_crash_dir(path: &std::path::Path) -> Option<std::os::fd::OwnedFd> {
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    unsafe {
        libc::mkdir(c.as_ptr(), 0o700);
        let fd = libc::open(
            c.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        );
        if fd < 0 {
            return None;
        }
        let fd = OwnedFd::from_raw_fd(fd);
        let mut st: libc::stat = std::mem::zeroed();
        use std::os::fd::AsRawFd;
        if libc::fstat(fd.as_raw_fd(), &mut st) != 0
            || st.st_mode & libc::S_IFMT != libc::S_IFDIR
            || st.st_uid != libc::geteuid()
        {
            return None;
        }
        if st.st_mode & 0o077 != 0 && libc::fchmod(fd.as_raw_fd(), 0o700) != 0 {
            return None;
        }
        Some(fd)
    }
}

/// Descripteur du dossier des dumps (-1 : pas de dump), lu par le
/// gestionnaire de signal.
static CRASH_DIR_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

/// Dossier des dumps, résolu à l'installation du gestionnaire : dans le
/// gestionnaire de signal lui-même, `env::var` et `PathBuf` allouent et
/// peuvent bloquer sur un verrou déjà pris par le thread qui a planté.
static CRASH_DIR_C: std::sync::OnceLock<std::ffi::CString> = std::sync::OnceLock::new();
fn crash_dir_c() -> &'static std::ffi::CString {
    CRASH_DIR_C.get_or_init(|| {
        let dir = crash_dir();
        if let Some(fd) = dir.as_deref().and_then(prepare_crash_dir) {
            use std::os::fd::IntoRawFd;
            CRASH_DIR_FD.store(fd.into_raw_fd(), std::sync::atomic::Ordering::Release);
        }
        std::ffi::CString::new(
            dir.map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
        .unwrap_or_default()
    })
}

struct CrashFrame {
    rip: u64,
    rbp: u64,
}

unsafe fn walk_stack(initial_rbp: u64, initial_rip: u64) -> Vec<CrashFrame> {
    let mut frames = Vec::with_capacity(64);
    frames.push(CrashFrame {
        rip: initial_rip,
        rbp: initial_rbp,
    });
    let mut rbp = initial_rbp;
    for _ in 0..63 {
        if rbp == 0 || !rbp.is_multiple_of(8) {
            break;
        }
        // rbp peut ne pas être un pointeur de cadre (code compilé sans) :
        // lecture par process_vm_readv, qui échoue proprement sur une adresse
        // non lisible au lieu de planter le gestionnaire de plantage.
        let mut pair = [0u64; 2];
        let local = libc::iovec {
            iov_base: pair.as_mut_ptr().cast(),
            iov_len: 16,
        };
        let remote = libc::iovec {
            iov_base: rbp as *mut libc::c_void,
            iov_len: 16,
        };
        if libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) != 16 {
            break;
        }
        let [next_rbp, ret_addr] = pair;
        // La pile croît vers le bas : chaque cadre appelant est plus haut.
        if next_rbp != 0 && (next_rbp <= rbp || next_rbp - rbp > 64 << 20) {
            frames.push(CrashFrame {
                rip: ret_addr,
                rbp: 0,
            });
            break;
        }
        if ret_addr == 0 {
            break;
        }
        frames.push(CrashFrame {
            rip: ret_addr,
            rbp: next_rbp,
        });
        rbp = next_rbp;
        if rbp == 0 {
            break;
        }
    }
    frames
}

unsafe fn write_crash_fd(fd: i32, s: &[u8]) {
    let _ = libc::write(fd, s.as_ptr() as *const libc::c_void, s.len());
}

/// Octets de pile écrits dans un dump de plantage : `STACK_DUMP_BELOW`
/// sous rsp (pile morte), puis la suite jusqu'à `STACK_DUMP_BYTES` en tout.
const STACK_DUMP_BYTES: usize = 0x1800;
const STACK_DUMP_BELOW: usize = 0x1000;

/// Taille d'une lecture de pile dans le gestionnaire de signal : un
/// multiple de 32 (une ligne), petit, parce que la pile de signal d'un fil
/// lancé par la bibliothèque standard de Rust n'a que la taille minimale du
/// système. Un tampon de 6 Kio y débordait et le gestionnaire fautait à son
/// tour sur un débordement de pile d'un fil (#1455).
const STACK_DUMP_CHUNK: usize = 256;

/// Lit `len` octets de pile à `at` dans `buf` ; rend le nombre lu.
unsafe fn read_stack(buf: &mut [u8; STACK_DUMP_CHUNK], at: usize, len: usize) -> usize {
    let local = libc::iovec {
        iov_base: buf.as_mut_ptr().cast(),
        iov_len: len,
    };
    let remote = libc::iovec {
        iov_base: at as *mut libc::c_void,
        iov_len: len,
    };
    let got = libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0);
    if got > 0 {
        got as usize
    } else {
        0
    }
}

/// Écrit `len` octets de pile à partir de `rsp - below`, quatre mots par
/// ligne, chaque ligne repérée par son écart à rsp (`-0x…` sous rsp). Sûr
/// dans un gestionnaire de signal : rien n'est alloué, la lecture passe
/// par process_vm_readv, qui échoue sans faute sur une page absente (le
/// début est alors avancé jusqu'à rsp), et par morceaux de
/// `STACK_DUMP_CHUNK` octets (#1455).
unsafe fn write_stack_words(fd: i32, rsp: usize, below: usize, len: usize) {
    let mut buf = [0u8; STACK_DUMP_CHUNK];
    let len = len.min(STACK_DUMP_BYTES);
    let mut below = below.min(len).min(rsp) / 8 * 8;
    let first = len.min(STACK_DUMP_CHUNK);
    let mut got = read_stack(&mut buf, rsp - below, first);
    if got == 0 && below != 0 {
        below = 0;
        got = read_stack(&mut buf, rsp, first);
    }
    if got == 0 {
        write_crash_fd(fd, b"  (unreadable)\n");
        return;
    }
    let start = rsp - below;
    let mut base = 0;
    loop {
        let got8 = got / 8 * 8;
        let mut off = 0;
        while off < got8 {
            let at_line = base + off;
            if at_line < below {
                write_crash_fd(fd, b"  -0x");
                write_hex_fd(fd, (below - at_line) as u64);
            } else {
                write_crash_fd(fd, b"  +0x");
                write_hex_fd(fd, (at_line - below) as u64);
            }
            write_crash_fd(fd, b":");
            for k in 0..4 {
                let at = off + 8 * k;
                if at + 8 > got8 {
                    break;
                }
                let mut w = [0u8; 8];
                w.copy_from_slice(&buf[at..at + 8]);
                write_crash_fd(fd, b" ");
                write_hex_fd(fd, u64::from_le_bytes(w));
            }
            write_crash_fd(fd, b"\n");
            off += 32;
        }
        let asked = (len - base).min(STACK_DUMP_CHUNK);
        base += asked;
        if got < asked || base >= len {
            return;
        }
        got = read_stack(&mut buf, start + base, (len - base).min(STACK_DUMP_CHUNK));
        if got == 0 {
            return;
        }
    }
}

unsafe fn write_hex_fd(fd: i32, mut n: u64) {
    let mut buf = [b'0'; 16];
    for i in (0..16).rev() {
        buf[i] = b"0123456789abcdef"[(n & 0xf) as usize];
        n >>= 4;
    }
    write_crash_fd(fd, &buf);
}

unsafe fn write_dec_fd(fd: i32, mut n: u64) {
    if n == 0 {
        write_crash_fd(fd, b"0");
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = 20;
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    write_crash_fd(fd, &buf[i..]);
}

extern "C" fn quality_crash_handler(sig: i32, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    unsafe {
        if crate::dlls::seh_hw::on_fault(sig, info, ctx) {
            return;
        }
        // Journal centralisé + écran bleu + signalement d'abord : ce chemin
        // ne relit la mémoire que par sondage sûr, contrairement au dump
        // détaillé ci-dessous.
        // Code Windows retenu par le rapport : un débordement de pile y est
        // reconnu (0xC00000FD) et sort avec ce code, pas en 0xC0000005 (#15).
        let reported = crate::crash::report(sig, info, ctx);
        let uc = ctx as *mut libc::ucontext_t;
        let rip = (*uc).uc_mcontext.gregs[libc::REG_RIP as usize] as u64;
        let rsp = (*uc).uc_mcontext.gregs[libc::REG_RSP as usize] as u64;
        let rbp = (*uc).uc_mcontext.gregs[libc::REG_RBP as usize] as u64;
        let rax = (*uc).uc_mcontext.gregs[libc::REG_RAX as usize] as u64;
        let rbx = (*uc).uc_mcontext.gregs[libc::REG_RBX as usize] as u64;
        let rcx = (*uc).uc_mcontext.gregs[libc::REG_RCX as usize] as u64;
        let rdx = (*uc).uc_mcontext.gregs[libc::REG_RDX as usize] as u64;
        let rsi = (*uc).uc_mcontext.gregs[libc::REG_RSI as usize] as u64;
        let rdi = (*uc).uc_mcontext.gregs[libc::REG_RDI as usize] as u64;
        let addr = (*info).si_addr() as u64;

        let exception_code: u32 = match sig {
            libc::SIGSEGV | libc::SIGBUS if reported == 0xC000_00FD => reported,
            libc::SIGSEGV | libc::SIGBUS => 0xC000_0005,
            libc::SIGILL => 0xC000_001D,
            libc::SIGTRAP => 0x8000_0003,
            libc::SIGFPE => 0xC000_0094,
            _ => 0xC000_0001,
        };

        // Write minidump-like crash file
        let mut path_buf = [0u8; 256];
        let dir_bytes = match CRASH_DIR_C.get() {
            Some(c) => c.as_bytes(),
            None => b"".as_slice(),
        };
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let pid = libc::getpid() as u64;

        // Build path: dir/crash-{ts}-{pid}.dump
        let copy_len = dir_bytes.len().min(200);
        path_buf[..copy_len].copy_from_slice(&dir_bytes[..copy_len]);
        let mut pos = copy_len;
        path_buf[pos] = b'/';
        pos += 1;
        let name_at = pos;
        // "crash-"
        path_buf[pos..pos + 6].copy_from_slice(b"crash-");
        pos += 6;
        // timestamp as decimal
        let mut dec = [0u8; 20];
        let mut dlen = 0;
        let mut t = ts;
        if t == 0 {
            dec[0] = b'0';
            dlen = 1;
        } else {
            let mut di = 20;
            while t > 0 {
                di -= 1;
                dec[di] = b'0' + (t % 10) as u8;
                t /= 10;
                dlen += 1;
            }
            dec.copy_within(20 - dlen..20, 0);
        }
        path_buf[pos..pos + dlen].copy_from_slice(&dec[..dlen]);
        pos += dlen;
        path_buf[pos] = b'-';
        pos += 1;
        // pid as decimal
        let mut p = pid;
        dlen = 0;
        if p == 0 {
            dec[0] = b'0';
            dlen = 1;
        } else {
            let mut di = 20;
            while p > 0 {
                di -= 1;
                dec[di] = b'0' + (p % 10) as u8;
                p /= 10;
                dlen += 1;
            }
            dec.copy_within(20 - dlen..20, 0);
        }
        path_buf[pos..pos + dlen].copy_from_slice(&dec[..dlen]);
        pos += dlen;
        path_buf[pos..pos + 5].copy_from_slice(b".dump");
        pos += 5;
        path_buf[pos] = 0;

        // Dans le dossier préparé et vérifié à l'installation, jamais par
        // son chemin : fichier neuf, lisible du seul utilisateur (#638).
        let dir_fd = CRASH_DIR_FD.load(std::sync::atomic::Ordering::Acquire);
        let fd = if dir_fd >= 0 {
            libc::openat(
                dir_fd,
                path_buf[name_at..].as_ptr() as *const i8,
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        } else {
            -1
        };

        if fd >= 0 {
            write_crash_fd(fd, b"WINLUX CRASH DUMP\n");
            write_crash_fd(fd, b"timestamp: ");
            write_dec_fd(fd, ts);
            write_crash_fd(fd, b"\nexception: 0x");
            write_hex_fd(fd, exception_code as u64);
            write_crash_fd(fd, b"\nsignal: ");
            write_dec_fd(fd, sig as u64);
            write_crash_fd(fd, b"\n\nRegisters:\n");
            write_crash_fd(fd, b"  rip=0x");
            write_hex_fd(fd, rip);
            write_crash_fd(fd, b"  rsp=0x");
            write_hex_fd(fd, rsp);
            write_crash_fd(fd, b"  rbp=0x");
            write_hex_fd(fd, rbp);
            write_crash_fd(fd, b"\n  rax=0x");
            write_hex_fd(fd, rax);
            write_crash_fd(fd, b"  rbx=0x");
            write_hex_fd(fd, rbx);
            write_crash_fd(fd, b"  rcx=0x");
            write_hex_fd(fd, rcx);
            write_crash_fd(fd, b"\n  rdx=0x");
            write_hex_fd(fd, rdx);
            write_crash_fd(fd, b"  rsi=0x");
            write_hex_fd(fd, rsi);
            write_crash_fd(fd, b"  rdi=0x");
            write_hex_fd(fd, rdi);
            write_crash_fd(fd, b"\n  fault_addr=0x");
            write_hex_fd(fd, addr);
            write_crash_fd(fd, b"\n\nStack memory:\n");
            dump_stack_words(fd, rsp);
            write_crash_fd(fd, b"\nStack trace:\n");

            let frames = walk_stack(rbp, rip);
            for (i, frame) in frames.iter().enumerate() {
                write_crash_fd(fd, b"  #");
                write_dec_fd(fd, i as u64);
                write_crash_fd(fd, b"  rip=0x");
                write_hex_fd(fd, frame.rip);
                write_crash_fd(fd, b"  rbp=0x");
                write_hex_fd(fd, frame.rbp);
                write_crash_fd(fd, b"\n");
            }

            // Pile au moment de la faute, lue par process_vm_readv (sans
            // risque de faute sur une page absente) : un témoin /GS écrasé
            // (__fastfail(2), #717) y montre ce qui a été écrit à sa place.
            // La pile morte sous rsp garde les cadres des dernières
            // fonctions appelées, celles de Winlux comprises.
            write_crash_fd(
                fd,
                b"\nStack memory (rsp + offset: 8-byte words, offset 0 = rsp):\n",
            );
            write_stack_words(fd, rsp as usize, STACK_DUMP_BELOW, STACK_DUMP_BYTES);
            write_crash_fd(fd, b"\nLoaded modules:\n");
            if let Ok(guard) = crate::loader::MODULES.try_lock() {
                for m in guard.iter() {
                    write_crash_fd(fd, b"  0x");
                    write_hex_fd(fd, m.base as u64);
                    write_crash_fd(fd, b" +0x");
                    write_hex_fd(fd, m.size as u64);
                    write_crash_fd(fd, b"  ");
                    write_crash_fd(fd, m.name.as_bytes());
                    write_crash_fd(fd, b"\n");
                }
            }

            // Fil fautif et carte mémoire : une adresse hors des modules PE
            // (bibliothèque Linux, Winlux lui-même, tas) devient lisible
            // (#1376). open/read/write seulement : sûrs dans un gestionnaire
            // de signal.
            write_crash_fd(fd, b"\nThread: ");
            copy_file_to_fd(c"/proc/thread-self/comm", fd);
            write_crash_fd(fd, b"\nMemory map:\n");
            copy_file_to_fd(c"/proc/self/maps", fd);

            libc::close(fd);
        }

        // Aussi sur le descripteur de diagnostic, jamais dans le tube d'un
        // programme (#2530).
        let stderr = crate::log::diag_fd();
        if fd >= 0 {
            write_crash_fd(stderr, b"\nwinlux: crash dump written to ");
            write_crash_fd(stderr, &path_buf[..pos]);
            write_crash_fd(stderr, b"\n");
        }

        // Flush journal before exit
        // NOTE: We cannot safely take a Mutex in a signal handler if the
        // interrupted thread already held it.  Try-lock avoids deadlocking;
        // if the lock is held we skip the flush rather than hang.
        if let Ok(mut guard) = JOURNAL.try_lock() {
            if let Some(state) = guard.as_mut() {
                flush_locked(state);
            }
        }

        libc::_exit(crate::dlls::kernel32::linux_exit_status(exception_code));
    }
}

/// Mots de la pile depuis `rsp` (1,5 Kio) : un cookie de pile écrasé
/// (__fastfail 2, #633) montre ainsi la valeur qui l'a remplacé et ses
/// voisines. Lus par /proc/self/mem, sans faute sur une page absente ;
/// open/pread/write seulement, sûrs dans un gestionnaire de signal.
unsafe fn dump_stack_words(out: i32, rsp: u64) {
    const WORDS: usize = 192;
    let mem = libc::open(c"/proc/self/mem".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
    if mem < 0 {
        return;
    }
    let mut words = [0u64; WORDS];
    let n = libc::pread(
        mem,
        words.as_mut_ptr() as *mut libc::c_void,
        std::mem::size_of_val(&words),
        rsp as libc::off_t,
    );
    libc::close(mem);
    if n <= 0 {
        return;
    }
    for (i, w) in words.iter().take(n as usize / 8).enumerate() {
        write_crash_fd(out, b"  0x");
        write_hex_fd(out, rsp + 8 * i as u64);
        write_crash_fd(out, b": 0x");
        write_hex_fd(out, *w);
        write_crash_fd(out, b"\n");
    }
}

/// Recopie un fichier dans `out` sans allouer (gestionnaire de signal).
unsafe fn copy_file_to_fd(path: &std::ffi::CStr, out: i32) {
    let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
    if fd < 0 {
        return;
    }
    let mut buf = [0u8; 4096];
    loop {
        let n = libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len());
        if n <= 0 {
            break;
        }
        write_crash_fd(out, &buf[..n as usize]);
    }
    libc::close(fd);
}

fn install_crash_handler() {
    let _ = crash_dir_c();
    unsafe {
        let size = 64 * 1024;
        let stack = libc::mmap(
            std::ptr::null_mut(),
            size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if stack == libc::MAP_FAILED {
            return;
        }
        let ss = libc::stack_t {
            ss_sp: stack,
            ss_flags: 0,
            ss_size: size,
        };
        libc::sigaltstack(&ss, std::ptr::null_mut());
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = quality_crash_handler as *const () as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        for s in [
            libc::SIGSEGV,
            libc::SIGBUS,
            libc::SIGILL,
            libc::SIGFPE,
            libc::SIGTRAP,
        ] {
            libc::sigaction(s, &sa, std::ptr::null_mut());
        }
    }
}

// ---------------------------------------------------------------------------
// Checkpoint sauvegarde / restauration
// ---------------------------------------------------------------------------

const CHECKPOINT_MAGIC: &[u8; 4] = b"WLCK";
const CHECKPOINT_VERSION: u32 = 1;

const SECTION_MODULES: &[u8; 4] = b"MODS";
const SECTION_CUSTOM: &[u8; 4] = b"CUST";

pub struct ModuleRecord {
    pub name: String,
    pub base: u64,
    pub size: u64,
}

pub struct CheckpointData {
    pub modules: Vec<ModuleRecord>,
    pub custom_sections: Vec<(String, Vec<u8>)>,
}

fn checkpoint_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("WINLUX_CHECKPOINT") {
        return std::path::PathBuf::from(p);
    }
    let pid = unsafe { libc::getpid() };
    std::path::PathBuf::from(format!("/tmp/winlux-checkpoint-{pid}.bin"))
}

fn write_u32(w: &mut impl Write, v: u32) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}

fn write_u64(w: &mut impl Write, v: u64) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}

fn write_str(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    write_u32(w, s.len() as u32)?;
    w.write_all(s.as_bytes())
}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64(r: &mut impl Read) -> std::io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

fn read_str(r: &mut impl Read) -> std::io::Result<String> {
    let len = read_u32(r)? as usize;
    if len > 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "string too long in checkpoint",
        ));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    String::from_utf8(buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

pub fn save_checkpoint() -> std::io::Result<()> {
    let path = checkpoint_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::File::create(&path)?;

    // Header
    f.write_all(CHECKPOINT_MAGIC)?;
    write_u32(&mut f, CHECKPOINT_VERSION)?;

    // Modules section
    let modules = crate::loader::list_modules();
    f.write_all(SECTION_MODULES)?;
    let mut section_buf = Vec::new();
    write_u32(&mut section_buf, modules.len() as u32)?;
    for m in &modules {
        write_str(&mut section_buf, &m.name)?;
        write_u64(&mut section_buf, m.base as u64)?;
        write_u64(&mut section_buf, m.size as u64)?;
    }
    write_u32(&mut f, section_buf.len() as u32)?;
    f.write_all(&section_buf)?;

    f.flush()?;
    journal(
        "info",
        "quality",
        &format!("checkpoint saved to {}", path.display()),
    );
    Ok(())
}

pub fn restore_checkpoint() -> std::io::Result<CheckpointData> {
    let path = checkpoint_path();
    let mut f = std::fs::File::open(&path)?;

    let mut magic = [0u8; 4];
    f.read_exact(&mut magic)?;
    if &magic != CHECKPOINT_MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "bad checkpoint magic",
        ));
    }
    let version = read_u32(&mut f)?;
    if version != CHECKPOINT_VERSION {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "unsupported checkpoint version",
        ));
    }

    let mut data = CheckpointData {
        modules: Vec::new(),
        custom_sections: Vec::new(),
    };

    loop {
        let mut tag = [0u8; 4];
        match f.read_exact(&mut tag) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e),
        }
        let section_len = read_u32(&mut f)? as usize;
        let mut section_data = vec![0u8; section_len];
        f.read_exact(&mut section_data)?;
        let mut cursor = std::io::Cursor::new(&section_data);

        if &tag == SECTION_MODULES {
            let count = read_u32(&mut cursor)? as usize;
            for _ in 0..count {
                let name = read_str(&mut cursor)?;
                let base = read_u64(&mut cursor)?;
                let size = read_u64(&mut cursor)?;
                data.modules.push(ModuleRecord { name, base, size });
            }
        } else if &tag == SECTION_CUSTOM {
            let name = read_str(&mut cursor)?;
            let mut payload = Vec::new();
            cursor.read_to_end(&mut payload)?;
            data.custom_sections.push((name, payload));
        }
    }

    journal(
        "info",
        "quality",
        &format!("checkpoint restored from {}", path.display()),
    );
    Ok(data)
}

// ---------------------------------------------------------------------------
// Initialisation
// ---------------------------------------------------------------------------

pub fn init() {
    init_journal();
    install_crash_handler();
    journal("info", "quality", "quality module initialized");
}

#[cfg(test)]
mod tests_dossier_des_dumps_638 {
    use super::prepare_crash_dir;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("winlux-638-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn dossier_cree_en_0700() {
        let base = scratch("neuf");
        let dir = base.join("a/b/crashes");
        assert!(prepare_crash_dir(&dir).is_some());
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn dossier_ouvert_aux_autres_ramene_a_0700() {
        let dir = scratch("ouvert");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(prepare_crash_dir(&dir).is_some());
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Un lien symbolique posé à la place du dossier est refusé : pas de
    /// dump plutôt qu'un dump chez un autre.
    #[test]
    fn lien_symbolique_refuse() {
        let base = scratch("lien");
        let target = base.join("cible");
        std::fs::create_dir_all(&target).unwrap();
        let link = base.join("crashes");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(prepare_crash_dir(&link).is_none());
        std::fs::remove_dir_all(&base).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entree(state: &mut JournalState, msg: &str) {
        state.ring.push_back(JournalEntry {
            timestamp_ms: 1,
            level: "info".into(),
            component: "test".into(),
            message: msg.into(),
        });
    }

    /// Le dump de plantage montre les mots de pile à partir de rsp, et
    /// une adresse illisible ne fait pas fauter le gestionnaire (#717).
    #[test]
    fn dump_montre_la_pile_717() {
        let path = std::env::temp_dir().join(format!("winlux-pile-717-{}", std::process::id()));
        let words: [u64; 6] = [1, 0x1122334455667788, 3, 4, 0xdead_beef, 6];
        let file = std::fs::File::create(&path).unwrap();
        use std::os::fd::AsRawFd;
        unsafe {
            write_stack_words(file.as_raw_fd(), words.as_ptr() as usize + 16, 16, 48);
            write_stack_words(file.as_raw_fd(), 8, 0, 64);
        }
        drop(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[0],
            "  -0x0000000000000010: 0000000000000001 1122334455667788 0000000000000003 0000000000000004"
        );
        assert_eq!(
            lines[1],
            "  +0x0000000000000010: 00000000deadbeef 0000000000000006"
        );
        assert_eq!(lines[2], "  (unreadable)");
    }

    /// #1455 : le dump de pile tient sur la pile de signal d'un fil lancé
    /// par la bibliothèque standard (taille minimale du système, environ
    /// 8 Kio). Avec un tampon de 6 Kio, le gestionnaire y débordait.
    #[test]
    fn dump_de_pile_sur_la_pile_de_signal_d_un_fil_1455() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static DONE: AtomicBool = AtomicBool::new(false);
        extern "C" fn on_signal(_: i32) {
            let marker = 0u64;
            unsafe {
                let fd = libc::open(c"/dev/null".as_ptr(), libc::O_WRONLY);
                write_stack_words(
                    fd,
                    &marker as *const u64 as usize,
                    STACK_DUMP_BELOW,
                    STACK_DUMP_BYTES,
                );
                libc::close(fd);
            }
            DONE.store(true, Ordering::SeqCst);
        }
        let signal = libc::SIGRTMAX() - 2;
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_signal as *const () as usize;
            sa.sa_flags = libc::SA_ONSTACK;
            assert_eq!(libc::sigaction(signal, &sa, std::ptr::null_mut()), 0);
        }
        std::thread::spawn(move || unsafe {
            // Pile de signal posée par la bibliothèque standard sur ce fil.
            let mut ss: libc::stack_t = std::mem::zeroed();
            assert_eq!(libc::sigaltstack(std::ptr::null(), &mut ss), 0);
            assert_eq!(ss.ss_flags & libc::SS_DISABLE, 0, "pas de pile de signal");
            libc::pthread_kill(libc::pthread_self(), signal);
        })
        .join()
        .unwrap();
        assert!(DONE.load(Ordering::SeqCst));
    }

    /// #1455 : la pile se lit par petits morceaux (la pile de signal d'un
    /// fil est petite) ; le résultat est le même qu'en une fois, et la
    /// lecture s'arrête net au bord d'une page absente.
    #[test]
    fn dump_de_pile_par_morceaux_1455() {
        let path = std::env::temp_dir().join(format!("winlux-pile-1455-{}", std::process::id()));
        let words: Vec<u64> = (0..160u64).collect();
        let file = std::fs::File::create(&path).unwrap();
        use std::os::fd::AsRawFd;
        unsafe {
            // 1 Kio sous rsp et 256 octets au-dessus : cinq morceaux.
            write_stack_words(file.as_raw_fd(), words.as_ptr() as usize + 1024, 1024, 1280);
        }
        let page = 4096usize;
        let edge = unsafe {
            let p = libc::mmap(
                std::ptr::null_mut(),
                2 * page,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            ) as usize;
            assert_ne!(p, libc::MAP_FAILED as usize);
            libc::munmap((p + page) as *mut libc::c_void, page);
            for i in 0..8 {
                *((p + page - 64 + 8 * i) as *mut u64) = 0x100 + i as u64;
            }
            p
        };
        unsafe {
            // 64 octets lisibles puis la page absente, au milieu du premier morceau.
            write_stack_words(file.as_raw_fd(), edge + page - 64, 0, 1024);
            libc::munmap(edge as *mut libc::c_void, page);
        }
        drop(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 40 + 2, "{text}");
        assert_eq!(
            lines[0],
            "  -0x0000000000000400: 0000000000000000 0000000000000001 0000000000000002 0000000000000003"
        );
        assert_eq!(
            lines[8],
            "  -0x0000000000000300: 0000000000000020 0000000000000021 0000000000000022 0000000000000023"
        );
        assert_eq!(
            lines[32],
            "  +0x0000000000000000: 0000000000000080 0000000000000081 0000000000000082 0000000000000083"
        );
        assert_eq!(
            lines[39],
            "  +0x00000000000000e0: 000000000000009c 000000000000009d 000000000000009e 000000000000009f"
        );
        assert_eq!(
            lines[41],
            "  +0x0000000000000020: 0000000000000104 0000000000000105 0000000000000106 0000000000000107"
        );
    }

    #[test]
    fn journal_par_processus_cree_seulement_a_la_premiere_ecriture_3322() {
        let dir = std::env::temp_dir().join(format!("winlux-quality-3322-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("journal.log");
        let mut state = new_journal_state(&path);
        // Initialisé, puis vidé sans rien à écrire : aucun fichier (#3322).
        assert!(!path.exists(), "fichier créé dès l'initialisation");
        flush_locked(&mut state);
        assert!(!path.exists(), "fichier vide créé par un vidage sans ligne");
        // Une ligne à écrire : le fichier naît avec elle.
        entree(&mut state, "premiere");
        flush_locked(&mut state);
        let texte = std::fs::read_to_string(&path).unwrap();
        assert_eq!(texte, "1 [info] test: premiere\n");
        // Les vidages suivants ajoutent au même fichier.
        entree(&mut state, "seconde");
        flush_locked(&mut state);
        let texte = std::fs::read_to_string(&path).unwrap();
        assert_eq!(texte.lines().count(), 2);
        assert!(state.ring.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #633 : le rapport de plantage montre les mots de la pile, adresse et
    /// valeur, et s'arrête sans faute au bout de la zone lisible.
    #[test]
    fn rapport_montre_les_mots_de_la_pile() {
        use std::io::{Read, Seek};
        let words: [u64; 4] = [0x1122, 0, 0xdead_beef, 7];
        let mut file = tempfile_in_tmp("pile-633");
        unsafe {
            dump_stack_words(
                std::os::fd::AsRawFd::as_raw_fd(&file),
                words.as_ptr() as u64,
            )
        };
        let mut text = String::new();
        file.rewind().unwrap();
        file.read_to_string(&mut text).unwrap();
        let first = format!("  0x{:016x}: 0x{:016x}", words.as_ptr() as u64, 0x1122);
        assert!(text.starts_with(&first), "{text}");
        let third = format!(
            "  0x{:016x}: 0x{:016x}",
            words.as_ptr() as u64 + 16,
            0xdead_beefu64
        );
        assert!(text.contains(&third), "{text}");
        // Une adresse non projetée : rien, et pas de faute.
        let empty = tempfile_in_tmp("pile-633-vide");
        unsafe { dump_stack_words(std::os::fd::AsRawFd::as_raw_fd(&empty), 8) };
        assert_eq!(empty.metadata().unwrap().len(), 0);
    }

    fn tempfile_in_tmp(tag: &str) -> std::fs::File {
        let path = std::env::temp_dir().join(format!("winlux-{tag}-{}", std::process::id()));
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        let _ = std::fs::remove_file(&path);
        f
    }
}
