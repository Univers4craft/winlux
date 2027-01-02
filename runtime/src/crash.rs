//! Diagnostic des plantages : quand le programme Windows fait une faute
//! (accès mémoire invalide, instruction illégale…), on affiche un écran
//! bleu (BSOD) style Windows, on écrit un dump dans le journal, puis on
//! quitte avec le code d'exception Windows.
//!
//! Le dump contient aussi le module fautif et une pile d'appels lue sans
//! risque (chaque mot de pile passe par un tube : une adresse invalide
//! renvoie EFAULT au lieu de refaire planter le gestionnaire). Les échecs
//! hors signal (fonction Windows absente, erreur interne du runtime) sont
//! enregistrés par [`record_failure`]. `winlux-report` lit ce journal pour
//! proposer à l'utilisateur de signaler le problème.

const CRASH_EXE_CAP: usize = 256;
static mut CRASH_EXE_NAME: [u8; CRASH_EXE_CAP] = [0; CRASH_EXE_CAP];
static mut CRASH_EXE_LEN: usize = 0;

pub fn set_exe_name(name: &str) {
    let n = name.len().min(CRASH_EXE_CAP - 1);
    unsafe {
        let dst = std::ptr::addr_of_mut!(CRASH_EXE_NAME) as *mut u8;
        std::ptr::copy_nonoverlapping(name.as_ptr(), dst, n);
        CRASH_EXE_LEN = n;
    }
}

const CRASH_PATH_CAP: usize = 1024;
static mut CRASH_EXE_PATH: [u8; CRASH_PATH_CAP] = [0; CRASH_PATH_CAP];
static mut CRASH_EXE_PATH_LEN: usize = 0;
const MAX_FRAMES: usize = 48;

/// Chemin Linux complet du programme, recopié dans le dump (masqué ensuite
/// par `winlux-report` avant tout envoi).
pub fn set_exe_path(path: &str) {
    let n = path.len().min(CRASH_PATH_CAP - 1);
    unsafe {
        let dst = std::ptr::addr_of_mut!(CRASH_EXE_PATH) as *mut u8;
        std::ptr::copy_nonoverlapping(path.as_ptr(), dst, n);
        CRASH_EXE_PATH_LEN = n;
    }
    crate::log::journal_event("session", &format!("démarrage de {path}"));
}

unsafe fn crash_exe_path() -> &'static [u8] {
    let base = std::ptr::addr_of!(CRASH_EXE_PATH) as *const u8;
    std::slice::from_raw_parts(base, CRASH_EXE_PATH_LEN)
}

unsafe fn crash_exe_name() -> &'static [u8] {
    let base = std::ptr::addr_of!(CRASH_EXE_NAME) as *const u8;
    std::slice::from_raw_parts(base, CRASH_EXE_LEN)
}

fn is_stack_overflow(addr: usize, rsp: usize) -> bool {
    // A faulting address within 64 KiB below the stack pointer strongly
    // suggests the thread hit its guard page.  On Linux the guard page
    // sits right below the mapped stack, so after a deep recursion RSP
    // passes the last valid page and the next touch faults.
    let page = 4096usize;
    let margin = 16 * page;
    if addr < rsp && rsp.saturating_sub(addr) <= margin {
        return true;
    }
    // Faute dans la dernière page de la pile d'un thread Windows, même
    // au-dessus de RSP (`sub rsp, N` puis écriture dans la nouvelle trame) :
    // limites lues dans le TEB (#15). arch_prctl est async-signal-safe.
    let teb = crate::process::teb();
    if teb == 0 {
        return false;
    }
    let limit = unsafe { safe_read(teb + crate::process::TEB_STACK_LIMIT) }.unwrap_or(0);
    limit != 0 && addr < limit + page && addr + 64 * page >= limit && rsp < limit + 64 * page
}

/// Lit un mot mémoire sans risquer une nouvelle faute. Async-signal-safe.
///
/// Le noyau fait la copie (`process_vm_readv` sur soi-même) : une adresse
/// non lisible donne EFAULT, et le mot n'est jamais lu en espace
/// utilisateur, même si un autre fil libère la page entre-temps. Si
/// l'appel est refusé (filtre seccomp), un tube propre à cet appel fait la
/// même copie. L'ancien tube commun mélangeait les mots de deux fils qui
/// sondaient en même temps (#1481).
unsafe fn safe_read(addr: usize) -> Option<usize> {
    if addr == 0 || !addr.is_multiple_of(std::mem::size_of::<usize>()) {
        return None;
    }
    let mut out = 0usize;
    let local = libc::iovec {
        iov_base: (&mut out as *mut usize).cast(),
        iov_len: 8,
    };
    let remote = libc::iovec {
        iov_base: addr as *mut libc::c_void,
        iov_len: 8,
    };
    let n = libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0);
    if n == 8 {
        return Some(out);
    }
    if n >= 0 || *libc::__errno_location() == libc::EFAULT {
        return None;
    }
    safe_read_by_pipe(addr)
}

/// Copie par un tube ouvert pour ce seul appel : `write` renvoie EFAULT
/// pour une adresse non lisible.
unsafe fn safe_read_by_pipe(addr: usize) -> Option<usize> {
    let mut fds = [-1i32; 2];
    if libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) != 0 {
        return None;
    }
    let mut out = 0usize;
    let ok = libc::write(fds[1], addr as *const libc::c_void, 8) == 8
        && libc::read(fds[0], (&mut out as *mut usize).cast(), 8) == 8;
    libc::close(fds[0]);
    libc::close(fds[1]);
    ok.then_some(out)
}

extern "C" {
    static __executable_start: u8;
    static etext: u8;
}

/// Situe une adresse : module PE chargé, ou code du runtime Winlux lui-même.
/// `try_lock` : on ne bloque jamais dans le gestionnaire de signal.
unsafe fn locate(addr: usize, out: &mut [u8; 96]) -> usize {
    let mut n = 0;
    if let Ok(modules) = crate::loader::MODULES.try_lock() {
        for m in modules.iter() {
            if m.contains(addr) {
                n = push(out, n, m.name.as_bytes());
                n = push(out, n, b"+0x");
                return push_hex(out, n, addr - m.base);
            }
        }
    }
    let start = std::ptr::addr_of!(__executable_start) as usize;
    let end = std::ptr::addr_of!(etext) as usize;
    if addr >= start && addr < end {
        n = push(out, n, b"winlux+0x");
        return push_hex(out, n, addr - start);
    }
    n
}

fn push(out: &mut [u8], n: usize, s: &[u8]) -> usize {
    let k = s.len().min(out.len() - n);
    out[n..n + k].copy_from_slice(&s[..k]);
    n + k
}

fn push_hex(out: &mut [u8], mut n: usize, v: usize) -> usize {
    let mut started = false;
    for i in (0..16).rev() {
        let d = (v >> (i * 4)) & 15;
        if d != 0 || started || i == 0 {
            started = true;
            n = push(out, n, &[b"0123456789abcdef"[d]]);
        }
    }
    n
}

unsafe fn likely_code(addr: usize) -> bool {
    if let Ok(modules) = crate::loader::MODULES.try_lock() {
        if let Some(m) = modules.iter().find(|m| m.contains(addr)) {
            return addr - m.base >= 0x1000;
        }
    }
    true
}

