//! Tubes nommés Windows (`\\.\pipe\nom`) sur des paires de sockets Unix.
//!
//! libuv (Node.js, Bun, donc Claude Code) crée l'entrée et la sortie de
//! chaque processus enfant ainsi : CreateNamedPipeW côté serveur, puis
//! CreateFileW sur le même nom côté client, et ConnectNamedPipe. Chaque
//! instance du tube est une paire `socketpair(AF_UNIX, SOCK_STREAM)` :
//! le serveur garde un bout, le premier client qui ouvre le nom reçoit
//! l'autre. Les deux bouts sont des descripteurs Linux ordinaires, que les
//! programmes Linux lancés par CreateProcess (bash, git…) héritent tels
//! quels comme entrée/sortie standard.
//!
//! Entre processus Windows (crashpad de Chromium et d'Electron, serveurs
//! d'applis), une instance qui attend dans ConnectNamedPipe écoute aussi
//! sur une socket Unix de rendez-vous, dans un dossier privé de
//! l'utilisateur (`$XDG_RUNTIME_DIR/winlux-tubes`, droits 0700). Un client
//! d'un autre processus qui ne trouve pas le nom chez lui s'y connecte ; le
//! serveur accepte et la connexion remplace (dup3) le bout serveur de
//! l'instance, qui garde ainsi son handle et son descripteur.

use std::collections::HashMap;
use std::os::unix::io::{FromRawFd, OwnedFd};
use std::sync::{Condvar, Mutex};

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_HANDLE: u32 = 6;
const ERROR_SEM_TIMEOUT: u32 = 121;
const ERROR_INVALID_NAME: u32 = 123;
const ERROR_PIPE_BUSY: u32 = 231;
const ERROR_PIPE_CONNECTED: u32 = 535;
const ERROR_IO_PENDING: u32 = 997;
const ERROR_OPERATION_ABORTED: u32 = 995;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;

struct Instance {
    /// Handle Winlux du bout serveur.
    server: usize,
    /// Bout client en attente d'un CreateFileW (None une fois pris).
    client: Option<OwnedFd>,
    connected: bool,
    /// Rendez-vous ouvert aux autres processus (ConnectNamedPipe).
    listening: bool,
    /// Change à chaque DisconnectNamedPipe : le fil d'écoute d'une
    /// connexion précédente s'arrête au lieu de servir la nouvelle.
    generation: u64,
    /// nDefaultTimeOut de CreateNamedPipe (ms), pour WaitNamedPipe avec
    /// NMPWAIT_USE_DEFAULT_WAIT.
    default_timeout: u32,
}

struct State {
    pipes: HashMap<String, Vec<Instance>>,
}

struct Registry {
    state: Mutex<State>,
    changed: Condvar,
}

fn registry() -> &'static Registry {
    static R: std::sync::OnceLock<Registry> = std::sync::OnceLock::new();
    R.get_or_init(|| Registry {
        state: Mutex::new(State {
            pipes: HashMap::new(),
        }),
        changed: Condvar::new(),
    })
}

/// Nom normalisé d'un chemin de tube (`\\.\pipe\x`, `\\?\pipe\x`,
/// `\??\pipe\x`, `\Device\NamedPipe\x`), ou None si ce n'en est pas un.
pub(crate) fn pipe_name(path: &str) -> Option<String> {
    let p = path.replace('/', "\\");
    let lower = p.to_ascii_lowercase();
    for prefix in [
        "\\\\.\\pipe\\",
        "\\\\?\\pipe\\",
        "\\??\\pipe\\",
        "\\device\\namedpipe\\",
    ] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if rest.is_empty() {
                return None;
            }
            return Some(rest.to_string());
        }
    }
    None
}

fn socket_pair() -> Option<(OwnedFd, OwnedFd)> {
    let mut fds = [0i32; 2];
    let rc = unsafe {
        libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_CLOEXEC,
            0,
            fds.as_mut_ptr(),
        )
    };
    if rc != 0 {
        return None;
    }
    unsafe { Some((OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1]))) }
}

/// Handles des tubes nommés, avec leur nom, quand la trace d'API vise
/// `namedpipe` : leurs lectures et écritures y sont notées (#653).
fn watch_list() -> &'static Mutex<HashMap<usize, String>> {
    static W: std::sync::OnceLock<Mutex<HashMap<usize, String>>> = std::sync::OnceLock::new();
    W.get_or_init(|| Mutex::new(HashMap::new()))
}

fn watching() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let mut on = false;
        crate::thunks::api_topic("namedpipe", format_args!("named pipe I/O notes on"));
        if let Ok(v) = std::env::var("WINLUX_APITRACE") {
            let v = v.to_ascii_lowercase();
            on = v.is_empty()
                || v == "1"
                || v.split(',')
                    .any(|w| !w.is_empty() && "namedpipe".contains(w.trim()));
        }
        on
    })
}

fn watch(h: usize, label: String) {
    if watching() {
        crate::dlls::lock(watch_list()).insert(h, label);
    }
}

/// Nom sous lequel `h` est suivi, pour les notes de DuplicateHandle.
pub(crate) fn watched_label(h: usize) -> Option<String> {
    if !watching() {
        return None;
    }
    crate::dlls::lock(watch_list()).get(&h).cloned()
}

