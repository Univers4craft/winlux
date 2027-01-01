//! Environnement de processus Windows : TEB, PEB, registre GS, TLS
//! statique, initialisation des modules et lancement du point d'entrée.
//!
//! Disposition des structures d'après la documentation publique (NT_TIB,
//! TEB/PEB documentés dans winternl.h) et nos propres tests.

use crate::loader::{self, Module};
use crate::trace;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

pub const TEB_SIZE: usize = 0x2000;
pub const TEB_STACK_BASE: usize = 0x08;
pub const TEB_STACK_LIMIT: usize = 0x10;
pub const TEB_SELF: usize = 0x30;
pub const TEB_PID: usize = 0x40;
pub const TEB_TID: usize = 0x48;
pub const TEB_TLS_POINTER: usize = 0x58;
pub const TEB_PEB: usize = 0x60;
pub const TEB_LAST_ERROR: usize = 0x68;
pub const TEB_TLS_SLOTS: usize = 0x1480;
pub const TLS_SLOTS: usize = 64;
pub const TEB_TLS_EXPANSION_POINTER: usize = 0x1780;
pub const TLS_EXPANSION_SLOTS: usize = 1024;

static THREAD_TEBS: OnceLock<Mutex<Vec<usize>>> = OnceLock::new();

/// Annuaire des TEB, lisible depuis un autre processus (#2024) : sous
/// Windows, NtQueryInformationThread(ThreadBasicInformation) donne le TEB du
/// fil d'un autre processus, que crashpad lit ensuite. Chez nous un TEB est
/// une page quelconque : son adresse est publiée ici, et l'adresse de
/// l'annuaire dans le PEB, à `PEB_WINLUX_TEB_DIR`, au-delà de la fin du PEB
/// de Windows (moins de 0x800 octets en x64), donc hors de tout champ qu'un
/// programme lirait. Entrées de 16 octets (tid, TEB) ; tid 0 = libre.
///
/// Zone propre à Winlux : de 0xF00 à la fin de la page du PEB (0x1000), hors
/// du PEB documenté. Ne jamais y placer un champ du PEB de Windows, et ne
/// jamais y mettre autre chose que l'adresse de cet annuaire.
pub const PEB_WINLUX_TEB_DIR: usize = 0xF00;
pub const TEB_DIR_SLOTS: usize = 4096;
static TEB_DIR: AtomicUsize = AtomicUsize::new(0);

pub const PEB_BEING_DEBUGGED: usize = 0x02;
pub const PEB_IMAGE_BASE: usize = 0x10;
pub const PEB_PROCESS_PARAMETERS: usize = 0x20;
pub const PEB_PROCESS_HEAP: usize = 0x30;
/// PEB->FastPebLock : RTL_CRITICAL_SECTION qui protège les champs du PEB
/// (dont le dossier courant). Le runtime msys2 le prend avant d'y toucher.
pub const PEB_FAST_PEB_LOCK: usize = 0x38;

#[allow(dead_code)]
pub const DLL_PROCESS_DETACH: u32 = 0;
pub const DLL_PROCESS_ATTACH: u32 = 1;
pub const DLL_THREAD_ATTACH: u32 = 2;
pub const DLL_THREAD_DETACH: u32 = 3;

static PEB: AtomicUsize = AtomicUsize::new(0);

/// Adresse fixe du PEB dans chaque processus Windows de Winlux : un autre
/// processus (bac à sable de Chromium, crashpad) la reçoit de
/// NtQueryInformationProcess et y lit l'image du programme.
pub const PEB_FIXED: usize = 0x5FFE_0000_0000;

/// Variable posée par CreateProcess(CREATE_SUSPENDED) : le processus se
/// fige (SIGSTOP) une fois chargé, avant tout code du programme.
pub const SUSPENDED_ENV: &str = "WINLUX_SUSPENDU";

/// PEB à son adresse fixe, ou ailleurs si elle est prise.
fn alloc_peb() -> usize {
    unsafe {
        let p = libc::mmap(
            PEB_FIXED as *mut libc::c_void,
            0x1000,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED_NOREPLACE,
            -1,
            0,
        );
        if p != libc::MAP_FAILED && p as usize == PEB_FIXED {
            return PEB_FIXED;
        }
    }
    alloc_zeroed(0x1000)
}

/// CREATE_SUSPENDED : se figer jusqu'au ResumeThread du parent.
pub fn stop_if_suspended() {
    if std::env::var_os(SUSPENDED_ENV).is_some() {
        std::env::remove_var(SUSPENDED_ENV);
        trace!("processus créé suspendu : attente de ResumeThread");
        unsafe { libc::raise(libc::SIGSTOP) };
    }
}

pub struct ProcessInfo {
    pub command_line_w: Vec<u16>,
    pub command_line_a: Vec<u8>,
}

pub static PROCESS: OnceLock<ProcessInfo> = OnceLock::new();

pub fn peb() -> usize {
    PEB.load(Ordering::Relaxed)
}