/// Pile d'appels : chaîne des pointeurs de cadre si elle est exploitable,
/// sinon balayage de la pile à la recherche d'adresses de retour situées dans
/// un module connu (cadres « probables », marqués `?`).
unsafe fn collect_frames(
    rip: usize,
    rsp: usize,
    rbp: usize,
    frames: &mut [(usize, bool); MAX_FRAMES],
) -> usize {
    if in_x86_module(rip) {
        return collect_frames_x86(rip, rsp, rbp, frames);
    }
    let mut count = 0;
    frames[count] = (rip, true);
    count += 1;
    let mut fp = rbp;
    while count < MAX_FRAMES && fp >= rsp && fp - rsp < 8 * 1024 * 1024 {
        let (Some(next), Some(ret)) = (safe_read(fp), safe_read(fp + 8)) else {
            break;
        };
        let mut tmp = [0u8; 96];
        if ret == 0 || locate(ret, &mut tmp) == 0 {
            break;
        }
        frames[count] = (ret, true);
        count += 1;
        if next <= fp {
            break;
        }
        fp = next;
    }
    if count < 3 {
        // Débordement de pile : RSP est déjà dans la page de garde, illisible.
        // Les cadres des appelants commencent à la première page lisible
        // au-dessus ; sans ce saut, le rapport n'avait aucune pile (#2756).
        let Some(mut at) = first_readable(rsp & !7, 64 * 1024, |a| safe_read(a).is_some()) else {
            return count;
        };
        let limit = at + 4096 * 8;
        while count < MAX_FRAMES && at < limit {
            let Some(word) = safe_read(at) else {
                break;
            };
            let mut tmp = [0u8; 96];
            // Une adresse de retour vise du code : on écarte la base d'un
            // module (en-têtes PE) et les doublons consécutifs.
            if word != frames[count - 1].0 && likely_code(word) && locate(word, &mut tmp) != 0 {
                frames[count] = (word, false);
                count += 1;
            }
            at += 8;
        }
    }
    count
}

/// Mot de 32 bits lu sans risque (dans le mot de 8 octets aligné qui le
/// contient).
unsafe fn safe_read32(addr: usize) -> Option<u32> {
    let w = safe_read(addr & !7)?;
    Some((w >> ((addr & 4) * 8)) as u32)
}

/// Faute dans le code d'une image x86 (programme 32 bits sous wow32).
unsafe fn in_x86_module(rip: usize) -> bool {
    rip <= u32::MAX as usize
        && crate::loader::MODULES
            .try_lock()
            .ok()
            .is_some_and(|m| m.iter().any(|m| m.contains(rip) && m.pe.x86))
}

/// Pile d'appels d'un fil x86 : la chaîne des EBP est faite de mots de 4
/// octets ([ebp] = EBP précédent, [ebp+4] = retour). Lue en mots de 8
/// octets, elle s'arrêtait au premier cadre, et le balayage de secours ne
/// voyait que les adresses de retour qu'un mot nul suivait par hasard : le
/// rapport d'un NOTREACHED de Chromium 32 bits citait des chaînes de
/// caractères comme cadres. Balayage de secours au pas de 4 octets.
unsafe fn collect_frames_x86(
    rip: usize,
    rsp: usize,
    rbp: usize,
    frames: &mut [(usize, bool); MAX_FRAMES],
) -> usize {
    let mut count = 1;
    frames[0] = (rip, true);
    let rsp = rsp & 0xffff_ffff;
    let mut fp = rbp & 0xffff_ffff;
    while count < MAX_FRAMES && fp >= rsp && fp - rsp < 8 * 1024 * 1024 {
        let (Some(next), Some(ret)) = (safe_read32(fp), safe_read32(fp + 4)) else {
            break;
        };
        let mut tmp = [0u8; 96];
        if ret == 0 || locate(ret as usize, &mut tmp) == 0 {
            break;
        }
        frames[count] = (ret as usize, true);
        count += 1;
        if next as usize <= fp {
            break;
        }
        fp = next as usize;
    }
    if count < 3 {
        let mut at = rsp & !3;
        let limit = at + 4096 * 4;
        while count < MAX_FRAMES && at < limit {
            let Some(word) = safe_read32(at) else {
                break;
            };
            let word = word as usize;
            let mut tmp = [0u8; 96];
            if word != frames[count - 1].0 && likely_code(word) && locate(word, &mut tmp) != 0 {
                frames[count] = (word, false);
                count += 1;
            }
            at += 4;
        }
    }
    count
}

/// Premier mot lisible à partir de `start`, page après page, à moins de
/// `span` octets de `start` (#2756).
fn first_readable(start: usize, span: usize, readable: impl Fn(usize) -> bool) -> Option<usize> {
    let mut at = start;
    while at < start + span {
        if readable(at) {
            return Some(at);
        }
        at = (at & !4095) + 4096;
    }
    None
}

extern "C" fn on_signal(sig: i32, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    unsafe {
        // Faute du programme Windows : exception SEH qu'il peut rattraper.
        if crate::dlls::seh_hw::on_fault(sig, info, ctx) {
            return;
        }
        let code = report(sig, info, ctx);
        crate::dlls::kernel32::record_exit_code(code);
        // Comme sous Windows, la mort du processus ferme ses jobs (#1966).
        crate::dlls::jobs::on_crash();
        // Ses fichiers « effacés à la fermeture » aussi (#2040).
        crate::dlls::doomed::on_exit();
        libc::_exit(crate::dlls::kernel32::linux_exit_status(code));
    }
}