/// Handle reçu d'un autre processus (DuplicateHandle) : suivi s'il repose
/// sur une socket, comme les deux bouts d'un tube nommé, pour que ses
/// lectures et écritures soient notées ici aussi (#653).
pub(crate) fn watch_received(h: usize, from: &str) {
    if !watching() {
        return;
    }
    let Some(fd) = crate::dlls::kernel32::fd_of_handle(h) else {
        return;
    };
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } == 0 && st.st_mode & libc::S_IFMT == libc::S_IFSOCK {
        watch(h, format!("received from {from}"));
    }
}

/// Note d'une lecture ou écriture sur un tube nommé suivi.
pub(crate) fn note_io(h: usize, what: std::fmt::Arguments) {
    if !watching() {
        return;
    }
    let Some(label) = crate::dlls::lock(watch_list()).get(&h).cloned() else {
        return;
    };
    crate::thunks::api_topic("namedpipe", format_args!("{label} {h:#x}: {what}"));
}

/// `CreateNamedPipe` : nouvelle instance du tube `name`.
pub(crate) fn create(
    path: &str,
    open_mode: u32,
    _pipe_mode: u32,
    max_instances: u32,
    default_timeout: u32,
) -> usize {
    let Some(name) = pipe_name(path) else {
        crate::process::set_last_error(ERROR_INVALID_NAME);
        return usize::MAX;
    };
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    let list = st.pipes.entry(name.clone()).or_default();
    if open_mode & FILE_FLAG_FIRST_PIPE_INSTANCE != 0 && !list.is_empty() {
        crate::process::set_last_error(ERROR_ACCESS_DENIED);
        return usize::MAX;
    }
    let limit = if max_instances == 0 || max_instances >= 255 {
        usize::MAX
    } else {
        max_instances as usize
    };
    if list.len() >= limit {
        crate::process::set_last_error(ERROR_PIPE_BUSY);
        return usize::MAX;
    }
    let Some((server, client)) = socket_pair() else {
        crate::process::set_last_error(8);
        return usize::MAX;
    };
    let h = crate::dlls::kernel32::insert_file(std::fs::File::from(server));
    if open_mode & FILE_FLAG_OVERLAPPED != 0 {
        crate::dlls::kernel32::mark_overlapped_handle(h);
    }
    list.push(Instance {
        server: h,
        client: Some(client),
        connected: false,
        listening: false,
        generation: 0,
        default_timeout,
    });
    remote::mark(&name, h, default_timeout);
    crate::trace!("CreateNamedPipe({name}) = {h:#x}");
    crate::thunks::api_topic(
        "namedpipe",
        format_args!("CreateNamedPipe({name}) = {h:#x}"),
    );
    watch(h, format!("server {name}"));
    h
}

/// `CreateFile` sur un nom de tube : connexion à la première instance libre.
pub(crate) fn open_client(name: &str, flags: u32) -> usize {
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    let local = st.pipes.get_mut(name);
    let exists = local.is_some();
    let Some(inst) = local.and_then(|list| list.iter_mut().find(|i| i.client.is_some())) else {
        drop(st);
        // Pas d'instance libre ici : peut-être dans un autre processus.
        return match remote::connect(name) {
            Ok(fd) => {
                let h = crate::dlls::kernel32::insert_file(std::fs::File::from(fd));
                if flags & FILE_FLAG_OVERLAPPED != 0 {
                    crate::dlls::kernel32::mark_overlapped_handle(h);
                }
                crate::trace!("CreateFile(tube {name}, autre processus) = {h:#x}");
                crate::thunks::api_topic(
                    "namedpipe",
                    format_args!("CreateFile(pipe {name}, other process) = {h:#x}"),
                );
                crate::process::set_last_error(0);
                h
            }
            Err(seen) => {
                // Instance cédée à un enfant qui n'écoute pas encore : sous
                // Windows le tube existe déjà et le client s'y connecte tout
                // de suite. On attend que l'enfant ouvre son rendez-vous.
                if let Some(fd) = connect_handed_off(name) {
                    let h = crate::dlls::kernel32::insert_file(std::fs::File::from(fd));
                    if flags & FILE_FLAG_OVERLAPPED != 0 {
                        crate::dlls::kernel32::mark_overlapped_handle(h);
                    }
                    crate::trace!("CreateFile(tube {name}, cédé à un enfant) = {h:#x}");
                    crate::thunks::api_topic(
                        "namedpipe",
                        format_args!("CreateFile(pipe {name}, handed to a child) = {h:#x}"),
                    );
                    crate::process::set_last_error(0);
                    return h;
                }
                crate::thunks::api_topic(
                    "namedpipe",
                    format_args!(
                        "CreateFile(pipe {name}): no free instance (exists {exists}, seen {seen})"
                    ),
                );
                crate::process::set_last_error(if exists || seen {
                    ERROR_PIPE_BUSY
                } else {
                    ERROR_FILE_NOT_FOUND
                });
                usize::MAX
            }
        };
    };
    let fd = inst.client.take().expect("bout client");
    inst.connected = true;
    let h = crate::dlls::kernel32::insert_file(std::fs::File::from(fd));
    if flags & FILE_FLAG_OVERLAPPED != 0 {
        crate::dlls::kernel32::mark_overlapped_handle(h);
    }
    reg.changed.notify_all();
    crate::trace!("CreateFile(tube {name}) = {h:#x}");
    crate::thunks::api_topic(
        "namedpipe",
        format_args!("CreateFile(pipe {name}) = {h:#x}"),
    );
    watch(h, format!("client {name}"));
    crate::process::set_last_error(0);
    h
}