thread_local! {
    /// Base de GS connue pour ce fil ; `usize::MAX` = pas encore lue.
    /// Const et sans destructeur : lisible jusque dans un gestionnaire de
    /// signal et pendant la fin du fil.
    static GS_BASE: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

/// Pose la base de GS du fil courant (ARCH_SET_GS) et tient le cache de
/// `teb()` à jour. Tout changement de GS passe par ici.
pub(crate) fn set_gs_base(base: usize) -> bool {
    // Cache invalidé d'abord : un signal reçu entre les deux relit GS.
    let _ = GS_BASE.try_with(|c| c.set(usize::MAX));
    let rc = unsafe { libc::syscall(libc::SYS_arch_prctl, 0x1001, base) };
    if rc == 0 {
        let _ = GS_BASE.try_with(|c| c.set(base));
    }
    rc == 0
}

/// Base de GS lue au noyau (ARCH_GET_GS), sans cache.
fn read_gs_base() -> usize {
    let mut base = 0usize;
    let rc = unsafe { libc::syscall(libc::SYS_arch_prctl, 0x1004, &mut base as *mut usize) };
    if rc != 0 {
        return 0;
    }
    base
}

/// Base de GS lue au noyau pour un fil qui ne l'a pas posée lui-même.
/// Linux recopie la base de GS du fil parent dans un fil créé par
/// `std::thread` : ce TEB est celui du parent, pas le sien. Le fil de
/// travail asynchrone de WinHTTP lançait alors le rappel d'OpenTTD sur le
/// TEB du fil appelant, puis le libérait en finissant : le fil d'OpenTTD
/// retrouvait un tableau TLS nul et plantait. Un TEB dont l'identifiant de
/// fil n'est pas le nôtre est donc ignoré, et GS remis à zéro.
fn own_inherited_base(base: usize) -> usize {
    if base == 0 {
        return 0;
    }
    let tid = unsafe { libc::gettid() } as usize;
    // Seul un TEB encore vivant est lu : celui d'un parent déjà fini est
    // démappé. Verrou pris ailleurs (signal pendant une mise à jour de la
    // liste) : la base est rendue telle quelle, comme avant.
    let Some(threads) = THREAD_TEBS.get().and_then(|m| m.try_lock().ok()) else {
        return base;
    };
    let mine = threads.contains(&base) && unsafe { *((base + TEB_TID) as *const usize) } == tid;
    drop(threads);
    if mine {
        return base;
    }
    set_gs_base(0);
    0
}

/// Adresse du TEB du thread courant (base de GS, comme la verrait un programme Windows).
#[inline]
pub fn teb() -> usize {
    // Ne pas lire GS:[0x30] avant l'initialisation du TEB : le processus hôte
    // Linux a généralement un GS nul, et une lecture absolue à 0x30 segfault.
    // La base vient d'un cache par fil : posée par set_gs_base, sinon lue une
    // fois au noyau à la première utilisation (fil créé hors de notre chemin).
    // Avant, chaque appel coûtait un arch_prctl (EnterCriticalSection,
    // GetLastError, GetCurrentThreadId…).
    match GS_BASE.try_with(|c| c.get()) {
        Ok(usize::MAX) => {
            let base = own_inherited_base(read_gs_base());
            let _ = GS_BASE.try_with(|c| c.set(base));
            base
        }
        Ok(base) => base,
        Err(_) => read_gs_base(),
    }
}

/// Fil d'aide de Winlux qui n'exécute pas de code Windows : sous Linux il
/// hérite de la base GS, donc du TEB, du fil qui l'a créé ; il l'oublie
/// pour ne pas écrire dans un TEB qui n'est pas le sien, ou déjà libéré
/// (#611).
pub fn drop_inherited_teb() {
    if teb() != 0 {
        set_gs_base(0);
    }
}

pub fn set_last_error(code: u32) {
    let t = teb();
    if t != 0 {
        unsafe { *((t + TEB_LAST_ERROR) as *mut u32) = code };
    }
}

pub fn last_error() -> u32 {
    let t = teb();
    if t == 0 {
        return 0;
    }
    unsafe { *((t + TEB_LAST_ERROR) as *const u32) }
}

/// Per-thread minimal TEB for ABI regression tests. Restore GS before freeing
/// its backing memory, including when an assertion unwinds.
#[cfg(test)]
pub struct TestTeb {
    previous: usize,
    _bytes: Box<[u8]>,
}
#[cfg(test)]
impl Drop for TestTeb {
    fn drop(&mut self) {
        assert!(set_gs_base(self.previous));
    }
}
#[cfg(test)]
pub fn test_teb() -> TestTeb {
    let previous = teb();
    // Taille d'un vrai TEB : les emplacements TLS sont en 0x1480 et le
    // pointeur d'expansion en 0x1780, au-delà des 4 premiers Kio (#456).
    let mut bytes = vec![0u8; TEB_SIZE].into_boxed_slice();
    let base = bytes.as_mut_ptr() as usize;
    unsafe {
        *((base + 0x30) as *mut usize) = base;
        assert!(set_gs_base(base));
    }
    TestTeb {
        previous,
        _bytes: bytes,
    }
}

fn alloc_zeroed(size: usize) -> usize {
    unsafe {
        let p = libc::mmap(
            std::ptr::null_mut(),
            size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        assert!(p != libc::MAP_FAILED);
        p as usize
    }
}

/// Construit la ligne de commande Windows à partir des arguments (règles de guillemets de CommandLineToArgvW).
pub fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let mut s = String::from("\"");
    let mut bs = 0;
    for c in a.chars() {
        match c {
            '\\' => bs += 1,
            '"' => {
                s.extend(std::iter::repeat_n('\\', bs * 2 + 1));
                s.push('"');
                bs = 0;
            }
            _ => {
                s.extend(std::iter::repeat_n('\\', bs));
                s.push(c);
                bs = 0;
            }
        }
    }
    s.extend(std::iter::repeat_n('\\', bs * 2));
    s.push('"');
    s
}

#[cfg(test)]
mod tests {
    use super::quote_arg;

    /// Le cache de teb() suit chaque changement de GS et rend ce que le noyau
    /// rend (ARCH_GET_GS), y compris dans un fil qui n'a jamais posé GS.
    #[test]
    fn teb_en_cache_suit_la_base_de_gs() {
        std::thread::spawn(|| {
            assert_eq!(super::teb(), super::read_gs_base(), "premier appel");
            let mut a = Box::new([0u8; 4096]);
            let mut b = Box::new([0u8; 4096]);
            let (a, b) = (a.as_mut_ptr() as usize, b.as_mut_ptr() as usize);
            assert!(super::set_gs_base(a));
            assert_eq!((super::teb(), super::read_gs_base()), (a, a));
            assert!(super::set_gs_base(b));
            assert_eq!((super::teb(), super::read_gs_base()), (b, b));
            assert!(super::set_gs_base(0));
            assert_eq!((super::teb(), super::read_gs_base()), (0, 0));
        })
        .join()
        .unwrap();
    }

    #[test]
    fn quote_les_arguments_necessitant_des_guillemets() {
        assert_eq!(quote_arg("simple"), "simple");
        assert_eq!(quote_arg("deux mots"), "\"deux mots\"");
        assert_eq!(quote_arg("a b\\"), "\"a b\\\\\"");
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
    }

    /// Un module en cours de déchargement (compteur à zéro, image peut-être
    /// déjà démappée) n'a pas de bloc TLS dans un nouveau thread (#1673).
    #[test]
    fn tls_statique_ignore_un_module_en_dechargement() {
        use crate::loader::{Module, TlsInfo};
        use crate::pe::PeImage;
        let template = *b"winlux-tls-1668!";
        let module = |slot: usize, start: usize, refcount: u32| Module {
            name: format!("m{slot}.dll"),
            path: format!("m{slot}.dll").into(),
            base: 0,
            size: 0,
            pe: PeImage {
                characteristics: 0,
                entry_rva: 0,
                image_base: 0,
                section_alignment: 0x1000,
                size_of_image: 0,
                size_of_headers: 0,
                subsystem: 3,
                dll_characteristics: 0,
                stack_reserve: 0,
                stack_commit: 0,
                dirs: vec![],
                sections: vec![],
                il_only32: false,
                x86: false,
            },
            tls: Some(TlsInfo {
                raw_start: start,
                raw_end: start + template.len(),
                index_addr: 0,
                callbacks_addr: 0,
                zero_fill: 0,
                slot,
            }),
            initialized: true,
            refcount,
        };
        let t = template.as_ptr() as usize;
        // Image principale à zéro référence, DLL démappée (adresse 0x10, page
        // nulle jamais projetée) en cours de déchargement, DLL vivante.
        let mods = [module(0, t, 0), module(1, 0x10, 0), module(2, t, 1)];
        let array = super::alloc_zeroed(4096);
        super::fill_static_tls(&mods, array);
        let slot = |i: usize| unsafe { *((array + i * 8) as *const usize) };
        let block = |i: usize| unsafe { std::slice::from_raw_parts(slot(i) as *const u8, 16) };
        assert_eq!(block(0), &template);
        assert_eq!(slot(1), 0);
        assert_eq!(block(2), &template);
    }

    #[test]
    fn parent_de_chromium_vivant_ou_mort() {
        assert!(super::stat_alive("42 (claude.exe) S 1 42"));
        assert!(super::stat_alive("42 (a) b) R 1"));
        assert!(!super::stat_alive("42 (claude.exe) Z 1 42"));
        assert!(!super::stat_alive("42 (claude.exe) X 1"));
        assert!(super::process_alive(std::process::id() as i32));
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id() as i32;
        // Mort mais pas encore ramassé : zombie, donc plus vivant.
        let mut alive = true;
        for _ in 0..50 {
            alive = super::process_alive(pid);
            if !alive {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!alive);
        child.wait().unwrap();
        assert!(!super::process_alive(pid));
    }
}

/// CURDIR de RTL_USER_PROCESS_PARAMETERS : DosPath (UNICODE_STRING) à
/// +0x38, Handle à +0x48 (en-têtes publics du SDK, winternl.h et la
/// documentation de RTL_USER_PROCESS_PARAMETERS).
const PARAMS_CURRENT_DIRECTORY: usize = 0x38;
/// Le tampon du dossier courant est précédé de 0x30 octets, la taille de
/// l'en-tête d'une structure FAST_CWD : le runtime msys2 (Git pour Windows,
/// sources publiques de msys2-runtime, winsup/cygwin/path.cc) écrit un
/// HANDLE dans cet en-tête, juste avant le tampon, quand il ne trouve pas
/// sa structure. Sans cette marge, il écrirait dans la mémoire voisine.
const CURDIR_ENTETE: usize = 0x30;
/// Longueur maximale d'un UNICODE_STRING : 32 767 caractères.
const CURDIR_CARACTERES: usize = 0x7fff;
static CURDIR_TAMPON: AtomicUsize = AtomicUsize::new(0);
static CURDIR_POIGNEE: AtomicUsize = AtomicUsize::new(0);

/// PEB->ProcessParameters->CurrentDirectory, tenu à jour par
/// SetCurrentDirectory : chemin DOS absolu terminé par « \ », comme sous
/// Windows, et poignée ouverte sur ce dossier. Le runtime msys2 lit ce
/// champ au démarrage ; vide, il redemandait le verrou du dossier courant
/// qu'il tenait déjà, et cygpath, bash ou Git Bash se figeaient.
pub fn publish_current_directory() {
    let params = peb_params();
    if params == 0 {
        return;
    }
    let Ok(dossier) = std::env::current_dir() else {
        return;
    };
    let mut chemin = crate::paths::to_windows(&dossier);
    if !chemin.ends_with('\\') {
        chemin.push('\\');
    }
    let w: Vec<u16> = chemin.encode_utf16().take(CURDIR_CARACTERES - 1).collect();
    let mut base = CURDIR_TAMPON.load(Ordering::Acquire);
    if base == 0 {
        base = alloc_zeroed(CURDIR_ENTETE + CURDIR_CARACTERES * 2);
        CURDIR_TAMPON.store(base, Ordering::Release);
    }
    let tampon = base + CURDIR_ENTETE;
    let ancienne = CURDIR_POIGNEE.swap(ouvrir_dossier(&chemin), Ordering::AcqRel);
    if ancienne != 0 {
        crate::dlls::kernel32::close_handle(ancienne);
    }
    unsafe {
        std::ptr::copy_nonoverlapping(w.as_ptr(), tampon as *mut u16, w.len());
        *((tampon + w.len() * 2) as *mut u16) = 0;
        let at = params + PARAMS_CURRENT_DIRECTORY;
        *(at as *mut u16) = (w.len() * 2) as u16;
        *((at + 2) as *mut u16) = (CURDIR_CARACTERES * 2) as u16;
        *((at + 8) as *mut usize) = tampon;
        *((at + 0x10) as *mut usize) = CURDIR_POIGNEE.load(Ordering::Acquire);
    }
    crate::trace!("PEB : dossier courant {chemin}");
}

fn peb_params() -> usize {
    let peb = peb();
    if peb == 0 {
        return 0;
    }
    unsafe { *((peb + PEB_PROCESS_PARAMETERS) as *const usize) }
}

/// Poignée du dossier courant (FILE_FLAG_BACKUP_SEMANTICS), 0 si refusée.
/// Le dernier code d'erreur du programme n'est pas touché.
fn ouvrir_dossier(chemin: &str) -> usize {
    let erreur = crate::process::last_error();
    let w: Vec<u16> = chemin.encode_utf16().chain([0]).collect();
    let h = unsafe {
        crate::dlls::kernel32::create_file_w(w.as_ptr(), 0x8000_0000, 7, 0, 3, 0x0200_0000, 0)
    };
    crate::process::set_last_error(erreur);
    if h == usize::MAX {
        0
    } else {
        h
    }
}

fn unicode_string(at: usize, s: &[u16]) {
    let buf = Box::leak(
        s.iter()
            .copied()
            .chain([0])
            .collect::<Vec<u16>>()
            .into_boxed_slice(),
    );
    unsafe {
        *(at as *mut u16) = (s.len() * 2) as u16;
        *((at + 2) as *mut u16) = (s.len() * 2 + 2) as u16;
        *((at + 8) as *mut usize) = buf.as_ptr() as usize;
    }
}

/// Processus enfant de Chromium (moteur de rendu, GPU, réseau, crashpad) :
/// sous Windows il s'arrête quand son application disparaît. Ici, quand le processus parent meurt (même
/// tué), l'enfant est rattaché à un autre parent : il s'arrête alors aussi,
/// au lieu de rester seul en mémoire (450 Mo après un plantage de Claude).
fn exit_with_parent(windows_parent: Option<i32>) {
    let parent = unsafe { libc::getppid() };
    if parent <= 1 && windows_parent.is_none() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("winlux-parent-watch".into())
        .spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let ppid = unsafe { libc::getppid() };
            let gone = (parent > 1 && (ppid != parent || !process_alive(parent)))
                || windows_parent.is_some_and(|p| !process_alive(p));
            if gone {
                crate::trace!("parent {parent} disparu : arrêt de l'enfant de Chromium");
                unsafe { libc::_exit(0) };
            }
        });
}