/// Écrit le diagnostic d'une faute (journal, écran bleu, stderr) et renvoie
/// le code d'exception Windows. Appelé aussi par le gestionnaire de
/// `quality`, qui s'installe après celui-ci, avant son propre dump.
pub(crate) unsafe fn report(sig: i32, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) -> u32 {
    // Faute matérielle : plantage pour winlux-open (#2272).
    crate::dlls::kernel32::record_crash();
    // Processus figés par celui-ci (Crashpad en plein vidage) : relancés
    // avant toute autre chose, sinon ils restent figés pour toujours (#1787).
    crate::dlls::electron_win32::resume_suspended();
    {
        let uc = ctx as *mut libc::ucontext_t;
        let rip = (*uc).uc_mcontext.gregs[libc::REG_RIP as usize] as usize;
        let rsp = (*uc).uc_mcontext.gregs[libc::REG_RSP as usize] as usize;
        let rbp = (*uc).uc_mcontext.gregs[libc::REG_RBP as usize] as usize;
        let rax = (*uc).uc_mcontext.gregs[libc::REG_RAX as usize] as usize;
        let rcx = (*uc).uc_mcontext.gregs[libc::REG_RCX as usize] as usize;
        let rdx = (*uc).uc_mcontext.gregs[libc::REG_RDX as usize] as usize;
        let addr = (*info).si_addr() as usize;
        // Faute d'un programme en espace utilisateur : aucun arrêt du noyau
        // n'a lieu, d'où un seul « stop code » APPLICATION_FAILURE ; le type
        // de faute est dans `what` (#1308).
        let stop_code = APPLICATION_STOP_CODE;
        let (what, code) = match sig {
            // __fastfail : code d'échec dans RCX, noté avec les registres (#2287).
            libc::SIGSEGV if crate::dlls::seh_hw::is_fastfail(uc) => {
                (b"STATUS_STACK_BUFFER_OVERRUN".as_slice(), 0xC000_0409u32)
            }
            libc::SIGSEGV | libc::SIGBUS if is_stack_overflow(addr, rsp) => {
                (b"EXCEPTION_STACK_OVERFLOW".as_slice(), 0xC000_00FDu32)
            }
            libc::SIGSEGV | libc::SIGBUS => {
                (b"EXCEPTION_ACCESS_VIOLATION".as_slice(), 0xC000_0005u32)
            }
            libc::SIGILL => (b"EXCEPTION_ILLEGAL_INSTRUCTION".as_slice(), 0xC000_001D),
            libc::SIGTRAP => (b"EXCEPTION_BREAKPOINT".as_slice(), 0x8000_0003),
            libc::SIGFPE => (b"EXCEPTION_INT_DIVIDE_BY_ZERO".as_slice(), 0xC000_0094),
            _ => (b"UNEXPECTED_SIGNAL".as_slice(), 0xC000_0001),
        };

        let mut module = [0u8; 96];
        let module_len = locate(rip, &mut module);
        let mut frames = [(0usize, false); MAX_FRAMES];
        let frame_count = collect_frames(rip, rsp, rbp, &mut frames);

        // Écrire le dump dans le journal
        write_crash_log(
            sig,
            what,
            stop_code,
            code,
            [rip, rsp, rbp, rax, rcx, rdx, addr],
            &module[..module_len],
            &frames[..frame_count],
        );

        // Afficher le diagnostic sur stderr
        write_literal(CRASH_HEADLINE.as_bytes());
        write_literal(what);
        write_literal(b"\nwinlux: stop code: ");
        write_literal(stop_code);
        write_literal(b"\nwinlux: rip=0x");
        write_hex(rip);
        write_literal(b" addr=0x");
        write_hex(addr);
        write_literal(b" rsp=0x");
        write_hex(rsp);
        write_literal(b"\nwinlux: rbp=0x");
        write_hex(rbp);
        write_literal(b" rax=0x");
        write_hex(rax);
        write_literal(b" rcx=0x");
        write_hex(rcx);
        write_literal(b" rdx=0x");
        write_hex(rdx);
        write_literal(b"\n");
        // Fil fautif (#2405) : tid Linux, celui des lignes de tas et de fils,
        // et heure monotone comparable à WINLUX_THREAD_TRACE.
        write_fault_thread();

        // Dump complet des registres x86-64
        write_literal(b"winlux: rax=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RAX as usize] as usize);
        write_literal(b" rbx=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RBX as usize] as usize);
        write_literal(b" rcx=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RCX as usize] as usize);
        write_literal(b" rdx=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RDX as usize] as usize);
        write_literal(b"\nwinlux: rsi=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RSI as usize] as usize);
        write_literal(b" rdi=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RDI as usize] as usize);
        write_literal(b" rbp=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_RBP as usize] as usize);
        write_literal(b"\nwinlux: r8=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R8 as usize] as usize);
        write_literal(b" r9=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R9 as usize] as usize);
        write_literal(b" r10=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R10 as usize] as usize);
        write_literal(b" r11=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R11 as usize] as usize);
        write_literal(b"\nwinlux: r12=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R12 as usize] as usize);
        write_literal(b" r13=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R13 as usize] as usize);
        write_literal(b" r14=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R14 as usize] as usize);
        write_literal(b" r15=0x");
        write_hex((*uc).uc_mcontext.gregs[libc::REG_R15 as usize] as usize);
        write_literal(b"\n");

        // Mode WINLUX_HEAP_DIAG=page (#2158) : bloc de tas qui contient
        // l'adresse fautive ou la valeur d'un registre.
        if crate::dlls::tas_page::enabled() {
            let g = |r: i32| (*uc).uc_mcontext.gregs[r as usize] as usize;
            let values: [(&[u8], usize); 16] = [
                (b"addr", addr),
                (b"rax", g(libc::REG_RAX)),
                (b"rbx", g(libc::REG_RBX)),
                (b"rcx", g(libc::REG_RCX)),
                (b"rdx", g(libc::REG_RDX)),
                (b"rsi", g(libc::REG_RSI)),
                (b"rdi", g(libc::REG_RDI)),
                (b"r8", g(libc::REG_R8)),
                (b"r9", g(libc::REG_R9)),
                (b"r10", g(libc::REG_R10)),
                (b"r11", g(libc::REG_R11)),
                (b"r12", g(libc::REG_R12)),
                (b"r13", g(libc::REG_R13)),
                (b"r14", g(libc::REG_R14)),
                (b"r15", g(libc::REG_R15)),
                (b"rbp", rbp),
            ];
            for (name, value) in values {
                write_heap_page(name, value);
            }
        }

        // Modules dont le bloc TLS manque dans ce fil : un accès à une
        // variable __declspec(thread) y lirait l'adresse 0.
        write_missing_tls();
        // WINLUX_CRASH_STRINGS=1 : textes visés par la pile et les
        // registres (nom de module ou de méthode appelé par un script…).
        if crash_strings_wanted() {
            let g = |r: i32| (*uc).uc_mcontext.gregs[r as usize] as usize;
            for r in [
                libc::REG_RBX,
                libc::REG_RCX,
                libc::REG_RDX,
                libc::REG_RSI,
                libc::REG_RDI,
                libc::REG_R8,
                libc::REG_R9,
                libc::REG_R12,
                libc::REG_R13,
                libc::REG_R14,
                libc::REG_R15,
            ] {
                write_text_at(g(r), 1);
            }
            let mut at = rsp & !7;
            for _ in 0..4096 {
                let Some(w) = safe_read(at) else { break };
                write_text_at(w, 2);
                at += 8;
            }
        }

        // Identification du module (try_lock pour rester async-signal-safe)
        if module_len > 0 {
            write_literal(b"winlux: module=");
            write_literal(&module[..module_len]);
            write_literal(b"\n");
        }
        // Mot au sommet de la pile : l'adresse de retour de l'appelant quand
        // la faute suit un appel vers une adresse invalide (rip = addr), même
        // hors de tout module connu (code produit par un JIT) ; puis la pile
        // d'appels, aussi écrite dans le journal (#1308).
        if !is_stack_overflow(addr, rsp) {
            if let Some(top) = safe_read(rsp & !7) {
                write_literal(b"winlux: [rsp]=0x");
                write_hex(top);
                write_place(top);
                write_literal(b"\n");
            }
        }
        for (i, &(frame, sure)) in frames[..frame_count].iter().enumerate().skip(1) {
            write_literal(b"winlux: cadre ");
            write_fd_dec(crate::log::diag_fd(), i as u64);
            write_literal(if sure { b" 0x" } else { b" ?0x" });
            write_hex(frame);
            write_place(frame);
            write_literal(b"\n");
        }
        // WINLUX_WOW32_HISTORY : un fail-fast venu du code x86 ou une faute
        // fatale finit ici sans passer par ExitProcess ; l'historique de
        // chaque fil x86 est écrit quand même, sur stderr seulement (#2426).
        crate::wow32::dump_history_in_signal(what);
        code
    }
}

unsafe fn write_crash_log(
    sig: i32,
    what: &[u8],
    stop_code: &[u8],
    code: u32,
    regs: [usize; 7],
    module: &[u8],
    frames: &[(usize, bool)],
) {
    let [rip, rsp, rbp, rax, rcx, rdx, addr] = regs;
    // Dossier du compte, préparé par install() (#633) : rien à créer ici.
    let Some(paths) = crate::journal::signal_paths() else {
        return;
    };
    let fd = libc::open(
        paths.crash_log.as_ptr(),
        libc::O_WRONLY | libc::O_CREAT | libc::O_APPEND | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        0o600,
    );
    if fd < 0 {
        return;
    }

    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    libc::clock_gettime(libc::CLOCK_REALTIME, &mut ts);

    write_fd(fd, b"[CRASH] ts=");
    write_fd_dec(fd, ts.tv_sec as u64);
    write_fd(fd, b" sig=");
    write_fd_dec(fd, sig as u64);
    write_fd(fd, b" stop=");
    write_fd(fd, stop_code);
    write_fd(fd, b" exception=");
    write_fd(fd, what);
    write_fd(fd, b" code=0x");
    write_fd_hex(fd, code as usize);
    write_fd(fd, b" exe=");
    if CRASH_EXE_LEN > 0 {
        write_fd(fd, crash_exe_name());
    } else {
        write_fd(fd, b"unknown");
    }
    write_fd(fd, b" module=");
    write_fd(
        fd,
        if module.is_empty() {
            b"inconnu"
        } else {
            module
        },
    );
    write_fd(fd, b" pid=");
    write_fd_dec(fd, libc::getpid() as u64);
    if CRASH_EXE_PATH_LEN > 0 {
        write_fd(fd, b"\n  path=");
        write_fd(fd, crash_exe_path());
    }
    write_fd(fd, b"\n  rip=0x");
    write_fd_hex(fd, rip);
    write_fd(fd, b" rsp=0x");
    write_fd_hex(fd, rsp);
    write_fd(fd, b" rbp=0x");
    write_fd_hex(fd, rbp);
    write_fd(fd, b"\n  rax=0x");
    write_fd_hex(fd, rax);
    write_fd(fd, b" rcx=0x");
    write_fd_hex(fd, rcx);
    write_fd(fd, b" rdx=0x");
    write_fd_hex(fd, rdx);
    write_fd(fd, b" addr=0x");
    write_fd_hex(fd, addr);
    write_fd(fd, b"\n");
    for (i, &(frame, sure)) in frames.iter().enumerate() {
        write_fd(fd, b"  frame#");
        write_fd_dec(fd, i as u64);
        write_fd(fd, if sure { b" 0x" } else { b" ?0x" });
        write_fd_hex(fd, frame);
        let mut place = [0u8; 96];
        let n = locate(frame, &mut place);
        if n > 0 {
            write_fd(fd, b" ");
            write_fd(fd, &place[..n]);
        }
        write_fd(fd, b"\n");
    }

    libc::close(fd);

    // Écrire aussi un fichier BSOD que le shell peut lire pour afficher l'écran bleu
    let bfd = libc::open(
        paths.crash_bsod.as_ptr(),
        libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        0o600,
    );
    if bfd >= 0 {
        write_fd(bfd, stop_code);
        write_fd(bfd, b"\n");
        write_fd(bfd, what);
        write_fd(bfd, b"\n0x");
        write_fd_hex(bfd, code as usize);
        write_fd(bfd, b"\n0x");
        write_fd_hex(bfd, rip);
        write_fd(bfd, b"\n");
        if CRASH_EXE_LEN > 0 {
            write_fd(bfd, crash_exe_name());
        } else {
            write_fd(bfd, b"unknown.exe");
        }
        write_fd(bfd, b"\n");
        write_fd(bfd, module);
        write_fd(bfd, b"\n");
        libc::close(bfd);
    }
}

unsafe fn write_fd(fd: i32, s: &[u8]) {
    let _ = libc::write(fd, s.as_ptr() as *const libc::c_void, s.len());
}

unsafe fn write_fd_hex(fd: i32, mut n: usize) {
    let mut b = [0u8; 16];
    for i in (0..16).rev() {
        b[i] = b"0123456789abcdef"[n & 15];
        n >>= 4;
    }
    write_fd(fd, &b);
}

unsafe fn write_fd_dec(fd: i32, mut n: u64) {
    let mut b = [0u8; 20];
    let mut i = 20;
    if n == 0 {
        write_fd(fd, b"0");
        return;
    }
    while n > 0 {
        i -= 1;
        b[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    write_fd(fd, &b[i..]);
}

/// Stop code d'une faute en espace utilisateur (#1308).
const APPLICATION_STOP_CODE: &[u8] = b"APPLICATION_FAILURE";

/// Première ligne du diagnostic sur stderr, accentuée (#1307).
const CRASH_HEADLINE: &str = "\nwinlux: le programme a planté : ";

/// « module+décalage » d'une adresse, précédé d'une espace, si connu.
unsafe fn write_place(addr: usize) {
    let mut place = [0u8; 96];
    let n = locate(addr, &mut place);
    if n > 0 {
        write_literal(b" ");
        write_literal(&place[..n]);
    }
}

/// Une ligne `winlux: tas page <nom>=0x… bloc 0x… taille … servie … +décalage
/// alloué n°… fil … [libéré n°… fil …|vivant]` si la valeur tombe dans un bloc
/// du mode page (#2158) ; rien sinon. Sans allocation.
unsafe fn write_heap_page(name: &[u8], value: usize) {
    use crate::dlls::tas_page::{locate, Where};
    match locate(value) {
        Where::None => {}
        Where::Busy => {
            write_literal(b"winlux: tas page ");
            write_literal(name);
            write_literal(b" : registre du tas pris, bloc inconnu\n");
        }
        Where::Block {
            ptr,
            size,
            served,
            alloc_seq,
            alloc_tid,
            free_seq,
            free_tid,
            alloc_frames,
            free_frames,
            offset,
        } => {
            write_literal(b"winlux: tas page ");
            write_literal(name);
            write_literal(b"=0x");
            write_hex(value);
            write_literal(b" bloc 0x");
            write_hex(ptr);
            write_literal(b" taille ");
            write_fd_dec(crate::log::diag_fd(), size as u64);
            write_literal(b" servie ");
            write_fd_dec(crate::log::diag_fd(), served as u64);
            write_literal(if offset < 0 { b" -" } else { b" +" });
            write_fd_dec(crate::log::diag_fd(), offset.unsigned_abs() as u64);
            write_literal(if offset < 0 {
                b" (avant le bloc)".as_slice()
            } else if offset as usize >= size {
                b" (au-dela de la taille)".as_slice()
            } else {
                b" (dans le bloc)".as_slice()
            });
            write_literal(b" alloue n");
            write_fd_dec(crate::log::diag_fd(), alloc_seq);
            write_literal(b" fil ");
            write_fd_dec(crate::log::diag_fd(), alloc_tid as u64);
            if free_seq == 0 {
                write_literal(b" vivant\n");
            } else {
                write_literal(b" libere n");
                write_fd_dec(crate::log::diag_fd(), free_seq);
                write_literal(b" fil ");
                write_fd_dec(crate::log::diag_fd(), free_tid as u64);
                write_literal(b"\n");
            }
            write_heap_frames(name, b"allocation", &alloc_frames);
            if free_seq != 0 {
                write_heap_frames(name, b"liberation", &free_frames);
            }
        }
    }
}

fn crash_strings_wanted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WINLUX_CRASH_STRINGS").is_some())
}

/// Écrit `winlux: texte@0x… « … »` si `p` (ou, à `depth` > 1, le pointeur
/// lu en `p`) vise au moins six caractères ASCII imprimables, ou UTF-16.
unsafe fn write_text_at(p: usize, depth: u32) {
    if p < 0x10000 || p & 1 != 0 {
        return;
    }
    let mut buf = [0u8; 64];
    let mut n = 0;
    let mut wide = false;
    'scan: for w in 0..8 {
        let Some(word) = safe_read(p + w * 8) else {
            break;
        };
        for b in word.to_le_bytes() {
            if n == 1 && b == 0 && buf[0] != 0 {
                wide = true;
            }
            if wide {
                if (n % 2 == 1) != (b == 0) && !(n % 2 == 0 && (0x20..0x7f).contains(&b)) {
                    break 'scan;
                }
                if n % 2 == 0 && !(0x20..0x7f).contains(&b) {
                    break 'scan;
                }
            } else if !(0x20..0x7f).contains(&b) {
                break 'scan;
            }
            if n < buf.len() {
                buf[n] = b;
            }
            n += 1;
        }
    }
    let chars = if wide { n / 2 } else { n };
    if chars >= 6 {
        write_literal(b"winlux: texte@0x");
        write_hex(p);
        write_literal(b" ");
        let mut out = [0u8; 64];
        let mut k = 0;
        for (i, &b) in buf[..n.min(64)].iter().enumerate() {
            if !wide || i % 2 == 0 {
                out[k] = b;
                k += 1;
            }
        }
        write_literal(&out[..k]);
        write_literal(b"\n");
    } else if depth > 1 {
        if let Some(q) = safe_read(p) {
            write_text_at(q, depth - 1);
        }
    }
}

/// `winlux: TLS absent dans ce fil : <module>` pour chaque module à TLS
/// statique dont l'entrée du tableau ThreadLocalStoragePointer est nulle.
/// Sans allocation ; la liste des modules est prise par try_lock.
unsafe fn write_missing_tls() {
    let teb = crate::process::teb();
    if teb == 0 {
        return;
    }
    let Some(array) = safe_read(teb + crate::process::TEB_TLS_POINTER) else {
        return;
    };
    let Ok(mods) = crate::loader::MODULES.try_lock() else {
        return;
    };
    for m in mods.iter() {
        let Some(t) = &m.tls else { continue };
        if t.slot >= crate::loader::TLS_MODULE_SLOTS {
            continue;
        }
        let entry = if array == 0 {
            None
        } else {
            safe_read(array + t.slot * 8)
        };
        if entry.unwrap_or(0) == 0 {
            write_literal(b"winlux: TLS absent dans ce fil : ");
            write_literal(m.name.as_bytes());
            write_literal(b"\n");
        }
    }
}

/// `winlux: fil <tid> @<secondes>.<microsecondes>` (CLOCK_MONOTONIC).
/// Async-signal-safe : gettid et clock_gettime sont des appels système.
unsafe fn write_fault_thread() {
    let tid = libc::syscall(libc::SYS_gettid) as u64;
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t);
    write_literal(b"winlux: fil ");
    write_fd_dec(crate::log::diag_fd(), tid);
    write_literal(b" @");
    write_fd_dec(crate::log::diag_fd(), t.tv_sec as u64);
    write_literal(b".");
    let us = (t.tv_nsec / 1000) as u64;
    // Six chiffres, zéros en tête compris.
    let mut d = [b'0'; 6];
    let mut v = us;
    for i in (0..6).rev() {
        d[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    write_literal(&d);
    write_literal(b"\n");
}

/// `winlux: tas page <nom> pile <quoi> : ?0x… module+0x… …` (#2379) :
/// adresses de retour probables relevées sur la pile à l'allocation ou à
/// la libération du bloc.
unsafe fn write_heap_frames(name: &[u8], what: &[u8], frames: &[usize]) {
    write_literal(b"winlux: tas page ");
    write_literal(name);
    write_literal(b" pile ");
    write_literal(what);
    write_literal(b" :");
    for &f in frames.iter().take_while(|&&f| f != 0) {
        write_literal(b" ?0x");
        write_hex(f);
        write_place(f);
    }
    write_literal(b"\n");
}

unsafe fn write_literal(s: &[u8]) {
    // Descripteur de diagnostic, pas le tube d'un programme (#2515).
    let fd = crate::log::diag_fd();
    if fd >= 0 {
        let _ = libc::write(fd, s.as_ptr() as *const libc::c_void, s.len());
    }
}

unsafe fn write_hex(mut n: usize) {
    let mut b = [0u8; 16];
    for i in (0..16).rev() {
        b[i] = b"0123456789abcdef"[n & 15];
        n >>= 4;
    }
    write_literal(&b);
}

/// Échec sans signal (fonction Windows absente, erreur interne du runtime) :
/// même format de journal que les fautes, plus un fichier `crash-offer` que
/// le bureau surveille pour proposer le signalement sans écran bleu.
pub fn record_failure(exception: &str, detail: &str) {
    write_failure(exception, 0, detail, true);
}

/// Exception Windows que ni le programme ni son filtre n'ont prise en charge
/// (#3183) : même entrée `[CRASH]` avec son vrai code, écrite dans tous les
/// cas. `offer` : le fichier `crash-offer` n'est déposé que si un lanceur
/// (winlux-open) attend ce plantage ; sinon la boîte locale le signale déjà.
pub fn record_unhandled_exception(code: u32, detail: &str, offer: bool) {
    write_failure("UNHANDLED_EXCEPTION", code, detail, offer);
}

/// Cadres utiles d'une pile Rust affichée (`N: symbole` puis `at fichier:ligne`),
/// sans la mécanique de la panique elle-même ; 40 au plus.
pub fn panic_frames(text: &str) -> Vec<String> {
    let mut frames: Vec<String> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if let Some(at) = t.strip_prefix("at ") {
            if let Some(last) = frames.last_mut() {
                let at = at.rsplit("/src/").next().unwrap_or(at);
                last.push_str(&format!(" ({at})"));
            }
            continue;
        }
        let Some((num, symbol)) = t.split_once(": ") else {
            continue;
        };
        if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        frames.push(symbol.to_string());
    }
    let noise = |f: &String| {
        f.starts_with("std::panicking")
            || f.starts_with("core::panicking")
            || f.starts_with("std::backtrace")
            || f.starts_with("std::rt::")
            || f.starts_with("std::sys::backtrace")
            || f.contains("rust_begin_unwind")
            || f.contains("crash::install::{{closure}}")
            || f.starts_with("<alloc::boxed::Box<F,A> as core::ops::function::Fn")
    };
    let start = frames.iter().position(|f| !noise(f)).unwrap_or(0);
    frames
        .into_iter()
        .skip(start)
        .filter(|f| !noise(f))
        .take(40)
        .collect()
}

fn write_failure(exception: &str, code: u32, detail: &str, offer: bool) {
    write_failure_frames(exception, code, detail, &[], offer);
}

fn write_failure_frames(exception: &str, code: u32, detail: &str, frames: &[String], offer: bool) {
    use std::io::Write;
    let Some(dir) = crate::journal::dir() else {
        return;
    };
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let exe = unsafe { String::from_utf8_lossy(crash_exe_name()).into_owned() };
    let path = unsafe { String::from_utf8_lossy(crash_exe_path()).into_owned() };
    let exe = if exe.is_empty() {
        "unknown".into()
    } else {
        exe
    };
    let mut entry = format!(
        "[CRASH] ts={ts} sig=0 stop=APPLICATION_FAILURE exception={exception} code=0x{code:X} exe={exe} module=inconnu pid={}\n",
        std::process::id()
    );
    if !path.is_empty() {
        entry.push_str(&format!("  path={path}\n"));
    }
    for line in detail.lines().take(40) {
        entry.push_str(&format!("  detail={line}\n"));
    }
    for (i, frame) in frames.iter().enumerate() {
        let frame: String = frame
            .chars()
            .filter(|c| !c.is_control())
            .take(300)
            .collect();
        entry.push_str(&format!("  frame#{i} {frame}\n"));
    }
    use std::os::unix::fs::OpenOptionsExt;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("crash.log"))
    {
        let _ = f.write_all(entry.as_bytes());
    }
    // Proposition de signalement : dans le dossier du compte, pour que le
    // bureau d'un autre compte ne la voie pas (#633).
    if offer {
        let _ = std::fs::write(dir.join("crash-offer"), format!("{ts}\n{exe}\n"));
    }
}

/// SetErrorMode : pas de boîte « Application Error » (Microsoft Learn,
/// SetErrorMode et UnhandledExceptionFilter).
pub const SEM_NOGPFAULTERRORBOX: u32 = 0x0002;
/// WerSetFlags : pas d'interface de rapport d'erreurs. Valeur lue dans
/// windows-rs (MIT, `Win32::System::ErrorReporting`) ; le werapi.h de
/// mingw-w64 ne la définit pas.
pub const WER_FAULT_REPORTING_NO_UI: u32 = 0x0020;

/// Faut-il montrer la boîte de plantage locale (#3183) ? Quatre conditions,
/// toutes nécessaires :
/// - `marked` faux : aucun lanceur (winlux-open) n'attend ce plantage pour
///   l'afficher lui-même ;
/// - un affichage existe (sans DISPLAY ni WAYLAND_DISPLAY : silence total,
///   pour les passes automatiques) ;
/// - le programme n'a pas demandé SEM_NOGPFAULTERRORBOX ;
/// - ni WER_FAULT_REPORTING_NO_UI par WerSetFlags.
pub fn crash_box_wanted(marked: bool, display: bool, error_mode: u32, wer_flags: u32) -> bool {
    !marked
        && display
        && error_mode & SEM_NOGPFAULTERRORBOX == 0
        && wer_flags & WER_FAULT_REPORTING_NO_UI == 0
}

/// Texte de la boîte : ce qui a planté et où est le journal, rien de plus.
pub fn crash_box_text(
    lang: &str,
    exe: &str,
    code: u32,
    log: Option<&str>,
) -> (&'static str, String, &'static str) {
    let lang = lang.get(..2).unwrap_or("fr");
    let (title, head, rest, nolog, button) = match lang {
        "en" => (
            "Program stopped",
            "“{exe}” has stopped working.",
            "Unhandled exception 0x{code}. Details are in {log}.",
            "Unhandled exception 0x{code}. The details could not be written to the log.",
            "Close",
        ),
        "de" => (
            "Programm beendet",
            "„{exe}“ funktioniert nicht mehr.",
            "Unbehandelte Ausnahme 0x{code}. Details stehen in {log}.",
            "Unbehandelte Ausnahme 0x{code}. Die Details konnten nicht protokolliert werden.",
            "Schließen",
        ),
        "es" => (
            "Programa detenido",
            "«{exe}» ha dejado de funcionar.",
            "Excepción no controlada 0x{code}. Los detalles están en {log}.",
            "Excepción no controlada 0x{code}. No se pudieron guardar los detalles en el registro.",
            "Cerrar",
        ),
        _ => (
            "Programme arrêté",
            "« {exe} » a cessé de fonctionner.",
            "Exception 0x{code} non gérée. Le détail est dans {log}.",
            "Exception 0x{code} non gérée. Le détail n’a pas pu être écrit dans le journal.",
            "Fermer",
        ),
    };
    let code = format!("{code:08X}");
    let rest = match log {
        Some(log) => rest.replace("{log}", log),
        None => nolog.to_string(),
    };
    let text = format!(
        "{}\n\n{}",
        head.replace("{exe}", exe),
        rest.replace("{code}", &code)
    );
    (title, text, button)
}

/// Boîte GTK d'erreur : titre, texte (tête, ligne vide, suite) et bouton en
/// arguments.
const CRASH_DIALOG: &str = "import sys\nimport gi\ngi.require_version('Gtk', '3.0')\nfrom gi.repository import Gtk\n\
title, text, button = sys.argv[1], sys.argv[2], sys.argv[3]\nhead, _, rest = text.partition('\\n\\n')\n\
d = Gtk.MessageDialog(message_type=Gtk.MessageType.ERROR, buttons=Gtk.ButtonsType.NONE, text=head)\n\
d.add_button(button, Gtk.ResponseType.OK)\nd.set_default_response(Gtk.ResponseType.OK)\n\
d.set_title(title)\nd.format_secondary_text(rest)\nd.set_keep_above(True)\nd.run()\n";

/// Nom affiché du programme planté.
pub fn crash_exe_display() -> String {
    let exe = unsafe { String::from_utf8_lossy(crash_exe_name()).into_owned() };
    if exe.is_empty() {
        "unknown".into()
    } else {
        exe
    }
}

/// Lance la boîte sans l'attendre : le processus planté sort aussitôt avec
/// son code, la boîte vit à part (son propre groupe, aucun descripteur du
/// programme). Aucun envoi, aucun réseau : python3 n'affiche que le texte.
pub fn show_crash_box(code: u32) {
    use std::os::unix::process::CommandExt;
    let lang = crate::permissions::interface_lang();
    let log = crate::journal::dir().map(|d| d.join("crash.log").display().to_string());
    let (title, text, button) = crash_box_text(&lang, &crash_exe_display(), code, log.as_deref());
    let mut cmd = std::process::Command::new("python3");
    cmd.args(["-I", "-c", CRASH_DIALOG, title, &text, button])
        .env("NO_AT_BRIDGE", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    // SAFETY: close_range est un appel système, sûr entre fork et exec. Les
    // tubes du programme ne doivent pas rester ouverts dans la boîte (un
    // parent qui lit jusqu'à la fin attendrait sa fermeture).
    unsafe {
        cmd.pre_exec(|| {
            libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32);
            Ok(())
        });
    }
    let _ = cmd.spawn();
}

/// Limites qui font refuser la création d'un thread (EAGAIN) : threads du
/// processus, mémoire, nombre de zones mappées (une pile mmap refusée rend
/// aussi EAGAIN), RLIMIT_NPROC/AS/STACK, cgroup pids, réglages du
/// noyau (#767). Une ligne, pour le journal.
pub fn thread_limits_report() -> String {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let field = |text: &str, key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|| "?".into())
    };
    let limit = |r: libc::__rlimit_resource_t| {
        let mut rl = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        let show = |v: libc::rlim_t| {
            if v == libc::RLIM_INFINITY {
                "illimité".to_string()
            } else {
                v.to_string()
            }
        };
        if unsafe { libc::getrlimit(r, &mut rl) } == 0 {
            format!("{}/{}", show(rl.rlim_cur), show(rl.rlim_max))
        } else {
            "?".into()
        }
    };
    let status = read("/proc/self/status");
    let meminfo = read("/proc/meminfo");
    // cgroup v2 : « 0::/chemin ».
    let cgroup = read("/proc/self/cgroup")
        .lines()
        .find_map(|l| l.strip_prefix("0::").map(str::to_string))
        .unwrap_or_default();
    let pids = |f: &str| {
        let v = read(&format!("/sys/fs/cgroup{cgroup}/{f}"));
        if v.is_empty() {
            "?".into()
        } else {
            v.trim().to_string()
        }
    };
    format!(
        "limites des threads : threads {} ; VmSize {} ; VmRSS {} ; \
         zones {} sur max_map_count {} ; RLIMIT_NPROC {} ; RLIMIT_AS {} ; RLIMIT_STACK {} ; threads-max {} ; pid_max {} ; \
         overcommit {} ; MemAvailable {} ; Committed_AS {} ; CommitLimit {} ; \
         cgroup {cgroup} pids {}/{}",
        field(&status, "Threads:"),
        field(&status, "VmSize:"),
        field(&status, "VmRSS:"),
        read("/proc/self/maps").lines().count(),
        read("/proc/sys/vm/max_map_count").trim(),
        limit(libc::RLIMIT_NPROC),
        limit(libc::RLIMIT_AS),
        limit(libc::RLIMIT_STACK),
        read("/proc/sys/kernel/threads-max").trim(),
        read("/proc/sys/kernel/pid_max").trim(),
        read("/proc/sys/vm/overcommit_memory").trim(),
        field(&meminfo, "MemAvailable:"),
        field(&meminfo, "Committed_AS:"),
        field(&meminfo, "CommitLimit:"),
        pids("pids.current"),
        pids("pids.max"),
    )
}

unsafe extern "C" {
    fn backtrace(buf: *mut *mut libc::c_void, size: libc::c_int) -> libc::c_int;
    fn backtrace_symbols_fd(buf: *const *mut libc::c_void, size: libc::c_int, fd: libc::c_int);
}

const ABORT_FRAMES: usize = 48;
static mut ABORT_BUF: [*mut libc::c_void; ABORT_FRAMES] = [std::ptr::null_mut(); ABORT_FRAMES];

/// `WINLUX_ABORT_STACK=1` (#1774) : un abandon de la glibc (`free(): invalid
/// pointer`, `double free…`) écrit sur stderr la pile de l'appelant, ce que
/// ni gdb ni ptrace ne donnent dans l'invité. D'abord les adresses brutes
/// avec les symboles du runtime (sans allocation : le tas est abîmé), puis,
/// pour chacune, le module invité qui la contient s'il y en a un.
extern "C" fn on_abort(_sig: libc::c_int) {
    unsafe {
        let buf = &raw mut ABORT_BUF;
        let n = backtrace((*buf).as_mut_ptr(), ABORT_FRAMES as libc::c_int);
        let head = b"winlux: abandon (SIGABRT), pile de l'appelant :\n";
        libc::write(2, head.as_ptr().cast(), head.len());
        backtrace_symbols_fd((*buf).as_ptr(), n, 2);
        report_last_free();
        // Peut allouer : après la partie sûre, et le signal est remis à
        // son action par défaut (SA_RESETHAND) si cela abandonne à nouveau.
        let Ok(mods) = crate::loader::MODULES.try_lock() else {
            libc::signal(libc::SIGABRT, libc::SIG_DFL);
            libc::raise(libc::SIGABRT);
            return;
        };
        for i in 0..n.max(0) as usize {
            let a = (*buf)[i] as usize;
            if let Some(m) = mods.iter().find(|m| m.contains(a)) {
                let line = format!(
                    "winlux: abandon, cadre {i} : {}+{:#x}\n",
                    m.name,
                    a - m.base
                );
                libc::write(2, line.as_ptr().cast(), line.len());
            }
        }
        if let Ok((p, _)) = LAST_FREE.try_with(|c| c.get()) {
            if let Some(m) = mods.iter().find(|m| m.contains(p)) {
                let line = format!(
                    "winlux: abandon, le pointeur est dans l'image {}+{:#x}\n",
                    m.name,
                    p - m.base
                );
                libc::write(2, line.as_ptr().cast(), line.len());
            }
        }
        drop(mods);
        libc::signal(libc::SIGABRT, libc::SIG_DFL);
        libc::raise(libc::SIGABRT);
    }
}

static ABORT_STACK_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// Dernier pointeur rendu à `free`/`realloc` par l'invité sur ce fil.
    static LAST_FREE: std::cell::Cell<(usize, &'static str)> = const { std::cell::Cell::new((0, "")) };
}

/// Sous `WINLUX_ABORT_STACK` : note le pointeur que l'invité rend au tas,
/// pour que l'abandon de la glibc qui suit dise lequel (#1774).
#[inline]
pub fn note_free(p: usize, what: &'static str) {
    if ABORT_STACK_ON.load(std::sync::atomic::Ordering::Relaxed) {
        LAST_FREE.with(|c| c.set((p, what)));
    }
}

unsafe fn write_raw(b: &[u8]) {
    libc::write(2, b.as_ptr().cast(), b.len());
}

/// Écrit `v` en hexadécimal dans `out`, rend la partie écrite.
fn hex(v: usize, out: &mut [u8; 18]) -> &[u8] {
    out[0] = b'0';
    out[1] = b'x';
    for i in 0..16 {
        let d = ((v >> ((15 - i) * 4)) & 0xf) as u8;
        out[2 + i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
    }
    &out[..]
}

fn parse_hex(b: &[u8]) -> usize {
    let mut v = 0usize;
    for &c in b {
        let d = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => break,
        };
        v = (v << 4) | d as usize;
    }
    v
}

static mut MAPS_BUF: [u8; 8192] = [0; 8192];
static mut MAPS_LINE: [u8; 512] = [0; 512];

/// Ligne de /proc/self/maps qui contient `p` (sans allocation) : écrite
/// sur stderr ; rend (début, fin, lisible).
unsafe fn maps_line(p: usize) -> Option<(usize, usize, bool)> {
    let fd = libc::open(c"/proc/self/maps".as_ptr(), libc::O_RDONLY);
    if fd < 0 {
        return None;
    }
    let buf = &mut *(&raw mut MAPS_BUF);
    let line = &mut *(&raw mut MAPS_LINE);
    let mut len = 0usize;
    let mut found = None;
    'lire: loop {
        let n = libc::read(fd, buf.as_mut_ptr().cast(), buf.len());
        if n <= 0 {
            break;
        }
        for &c in &buf[..n as usize] {
            if c != b'\n' {
                if len < line.len() {
                    line[len] = c;
                    len += 1;
                }
                continue;
            }
            let l = &line[..len];
            if let Some(dash) = l.iter().position(|&c| c == b'-') {
                let start = parse_hex(&l[..dash]);
                let end = parse_hex(&l[dash + 1..]);
                if p >= start && p < end {
                    write_raw(b"winlux: abandon, zone du pointeur : ");
                    write_raw(l);
                    write_raw(b"\n");
                    let sp = l.iter().position(|&c| c == b' ').unwrap_or(0);
                    found = Some((start, end, l.get(sp + 1) == Some(&b'r')));
                    break 'lire;
                }
            }
            len = 0;
        }
    }
    libc::close(fd);
    if found.is_none() {
        write_raw(b"winlux: abandon, pointeur hors de toute zone de /proc/self/maps\n");
    }
    found
}

/// Dernier pointeur rendu au tas par ce fil : valeur, zone, module invité
/// et 64 octets autour (en-tête de bloc de la glibc compris).
unsafe fn report_last_free() {
    let Ok((p, what)) = LAST_FREE.try_with(|c| c.get()) else {
        return;
    };
    let mut h = [0u8; 18];
    write_raw(b"winlux: abandon, dernier pointeur rendu par ce fil (");
    write_raw(what.as_bytes());
    write_raw(b") : ");
    write_raw(hex(p, &mut h));
    write_raw(b"\n");
    if p == 0 {
        return;
    }
    let Some((start, end, readable)) = maps_line(p) else {
        return;
    };
    if !readable {
        return;
    }
    let from = p.saturating_sub(32).max(start) & !7;
    let to = (p + 32).min(end);
    let mut a = from;
    while a + 8 <= to {
        let v = (a as *const usize).read_volatile();
        write_raw(b"winlux: abandon,   ");
        write_raw(hex(a, &mut h));
        write_raw(b" : ");
        write_raw(hex(v, &mut h));
        // Texte lisible éventuel (chaîne libérée à tort ?).
        write_raw(b"  ");
        let bytes = v.to_le_bytes();
        let txt: [u8; 8] = bytes.map(|c| if (0x20..0x7f).contains(&c) { c } else { b'.' });
        write_raw(&txt);
        write_raw(b"\n");
        a += 8;
    }
}

fn install_abort_stack() {
    if std::env::var_os("WINLUX_ABORT_STACK").is_none_or(|v| v == "0") {
        return;
    }
    unsafe {
        // Premier appel hors signal : charge le dérouleur (libgcc_s).
        let buf = &raw mut ABORT_BUF;
        backtrace((*buf).as_mut_ptr(), 1);
        ABORT_STACK_ON.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_abort as *const () as usize;
        sa.sa_flags = libc::SA_ONSTACK | libc::SA_RESETHAND;
        libc::sigaction(libc::SIGABRT, &sa, std::ptr::null_mut());
    }
}

pub fn install() {
    install_abort_stack();
    crate::dlls::seh_hw::init();
    crate::journal::prepare_signal_paths();
    unsafe {
        // Erreur interne du runtime (panique Rust) : même chemin de signalement.
        std::panic::set_hook(Box::new(|info| {
            let mut detail = format!("{info}");
            // Thread refusé par le noyau (#767) : dire quelle limite et où.
            if detail.contains("failed to spawn thread") {
                detail.push('\n');
                detail.push_str(&thread_limits_report());
                detail.push_str(&format!(
                    "\nappelant : {}",
                    std::backtrace::Backtrace::force_capture()
                ));
            }
            eprintln!("winlux: erreur interne : {detail}");
            // Pile de la panique, toujours : le rapport se suffit, sans
            // reproduire (fichier:ligne grâce à debug = 1).
            let frames = panic_frames(&std::backtrace::Backtrace::force_capture().to_string());
            write_failure_frames("WINLUX_INTERNAL_ERROR", 0, &detail, &frames, true);
        }));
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
        sa.sa_sigaction = on_signal as *const () as usize;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Panique : la pile utile, sans la mécanique de std (rapport sans
    /// reproduction).
    #[test]
    fn pile_de_panique_sans_la_mecanique() {
        let texte = "   0: std::backtrace::Backtrace::force_capture
             at /rustc/abc/library/std/src/backtrace.rs:312:13
   1: winlux::crash::install::{{closure}}
             at ./runtime/src/crash.rs:950:26
   2: std::panicking::rust_panic_with_hook
   3: core::panicking::panic_fmt
   4: winlux::dlls::user32::CreateWindowExW
             at ./runtime/src/dlls/user32.rs:1200:9
   5: winlux::main
             at ./runtime/src/main.rs:40:5
   6: std::rt::lang_start_internal";
        let pile = panic_frames(texte);
        assert_eq!(
            pile,
            vec![
                "winlux::dlls::user32::CreateWindowExW (dlls/user32.rs:1200:9)".to_string(),
                "winlux::main (main.rs:40:5)".to_string()
            ]
        );
    }

    /// Variable qui fait de `fastfail_enfant` le processus enfant (#2287).
    const FASTFAIL_ENFANT: &str = "WINLUX_TEST_FASTFAIL_ENFANT";

    /// Partie enfant : pose le gestionnaire de plantage puis exécute un vrai
    /// `int 0x29` (code d'échec 7, FAST_FAIL_FATAL_APP_EXIT). Ne fait rien
    /// dans l'exécuteur ordinaire.
    #[test]
    fn fastfail_enfant() {
        if std::env::var_os(FASTFAIL_ENFANT).is_none() {
            return;
        }
        install();
        unsafe { std::arch::asm!("int 0x29", in("rcx") 7usize, options(noreturn)) };
    }

    #[test]
    fn fastfail_rapporte_stack_buffer_overrun() {
        // Processus neuf, relancé sur le seul test enfant : jamais de fork
        // dans l'exécuteur multithread.
        let dir = std::env::temp_dir().join(format!("winlux-fastfail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "crash::tests::fastfail_enfant",
                "--test-threads=1",
            ])
            .env(FASTFAIL_ENFANT, "1")
            .env("WINLUX_JOURNAL_DIR", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break st;
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("processus enfant bloqué plus de 60 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let mut err = String::new();
        use std::io::Read;
        let _ = child.stderr.take().unwrap().read_to_string(&mut err);
        let log = std::fs::read_to_string(dir.join("crash.log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        // Code de sortie 0xC0000409 : Linux n'en garde que l'octet bas.
        assert_eq!(status.code(), Some(0x09), "{status:?}\n{err}");
        assert!(err.contains("STATUS_STACK_BUFFER_OVERRUN"), "{err}");
        assert!(!err.contains("EXCEPTION_ACCESS_VIOLATION"), "{err}");
        // #2405 : le rapport nomme le fil fautif, avec l'heure monotone.
        let fil = err
            .lines()
            .find(|l| l.starts_with("winlux: fil "))
            .unwrap_or_else(|| panic!("{err}"));
        let (tid, at) = fil["winlux: fil ".len()..].split_once(" @").unwrap();
        assert!(tid.parse::<u64>().unwrap() > 0, "{fil}");
        let (s, us) = at.split_once('.').unwrap();
        assert!(s.parse::<u64>().is_ok() && us.len() == 6, "{fil}");
        assert!(log.is_empty() || log.contains("c0000409"), "{log}");
    }

    /// Variable qui fait de `tas_page_enfant` le processus enfant (#2158) :
    /// `apres` lit un bloc après HeapFree, `depasse` lit au-delà de sa fin.
    const TAS_PAGE_ENFANT: &str = "WINLUX_TEST_TAS_PAGE_ENFANT";

    #[test]
    fn tas_page_enfant() {
        let Some(mode) = std::env::var_os(TAS_PAGE_ENFANT) else {
            return;
        };
        install();
        unsafe {
            let p = crate::dlls::kernel32::heap_alloc(0, 8, 40) as *const u64;
            if mode == "apres" {
                crate::dlls::kernel32::heap_free(0, 0, p as *mut _);
                std::ptr::read_volatile(p.add(1));
            } else {
                // 40 demandés, 48 servis : l'octet 48 est sur la page de garde.
                std::ptr::read_volatile(p.add(6));
            }
        }
        unreachable!("la lecture devait fauter");
    }

    fn tas_page_lancer(mode: &str) -> String {
        let dir =
            std::env::temp_dir().join(format!("winlux-taspage-{mode}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "crash::tests::tas_page_enfant",
                "--test-threads=1",
            ])
            .env(TAS_PAGE_ENFANT, mode)
            .env("WINLUX_HEAP_DIAG", "page")
            .env("WINLUX_JOURNAL_DIR", &dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("processus enfant bloqué plus de 60 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut err = String::new();
        use std::io::Read;
        let _ = child.stderr.take().unwrap().read_to_string(&mut err);
        let _ = std::fs::remove_dir_all(&dir);
        err
    }

    /// #2158 : une lecture après HeapFree faute au moment même, et la faute
    /// nomme le bloc libéré ; un dépassement nomme un bloc vivant.
    #[test]
    fn tas_page_nomme_le_bloc_a_la_faute() {
        let err = tas_page_lancer("apres");
        assert!(err.contains("EXCEPTION_ACCESS_VIOLATION"), "{err}");
        let line = err
            .lines()
            .find(|l| l.starts_with("winlux: tas page addr="))
            .unwrap_or_else(|| panic!("{err}"));
        assert!(
            line.contains("taille 40 servie 48 +8 (dans le bloc)"),
            "{line}"
        );
        assert!(line.contains(" libere n"), "{line}");
        // Piles d'allocation et de libération : au moins une adresse de
        // retour dans le code du binaire (ici, le test lui-même).
        for what in ["allocation", "liberation"] {
            let head = format!("winlux: tas page addr pile {what} :");
            let pile = err
                .lines()
                .find(|l| l.starts_with(&head))
                .unwrap_or_else(|| panic!("{err}"));
            assert!(pile.contains(" winlux+0x"), "{pile}");
        }

        let err = tas_page_lancer("depasse");
        let line = err
            .lines()
            .find(|l| l.starts_with("winlux: tas page addr="))
            .unwrap_or_else(|| panic!("{err}"));
        assert!(
            line.contains("taille 40 servie 48 +48 (au-dela de la taille)"),
            "{line}"
        );
        assert!(line.ends_with(" vivant"), "{line}");
    }

    #[test]
    fn premiere_page_lisible_apres_la_garde() {
        // RSP dans une page de garde : on reprend au début de la page suivante.
        let lisible = |a: usize| a >= 0x7000_1000;
        assert_eq!(
            first_readable(0x7000_0d70, 64 * 1024, lisible),
            Some(0x7000_1000)
        );
        // Déjà lisible : le mot lui-même.
        assert_eq!(
            first_readable(0x7000_1d70, 64 * 1024, lisible),
            Some(0x7000_1d70)
        );
        // Rien de lisible dans la fenêtre : pas de balayage.
        assert_eq!(first_readable(0x10, 64 * 1024, |_| false), None);
    }

    /// Pile préparée (#2756) : une page de garde illisible où pointe RSP,
    /// puis une page lisible portant une adresse de retour dans notre code.
    /// Aucun vrai débordement : le résultat ne dépend ni du compilateur ni
    /// de la pile de signal.
    /// Un seul test de sondage à la fois (#1264). Le sondage n'a plus
    /// d'état commun (#1481) ; le verrou garde les pages préparées des tests.
    fn probe_for_test() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn appelants_releves_au_dessus_de_la_garde() {
        unsafe {
            let _probe = probe_for_test();
            let base = libc::mmap(
                std::ptr::null_mut(),
                3 * 4096,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            ) as usize;
            assert_ne!(base, libc::MAP_FAILED as usize);
            assert_eq!(libc::mprotect(base as *mut _, 4096, libc::PROT_NONE), 0);
            // Adresse dans le code du binaire de test (plage de `locate`).
            let retour = locate as *const () as usize + 1;
            *((base + 4096 + 0x100) as *mut usize) = retour;
            let mut frames = [(0usize, false); MAX_FRAMES];
            // RIP fautif quelconque, RSP dans la garde, RBP inexploitable.
            let n = collect_frames(0x1000, base + 0xd70, 0, &mut frames);
            libc::munmap(base as *mut _, 3 * 4096);
            assert!(n >= 2, "{:?}", &frames[..n]);
            assert_eq!(frames[1], (retour, false));
        }
    }

    #[test]
    fn mots_de_pile_x86_lus_par_moitie() {
        unsafe {
            let _probe = probe_for_test();
            // Cadre x86 : [ebp] = EBP précédent, [ebp+4] = retour.
            let pile: [u32; 4] = [0x7f68_64ac, 0x6296_b2af, 0, 0];
            let at = pile.as_ptr() as usize;
            assert_eq!(safe_read32(at), Some(0x7f68_64ac));
            assert_eq!(safe_read32(at + 4), Some(0x6296_b2af));
            assert_eq!(safe_read32(0), None);
            // Hors image x86 : la marche 64 bits reste celle d'avant.
            assert!(!in_x86_module(locate as *const () as usize));
        }
    }

    #[test]
    fn sondage_simultane_rend_le_mot_de_chaque_fil_1481() {
        let _probe = probe_for_test();
        // Deux fils sondent sans verrou, comme un gestionnaire de faute
        // d'un autre fil : chacun doit relire son propre mot.
        let fils: Vec<_> = (1..=4u64)
            .map(|k| {
                std::thread::spawn(move || {
                    let mot = Box::new(0x5a5a_0000_0000_0000u64 | k);
                    let at = &*mot as *const u64 as usize;
                    (0..20_000)
                        .filter(|_| unsafe { safe_read(at) } != Some(*mot as usize))
                        .count()
                })
            })
            .collect();
        let faux: usize = fils.into_iter().map(|f| f.join().unwrap()).sum();
        assert_eq!(faux, 0, "lectures rendues avec le mot d'un autre fil");
    }

    #[test]
    fn copie_par_tube_quand_le_noyau_refuse_1481() {
        unsafe {
            let page = 4096;
            let base = libc::mmap(
                std::ptr::null_mut(),
                2 * page,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            ) as usize;
            assert_ne!(base, libc::MAP_FAILED as usize);
            *(base as *mut usize) = 0x1481_0000_beef;
            libc::mprotect((base + page) as *mut _, page, libc::PROT_NONE);
            assert_eq!(safe_read_by_pipe(base), Some(0x1481_0000_beef));
            assert_eq!(safe_read_by_pipe(base + page), None);
            assert_eq!(safe_read(base), Some(0x1481_0000_beef));
            assert_eq!(safe_read(base + page), None);
            libc::munmap(base as *mut _, 2 * page);
        }
    }

    #[test]
    fn plantage_d_application_bien_nomme() {
        assert_eq!(APPLICATION_STOP_CODE, b"APPLICATION_FAILURE");
        assert!(CRASH_HEADLINE.contains("a planté"));
        assert!(!CRASH_HEADLINE.contains("a plante "));
    }
}