fn find_server(st: &mut State, h: usize) -> Option<&mut Instance> {
    st.pipes
        .values_mut()
        .flat_map(|l| l.iter_mut())
        .find(|i| i.server == h)
}

/// `ConnectNamedPipe(h, overlapped)` : attend qu'un client ouvre le tube.
pub(crate) fn connect(h: usize, overlapped: usize) -> i32 {
    crate::thunks::api_topic(
        "namedpipe",
        format_args!("ConnectNamedPipe({h:#x}, overlapped {})", overlapped != 0),
    );
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    let Some(inst) = find_server(&mut st, h) else {
        crate::process::set_last_error(ERROR_INVALID_HANDLE);
        return 0;
    };
    if inst.connected {
        crate::process::set_last_error(ERROR_PIPE_CONNECTED);
        return 0;
    }
    if !inst.listening {
        inst.listening = true;
        let name = st
            .pipes
            .iter()
            .find(|(_, l)| l.iter().any(|i| i.server == h))
            .map(|(n, _)| n.clone())
            .unwrap_or_default();
        let generation = inst_generation(&mut st, h);
        remote::listen(&name, h, generation);
    }
    if overlapped == 0 {
        loop {
            match find_server(&mut st, h) {
                Some(i) if i.connected => return 1,
                Some(_) => {}
                None => {
                    crate::process::set_last_error(ERROR_INVALID_HANDLE);
                    return 0;
                }
            }
            st = reg
                .changed
                .wait(st)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
    drop(st);
    // Opération inscrite comme ReadFile/WriteFile (#2219) : Internal =
    // STATUS_PENDING, hEvent remis à non signalé, et GetOverlappedResult
    // attend la connexion quand bWait vaut TRUE.
    let Some(pending) = (unsafe { crate::dlls::kernel32::begin_overlapped(h, overlapped) }) else {
        return 0;
    };
    let pending = std::sync::Arc::new(Mutex::new(Some(pending)));
    let in_thread = pending.clone();
    let spawned = std::thread::Builder::new()
        .name("winlux-pipe-connect".into())
        .spawn(move || {
            let Some(pending) = crate::dlls::lock(&in_thread).take() else {
                return;
            };
            let reg = registry();
            let mut st = crate::dlls::lock(&reg.state);
            let error = loop {
                if pending.cancelled() {
                    break ERROR_OPERATION_ABORTED;
                }
                match find_server(&mut st, h) {
                    Some(i) if i.connected => break 0,
                    Some(_) => {}
                    None => break ERROR_OPERATION_ABORTED,
                }
                let (g, _) = reg
                    .changed
                    .wait_timeout(st, std::time::Duration::from_millis(200))
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                st = g;
            };
            drop(st);
            pending.finish(0, error);
        });
    if spawned.is_err() {
        if let Some(p) = crate::dlls::lock(&pending).take() {
            p.abandon();
        }
        crate::process::set_last_error(8);
        return 0;
    }
    crate::process::set_last_error(ERROR_IO_PENDING);
    0
}

fn inst_generation(st: &mut State, h: usize) -> u64 {
    find_server(st, h).map(|i| i.generation).unwrap_or(0)
}

/// `DisconnectNamedPipe` : le client courant perd sa connexion (il lit la
/// fin du tube) et l'instance redevient libre pour le prochain
/// ConnectNamedPipe, avec le même handle. Sans cela, le serveur de crashpad
/// retrouvait l'ancien client parti à chaque tour (ConnectNamedPipe
/// répondait ERROR_PIPE_CONNECTED, ReadFile la fin du tube) et bouclait.
pub(crate) fn disconnect(h: usize) -> i32 {
    use std::os::fd::AsRawFd;
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    let Some(inst) = find_server(&mut st, h) else {
        // Bout cédé à un enfant ou handle ordinaire : rien à libérer.
        return 1;
    };
    let (Some(server), Some((new_server, new_client))) =
        (crate::dlls::kernel32::fd_of_handle(h), socket_pair())
    else {
        crate::process::set_last_error(8);
        return 0;
    };
    // Le nouveau bout prend la place de l'ancien sous le même descripteur ;
    // l'ancienne connexion se ferme avec lui.
    if unsafe { libc::dup3(new_server.as_raw_fd(), server, libc::O_CLOEXEC) } < 0 {
        crate::process::set_last_error(8);
        return 0;
    }
    drop(new_server);
    inst.client = Some(new_client);
    inst.connected = false;
    inst.listening = false;
    inst.generation += 1;
    reg.changed.notify_all();
    crate::trace!("DisconnectNamedPipe({h:#x})");
    1
}

/// Fermeture d'un bout serveur : l'instance disparaît du nom.
pub(crate) fn close_server(h: usize) {
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    let mut found = None;
    st.pipes.retain(|name, list| {
        let before = list.len();
        list.retain(|i| i.server != h);
        if list.len() != before {
            found = Some(name.clone());
        }
        !list.is_empty()
    });
    if let Some(name) = found {
        remote::unmark(&name, h);
        reg.changed.notify_all();
    }
}

/// Issue de `WaitNamedPipe`.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Attente {
    /// Une instance attend un client.
    Libre,
    /// Aucune instance du tube n'existe, ici ni ailleurs : retour immédiat.
    Absent,
    /// Le tube existe mais aucune instance ne s'est libérée à temps.
    Delai,
}

/// Délai par défaut d'un tube existant (NMPWAIT_USE_DEFAULT_WAIT) : celui
/// donné à CreateNamedPipe, 50 ms s'il valait 0.
fn default_wait(st: &State, name: &str, remote: Option<u32>) -> u32 {
    let local = st
        .pipes
        .get(name)
        .and_then(|l| l.first())
        .map(|i| i.default_timeout);
    match local.or(remote).unwrap_or(0) {
        0 => 50,
        ms => ms,
    }
}

/// Le tube a-t-il une instance quelque part (ce processus, un autre
/// processus, ou un enfant à qui ce processus vient d'en céder une) ?
/// Rend aussi le délai par défaut connu d'un autre processus.
fn exists(st: &State, name: &str) -> (bool, Option<u32>) {
    if st.pipes.contains_key(name) {
        return (true, None);
    }
    if let Some(ms) = remote::exists(name) {
        return (true, Some(ms));
    }
    if remote::available(name) {
        return (true, None);
    }
    let handed = crate::dlls::lock(handed_off())
        .get(name)
        .is_some_and(|t| t.elapsed() <= HANDOFF_WINDOW);
    (handed, None)
}

/// `WaitNamedPipe` : une instance attend-elle un client ?
pub(crate) fn wait(path: &str, timeout_ms: u32) -> Attente {
    let Some(name) = pipe_name(path) else {
        return Attente::Absent;
    };
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    // « If no instances of the specified named pipe exist, the
    // WaitNamedPipe function returns immediately, regardless of the
    // time-out value » (#2115).
    let (present, remote_default) = exists(&st, &name);
    if !present {
        return Attente::Absent;
    }
    let ms = if timeout_ms == 0 {
        default_wait(&st, &name, remote_default)
    } else {
        timeout_ms
    };
    let deadline = std::time::Instant::now()
        + std::time::Duration::from_millis(if ms == 0xFFFF_FFFF {
            u64::MAX / 4
        } else {
            ms as u64
        });
    loop {
        if st
            .pipes
            .get(&name)
            .is_some_and(|l| l.iter().any(|i| i.client.is_some()))
            || remote::available(&name)
        {
            return Attente::Libre;
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return Attente::Delai;
        }
        let (g, _) = reg
            .changed
            .wait_timeout(
                st,
                (deadline - now).min(std::time::Duration::from_millis(200)),
            )
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        st = g;
    }
}

pub unsafe extern "win64" fn wait_named_pipe_w(name: *const u16, timeout: u32) -> i32 {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let nom = crate::dlls::wstr(name);
    // Diagnostic (#2115) : un client bloqué ici se voit dans WINLUX_TRACE,
    // avec le délai demandé (0xffffffff = NMPWAIT_WAIT_FOREVER).
    crate::trace!("WaitNamedPipe({nom}, délai {timeout:#x}) : attente d'une instance libre");
    match wait(&nom, timeout) {
        Attente::Libre => {
            crate::trace!("WaitNamedPipe({nom}) : instance libre");
            1
        }
        Attente::Absent => {
            crate::trace!("WaitNamedPipe({nom}) : aucune instance du tube");
            crate::process::set_last_error(ERROR_FILE_NOT_FOUND);
            0
        }
        Attente::Delai => {
            crate::trace!("WaitNamedPipe({nom}) : délai écoulé, instances occupées");
            crate::process::set_last_error(ERROR_SEM_TIMEOUT);
            0
        }
    }
}

/// Instance de tube transmise à un enfant (voir `inherit`) : nom, bout
/// client en attente, connectée ?
pub(crate) fn export(h: usize) -> Option<(String, Option<i32>, bool)> {
    use std::os::fd::AsRawFd;
    let st = crate::dlls::lock(&registry().state);
    st.pipes.iter().find_map(|(name, list)| {
        let i = list.iter().find(|i| i.server == h)?;
        Some((
            name.clone(),
            i.client.as_ref().map(|c| c.as_raw_fd()),
            i.connected,
        ))
    })
}

/// Nom d'une instance serveur tel que Windows le rend pour FileNameInfo
/// (`\nom`, sans `\\.\pipe`). Crashpad reconstruit ainsi le nom du tube
/// qu'il a hérité pour en créer d'autres instances (#691) ; sans cela il
/// recevait le chemin du socket Unix sous-jacent (« socket:[N] »).
pub(crate) fn file_name(h: usize) -> Option<Vec<u16>> {
    let (name, _, _) = export(h)?;
    Some(format!("\\{name}").encode_utf16().collect())
}

/// Le parent cède l'instance à l'enfant : elle quitte son registre (son
/// handle reste un simple descripteur).
pub(crate) fn release(h: usize) {
    if let Some((name, _, _)) = export(h) {
        crate::thunks::api_topic(
            "namedpipe",
            format_args!("pipe {name} ({h:#x}) handed to a child process"),
        );
        crate::dlls::lock(handed_off()).insert(name, std::time::Instant::now());
    }
    close_server(h);
}

/// Noms des tubes dont ce processus a cédé une instance à un enfant, avec
/// l'heure de la cession. Crashpad crée le tube, lance son handler avec
/// l'instance en héritage puis s'y connecte aussitôt : sans attente, le
/// client recevait ERROR_FILE_NOT_FOUND et Audacity affichait « Cannot
/// start crashpad handler » (#942).
fn handed_off() -> &'static Mutex<HashMap<String, std::time::Instant>> {
    static H: std::sync::OnceLock<Mutex<HashMap<String, std::time::Instant>>> =
        std::sync::OnceLock::new();
    H.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Délai pendant lequel une instance cédée compte comme existante.
const HANDOFF_WINDOW: std::time::Duration = std::time::Duration::from_secs(30);
/// Attente maximale de l'enfant qui ouvre son rendez-vous.
const HANDOFF_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

fn connect_handed_off(name: &str) -> Option<OwnedFd> {
    let since = crate::dlls::lock(handed_off()).get(name).copied()?;
    if since.elapsed() > HANDOFF_WINDOW {
        return None;
    }
    let deadline = std::time::Instant::now() + HANDOFF_WAIT;
    while std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
        if let Ok(fd) = remote::connect(name) {
            return Some(fd);
        }
    }
    None
}