/// Le processus `pid` tourne-t-il encore ? Un zombie (Z) ou un processus
/// mort (X) ne compte plus : son navigateur est arrêté même s'il n'a pas
/// encore été ramassé.
fn process_alive(pid: i32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat_alive(&stat),
        Err(_) => false,
    }
}

fn stat_alive(stat: &str) -> bool {
    // « pid (nom) état … » : le nom peut contenir des parenthèses.
    let state = stat
        .rfind(')')
        .and_then(|i| stat[i + 1..].trim_start().chars().next());
    !matches!(state, Some('Z' | 'X' | 'x') | None)
}

pub fn init_process(exe: &Module, args: &[String]) {
    // Identité de l'application pour ses autorisations (caméra, micro…).
    crate::permissions::init(&exe.path, args);
    let exe_win = crate::paths::to_windows(&exe.path);
    // Processus Windows qui nous a lancés (avant que la variable ne prenne
    // notre propre numéro pour nos enfants).
    let windows_parent = std::env::var("WINLUX_PARENT_PID")
        .ok()
        .and_then(|p| p.parse::<i32>().ok())
        .filter(|&p| p > 1 && p != std::process::id() as i32);
    crate::permissions::ask_files_before_start(&exe_win);
    // Enfants de Chromium/Electron (--type=gpu-process, renderer, utility,
    // crashpad-handler…) : Windows les tue avec leur navigateur (objet Job
    // KILL_ON_JOB_CLOSE), ils s'arrêtent donc avec leur parent.
    let chromium_child = args.iter().any(|a| a.starts_with("--type="))
        || std::env::var("WINLUX_COMMAND_LINE").is_ok_and(|l| l.contains(" --type="));
    if chromium_child {
        exit_with_parent(windows_parent);
        confine_chromium_child(args);
    }
    let mut all = vec![exe_win.clone()];
    all.extend(args.iter().cloned());
    let mut cmd = all
        .iter()
        .map(|a| quote_arg(a))
        .collect::<Vec<_>>()
        .join(" ");
    // Ligne exacte transmise par un parent Windows (CreateProcess) : elle
    // garde son premier mot, que certains programmes lisent (argv[0]).
    if let Some(line) = std::env::var("WINLUX_COMMAND_LINE")
        .ok()
        .filter(|l| !l.trim().is_empty())
    {
        std::env::remove_var("WINLUX_COMMAND_LINE");
        cmd = line;
    }
    if !chromium_child && chromium_sandbox_refused(&exe_win, &cmd) {
        cmd.push_str(" --no-sandbox");
        crate::log_info!(
            "process",
            "{exe_win} : lancé sans le bac à sable de Chromium, processus enfants confinés par Winlux (#1733)"
        );
    }
    // Bac à sable refusé en cours de route (appli non reconnue au départ,
    // #236) : l'appli repart sans, comme l'utilisateur l'a accepté.
    crate::sandbox_fallback::apply_at_start(
        &mut cmd,
        chromium_child,
        is_chromium_program(&exe_win),
    );
    // Ligne de commande vue par le programme (GetCommandLine), pour vérifier
    // qu'un lancement par ShellExecuteEx « runas » garde ses paramètres (#1805).
    crate::trace!("ligne de commande : {cmd}");
    crate::launch::provide_git_bash();
    let cmd_w: Vec<u16> = cmd.encode_utf16().collect();
    let mut cmd_a = crate::dlls::encode_ansi(&cmd);
    cmd_a.push(0);

    // SharedUserData!SystemCall avant tout code du programme : les relais
    // Nt* de ntdll en dépendent (#767).
    crate::dlls::pe_image::map_shared_user_data();
    crate::dlls::kernel32::adopt_crash_handler();
    let peb = alloc_peb();
    let params = alloc_zeroed(0x1000);
    unsafe {
        *((peb + PEB_IMAGE_BASE) as *mut usize) = exe.base;
        *((peb + PEB_PROCESS_PARAMETERS) as *mut usize) = params;
        *((peb + PEB_PROCESS_HEAP) as *mut usize) = crate::dlls::kernel32::process_heap();
        *((peb + PEB_BEING_DEBUGGED) as *mut u8) = 0;
        // OSMajorVersion / OSMinorVersion / OSBuildNumber : Windows 10 (10.0.19045).
        // LoaderLock (RTL_CRITICAL_SECTION libre) : du code lit son OwningThread
        // pour savoir s'il tourne sous le verrou du chargeur (Warzone 2100).
        let loader_lock = alloc_zeroed(64);
        *((loader_lock + 8) as *mut i32) = -1; // LockCount (OwningThread à +0x10 reste 0)
        *((peb + 0x110) as *mut usize) = loader_lock;
        // FastPebLock, libre lui aussi : sans lui, le runtime msys2 (Git pour
        // Windows) appelait RtlEnterCriticalSection(NULL).
        let fast_peb_lock = alloc_zeroed(64);
        *((fast_peb_lock + 8) as *mut i32) = -1;
        *((peb + PEB_FAST_PEB_LOCK) as *mut usize) = fast_peb_lock;
        *((peb + 0x118) as *mut u32) = 10;
        *((peb + 0x11c) as *mut u32) = 0;
        *((peb + 0x120) as *mut u16) = 19045;
        *((peb + 0x124) as *mut u32) = 2; // VER_PLATFORM_WIN32_NT
    }
    let path_w: Vec<u16> = exe_win.encode_utf16().collect();
    // StandardInput/Output/Error de RTL_USER_PROCESS_PARAMETERS : lus
    // directement par certains runtimes (Bun) au lieu de GetStdHandle.
    unsafe {
        *((params + 0x20) as *mut usize) = crate::dlls::kernel32::STD_INPUT_REAL;
        *((params + 0x28) as *mut usize) = crate::dlls::kernel32::STD_OUTPUT_REAL;
        *((params + 0x30) as *mut usize) = crate::dlls::kernel32::STD_ERROR_REAL;
    }
    unicode_string(params + 0x60, &path_w);
    unicode_string(params + 0x70, &cmd_w);
    let mut command_line_w = cmd_w;
    command_line_w.push(0);
    PEB.store(peb, Ordering::Relaxed);
    publish_current_directory();
    publish_teb_dir();
    if crate::wow32::active() {
        crate::wow32::init_peb32(exe.base);
    } else {
        // PEB->Ldr : modules lus par un autre processus (crashpad, #1314).
        crate::ldr::install(peb);
    }
    let _ = PROCESS.set(ProcessInfo {
        command_line_w,
        command_line_a: cmd_a,
    });
    // Variables _acmdln/_wcmdln de la CRT, lues directement par les programmes.
    crate::dlls::crt_extra::process_started();
    crate::wow32::fill_crt_data();
}