/// L'enfant reprend une instance héritée.
pub(crate) fn adopt(h: usize, name: &str, client: Option<OwnedFd>, connected: bool) {
    let reg = registry();
    let mut st = crate::dlls::lock(&reg.state);
    st.pipes
        .entry(name.to_string())
        .or_default()
        .push(Instance {
            server: h,
            client,
            connected,
            listening: false,
            generation: 0,
            default_timeout: 0,
        });
    remote::mark(name, h, 0);
    reg.changed.notify_all();
}

/// Rendez-vous entre processus : sockets Unix nommées
/// `<clé du nom>.<pid>.<handle>` dans un dossier privé.
mod remote {
    use super::{find_server, registry};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    pub(super) fn dir() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|d| d.is_dir())
            .unwrap_or_else(|| PathBuf::from(format!("/tmp/winlux-{}", unsafe { libc::getuid() })));
        let d = base.join("winlux-tubes");
        std::fs::create_dir_all(&d).ok()?;
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
        Some(d)
    }

    /// Clé courte et sans caractère spécial pour un nom de tube.
    fn key(name: &str) -> String {
        crate::dlls::bcrypt::sha256(name.as_bytes())[..12]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn address(path: &std::path::Path) -> Option<(libc::sockaddr_un, libc::socklen_t)> {
        use std::os::unix::ffi::OsStrExt;
        let mut a: libc::sockaddr_un = unsafe { std::mem::zeroed() };
        a.sun_family = libc::AF_UNIX as libc::sa_family_t;
        let b = path.as_os_str().as_bytes();
        if b.len() >= a.sun_path.len() {
            return None;
        }
        for (d, s) in a.sun_path.iter_mut().zip(b) {
            *d = *s as libc::c_char;
        }
        Some((
            a,
            std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
        ))
    }

    fn socket() -> Option<OwnedFd> {
        let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
        (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Les instances des autres processus qui attendent un client.
    fn candidates(name: &str) -> Vec<PathBuf> {
        let Some(d) = dir() else {
            return Vec::new();
        };
        let prefix = format!("{}.", key(name));
        let mine = format!("{prefix}{}.", std::process::id());
        let mut v: Vec<PathBuf> = std::fs::read_dir(&d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                // Le fichier de verrou partage le préfixe : ce n'est pas une
                // instance (le prendre pour une instance donnait 231, #803).
                n.starts_with(&prefix)
                    && !n.starts_with(&mine)
                    && !n.ends_with(".verrou")
                    && !n.ends_with(MARK)
            })
            .map(|e| e.path())
            .collect();
        v.sort();
        v
    }

    pub(super) fn available(name: &str) -> bool {
        !candidates(name).is_empty()
    }

    /// Suffixe du marqueur d'existence d'une instance.
    const MARK: &str = ".existe";

    pub(super) fn mark_path(d: &std::path::Path, name: &str, pid: u32, h: usize) -> PathBuf {
        d.join(format!("{}.{pid}.{h:x}{MARK}", key(name)))
    }

    /// CreateNamedPipe : l'instance `h` existe, même sans écouter. Le
    /// fichier porte le délai par défaut du tube (#2115).
    pub(super) fn mark(name: &str, h: usize, default_timeout: u32) {
        let Some(d) = dir() else {
            return;
        };
        let path = mark_path(&d, name, std::process::id(), h);
        // Le dossier est déjà en 0700. Un lecteur qui tombe sur le fichier
        // encore vide lit le délai 0, soit 50 ms.
        let _ = std::fs::write(&path, default_timeout.to_string());
    }

    /// Fermeture (ou cession) de l'instance `h`.
    pub(super) fn unmark(name: &str, h: usize) {
        if let Some(d) = dir() {
            let _ = std::fs::remove_file(mark_path(&d, name, std::process::id(), h));
        }
    }

    fn alive(pid: i32) -> bool {
        pid > 0
            && (unsafe { libc::kill(pid, 0) } == 0
                || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
    }

    /// Une instance du tube existe-t-elle dans un autre processus vivant ?
    /// Rend son délai par défaut. Le marqueur d'un processus disparu (tué
    /// sans fermer ses handles) est effacé.
    pub(super) fn exists(name: &str) -> Option<u32> {
        let d = dir()?;
        let prefix = format!("{}.", key(name));
        let mine = std::process::id();
        let mut found = None;
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let Some(rest) = n.strip_prefix(&prefix).and_then(|r| r.strip_suffix(MARK)) else {
                continue;
            };
            let Some(pid) = rest.split('.').next().and_then(|p| p.parse::<u32>().ok()) else {
                continue;
            };
            if pid == mine {
                continue;
            }
            if !alive(pid as i32) {
                let _ = std::fs::remove_file(e.path());
                continue;
            }
            if found.is_none() {
                found = Some(
                    std::fs::read_to_string(e.path())
                        .ok()
                        .and_then(|t| t.trim().parse().ok())
                        .unwrap_or(0),
                );
            }
        }
        found
    }

    /// Connexion à une instance d'un autre processus. Err(true) : il y en
    /// avait, mais aucune n'a répondu.
    pub(super) fn connect(name: &str) -> Result<OwnedFd, bool> {
        let Some(d) = dir() else {
            return Err(false);
        };
        // Un verrou par nom : deux clients ne prennent pas la même instance.
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(d.join(format!("{}.verrou", key(name))))
            .map_err(|_| false)?;
        unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) };
        // Une entrée dont personne n'écoute plus (processus disparu) ne
        // compte pas : le tube n'existe pas, ERROR_FILE_NOT_FOUND (#803).
        let mut seen = false;
        for path in candidates(name) {
            let (Some(s), Some((a, len))) = (socket(), address(&path)) else {
                continue;
            };
            let rc = unsafe {
                libc::connect(s.as_raw_fd(), (&a as *const libc::sockaddr_un).cast(), len)
            };
            let errno = std::io::Error::last_os_error().raw_os_error();
            // Pris, ou abandonné par un processus disparu : on l'efface.
            let _ = std::fs::remove_file(&path);
            if rc == 0 {
                return Ok(s);
            }
            if !matches!(errno, Some(libc::ECONNREFUSED | libc::ENOENT)) {
                seen = true;
            }
        }
        Err(seen)
    }

    /// ConnectNamedPipe : ouvre le rendez-vous de l'instance `h` et attend,
    /// dans un fil, un client d'un autre processus.
    pub(super) fn listen(name: &str, h: usize, generation: u64) {
        let Some(d) = dir() else {
            return;
        };
        let path = d.join(format!(
            "{}.{}.{h:x}.{generation}",
            key(name),
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let (Some(l), Some((a, len))) = (socket(), address(&path)) else {
            return;
        };
        unsafe {
            if libc::bind(l.as_raw_fd(), (&a as *const libc::sockaddr_un).cast(), len) != 0
                || libc::listen(l.as_raw_fd(), 4) != 0
            {
                return;
            }
        }
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        let socket_path = path.clone();
        let spawned = std::thread::Builder::new()
            .name("winlux-pipe-accept".into())
            .spawn(move || {
                let path = socket_path;
                loop {
                    {
                        let mut st = crate::dlls::lock(&registry().state);
                        match find_server(&mut st, h) {
                            Some(i) if i.generation != generation => break,
                            Some(i) if !i.connected && i.client.is_some() => {}
                            Some(i) => {
                                i.listening = false;
                                break;
                            }
                            None => break,
                        }
                    }
                    let mut p = libc::pollfd {
                        fd: l.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    if unsafe { libc::poll(&mut p, 1, 200) } <= 0 {
                        continue;
                    }
                    let a = unsafe {
                        libc::accept4(
                            l.as_raw_fd(),
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            libc::SOCK_CLOEXEC,
                        )
                    };
                    if a < 0 {
                        continue;
                    }
                    let accepted = unsafe { OwnedFd::from_raw_fd(a) };
                    let reg = registry();
                    let mut st = crate::dlls::lock(&reg.state);
                    let Some(i) = find_server(&mut st, h) else {
                        break;
                    };
                    let Some(server) = crate::dlls::kernel32::fd_of_handle(h) else {
                        break;
                    };
                    if i.connected
                        || i.generation != generation
                        || unsafe { libc::dup3(accepted.as_raw_fd(), server, libc::O_CLOEXEC) } < 0
                    {
                        continue;
                    }
                    i.client = None;
                    i.connected = true;
                    i.listening = false;
                    reg.changed.notify_all();
                    crate::trace!("tube {h:#x} : client d'un autre processus");
                    crate::thunks::api_topic(
                        "namedpipe",
                        format_args!(
                            "pipe {h:#x}: client from another process, server end replaced"
                        ),
                    );
                    break;
                }
                let _ = std::fs::remove_file(&path);
            });
        if spawned.is_err() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_de_tubes() {
        assert_eq!(
            pipe_name("\\\\.\\pipe\\uv\\abc-12").as_deref(),
            Some("uv\\abc-12")
        );
        assert_eq!(pipe_name("\\\\?\\PIPE\\Truc").as_deref(), Some("truc"));
        assert_eq!(pipe_name("C:\\pipe\\x"), None);
    }

    /// #803 : un tube que personne n'a créé n'existe pas. Le fichier de
    /// verrou laissé par une première tentative ne le rend pas « occupé ».
    #[test]
    fn tube_absent_donne_fichier_introuvable() {
        let _teb = crate::process::test_teb();
        let name = format!("winlux-test-absent-{}", std::process::id());
        for _ in 0..2 {
            assert_eq!(open_client(&name, 0), usize::MAX);
            assert_eq!(crate::process::last_error(), ERROR_FILE_NOT_FOUND);
        }
    }

    /// #691 : FileNameInfo d'une instance de tube rend « \\nom », comme
    /// Windows. Crashpad en tire le nom du tube hérité et en crée d'autres
    /// instances ; il recevait « socket:[N] » et le client ne trouvait plus
    /// le tube.
    #[test]
    fn nom_du_tube_par_file_name_info() {
        let _teb = crate::process::test_teb();
        let name = format!("crashpad_{}_test", std::process::id());
        let h = create(&format!("\\\\.\\pipe\\{name}"), 3, 0, 255, 0);
        assert_ne!(h, usize::MAX);
        let mut buf = [0u8; 4 + 2 * 260];
        let ok = unsafe {
            crate::dlls::kernel32::get_file_information_by_handle_ex(
                h,
                2,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        assert_eq!(ok, 1);
        let len = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize / 2;
        let wide: Vec<u16> = buf[4..4 + 2 * len]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        assert_eq!(String::from_utf16_lossy(&wide), format!("\\{name}"));
        close_server(h);
    }

    /// #2219 : ConnectNamedPipe asynchrone. L'événement de l'OVERLAPPED,
    /// laissé signalé, est remis à non signalé ; GetOverlappedResult rend
    /// ERROR_IO_INCOMPLETE avec bWait = FALSE et attend la connexion avec
    /// bWait = TRUE (Teams attendait l'événement, qui rendait tout de suite,
    /// puis GetOverlappedResult échouait).
    #[test]
    fn connexion_asynchrone_attendue_2219() {
        use crate::dlls::kernel32 as k;
        let _teb = crate::process::test_teb();
        let name = format!("winlux-test-2219-{}", std::process::id());
        let h = create(&format!("\\\\.\\pipe\\{name}"), 3 | 0x4000_0000, 0, 1, 0);
        assert_ne!(h, usize::MAX);
        // Événement à réinitialisation manuelle, créé signalé.
        let event = unsafe { k::create_event_a(0, 1, 1, std::ptr::null()) };
        let mut ov: k::Overlapped = unsafe { std::mem::zeroed() };
        ov.event = event;
        let ov_ptr = &mut ov as *mut k::Overlapped;
        assert_eq!(connect(h, ov_ptr as usize), 0);
        assert_eq!(crate::process::last_error(), ERROR_IO_PENDING);
        assert_eq!(
            unsafe { std::ptr::read_volatile(&(*ov_ptr).internal) },
            0x103
        );
        assert_eq!(
            k::wait_for_single_object(event, 0),
            0x102,
            "événement non remis à zéro"
        );
        let mut n = 7u32;
        assert_eq!(unsafe { k::get_overlapped_result(h, ov_ptr, &mut n, 0) }, 0);
        assert_eq!(crate::process::last_error(), 996);
        let client_name = name.clone();
        let client = std::thread::spawn(move || {
            let _teb = crate::process::test_teb();
            std::thread::sleep(std::time::Duration::from_millis(100));
            open_client(&client_name, 0)
        });
        assert_eq!(unsafe { k::get_overlapped_result(h, ov_ptr, &mut n, 1) }, 1);
        assert_eq!(n, 0);
        assert_eq!(unsafe { std::ptr::read_volatile(&(*ov_ptr).internal) }, 0);
        assert_eq!(k::wait_for_single_object(event, 0), 0);
        let c = client.join().unwrap();
        assert_ne!(c, usize::MAX);
        k::close_handle(c);
        k::close_handle(event);
        close_server(h);
    }

    /// #2786 : PIPE_NOWAIT. ReadFile sur un tube vide rend tout de suite
    /// ERROR_NO_DATA au lieu de bloquer ; les données arrivées se lisent ;
    /// SetNamedPipeHandleState(PIPE_WAIT) rend le handle bloquant.
    #[test]
    fn tube_non_bloquant_2786() {
        use crate::dlls::kernel32 as k;
        let _teb = crate::process::test_teb();
        let name = format!("winlux-test-2786-{}", std::process::id());
        let path = format!("\\\\.\\pipe\\{name}\0");
        let h = unsafe { k::create_named_pipe_a(path.as_ptr(), 3, 1, 1, 4096, 4096, 0, 0) };
        assert_ne!(h, usize::MAX);
        let c = open_client(&name, 0);
        assert_ne!(c, usize::MAX);
        let mut buf = [0u8; 12];
        let mut n = 7u32;
        let t = std::time::Instant::now();
        assert_eq!(
            unsafe { k::read_file(h, buf.as_mut_ptr(), 12, &mut n, 0) },
            0
        );
        assert_eq!(crate::process::last_error(), 232);
        assert_eq!(n, 0);
        assert!(t.elapsed() < std::time::Duration::from_millis(500));
        let msg = b"<init/>";
        let mut w = 0u32;
        assert_eq!(
            unsafe { k::write_file(c, msg.as_ptr(), msg.len() as u32, &mut w, 0) },
            1
        );
        assert_eq!(
            unsafe { k::read_file(h, buf.as_mut_ptr(), 12, &mut n, 0) },
            1
        );
        assert_eq!(&buf[..n as usize], msg);
        // Retour au mode bloquant : la lecture attend l'écriture du client.
        let wait = 0u32;
        assert_eq!(
            unsafe { k::set_named_pipe_handle_state(h, &wait, std::ptr::null(), std::ptr::null()) },
            1
        );
        let writer = std::thread::spawn(move || {
            let _teb = crate::process::test_teb();
            std::thread::sleep(std::time::Duration::from_millis(100));
            let mut w = 0u32;
            unsafe { k::write_file(c, b"ok".as_ptr(), 2, &mut w, 0) }
        });
        assert_eq!(
            unsafe { k::read_file(h, buf.as_mut_ptr(), 12, &mut n, 0) },
            1
        );
        assert_eq!(&buf[..n as usize], b"ok");
        assert_eq!(writer.join().unwrap(), 1);
        k::close_handle(c);
        k::close_handle(h);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// #2115 : WaitNamedPipe sur un tube qui n'existe nulle part rend tout
    /// de suite ERROR_FILE_NOT_FOUND, quel que soit le délai.
    #[test]
    fn attente_d_un_tube_absent_immediate_2115() {
        let _teb = crate::process::test_teb();
        let name = wide(&format!(
            "\\\\.\\pipe\\winlux-test-2115-absent-{}",
            std::process::id()
        ));
        for timeout in [1500, 0xFFFF_FFFF, 0] {
            let t = std::time::Instant::now();
            assert_eq!(unsafe { wait_named_pipe_w(name.as_ptr(), timeout) }, 0);
            assert_eq!(crate::process::last_error(), ERROR_FILE_NOT_FOUND);
            assert!(
                t.elapsed() < std::time::Duration::from_millis(1000),
                "délai {timeout:#x} : {:?}",
                t.elapsed()
            );
        }
    }

    /// #2115 : tube existant. Instance libre : 1. Toutes occupées : le
    /// délai demandé, puis ERROR_SEM_TIMEOUT ; avec le délai 0, celui de
    /// CreateNamedPipe.
    #[test]
    fn attente_d_un_tube_occupe_2115() {
        let _teb = crate::process::test_teb();
        let short = format!("winlux-test-2115-occupe-{}", std::process::id());
        let path = format!("\\\\.\\pipe\\{short}");
        let name = wide(&path);
        let h = create(&path, 3, 0, 1, 600);
        assert_ne!(h, usize::MAX);
        assert_eq!(unsafe { wait_named_pipe_w(name.as_ptr(), 300) }, 1);
        let c = open_client(&short, 0);
        assert_ne!(c, usize::MAX);
        for (timeout, min) in [(300u32, 300u64), (0, 600)] {
            let t = std::time::Instant::now();
            assert_eq!(unsafe { wait_named_pipe_w(name.as_ptr(), timeout) }, 0);
            assert_eq!(crate::process::last_error(), ERROR_SEM_TIMEOUT);
            assert!(
                t.elapsed() >= std::time::Duration::from_millis(min - 20),
                "délai {timeout} : {:?}",
                t.elapsed()
            );
        }
        crate::dlls::kernel32::close_handle(c);
        close_server(h);
        assert_eq!(unsafe { wait_named_pipe_w(name.as_ptr(), 300) }, 0);
        assert_eq!(crate::process::last_error(), ERROR_FILE_NOT_FOUND);
    }

    /// #2115 : une instance d'un autre processus vivant, même sans écouter,
    /// fait exister le tube (et donne son délai par défaut) ; le marqueur
    /// d'un processus disparu ne compte pas et s'efface.
    #[test]
    fn tube_d_un_autre_processus_2115() {
        let _teb = crate::process::test_teb();
        let short = format!("winlux-test-2115-autre-{}", std::process::id());
        let name = wide(&format!("\\\\.\\pipe\\{short}"));
        let d = remote::dir().unwrap();
        // Processus vivant qui n'est pas nous : notre parent.
        let parent = unsafe { libc::getppid() } as u32;
        let vivant = remote::mark_path(&d, &short, parent, 0x5a);
        std::fs::write(&vivant, "250").unwrap();
        let t = std::time::Instant::now();
        assert_eq!(unsafe { wait_named_pipe_w(name.as_ptr(), 0) }, 0);
        assert_eq!(crate::process::last_error(), ERROR_SEM_TIMEOUT);
        assert!(t.elapsed() >= std::time::Duration::from_millis(230));
        std::fs::remove_file(&vivant).unwrap();
        // Processus terminé et récolté : son pid ne désigne plus personne.
        let mut fini = std::process::Command::new("/bin/true").spawn().unwrap();
        let mort = fini.id();
        fini.wait().unwrap();
        let orphelin = remote::mark_path(&d, &short, mort, 0x5b);
        std::fs::write(&orphelin, "250").unwrap();
        let t = std::time::Instant::now();
        assert_eq!(unsafe { wait_named_pipe_w(name.as_ptr(), 1500) }, 0);
        assert_eq!(crate::process::last_error(), ERROR_FILE_NOT_FOUND);
        assert!(t.elapsed() < std::time::Duration::from_millis(1000));
        assert!(!orphelin.exists());
    }
}