/// Crée le TEB du thread courant et fait pointer GS dessus.
pub fn init_thread() -> usize {
    let teb = alloc_zeroed(TEB_SIZE);
    unsafe {
        let mut attr: libc::pthread_attr_t = std::mem::zeroed();
        let (mut addr, mut size) = (std::ptr::null_mut(), 0usize);
        if libc::pthread_getattr_np(libc::pthread_self(), &mut attr) == 0 {
            libc::pthread_attr_getstack(&attr, &mut addr, &mut size);
            libc::pthread_attr_destroy(&mut attr);
        }
        *((teb + TEB_STACK_BASE) as *mut usize) = addr as usize + size;
        *((teb + TEB_STACK_LIMIT) as *mut usize) = addr as usize;
        *((teb + TEB_SELF) as *mut usize) = teb;
        *((teb + TEB_PID) as *mut usize) = libc::getpid() as usize;
        *((teb + TEB_TID) as *mut usize) = libc::gettid() as usize;
        *((teb + TEB_PEB) as *mut usize) = peb();
        // ARCH_SET_GS : sous Linux x86-64, glibc utilise FS pour son TLS ; GS est libre.
        if !set_gs_base(teb) {
            panic!("arch_prctl(ARCH_SET_GS) a échoué");
        }
    }
    setup_static_tls(teb);
    install_signal_stack();
    // Programme x86 : TEB 32 bits sur FS (#232).
    crate::wow32::init_thread(teb);
    let mut threads = THREAD_TEBS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !threads.contains(&teb) {
        threads.push(teb);
    }
    teb_dir_set(unsafe { libc::gettid() } as u64, teb);
    teb
}

const SIGNAL_STACK_SIZE: usize = 64 * 1024;

/// Pile de signal alternative du thread courant : le gestionnaire de
/// plantage (SA_ONSTACK) doit pouvoir s'exécuter même quand la pile du
/// thread Windows est épuisée, sur chaque thread et pas seulement le premier.
fn install_signal_stack() {
    unsafe {
        let mut current: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut current) == 0
            && current.ss_flags & libc::SS_DISABLE == 0
            && current.ss_size != 0
        {
            // Pile déjà installée (par la bibliothèque standard de Rust sur
            // ses threads, par exemple) : elle appartient à son auteur.
            return;
        }
        let stack = libc::mmap(
            std::ptr::null_mut(),
            SIGNAL_STACK_SIZE,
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
            ss_size: SIGNAL_STACK_SIZE,
        };
        if libc::sigaltstack(&ss, std::ptr::null_mut()) != 0 {
            libc::munmap(stack, SIGNAL_STACK_SIZE);
            return;
        }
        OWN_SIGNAL_STACK.with(|own| own.set(stack as usize));
    }
}

thread_local! {
    /// Pile de signal installée par `install_signal_stack` sur ce thread
    /// (0 si c'est quelqu'un d'autre qui l'a installée). Seule celle-ci est
    /// libérée à la fin du thread : la bibliothèque standard de Rust libère
    /// elle-même la sienne, et un second `munmap` de la même plage aurait
    /// pu retirer une page déjà réutilisée (tas, TEB d'un autre thread).
    static OWN_SIGNAL_STACK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Retire la pile de signal du thread courant et la libère, seulement si
/// c'est `install_signal_stack` qui l'a posée.
fn remove_signal_stack() {
    let own = OWN_SIGNAL_STACK.with(|own| own.replace(0));
    if own == 0 {
        return;
    }
    unsafe {
        let mut current: libc::stack_t = std::mem::zeroed();
        if libc::sigaltstack(std::ptr::null(), &mut current) != 0
            || current.ss_flags & libc::SS_ONSTACK != 0
            || current.ss_sp as usize != own
        {
            return;
        }
        let off = libc::stack_t {
            ss_sp: std::ptr::null_mut(),
            ss_flags: libc::SS_DISABLE,
            ss_size: 0,
        };
        if libc::sigaltstack(&off, std::ptr::null_mut()) == 0 {
            libc::munmap(own as *mut libc::c_void, SIGNAL_STACK_SIZE);
        }
    }
}

/// Annuaire des TEB, alloué au premier fil ; appelé sous le verrou de
/// `THREAD_TEBS`, comme ses écritures.
fn teb_dir() -> usize {
    let d = TEB_DIR.load(Ordering::Acquire);
    if d != 0 {
        return d;
    }
    let d = alloc_zeroed(TEB_DIR_SLOTS * 16);
    TEB_DIR.store(d, Ordering::Release);
    publish_teb_dir();
    d
}

/// Inscrit l'adresse de l'annuaire dans le PEB, s'il existe déjà.
fn publish_teb_dir() {
    let (p, d) = (peb(), TEB_DIR.load(Ordering::Acquire));
    if p != 0 && d != 0 {
        unsafe { *((p + PEB_WINLUX_TEB_DIR) as *mut usize) = d };
    }
}

/// Entrée (tid, TEB) : le TEB d'abord, le tid ensuite, qui la valide pour
/// un lecteur d'un autre processus.
fn teb_dir_set(tid: u64, teb: usize) {
    let d = teb_dir();
    unsafe {
        let entries = d as *mut [u64; 2];
        let free = (0..TEB_DIR_SLOTS).find(|&i| {
            let e = &*entries.add(i);
            e[0] == 0 || e[1] == teb as u64
        });
        if let Some(i) = free {
            let e = entries.add(i);
            std::ptr::write_volatile(&mut (*e)[0], 0);
            std::ptr::write_volatile(&mut (*e)[1], teb as u64);
            std::sync::atomic::fence(Ordering::Release);
            std::ptr::write_volatile(&mut (*e)[0], tid);
        }
    }
}

fn teb_dir_clear(teb: usize) {
    let d = TEB_DIR.load(Ordering::Acquire);
    if d == 0 {
        return;
    }
    unsafe {
        let entries = d as *mut [u64; 2];
        for i in 0..TEB_DIR_SLOTS {
            let e = entries.add(i);
            if (*e)[1] == teb as u64 {
                std::ptr::write_volatile(&mut (*e)[0], 0);
                std::ptr::write_volatile(&mut (*e)[1], 0);
            }
        }
    }
}

/// TEB d'un fil de ce processus, d'après l'annuaire.
pub fn teb_of_tid(tid: i32) -> Option<usize> {
    let d = TEB_DIR.load(Ordering::Acquire);
    if d == 0 || tid <= 0 {
        return None;
    }
    let _g = THREAD_TEBS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let entries = d as *const [u64; 2];
    (0..TEB_DIR_SLOTS)
        .map(|i| unsafe { *entries.add(i) })
        .find(|e| e[0] == tid as u64)
        .map(|e| e[1] as usize)
}

/// TEB du fil `tid` du processus `pid`, lu par /proc/<pid>/mem dans son
/// annuaire (#2024). Chaque entrée est vérifiée sur le TEB lui-même (champ
/// Self et identifiant du fil) : un fil qui finit pendant la lecture ne
/// donne jamais une adresse fausse.
pub fn foreign_teb_of_tid(pid: i32, tid: i32) -> Option<usize> {
    use std::os::unix::fs::FileExt;
    let mem = std::fs::File::open(format!("/proc/{pid}/mem")).ok()?;
    teb_in_dir(|at, buf| mem.read_exact_at(buf, at as u64).is_ok(), tid)
}

/// Recherche du TEB de `tid` dans l'annuaire d'un processus dont la mémoire
/// se lit par `read(adresse, tampon)`.
fn teb_in_dir(read: impl Fn(usize, &mut [u8]) -> bool, tid: i32) -> Option<usize> {
    let word = |at: usize| -> Option<u64> {
        let mut b = [0u8; 8];
        read(at, &mut b).then(|| u64::from_le_bytes(b))
    };
    let dir = word(PEB_FIXED + PEB_WINLUX_TEB_DIR)? as usize;
    if dir == 0 || tid <= 0 {
        return None;
    }
    let mut raw = vec![0u8; TEB_DIR_SLOTS * 16];
    if !read(dir, &mut raw) {
        return None;
    }
    let (entries, _) = raw.as_chunks::<16>();
    entries
        .iter()
        .map(|c| {
            let (t, teb) = c.split_at(8);
            (
                u64::from_le_bytes(t.try_into().unwrap()),
                u64::from_le_bytes(teb.try_into().unwrap()) as usize,
            )
        })
        .filter(|&(t, teb)| t == tid as u64 && teb != 0)
        .find(|&(_, teb)| {
            word(teb + TEB_SELF) == Some(teb as u64) && word(teb + TEB_TID) == Some(tid as u64)
        })
        .map(|(_, teb)| teb)
}

#[cfg(test)]
mod tests_teb_herite {
    use super::*;

    /// Un fil `std::thread` créé depuis un fil Windows hérite de la base de
    /// GS de son parent : il ne doit ni voir ce TEB comme le sien, ni le
    /// libérer en finissant (WinHTTP asynchrone et OpenTTD 15.3).
    #[test]
    fn fil_enfant_sans_le_teb_du_parent() {
        std::thread::spawn(|| {
            let parent = init_thread();
            let tls = unsafe { *((parent + TEB_TLS_POINTER) as *const usize) };
            assert_ne!(tls, 0);
            let vu = std::thread::spawn(|| {
                let vu = teb();
                free_current_teb();
                vu
            })
            .join()
            .unwrap();
            assert_eq!(vu, 0, "le fil enfant a pris le TEB du parent");
            assert_eq!(teb(), parent);
            assert_eq!(
                unsafe { *((parent + TEB_TLS_POINTER) as *const usize) },
                tls
            );
            free_current_teb();
            assert_eq!(teb(), 0);
        })
        .join()
        .unwrap();
    }
}

#[cfg(test)]
mod tests_annuaire_teb {
    use super::*;

    /// L'annuaire se lit depuis une mémoire étrangère : seule l'entrée dont
    /// le TEB confirme son adresse et son fil est rendue (#2024).
    #[test]
    fn teb_d_un_fil_lu_dans_l_annuaire_d_un_autre_processus() {
        use std::collections::HashMap;
        let dir = 0x7000_0000usize;
        let (vrai, perime) = (0x7100_0000usize, 0x7200_0000usize);
        let mut mem: HashMap<usize, u8> = HashMap::new();
        let mut put = |at: usize, v: u64| {
            for (i, b) in v.to_le_bytes().iter().enumerate() {
                mem.insert(at + i, *b);
            }
        };
        put(PEB_FIXED + PEB_WINLUX_TEB_DIR, dir as u64);
        // Entrée périmée (TEB réutilisé par un autre fil), puis la bonne.
        put(dir, 77);
        put(dir + 8, perime as u64);
        put(dir + 16, 77);
        put(dir + 24, vrai as u64);
        put(perime + TEB_SELF, perime as u64);
        put(perime + TEB_TID, 78);
        put(vrai + TEB_SELF, vrai as u64);
        put(vrai + TEB_TID, 77);
        let read = |at: usize, buf: &mut [u8]| {
            for (i, b) in buf.iter_mut().enumerate() {
                *b = mem.get(&(at + i)).copied().unwrap_or(0);
            }
            true
        };
        assert_eq!(teb_in_dir(read, 77), Some(vrai));
        assert_eq!(teb_in_dir(read, 78), None, "fil absent de l'annuaire");
        let illisible = |_: usize, _: &mut [u8]| false;
        assert_eq!(teb_in_dir(illisible, 77), None);
    }
}

/// Libère le TEB du thread courant (blocs TLS statiques, tableau
/// d'expansion, pile de signal) et détache GS : plus aucun code Windows ne
/// tourne sur ce thread.
pub fn free_current_teb() {
    let t = teb();
    if t == 0 {
        return;
    }
    // Jamais le TEB d'un autre fil : seul son propriétaire le libère.
    if unsafe { *((t + TEB_TID) as *const usize) } != unsafe { libc::gettid() } as usize {
        set_gs_base(0);
        return;
    }
    {
        let mut threads = THREAD_TEBS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        threads.retain(|&x| x != t);
        teb_dir_clear(t);
    }
    // Programme x86 : TEB 32 bits et entrée de LDT du thread (#232).
    crate::wow32::free_thread(t);
    unsafe {
        // GS d'abord : un gestionnaire de signal ne doit pas lire un TEB libéré.
        set_gs_base(0);
        let array = *((t + TEB_TLS_POINTER) as *const usize);
        if array != 0 {
            let mods = loader::MODULES.lock().unwrap().clone();
            for t in mods.iter().filter_map(|m| m.tls.as_ref()) {
                if t.slot >= loader::TLS_MODULE_SLOTS {
                    continue;
                }
                let block = *((array + t.slot * 8) as *const usize);
                if block != 0 {
                    libc::munmap(block as *mut libc::c_void, tls_block_size(t));
                }
            }
            libc::munmap(array as *mut libc::c_void, 4096);
        }
        let expansion = *((t + TEB_TLS_EXPANSION_POINTER) as *const usize);
        if expansion != 0 {
            libc::munmap(expansion as *mut libc::c_void, TLS_EXPANSION_SLOTS * 8);
        }
        libc::munmap(t as *mut libc::c_void, TEB_SIZE);
    }
    remove_signal_stack();
}

/// Le TEB `t` appartient-il encore à un thread vivant ? (tests, #1361)
#[cfg(test)]
pub fn teb_known(t: usize) -> bool {
    THREAD_TEBS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(&t)
}

/// Bornes (StackLimit, StackBase) de la pile d'un thread vivant qui contient
/// `address`, d'après les TEB connus. Un TEB n'est démappé qu'après son
/// retrait de la liste, sous le même verrou : sa lecture ici est sûre.
pub fn thread_stack_containing(address: usize) -> Option<(usize, usize)> {
    let threads = THREAD_TEBS
        .get()?
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    threads.iter().find_map(|&t| {
        let (base, limit) = unsafe {
            (
                *((t + TEB_STACK_BASE) as *const usize),
                *((t + TEB_STACK_LIMIT) as *const usize),
            )
        };
        (limit < base && address >= limit && address < base).then_some((limit, base))
    })
}

/// Lit une valeur TLS Win32 du TEB courant.
pub fn tls_value(index: u32) -> Option<usize> {
    let t = teb();
    if t == 0 {
        return None;
    }
    let i = index as usize;
    unsafe {
        if i < TLS_SLOTS {
            Some(*((t + TEB_TLS_SLOTS + i * 8) as *const usize))
        } else if i < TLS_SLOTS + TLS_EXPANSION_SLOTS {
            let p = *((t + TEB_TLS_EXPANSION_POINTER) as *const usize);
            if p == 0 {
                Some(0)
            } else {
                Some(*((p + (i - TLS_SLOTS) * 8) as *const usize))
            }
        } else {
            None
        }
    }
}

/// Écrit une valeur TLS Win32 du TEB courant, allouant le tableau d'expansion si nécessaire.
pub fn set_tls_value(index: u32, value: usize) -> bool {
    let t = teb();
    if t == 0 {
        return false;
    }
    let i = index as usize;
    unsafe {
        if i < TLS_SLOTS {
            *((t + TEB_TLS_SLOTS + i * 8) as *mut usize) = value;
            true
        } else if i < TLS_SLOTS + TLS_EXPANSION_SLOTS {
            let slot = t + TEB_TLS_EXPANSION_POINTER;
            let mut p = *(slot as *const usize);
            if p == 0 {
                p = alloc_zeroed(TLS_EXPANSION_SLOTS * 8);
                *(slot as *mut usize) = p;
            }
            *((p + (i - TLS_SLOTS) * 8) as *mut usize) = value;
            true
        } else {
            false
        }
    }
}

/// `TlsFree` vide l'emplacement sur les TEB de tous les threads connus avant réutilisation.
pub fn clear_tls_value_all_threads(index: u32) -> bool {
    let i = index as usize;
    if i >= TLS_SLOTS + TLS_EXPANSION_SLOTS {
        return false;
    }
    let threads = THREAD_TEBS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    unsafe {
        for &t in threads.iter() {
            if i < TLS_SLOTS {
                *((t + TEB_TLS_SLOTS + i * 8) as *mut usize) = 0;
            } else {
                let p = *((t + TEB_TLS_EXPANSION_POINTER) as *const usize);
                if p != 0 {
                    *((p + (i - TLS_SLOTS) * 8) as *mut usize) = 0;
                }
            }
        }
    }
    true
}

/// TLS statique (__declspec(thread)) : un bloc par module, copié depuis l'image.
///
/// La copie se fait sous le verrou de MODULES : FreeLibrary retire le module
/// de la liste sous ce verrou avant de le démapper, donc un module encore
/// listé ici reste projeté jusqu'à la fin de la copie. Un module dont le
/// compteur est à zéro est en cours de déchargement : son index TLS est déjà
/// rendu, il n'a pas de bloc (#1673). L'image principale n'est jamais
/// déchargée : elle garde le sien quel que soit son compteur.
fn setup_static_tls(teb: usize) {
    let array = alloc_zeroed(4096);
    let mods = loader::MODULES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    fill_static_tls(&mods, array);
    drop(mods);
    unsafe { *((teb + TEB_TLS_POINTER) as *mut usize) = array };
}

/// Remplit le tableau TLS d'un thread depuis la liste des modules, tenue
/// verrouillée par l'appelant.
fn fill_static_tls(mods: &[Module], array: usize) {
    let live = mods
        .iter()
        .enumerate()
        .filter(|(i, m)| *i == 0 || m.refcount != 0);
    for (_, m) in live {
        if let Some(t) = &m.tls {
            let idx = t.slot;
            if idx >= loader::TLS_MODULE_SLOTS {
                continue;
            }
            let raw = t.raw_end.saturating_sub(t.raw_start);
            let block = alloc_zeroed(tls_block_size(t));
            unsafe {
                std::ptr::copy_nonoverlapping(t.raw_start as *const u8, block as *mut u8, raw);
                *((array + idx * 8) as *mut usize) = block;
                if t.index_addr != 0 {
                    *(t.index_addr as *mut u32) = idx as u32;
                }
            }
        }
    }
}

fn run_tls_callbacks(m: &Module, reason: u32) {
    let Some(t) = &m.tls else { return };
    if t.callbacks_addr == 0 {
        return;
    }
    if m.pe.x86 {
        let mut p = t.callbacks_addr as u32;
        while crate::wow32::rd(p) != 0 {
            let cb = crate::wow32::rd(p);
            trace!("rappel TLS x86 0x{cb:x} de {}", m.name);
            crate::wow32::call32(cb as usize, &[m.base as u32, reason, 0]);
            p += 4;
        }
        return;
    }
    let mut p = t.callbacks_addr as *const usize;
    unsafe {
        while *p != 0 {
            trace!("rappel TLS 0x{:x} de {}", *p, m.name);
            let cb: extern "win64" fn(usize, u32, usize) = std::mem::transmute(*p);
            cb(m.base, reason, 0);
            p = p.add(1);
        }
    }
}

/// Taille d'un bloc TLS statique (données, zéros, marge).
fn tls_block_size(t: &loader::TlsInfo) -> usize {
    (t.raw_end.saturating_sub(t.raw_start) + t.zero_fill + 16).max(16)
}

/// Déchargement d'une DLL (#24) : ses rappels TLS reçoivent
/// DLL_PROCESS_DETACH, son bloc TLS est libéré dans chaque thread et son
/// index TLS redevient libre pour une prochaine DLL.
pub fn release_module_tls(m: &Module) {
    NO_THREAD_CALLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|&b| b != m.base);
    let Some(tls) = &m.tls else { return };
    run_tls_callbacks(m, 0);
    if tls.slot >= loader::TLS_MODULE_SLOTS {
        return;
    }
    let tebs = THREAD_TEBS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    for t in &tebs {
        unsafe {
            let array = *((*t + TEB_TLS_POINTER) as *const usize);
            if array == 0 {
                continue;
            }
            let slot = (array + tls.slot * 8) as *mut usize;
            if *slot != 0 {
                libc::munmap(*slot as *mut libc::c_void, tls_block_size(tls));
                *slot = 0;
            }
            crate::wow32::mirror_tls_slot(*t, tls.slot, 0);
        }
    }
    loader::free_tls_slot(tls.slot);
}

/// Alloue et copie un bloc de données TLS statique pour un module.
unsafe fn alloc_tls_block(tls: &loader::TlsInfo) -> usize {
    let raw = tls.raw_end.saturating_sub(tls.raw_start);
    let block = alloc_zeroed((raw + tls.zero_fill + 16).max(16));
    std::ptr::copy_nonoverlapping(tls.raw_start as *const u8, block as *mut u8, raw);
    block
}

/// Termine l'initialisation Win32 d'une DLL chargée explicitement par LoadLibrary.
pub fn initialize_dynamic_module(m: &Module) -> bool {
    let tls_context = if let Some(tls) = &m.tls {
        let thread_teb = teb();
        if thread_teb == 0 {
            return false;
        }
        let index = tls.slot;
        // Le tableau du TEB fait 512 entrées (4 KiB); refuser explicitement
        // plutôt que d'écrire hors limites si l'image dépasse cette capacité.
        if index >= loader::TLS_MODULE_SLOTS {
            return false;
        }
        let array = unsafe { *((thread_teb + TEB_TLS_POINTER) as *const usize) };
        if array == 0 {
            return false;
        }
        Some((tls.clone(), array, index))
    } else {
        None
    };
    if !loader::mark_initialized(m.base) {
        return true;
    }
    if let Some((tls, _array, index)) = tls_context {
        let tebs = THREAD_TEBS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for t in &tebs {
            let array = unsafe { *((*t + TEB_TLS_POINTER) as *const usize) };
            if array == 0 {
                continue;
            }
            unsafe {
                let block = alloc_tls_block(&tls);
                *((array + index * 8) as *mut usize) = block;
                crate::wow32::mirror_tls_slot(*t, index, block);
            }
        }
        if tls.index_addr != 0 {
            unsafe {
                *(tls.index_addr as *mut u32) = index as u32;
            }
        }
    }
    // LdrRegisterDllNotification (Forgejo #41) : avis avant l'initialisation.
    crate::dlls::ntdll_notification::notify(
        crate::dlls::ntdll_notification::REASON_LOADED,
        &crate::paths::to_windows(&m.path),
        &m.name,
        m.base,
        m.size,
    );
    run_tls_callbacks(m, DLL_PROCESS_ATTACH);
    if let Some(entry) = m.entry() {
        trace!("DllMain de {} (chargement dynamique)", m.name);
        let dllmain =
            |base: usize, reason: u32, reserved: usize| call_dllmain(entry, base, reason, reserved);
        if dllmain(m.base, DLL_PROCESS_ATTACH, 0) == 0 {
            return false;
        }
    }
    true
}

/// Modules qui ont appelé `DisableThreadLibraryCalls` : leur DllMain ne
/// reçoit plus DLL_THREAD_ATTACH/DETACH (les rappels TLS, si).
static NO_THREAD_CALLS: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// `DisableThreadLibraryCalls(hModule)`.
pub fn disable_thread_library_calls(module: usize) -> bool {
    if !loader::MODULES
        .lock()
        .unwrap()
        .iter()
        .any(|m| m.base == module)
    {
        return false;
    }
    let mut list = NO_THREAD_CALLS.lock().unwrap_or_else(|e| e.into_inner());
    if !list.contains(&module) {
        list.push(module);
    }
    true
}

fn thread_calls_enabled(module: usize) -> bool {
    !NO_THREAD_CALLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&module)
}

/// Bases des DLL initialisées, dans l'ordre de chargement (sans l'exe).
fn thread_call_bases() -> Vec<usize> {
    loader::MODULES
        .lock()
        .unwrap()
        .iter()
        .skip(1)
        .filter(|m| m.initialized)
        .map(|m| m.base)
        .collect()
}

pub fn thread_attach_current() {
    init_thread();
    // Comme Windows : une DLL qui n'a pas encore reçu DLL_PROCESS_ATTACH
    // (en cours de chargement par un autre thread) ne reçoit pas
    // DLL_THREAD_ATTACH. Sinon un thread né pendant la liaison des imports
    // de SDL3.dll exécutait son rappel TLS avant que sa section de code soit
    // exécutable : faute d'exécution dans steamwebhelper (#1612).
    // Chaque module est relu juste avant l'appel et tenu en mémoire pendant :
    // un FreeLibrary d'un autre thread entre-temps ne laisse plus ce thread
    // appeler du code démappé (Steam, #1722).
    for base in thread_call_bases() {
        let Some((m, _tenu)) = loader::use_module(base) else {
            continue;
        };
        run_tls_callbacks(&m, DLL_THREAD_ATTACH);
        if let Some(e) = m.entry().filter(|_| thread_calls_enabled(m.base)) {
            let dllmain =
                |base: usize, reason: u32, reserved: usize| call_dllmain(e, base, reason, reserved);
            let _ = dllmain(m.base, DLL_THREAD_ATTACH, 0);
        }
    }
}

/// Fin d'un thread Windows : rappels DLL_THREAD_DETACH puis libération du
/// TEB (et de ses blocs TLS) créé par `thread_attach_current`.
pub fn thread_detach_current() {
    if teb() == 0 {
        return;
    }
    for base in thread_call_bases().into_iter().rev() {
        let Some((m, _tenu)) = loader::use_module(base) else {
            continue;
        };
        run_tls_callbacks(&m, DLL_THREAD_DETACH);
        if let Some(e) = m.entry().filter(|_| thread_calls_enabled(m.base)) {
            let dllmain =
                |base: usize, reason: u32, reserved: usize| call_dllmain(e, base, reason, reserved);
            let _ = dllmain(m.base, DLL_THREAD_DETACH, 0);
        }
    }
    free_current_teb();
}

/// Initialise les DLL réelles (rappels TLS + DllMain) puis lance le programme.
fn start(exe: Module) -> u32 {
    init_thread();
    crate::crash::install();
    crate::quality::init();
    crate::wow32::wrap_fault_handlers();
    let mods = loader::MODULES.lock().unwrap().clone();
    // Chaque DLL après celles qu'elle importe, comme Windows : l'ordre
    // inverse de la projection ne le garantit pas (#1584).
    let deps = mods.get(1..).unwrap_or(&[]);
    for m in crate::dlls::kernel32::dependency_order(&exe, deps) {
        if !loader::mark_initialized(m.base) {
            continue;
        }
        run_tls_callbacks(m, DLL_PROCESS_ATTACH);
        if let Some(e) = m.entry() {
            trace!("DllMain de {}", m.name);
            let dllmain =
                |base: usize, reason: u32, reserved: usize| call_dllmain(e, base, reason, reserved);
            if dllmain(m.base, DLL_PROCESS_ATTACH, 1) == 0 {
                eprintln!(
                    "winlux: l'initialisation de {} a échoué (LastError={})",
                    m.name,
                    last_error()
                );
                return 0xC000_0142;
            }
        }
    }
    loader::mark_initialized(exe.base);
    run_tls_callbacks(&exe, DLL_PROCESS_ATTACH);
    let entry = exe.entry().expect("le programme n'a pas de point d'entrée");
    trace!("saut vers le point d'entrée 0x{entry:x}");
    if crate::wow32::active() {
        return crate::wow32::call32(entry, &[]) as u32;
    }
    // Thread principal : objet de thread Win32 (OpenThread, suspension par
    // le ramasse-miettes de .NET) et racine de pile Windows.
    let _ = crate::dlls::kernel32::current_thread_object();
    crate::dlls::thread_ctl::root_call(entry, 0)
}

/// Action personnalisée DLL de Windows Installer (#833) : la DLL est le
/// module principal ; ses dépendances puis elle-même sont initialisées
/// (rappels TLS, DllMain), puis `UINT Entree(MSIHANDLE)` est appelée.
pub fn run_dll_export(dll: Module, export: usize, arg: u32) -> ! {
    let code = call_dll_export(dll, export, &[u64::from(arg)]).unwrap_or(1603);
    crate::msi::session::save(code);
    crate::dlls::kernel32::flush_and_exit(code as i32)
}

/// Initialise les modules chargés (TLS, DllMain) puis appelle `export` avec
/// `args` (0 à 4 entiers ou pointeurs) sur un thread Windows, et rend sa valeur.
/// `None` si un DllMain refuse le chargement.
pub fn call_dll_export(dll: Module, export: usize, args: &[u64]) -> Option<u32> {
    let args = args.to_vec();
    let h = std::thread::Builder::new()
        .name("win-main".into())
        .stack_size(8 << 20)
        .spawn(move || {
            init_thread();
            crate::crash::install();
            crate::wow32::wrap_fault_handlers();
            let mods = loader::MODULES.lock().unwrap().clone();
            for m in mods.iter().rev() {
                if !loader::mark_initialized(m.base) {
                    continue;
                }
                run_tls_callbacks(m, DLL_PROCESS_ATTACH);
                if let Some(e) = m.entry() {
                    if call_dllmain(e, m.base, DLL_PROCESS_ATTACH, 0) == 0 {
                        eprintln!("winlux: l'initialisation de {} a échoué", m.name);
                        return None;
                    }
                }
            }
            let _ = &dll;
            if crate::wow32::active() {
                let args32: Vec<u32> = args.iter().map(|&a| a as u32).collect();
                return Some(crate::wow32::call32(export, &args32) as u32);
            }
            let a = |i: usize| args.get(i).copied().unwrap_or(0);
            // Convention x64 : les quatre premiers paramètres en registres,
            // ceux qu'une fonction ne déclare pas sont ignorés.
            let f: extern "win64" fn(u64, u64, u64, u64) -> u32 =
                unsafe { std::mem::transmute(export) };
            Some(f(a(0), a(1), a(2), a(3)))
        })
        .expect("création du thread principal");
    h.join().ok().flatten()
}

/// DllMain d'un module réel, x86 (wow32) ou x64.
pub fn call_dllmain(entry: usize, base: usize, reason: u32, reserved: usize) -> i32 {
    if crate::wow32::active() {
        return crate::wow32::call32(entry, &[base as u32, reason, reserved as u32]) as i32;
    }
    let f: extern "win64" fn(usize, u32, usize) -> i32 = unsafe { std::mem::transmute(entry) };
    f(base, reason, reserved)
}

/// Marge ajoutée à la pile du thread principal (#2755) : nos fonctions
/// d'API s'exécutent sur la pile du programme, avec des cadres bien plus
/// gros que ceux de Windows (client X11, Direct2D, DirectWrite en Rust).
/// Une pile de 1 Mio, suffisante sous Windows, ne l'est donc pas ici. La
/// marge n'est que réservée : Linux n'engage une page qu'au premier accès.
pub const MAIN_STACK_MARGIN: usize = 8 << 20;

/// Taille de la pile du thread principal : réserve de l'en-tête PE
/// (bornée), plus la marge de Winlux.
pub fn main_stack_size(header_reserve: u64) -> usize {
    (header_reserve as usize).clamp(1 << 20, 256 << 20) + MAIN_STACK_MARGIN
}

pub fn run(exe: Module) -> ! {
    let reserve = main_stack_size(exe.pe.stack_reserve);
    let h = std::thread::Builder::new()
        .name("win-main".into())
        .stack_size(reserve)
        .spawn(move || start(exe))
        .expect("création du thread principal");
    let code = h.join().unwrap_or(0xC000_0005);
    crate::dlls::kernel32::flush_and_exit(code as i32)
}

/// Programme Chromium ou Electron (Claude, Discord, VS Code…) : son bac à
/// sable Windows exige d'écrire dans la mémoire de l'enfant et de lui
/// confier des poignées avant son démarrage, ce que Winlux ne sait pas
/// encore faire ; le courtier tue alors chaque enfant (#767). Sans poser de
/// question (#1733), Winlux ajoute `--no-sandbox` et confine lui-même les
/// processus enfants ; un refus mémorisé dans Paramètres > Confidentialité
/// et sécurité garde le bac à sable.
fn chromium_sandbox_refused(exe_win: &str, cmd: &str) -> bool {
    if cmd.contains("--no-sandbox") {
        return false;
    }
    is_chromium_program(exe_win)
        && crate::permissions::allowed(crate::permissions::Capability::Sandbox)
}

/// Enfant Chromium (renderer, GPU, utilitaire) lancé sans le bac à sable :
/// Winlux le confine lui-même (#1733). `PR_SET_NO_NEW_PRIVS` lui interdit
/// tout gain de droits (programme setuid, capacités de fichier) pour lui et
/// ses descendants ; le noyau garde ce verrou jusqu'à la fin du processus.
fn confine_chromium_child(args: &[String]) {
    let no_sandbox = args.iter().any(|a| a == "--no-sandbox")
        || std::env::var("WINLUX_COMMAND_LINE").is_ok_and(|l| l.contains("--no-sandbox"));
    if !no_sandbox {
        return;
    }
    let kind = args
        .iter()
        .find_map(|a| a.strip_prefix("--type="))
        .unwrap_or("?");
    // SAFETY : prctl sans pointeur, effet limité au processus courant.
    let r = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) };
    if r == 0 {
        crate::log_info!(
            "process",
            "enfant Chromium {kind} confiné (sans gain de droits possible, #1733)"
        );
    } else {
        crate::log_warn!(
            "process",
            "enfant Chromium {kind} : confinement impossible ({})",
            std::io::Error::last_os_error()
        );
    }
}

/// Le programme `exe_win` est un navigateur Chromium ou Electron.
fn is_chromium_program(exe_win: &str) -> bool {
    let exe = crate::paths::to_linux(exe_win);
    std::path::Path::new(&exe)
        .parent()
        .is_some_and(is_chromium_dir)
}

/// Dossier d'un programme Chromium : données ICU et instantané V8 côte à côte.
fn is_chromium_dir(dir: &std::path::Path) -> bool {
    dir.join("icudtl.dat").is_file()
        && (dir.join("v8_context_snapshot.bin").is_file()
            || dir.join("snapshot_blob.bin").is_file())
}

#[cfg(test)]
mod pile_principale {
    use super::*;

    #[test]
    fn marge_ajoutee_a_la_reserve_de_l_en_tete() {
        // En-tête de 1 Mio (Paint.NET) : 9 Mio en tout.
        assert_eq!(main_stack_size(1 << 20), 9 << 20);
        // Réserve absente ou minuscule : au moins 1 Mio, plus la marge.
        assert_eq!(main_stack_size(0), (1 << 20) + MAIN_STACK_MARGIN);
        // Réserve démesurée : bornée à 256 Mio, plus la marge.
        assert_eq!(main_stack_size(1 << 40), (256 << 20) + MAIN_STACK_MARGIN);
    }
}
