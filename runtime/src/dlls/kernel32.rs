use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::ThreadId;

static PROCESS_HEAP: AtomicUsize = AtomicUsize::new(0);
struct VmRegion {
    size: usize,
    /// Protection Windows de chaque page, 0 pour une page réservée mais non
    /// engagée.
    pages: PageMap,
    allocation_protection: u32,
    kind: u32,
}

/// Protections des pages d'une région, rangées par plages contiguës de même
/// valeur : le ramasse-miettes de .NET réserve 256 Gio d'un coup, soit 67
/// millions de pages qu'un tableau par page faisait payer ~335 Mio de RAM
/// (#665).
#[derive(Clone)]
pub(crate) struct PageMap {
    /// Début de chaque plage -> valeur ; plages voisines toujours distinctes.
    runs: std::collections::BTreeMap<usize, u32>,
    len: usize,
}

impl PageMap {
    pub(crate) fn new(len: usize, value: u32) -> Self {
        let mut runs = std::collections::BTreeMap::new();
        runs.insert(0, value);
        PageMap { runs, len }
    }
    fn from_pages(values: &[u32]) -> Self {
        let mut runs = std::collections::BTreeMap::new();
        let mut last = None;
        for (i, &v) in values.iter().enumerate() {
            if last != Some(v) {
                runs.insert(i, v);
                last = Some(v);
            }
        }
        if runs.is_empty() {
            runs.insert(0, 0);
        }
        PageMap {
            runs,
            len: values.len(),
        }
    }
    pub(crate) fn get(&self, page: usize) -> u32 {
        self.runs.range(..=page).next_back().map_or(0, |(_, &v)| v)
    }
    fn committed(&self, page: usize) -> bool {
        self.get(page) != 0
    }
    /// Toutes les pages de [first, first + count) sont-elles engagées ?
    fn all_committed(&self, first: usize, count: usize) -> bool {
        if count == 0 {
            return true;
        }
        self.get(first) != 0
            && self
                .runs
                .range(first + 1..first + count)
                .all(|(_, &v)| v != 0)
    }
    /// Donne la valeur `value` aux pages [first, first + count).
    pub(crate) fn fill(&mut self, first: usize, count: usize, value: u32) {
        let end = (first + count).min(self.len);
        if first >= end {
            return;
        }
        let after = self.get(end);
        let inner: Vec<usize> = self.runs.range(first..end).map(|(&k, _)| k).collect();
        for k in inner {
            self.runs.remove(&k);
        }
        if end < self.len {
            self.runs.insert(end, after);
        }
        self.runs.insert(first, value);
        // Fusion avec les voisines de même valeur.
        if end < self.len && after == value {
            self.runs.remove(&end);
        }
        if first > 0 && self.get(first - 1) == value {
            self.runs.remove(&first);
        }
    }
    /// Plage [début, fin) de même valeur qui contient `page`.
    fn run_bounds(&self, page: usize) -> (usize, usize) {
        let start = self.runs.range(..=page).next_back().map_or(0, |(&k, _)| k);
        let end = self
            .runs
            .range(page + 1..)
            .next()
            .map_or(self.len, |(&k, _)| k);
        (start, end)
    }
}

/// PE mappings belong to the loader, but must be visible to the Windows VM APIs.
pub(crate) fn register_image(base: usize, protection: Vec<u32>) {
    let pages = protection.len();
    let mut maps = allocs();
    // Une image déchargée sans être retirée laisserait une entrée qui
    // recouvre celle-ci : VirtualQuery et VirtualProtect la trouveraient
    // d'abord (GIMP, relocations MinGW refusées).
    let end = base + pages * 4096;
    maps.retain(|&b, r| b + r.size <= base || b >= end);
    maps.insert(
        base,
        VmRegion {
            size: pages * 4096,
            pages: PageMap::from_pages(&protection),
            allocation_protection: 0x80,
            kind: 0x1000000,
        },
    );
}
/// Image déchargée (FreeLibrary, liaison ratée) : ses pages ne sont plus
/// visibles de VirtualQuery et VirtualProtect. Ne touche qu'une entrée
/// d'image, jamais une réservation de VirtualAlloc.
pub(crate) fn unregister_image(base: usize) {
    let mut maps = allocs();
    if maps.get(&base).is_some_and(|r| r.kind == 0x1000000) {
        maps.remove(&base);
    }
}

static ALLOCS: OnceLock<Mutex<HashMap<usize, VmRegion>>> = OnceLock::new();

/// Table des réservations VirtualAlloc, verrouillée : le thread qui la
/// tient ne peut pas être arrêté par SuspendThread (#2065), sinon le
/// thread qui suspend resterait bloqué dans son `VirtualQuery` suivant.
/// Les champs se libèrent dans l'ordre : le verrou, puis la garde.
struct AllocsGuard {
    maps: std::sync::MutexGuard<'static, HashMap<usize, VmRegion>>,
    _hold: super::thread_ctl::NoPark,
}

impl std::ops::Deref for AllocsGuard {
    type Target = HashMap<usize, VmRegion>;
    fn deref(&self) -> &Self::Target {
        &self.maps
    }
}

impl std::ops::DerefMut for AllocsGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.maps
    }
}

fn allocs() -> AllocsGuard {
    let hold = super::thread_ctl::no_park();
    let mut g = AllocsGuard {
        maps: lock(ALLOCS.get_or_init(|| Mutex::new(HashMap::new()))),
        _hold: hold,
    };
    apply_host_stack_growth(&mut g.maps);
    g
}

/// Pages de pile engagées par le gestionnaire de signal pendant que le code
/// de Winlux tournait sur la pile d'un programme (`grow_stack_from_host`).
/// Le gestionnaire ne peut ni prendre le verrou de la table ni allouer : il
/// note la page ici, et la table est mise à jour au prochain `allocs()`.
static HOST_GROWN: [AtomicUsize; 128] = [const { AtomicUsize::new(0) }; 128];
static HOST_GROWN_ANY: AtomicBool = AtomicBool::new(false);

fn apply_host_stack_growth(maps: &mut HashMap<usize, VmRegion>) {
    const PAGE: usize = 4096;
    const PAGE_READWRITE: u32 = 0x04;
    if !HOST_GROWN_ANY.swap(false, Ordering::AcqRel) {
        return;
    }
    for slot in &HOST_GROWN {
        let page = slot.swap(0, Ordering::AcqRel);
        if page == 0 {
            continue;
        }
        let Some((&base, r)) = maps
            .iter_mut()
            .find(|(&b, r)| page >= b && page < b + r.size)
        else {
            continue;
        };
        let index = (page - base) / PAGE;
        r.pages.fill(index, 1, PAGE_READWRITE);
        // La garde descend d'une page, comme pour une faute du programme :
        // la page réservée est déjà inaccessible, seule la table change.
        if index > 0 && !r.pages.committed(index - 1) {
            r.pages.fill(index - 1, 1, PAGE_READWRITE | PAGE_GUARD);
        }
    }
}

/// Page notée par `grow_stack_from_host` et pas encore reportée ?
fn host_grown(page: usize) -> bool {
    HOST_GROWN_ANY.load(Ordering::Acquire)
        && HOST_GROWN.iter().any(|s| s.load(Ordering::Acquire) == page)
}

/// Faute dans le code de Winlux sur une page inaccessible de la pile
/// décrite par le TEB (sa garde, ou une page réservée dessous) : le code
/// d'une API intégrée s'exécute sur la pile du programme, et une pile
/// préparée par le programme (le runtime msys2 de Git pour Windows) n'a
/// que quelques pages engagées. Windows agrandirait cette pile ; on engage
/// la page, TEB.StackLimit suit, et l'instruction est rejouée. Appelée
/// dans le gestionnaire de signal : seulement mprotect et des atomiques.
/// Faux si la faute n'est pas dans cette pile, ou trop près de son bas
/// (vrai débordement, laissé au rapport de plantage).
pub(crate) unsafe fn grow_stack_from_host(teb: usize, addr: usize, rsp: usize) -> bool {
    const PAGE: usize = 4096;
    if teb == 0 {
        return false;
    }
    let base = std::ptr::read_unaligned((teb + crate::process::TEB_STACK_BASE) as *const usize);
    let bottom = std::ptr::read_unaligned((teb + 0x1478) as *const usize);
    let page = addr & !(PAGE - 1);
    if bottom == 0
        || page < bottom + 2 * PAGE
        || addr >= base
        || rsp < bottom
        || rsp >= base
        || addr >= rsp.saturating_add(PAGE)
    {
        return false;
    }
    if libc::mprotect(
        page as *mut c_void,
        PAGE,
        libc::PROT_READ | libc::PROT_WRITE,
    ) != 0
    {
        return false;
    }
    let limit = (teb + crate::process::TEB_STACK_LIMIT) as *mut usize;
    if page < std::ptr::read_unaligned(limit) {
        std::ptr::write_unaligned(limit, page);
    }
    for slot in &HOST_GROWN {
        if slot
            .compare_exchange(0, page, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            break;
        }
    }
    HOST_GROWN_ANY.store(true, Ordering::Release);
    true
}
static HEAP_ALLOCS: OnceLock<Mutex<HashMap<usize, usize>>> = OnceLock::new();
pub(crate) struct GlobalMemory {
    pub(crate) bytes: Vec<u8>,
    locks: u32,
    flags: u32,
}
static GLOBAL_MEMORY: OnceLock<Mutex<HashMap<usize, Arc<Mutex<GlobalMemory>>>>> = OnceLock::new();
enum FileHandle {
    File(Arc<Mutex<File>>),
}
static HANDLES: OnceLock<Mutex<HashMap<usize, FileHandle>>> = OnceLock::new();
/// Handles ouverts avec FILE_FLAG_OVERLAPPED : seuls ceux-là rendent
/// ReadFile/WriteFile asynchrones quand un OVERLAPPED est fourni.
static OVERLAPPED_HANDLES: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
fn overlapped_handles() -> &'static Mutex<HashSet<usize>> {
    OVERLAPPED_HANDLES.get_or_init(|| Mutex::new(HashSet::new()))
}
pub(crate) fn mark_overlapped_handle(h: usize) {
    lock(overlapped_handles()).insert(h);
}
pub(crate) fn is_overlapped_handle(h: usize) -> bool {
    lock(overlapped_handles()).contains(&h)
}
/// Tubes en mode non bloquant (PIPE_NOWAIT, par CreateNamedPipe ou
/// SetNamedPipeHandleState) : ReadFile rend la main tout de suite, avec
/// ERROR_NO_DATA quand le tube est vide (#2786).
static NOWAIT_PIPES: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
fn nowait_pipes() -> &'static Mutex<HashSet<usize>> {
    NOWAIT_PIPES.get_or_init(|| Mutex::new(HashSet::new()))
}
const PIPE_NOWAIT: u32 = 1;
fn set_pipe_nowait(h: usize, nowait: bool) {
    if nowait {
        lock(nowait_pipes()).insert(h);
    } else {
        lock(nowait_pipes()).remove(&h);
    }
}
fn is_nowait_pipe(h: usize) -> bool {
    lock(nowait_pipes()).contains(&h)
}
struct IoResult {
    done: bool,
    /// Internal, InternalHigh et hEvent sont à jour : GetOverlappedResult
    /// avec bWait = TRUE peut rendre la main (#2629).
    signalled: bool,
    bytes: u32,
    error: u32,
}
impl IoOperation {
    /// Résultat noté : l'OVERLAPPED n'est plus « en cours » pour une
    /// nouvelle opération (Internal déjà écrit par l'appelant).
    fn note_result(&self, bytes: u32, error: u32) {
        crate::dlls::named_pipes::note_io(
            self.file_handle,
            format_args!("overlapped I/O done: {bytes} bytes, error {error}"),
        );
        let mut state = lock(&self.state);
        state.bytes = bytes;
        state.error = error;
        state.done = true;
    }
    /// Événement signalé après Internal : GetOverlappedResult est réveillé.
    fn mark_signalled(&self) {
        let mut state = lock(&self.state);
        state.signalled = true;
        self.changed.notify_all();
    }
}
struct IoOperation {
    file_handle: usize,
    issuing_thread: ThreadId,
    state: Mutex<IoResult>,
    changed: Condvar,
    cancelled: std::sync::atomic::AtomicBool,
}
static IO_OPERATIONS: OnceLock<Mutex<HashMap<usize, Arc<IoOperation>>>> = OnceLock::new();
#[derive(Clone, Copy)]
struct CompletionPacket {
    bytes: u32,
    key: usize,
    overlapped: usize,
    error: u32,
}
struct CompletionPortState {
    queue: VecDeque<CompletionPacket>,
    /// Fils qui ont retiré un paquet, avec leur numéro de fil Linux.
    active: HashMap<ThreadId, i32>,
}
pub(crate) struct CompletionPort {
    state: Mutex<CompletionPortState>,
    changed: Condvar,
    max_concurrency: usize,
}
static IOCP_ASSOCIATIONS: OnceLock<Mutex<HashMap<usize, (Arc<CompletionPort>, usize)>>> =
    OnceLock::new();
static NEXT_HANDLE: AtomicUsize = AtomicUsize::new(0x1_0000);
static TEMP_FILE_SEQUENCE: AtomicU32 = AtomicU32::new(1);

/// Sémaphore à compteur (CreateSemaphore) : (compteur, maximum).
pub(crate) struct SemaphoreObject {
    count: Mutex<(i32, i32)>,
    changed: Condvar,
    /// Sémaphore nommé partagé avec d'autres processus (#20) : compteur et
    /// maximum dans la page partagée, qui fait foi à la place de `count`.
    shared: std::sync::OnceLock<crate::dlls::inherit::SharedWord>,
}
pub(crate) struct EventObject {
    manual_reset: bool,
    signaled: Mutex<bool>,
    changed: Condvar,
    /// État partagé avec d'autres processus (événement hérité, voir
    /// `inherit`) : quand il est là, il fait foi à la place de `signaled`.
    shared: std::sync::OnceLock<crate::dlls::inherit::SharedWord>,
}
impl EventObject {
    fn new(manual_reset: bool, initial: bool) -> EventObject {
        EventObject {
            manual_reset,
            signaled: Mutex::new(initial),
            changed: Condvar::new(),
            shared: std::sync::OnceLock::new(),
        }
    }
    /// Signalé ? (sans le consommer)
    fn is_set(&self, local: &bool) -> bool {
        match self.shared.get() {
            Some(w) => w.get() != 0,
            None => *local,
        }
    }
    fn store(&self, local: &mut bool, v: bool) {
        match self.shared.get() {
            Some(w) => w.set(v),
            None => *local = v,
        }
    }
    /// Prend le signal (remis à zéro pour un événement automatique).
    fn take(&self, local: &mut bool) -> bool {
        match self.shared.get() {
            Some(w) if self.manual_reset => w.get() != 0,
            Some(w) => w.take(),
            None => {
                let was = *local;
                if was && !self.manual_reset {
                    *local = false;
                }
                was
            }
        }
    }
    /// Rend l'événement partageable avec un processus enfant : descripteur
    /// de la page partagée qui porte son état.
    pub(crate) fn share(&self) -> Option<i32> {
        let _gate = sync_gate();
        let local = lock(&self.signaled);
        if self.shared.get().is_none() {
            let w = crate::dlls::inherit::SharedWord::create(*local)?;
            let _ = self.shared.set(w);
            // Les attentes locales en cours repartent sur la page partagée,
            // comme pour les mutex et les sémaphores : sans ce réveil, un fil
            // entré dans WaitForSingleObject(INFINITE) avant le partage
            // dormait sur `changed` et ne voyait jamais le SetEvent de
            // l'autre processus (processus GPU de Firefox et Thunderbird).
            self.changed.notify_all();
            drop(local);
            wake_multi_waiters(self);
        }
        self.shared.get().map(|w| w.fd())
    }
    /// Événement dont l'état vit dans une page partagée héritée.
    pub(crate) fn adopt(manual_reset: bool, word: crate::dlls::inherit::SharedWord) -> SyncHandle {
        let e = EventObject::new(manual_reset, false);
        let _ = e.shared.set(word);
        SyncHandle::Event(Arc::new(e))
    }
}
struct MutexState {
    owner: Option<ThreadId>,
    /// Tid Linux du propriétaire, pour passer le mutex dans une page
    /// partagée (DuplicateHandle vers un autre processus, #767).
    owner_os: u32,
    recursion: usize,
    /// Fils endormis sur `changed` dans wait_mutex : sans eux, libérer le
    /// mutex ne réveille personne (notify_one coûte un appel futex).
    waiters: usize,
}
pub(crate) struct MutexObject {
    state: Mutex<MutexState>,
    changed: Condvar,
    /// Mutex nommé partagé avec d'autres processus (#20) : propriétaire (tid
    /// Linux) et récursion dans la page partagée, à la place de `state`.
    shared: std::sync::OnceLock<crate::dlls::inherit::SharedWord>,
}

// Page d'état d'un objet nommé partagé entre processus (#20), en mots de
// 32 bits : 0 = état (événement signalé, tid du propriétaire d'un mutex,
// compteur d'un sémaphore), 1 = récursion du mutex ou maximum du sémaphore,
// 2 = type d'objet, 3 = réinitialisation manuelle d'un événement.
const SHARED_KIND_EVENT: u32 = 1;
const SHARED_KIND_MUTEX: u32 = 2;
const SHARED_KIND_SEMAPHORE: u32 = 3;

fn os_thread_id() -> u32 {
    // tid noyau gardé par fil : évite un gettid par EnterCriticalSection ou
    // WaitForSingleObject. Pas lu dans le TEB : un fil créé hors de notre
    // chemin hérite de la base GS de son créateur, donc de son TEB et de son
    // tid, et prenait pour sien un mutex tenu par l'autre (témoin Synchro).
    thread_local! {
        static TID: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let cached = TID.try_with(|c| c.get()).unwrap_or(0);
    if cached != 0 {
        return cached;
    }
    static ATFORK: std::sync::Once = std::sync::Once::new();
    ATFORK.call_once(|| {
        // Après fork, le fil de l'enfant a un autre tid : le cache repart à zéro.
        extern "C" fn child() {
            let _ = TID.try_with(|c| c.set(0));
        }
        unsafe { libc::pthread_atfork(None, None, Some(child)) };
    });
    let tid = unsafe { libc::syscall(libc::SYS_gettid) as u32 };
    let _ = TID.try_with(|c| c.set(tid));
    tid
}

impl MutexObject {
    fn new(owned: bool) -> MutexObject {
        MutexObject {
            state: Mutex::new(MutexState {
                owner: owned.then(|| std::thread::current().id()),
                owner_os: if owned { os_thread_id() } else { 0 },
                recursion: usize::from(owned),
                waiters: 0,
            }),
            changed: Condvar::new(),
            shared: std::sync::OnceLock::new(),
        }
    }
    /// Mutex partagé : essaie de le prendre. Some(abandonné) si pris.
    fn shared_try(w: &crate::dlls::inherit::SharedWord) -> Option<bool> {
        let me = os_thread_id();
        let owner = w.slot(0).load(Ordering::Acquire);
        if owner == me {
            w.slot(1).fetch_add(1, Ordering::AcqRel);
            return Some(false);
        }
        // Propriétaire disparu (thread ou processus terminé) : le mutex est
        // abandonné, le suivant le prend avec WAIT_ABANDONED.
        let abandoned = owner != 0 && !os_process_alive(owner as i32);
        if (owner == 0 || abandoned)
            && w.slot(0)
                .compare_exchange(owner, me, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        {
            w.slot(1).store(1, Ordering::Release);
            return Some(abandoned);
        }
        None
    }
    /// Rend le mutex partageable avec un autre processus (DuplicateHandle
    /// du mutex « vivant » du bac à sable de Chromium, #767) : son état
    /// passe dans une page partagée, comme celui d'un mutex nommé (#20).
    pub(crate) fn share(&self) -> Option<i32> {
        let _gate = sync_gate();
        let st = lock(&self.state);
        if self.shared.get().is_none() {
            let w = crate::dlls::inherit::SharedWord::create(false)?;
            let (owner, depth) = match st.owner {
                Some(_) => (st.owner_os, st.recursion as u32),
                None => (0, 0),
            };
            w.slot(0).store(owner, Ordering::Release);
            w.slot(1).store(depth, Ordering::Release);
            w.slot(2).store(SHARED_KIND_MUTEX, Ordering::Release);
            let _ = self.shared.set(w);
            // Les attentes locales en cours repartent sur la page partagée.
            self.changed.notify_all();
        }
        self.shared.get().map(|w| w.fd())
    }
    /// Mutex dont l'état vit dans une page partagée reçue d'un autre
    /// processus.
    pub(crate) fn adopt(word: crate::dlls::inherit::SharedWord) -> SyncHandle {
        let m = MutexObject::new(false);
        let _ = m.shared.set(word);
        SyncHandle::Mutex(Arc::new(m))
    }
    fn shared_ready(w: &crate::dlls::inherit::SharedWord) -> bool {
        let owner = w.slot(0).load(Ordering::Acquire);
        owner == 0 || owner == os_thread_id() || !os_process_alive(owner as i32)
    }
}

impl SemaphoreObject {
    fn new(initial: i32, maximum: i32) -> SemaphoreObject {
        SemaphoreObject {
            count: Mutex::new((initial, maximum)),
            changed: Condvar::new(),
            shared: std::sync::OnceLock::new(),
        }
    }
    /// Rend le sémaphore partageable avec un autre processus : compteur et
    /// maximum passent dans une page partagée.
    pub(crate) fn share(&self) -> Option<i32> {
        let _gate = sync_gate();
        let c = lock(&self.count);
        if self.shared.get().is_none() {
            let w = crate::dlls::inherit::SharedWord::create(false)?;
            w.slot(0).store(c.0.max(0) as u32, Ordering::Release);
            w.slot(1).store(c.1.max(0) as u32, Ordering::Release);
            w.slot(2).store(SHARED_KIND_SEMAPHORE, Ordering::Release);
            let _ = self.shared.set(w);
            self.changed.notify_all();
        }
        self.shared.get().map(|w| w.fd())
    }
    pub(crate) fn adopt(word: crate::dlls::inherit::SharedWord) -> SyncHandle {
        let max = word.slot(1).load(Ordering::Acquire) as i32;
        let sem = SemaphoreObject::new(0, max);
        let _ = sem.shared.set(word);
        SyncHandle::Semaphore(Arc::new(sem))
    }
    fn shared_try(w: &crate::dlls::inherit::SharedWord) -> bool {
        let c = w.slot(0);
        let mut v = c.load(Ordering::Acquire);
        while v > 0 {
            match c.compare_exchange(v, v - 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return true,
                Err(now) => v = now,
            }
        }
        false
    }
}
struct ThreadState {
    finished: bool,
    exit_code: u32,
    suspend_count: usize,
    /// Identifiant Win32 du thread (son tid Linux, celui que lit
    /// GetCurrentThreadId dans le thread) ; 0 tant que le thread n'a pas pris
    /// la main une première fois.
    win_tid: u32,
    /// Le thread a quitté son attente de démarrage : la suspension passe
    /// désormais par `slot` (signal), plus par `suspend_count`.
    running: bool,
}
pub(crate) struct ThreadObject {
    state: Mutex<ThreadState>,
    changed: Condvar,
    /// Identifiant Linux du thread (0 tant qu'il n'a pas démarré).
    pub(crate) os_tid: AtomicI32,
    /// Affinité ou priorité demandée avant le démarrage (thread suspendu).
    pub(crate) pending_cpus: Mutex<Option<Vec<usize>>>,
    pub(crate) priority: AtomicI32,
    /// Contexte de retour vers le pont de thread (setjmp maison) : ExitThread
    /// y saute pour terminer le thread proprement sans dérouler les trames
    /// Windows, qui n'ont pas d'informations de déroulement Linux.
    exit_jump: Mutex<Box<[u64; 8]>>,
    /// Suspension d'un thread démarré (SuspendThread, GetThreadContext…).
    pub(crate) slot: super::thread_ctl::SuspendSlot,
    /// Thread Rust correspondant (file d'APC de QueueUserAPC).
    pub(crate) rust_id: OnceLock<ThreadId>,
    /// Fil d'un autre processus ouvert par OpenThread (#2024) : PID Linux
    /// de ce processus, 0 pour un fil d'ici.
    pub(crate) foreign_pid: AtomicI32,
    /// Fil d'un autre processus : son starttime (champ 22 de
    /// /proc/<pid>/task/<tid>/stat) lu à l'ouverture, revérifié à chaque
    /// appel pour qu'un tid réattribué ne soit jamais visé (#3320).
    pub(crate) foreign_start: std::sync::atomic::AtomicU64,
}

impl ThreadObject {
    fn new(suspended: bool) -> Self {
        ThreadObject {
            state: Mutex::new(ThreadState {
                finished: false,
                exit_code: 259,
                suspend_count: usize::from(suspended),
                win_tid: 0,
                running: false,
            }),
            changed: Condvar::new(),
            os_tid: AtomicI32::new(0),
            pending_cpus: Mutex::new(None),
            priority: AtomicI32::new(0),
            exit_jump: Mutex::new(Box::new([0; 8])),
            slot: super::thread_ctl::SuspendSlot::new(),
            rust_id: OnceLock::new(),
            foreign_pid: AtomicI32::new(0),
            foreign_start: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

core::arch::global_asm!(
    ".globl winlux_thread_setjmp",
    ".p2align 4",
    "winlux_thread_setjmp:",
    // RCX = tampon de 8 mots : rbx, rbp, r12-r15, rsp après retour, rip.
    "mov [rcx], rbx",
    "mov [rcx+8], rbp",
    "mov [rcx+16], r12",
    "mov [rcx+24], r13",
    "mov [rcx+32], r14",
    "mov [rcx+40], r15",
    "lea rax, [rsp+8]",
    "mov [rcx+48], rax",
    "mov rax, [rsp]",
    "mov [rcx+56], rax",
    "xor eax, eax",
    "ret",
    ".globl winlux_thread_longjmp",
    ".p2align 4",
    "winlux_thread_longjmp:",
    // RCX = tampon, RDX = valeur rendue par le second retour de setjmp.
    "mov rbx, [rcx]",
    "mov rbp, [rcx+8]",
    "mov r12, [rcx+16]",
    "mov r13, [rcx+24]",
    "mov r14, [rcx+32]",
    "mov r15, [rcx+40]",
    "mov rsp, [rcx+48]",
    "mov rax, rdx",
    "jmp qword ptr [rcx+56]",
);
extern "win64" {
    fn winlux_thread_setjmp(buf: *mut u64) -> u64;
    fn winlux_thread_longjmp(buf: *mut u64, value: u64) -> !;
}

/// Cible Linux d'un handle de thread Win32.
pub(crate) enum ThreadTarget {
    Running(i32),
    NotStarted(Arc<ThreadObject>),
}

/// Identifiant Win32 du thread d'un handle (GetThreadId).
pub(crate) fn thread_id_of_handle(h: usize) -> Option<u32> {
    match lookup_sync(h)? {
        SyncHandle::Thread(t) => {
            let st = t
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Some(if st.win_tid != 0 {
                st.win_tid
            } else {
                t.os_tid.load(Ordering::Acquire) as u32
            })
        }
        _ => None,
    }
}

pub(crate) fn thread_target(h: usize) -> Option<ThreadTarget> {
    if h == get_current_thread() {
        return Some(ThreadTarget::Running(unsafe {
            libc::syscall(libc::SYS_gettid) as i32
        }));
    }
    match lookup_sync(h)? {
        // Fil d'un autre processus : ni suspension ni contexte d'ici (#2024).
        SyncHandle::Thread(t) if t.is_foreign() => None,
        SyncHandle::Thread(t) => match t.os_tid.load(Ordering::Acquire) {
            0 => Some(ThreadTarget::NotStarted(t)),
            tid => Some(ThreadTarget::Running(tid)),
        },
        _ => None,
    }
}

/// PID Linux d'un handle de processus (le processus courant ou un enfant).
/// Vrai pour le pseudo-handle du processus courant ou un vrai handle vers
/// lui (DuplicateHandle de GetCurrentProcess, OpenProcess sur son PID).
pub(crate) fn is_current_process_handle(h: usize) -> bool {
    h == get_current_process() || process_os_pid(h) == Some(std::process::id() as i32)
}

pub(crate) fn process_os_pid(h: usize) -> Option<i32> {
    if h == get_current_process() {
        return Some(std::process::id() as i32);
    }
    match lookup_sync(h)? {
        SyncHandle::Process(p) => {
            let s = lock(&p.state);
            s.child.as_ref().map(|c| c.id() as i32).or(s.foreign)
        }
        _ => None,
    }
}
/// PID d'un handle de processus, vivant ou terminé (GetProcessId). Chromium
/// reconnaît par ce PID le processus de service qui vient de finir : un 0
/// pour un enfant terminé désignait tous les enfants encore en lancement,
/// déclarés morts avant d'avoir un PID (ptyHost de VSCodium, #650).
pub(crate) fn process_id_of(h: usize) -> Option<i32> {
    if h == get_current_process() {
        return Some(std::process::id() as i32);
    }
    match lookup_sync(h)? {
        SyncHandle::Process(p) => Some(lock(&p.state).pid),
        _ => None,
    }
}
/// Appelle `f` avec le PID d'un enfant encore suspendu (CREATE_SUSPENDED),
/// son état verrouillé : personne ne l'attend ni ne le relance pendant
/// l'opération (`remote_vm`, #767).
pub(crate) fn with_suspended_child<R>(h: usize, f: impl FnOnce(i32) -> R) -> Option<R> {
    match lookup_sync(h)? {
        SyncHandle::Process(p) => {
            let s = lock(&p.state);
            match s.child.as_ref() {
                Some(c) if s.suspended => Some(f(c.id() as i32)),
                _ => None,
            }
        }
        _ => None,
    }
}
/// Protection Linux d'une protection Windows (PAGE_*).
pub(crate) fn linux_prot(p: u32) -> i32 {
    win_prot(p)
}
pub(crate) fn valid_page_prot(p: u32) -> bool {
    valid_win_prot(p)
}
struct ProcessState {
    /// PID du processus, gardé après sa fin : Windows rend toujours le PID
    /// d'un handle de processus terminé (GetProcessId), alors que `child` et
    /// `foreign` sont vidés quand il se termine (#650).
    pid: i32,
    child: Option<Child>,
    /// Processus ouvert par `OpenProcess` sans en être le parent (Gestionnaire
    /// des tâches, outils de diagnostic) : seul son PID Linux est connu.
    foreign: Option<i32>,
    exit_code: u32,
    suspended: bool,
}
pub(crate) struct ProcessObject {
    state: Mutex<ProcessState>,
    changed: Condvar,
}
#[derive(Clone)]
pub(crate) enum SyncHandle {
    Event(Arc<EventObject>),
    Mutex(Arc<MutexObject>),
    Thread(Arc<ThreadObject>),
    Process(Arc<ProcessObject>),
    CompletionPort(Arc<CompletionPort>),
    Semaphore(Arc<SemaphoreObject>),
}
static SYNCS: OnceLock<Mutex<HashMap<usize, SyncHandle>>> = OnceLock::new();
static SYNC_NAMES: OnceLock<Mutex<HashMap<String, (SyncHandle, usize)>>> = OnceLock::new();
static SYNC_GATE: OnceLock<Mutex<()>> = OnceLock::new();
static CRITICALS: OnceLock<Mutex<HashMap<usize, Arc<MutexObject>>>> = OnceLock::new();
const TLS_LIMIT: usize = crate::process::TLS_SLOTS + crate::process::TLS_EXPANSION_SLOTS;
static TLS_GENERATION: AtomicUsize = AtomicUsize::new(1);
static TLS_SLOTS: OnceLock<Mutex<Vec<usize>>> = OnceLock::new();
static CLOCK_START: OnceLock<std::time::Instant> = OnceLock::new();

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SystemInfo {
    pub processor_architecture: u16,
    pub reserved: u16,
    pub page_size: u32,
    pub minimum_application_address: *mut c_void,
    pub maximum_application_address: *mut c_void,
    pub active_processor_mask: usize,
    pub number_of_processors: u32,
    pub processor_type: u32,
    pub allocation_granularity: u32,
    pub processor_level: u16,
    pub processor_revision: u16,
}

/// Layout-compatible with Win32 `SYSTEMTIME`.  Keeping this API in kernel32
/// lets guest applications present the host's local clock without scraping a
/// Linux-specific source themselves.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SystemTime {
    pub year: u16,
    pub month: u16,
    pub day_of_week: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemoryBasicInformation {
    pub base_address: *mut c_void,
    pub allocation_base: *mut c_void,
    pub allocation_protect: u32,
    pub partition_id: u16,
    pub region_size: usize,
    pub state: u32,
    pub protect: u32,
    pub kind: u32,
}

#[repr(C)]
pub struct StartupInfoA {
    pub cb: u32,
    pub reserved: *mut u8,
    pub desktop: *mut u8,
    pub title: *mut u8,
    pub x: u32,
    pub y: u32,
    pub x_size: u32,
    pub y_size: u32,
    pub x_chars: u32,
    pub y_chars: u32,
    pub fill_attribute: u32,
    pub flags: u32,
    pub show_window: u16,
    pub reserved2_size: u16,
    pub reserved2: *mut u8,
    pub std_input: usize,
    pub std_output: usize,
    pub std_error: usize,
}
#[repr(C)]
pub struct ProcessInformation {
    pub process: usize,
    pub thread: usize,
    pub process_id: u32,
    pub thread_id: u32,
}

#[repr(C)]
pub struct Overlapped {
    pub internal: usize,
    pub internal_high: usize,
    pub offset: u32,
    pub offset_high: u32,
    pub event: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OverlappedEntry {
    pub completion_key: usize,
    pub overlapped: *mut c_void,
    pub internal: usize,
    pub bytes_transferred: u32,
    pub reserved: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FileTime {
    pub low: u32,
    pub high: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Win32FileAttributeData {
    pub attributes: u32,
    pub creation_time: FileTime,
    pub access_time: FileTime,
    pub write_time: FileTime,
    pub size_high: u32,
    pub size_low: u32,
}

#[repr(C)]
struct CriticalSection {
    debug_info: *mut c_void,
    lock_count: i32,
    recursion_count: i32,
    owning_thread: usize,
    lock_semaphore: usize,
    spin_count: usize,
}

pub fn process_heap() -> usize {
    PROCESS_HEAP.load(Ordering::Relaxed)
}

pub fn init() {
    PROCESS_HEAP
        .compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed)
        .ok();
    let _ = ALLOCS.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    let _ = HEAP_ALLOCS.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = HANDLES.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = SYNCS.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = SYNC_NAMES.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = CRITICALS.get_or_init(|| Mutex::new(HashMap::new()));
    let _ = TLS_SLOTS.get_or_init(|| Mutex::new(vec![0; TLS_LIMIT]));
    let _ = CLOCK_START.get_or_init(std::time::Instant::now);
}

/// Valeurs des handles d'entrée, de sortie et d'erreur standard rendues
/// par GetStdHandle. Comme sous Windows, ce sont de vrais handles (petits
/// multiples de 4) et non les constantes STD_*_HANDLE : certains runtimes
/// (Bun, donc Claude Code) rangent un handle sur 63 bits et perdaient le bit
/// de signe des anciennes valeurs -10/-11/-12. Elles restent au-dessus des
/// descripteurs de sockets et sous les handles de fichiers (0x10000).
pub(crate) const STD_INPUT_REAL: usize = 0xFFF0;
pub(crate) const STD_OUTPUT_REAL: usize = 0xFFF4;
pub(crate) const STD_ERROR_REAL: usize = 0xFFF8;
static STD_OVERRIDE: [AtomicUsize; 3] = [
    AtomicUsize::new(0),
    AtomicUsize::new(0),
    AtomicUsize::new(0),
];

/// Ramène toutes les formes d'un handle standard (réel, constante STD_*,
/// constante tronquée à 63 bits) à la constante STD_* historique, que le
/// reste de kernel32 reconnaît.
pub(crate) fn canon_std(h: usize) -> usize {
    match h {
        STD_INPUT_REAL | 0x7FFF_FFFF_FFFF_FFF6 => (-10isize) as usize,
        STD_OUTPUT_REAL | 0x7FFF_FFFF_FFFF_FFF5 => (-11isize) as usize,
        STD_ERROR_REAL | 0x7FFF_FFFF_FFFF_FFF4 => (-12isize) as usize,
        // Tampon d'écran de CreateConsoleScreenBuffer : le même terminal.
        _ if crate::dlls::kernel32_releve::is_screen_buffer(h) => (-11isize) as usize,
        _ => h,
    }
}

pub extern "win64" fn get_std_handle(which: u32) -> usize {
    let slot = match which as i32 {
        -10 => 0,
        -11 => 1,
        -12 => 2,
        _ => {
            crate::process::set_last_error(6);
            return usize::MAX;
        }
    };
    match STD_OVERRIDE[slot].load(Ordering::Relaxed) {
        0 => [STD_INPUT_REAL, STD_OUTPUT_REAL, STD_ERROR_REAL][slot],
        h => h,
    }
}

/// `SetStdHandle` : redirige l'entrée, la sortie ou l'erreur standard vers
/// un autre handle (fichier, tube) pour les GetStdHandle suivants.
pub extern "win64" fn set_std_handle(which: u32, h: usize) -> i32 {
    let slot = match which as i32 {
        -10 => 0,
        -11 => 1,
        -12 => 2,
        _ => {
            crate::process::set_last_error(87);
            return 0;
        }
    };
    let real = [STD_INPUT_REAL, STD_OUTPUT_REAL, STD_ERROR_REAL][slot];
    let value = if canon_std(h) == canon_std(real) {
        0
    } else {
        h
    };
    STD_OVERRIDE[slot].store(value, Ordering::Relaxed);
    1
}

/// Comme sous Windows, un handle est un multiple de 4 : le bit 0 de
/// `OVERLAPPED.hEvent` dit « pas de paquet au port de complétion ». Avec un
/// numéro impair, la fin d'une E/S signalait le handle voisin et l'événement
/// attendu ne l'était jamais (#1360).
///
/// Avec `WINLUX_DIAG_HANDLES=1`, l'appelant est noté (#3004).
#[track_caller]
fn next_handle() -> usize {
    let h = NEXT_HANDLE.fetch_add(4, Ordering::Relaxed);
    crate::dlls::handle_origin::record(h);
    h
}
/// Numéro de handle neuf pour les objets tenus hors de kernel32 (mappings).
#[track_caller]
pub(crate) fn new_handle_number() -> usize {
    next_handle()
}
/// Handle hérité (voir `inherit`) : même valeur que chez le parent.
pub(crate) fn insert_file_at(h: usize, file: File, overlapped: bool) {
    lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(h, FileHandle::File(Arc::new(Mutex::new(file))));
    if overlapped {
        mark_overlapped_handle(h);
    }
}
pub(crate) fn insert_sync_at(h: usize, obj: SyncHandle) {
    lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new()))).insert(h, obj);
}
/// Les prochains handles seront au-dessus de `h` (handles hérités).
pub(crate) fn reserve_handles_up_to(h: usize) {
    NEXT_HANDLE.fetch_max((h + 4) & !3, Ordering::Relaxed);
}
/// Événement transmissible à un enfant : (descripteur de sa page partagée,
/// réinitialisation manuelle).
pub(crate) fn share_event(h: usize) -> Option<(i32, bool)> {
    match lookup_sync(h)? {
        SyncHandle::Event(e) => Some((e.share()?, e.manual_reset)),
        _ => None,
    }
}
/// Gestionnaire de plantage de crashpad lancé par ce processus ou désigné
/// par notre parent (variable `WINLUX_CRASH_HANDLER_PID`).
static CRASH_HANDLER: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub(crate) const CRASH_HANDLER_ENV: &str = "WINLUX_CRASH_HANDLER_PID";
fn crash_handler_pid() -> Option<i32> {
    Some(CRASH_HANDLER.load(Ordering::Relaxed)).filter(|&p| p > 1)
}
/// Au démarrage : les enfants de Chromium (GPU, réseau, rendu) ne sont pas
/// des descendants du gestionnaire de crashpad, que Linux (Yama) empêche
/// alors de lire leur mémoire ; sous Windows, il l'ouvre comme tout
/// processus du même compte (#767). L'enfant le désigne donc lui-même.
pub(crate) fn adopt_crash_handler() {
    let Some(pid) = std::env::var(CRASH_HANDLER_ENV)
        .ok()
        .and_then(|p| p.parse::<i32>().ok())
        .filter(|&p| p > 1 && p != std::process::id() as i32)
    else {
        return;
    };
    CRASH_HANDLER.store(pid, Ordering::Relaxed);
    unsafe { libc::prctl(libc::PR_SET_PTRACER, pid as libc::c_ulong, 0, 0, 0) };
}
/// Mutex ou sémaphore transmissible à un autre processus : (descripteur
/// de sa page partagée, vrai pour un sémaphore).
pub(crate) fn share_sync(h: usize) -> Option<(i32, bool)> {
    match lookup_sync(h)? {
        SyncHandle::Mutex(m) => Some((m.share()?, false)),
        SyncHandle::Semaphore(s) => Some((s.share()?, true)),
        _ => None,
    }
}
/// PID d'un handle de processus réel (pas le pseudo-handle courant).
pub(crate) fn inheritable_process_pid(h: usize) -> Option<i32> {
    match lookup_sync(h)? {
        SyncHandle::Process(_) => process_os_pid(h),
        _ => None,
    }
}
/// Processus connu par son seul PID (OpenProcess, handle hérité).
pub(crate) fn foreign_process(pid: i32) -> SyncHandle {
    SyncHandle::Process(Arc::new(ProcessObject {
        state: Mutex::new(ProcessState {
            pid,
            child: None,
            foreign: Some(pid),
            exit_code: 259,
            suspended: false,
        }),
        changed: Condvar::new(),
    }))
}
#[track_caller]
pub(crate) fn insert_file(file: File) -> usize {
    let h = next_handle();
    lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(h, FileHandle::File(Arc::new(Mutex::new(file))));
    h
}
pub(crate) fn duplicate_handle_impl(handle: usize) -> Option<usize> {
    use std::os::unix::io::AsRawFd;
    let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
    let fh = handles.get(&handle)?;
    let FileHandle::File(arc) = fh;
    let fd = {
        let f = lock(arc);
        f.as_raw_fd()
    };
    let new_fd = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if new_fd < 0 {
        return None;
    }
    drop(handles);
    let new_file = unsafe { std::os::unix::io::FromRawFd::from_raw_fd(new_fd) };
    let new_h = next_handle();
    lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(new_h, FileHandle::File(Arc::new(Mutex::new(new_file))));
    if is_overlapped_handle(handle) {
        lock(overlapped_handles()).insert(new_h);
    }
    if is_nowait_pipe(handle) {
        set_pipe_nowait(new_h, true);
    }
    Some(new_h)
}
fn post_iocp(port: &CompletionPort, packet: CompletionPacket) {
    lock(&port.state).queue.push_back(packet);
    port.changed.notify_all();
    wake_multi_waiters(port);
}
fn iocp_is_signaled(port: &CompletionPort) -> bool {
    !lock(&port.state).queue.is_empty()
}
fn wait_iocp(port: &CompletionPort, timeout: u32) -> u32 {
    let start = std::time::Instant::now();
    let mut state = lock(&port.state);
    loop {
        if !state.queue.is_empty() {
            return 0;
        }
        if timeout == 0 {
            return 258;
        }
        let left = if timeout == u32::MAX {
            u32::MAX
        } else {
            let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            if elapsed >= timeout {
                return 258;
            }
            timeout - elapsed
        };
        let (next, timed) = wait_condvar(&port.changed, state, left);
        state = next;
        if timed && state.queue.is_empty() {
            return 258;
        }
    }
}
pub(crate) fn release_iocp_slots_for_current_thread() {
    let tid = std::thread::current().id();
    let mut ports: Vec<Arc<CompletionPort>> = Vec::new();
    let mut seen = HashSet::new();
    for obj in lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new()))).values() {
        if let SyncHandle::CompletionPort(p) = obj {
            let key = Arc::as_ptr(p) as usize;
            if seen.insert(key) {
                ports.push(p.clone());
            }
        }
    }
    for (p, _) in lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new()))).values() {
        let key = Arc::as_ptr(p) as usize;
        if seen.insert(key) {
            ports.push(p.clone());
        }
    }
    for p in ports {
        let mut state = lock(&p.state);
        if state.active.remove(&tid).is_some() {
            p.changed.notify_all();
        }
    }
}
pub(crate) fn io_error_code(e: &std::io::Error) -> u32 {
    match e.raw_os_error() {
        Some(libc::ENAMETOOLONG) => return 206, // ERROR_FILENAME_EXCED_RANGE
        Some(libc::ELOOP) => return 1921,       // ERROR_CANT_RESOLVE_FILENAME
        Some(libc::EROFS) => return 19,         // ERROR_WRITE_PROTECT
        Some(libc::ENOSPC) | Some(libc::EDQUOT) => return 112, // ERROR_DISK_FULL
        Some(libc::EXDEV) => return 17,         // ERROR_NOT_SAME_DEVICE
        Some(libc::ENOTEMPTY) => return 145,    // ERROR_DIR_NOT_EMPTY
        Some(libc::EISDIR) | Some(libc::EPERM) => return 5, // ERROR_ACCESS_DENIED
        Some(libc::EBUSY) | Some(libc::ETXTBSY) => return 32, // ERROR_SHARING_VIOLATION
        Some(libc::EFAULT) => return 998,       // ERROR_NOACCESS : tampon invalide (#18)
        // Tube dont l'autre bout est fermé : ERROR_NO_DATA (232) en écriture,
        // ERROR_BROKEN_PIPE (109) en lecture, comme le chemin asynchrone.
        // libuv (Node, Electron) et CPython y lisent une fermeture normale ;
        // le 31 générique devenait une panne d'entrée-sortie (#2111).
        Some(libc::EPIPE) => return 232,
        Some(libc::ECONNRESET) => return 109,
        Some(libc::EMFILE) | Some(libc::ENFILE) => return 4, // ERROR_TOO_MANY_OPEN_FILES
        Some(libc::ENOMEM) => return 8,                      // ERROR_NOT_ENOUGH_MEMORY
        Some(libc::EBADF) => return 6,                       // ERROR_INVALID_HANDLE
        Some(libc::EIO) => return 1117,                      // ERROR_IO_DEVICE
        Some(libc::EFBIG) => return 223,                     // ERROR_FILE_TOO_LARGE
        Some(libc::EOPNOTSUPP) | Some(libc::ENOSYS) => return 50, // ERROR_NOT_SUPPORTED
        _ => {}
    }
    match e.kind() {
        std::io::ErrorKind::NotFound => 2,
        std::io::ErrorKind::PermissionDenied => 5,
        std::io::ErrorKind::AlreadyExists => 183,
        std::io::ErrorKind::InvalidInput => 87,
        std::io::ErrorKind::NotADirectory => 267,
        _ => 31,
    }
}
/// Code d'erreur d'une opération sur le chemin `p` : quand un dossier du
/// chemin manque, ou qu'un de ses composants est un fichier, Windows rend
/// ERROR_PATH_NOT_FOUND (3), pas ERROR_FILE_NOT_FOUND (2) ni ERROR_DIRECTORY
/// (267) ; Linux rend ENOENT ou ENOTDIR sans distinguer le parent. La
/// documentation de CreateDirectory le dit explicitement, et les programmes
/// qui créent une arborescence s'en servent pour créer d'abord le parent
/// (#2112, comme CreateFile depuis #1674).
pub(crate) fn path_error_code(e: &std::io::Error, p: &std::path::Path) -> u32 {
    let ambigu = matches!(
        e.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    );
    if ambigu
        && p.parent()
            .is_some_and(|d| !d.as_os_str().is_empty() && !d.is_dir())
    {
        3
    } else {
        io_error_code(e)
    }
}
/// Même chose pour une opération à deux chemins (MoveFile, CopyFile).
pub(crate) fn two_paths_error_code(
    e: &std::io::Error,
    a: &std::path::Path,
    b: &std::path::Path,
) -> u32 {
    match path_error_code(e, a) {
        3 => 3,
        _ => path_error_code(e, b),
    }
}
unsafe fn bytes<'a>(p: *const u8, len: usize) -> Option<&'a [u8]> {
    if len != 0 && p.is_null() {
        None
    } else if len == 0 {
        Some(&[])
    } else {
        Some(std::slice::from_raw_parts(p, len))
    }
}
unsafe fn bytes_mut<'a>(p: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if len != 0 && p.is_null() {
        None
    } else if len == 0 {
        Some(std::slice::from_raw_parts_mut(
            std::ptr::NonNull::<u8>::dangling().as_ptr(),
            0,
        ))
    } else {
        Some(std::slice::from_raw_parts_mut(p, len))
    }
}
use super::lock;
fn sync_gate() -> std::sync::MutexGuard<'static, ()> {
    lock(SYNC_GATE.get_or_init(|| Mutex::new(())))
}

/// ReadFile/WriteFile avec un OVERLAPPED sur un handle ouvert sans
/// FILE_FLAG_OVERLAPPED : l'opération est synchrone, à la position donnée
/// par l'OVERLAPPED (Windows ignore alors le pointeur de fichier courant).
unsafe fn sync_io_at_overlapped(
    h: usize,
    buffer: usize,
    len: u32,
    done: *mut u32,
    overlapped: usize,
    is_write: bool,
) -> i32 {
    if ov_misaligned(overlapped) {
        crate::process::set_last_error(87);
        return 0;
    }
    if len != 0 && buffer == 0 {
        crate::process::set_last_error(998); // ERROR_NOACCESS, comme Windows (#18)
        return 0;
    }
    let file = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let offset = ov_offset(overlapped);
    let mut f = lock(&file);
    // Un tube n'a pas de position : on lit ou écrit simplement dans l'ordre.
    let seekable = f.stream_position().is_ok();
    if seekable {
        if let Err(e) = f.seek(SeekFrom::Start(offset)) {
            ov_set(overlapped, 0xC000_000D, 0); // STATUS_INVALID_PARAMETER
            crate::process::set_last_error(io_error_code(&e));
            return 0;
        }
    }
    let result = if is_write {
        f.write(std::slice::from_raw_parts(
            buffer as *const u8,
            len as usize,
        ))
    } else {
        f.read(std::slice::from_raw_parts_mut(
            buffer as *mut u8,
            len as usize,
        ))
    };
    drop(f);
    match result {
        Ok(n) => {
            ov_set(overlapped, 0, n);
            if !done.is_null() {
                *done = n as u32;
            }
            let event = ov_event(overlapped);
            if event != 0 {
                set_event(event);
            }
            1
        }
        Err(e) => {
            let code = io_error_code(&e);
            ov_set(overlapped, 0xC000_0001, 0); // STATUS_UNSUCCESSFUL
            let event = ov_event(overlapped);
            if event != 0 {
                set_event(event);
            }
            crate::process::set_last_error(code);
            0
        }
    }
}

/// NTSTATUS rangé dans OVERLAPPED.Internal pour une erreur Win32 :
/// libuv le relit avec RtlNtStatusToDosError (fin de tube = EOF, etc.).
pub(crate) fn ntstatus_of_win32(error: u32) -> u32 {
    match error {
        0 => 0,
        5 => 0xC000_0022,     // ACCESS_DENIED
        6 => 0xC000_0008,     // INVALID_HANDLE
        38 => 0xC000_0011,    // HANDLE_EOF → END_OF_FILE
        87 => 0xC000_000D,    // INVALID_PARAMETER
        109 => 0xC000_014B,   // BROKEN_PIPE → PIPE_BROKEN
        112 => 0xC000_007F,   // DISK_FULL
        232 => 0xC000_00B1,   // NO_DATA → PIPE_CLOSING
        995 => 0xC000_0120,   // OPERATION_ABORTED → CANCELLED
        1236 => 0xC000_0241,  // CONNECTION_ABORTED
        10054 => 0xC000_020D, // WSAECONNRESET → CONNECTION_RESET
        10060 => 0xC000_00B5, // WSAETIMEDOUT → IO_TIMEOUT
        10061 => 0xC000_0236, // WSAECONNREFUSED → CONNECTION_REFUSED
        10051 => 0xC000_023C, // WSAENETUNREACH → NETWORK_UNREACHABLE
        10065 => 0xC000_023D, // WSAEHOSTUNREACH → HOST_UNREACHABLE
        10053 => 0xC000_0241, // WSAECONNABORTED → CONNECTION_ABORTED
        _ => 0xC000_0001,
    }
}

/// Erreur Win32 d'un NTSTATUS produit par [`ntstatus_of_win32`].
fn win32_of_ntstatus(status: u32) -> u32 {
    crate::dlls::ntdll::rtl_nt_status_to_dos_error(status as i32)
}

/// Lecture immédiate d'un tube ou d'une socket : Some(Ok(n)) si des
/// données étaient prêtes, Some(Err(109)) si l'autre bout est fermé,
/// None s'il faut attendre.
fn try_stream_read_now(fd: i32, buffer: usize, len: u32) -> Option<Result<u32, u32>> {
    let mut p = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    if unsafe { libc::poll(&mut p, 1, 0) } <= 0 {
        return None;
    }
    let n = unsafe {
        libc::recv(
            fd,
            buffer as *mut libc::c_void,
            len as usize,
            libc::MSG_DONTWAIT,
        )
    };
    let n = if n < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOTSOCK) {
        let mut avail: libc::c_int = 0;
        unsafe { libc::ioctl(fd, libc::FIONREAD, &mut avail) };
        if avail <= 0 {
            if p.revents & (libc::POLLHUP | libc::POLLERR) != 0 {
                return Some(Err(109));
            }
            return None;
        }
        unsafe {
            libc::read(
                fd,
                buffer as *mut libc::c_void,
                (len as usize).min(avail as usize),
            )
        }
    } else {
        n
    };
    if n < 0 {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::EAGAIN) | Some(libc::EINTR) => None,
            Some(libc::ECONNRESET) => Some(Err(109)),
            _ => Some(Err(109)),
        };
    }
    if n == 0 {
        return Some(Err(109));
    }
    Some(Ok(n as u32))
}

/// E/S d'un tube ou d'une socket pour une opération asynchrone.
fn stream_io(
    fd: i32,
    buffer: usize,
    len: u32,
    write: Option<&[u8]>,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<u32, u32> {
    if let Some(data) = write {
        let mut done = 0usize;
        while done < data.len() {
            if cancelled.load(Ordering::Acquire) {
                return Err(995);
            }
            let n = unsafe {
                libc::send(
                    fd,
                    data[done..].as_ptr() as *const libc::c_void,
                    data.len() - done,
                    libc::MSG_NOSIGNAL,
                )
            };
            let n = if n < 0
                && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOTSOCK)
            {
                unsafe {
                    libc::write(
                        fd,
                        data[done..].as_ptr() as *const libc::c_void,
                        data.len() - done,
                    )
                }
            } else {
                n
            };
            if n < 0 {
                let e = std::io::Error::last_os_error();
                match e.raw_os_error() {
                    Some(libc::EINTR) => continue,
                    Some(libc::EAGAIN) => {
                        let mut p = libc::pollfd {
                            fd,
                            events: libc::POLLOUT,
                            revents: 0,
                        };
                        unsafe { libc::poll(&mut p, 1, 100) };
                        continue;
                    }
                    Some(libc::EPIPE) | Some(libc::ECONNRESET) => return Err(232),
                    _ => return Err(io_error_code(&e)),
                }
            }
            done += n as usize;
        }
        return Ok(done as u32);
    }
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(995);
        }
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let r = unsafe { libc::poll(&mut p, 1, 100) };
        if r == 0 || (r < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR))
        {
            continue;
        }
        let mut avail: libc::c_int = 0;
        unsafe { libc::ioctl(fd, libc::FIONREAD, &mut avail) };
        if len == 0 {
            if avail == 0 && p.revents & (libc::POLLHUP | libc::POLLERR) != 0 {
                return Err(109);
            }
            return Ok(0);
        }
        let n = unsafe { libc::read(fd, buffer as *mut libc::c_void, len as usize) };
        if n < 0 {
            let e = std::io::Error::last_os_error();
            match e.raw_os_error() {
                Some(libc::EINTR) | Some(libc::EAGAIN) => continue,
                Some(libc::ECONNRESET) => return Err(109),
                _ => return Err(io_error_code(&e)),
            }
        }
        if n == 0 {
            return Err(109); // l'autre bout est fermé : ERROR_BROKEN_PIPE
        }
        return Ok(n as u32);
    }
}

/// Termine une opération asynchrone sans fil d'E/S (ConnectNamedPipe) :
/// OVERLAPPED, événement et port de complétion associé au handle.
/// Opération réussie tout de suite sur un handle en
/// FILE_SKIP_COMPLETION_PORT_ON_SUCCESS : OVERLAPPED rempli, événement
/// signalé si `signal`, aucun paquet au port de complétion.
/// Écrit Internal et InternalHigh d'un OVERLAPPED, en disposition x86
/// (champs de 4 octets) pour un programme 32 bits (#1408).
///
/// # Safety
/// `ov` désigne un OVERLAPPED valable.
pub(crate) unsafe fn ov_set(ov: usize, internal: usize, high: usize) {
    if crate::wow32::pointer_size() == 4 {
        std::ptr::write_volatile(ov as *mut u32, internal as u32);
        std::ptr::write_volatile((ov + 4) as *mut u32, high as u32);
    } else {
        let p = ov as *mut Overlapped;
        std::ptr::write_volatile(&mut (*p).internal, internal);
        std::ptr::write_volatile(&mut (*p).internal_high, high);
    }
}

/// hEvent d'un OVERLAPPED (décalage 16 en x86, 24 en x64).
///
/// # Safety
/// `ov` désigne un OVERLAPPED valable.
pub(crate) unsafe fn ov_event(ov: usize) -> usize {
    if crate::wow32::pointer_size() == 4 {
        std::ptr::read_unaligned((ov + 16) as *const u32) as usize
    } else {
        (*(ov as *const Overlapped)).event
    }
}

/// Internal et InternalHigh d'un OVERLAPPED, à la disposition de l'appelant
/// (champs de 4 octets pour un programme 32 bits).
///
/// # Safety
/// `ov` désigne un OVERLAPPED valable.
pub(crate) unsafe fn ov_get(ov: usize) -> (usize, usize) {
    if crate::wow32::pointer_size() == 4 {
        (
            std::ptr::read_volatile(ov as *const u32) as usize,
            std::ptr::read_volatile((ov + 4) as *const u32) as usize,
        )
    } else {
        let p = ov as *const Overlapped;
        (
            std::ptr::read_volatile(&(*p).internal),
            std::ptr::read_volatile(&(*p).internal_high),
        )
    }
}

/// Offset et OffsetHigh d'un OVERLAPPED : décalage 8 en x86, 16 en x64
/// (minwinbase.h, ULONG_PTR Internal et InternalHigh en tête), #2537.
///
/// # Safety
/// `ov` désigne un OVERLAPPED valable.
pub(crate) unsafe fn ov_offset(ov: usize) -> u64 {
    let at = if crate::wow32::pointer_size() == 4 {
        8
    } else {
        16
    };
    let low = std::ptr::read_unaligned((ov + at) as *const u32) as u64;
    let high = std::ptr::read_unaligned((ov + at + 4) as *const u32) as u64;
    high << 32 | low
}

/// Alignement exigé d'un OVERLAPPED : celui d'un pointeur de l'appelant.
fn ov_misaligned(ov: usize) -> bool {
    !ov.is_multiple_of(crate::wow32::pointer_size())
}

pub(crate) fn complete_overlapped_inline(overlapped: usize, bytes: u32, signal: bool) {
    unsafe {
        ov_set(overlapped, 0, bytes as usize);
        let raw = ov_event(overlapped);
        if signal && raw & !1 != 0 {
            let _ = set_event(raw & !1);
        }
    }
}

/// Opération asynchrone hors ReadFile/WriteFile (ConnectNamedPipe, #2219)
/// inscrite comme les autres : GetOverlappedResult la connaît et peut
/// l'attendre quand `bWait` vaut TRUE.
pub(crate) struct PendingIo {
    h: usize,
    overlapped: usize,
    op: Arc<IoOperation>,
    /// Port lié à `h` au début de l'opération : son paquet y arrive même si
    /// le handle est fermé entre-temps, comme sous Windows.
    completion: Option<(Arc<CompletionPort>, usize)>,
}

/// Début d'une E/S asynchrone sur `h` : `Internal` = STATUS_PENDING et
/// hEvent remis à non signalé (« the function that started the operation
/// resets the hEvent member », page GetOverlappedResult). `None` si une
/// opération est déjà en cours sur ce même OVERLAPPED (ERROR_IO_PENDING posé).
///
/// # Safety
/// `overlapped` désigne un OVERLAPPED valable.
pub(crate) unsafe fn begin_overlapped(h: usize, overlapped: usize) -> Option<PendingIo> {
    let op = Arc::new(IoOperation {
        file_handle: h,
        issuing_thread: std::thread::current().id(),
        state: Mutex::new(IoResult {
            done: false,
            signalled: false,
            bytes: 0,
            error: 0,
        }),
        changed: Condvar::new(),
        cancelled: std::sync::atomic::AtomicBool::new(false),
    });
    {
        let mut ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
        if ops.get(&overlapped).is_some_and(|o| !lock(&o.state).done) {
            crate::process::set_last_error(997);
            return None;
        }
        ops.insert(overlapped, op.clone());
    }
    ov_set(overlapped, 0x103, 0);
    let event = ov_event(overlapped) & !1;
    if event != 0 {
        let _ = reset_event(event);
    }
    let completion = lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&h)
        .cloned();
    Some(PendingIo {
        h,
        overlapped,
        op,
        completion,
    })
}

impl PendingIo {
    /// L'opération est-elle annulée (CancelIo/CancelIoEx) ?
    pub(crate) fn cancelled(&self) -> bool {
        self.op.cancelled.load(Ordering::Acquire)
    }
    /// Fin de l'opération : résultat noté pour GetOverlappedResult, puis
    /// `Internal`, événement et port de complétion comme `complete_overlapped`.
    pub(crate) fn finish(self, bytes: u32, error: u32) {
        // Internal et InternalHigh d'abord : dès que `done` est vu,
        // GetOverlappedResult rend la main et l'appelant peut relire
        // l'OVERLAPPED (#2629).
        unsafe {
            ov_set(
                self.overlapped,
                ntstatus_of_win32(error) as usize,
                bytes as usize,
            );
        }
        self.op.note_result(bytes, error);
        signal_overlapped_to(
            self.h,
            self.overlapped,
            bytes,
            error,
            Some(&self.op),
            self.completion,
        );
    }
    /// Le fil n'a pas pu partir : l'opération est oubliée.
    pub(crate) fn abandon(self) {
        let mut ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
        if ops
            .get(&self.overlapped)
            .is_some_and(|o| Arc::ptr_eq(o, &self.op))
        {
            ops.remove(&self.overlapped);
        }
    }
}

pub(crate) fn complete_overlapped(h: usize, overlapped: usize, bytes: u32, error: u32) {
    unsafe {
        ov_set(
            overlapped,
            ntstatus_of_win32(error) as usize,
            bytes as usize,
        );
    }
    signal_overlapped(h, overlapped, bytes, error, None);
}

/// Fin d'opération après écriture de `Internal` : événement, puis paquet au
/// port de complétion lié à `h` (sauf bit 0 de hEvent posé). `op` est
/// marquée signalée entre les deux.
fn signal_overlapped(
    h: usize,
    overlapped: usize,
    bytes: u32,
    error: u32,
    op: Option<&IoOperation>,
) {
    signal_overlapped_to(h, overlapped, bytes, error, op, None)
}

/// Comme `signal_overlapped`, le port pouvant être celui relevé au début de
/// l'opération (`completion`) plutôt que celui lié à `h` maintenant.
fn signal_overlapped_to(
    h: usize,
    overlapped: usize,
    bytes: u32,
    error: u32,
    op: Option<&IoOperation>,
    completion: Option<(Arc<CompletionPort>, usize)>,
) {
    unsafe {
        let raw = ov_event(overlapped);
        if raw & !1 != 0 {
            // Sans dernière erreur : souvent appelé d'un fil d'aide, qui n'a
            // pas de TEB à lui, et l'événement peut déjà être fermé (#611).
            signal_event(raw & !1);
        }
        if let Some(op) = op {
            op.mark_signalled();
        }
        if raw & 1 != 0 {
            return;
        }
    }
    let completion = completion.or_else(|| {
        lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())))
            .get(&h)
            .cloned()
    });
    if let Some((port, key)) = completion {
        post_iocp(
            &port,
            CompletionPacket {
                bytes,
                key,
                overlapped,
                error,
            },
        );
    }
}

/// Marque annulées les E/S avec OVERLAPPED encore en cours sur `h`.
fn cancel_pending_io_of(h: usize) {
    let ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
    for op in ops.values() {
        if op.file_handle == h && !lock(&op.state).done {
            op.cancelled.store(true, Ordering::Release);
        }
    }
}

/// Paquet au port lié à `h`, sans toucher à `overlapped` : la valeur est
/// celle que l'appelant a confiée (ApcContext d'un IOCTL AFD, #1766).
pub(crate) fn post_completion(h: usize, overlapped: usize, bytes: u32, error: u32) -> bool {
    let completion = lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&h)
        .cloned();
    let Some((port, key)) = completion else {
        return false;
    };
    post_iocp(
        &port,
        CompletionPacket {
            bytes,
            key,
            overlapped,
            error,
        },
    );
    true
}

fn start_overlapped_io(
    h: usize,
    buffer: usize,
    len: u32,
    overlapped: usize,
    is_write: bool,
    done_out: *mut u32,
) -> i32 {
    start_overlapped_io_ex(h, buffer, len, overlapped, is_write, done_out, 0)
}

/// E/S asynchrone ; `routine` non nulle : routine d'achèvement de
/// ReadFileEx/WriteFileEx, mise en file en APC du fil appelant, qui la
/// reçoit à sa prochaine attente alertable. hEvent appartient alors au
/// programme (Qt y range son lecteur de tube) : il n'est ni remis à zéro
/// ni signalé, et rien ne part au port de complétion.
fn start_overlapped_io_ex(
    h: usize,
    buffer: usize,
    len: u32,
    overlapped: usize,
    is_write: bool,
    done_out: *mut u32,
    routine: usize,
) -> i32 {
    const ERROR_IO_PENDING: u32 = 997;
    let issuer = std::thread::current().id();
    const STATUS_PENDING: usize = 0x103;
    if overlapped == 0 || ov_misaligned(overlapped) || (len != 0 && buffer == 0) {
        crate::process::set_last_error(87);
        return 0;
    }
    let file = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let offset = unsafe { ov_offset(overlapped) };
    // hEvent avec le bit 0 levé : signaler l'événement mais ne rien poster
    // au port de complétion (libuv s'en sert pour ses lectures d'essai).
    let raw_event = if routine != 0 {
        1
    } else {
        unsafe { ov_event(overlapped) }
    };
    let event = raw_event & !1;
    // ReadFile et WriteFile remettent l'événement de l'OVERLAPPED à non
    // signalé au début de l'E/S (documentation Learn, « Synchronization and
    // File Position ») : resté signalé d'une E/S précédente, il réveillait
    // l'attente avant la fin de celle-ci (#2055).
    if event != 0 {
        let _ = reset_event(event);
    }
    let completion = if raw_event & 1 != 0 {
        None
    } else {
        lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())))
            .get(&h)
            .cloned()
    };
    // Tube ou socket avec des données déjà là (ou fermé) : la lecture se
    // termine tout de suite, comme sous Windows. libuv lit ainsi la sortie
    // des processus enfants : ReadFile puis CancelIoEx si c'est en attente.
    if !is_write && len != 0 {
        use std::os::unix::io::AsRawFd;
        let fd = lock(&file).as_raw_fd();
        if file_type_of_fd(fd) == 3 {
            match try_stream_read_now(fd, buffer, len) {
                Some(Ok(n)) => {
                    let op = Arc::new(IoOperation {
                        file_handle: h,
                        issuing_thread: std::thread::current().id(),
                        state: Mutex::new(IoResult {
                            done: true,
                            signalled: true,
                            bytes: n,
                            error: 0,
                        }),
                        changed: Condvar::new(),
                        cancelled: std::sync::atomic::AtomicBool::new(false),
                    });
                    lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())))
                        .insert(overlapped, op);
                    unsafe {
                        ov_set(overlapped, 0, n as usize);
                        if !done_out.is_null() {
                            *done_out = n;
                        }
                    }
                    if event != 0 {
                        let _ = set_event(event);
                    }
                    if let Some((port, key)) = completion {
                        post_iocp(
                            &port,
                            CompletionPacket {
                                bytes: n,
                                key,
                                overlapped,
                                error: 0,
                            },
                        );
                    }
                    if routine != 0 {
                        queue_apc(issuer, Apc::Completion(routine, 0, n, overlapped));
                    }
                    crate::process::set_last_error(0);
                    return 1;
                }
                Some(Err(e)) => {
                    lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())))
                        .remove(&overlapped);
                    unsafe {
                        ov_set(overlapped, ntstatus_of_win32(e) as usize, 0);
                    }
                    crate::process::set_last_error(e);
                    return 0;
                }
                None => {}
            }
        }
    }
    let write_data = if is_write && len != 0 {
        Some(unsafe { std::slice::from_raw_parts(buffer as *const u8, len as usize).to_vec() })
    } else {
        None
    };
    let operation = Arc::new(IoOperation {
        file_handle: h,
        issuing_thread: std::thread::current().id(),
        state: Mutex::new(IoResult {
            done: false,
            signalled: false,
            bytes: 0,
            error: 0,
        }),
        changed: Condvar::new(),
        cancelled: std::sync::atomic::AtomicBool::new(false),
    });
    {
        let mut ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
        if ops.get(&overlapped).is_some_and(|o| !lock(&o.state).done) {
            crate::process::set_last_error(997);
            return 0;
        }
        ops.insert(overlapped, operation.clone());
    }
    unsafe {
        ov_set(overlapped, STATUS_PENDING, 0);
    }
    let op = operation.clone();
    if std::thread::Builder::new()
        .name("winlux-overlapped-io".into())
        .spawn(move || {
            // Fil d'aide sans code Windows : il ne garde pas le TEB hérité
            // de son créateur, qui peut finir avant lui (#611).
            crate::process::drop_inherited_teb();
            use std::os::unix::fs::FileExt;
            use std::os::unix::io::AsRawFd;
            let stream_fd = {
                let f = lock(&file);
                let fd = f.as_raw_fd();
                (file_type_of_fd(fd) == 3).then_some(fd)
            };
            let result = if let Some(fd) = stream_fd {
                // Tube ou socket : pas de position (read/write et non
                // pread/pwrite), lecture annulable, et lecture de zéro octet
                // = « attendre des données » (lecture d'amorçage de libuv).
                stream_io(fd, buffer, len, write_data.as_deref(), &op.cancelled)
            } else {
                let file = lock(&file);
                if op.cancelled.load(Ordering::Acquire) {
                    Err(995)
                } else if let Some(data) = write_data {
                    file.write_at(&data, offset)
                        .map(|n| n as u32)
                        .map_err(|e| io_error_code(&e))
                } else {
                    let mut data = vec![0u8; len as usize];
                    match file.read_at(&mut data, offset) {
                        Ok(n) => {
                            if n > 0 {
                                unsafe {
                                    std::ptr::copy_nonoverlapping(
                                        data.as_ptr(),
                                        buffer as *mut u8,
                                        n,
                                    );
                                }
                            }
                            Ok(n as u32)
                        }
                        Err(e) => Err(io_error_code(&e)),
                    }
                }
            };
            let (mut bytes, mut error) = (0u32, 0u32);
            match result {
                Ok(n) => bytes = n,
                Err(e) => error = e,
            }
            // Internal avant `done` : GetOverlappedResult rend la main dès
            // qu'il voit `done` (#2629).
            unsafe {
                ov_set(
                    overlapped,
                    ntstatus_of_win32(error) as usize,
                    bytes as usize,
                );
            }
            op.note_result(bytes, error);
            if event != 0 {
                let _ = set_event(event);
            }
            op.mark_signalled();
            if let Some((port, key)) = completion {
                post_iocp(
                    &port,
                    CompletionPacket {
                        bytes,
                        key,
                        overlapped,
                        error,
                    },
                );
            }
            if routine != 0 {
                queue_apc(issuer, Apc::Completion(routine, error, bytes, overlapped));
            }
        })
        .is_err()
    {
        lock(IO_OPERATIONS.get().unwrap()).remove(&overlapped);
        unsafe {
            let (_, high) = ov_get(overlapped);
            ov_set(overlapped, 0, high);
        }
        crate::process::set_last_error(8);
        return 0;
    }
    if routine != 0 {
        // ReadFileEx/WriteFileEx : TRUE dès que l'E/S est en route.
        crate::process::set_last_error(0);
        return 1;
    }
    crate::process::set_last_error(ERROR_IO_PENDING);
    0
}

/// `ReadFileEx` et `WriteFileEx` : E/S asynchrone terminée par une routine
/// d'achèvement, appelée en APC du fil appelant pendant une attente
/// alertable (SleepEx, MsgWaitForMultipleObjectsEx et MWMO_ALERTABLE…).
/// Les tubes de QProcess (Qt 5) en dépendent : sans elles, le lanceur ne
/// lisait jamais la sortie d'erreur du moteur de Hedgewars, et le moteur
/// restait bloqué sur un tube plein.
unsafe fn file_io_ex(
    h: usize,
    buf: usize,
    len: u32,
    ov: usize,
    routine: usize,
    write: bool,
) -> i32 {
    let h = canon_std(h);
    if ov == 0 || routine == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if is_overlapped_handle(h) {
        return start_overlapped_io_ex(h, buf, len, ov, write, std::ptr::null_mut(), routine);
    }
    // Handle synchrone : l'E/S se fait ici, la routine suit à l'attente
    // alertable comme pour une E/S asynchrone.
    let mut done = 0u32;
    if sync_io_at_overlapped(h, buf, len, &mut done, ov, write) == 0 {
        return 0;
    }
    queue_apc(
        std::thread::current().id(),
        Apc::Completion(routine, 0, done, ov),
    );
    crate::process::set_last_error(0);
    1
}

pub unsafe extern "win64" fn read_file_ex(
    h: usize,
    buf: *mut u8,
    len: u32,
    ov: usize,
    routine: usize,
) -> i32 {
    file_io_ex(h, buf as usize, len, ov, routine, false)
}

pub unsafe extern "win64" fn write_file_ex(
    h: usize,
    buf: *const u8,
    len: u32,
    ov: usize,
    routine: usize,
) -> i32 {
    file_io_ex(h, buf as usize, len, ov, routine, true)
}

pub unsafe extern "win64" fn get_overlapped_result(
    h: usize,
    overlapped: *mut Overlapped,
    transferred: *mut u32,
    wait: i32,
) -> i32 {
    if overlapped.is_null() || transferred.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let key = overlapped as usize;
    let operation = {
        let ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
        ops.get(&key).cloned()
    };
    let Some(op) = operation else {
        // Opération déjà relevée (port de complétion) : Windows relit
        // simplement OVERLAPPED.Internal / InternalHigh.
        let (status, high) = ov_get(overlapped as usize);
        if status == 0x103 {
            crate::process::set_last_error(996);
            return 0;
        }
        *transferred = high as u32;
        if status == 0 {
            return 1;
        }
        crate::process::set_last_error(win32_of_ntstatus(status as u32));
        return 0;
    };
    if op.file_handle != h {
        crate::process::set_last_error(6);
        return 0;
    }
    let mut state = lock(&op.state);
    if !state.done && wait == 0 {
        *transferred = 0;
        crate::process::set_last_error(996);
        return 0;
    }
    // Attente jusqu'à l'événement signalé : Internal et hEvent sont alors à
    // jour pour l'appelant (#2629).
    while !state.signalled {
        state = op
            .changed
            .wait(state)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    *transferred = state.bytes;
    let error = state.error;
    drop(state);
    lock(IO_OPERATIONS.get().unwrap()).remove(&key);
    if error != 0 {
        crate::process::set_last_error(error);
        0
    } else {
        1
    }
}
/// Fin de vie d'un handle hors kernel32 (socket fermée) : son numéro peut
/// resservir, il ne doit pas hériter du port de complétion.
pub(crate) fn forget_completion_port(h: usize) {
    lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&h);
}
/// CancelIo(Ex) sur une socket : ses opérations en cours sont annulées.
fn cancel_socket_io(h: usize, overlapped: usize) -> i32 {
    if crate::dlls::ws2_32::cancel_overlapped(h, overlapped) {
        1
    } else {
        crate::process::set_last_error(1168); // ERROR_NOT_FOUND
        0
    }
}
pub extern "win64" fn cancel_io(h: usize) -> i32 {
    if crate::dlls::ws2_32::is_socket(h) {
        return cancel_socket_io(h, 0);
    }
    if !lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).contains_key(&h) {
        crate::process::set_last_error(6);
        return 0;
    }
    let current = std::thread::current().id();
    let ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
    let mut cancelled = 0;
    for op in ops.values() {
        if op.file_handle == h && op.issuing_thread == current && !lock(&op.state).done {
            op.cancelled.store(true, Ordering::Release);
            cancelled += 1;
        }
    }
    if cancelled == 0 {
        crate::process::set_last_error(1168);
        0
    } else {
        1
    }
}
pub unsafe extern "win64" fn cancel_io_ex(h: usize, overlapped: *mut Overlapped) -> i32 {
    if crate::dlls::ws2_32::is_socket(h) {
        return cancel_socket_io(h, overlapped as usize);
    }
    if !lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).contains_key(&h) {
        crate::process::set_last_error(6);
        return 0;
    }
    // Les ReadDirectoryChangesW synchrones aussi, quand aucun OVERLAPPED
    // précis n'est désigné (#565).
    let mut cancelled = if overlapped.is_null() {
        cancel_sync_dir_waits(h)
    } else {
        0
    };
    let ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
    for (key, op) in ops.iter() {
        if op.file_handle == h
            && (overlapped.is_null() || *key == overlapped as usize)
            && !lock(&op.state).done
        {
            op.cancelled.store(true, Ordering::Release);
            cancelled += 1;
        }
    }
    if cancelled == 0 {
        crate::process::set_last_error(1168);
        0
    } else {
        1
    }
}
/// Fils actifs d'un port qui tournent vraiment. Comme sous Windows, un fil
/// qui a retiré un paquet puis s'est bloqué ailleurs (WaitFor*, Sleep, E/S
/// synchrone, verrou) ne compte plus dans la limite de concurrence : il
/// laisse sa place à un autre fil qui attend le port (#2055). Un fil est en
/// cours s'il est « R » dans /proc/self/task/TID/stat.
fn running_threads(active: &HashMap<ThreadId, i32>) -> usize {
    active
        .values()
        .filter(|&&tid| {
            std::fs::read_to_string(format!("/proc/self/task/{tid}/stat"))
                .ok()
                .and_then(|st| {
                    let rest = &st[st.rfind(')')? + 1..];
                    rest.split_whitespace().next().map(|c| c == "R")
                })
                // Fil disparu : il ne tourne plus.
                .unwrap_or(false)
        })
        .count()
}
/// Délai entre deux examens quand la file attend parce que la limite de
/// concurrence est atteinte : un fil qui se bloque ailleurs ne prévient
/// pas le port.
const IOCP_CONCURRENCY_RECHECK_MS: u32 = 10;
fn dequeue_iocp(
    port: &Arc<CompletionPort>,
    max_packets: usize,
    timeout: u32,
) -> Result<Vec<CompletionPacket>, u32> {
    let start = std::time::Instant::now();
    let current = std::thread::current().id();
    let mut state = lock(&port.state);
    if state.active.remove(&current).is_some() {
        port.changed.notify_all();
    }
    let mut noted = false;
    let mut told = false;
    loop {
        let room = |state: &CompletionPortState| {
            state.active.len() < port.max_concurrency
                || running_threads(&state.active) < port.max_concurrency
        };
        let gated = !state.queue.is_empty() && !room(&state);
        if !state.queue.is_empty() && !gated {
            if state.active.len() >= port.max_concurrency {
                // Avant #2055, ce paquet serait resté en file.
                crate::trace!(
                    "GetQueuedCompletionStatus : place d'un fil bloqué ailleurs reprise ({} actif(s), limite {}, {} paquet(s))",
                    state.active.len(),
                    port.max_concurrency,
                    state.queue.len()
                );
            }
            let n = max_packets.min(state.queue.len());
            let packets = state.queue.drain(..n).collect();
            state.active.insert(current, unsafe { libc::gettid() });
            return Ok(packets);
        }
        if gated && !noted {
            noted = true;
            crate::trace!(
                "GetQueuedCompletionStatus : {} paquet(s) en attente, limite de concurrence {} atteinte par des fils qui tournent",
                state.queue.len(),
                port.max_concurrency
            );
        }
        if timeout == 0 {
            return Err(258);
        }
        let left = if timeout == u32::MAX {
            u32::MAX
        } else {
            let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            if elapsed >= timeout {
                return Err(258);
            }
            timeout - elapsed
        };
        // Trace des fils : une attente sans délai sur un port vide qui dure
        // 5 s est notée une fois, avec ce qui pourrait encore y poster (#430).
        let long = crate::dlls::fil_trace::LONG_WAIT;
        let watch = left == u32::MAX && !gated && !told && crate::dlls::fil_trace::active();
        let wait = if gated {
            left.min(IOCP_CONCURRENCY_RECHECK_MS)
        } else if watch {
            long.saturating_sub(start.elapsed()).as_millis().max(1) as u32
        } else {
            left
        };
        let (next, timed) = wait_condvar(&port.changed, state, wait);
        state = next;
        if watch && timed && state.queue.is_empty() && start.elapsed() >= long {
            told = true;
            let what = format!(
                "GetQueuedCompletionStatus, port 0x{:x} vide : {}",
                Arc::as_ptr(port) as usize,
                iocp_pending_sources(Some(port))
            );
            drop(state);
            crate::dlls::fil_trace::note_long_wait(&what);
            state = lock(&port.state);
            continue;
        }
        if timed && wait == left && (state.queue.is_empty() || !room(&state)) {
            return Err(258);
        }
    }
}

/// Ce qui peut encore poster un paquet de fin : E/S avec OVERLAPPED non
/// terminées et attentes inscrites (RegisterWaitForSingleObject), avec la
/// nature de chaque handle. Pour la trace des longues attentes (#430).
fn iocp_pending_sources(port: Option<&Arc<CompletionPort>>) -> String {
    // E/S des seuls handles liés à ce port (CreateIoCompletionPort).
    let bound: Option<std::collections::HashSet<usize>> = port.map(|port| {
        lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())))
            .iter()
            .filter(|(_, (p, _))| Arc::ptr_eq(p, port))
            .map(|(h, _)| *h)
            .collect()
    });
    let mut ops: Vec<(usize, usize, bool)> =
        lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())))
            .iter()
            .filter(|(_, op)| !lock(&op.state).done)
            .filter(|(_, op)| bound.as_ref().is_none_or(|b| b.contains(&op.file_handle)))
            .map(|(ov, op)| (op.file_handle, *ov, op.cancelled.load(Ordering::Acquire)))
            .collect();
    ops.sort_unstable();
    let ops: Vec<String> = ops
        .iter()
        .map(|&(h, ov, cancelled)| {
            format!(
                "0x{h:x} ({}) ov 0x{ov:x}{}",
                describe_handle(h),
                if cancelled { " annulée" } else { "" }
            )
        })
        .collect();
    let waits: Vec<String> = crate::dlls::kernel32_node::registered_wait_objects()
        .iter()
        .map(|&(id, obj)| format!("0x{id:x} sur 0x{obj:x} ({})", describe_handle(obj)))
        .collect();
    format!(
        "{} E/S en cours{} [{}] ; {} attentes inscrites dans le processus [{}]",
        ops.len(),
        if bound.is_some() {
            " liées à ce port"
        } else {
            ""
        },
        ops.join(", "),
        waits.len(),
        waits.join(", ")
    )
}
pub extern "win64" fn create_io_completion_port(
    file: usize,
    existing: usize,
    key: usize,
    _concurrency: u32,
) -> usize {
    let (port_handle, port) = if existing == 0 {
        let concurrency = if _concurrency == 0 {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        } else {
            _concurrency as usize
        };
        let p = Arc::new(CompletionPort {
            state: Mutex::new(CompletionPortState {
                queue: VecDeque::new(),
                active: HashMap::new(),
            }),
            changed: Condvar::new(),
            max_concurrency: concurrency.max(1),
        });
        let h = add_sync(SyncHandle::CompletionPort(p.clone()), None);
        (h, p)
    } else {
        let Some(SyncHandle::CompletionPort(p)) = lookup_sync(existing) else {
            crate::process::set_last_error(6);
            return 0;
        };
        (existing, p)
    };
    if file == usize::MAX {
        return port_handle;
    }
    // Les sockets (ws2_32) se lient aussi à un port : .NET y attend la fin
    // de ConnectEx, WSASend et WSARecv (#1146).
    if !lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).contains_key(&file)
        && !crate::dlls::ws2_32::is_socket(file)
    {
        if existing == 0 {
            remove_sync(port_handle);
        }
        crate::process::set_last_error(6);
        return 0;
    }
    let mut associations = lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())));
    if let Some((old, _)) = associations.get(&file) {
        if !Arc::ptr_eq(old, &port) {
            drop(associations);
            if existing == 0 {
                remove_sync(port_handle);
            }
            crate::process::set_last_error(87);
            return 0;
        }
    } else {
        associations.insert(file, (port, key));
    }
    port_handle
}
pub unsafe extern "win64" fn post_queued_completion_status(
    port: usize,
    bytes: u32,
    key: usize,
    overlapped: *mut c_void,
) -> i32 {
    let Some(SyncHandle::CompletionPort(p)) = lookup_sync(port) else {
        crate::process::set_last_error(6);
        return 0;
    };
    crate::dlls::fil_trace::note_iocp(format_args!(
        "PostQueuedCompletionStatus(port 0x{:x}, clé 0x{key:x}, ov 0x{:x}, {bytes} octets)",
        Arc::as_ptr(&p) as usize,
        overlapped as usize
    ));
    post_iocp(
        &p,
        CompletionPacket {
            bytes,
            key,
            overlapped: overlapped as usize,
            error: 0,
        },
    );
    1
}
/// Trace des fils : paquets retirés d'un port (#430).
fn note_dequeued(port: &Arc<CompletionPort>, packets: &[CompletionPacket]) {
    for p in packets {
        crate::dlls::fil_trace::note_iocp(format_args!(
            "GetQueuedCompletionStatus(port 0x{:x}) -> clé 0x{:x}, ov 0x{:x}, {} octets, erreur {}",
            Arc::as_ptr(port) as usize,
            p.key,
            p.overlapped,
            p.bytes,
            p.error
        ));
    }
}
pub unsafe extern "win64" fn get_queued_completion_status(
    port: usize,
    bytes: *mut u32,
    key: *mut usize,
    overlapped: *mut *mut c_void,
    timeout: u32,
) -> i32 {
    if bytes.is_null() || key.is_null() || overlapped.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let Some(SyncHandle::CompletionPort(p)) = lookup_sync(port) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let packet = match dequeue_iocp(&p, 1, timeout) {
        Ok(mut packets) => {
            note_dequeued(&p, &packets);
            packets.remove(0)
        }
        Err(e) => {
            *bytes = 0;
            *key = 0;
            *overlapped = std::ptr::null_mut();
            crate::process::set_last_error(e);
            return 0;
        }
    };
    *bytes = packet.bytes;
    *key = packet.key;
    *overlapped = packet.overlapped as *mut c_void;
    if packet.error != 0 {
        crate::process::set_last_error(packet.error);
        0
    } else {
        1
    }
}
pub unsafe extern "win64" fn get_queued_completion_status_ex(
    port: usize,
    entries: *mut OverlappedEntry,
    count: u32,
    removed: *mut u32,
    timeout: u32,
    alertable: i32,
) -> i32 {
    if entries.is_null() || removed.is_null() || count == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if alertable != 0 {
        crate::process::set_last_error(120);
        return 0;
    }
    let Some(SyncHandle::CompletionPort(p)) = lookup_sync(port) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let packets = match dequeue_iocp(&p, count as usize, timeout) {
        Ok(packets) => {
            note_dequeued(&p, &packets);
            packets
        }
        Err(e) => {
            *removed = 0;
            crate::process::set_last_error(e);
            return 0;
        }
    };
    for (i, packet) in packets.iter().enumerate() {
        let internal = if packet.error == 0 { 0 } else { 0xC000_0001 };
        std::ptr::write(
            entries.add(i),
            OverlappedEntry {
                completion_key: packet.key,
                overlapped: packet.overlapped as *mut c_void,
                internal,
                bytes_transferred: packet.bytes,
                reserved: 0,
            },
        );
    }
    *removed = packets.len() as u32;
    1
}

/// Avec `WINLUX_APITRACE`, chaque message que l'appli écrit sur stderr est
/// noté avec la pile de l'appelant (au plus 200 par processus) : un
/// « bad_variant_access was thrown in -fno-exceptions mode » de libc++,
/// suivi d'un arrêt dans le CRT statique de l'appli, dit ainsi d'où il
/// vient.
fn note_stderr_write(text: &[u8]) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if !crate::thunks::api_trace_active()
        || COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 200
    {
        return;
    }
    let shown: String = String::from_utf8_lossy(text)
        .trim_end()
        .chars()
        .take(200)
        .collect();
    let calls = crate::dlls::seh::caller_stack(12);
    crate::thunks::api_note(&format!(
        "winlux[stderr] « {shown} » écrit par {}",
        calls.join(" ")
    ));
}

pub unsafe extern "win64" fn write_file(
    h: usize,
    buf: *const u8,
    len: u32,
    written: *mut u32,
    ov: usize,
) -> i32 {
    let r = write_file_inner(h, buf, len, written, ov);
    crate::dlls::named_pipes::note_io(
        h,
        format_args!(
            "WriteFile({len}, overlapped {}) = {r}, {} bytes, error {}",
            ov != 0,
            if written.is_null() { 0 } else { *written },
            if r == 0 {
                crate::process::last_error()
            } else {
                0
            }
        ),
    );
    r
}
unsafe fn write_file_inner(
    h: usize,
    buf: *const u8,
    len: u32,
    written: *mut u32,
    ov: usize,
) -> i32 {
    let h = canon_std(h);
    if !written.is_null() {
        *written = 0;
    }
    // Appareil virtuel (pilote remplacé, observation #1655).
    if let Some(r) = crate::dlls::vdev::write_file(h, buf, len, written, ov) {
        return r;
    }
    if ov != 0 {
        if is_overlapped_handle(h) {
            return start_overlapped_io(h, buf as usize, len, ov, true, written);
        }
        return sync_io_at_overlapped(h, buf as usize, len, written, ov, true);
    }
    let Some(s) = bytes(buf, len as usize) else {
        crate::process::set_last_error(998); // ERROR_NOACCESS (#18)
        return 0;
    };
    if h == (-11isize) as usize {
        return match std::io::stdout().write_all(s) {
            Ok(()) => {
                if !written.is_null() {
                    *written = len;
                }
                1
            }
            Err(e) => {
                crate::process::set_last_error(io_error_code(&e));
                0
            }
        };
    }
    if h == (-12isize) as usize {
        note_stderr_write(s);
        return match std::io::stderr().write_all(s) {
            Ok(()) => {
                if !written.is_null() {
                    *written = len;
                }
                1
            }
            Err(e) => {
                crate::process::set_last_error(io_error_code(&e));
                0
            }
        };
    }
    if h == (-10isize) as usize {
        crate::process::set_last_error(6);
        return 0;
    }
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let result = { lock(&f).write(s) };
    match result {
        Ok(n) => {
            if !written.is_null() {
                *written = n as u32;
            }
            1
        }
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}
pub unsafe extern "win64" fn read_file(
    h: usize,
    buf: *mut u8,
    len: u32,
    read: *mut u32,
    ov: usize,
) -> i32 {
    let r = read_file_inner(h, buf, len, read, ov);
    crate::dlls::named_pipes::note_io(
        h,
        format_args!(
            "ReadFile({len}, overlapped {}) = {r}, {} bytes, error {}",
            ov != 0,
            if read.is_null() { 0 } else { *read },
            if r == 0 {
                crate::process::last_error()
            } else {
                0
            }
        ),
    );
    r
}
unsafe fn read_file_inner(h: usize, buf: *mut u8, len: u32, read: *mut u32, ov: usize) -> i32 {
    let h = canon_std(h);
    if !read.is_null() {
        *read = 0;
    }
    if ov != 0 {
        if is_overlapped_handle(h) {
            return start_overlapped_io(h, buf as usize, len, ov, false, read);
        }
        return sync_io_at_overlapped(h, buf as usize, len, read, ov, false);
    }
    let Some(b) = bytes_mut(buf, len as usize) else {
        crate::process::set_last_error(998); // ERROR_NOACCESS (#18)
        return 0;
    };
    // Lecture de zéro octet sur un tube : Windows attend que des données
    // arrivent (ou la fin du tube). libuv (Node, Bun) s'en sert pour guetter
    // un tube sans tampon ; rendue tout de suite, elle relançait sa lecture
    // en boucle et `claude.exe auth login` prenait 300 Mo par seconde (#1042).
    if b.is_empty() {
        if let Some(fd) = fd_of_handle(h).filter(|&fd| fd_is_pipe(fd)) {
            return match wait_pipe_readable_cancellable(fd) {
                PipeWait::Readable => 1,
                PipeWait::Closed => {
                    crate::process::set_last_error(109);
                    0
                }
                PipeWait::Cancelled => {
                    crate::process::set_last_error(995);
                    0
                }
            };
        }
    }
    // PIPE_NOWAIT : « ReadFile, WriteFile, and ConnectNamedPipe always
    // return immediately » (CreateNamedPipe, Learn) ; un tube vide rend
    // ERROR_NO_DATA. Bloquer ici figeait le fil de lecture de Creative
    // Cloud, qui attend ainsi la réponse de son enfant élevé (#2786).
    if is_nowait_pipe(h) {
        if let Some(fd) = fd_of_handle(h) {
            let mut p = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            if libc::poll(&mut p, 1, 0) == 0 {
                crate::process::set_last_error(232);
                return 0;
            }
        }
    }
    if h == (-10isize) as usize {
        // Les invites écrites sans retour à la ligne doivent apparaître
        // avant que le programme n'attende la saisie.
        crate::dlls::crt_stdio::flush_console_output();
        return match std::io::stdin().read(b) {
            Ok(0) if !b.is_empty() && fd_is_pipe(0) => {
                crate::process::set_last_error(109);
                0
            }
            Ok(n) => {
                if !read.is_null() {
                    *read = n as u32;
                }
                1
            }
            Err(e) => {
                crate::process::set_last_error(io_error_code(&e));
                0
            }
        };
    }
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    // Tube : l'attente des données est annulable par CancelSynchronousIo
    // (#644) ; la fin du tube se lit ensuite comme 0 octet.
    if let Some(fd) = fd_of_handle(h).filter(|&fd| fd_is_pipe(fd)) {
        if wait_pipe_readable_cancellable(fd) == PipeWait::Cancelled {
            crate::process::set_last_error(995);
            return 0;
        }
    }
    let result = { lock(&f).read(b) };
    match result {
        Ok(0) if !b.is_empty() && fd_of_handle(h).is_some_and(fd_is_pipe) => {
            // Fin d'un tube : Windows répond ERROR_BROKEN_PIPE.
            crate::process::set_last_error(109);
            0
        }
        Ok(n) => {
            if !read.is_null() {
                *read = n as u32;
            }
            1
        }
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}
pub unsafe extern "win64" fn create_file_a(
    path: *const u8,
    access: u32,
    _share: u32,
    _sec: usize,
    creation: u32,
    _flags: u32,
    _template: usize,
) -> usize {
    if path.is_null() {
        crate::process::set_last_error(87);
        return usize::MAX;
    }
    create_file_str(
        &crate::dlls::cstr(path),
        access,
        _share,
        _sec,
        creation,
        _flags,
        _template,
    )
}
/// Corps commun de `create_file_a` et `create_file_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
fn want_write_access(access: u32) -> bool {
    // GENERIC_WRITE, GENERIC_ALL, FILE_WRITE_DATA, FILE_APPEND_DATA.
    access & (0x4000_0000 | 0x1000_0000 | 0x2 | 0x4) != 0
}
unsafe fn create_file_str(
    path: &str,
    access: u32,
    share: u32,
    sec: usize,
    creation: u32,
    flags: u32,
    template: usize,
) -> usize {
    let h = create_file_opened(path, access, share, sec, creation, flags, template);
    crate::dlls::inherit::from_security_attributes(h, sec);
    h
}
unsafe fn create_file_opened(
    path: &str,
    access: u32,
    _share: u32,
    _sec: usize,
    creation: u32,
    _flags: u32,
    _template: usize,
) -> usize {
    if let Some(name) = crate::dlls::named_pipes::pipe_name(path) {
        return crate::dlls::named_pipes::open_client(&name, _flags);
    }
    // \\?\usb#vid_…&mi_…#…#{86e0d1e0-…} : l'interface d'un port COM
    // (CM_Get_Device_Interface_List), ouverte comme \\.\COMn.
    let com_alias;
    let path = match crate::dlls::devnodes::comport_alias(path) {
        Some(c) => {
            com_alias = c;
            com_alias.as_str()
        }
        None => path,
    };
    // \\?\hid#vid_…#hidrawN#{…} : un périphérique HID (manette, volant…).
    // Appareil virtuel d'un pilote constructeur (#1533) : \\.\NomDuPilote.
    if crate::dlls::vdev::is_virtual(path) {
        return match crate::dlls::vdev::open(path) {
            Ok(f) => {
                crate::process::set_last_error(0);
                let h = insert_file(f);
                if _flags & 0x4000_0000 != 0 {
                    mark_overlapped_handle(h);
                }
                h
            }
            Err(_) => {
                crate::process::set_last_error(2);
                usize::MAX
            }
        };
    }
    if crate::dlls::hid::parse_path(path).is_some() {
        return match crate::dlls::hid::open_path(path, access) {
            Ok(f) => {
                crate::process::set_last_error(0);
                let h = insert_file(f);
                if _flags & 0x4000_0000 != 0 {
                    mark_overlapped_handle(h);
                }
                h
            }
            Err(e) => {
                crate::process::set_last_error(
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        5
                    } else {
                        2
                    },
                );
                usize::MAX
            }
        };
    }
    // \\?\usb#vid_…#…#{a5dcbf10-…} : un appareil USB pour winusb (usbfs).
    if let Some(dir) = crate::dlls::devnodes::usb_device_target(path) {
        return match crate::dlls::winusb::open(&dir) {
            Ok(f) => {
                crate::process::set_last_error(0);
                let h = insert_file(f);
                if _flags & 0x4000_0000 != 0 {
                    mark_overlapped_handle(h);
                }
                h
            }
            Err(_) => {
                crate::process::set_last_error(5);
                usize::MAX
            }
        };
    }
    // \\.\C: et \\.\PhysicalDriveN : un handle pour DeviceIoControl, posé
    // sur la racine du lecteur ou l'entrée /sys/block du disque.
    if let Some(dir) = crate::dlls::devio::device_target(path) {
        return match std::fs::File::open(&dir) {
            Ok(f) => {
                crate::process::set_last_error(0);
                insert_file(f)
            }
            Err(_) => {
                crate::process::set_last_error(5);
                usize::MAX
            }
        };
    }
    // CONIN$ / CONOUT$ : la console, c'est-à-dire le terminal ; sans
    // terminal (sortie redirigée, appli graphique), l'entrée ou la sortie
    // standard, et surtout pas un fichier nommé « CONOUT$ ».
    let device = path.trim_start_matches("\\\\.\\").to_ascii_uppercase();
    if device == "CONIN$" {
        crate::process::set_last_error(0);
        return STD_INPUT_REAL;
    }
    if device == "CONOUT$" {
        crate::process::set_last_error(0);
        return STD_OUTPUT_REAL;
    }
    let p = crate::paths::to_linux(path);
    let existed = p.exists();
    // CREATE_NEW sur un fichier existant : ERROR_FILE_EXISTS avant tout
    // autre refus. NSIS extrait ses greffons ainsi et passe au suivant ;
    // avec ERROR_SHARING_VIOLATION (DLL déjà chargée), il réessayait sans
    // fin et l'installateur de 0 A.D. n'ouvrait jamais sa page (#1151).
    if existed && creation == 1 {
        crate::process::set_last_error(80);
        return usize::MAX;
    }
    // Fichier en lecture seule : refusé en écriture même pour root, comme
    // l'attribut FILE_ATTRIBUTE_READONLY de Windows.
    if want_write_access(access) {
        if let Ok(m) = std::fs::metadata(&p) {
            if m.is_file() && crate::dlls::winfile::no_write_bits(&m) {
                crate::process::set_last_error(5);
                return usize::MAX;
            }
        }
    }
    // .exe ou DLL chargé par un processus vivant : ni écriture ni
    // troncature (CREATE_ALWAYS 2, TRUNCATE_EXISTING 5), comme sous
    // Windows (#1917).
    if existed && (want_write_access(access) || matches!(creation, 2 | 5)) {
        if let Some(code) = crate::image_lock::refuse_write(&p, "CreateFile") {
            crate::process::set_last_error(code);
            return usize::MAX;
        }
    }
    let want_read = access & (0x8000_0000 | 0x1000_0000 | 0x0200_0000 | 1) != 0;
    // GENERIC_WRITE, GENERIC_ALL, MAXIMUM_ALLOWED ou FILE_WRITE_DATA.
    let want_write = access & (0x4000_0000 | 0x1000_0000 | 0x0200_0000 | 2) != 0;
    // FILE_APPEND_DATA seul (sans FILE_WRITE_DATA) : chaque écriture va en
    // fin de fichier, comme O_APPEND. C'est ce qu'utilise appendFile() de
    // Node/Bun (journaux, transcriptions de session de Claude Code).
    let append_only = access & 4 != 0 && !want_write;
    let mut o = OpenOptions::new();
    o.read(want_read || !(want_write || append_only))
        .write(want_write);
    if append_only {
        o.append(true);
    }
    use std::os::unix::fs::OpenOptionsExt;
    // FILE_FLAG_OPEN_REPARSE_POINT : on ouvre le lien symbolique lui-même
    // (lstat() de Node/Bun, lecture de la cible avec DeviceIoControl).
    if _flags & 0x0020_0000 != 0
        && p.symlink_metadata()
            .is_ok_and(|m| m.file_type().is_symlink())
        && !want_write
        && !append_only
    {
        o.custom_flags(libc::O_PATH | libc::O_NOFOLLOW);
    }
    // Un dossier s'ouvre avec FILE_FLAG_BACKUP_SEMANTICS, y compris pour
    // en modifier les attributs ou les dates : sous Linux, en lecture seule.
    let is_dir = p.is_dir();
    if is_dir {
        if _flags & 0x0200_0000 == 0 {
            crate::process::set_last_error(5);
            return usize::MAX;
        }
        if matches!(creation, 1) {
            crate::process::set_last_error(80); // ERROR_FILE_EXISTS
            return usize::MAX;
        }
        o.read(true)
            .write(false)
            .append(false)
            .custom_flags(libc::O_DIRECTORY);
    }
    // Rust exige `write` pour créer ou tronquer : CreateFile(GENERIC_READ,
    // OPEN_ALWAYS) sur un fichier absent échouait avec 87.
    let needs_write = match creation {
        1 | 4 => !existed,
        2 | 5 => true,
        _ => false,
    };
    if needs_write && !want_write && !append_only && !is_dir {
        o.write(true);
    }
    match creation {
        1 => {
            o.create_new(true);
        }
        2 => {
            o.create(true).truncate(true);
        }
        3 => {}
        // OPEN_ALWAYS en lecture seule sur un fichier présent : simple
        // ouverture. Rust refuse `create` sans écriture (InvalidInput, rendu
        // 87) ; le bandeau de l'assistant Visual C++ 2008 s'ouvre ainsi.
        4 if existed && !want_write && !append_only => {}
        4 => {
            o.create(true);
        }
        5 => {
            o.truncate(true);
        }
        _ => {
            crate::process::set_last_error(87);
            return usize::MAX;
        }
    }
    let f = match o.open(&p) {
        Ok(f) => f,
        // CREATE_NEW sur un fichier existant : ERROR_FILE_EXISTS (80), pas
        // ERROR_ALREADY_EXISTS (183), réservé à CREATE_ALWAYS/OPEN_ALWAYS
        // (documentation de CreateFile). Sumatra PDF portable en dépend
        // pour savoir si son dossier est inscriptible (#1252).
        Err(e) if creation == 1 && e.kind() == std::io::ErrorKind::AlreadyExists => {
            crate::process::set_last_error(80);
            return usize::MAX;
        }
        Err(e) => {
            // Dossier parent absent : ERROR_PATH_NOT_FOUND (3), comme
            // Windows, et non ERROR_FILE_NOT_FOUND (2) (#1674).
            let code = path_error_code(&e, &p);
            // Sous WINLUX_TRACE : quel fichier, pour quel accès (#1663).
            crate::trace!(
                "CreateFile({path} → {}, disposition {creation}) : erreur {code} ({e})",
                p.display()
            );
            crate::process::set_last_error(code);
            return usize::MAX;
        }
    };
    if !existed {
        crate::trace!("CreateFile({path} → {}) : fichier créé", p.display());
    }
    // CREATE_ALWAYS / OPEN_ALWAYS : ERROR_ALREADY_EXISTS si le fichier
    // existait, 0 s'il vient d'être créé (documentation de CreateFile) ;
    // l'erreur d'une tentative précédente ne doit pas rester (#905). Les
    // autres dispositions réussies rendent 0 aussi (#1315).
    crate::process::set_last_error(if (creation == 2 || creation == 4) && existed {
        183
    } else {
        0
    });
    let h = next_handle();
    lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(h, FileHandle::File(Arc::new(Mutex::new(f))));
    if _flags & 0x4000_0000 != 0 {
        lock(overlapped_handles()).insert(h);
    }
    if _flags & FILE_FLAG_DELETE_ON_CLOSE != 0 {
        crate::trace!("CreateFile({path}) : effacé à la fermeture");
        crate::dlls::doomed::register(h, p);
    }
    h
}

/// FILE_FLAG_DELETE_ON_CLOSE : le fichier disparaît à la fermeture de son
/// handle (documentation de CreateFile, #1252).
const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;

/// Nom actuel et identité (st_dev, st_ino) d'un fichier ouvert avec
/// effacement à la fermeture. Rien si le fichier n'a plus de nom
/// (déjà effacé : /proc rend « … (deleted) »), #1885.
pub(crate) fn doomed_on_close(fd: i32) -> Option<(std::path::PathBuf, u64, u64)> {
    if fd < 0 {
        return None;
    }
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 || st.st_nlink == 0 {
        return None;
    }
    let path = crate::dlls::ntdll_file::path_of_fd(fd)?;
    if path.to_string_lossy().ends_with(" (deleted)") {
        return None;
    }
    Some((path, st.st_dev, st.st_ino))
}

pub(crate) fn delete_on_close() -> &'static Mutex<HashMap<usize, std::path::PathBuf>> {
    static S: OnceLock<Mutex<HashMap<usize, std::path::PathBuf>>> = OnceLock::new();
    S.get_or_init(Default::default)
}
pub unsafe extern "win64" fn get_file_size(h: usize, high: *mut u32) -> u32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return u32::MAX;
        };
        f.clone()
    };
    let result = { lock(&f).metadata() };
    match result {
        Ok(m) => {
            let n = m.len();
            if !high.is_null() {
                *high = (n >> 32) as u32;
            }
            // INVALID_FILE_SIZE est aussi une taille valide : la documentation dit d'appeler
            // GetLastError, qui doit alors valoir NO_ERROR (#2116).
            if n as u32 == u32::MAX {
                crate::process::set_last_error(0);
            }
            n as u32
        }
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            u32::MAX
        }
    }
}
pub unsafe extern "win64" fn set_end_of_file(h: usize) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let mut file = lock(&f);
    let position = match file.stream_position() {
        Ok(p) => p,
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            return 0;
        }
    };
    match file.set_len(position) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}
fn system_time_to_filetime(t: std::time::SystemTime) -> u64 {
    const EPOCH: u64 = 116_444_736_000_000_000;
    let d = t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    EPOCH
        .saturating_add(d.as_secs().saturating_mul(10_000_000))
        .saturating_add((d.subsec_nanos() / 100) as u64)
}
fn filetime_parts(t: u64) -> FileTime {
    FileTime {
        low: t as u32,
        high: (t >> 32) as u32,
    }
}
fn metadata_to_find_data(attributes: u32, metadata: &std::fs::Metadata) -> Win32FileAttributeData {
    let zero = std::time::UNIX_EPOCH;
    Win32FileAttributeData {
        attributes,
        creation_time: filetime_parts(system_time_to_filetime(
            metadata
                .created()
                .unwrap_or_else(|_| metadata.modified().unwrap_or(zero)),
        )),
        access_time: filetime_parts(system_time_to_filetime(metadata.accessed().unwrap_or(zero))),
        write_time: filetime_parts(system_time_to_filetime(metadata.modified().unwrap_or(zero))),
        size_high: if metadata.is_dir() {
            0
        } else {
            (metadata.len() >> 32) as u32
        },
        size_low: if metadata.is_dir() {
            0
        } else {
            metadata.len() as u32
        },
    }
}
pub unsafe extern "win64" fn get_file_attributes_ex_a(
    path: *const u8,
    level: u32,
    data: *mut Win32FileAttributeData,
) -> i32 {
    if path.is_null() || data.is_null() || level != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let win = crate::dlls::cstr(path);
    let p = crate::paths::to_linux(&win);
    match crate::dlls::winfile::attributes(&p) {
        Ok((a, m)) => {
            std::ptr::write_unaligned(data, metadata_to_find_data(a, &m));
            1
        }
        Err(e) if builtin_attribute_data(&e, &win, data) => 1,
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            0
        }
    }
}
pub unsafe extern "win64" fn get_file_attributes_ex_w(
    path: *const u16,
    level: u32,
    data: *mut Win32FileAttributeData,
) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let s = match String::from_utf16(std::slice::from_raw_parts(
        path,
        crate::printf::wide_len(path),
    )) {
        Ok(s) => s,
        Err(_) => {
            crate::process::set_last_error(1113);
            return 0;
        }
    };
    let p = crate::paths::to_linux(&s);
    if data.is_null() || level != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    match crate::dlls::winfile::attributes(&p) {
        Ok((a, m)) => {
            std::ptr::write_unaligned(data, metadata_to_find_data(a, &m));
            1
        }
        Err(e) if builtin_attribute_data(&e, &s, data) => 1,
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            0
        }
    }
}
fn get_temp_file_name(directory: &str, prefix: &str, unique: u32) -> Result<(String, u32), u32> {
    // Learn : « up to the first three characters » du préfixe sont gardés ;
    // un préfixe plus long n'est pas une erreur (#2988).
    let prefix: String = prefix.chars().take(3).collect();
    if prefix.contains(['\\', '/']) {
        return Err(87);
    }
    let dir = crate::paths::to_linux(directory);
    if !dir.is_dir() {
        return Err(3);
    }
    let attempts = if unique == 0 { 65535 } else { 1 };
    for _ in 0..attempts {
        let id = if unique == 0 {
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed).max(1)
        } else {
            unique
        };
        let name = format!("{prefix}{id:04X}.tmp");
        let path = dir.join(&name);
        if unique == 0 {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok((crate::paths::to_windows(&path), id)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_error_code(&e)),
            }
        } else {
            return Ok((crate::paths::to_windows(&path), id));
        }
    }
    Err(80)
}
pub unsafe extern "win64" fn get_temp_file_name_a(
    directory: *const u8,
    prefix: *const u8,
    unique: u32,
    out: *mut u8,
) -> u32 {
    if directory.is_null() || out.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let dir = crate::dlls::cstr(directory);
    let prefix = if prefix.is_null() {
        String::new()
    } else {
        crate::dlls::cstr(prefix)
    };
    let (path, id) = match get_temp_file_name(&dir, &prefix, unique) {
        Ok(x) => x,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let b = crate::dlls::encode_ansi(&path);
    if b.len() >= 260 {
        if unique == 0 {
            let _ = std::fs::remove_file(crate::paths::to_linux(&path));
        }
        crate::process::set_last_error(206);
        return 0;
    }
    std::ptr::copy_nonoverlapping(b.as_ptr(), out, b.len());
    *out.add(b.len()) = 0;
    id
}
pub unsafe extern "win64" fn get_temp_file_name_w(
    directory: *const u16,
    prefix: *const u16,
    unique: u32,
    out: *mut u16,
) -> u32 {
    if directory.is_null() || out.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let d = match String::from_utf16(std::slice::from_raw_parts(
        directory,
        crate::printf::wide_len(directory),
    )) {
        Ok(s) => s,
        Err(_) => {
            crate::process::set_last_error(1113);
            return 0;
        }
    };
    let p = if prefix.is_null() {
        String::new()
    } else {
        match String::from_utf16(std::slice::from_raw_parts(
            prefix,
            crate::printf::wide_len(prefix),
        )) {
            Ok(s) => s,
            Err(_) => {
                crate::process::set_last_error(1113);
                return 0;
            }
        }
    };
    let (path, id) = match get_temp_file_name(&d, &p, unique) {
        Ok(x) => x,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let w: Vec<u16> = path.encode_utf16().collect();
    if w.len() >= 260 {
        if unique == 0 {
            let _ = std::fs::remove_file(crate::paths::to_linux(&path));
        }
        crate::process::set_last_error(206);
        return 0;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), out, w.len());
    *out.add(w.len()) = 0;
    id
}
pub unsafe extern "win64" fn set_file_pointer(
    h: usize,
    distance: i32,
    high: *mut i32,
    method: u32,
) -> u32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return u32::MAX;
        };
        f.clone()
    };
    let mut f = lock(&f);
    let d = if high.is_null() {
        distance as i64
    } else {
        (((*high as u32 as u64) << 32) | (distance as u32 as u64)) as i64
    };
    let from = match method {
        0 if d >= 0 => SeekFrom::Start(d as u64),
        0 => {
            crate::process::set_last_error(ERROR_NEGATIVE_SEEK);
            return u32::MAX;
        }
        1 => SeekFrom::Current(d),
        2 => SeekFrom::End(d),
        _ => {
            crate::process::set_last_error(87);
            return u32::MAX;
        }
    };
    match f.seek(from) {
        Ok(n) => {
            if !high.is_null() {
                *high = (n >> 32) as i32;
            }
            // INVALID_SET_FILE_POINTER est aussi une position valide : GetLastError doit
            // alors valoir NO_ERROR (#2116).
            if n as u32 == u32::MAX {
                crate::process::set_last_error(0);
            }
            n as u32
        }
        Err(e) => {
            crate::process::set_last_error(seek_error_code(&e));
            u32::MAX
        }
    }
}

/// ERROR_NEGATIVE_SEEK : d'après la documentation de SetFilePointer(Ex),
/// une position résultante négative échoue avec ce code. lseek() rend
/// EINVAL dans ce cas ; le CRT de Steam x86, qui sonde la fin d'un fichier
/// neuf à -1, ne tolère que 131 et fermait son manifeste vide (#1439).
const ERROR_NEGATIVE_SEEK: u32 = 131;
fn seek_error_code(e: &std::io::Error) -> u32 {
    if e.raw_os_error() == Some(libc::EINVAL) {
        ERROR_NEGATIVE_SEEK
    } else {
        io_error_code(e)
    }
}
pub extern "win64" fn flush_file_buffers(h: usize) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let result = { lock(&f).sync_all() };
    match result {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}
// ---------- Démarrage, fichiers, volumes ----------

/// `STARTUPINFOA/W` : même disposition sur 64 bits, 104 octets.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct StartupInfo {
    pub cb: u32,
    pub reserved: u32,
    pub lp_reserved: usize,
    pub lp_desktop: usize,
    pub lp_title: usize,
    pub x: u32,
    pub y: u32,
    pub x_size: u32,
    pub y_size: u32,
    pub x_count: u32,
    pub y_count: u32,
    pub fill_attribute: u32,
    pub flags: u32,
    pub show_window: u16,
    pub cb_reserved2: u16,
    pub pad: u32,
    pub lp_reserved2: usize,
    pub std_input: usize,
    pub std_output: usize,
    pub std_error: usize,
}

pub(crate) fn startup_info() -> StartupInfo {
    StartupInfo {
        cb: std::mem::size_of::<StartupInfo>() as u32,
        reserved: 0,
        lp_reserved: 0,
        lp_desktop: 0,
        lp_title: 0,
        x: 0,
        y: 0,
        x_size: 0,
        y_size: 0,
        x_count: 0,
        y_count: 0,
        fill_attribute: 0,
        flags: 0,
        show_window: 0,
        cb_reserved2: 0,
        pad: 0,
        lp_reserved2: 0,
        std_input: get_std_handle(-10i32 as u32),
        std_output: get_std_handle(-11i32 as u32),
        std_error: get_std_handle(-12i32 as u32),
    }
}

unsafe fn write_startup_info(info: *mut u8) {
    if info.is_null() {
        crate::process::set_last_error(87);
        return;
    }
    std::ptr::write_unaligned(info as *mut StartupInfo, startup_info());
}

pub unsafe extern "win64" fn get_startup_info_a(info: *mut u8) {
    write_startup_info(info);
}
pub unsafe extern "win64" fn get_startup_info_w(info: *mut u8) {
    write_startup_info(info);
}

pub unsafe extern "win64" fn set_file_pointer_ex(
    h: usize,
    distance: i64,
    new_position: *mut i64,
    method: u32,
) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let from = match method {
        0 if distance >= 0 => SeekFrom::Start(distance as u64),
        0 => {
            crate::process::set_last_error(ERROR_NEGATIVE_SEEK);
            return 0;
        }
        1 => SeekFrom::Current(distance),
        2 => SeekFrom::End(distance),
        _ => {
            crate::process::set_last_error(87);
            return 0;
        }
    };
    let mut guard = lock(&f);
    let result = guard.seek(from);
    match result {
        Ok(n) => {
            if !new_position.is_null() {
                *new_position = n as i64;
            }
            1
        }
        Err(e) => {
            crate::process::set_last_error(seek_error_code(&e));
            0
        }
    }
}

pub unsafe extern "win64" fn get_file_size_ex(h: usize, out: *mut i64) -> i32 {
    if out.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let result = lock(&f).metadata();
    match result {
        Ok(m) => {
            *out = m.len() as i64;
            1
        }
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}

/// FILE_TYPE_DISK (1), FILE_TYPE_CHAR (2) ou FILE_TYPE_PIPE (3) d'après le
/// descripteur Linux : une console est un caractère, un tube ou une socket
/// un tube, le reste un disque.
fn file_type_of_fd(fd: i32) -> u32 {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut st) } != 0 {
        return 0;
    }
    match st.st_mode & libc::S_IFMT {
        libc::S_IFCHR => 2,
        libc::S_IFIFO | libc::S_IFSOCK => 3,
        _ => 1,
    }
}
pub extern "win64" fn get_file_type(h: usize) -> u32 {
    let h = canon_std(h);
    let std_fd = match h as isize {
        -10 => Some(0),
        -11 => Some(1),
        -12 => Some(2),
        _ => None,
    };
    let fd = std_fd.or_else(|| fd_of_handle(h));
    match fd.map(file_type_of_fd) {
        Some(0) | None => {
            crate::process::set_last_error(6);
            0
        }
        Some(kind) => {
            crate::process::set_last_error(0);
            kind
        }
    }
}

pub unsafe extern "win64" fn set_file_attributes_a(path: *const u8, attributes: u32) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    set_file_attributes_str(&crate::dlls::cstr(path), attributes)
}
/// Corps commun de `set_file_attributes_a` et `set_file_attributes_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn set_file_attributes_str(path: &str, attributes: u32) -> i32 {
    let p = crate::paths::to_linux(path);
    let m = match std::fs::metadata(&p) {
        Ok(m) => m,
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            return 0;
        }
    };
    // Windows ignore la lecture seule sur un dossier : ne pas le verrouiller.
    if m.is_dir() {
        return 1;
    }
    // Lecture seule : on retire tous les droits d'écriture. Sinon on rend
    // l'écriture au seul propriétaire (jamais « écriture pour tous », que
    // ferait `set_readonly(false)`).
    use std::os::unix::fs::PermissionsExt;
    let mode = m.permissions().mode();
    let new_mode = if attributes & 0x1 != 0 {
        mode & !0o222
    } else if mode & 0o222 == 0 {
        mode | 0o200
    } else {
        mode
    };
    if new_mode == mode {
        return 1;
    }
    match std::fs::set_permissions(&p, std::fs::Permissions::from_mode(new_mode)) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}

pub unsafe extern "win64" fn set_file_attributes_w(path: *const u16, attributes: u32) -> i32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    set_file_attributes_str(&s.to_string_lossy(), attributes)
}

pub unsafe extern "win64" fn get_file_time(
    h: usize,
    creation: *mut FileTime,
    access: *mut FileTime,
    write: *mut FileTime,
) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let result = lock(&f).metadata();
    match result {
        Ok(m) => {
            let zero = std::time::UNIX_EPOCH;
            if !creation.is_null() {
                std::ptr::write_unaligned(
                    creation,
                    filetime_parts(system_time_to_filetime(m.created().unwrap_or(zero))),
                );
            }
            if !access.is_null() {
                std::ptr::write_unaligned(
                    access,
                    filetime_parts(system_time_to_filetime(m.accessed().unwrap_or(zero))),
                );
            }
            if !write.is_null() {
                std::ptr::write_unaligned(
                    write,
                    filetime_parts(system_time_to_filetime(m.modified().unwrap_or(zero))),
                );
            }
            1
        }
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}

pub unsafe extern "win64" fn set_file_time(
    h: usize,
    _creation: *const FileTime,
    access: *const FileTime,
    write: *const FileTime,
) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    // Dernier accès et dernière écriture (#832) ; Linux ne permet pas de
    // fixer la date de création, qui est ignorée.
    let mut times = std::fs::FileTimes::new();
    let mut any = false;
    if let Some(ft) = filetime_value(access) {
        times = times.set_accessed(system_time_from_filetime(ft));
        any = true;
    }
    if let Some(ft) = filetime_value(write) {
        times = times.set_modified(system_time_from_filetime(ft));
        any = true;
    }
    if !any {
        return 1;
    }
    let file = lock(&f);
    let result = file.set_times(times);
    match result {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(io_error_code(&e));
            0
        }
    }
}

fn filetime_value(ft: *const FileTime) -> Option<u64> {
    if ft.is_null() {
        return None;
    }
    Some(unsafe { ((*ft).high as u64) << 32 | (*ft).low as u64 })
}

const FILETIME_EPOCH: u64 = 116_444_736_000_000_000;

fn system_time_from_filetime(t: u64) -> std::time::SystemTime {
    if t >= FILETIME_EPOCH {
        std::time::UNIX_EPOCH
            + std::time::Duration::from_nanos(t.saturating_sub(FILETIME_EPOCH).saturating_mul(100))
    } else {
        std::time::UNIX_EPOCH
    }
}

pub unsafe extern "win64" fn lock_file(
    h: usize,
    _offset_low: u32,
    _offset_high: u32,
    _length_low: u32,
    _length_high: u32,
) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let fd = std::os::unix::io::AsRawFd::as_raw_fd(&*lock(&f));
    if libc::flock(fd, libc::LOCK_EX) == 0 {
        1
    } else {
        crate::process::set_last_error(33);
        0
    }
}

pub unsafe extern "win64" fn unlock_file(
    h: usize,
    _offset_low: u32,
    _offset_high: u32,
    _length_low: u32,
    _length_high: u32,
) -> i32 {
    let f = {
        let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
        let Some(FileHandle::File(f)) = handles.get(&h) else {
            crate::process::set_last_error(6);
            return 0;
        };
        f.clone()
    };
    let fd = std::os::unix::io::AsRawFd::as_raw_fd(&*lock(&f));
    if libc::flock(fd, libc::LOCK_UN) == 0 {
        1
    } else {
        crate::process::set_last_error(33);
        0
    }
}

pub(crate) fn disk_free(path: &str) -> Option<(u64, u64, u64)> {
    let linux = crate::paths::to_linux(path);
    let text = linux.to_string_lossy().into_owned();
    let c = std::ffi::CString::new(text).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let fragment = if s.f_frsize != 0 {
        s.f_frsize
    } else {
        s.f_bsize
    };
    Some((
        s.f_bavail as u64 * fragment as u64,
        s.f_blocks as u64 * fragment as u64,
        s.f_bfree as u64 * fragment as u64,
    ))
}

pub unsafe extern "win64" fn get_disk_free_space_ex_a(
    path: *const u8,
    available: *mut i64,
    total: *mut i64,
    free: *mut i64,
) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    get_disk_free_space_ex_str(&crate::dlls::cstr(path), available, total, free)
}
/// Corps commun de `get_disk_free_space_ex_a` et `get_disk_free_space_ex_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn get_disk_free_space_ex_str(
    path: &str,
    available: *mut i64,
    total: *mut i64,
    free: *mut i64,
) -> i32 {
    match disk_free(path) {
        Some((a, t, f)) => {
            if !available.is_null() {
                *available = a as i64;
            }
            if !total.is_null() {
                *total = t as i64;
            }
            if !free.is_null() {
                *free = f as i64;
            }
            1
        }
        None => {
            crate::process::set_last_error(3);
            0
        }
    }
}

pub unsafe extern "win64" fn get_disk_free_space_ex_w(
    path: *const u16,
    available: *mut i64,
    total: *mut i64,
    free: *mut i64,
) -> i32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    get_disk_free_space_ex_str(&s.to_string_lossy(), available, total, free)
}

unsafe fn write_volume_info_a(
    volume: &crate::volumeinfo::Volume,
    label: *mut u8,
    label_size: u32,
    serial: *mut u32,
    max_component: *mut u32,
    fs_flags: *mut u32,
    fs_name: *mut u8,
    fs_size: u32,
) {
    if !label.is_null() {
        let _ = write_a_text(&volume.label, label, label_size);
    }
    if !serial.is_null() {
        *serial = volume.serial;
    }
    if !max_component.is_null() {
        *max_component = 255;
    }
    if !fs_flags.is_null() {
        *fs_flags = volume.flags;
    }
    if !fs_name.is_null() {
        let _ = write_a_text(&volume.fs, fs_name, fs_size);
    }
}

/// Volume du dossier courant (GetVolumeInformation avec une racine NULL).
/// Winlux n'a qu'un volume par lettre : le dossier courant lui-même suffit
/// à savoir s'il existe.
fn volume_of_current_directory() -> std::path::PathBuf {
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("/"))
}

pub unsafe extern "win64" fn get_volume_information_a(
    root: *const u8,
    label: *mut u8,
    label_size: u32,
    serial: *mut u32,
    max_component: *mut u32,
    flags: *mut u32,
    fs: *mut u8,
    fs_size: u32,
) -> i32 {
    // NULL : racine du dossier courant, comme le documente GetVolumeInformation
    // (l'extracteur IExpress des vcredist 2005 l'appelle ainsi).
    let p = if root.is_null() {
        volume_of_current_directory()
    } else {
        crate::paths::to_linux(&crate::dlls::cstr(root))
    };
    if !p.exists() {
        crate::process::set_last_error(3);
        return 0;
    }
    let volume = crate::volumeinfo::for_path(&p);
    write_volume_info_a(
        &volume,
        label,
        label_size,
        serial,
        max_component,
        flags,
        fs,
        fs_size,
    );
    1
}

pub unsafe extern "win64" fn get_volume_information_w(
    root: *const u16,
    label: *mut u16,
    label_size: u32,
    serial: *mut u32,
    max_component: *mut u32,
    flags: *mut u32,
    fs: *mut u16,
    fs_size: u32,
) -> i32 {
    let p = if root.is_null() {
        volume_of_current_directory()
    } else {
        let s = match cstring_from_wide(root) {
            Ok(s) => s,
            Err(e) => {
                crate::process::set_last_error(e);
                return 0;
            }
        };
        crate::paths::to_linux(&s.to_string_lossy())
    };
    if !p.exists() {
        crate::process::set_last_error(3);
        return 0;
    }
    let volume = crate::volumeinfo::for_path(&p);
    if !label.is_null() {
        let _ = write_w_text(&volume.label, label, label_size);
    }
    if !serial.is_null() {
        *serial = volume.serial;
    }
    if !max_component.is_null() {
        *max_component = 255;
    }
    if !flags.is_null() {
        *flags = volume.flags;
    }
    if !fs.is_null() {
        let _ = write_w_text(&volume.fs, fs, fs_size);
    }
    1
}

pub unsafe extern "win64" fn get_drive_type_a(root: *const u8) -> u32 {
    if root.is_null() {
        crate::process::set_last_error(87);
        return 1;
    }
    crate::mounts::drive_type((*root as char).to_ascii_uppercase()).unwrap_or(3)
}
pub unsafe extern "win64" fn get_drive_type_w(root: *const u16) -> u32 {
    if root.is_null() {
        crate::process::set_last_error(87);
        return 1;
    }
    let c = char::from_u32(*root as u32).unwrap_or('C');
    crate::mounts::drive_type(c.to_ascii_uppercase()).unwrap_or(3)
}

fn move_file_ex_impl(src: &str, dst: &str, flags: u32) -> i32 {
    let r = move_file_ex_inner(src, dst, flags);
    crate::trace!(
        "MoveFileEx({src} -> {dst}, {flags:#x}) = {r} (erreur {})",
        if r == 0 {
            crate::process::last_error()
        } else {
            0
        }
    );
    r
}

fn move_file_ex_inner(src: &str, dst: &str, flags: u32) -> i32 {
    let s = crate::paths::to_linux(src);
    let d = crate::paths::to_linux(dst);
    if d.exists() {
        if flags & 0x1 == 0 {
            // Sans MOVEFILE_REPLACE_EXISTING, Windows refuse (183) : rename(2)
            // écraserait silencieusement la destination.
            crate::process::set_last_error(183);
            return 0;
        }
        let _ = std::fs::remove_file(&d);
    }
    match std::fs::rename(&s, &d) {
        Ok(()) => 1,
        Err(_) if flags & 0x2 != 0 => match copy_keeping_write_time(&s, &d) {
            Ok(_) => {
                let _ = std::fs::remove_file(&s);
                1
            }
            Err(e) => {
                crate::process::set_last_error(two_paths_error_code(&e, &s, &d));
                0
            }
        },
        Err(e) => {
            crate::process::set_last_error(two_paths_error_code(&e, &s, &d));
            0
        }
    }
}

pub unsafe extern "win64" fn move_file_ex_a(src: *const u8, dst: *const u8, flags: u32) -> i32 {
    if src.is_null() || dst.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    move_file_ex_impl(&crate::dlls::cstr(src), &crate::dlls::cstr(dst), flags)
}

pub unsafe extern "win64" fn move_file_ex_w(src: *const u16, dst: *const u16, flags: u32) -> i32 {
    let s = match cstring_from_wide(src) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let d = match cstring_from_wide(dst) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    move_file_ex_impl(&s.to_string_lossy(), &d.to_string_lossy(), flags)
}

/// ExitProcess : la pile est d'abord réalignée sur 16 octets. Certains
/// chargeurs de programmes compressés l'appellent avec une pile décalée ;
/// le code Rust y range des registres XMM par movaps et la fin du programme
/// devenait un plantage (Rufus 4.6 portable, #1059).
#[unsafe(naked)]
pub extern "win64" fn exit_process(_code: u32) -> ! {
    core::arch::naked_asm!(
        "and rsp, -16",
        "sub rsp, 0x20",
        "call {inner}",
        "ud2",
        inner = sym exit_process_aligned,
    )
}

extern "win64" fn exit_process_aligned(code: u32) -> ! {
    flush_and_exit(code as i32)
}
pub extern "win64" fn get_command_line_a() -> usize {
    crate::process::PROCESS
        .get()
        .map(|p| p.command_line_a.as_ptr() as usize)
        .unwrap_or(0)
}
pub extern "win64" fn get_command_line_w() -> usize {
    crate::process::PROCESS
        .get()
        .map(|p| p.command_line_w.as_ptr() as usize)
        .unwrap_or(0)
}
pub unsafe extern "win64" fn get_module_handle_a(name: *const u8) -> usize {
    if name.is_null() {
        return crate::loader::main_module().map(|m| m.base).unwrap_or(0);
    }
    get_module_handle_str(&crate::dlls::cstr(name))
}
/// Redistribuable dont la vraie DLL passe avant la nôtre (`prefers_real_file` :
/// msvcp110 à msvcp140…), présente sur le disque mais pas encore chargée :
/// GetModuleHandle doit rendre NULL, comme Windows, et non notre DLL
/// intégrée. LoadLibrary chargera ensuite la vraie ; un GetProcAddress sur
/// notre handle ne trouvait pas ses exports propres (erreur 127, #1729).
fn real_file_not_loaded(name: &str) -> bool {
    if name.is_empty() || !crate::dlls::prefers_real_file(&crate::dlls::normalize(name)) {
        return false;
    }
    if crate::loader::find_module_by_name(name).is_some() {
        return false;
    }
    let importer = crate::loader::main_module()
        .map(|m| m.path)
        .unwrap_or_else(|| crate::paths::to_linux("C:\\Windows\\System32\\winlux.exe"));
    crate::loader::find_dll_file(name, &importer).is_some()
}
/// Corps commun de `get_module_handle_a` et `get_module_handle_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn get_module_handle_str(name: &str) -> usize {
    if real_file_not_loaded(name) {
        crate::process::set_last_error(126);
        return 0;
    }
    match crate::dlls::module_handle(name) {
        Some(h) => h,
        None => {
            // ERROR_MOD_NOT_FOUND, comme GetModuleHandleEx et LoadLibrary :
            // sans code, le programme relisait celui d'un appel précédent,
            // parfois 0, et HRESULT_FROM_WIN32 en faisait un succès (#2113).
            crate::process::set_last_error(126);
            0
        }
    }
}
pub unsafe extern "win64" fn get_module_handle_w(name: *const u16) -> usize {
    if name.is_null() {
        return get_module_handle_a(std::ptr::null());
    }
    let s = match cstring_from_wide(name) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    get_module_handle_str(&s.to_string_lossy())
}
pub unsafe extern "win64" fn get_proc_address(module: usize, name: *const u8) -> usize {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let by_ordinal = (name as usize) <= 0xffff;
    if let Some(dll) = crate::dlls::builtin_by_handle(module) {
        if by_ordinal {
            let symbol = format!("#{}", name as usize);
            if let Some(a) = crate::dlls::lookup(dll, &symbol) {
                crate::thunks::api_trace_lookup(dll, &symbol, true);
                return crate::thunks::api_export(dll, &symbol, a);
            }
            crate::thunks::api_trace_missing(dll, &symbol);
            crate::process::set_last_error(127);
            return 0;
        }
        let symbol = crate::dlls::cstr(name);
        // kernel32.dll n'exporte ni les fonctions propres à KernelBase, ni
        // celles de psapi, advapi32 ou ntdll rangées dans sa table (#521).
        let found = if dll == "kernel32" {
            crate::dlls::kernel32_proc(&symbol, module == crate::dlls::kernelbase_handle())
        } else {
            crate::dlls::lookup(dll, &symbol)
        };
        return match found {
            Some(a) => {
                crate::thunks::api_trace_lookup(dll, &symbol, true);
                crate::thunks::api_export(dll, &symbol, a)
            }
            None => {
                crate::trace!("GetProcAddress: {dll}!{symbol} non disponible");
                crate::thunks::api_trace_missing(dll, &symbol);
                if let Some(stub) = crate::thunks::getproc_stub(dll, &symbol) {
                    return stub;
                }
                crate::process::set_last_error(127);
                0
            }
        };
    }
    let Some(m) = crate::loader::find_module_by_addr(module).filter(|m| m.base == module) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let symbol = if by_ordinal {
        format!("#{}", name as usize)
    } else {
        crate::dlls::cstr(name)
    };
    let found = if by_ordinal {
        crate::loader::export_by_ordinal(&m, name as usize as u32)
    } else {
        crate::loader::export_by_name(&m, &symbol)
    };
    // Avec WINLUX_APITRACE : le nom demandé à une DLL du programme (pas
    // seulement aux DLL intégrées), pour savoir ce qu'un module attend
    // d'une autre (#653 : conpty.node et le conpty.dll de VSCodium).
    crate::thunks::api_trace_lookup(&m.name, &symbol, found.is_some());
    found.unwrap_or_else(|| {
        crate::process::set_last_error(127);
        0
    })
}
pub unsafe extern "win64" fn load_library_a(name: *const u8) -> usize {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    load_library_str(&crate::dlls::cstr(name))
}
/// Programme qui charge lui-même OpenGL, Vulkan ou Direct3D (SDL lié en
/// statique, comme Xonotic) : il dessine sa fenêtre, qui reste donc à
/// l'échelle 1, comme pour un import direct de ces DLL (#1421). SDL charge
/// opengl32 avant de créer sa fenêtre.
fn note_renders_itself(name: &str) {
    let base = name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    let base = if base.contains('.') {
        base
    } else {
        format!("{base}.dll")
    };
    if crate::dlls::gui_x11::renders_itself(&[base]) {
        crate::dlls::gui_x11::RENDERS_ITSELF.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}
/// Corps commun de `load_library_a` et `load_library_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn load_library_str(name: &str) -> usize {
    let n = name;
    if n.is_empty() {
        crate::process::set_last_error(87);
        return 0;
    }
    note_renders_itself(n);
    if super::atlthunk::hidden_for_x86(n) {
        crate::log_info!(
            "loader",
            "LoadLibrary {n} : cachée aux programmes x86 (126)"
        );
        crate::process::set_last_error(126);
        return 0;
    }
    let real_first = crate::dlls::prefers_real_file(&crate::dlls::normalize(n))
        && crate::loader::main_module()
            .is_some_and(|m| crate::loader::find_dll_file(n, &m.path).is_some());
    if let Some(h) = crate::dlls::module_handle(n).filter(|_| !real_first) {
        // Une DLL réelle libérée par FreeLibrary (DLL_PROCESS_DETACH déjà
        // reçu) puis rechargée : Windows la reprojette et rappelle son
        // DllMain ; ses objets globaux C++ détruits sont reconstruits.
        let reattach = {
            let mut mods = crate::loader::MODULES.lock().unwrap();
            mods.iter_mut().find(|m| m.base == h).and_then(|m| {
                m.refcount = m.refcount.saturating_add(1);
                (!m.initialized).then(|| m.clone())
            })
        };
        if let Some(m) = reattach {
            if !initialize_with_dependencies(&m, &[]) {
                crate::process::set_last_error(1114);
                return 0;
            }
        }
        return h;
    }
    let Some(importer) = crate::loader::main_module() else {
        crate::process::set_last_error(126);
        return 0;
    };
    let Some(path) = crate::loader::find_dll_file(n, &importer.path) else {
        // Nommée sous WINLUX_TRACE : la trace d'API x86 ne montre que le
        // pointeur, et la CRT de l'install.exe de VC 2008 en charge une
        // qui manque avant de s'arrêter sur R6009 (#1111).
        crate::log_info!("loader", "LoadLibrary {n} : introuvable (126)");
        crate::process::set_last_error(126);
        return 0;
    };
    let before: Vec<usize> = crate::loader::MODULES
        .lock()
        .unwrap()
        .iter()
        .map(|m| m.base)
        .collect();
    match crate::loader::load(&path, false) {
        Ok(m) => {
            if initialize_with_dependencies(&m, &before) {
                m.base
            } else {
                crate::log_warn!(
                    "loader",
                    "LoadLibrary {} : DllMain ou une dépendance a refusé l'initialisation (1114)",
                    path.display()
                );
                crate::process::set_last_error(1114);
                0
            }
        }
        Err(e) => {
            // La raison était perdue : seul le code 126 remontait (Spotify,
            // #1809). Elle va au journal, comme les imports manquants.
            crate::log_warn!("loader", "LoadLibrary {} : {e} (126)", path.display());
            crate::process::set_last_error(126);
            0
        }
    }
}
/// DllMain (et rappels TLS) de `m` et des DLL réelles que son chargement a
/// amenées, dépendances d'abord, comme le chargeur de Windows. Sans cela, une
/// DLL chargée seulement comme dépendance d'un LoadLibrary n'était jamais
/// initialisée : ses objets globaux C++ restaient à zéro. C'était le
/// plantage d'Audacity au premier lancement (#691) : la clé de
/// ProjectCloudExtension, globale de lib-cloud-audiocom.dll amenée par
/// mod-cloud-audiocom.dll, valait 0 et désignait un autre objet du projet.
fn initialize_with_dependencies(m: &crate::loader::Module, before: &[usize]) -> bool {
    let pending: Vec<crate::loader::Module> = crate::loader::MODULES
        .lock()
        .unwrap()
        .iter()
        .filter(|x| x.base != m.base && !x.initialized && x.refcount > 0)
        .filter(|x| !before.is_empty() && !before.contains(&x.base))
        .cloned()
        .collect();
    for dep in dependency_order(m, &pending) {
        if !crate::process::initialize_dynamic_module(dep) {
            crate::trace!(
                "DllMain de {} (dépendance de {}) a échoué",
                dep.name,
                m.name
            );
            return false;
        }
    }
    crate::process::initialize_dynamic_module(m)
}

/// Ordre d'initialisation des dépendances `pending` de `m` : chacune après
/// les DLL qu'elle importe, comme le chargeur de Windows (parcours en
/// profondeur des imports, suffixe). L'ordre de projection ne suffit pas :
/// steamui.dll importe tier0_s64.dll puis vstdlib_s64.dll, qui importe
/// aussi tier0 ; à rebours de la projection, vstdlib passait avant tier0 et
/// son DllMain lisait une variable de tier0 encore à zéro (#1584). Les DLL
/// qu'aucun import n'atteint (transferts, chargements faits par un DllMain)
/// restent dans l'ordre inverse de leur projection.
pub(crate) fn dependency_order<'a>(
    m: &crate::loader::Module,
    pending: &'a [crate::loader::Module],
) -> Vec<&'a crate::loader::Module> {
    let names: Vec<String> = pending.iter().map(|x| x.name.clone()).collect();
    init_order(&m.import_names(), &names, &|i| pending[i].import_names())
        .into_iter()
        .map(|i| &pending[i])
        .collect()
}

/// Cœur de `dependency_order`, sur les noms : `roots` = imports du module
/// chargé, `names[i]` = nom de la i-ème DLL à initialiser (dans l'ordre de
/// projection), `imports(i)` = ses imports. Rend les indices dans l'ordre
/// des DllMain.
fn init_order(
    roots: &[String],
    names: &[String],
    imports: &dyn Fn(usize) -> Vec<String>,
) -> Vec<usize> {
    let keys: Vec<String> = names.iter().map(|n| crate::dlls::normalize(n)).collect();
    let find = |name: &str| {
        let n = crate::dlls::normalize(name);
        keys.iter().position(|k| *k == n)
    };
    let mut seen = vec![false; names.len()];
    let mut order = Vec::with_capacity(names.len());
    // Pile explicite (pas de récursion) : (indice, imports déjà parcourus).
    let visit = |start: usize, seen: &mut Vec<bool>, order: &mut Vec<usize>| {
        if seen[start] {
            return;
        }
        seen[start] = true;
        let mut stack: Vec<(usize, Vec<usize>)> = Vec::new();
        // À rebours : `pop` rend alors les imports dans leur ordre.
        let deps =
            |i: usize| -> Vec<usize> { imports(i).iter().rev().filter_map(|n| find(n)).collect() };
        stack.push((start, deps(start)));
        while let Some((i, todo)) = stack.last_mut() {
            if let Some(j) = todo.pop() {
                if !seen[j] {
                    seen[j] = true;
                    let d = deps(j);
                    stack.push((j, d));
                }
            } else {
                order.push(*i);
                stack.pop();
            }
        }
    };
    for name in roots {
        if let Some(j) = find(name) {
            visit(j, &mut seen, &mut order);
        }
    }
    for j in (0..names.len()).rev() {
        visit(j, &mut seen, &mut order);
    }
    order
}
pub unsafe extern "win64" fn load_library_w(name: *const u16) -> usize {
    let s = match cstring_from_wide(name) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    load_library_str(&s.to_string_lossy())
}
pub unsafe extern "win64" fn load_library_ex_a(name: *const u8, file: usize, flags: u32) -> usize {
    let h = load_library_ex_inner(name, file, flags);
    if h == 0 && !name.is_null() {
        crate::trace!(
            "LoadLibraryEx({}, 0x{flags:x}) : échec {}",
            crate::dlls::cstr(name),
            crate::process::last_error()
        );
    }
    h
}
unsafe fn load_library_ex_inner(name: *const u8, file: usize, flags: u32) -> usize {
    if name.is_null() || file != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let value = crate::dlls::cstr(name);
    if value.is_empty() {
        crate::process::set_last_error(87);
        return 0;
    }
    // Nom et drapeaux demandés, pour WINLUX_TRACE=1 (#1019).
    crate::trace!("LoadLibraryEx({value}, 0x{flags:x})");
    // LOAD_IGNORE_CODE_AUTHZ_LEVEL : sans effet.
    let flags = flags & !0x10;
    if flags == 0 {
        return load_library_a(name);
    }
    // LOAD_LIBRARY_AS_DATAFILE(_EXCLUSIVE) et LOAD_LIBRARY_AS_IMAGE_RESOURCE :
    // ressources seulement (mscorrc.dll de .NET, fichiers .mui, icônes).
    const AS_DATA: u32 = 0x2 | 0x20 | 0x40;
    if flags & AS_DATA != 0 {
        return load_as_data(&value, flags);
    }
    // DONT_RESOLVE_DLL_REFERENCES : image projetée sans imports ni DllMain,
    // mais vue comme un module (GetModuleFileName, ressources). Le
    // lanceur CEF de Spotify charge ainsi Spotify.dll pour vérifier son
    // emplacement et sa signature avant le vrai chargement (#1809).
    if flags & 0x1 != 0 {
        return load_as_data(&value, 0);
    }
    // Never execute DLL entry points for resource/data-only loading requests.
    // Signature flags are not supported; return an error rather than
    // searching an unsafe fallback path. 0x400 = AddDllDirectory dirs.
    const SEARCH: u32 = 0x100 | 0x200 | 0x400 | 0x800 | 0x1000;
    if flags & !(SEARCH | 8) != 0 {
        crate::process::set_last_error(50);
        return 0;
    }
    if flags & 8 != 0 && flags & SEARCH != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let mut directories = Vec::new();
    if flags & (8 | 0x100) != 0 {
        // Converti seulement ici, où le nom doit être un chemin absolu : un
        // simple nom de DLL (« api-ms-win-core-synch-l1-2-0 » demandé par la
        // CRT avec LOAD_LIBRARY_SEARCH_SYSTEM32) devenait un chemin relatif
        // au dossier courant. Lancé depuis le Bureau, claude.exe attendait
        // alors l'autorisation « fichiers personnels » avant même son main
        // (#1019).
        let is_path = value.contains(['\\', '/']) || value.as_bytes().get(1) == Some(&b':');
        let path = is_path.then(|| crate::paths::to_linux(&value));
        match path {
            Some(path) if path.is_absolute() => {
                if let Some(parent) = path.parent() {
                    directories.push(parent.to_path_buf());
                }
            }
            // LOAD_WITH_ALTERED_SEARCH_PATH avec un simple nom : recherche
            // standard, comme Windows.
            None if flags & 0x100 == 0 => {}
            _ => {
                crate::process::set_last_error(87);
                return 0;
            }
        }
    }
    if flags & (8 | 0x200 | 0x1000) != 0 {
        if let Some(module) = crate::loader::main_module() {
            if let Some(parent) = module.path.parent() {
                directories.push(parent.to_path_buf());
            }
        }
    }
    if flags & (0x400 | 0x1000) != 0 {
        directories.extend(crate::loader::user_dll_directories());
    }
    if flags & (8 | 0x800 | 0x1000) != 0 {
        directories.push(crate::paths::to_linux("C:\\Windows\\System32"));
    }
    crate::loader::with_dll_search(directories, || load_library_a(name))
}
/// LoadLibraryEx en mode données : l'image est projetée en lecture seule,
/// sans imports ni DllMain ; le handle porte le bit 1 (fichier de données)
/// ou 2 (image de ressources) et sert aux fonctions de ressources.
fn load_as_data(value: &str, flags: u32) -> usize {
    // Une DLL déjà chargée normalement est renvoyée telle quelle.
    if let Some(h) = crate::dlls::module_handle(value) {
        crate::loader::increment_ref(h);
        return h;
    }
    let importer = crate::loader::main_module()
        .map(|m| m.path)
        .unwrap_or_else(|| crate::paths::to_linux("C:\\Windows\\System32\\winlux.exe"));
    let path = crate::loader::find_dll_file(value, &importer).or_else(|| {
        let system = crate::paths::to_linux("C:\\Windows\\System32");
        crate::loader::with_dll_search(vec![system], || {
            crate::loader::find_dll_file(value, &importer)
        })
    });
    let Some(path) = path else {
        crate::process::set_last_error(2);
        return 0;
    };
    // 0 : DONT_RESOLVE_DLL_REFERENCES, handle sans marque, comme une base
    // d'image ordinaire.
    let tag = if flags == 0 {
        0
    } else if flags & 0x20 != 0 {
        2
    } else {
        1
    };
    match crate::loader::load_data(&path, tag) {
        Ok(handle) => handle,
        Err(error) => {
            crate::trace!("LoadLibraryEx (données) {} : {error}", path.display());
            crate::process::set_last_error(193);
            0
        }
    }
}
pub unsafe extern "win64" fn load_library_ex_w(name: *const u16, file: usize, flags: u32) -> usize {
    let name = match cstring_from_wide(name) {
        Ok(value) => value,
        Err(error) => {
            crate::process::set_last_error(error);
            return 0;
        }
    };
    let h = load_library_ex_a(name.as_ptr().cast(), file, flags);
    crate::thunks::api_trace_load(&name.to_string_lossy(), flags, h);
    h
}
pub extern "win64" fn free_library(module: usize) -> i32 {
    if module & crate::loader::DATA_HANDLE_BITS != 0 {
        if crate::loader::free_data(module).is_some() {
            return 1;
        }
        crate::process::set_last_error(6);
        return 0;
    }
    if crate::dlls::builtin_by_handle(module).is_some() {
        return 1;
    }
    // Image DONT_RESOLVE_DLL_REFERENCES : handle sans marque (#1809).
    if crate::loader::data_image(module).is_some_and(|m| m.base == module)
        && crate::loader::free_data(module).is_some()
    {
        return 1;
    }
    if module == crate::loader::main_module().map(|m| m.base).unwrap_or(0) {
        crate::process::set_last_error(5);
        return 0;
    }
    // Le compteur est décrémenté sous MODULES, mais DllMain(DLL_PROCESS_DETACH)
    // est appelé verrou relâché : il peut lui-même charger ou libérer des
    // modules, ou créer des threads qui lisent la liste.
    let (last, detach) = {
        let mut mods = crate::loader::MODULES.lock().unwrap();
        let Some(m) = mods.iter_mut().find(|m| m.base == module) else {
            crate::process::set_last_error(6);
            return 0;
        };
        if m.refcount == 0 {
            crate::process::set_last_error(5);
            return 0;
        }
        // Module épinglé (GET_MODULE_HANDLE_EX_FLAG_PIN) : jamais déchargé.
        if m.refcount == u32::MAX {
            return 1;
        }
        m.refcount -= 1;
        let detach = if m.refcount == 0 && m.initialized {
            m.initialized = false;
            m.entry().map(|entry| (entry, m.base))
        } else {
            None
        };
        (m.refcount == 0, detach)
    };
    if let Some((entry, base)) = detach {
        // DllMain x86 ou x64 (#232).
        let _ = crate::process::call_dllmain(entry, base, 0, 0);
    }
    if last {
        // Vrai déchargement (#24) : rappels TLS et blocs TLS de chaque
        // thread, retrait de la liste, démappage, puis une référence de
        // moins sur chaque DLL que celle-ci importait. Un LoadLibrary pendant
        // DllMain a pu reprendre le module : il reste alors chargé.
        let still_unused = crate::loader::MODULES
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.base == module && m.refcount == 0);
        if still_unused {
            if let Some(m) = crate::loader::find_module_by_addr(module) {
                crate::process::release_module_tls(&m);
            }
            if crate::loader::unload(module).is_some() {
                for dep in crate::loader::take_dependencies(module) {
                    free_library(dep);
                }
            }
        }
    }
    1
}
pub extern "win64" fn get_current_process() -> usize {
    (-1isize) as usize
}
pub extern "win64" fn disable_thread_library_calls(module: usize) -> i32 {
    if crate::process::disable_thread_library_calls(module) {
        1
    } else {
        crate::process::set_last_error(6);
        0
    }
}
pub extern "win64" fn get_current_thread() -> usize {
    (-2isize) as usize
}
pub extern "win64" fn get_current_thread_id() -> u32 {
    let t = crate::process::teb();
    if t != 0 {
        unsafe { *((t + crate::process::TEB_TID) as *const usize) as u32 }
    } else {
        unsafe { libc::syscall(libc::SYS_gettid) as u32 }
    }
}
pub unsafe extern "win64" fn get_system_info(out: *mut SystemInfo) {
    if out.is_null() {
        crate::process::set_last_error(87);
        return;
    }
    let n = std::thread::available_parallelism()
        .map(|x| x.get())
        .unwrap_or(1)
        .max(1);
    let mask = if n >= usize::BITS as usize {
        usize::MAX
    } else {
        (1usize << n) - 1
    };
    std::ptr::write(
        out,
        SystemInfo {
            processor_architecture: 9,
            reserved: 0,
            page_size: 4096,
            minimum_application_address: 0x10000usize as *mut c_void,
            maximum_application_address: 0x0000_7fff_ffff_efffu64 as usize as *mut c_void,
            active_processor_mask: mask,
            number_of_processors: n as u32,
            processor_type: 586,
            allocation_granularity: 65536,
            processor_level: 6,
            processor_revision: 0x3a09,
        },
    );
}
pub unsafe extern "win64" fn get_native_system_info(out: *mut SystemInfo) {
    get_system_info(out)
}
pub(crate) fn filetime_now() -> u64 {
    const EPOCH: u64 = 116_444_736_000_000_000;
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    EPOCH
        .saturating_add(d.as_secs().saturating_mul(10_000_000))
        .saturating_add((d.subsec_nanos() / 100) as u64)
}
pub unsafe extern "win64" fn get_system_time_as_file_time(out: *mut u64) {
    if out.is_null() {
        crate::process::set_last_error(87);
        return;
    }
    *out = filetime_now()
}
pub unsafe extern "win64" fn get_local_time(out: *mut SystemTime) {
    if out.is_null() {
        crate::process::set_last_error(87);
        return;
    }
    let seconds = libc::time(std::ptr::null_mut());
    let mut local: libc::tm = std::mem::zeroed();
    if seconds == (-1 as libc::time_t) || libc::localtime_r(&seconds, &mut local).is_null() {
        crate::process::set_last_error(31);
        return;
    }
    std::ptr::write(
        out,
        SystemTime {
            year: (local.tm_year + 1900).clamp(0, u16::MAX as i32) as u16,
            month: (local.tm_mon + 1).clamp(0, u16::MAX as i32) as u16,
            day_of_week: local.tm_wday.clamp(0, u16::MAX as i32) as u16,
            day: local.tm_mday.clamp(0, u16::MAX as i32) as u16,
            hour: local.tm_hour.clamp(0, u16::MAX as i32) as u16,
            minute: local.tm_min.clamp(0, u16::MAX as i32) as u16,
            second: local.tm_sec.clamp(0, u16::MAX as i32) as u16,
            milliseconds: 0,
        },
    );
}
pub extern "win64" fn get_version() -> u32 {
    10u32 | (19045u32 << 16)
}
pub unsafe extern "win64" fn get_version_ex_a(info: *mut u8) -> i32 {
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let size = std::ptr::read_unaligned(info as *const u32);
    if size < 148 {
        crate::process::set_last_error(87);
        return 0;
    }
    std::ptr::write_unaligned(info.add(4) as *mut u32, 10);
    std::ptr::write_unaligned(info.add(8) as *mut u32, 0);
    std::ptr::write_unaligned(info.add(12) as *mut u32, 19045);
    std::ptr::write_unaligned(info.add(16) as *mut u32, 2);
    std::ptr::write_bytes(info.add(20), 0, 128);
    1
}
pub unsafe extern "win64" fn get_version_ex_w(info: *mut u16) -> i32 {
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let size = std::ptr::read_unaligned(info as *const u32);
    if size < 276 {
        crate::process::set_last_error(87);
        return 0;
    }
    std::ptr::write_unaligned(info.add(2) as *mut u32, 10);
    std::ptr::write_unaligned(info.add(4) as *mut u32, 0);
    std::ptr::write_unaligned(info.add(6) as *mut u32, 19045);
    std::ptr::write_unaligned(info.add(8) as *mut u32, 2);
    std::ptr::write_bytes(info.add(10), 0, 128);
    1
}
pub extern "win64" fn get_last_error() -> u32 {
    crate::process::last_error()
}
pub extern "win64" fn set_last_error(code: u32) {
    crate::process::set_last_error(code)
}
pub extern "win64" fn get_process_heap() -> usize {
    process_heap()
}
/// Diagnostic `WINLUX_HEAP_DIAG` (#2052, pour #1818) : `trace` journalise chaque
/// HeapAlloc et HeapFree (pointeur, taille) ; `nofree` garde les blocs
/// libérés au lieu de les rendre à glibc, dont `free` écrit ses chaînages
/// dans les 16 premiers octets du bloc. Les deux se combinent (`trace,nofree`).
/// Sert à établir en boîte noire qu'un programme se sert d'un objet après
/// l'avoir libéré, ce que le tas de Windows laisse souvent passer.
fn heap_diag() -> (bool, bool) {
    let d = heap_diag_all();
    (d.0, d.1)
}
/// `lfh` (#2067) : comme le tas à fragmentation réduite de Windows, un bloc
/// libéré de moins de 16 Kio est gardé par classe de taille (multiple de 16)
/// et rendu tel quel, contenu intact, au prochain HeapAlloc de la même
/// classe ; glibc, elle, réécrit le début du bloc en le libérant.
fn heap_lfh() -> bool {
    heap_diag_all().2
}
fn heap_diag_all() -> (bool, bool, bool) {
    static DIAG: OnceLock<(bool, bool, bool)> = OnceLock::new();
    *DIAG.get_or_init(|| heap_diag_parse(&std::env::var("WINLUX_HEAP_DIAG").unwrap_or_default()))
}
fn heap_diag_parse(v: &str) -> (bool, bool, bool) {
    let has = |w: &str| v.split(',').any(|x| x.trim() == w);
    (has("trace"), has("nofree"), has("lfh"))
}
/// `fill` (#2156) : un bloc rendu par HeapAlloc sans HEAP_ZERO_MEMORY, ou
/// la partie agrandie par HeapReAlloc, est rempli de [`HEAP_FILL_PATTERN`].
/// Un programme qui suit un pointeur lu dans un champ jamais initialisé
/// fait alors une faute avec ce motif dans le registre fautif (Acrobat,
/// #1818). Jamais actif par défaut.
fn heap_fill() -> bool {
    static FILL: OnceLock<bool> = OnceLock::new();
    *FILL.get_or_init(|| heap_fill_parse(&std::env::var("WINLUX_HEAP_DIAG").unwrap_or_default()))
}
fn heap_fill_parse(v: &str) -> bool {
    v.split(',').any(|x| x.trim() == "fill")
}
/// Motif de `WINLUX_HEAP_DIAG=fill` : quadmot non canonique, distinct de
/// celui de WINLUX_STACK_SCRUB (0xF1F15C2B…).
pub(crate) const HEAP_FILL_PATTERN: u64 = 0xF2F2_5A11_F2F2_5A11;
/// Remplit `len` octets à `p` du motif, dans l'ordre de la mémoire (petit
/// boutiste), y compris un reste de moins de 8 octets.
unsafe fn heap_fill_bytes(p: *mut u8, len: usize) {
    let pat = HEAP_FILL_PATTERN.to_le_bytes();
    for i in 0..len {
        *p.add(i) = pat[i % 8];
    }
}
const LFH_LIMIT: usize = 16 * 1024;
const LFH_PER_CLASS: usize = 4096;
fn lfh_class(size: usize) -> usize {
    size.max(1).div_ceil(16) * 16
}
static LFH_CACHE: OnceLock<Mutex<HashMap<usize, Vec<usize>>>> = OnceLock::new();
/// Bloc d'au moins `size` octets : un bloc libéré de la même classe s'il y
/// en a un (contenu intact), sinon un bloc neuf de la taille de la classe.
unsafe fn lfh_alloc(size: usize) -> *mut c_void {
    let class = lfh_class(size);
    if class <= LFH_LIMIT {
        let reused = lock(LFH_CACHE.get_or_init(|| Mutex::new(HashMap::new())))
            .get_mut(&class)
            .and_then(|v| v.pop());
        if let Some(p) = reused {
            return p as *mut c_void;
        }
        return libc::malloc(class);
    }
    libc::malloc(size.max(1))
}
/// Libère un bloc de `size` octets demandés : gardé pour sa classe, sans
/// toucher à son contenu, ou rendu à glibc au-delà de la limite.
unsafe fn lfh_free(p: *mut c_void, size: usize) {
    let class = lfh_class(size);
    if class <= LFH_LIMIT {
        let mut cache = lock(LFH_CACHE.get_or_init(|| Mutex::new(HashMap::new())));
        let v = cache.entry(class).or_default();
        if v.len() < LFH_PER_CLASS {
            v.push(p as usize);
            return;
        }
    }
    libc::free(p);
}
#[cfg(test)]
mod tests_diagnostic_tas {

    /// Une image déchargée ne laisse pas d'entrée périmée : GIMP chargeait
    /// une DLL dans la place d'une autre, et VirtualProtect suivait
    /// l'ancienne taille jusque dans un trou (ENOMEM).
    #[test]
    fn image_dechargee_retiree_de_la_table() {
        let a = 0x7e10_0000_0000usize;
        super::register_image(a, vec![0x20; 0x1c4]);
        super::register_image(a + 0xe0000, vec![0x02; 4]);
        {
            let maps = super::allocs();
            assert!(!maps.contains_key(&a), "entrée recouverte retirée");
            assert_eq!(maps.get(&(a + 0xe0000)).map(|r| r.size), Some(0x4000));
        }
        super::unregister_image(a + 0xe0000);
        assert!(!super::allocs().contains_key(&(a + 0xe0000)));
    }

    /// VirtualProtect(PAGE_EXECUTE_READWRITE) sur un bloc du tas, comme le
    /// pont UNO de LibreOffice pour ses trampolines : le code devient
    /// exécutable ; ôter l'écriture d'une page du tas reste refusé.
    #[test]
    fn virtual_protect_rend_le_tas_executable() {
        let mut bloc = vec![0u8; 3 * 4096].into_boxed_slice();
        let code = bloc.as_mut_ptr().wrapping_add(100);
        let instr = [0xB8u8, 0x2A, 0, 0, 0, 0xC3]; // mov eax, 42 ; ret
        unsafe {
            std::ptr::copy_nonoverlapping(instr.as_ptr(), code, instr.len());
            let mut old = 0u32;
            assert_eq!(super::virtual_protect(code.cast(), 40, 0x40, &mut old), 1);
            assert_eq!(old, 0x04);
            let f: extern "win64" fn() -> u32 = std::mem::transmute(code);
            assert_eq!(f(), 42);
            assert_eq!(super::virtual_protect(code.cast(), 40, 0x02, &mut old), 0);
            assert_eq!(super::virtual_protect(code.cast(), 40, 0x04, &mut old), 1);
            assert_eq!(old, 0x40);
        }
    }

    /// #524 : sur une page de code hors VirtualAlloc (comme le code de
    /// Winlux), l'ancienne protection rendue est PAGE_EXECUTE_READ, et la
    /// remettre est permis : la page reste exécutable après le correctif
    /// posé par un intercepteur.
    #[test]
    fn page_de_code_garde_l_execution_524() {
        unsafe {
            let p = libc::mmap(
                std::ptr::null_mut(),
                4096,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            ) as *mut u8;
            assert_ne!(p as isize, -1);
            let instr = [0xB8u8, 0x2A, 0, 0, 0, 0xC3]; // mov eax, 42 ; ret
            std::ptr::copy_nonoverlapping(instr.as_ptr(), p, instr.len());
            assert_eq!(
                libc::mprotect(p.cast(), 4096, libc::PROT_READ | libc::PROT_EXEC),
                0
            );
            let mut old = 0u32;
            assert_eq!(super::virtual_protect(p.cast(), 5, 0x40, &mut old), 1);
            assert_eq!(old, 0x20, "PAGE_EXECUTE_READ, pas PAGE_READWRITE");
            *p.add(1) = 0x2B; // mov eax, 43
            assert_eq!(super::virtual_protect(p.cast(), 5, old, &mut old), 1);
            assert_eq!(old, 0x40);
            let f: extern "win64" fn() -> u32 = std::mem::transmute(p);
            assert_eq!(f(), 43);
            let mut again = 0u32;
            assert_eq!(super::virtual_protect(p.cast(), 5, 0x20, &mut again), 1);
            assert_eq!(again, 0x20);
            libc::munmap(p.cast(), 4096);
        }
    }

    #[test]
    fn valeurs_de_winlux_heap_diag() {
        assert_eq!(super::heap_diag_parse(""), (false, false, false));
        assert_eq!(super::heap_diag_parse("trace"), (true, false, false));
        assert_eq!(super::heap_diag_parse("nofree"), (false, true, false));
        assert_eq!(super::heap_diag_parse("trace, nofree"), (true, true, false));
        assert_eq!(super::heap_diag_parse("lfh,trace"), (true, false, true));
        assert_eq!(super::heap_diag_parse("1"), (false, false, false));
    }

    /// #2067 : un bloc libéré revient, contenu intact, au HeapAlloc suivant
    /// de la même classe de taille.
    #[test]
    fn lfh_rend_le_bloc_libere_intact() {
        unsafe {
            let p = super::lfh_alloc(40) as *mut u64;
            *p = 0x1122_3344_5566_7788;
            *p.add(1) = 0x99;
            super::lfh_free(p as *mut _, 40);
            let q = super::lfh_alloc(33) as *mut u64;
            assert_eq!(q, p, "même classe (48) : même bloc");
            assert_eq!(*q, 0x1122_3344_5566_7788);
            assert_eq!(*q.add(1), 0x99);
            super::lfh_free(q as *mut _, 33);
            let big = super::lfh_alloc(20_000);
            assert!(!big.is_null());
            super::lfh_free(big, 20_000);
        }
        assert_eq!(super::lfh_class(0), 16);
        assert_eq!(super::lfh_class(17), 32);
    }

    /// WINLUX_HEAP_DIAG=fill (#2156) : motif reconnaissable, octet par
    /// octet, y compris un reste de moins de 8 octets.
    #[test]
    fn remplissage_du_tas() {
        assert!(super::heap_fill_parse("trace,fill"));
        assert!(!super::heap_fill_parse("trace,lfh"));
        assert!(!super::heap_fill_parse(""));
        let mut b = [0u8; 21];
        unsafe { super::heap_fill_bytes(b.as_mut_ptr(), 19) };
        let pat = super::HEAP_FILL_PATTERN.to_le_bytes();
        for (i, x) in b.iter().enumerate().take(19) {
            assert_eq!(*x, pat[i % 8]);
        }
        assert_eq!(&b[19..], &[0, 0]);
        assert_eq!(
            u64::from_le_bytes(b[8..16].try_into().unwrap()),
            0xF2F2_5A11_F2F2_5A11
        );
    }
}

pub unsafe extern "win64" fn heap_alloc(_heap: usize, flags: u32, size: usize) -> *mut c_void {
    let p = if super::tas_page::enabled() {
        // WINLUX_HEAP_DIAG=page (#2158) : bloc sur ses pages, page de garde.
        super::tas_page::alloc(size).unwrap_or_else(|| libc::malloc(size.max(1)))
    } else if heap_lfh() {
        lfh_alloc(size)
    } else if flags & 8 != 0 {
        // HEAP_ZERO_MEMORY : calloc rend des pages neuves déjà nulles pour
        // un gros bloc, sans les toucher. Un memset sur 4 Go engageait
        // toute la mémoire et prenait plusieurs secondes (#376).
        libc::calloc(1, size.max(1))
    } else {
        libc::malloc(size.max(1))
    };
    let deja_nul = flags & 8 != 0 && !super::tas_page::enabled() && !heap_lfh();
    if !p.is_null() {
        if flags & 8 != 0 {
            if !deja_nul {
                std::ptr::write_bytes(p, 0, size);
            }
        } else if heap_fill() {
            heap_fill_bytes(p as *mut u8, size);
        }
        lock(HEAP_ALLOCS.get_or_init(|| Mutex::new(HashMap::new())))
            .insert(p as usize, size.max(1));
    }
    if heap_diag().0 {
        crate::log::emit(
            crate::log::Level::Warn,
            "tas",
            &format_args!(
                "HeapAlloc({size}, drapeaux {flags:#x}) = {p:p} (fil {})",
                libc::syscall(libc::SYS_gettid)
            ),
        );
    }
    p
}
pub unsafe extern "win64" fn heap_realloc(
    _heap: usize,
    flags: u32,
    p: *mut c_void,
    size: usize,
) -> *mut c_void {
    if p.is_null() {
        return heap_alloc(0, flags, size);
    }
    if flags & 0x10 != 0 {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    }
    // Tout sous le verrou du tas : un HeapFree/HeapSize concurrent sur le
    // même bloc ne voit jamais l'ancien pointeur après le realloc.
    let mut allocations = lock(HEAP_ALLOCS.get_or_init(|| Mutex::new(HashMap::new())));
    let Some(old) = allocations.get(&(p as usize)).copied() else {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    };
    let (trace, nofree) = heap_diag();
    let q = if super::tas_page::enabled() {
        // Mode page (#2158) : nouveau bloc, l'ancien part en quarantaine
        // inaccessible ; une lecture par l'ancien pointeur fait une faute.
        let q = super::tas_page::alloc(size).unwrap_or_else(|| libc::malloc(size.max(1)));
        if !q.is_null() {
            std::ptr::copy_nonoverlapping(p as *const u8, q as *mut u8, old.min(size));
            if !super::tas_page::free(p) && !nofree {
                libc::free(p);
            }
        }
        q
    } else if heap_lfh() {
        // Mode lfh : nouveau bloc de la bonne classe, l'ancien est gardé
        // pour sa classe avec son contenu.
        let q = lfh_alloc(size);
        if !q.is_null() {
            std::ptr::copy_nonoverlapping(p as *const u8, q as *mut u8, old.min(size));
            lfh_free(p, old);
        }
        q
    } else if nofree {
        // WINLUX_HEAP_DIAG=nofree : l'ancien bloc reste intact.
        let q = libc::malloc(size.max(1));
        if !q.is_null() {
            std::ptr::copy_nonoverlapping(p as *const u8, q as *mut u8, old.min(size));
        }
        q
    } else {
        libc::realloc(p, size.max(1))
    };
    if trace {
        crate::log::emit(
            crate::log::Level::Warn,
            "tas",
            &format_args!(
                "HeapReAlloc({p:p}, {size}, drapeaux {flags:#x}) = {q:p} (fil {})",
                libc::syscall(libc::SYS_gettid)
            ),
        );
    }
    if q.is_null() {
        crate::process::set_last_error(8);
        return q;
    }
    allocations.remove(&(p as usize));
    allocations.insert(q as usize, size.max(1));
    if flags & 8 != 0 && size > old {
        std::ptr::write_bytes((q as *mut u8).add(old), 0, size - old);
    } else if heap_fill() && size > old {
        heap_fill_bytes((q as *mut u8).add(old), size - old);
    }
    q
}
pub unsafe extern "win64" fn heap_free(_heap: usize, _flags: u32, p: *mut c_void) -> i32 {
    if p.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let Some(old) =
        lock(HEAP_ALLOCS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&(p as usize))
    else {
        crate::process::set_last_error(87);
        return 0;
    };
    let (trace, nofree) = heap_diag();
    if trace {
        crate::log::emit(
            crate::log::Level::Warn,
            "tas",
            &format_args!("HeapFree({p:p}) (fil {})", libc::syscall(libc::SYS_gettid)),
        );
    }
    if super::tas_page::enabled() && super::tas_page::free(p) {
        // Mode page (#2158) : bloc rendu inaccessible, en quarantaine.
    } else if heap_lfh() {
        lfh_free(p, old);
    } else if !nofree {
        libc::free(p);
    }
    1
}
pub(crate) fn create_global_memory(
    size: usize,
    flags: u32,
) -> Option<(usize, Arc<Mutex<GlobalMemory>>)> {
    // Au moins un octet de capacité : le pointeur d'un bloc GMEM_FIXED sert
    // de handle et doit être unique même pour une taille nulle. Bloc obtenu
    // déjà nul (alloc_zeroed) : remplir de zéros un gros bloc engageait
    // toute sa mémoire (#376).
    let capacite = size.max(1);
    let disposition = std::alloc::Layout::array::<u8>(capacite).ok()?;
    // SAFETY : disposition de taille non nulle ; le bloc, alloué par
    // l'allocateur global avec cette disposition, est rendu au Vec avec la
    // même capacité, et ses `size` premiers octets sont initialisés (nuls).
    let bytes = unsafe {
        let p = std::alloc::alloc_zeroed(disposition);
        if p.is_null() {
            return None;
        }
        Vec::from_raw_parts(p, size, capacite)
    };
    // GMEM_FIXED (bit GMEM_MOVEABLE = 0x2 absent) : le handle est le
    // pointeur lui-même, utilisable directement et rendu tel quel par
    // GlobalLock. GMEM_MOVEABLE garde un numéro de handle opaque.
    let handle = if flags & 0x2 == 0 {
        bytes.as_ptr() as usize
    } else {
        next_handle()
    };
    let memory = Arc::new(Mutex::new(GlobalMemory {
        bytes,
        locks: 0,
        flags,
    }));
    lock(GLOBAL_MEMORY.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(handle, Arc::clone(&memory));
    Some((handle, memory))
}
pub(crate) fn lookup_global_memory(handle: usize) -> Option<Arc<Mutex<GlobalMemory>>> {
    lock(GLOBAL_MEMORY.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&handle)
        .cloned()
}
/// Handle d'un bloc GMEM_MOVEABLE à partir du pointeur que rend GlobalLock.
pub(crate) fn global_handle_of_pointer(ptr: usize) -> Option<usize> {
    lock(GLOBAL_MEMORY.get_or_init(|| Mutex::new(HashMap::new())))
        .iter()
        .find(|(_, m)| lock(m).bytes.as_ptr() as usize == ptr)
        .map(|(h, _)| *h)
}
pub(crate) fn free_global_memory(handle: usize) -> bool {
    lock(GLOBAL_MEMORY.get_or_init(|| Mutex::new(HashMap::new())))
        .remove(&handle)
        .is_some()
}
pub extern "win64" fn global_alloc(flags: u32, size: usize) -> usize {
    match create_global_memory(size, flags) {
        Some((handle, _)) => handle,
        None => {
            crate::process::set_last_error(8);
            0
        }
    }
}
pub extern "win64" fn global_realloc(handle: usize, size: usize, flags: u32) -> usize {
    let Some(memory) = lookup_global_memory(handle) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let mut memory_guard = lock(&memory);
    let old = memory_guard.bytes.len();
    if size > old && memory_guard.bytes.try_reserve_exact(size - old).is_err() {
        crate::process::set_last_error(8);
        return 0;
    }
    memory_guard.bytes.resize(size, 0);
    // GMEM_MODIFY (0x80) change seulement les attributs.
    if flags & 0x80 == 0 {
        memory_guard.flags = (memory_guard.flags & 0x2) | (flags & !0x2);
    }
    let fixed = memory_guard.flags & 0x2 == 0;
    let new_ptr = memory_guard.bytes.as_ptr() as usize;
    drop(memory_guard);
    if fixed && new_ptr != handle {
        // Bloc fixe déplacé : le nouveau pointeur devient le handle.
        let mut table = lock(GLOBAL_MEMORY.get_or_init(|| Mutex::new(HashMap::new())));
        table.remove(&handle);
        table.insert(new_ptr, memory);
        return new_ptr;
    }
    handle
}
pub extern "win64" fn global_lock(handle: usize) -> *mut c_void {
    let Some(memory) = lookup_global_memory(handle) else {
        crate::process::set_last_error(6);
        return std::ptr::null_mut();
    };
    let mut memory = lock(&memory);
    memory.locks = memory.locks.saturating_add(1);
    memory.bytes.as_mut_ptr().cast()
}
pub extern "win64" fn global_unlock(handle: usize) -> i32 {
    let Some(memory) = lookup_global_memory(handle) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let mut memory = lock(&memory);
    if memory.locks == 0 {
        crate::process::set_last_error(158);
        return 0;
    }
    memory.locks -= 1;
    crate::process::set_last_error(0);
    i32::from(memory.locks != 0)
}
pub extern "win64" fn global_size(handle: usize) -> usize {
    let Some(memory) = lookup_global_memory(handle) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let size = lock(&memory).bytes.len();
    size
}
pub extern "win64" fn global_flags(handle: usize) -> u32 {
    let Some(memory) = lookup_global_memory(handle) else {
        crate::process::set_last_error(6);
        return u32::MAX;
    };
    let memory = lock(&memory);
    (memory.flags & 0x7f00) | memory.locks.min(0xff)
}
pub extern "win64" fn global_free(handle: usize) -> usize {
    if handle == 0 {
        return 0;
    }
    if free_global_memory(handle) {
        0
    } else {
        crate::process::set_last_error(6);
        handle
    }
}
pub unsafe extern "win64" fn virtual_alloc(
    addr: *mut c_void,
    size: usize,
    _kind: u32,
    prot: u32,
) -> *mut c_void {
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_RESET: u32 = 0x80000;
    const MEM_WRITE_WATCH: u32 = 0x20_0000;
    const MEM_TOP_DOWN: u32 = 0x10_0000;
    const PAGE: usize = 4096;
    const GRANULARITY: usize = 65536;
    let prot = sans_drapeau_cfg(prot);
    // MEM_TOP_DOWN : la plus haute adresse libre. mmap sans adresse place
    // déjà ses projections du haut de l'espace vers le bas : le drapeau
    // est accepté et n'a rien d'autre à faire. Le runtime de GHC (Pandoc)
    // réserve ses mégablocs avec (#422).
    let _kind = _kind & !MEM_TOP_DOWN;
    // MEM_WRITE_WATCH : seulement avec MEM_RESERVE, comme Windows (#965).
    let watch = _kind & MEM_WRITE_WATCH != 0;
    if watch && _kind & MEM_RESERVE == 0 {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    }
    let _kind = _kind & !MEM_WRITE_WATCH;
    if size == 0
        || !valid_win_prot(prot)
        || _kind & !(MEM_COMMIT | MEM_RESERVE | MEM_RESET) != 0
        || _kind & (MEM_COMMIT | MEM_RESERVE | MEM_RESET) == 0
        || (_kind & MEM_RESET != 0 && _kind != MEM_RESET)
    {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    }
    let Some(request_end) = (addr as usize).checked_add(size) else {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    };
    if _kind == MEM_RESET {
        let Some(end0) = request_end.checked_add(PAGE - 1) else {
            crate::process::set_last_error(87);
            return std::ptr::null_mut();
        };
        let base = addr as usize & !(PAGE - 1);
        let end = end0 & !(PAGE - 1);
        let mut maps = allocs();
        let Some((&region_base, _r)) = maps
            .iter_mut()
            .find(|(b, r)| r.kind == 0x20000 && base >= **b && end <= **b + r.size)
        else {
            crate::process::set_last_error(487);
            return std::ptr::null_mut();
        };
        if libc::madvise(base as *mut _, end - base, libc::MADV_DONTNEED) != 0 {
            crate::process::set_last_error(8);
            return std::ptr::null_mut();
        }
        let _ = region_base;
        return base as *mut c_void;
    }
    if _kind & MEM_RESERVE == 0 {
        if addr.is_null() {
            return virtual_alloc(std::ptr::null_mut(), size, MEM_RESERVE | MEM_COMMIT, prot);
        }
        let Some(page_end0) = request_end.checked_add(PAGE - 1) else {
            crate::process::set_last_error(87);
            return std::ptr::null_mut();
        };
        let page_base = addr as usize & !(PAGE - 1);
        let page_end = page_end0 & !(PAGE - 1);
        let mut maps = allocs();
        let Some((&region_base, r)) = maps
            .iter_mut()
            .find(|(b, r)| r.kind == 0x20000 && page_base >= **b && page_end <= **b + r.size)
        else {
            drop(maps);
            // Pages d'une vue MapViewOfFile(Ex) d'une section SEC_RESERVE :
            // Windows les valide par VirtualAlloc(MEM_COMMIT). Le memfd
            // fournit déjà les pages ; on pose la protection (#665).
            return match crate::dlls::mmap::protect_view_pages(
                page_base,
                page_end,
                prot,
                win_prot(prot),
            ) {
                Some(Ok(_)) => page_base as *mut c_void,
                Some(Err(code)) => {
                    crate::process::set_last_error(code);
                    std::ptr::null_mut()
                }
                None => {
                    crate::process::set_last_error(487);
                    std::ptr::null_mut()
                }
            };
        };
        let start = (page_base - region_base) / PAGE;
        let count = (page_end - page_base) / PAGE;
        if libc::mprotect(page_base as *mut _, page_end - page_base, win_prot(prot)) != 0 {
            crate::process::set_last_error(8);
            return std::ptr::null_mut();
        }
        r.pages.fill(start, count, prot);
        return page_base as *mut c_void;
    }
    let page_base = if addr.is_null() {
        0
    } else {
        (addr as usize) & !(GRANULARITY - 1)
    };
    let offset = if addr.is_null() {
        0
    } else {
        (addr as usize) - page_base
    };
    let Some(size) = size
        .checked_add(offset)
        .and_then(|n| n.checked_add(PAGE - 1))
        .map(|n| n & !(PAGE - 1))
    else {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    };
    let initial_prot = if _kind & MEM_COMMIT != 0 {
        win_prot(prot)
    } else {
        libc::PROT_NONE
    };
    let (p, mapped_size) = if addr.is_null() {
        let Some(reserve) = size.checked_add(GRANULARITY) else {
            crate::process::set_last_error(8);
            return std::ptr::null_mut();
        };
        let raw = libc::mmap(
            std::ptr::null_mut(),
            reserve,
            libc::PROT_NONE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if raw == libc::MAP_FAILED {
            crate::process::set_last_error(8);
            return std::ptr::null_mut();
        }
        let aligned = ((raw as usize) + GRANULARITY - 1) & !(GRANULARITY - 1);
        let prefix = aligned - raw as usize;
        let suffix = reserve - prefix - size;
        if prefix > 0 {
            libc::munmap(raw, prefix);
        }
        if suffix > 0 {
            libc::munmap((aligned + size) as *mut c_void, suffix);
        }
        (aligned, size)
    } else {
        let p = libc::mmap(
            page_base as *mut c_void,
            size,
            libc::PROT_NONE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED_NOREPLACE,
            -1,
            0,
        );
        if p == libc::MAP_FAILED {
            crate::process::set_last_error(487);
            return std::ptr::null_mut();
        }
        (p as usize, size)
    };
    if _kind & MEM_COMMIT != 0 && libc::mprotect(p as *mut c_void, mapped_size, initial_prot) != 0 {
        libc::munmap(p as *mut c_void, mapped_size);
        crate::process::set_last_error(8);
        return std::ptr::null_mut();
    }
    let pages = mapped_size / PAGE;
    allocs().insert(
        p,
        VmRegion {
            size: mapped_size,
            pages: PageMap::new(pages, if _kind & MEM_COMMIT != 0 { prot } else { 0 }),
            allocation_protection: prot,
            kind: 0x20000,
        },
    );
    if watch {
        crate::dlls::write_watch::register(p, mapped_size);
    }
    p as *mut c_void
}

/// Pages engagées (indices) de la région réservée à `base`, dans
/// [first, end) : pour GetWriteWatch.
pub(crate) fn committed_pages(base: usize, first: usize, end: usize) -> Vec<usize> {
    let maps = allocs();
    let Some(r) = maps.get(&base) else {
        return Vec::new();
    };
    let end = end.min(r.size / 4096);
    let mut out = Vec::new();
    let mut page = first;
    while page < end {
        let (_, run_end) = r.pages.run_bounds(page);
        let stop = run_end.min(end);
        if r.pages.committed(page) {
            out.extend(page..stop);
        }
        page = stop;
    }
    out
}
pub unsafe extern "win64" fn virtual_free(addr: *mut c_void, size: usize, kind: u32) -> i32 {
    const MEM_DECOMMIT: u32 = 0x4000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE: usize = 4096;
    if addr.is_null() {
        crate::process::set_last_error(487);
        return 0;
    }
    let mut maps = allocs();
    let p = addr as usize;
    if kind == MEM_RELEASE {
        if size != 0 {
            crate::process::set_last_error(87);
            return 0;
        }
        let Some(region) = maps.get(&p) else {
            crate::process::set_last_error(487);
            return 0;
        };
        if region.kind != 0x20000 {
            crate::process::set_last_error(487);
            return 0;
        }
        if libc::munmap(p as *mut c_void, region.size) != 0 {
            crate::process::set_last_error(8);
            return 0;
        }
        maps.remove(&p);
        drop(maps);
        crate::dlls::write_watch::unregister(p);
        return 1;
    }
    if kind == MEM_DECOMMIT {
        if size == 0 {
            crate::process::set_last_error(87);
            return 0;
        }
        let start = p & !(PAGE - 1);
        let Some(end_raw) = p.checked_add(size) else {
            crate::process::set_last_error(87);
            return 0;
        };
        let Some(end0) = end_raw.checked_add(PAGE - 1) else {
            crate::process::set_last_error(87);
            return 0;
        };
        let end = end0 & !(PAGE - 1);
        let Some((&base, region)) = maps
            .iter_mut()
            .find(|(b, r)| r.kind == 0x20000 && start >= **b && end <= **b + r.size)
        else {
            crate::process::set_last_error(487);
            return 0;
        };
        if libc::mprotect(start as *mut c_void, end - start, libc::PROT_NONE) != 0
            || libc::madvise(start as *mut c_void, end - start, libc::MADV_DONTNEED) != 0
        {
            crate::process::set_last_error(8);
            return 0;
        }
        let first = (start - base) / PAGE;
        let count = (end - start) / PAGE;
        region.pages.fill(first, count, 0);
        return 1;
    }
    crate::process::set_last_error(87);
    0
}
/// PAGE_GUARD, PAGE_NOCACHE et PAGE_WRITECOMBINE modifient une protection
/// de base ; PAGE_GUARD ne s'applique pas à PAGE_NOACCESS.
const PAGE_GUARD: u32 = 0x100;
const PAGE_MODIFIERS: u32 = 0x100 | 0x200 | 0x400;
/// PAGE_TARGETS_INVALID (VirtualAlloc) et PAGE_TARGETS_NO_UPDATE
/// (VirtualProtect), même valeur : modificateurs de Control Flow Guard que
/// V8 pose sur son espace de code (#421). Windows les accepte ; Winlux
/// n'émule pas CFG, le drapeau est donc retiré avant tout le reste.
const PAGE_TARGETS: u32 = 0x4000_0000;
fn sans_drapeau_cfg(p: u32) -> u32 {
    p & !PAGE_TARGETS
}
fn valid_win_prot(p: u32) -> bool {
    p & !(0xFF | PAGE_MODIFIERS) == 0
        && matches!(
            p & 0xFF,
            0x01 | 0x02 | 0x04 | 0x08 | 0x10 | 0x20 | 0x40 | 0x80
        )
        && !(p & 0xFF == 0x01 && p & PAGE_MODIFIERS != 0)
}
fn win_prot(p: u32) -> i32 {
    // Page de garde : inaccessible jusqu'au premier accès, qui lève
    // STATUS_GUARD_PAGE_VIOLATION et rend la protection de base (seh_hw).
    if p & PAGE_GUARD != 0 {
        return libc::PROT_NONE;
    }
    match p & 0xFF {
        0x01 => libc::PROT_NONE,
        0x02 => libc::PROT_READ,
        0x04 | 0x08 => libc::PROT_READ | libc::PROT_WRITE,
        0x10 => libc::PROT_EXEC,
        0x20 => libc::PROT_EXEC | libc::PROT_READ,
        0x40 | 0x80 => libc::PROT_EXEC | libc::PROT_READ | libc::PROT_WRITE,
        _ => libc::PROT_NONE,
    }
}
pub unsafe extern "win64" fn virtual_protect(
    addr: *mut c_void,
    size: usize,
    prot: u32,
    old: *mut u32,
) -> i32 {
    const PAGE: usize = 4096;
    let prot = sans_drapeau_cfg(prot);
    if addr.is_null() || size == 0 || old.is_null() || !valid_win_prot(prot) {
        crate::process::set_last_error(87);
        return 0;
    }
    let start = addr as usize & !(PAGE - 1);
    let Some(end_raw) = (addr as usize).checked_add(size) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let Some(end0) = end_raw.checked_add(PAGE - 1) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let end = end0 & !(PAGE - 1);
    let mut maps = allocs();
    let Some((&base, r)) = maps
        .iter_mut()
        .find(|(b, r)| start >= **b && end <= **b + r.size)
    else {
        drop(maps);
        // Vue d'un mappage de fichier ou de section (code double-mappé de
        // coreclr, #665).
        return match crate::dlls::mmap::protect_view_pages(start, end, prot, win_prot(prot)) {
            Some(Ok(previous)) => {
                *old = previous;
                1
            }
            Some(Err(code)) => {
                crate::process::set_last_error(code);
                0
            }
            None => match protect_other_pages(start, end, prot) {
                Ok(previous) => {
                    *old = previous;
                    1
                }
                Err(code) => {
                    crate::process::set_last_error(code);
                    0
                }
            },
        };
    };
    let first = (start - base) / PAGE;
    let count = (end - start) / PAGE;
    if !r.pages.all_committed(first, count) {
        crate::process::set_last_error(487);
        return 0;
    }
    let previous = r.pages.get(first);
    if libc::mprotect(start as *mut c_void, end - start, win_prot(prot)) != 0 {
        crate::process::set_last_error(8);
        return 0;
    }
    *old = previous;
    r.pages.fill(first, count, prot);
    1
}
/// Protections posées par VirtualProtect sur des pages qui ne viennent ni
/// de VirtualAlloc ni d'un mappage : page → (protection Windows actuelle,
/// protection d'origine lue dans /proc/self/maps).
static OTHER_PAGES: std::sync::Mutex<std::collections::BTreeMap<usize, (u32, u32)>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Protection Windows d'une page d'après /proc/self/maps (`r-xp` →
/// PAGE_EXECUTE_READ…), ou None si la page n'est pas mappée.
fn mapped_win_prot(page: usize) -> Option<u32> {
    let maps = std::fs::read_to_string("/proc/self/maps").ok()?;
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let (range, perms) = (it.next()?, it.next()?);
        let (a, b) = range.split_once('-')?;
        let (a, b) = (
            usize::from_str_radix(a, 16).ok()?,
            usize::from_str_radix(b, 16).ok()?,
        );
        if page < a || page >= b {
            continue;
        }
        let p = perms.as_bytes();
        let (r, w, x) = (p[0] == b'r', p[1] == b'w', p[2] == b'x');
        return Some(match (r, w, x) {
            (_, true, true) => 0x40,
            (_, true, false) => 0x04,
            (true, false, true) => 0x20,
            (false, false, true) => 0x10,
            (true, false, false) => 0x02,
            _ => 0x01,
        });
    }
    None
}

/// VirtualProtect sur des pages du tas ou d'une autre mémoire déjà
/// engagée : Windows l'accepte pour toute page valide. Le pont UNO de
/// LibreOffice rend ainsi exécutables les trampolines qu'il écrit dans un
/// bloc obtenu par malloc.
///
/// L'ancienne protection rendue est la vraie : celle posée par un appel
/// précédent, sinon celle de /proc/self/maps. L'intercepteur de fonctions
/// de Mozilla (Thunderbird, Firefox : #524) rend une page de code
/// inscriptible, la modifie, puis remet l'ancienne protection : rendre
/// PAGE_READWRITE pour du code de Winlux ôtait l'exécution à la page.
///
/// Ôter l'écriture d'une page qui était inscriptible à l'origine (le tas)
/// casserait l'allocateur qui la partage : refusé (ERROR_INVALID_ADDRESS).
/// Une page qui ne l'était pas (code, données en lecture seule) peut
/// retrouver une protection sans écriture.
unsafe fn protect_other_pages(start: usize, end: usize, prot: u32) -> Result<u32, u32> {
    const PAGE: usize = 4096;
    if end <= start {
        return Err(487);
    }
    let writes = |p: u32| p & PAGE_GUARD == 0 && matches!(p & 0xFF, 0x04 | 0x08 | 0x40 | 0x80);
    let mut pages = OTHER_PAGES.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = Vec::new();
    for page in (start..end).step_by(PAGE) {
        let s = match pages.get(&page) {
            Some(&s) => s,
            None => {
                let Some(m) = mapped_win_prot(page) else {
                    return Err(487);
                };
                (m, m)
            }
        };
        if !writes(prot) && writes(s.1) {
            return Err(487);
        }
        state.push((page, s));
    }
    if libc::mprotect(start as *mut c_void, end - start, win_prot(prot)) != 0 {
        // ENOMEM : pages non mappées.
        return Err(487);
    }
    let previous = state[0].1 .0;
    for (page, (_, original)) in state {
        if prot == original {
            pages.remove(&page);
        } else {
            pages.insert(page, (prot, original));
        }
    }
    Ok(previous)
}

/// Pour le gestionnaire de fautes (contexte de signal : jamais de verrou
/// bloquant) : `Some(true)` si `addr` est dans une page VirtualAlloc
/// exécutable (code d'un JIT), `Some(false)` si elle n'y est pas, `None` si
/// la table est occupée.
pub(crate) fn exec_region_try(addr: usize) -> Option<bool> {
    const PAGE: usize = 4096;
    let Some(table) = ALLOCS.get() else {
        return Some(false);
    };
    let maps = table.try_lock().ok()?;
    Some(maps.iter().any(|(&b, r)| {
        addr >= b
            && addr < b + r.size
            && matches!(
                r.pages.get((addr - b) / PAGE) & 0xFF,
                0x10 | 0x20 | 0x40 | 0x80
            )
    }))
}

/// Page de garde touchée en `addr` : retire PAGE_GUARD de cette page (une
/// seule levée, comme Windows) et renvoie vrai. Faux si `addr` n'est pas
/// dans une page de garde VirtualAlloc. Hors contexte de signal.
pub(crate) fn clear_guard_page(addr: usize) -> bool {
    const PAGE: usize = 4096;
    if ALLOCS.get().is_none() {
        return false;
    }
    let mut maps = allocs();
    let Some((&base, r)) = maps
        .iter_mut()
        .find(|(&b, r)| addr >= b && addr < b + r.size)
    else {
        return false;
    };
    let index = (addr - base) / PAGE;
    if !r.pages.committed(index) || r.pages.get(index) & PAGE_GUARD == 0 {
        return false;
    }
    let prot = r.pages.get(index) & !PAGE_GUARD;
    let page = base + index * PAGE;
    if unsafe { libc::mprotect(page as *mut c_void, PAGE, win_prot(prot)) } != 0 {
        return false;
    }
    r.pages.fill(index, 1, prot);
    true
}

/// Suite d'une faute de page de garde dans la pile décrite par le TEB.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StackGuard {
    /// Hors de la pile : STATUS_GUARD_PAGE_VIOLATION est levée.
    NotStack,
    /// Pile agrandie d'une page : l'instruction est rejouée, sans exception.
    Grown,
    /// Plus de place pour une nouvelle garde : STATUS_STACK_OVERFLOW.
    Overflow,
}

/// Faute sur une page de garde en `addr` (garde déjà retirée par
/// `clear_guard_page`). Sous Windows, la pile d'un fil est une réservation
/// dont le bas est TEB.DeallocationStack et le haut TEB.StackBase ; le
/// système l'agrandit de lui-même quand la page de garde sous la partie
/// engagée est touchée : la page devient ordinaire, la garde descend
/// d'une page et TEB.StackLimit suit. Le programme ne voit l'exception que
/// lorsqu'il n'y a plus de place pour la garde (STATUS_STACK_OVERFLOW).
/// Le runtime msys2 de Git pour Windows se fabrique une telle pile pour
/// son fil principal et la sonde sans gestionnaire d'exception.
pub(crate) unsafe fn grow_stack_on_guard(teb: usize, addr: usize) -> StackGuard {
    const PAGE: usize = 4096;
    if teb == 0 {
        return StackGuard::NotStack;
    }
    let base = std::ptr::read_unaligned((teb + crate::process::TEB_STACK_BASE) as *const usize);
    let bottom = std::ptr::read_unaligned((teb + 0x1478) as *const usize);
    if bottom == 0 || addr < bottom || addr >= base {
        return StackGuard::NotStack;
    }
    let page = addr & !(PAGE - 1);
    let limit = (teb + crate::process::TEB_STACK_LIMIT) as *mut usize;
    if page < std::ptr::read_unaligned(limit) {
        std::ptr::write_unaligned(limit, page);
    }
    let below = page.wrapping_sub(PAGE);
    // Windows garde toujours une page réservée sous la garde : sans elle,
    // le débordement est signalé.
    if page < bottom + 2 * PAGE {
        return StackGuard::Overflow;
    }
    // Page déjà engagée sous la garde (pile préparée par le programme) :
    // rien à déplacer.
    let committed = {
        let maps = allocs();
        maps.iter()
            .find(|(&b, r)| below >= b && below < b + r.size)
            .map(|(&b, r)| r.pages.committed((below - b) / PAGE))
    };
    match committed {
        Some(true) => return StackGuard::Grown,
        None => return StackGuard::Overflow,
        Some(false) => {}
    }
    const MEM_COMMIT: u32 = 0x1000;
    const PAGE_READWRITE: u32 = 0x04;
    if virtual_alloc(
        below as *mut c_void,
        PAGE,
        MEM_COMMIT,
        PAGE_READWRITE | PAGE_GUARD,
    )
    .is_null()
    {
        return StackGuard::Overflow;
    }
    StackGuard::Grown
}

/// Variante sans verrou bloquant de `clear_guard_page`, pour savoir dans le
/// gestionnaire de signal si la faute vise une page de garde.
pub(crate) fn is_guard_page_try(addr: usize) -> Option<bool> {
    const PAGE: usize = 4096;
    let Some(table) = ALLOCS.get() else {
        return Some(false);
    };
    // Garde descendue sous une page engagée par `grow_stack_from_host`,
    // pas encore reportée dans la table.
    let page = addr & !(PAGE - 1);
    if host_grown(page + PAGE) && !host_grown(page) {
        return Some(true);
    }
    let maps = table.try_lock().ok()?;
    Some(maps.iter().any(|(&b, r)| {
        addr >= b && addr < b + r.size && r.pages.get((addr - b) / PAGE) & PAGE_GUARD != 0
    }))
}

/// Région Linux (hors VirtualAlloc) qui contient `address` : la pile du
/// thread courant, décrite comme une pile Windows (AllocationBase au bas de
/// la réservation, ce que lit coreclr pour borner sa pile), ou une
/// projection de `/proc/self/maps` (image, tas, piles des autres threads).
/// Pile du thread vue par `VirtualQuery`, découpée comme sous Windows : en
/// bas une page réservée, puis une page de garde (PAGE_GUARD), puis la partie
/// validée jusqu'au sommet. coreclr cherche cette page de garde quand une
/// exception n'est pas gérée : sans elle, il conclut à un débordement de
/// pile et s'arrête sur « Stack overflow. » au lieu d'afficher l'exception.
#[cfg(test)]
fn stack_region(address: usize, limit: usize, base: usize) -> MemoryBasicInformation {
    stack_region_used(address, limit, base, limit)
}

/// Plus basse page déjà touchée de la pile [limit, base), d'après mincore.
/// Sous Windows, seule la partie haute d'une pile est validée, avec la page
/// de garde juste dessous. Le ramasse-miettes de Mono (Boehm,
/// GC_get_stack_min) descend page par page avec VirtualQuery jusqu'à cette
/// garde : placée au bas de la réservation, il parcourait les 32 Mo de la
/// pile d'un fil Unity (#1574).
fn stack_lowest_used(limit: usize, base: usize) -> usize {
    const PAGE: usize = 4096;
    let (lo, hi) = (limit & !(PAGE - 1), base & !(PAGE - 1));
    if hi <= lo {
        return limit;
    }
    let mut present = vec![0u8; (hi - lo) / PAGE];
    if unsafe { libc::mincore(lo as *mut c_void, hi - lo, present.as_mut_ptr()) } != 0 {
        return limit;
    }
    present
        .iter()
        .position(|p| p & 1 != 0)
        .map_or(limit, |i| lo + i * PAGE)
}

/// `stack_region` dont la partie validée commence à `used` (la plus basse
/// page touchée), avec la page de garde juste dessous.
fn stack_region_used(
    address: usize,
    limit: usize,
    base: usize,
    used: usize,
) -> MemoryBasicInformation {
    const PAGE: usize = 4096;
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_PRIVATE: u32 = 0x20000;
    const PAGE_READWRITE: u32 = 4;
    const PAGE_GUARD: u32 = 0x100;
    let page = address & !(PAGE - 1);
    let committed = (used & !(PAGE - 1)).max(limit + 2 * PAGE).min(base);
    let guard = committed.saturating_sub(PAGE).max(limit);
    let (lo, hi, state, protect) = if page < guard {
        (limit, guard, MEM_RESERVE, 0)
    } else if page < committed {
        (guard, committed, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD)
    } else {
        (committed, base, MEM_COMMIT, PAGE_READWRITE)
    };
    MemoryBasicInformation {
        base_address: page.max(lo) as *mut c_void,
        allocation_base: limit as *mut c_void,
        allocation_protect: PAGE_READWRITE,
        partition_id: 0,
        region_size: hi - page.max(lo),
        state,
        protect,
        kind: MEM_PRIVATE,
    }
}

/// Région Linux qui contient `address`, et sinon le début de la prochaine
/// projection Linux au-dessus (pour borner une plage MEM_FREE).
fn linux_region(address: usize) -> (Option<MemoryBasicInformation>, Option<usize>) {
    let teb = crate::process::teb();
    if teb != 0 {
        let (base, limit) = unsafe {
            (
                *((teb + crate::process::TEB_STACK_BASE) as *const usize),
                *((teb + crate::process::TEB_STACK_LIMIT) as *const usize),
            )
        };
        if limit < base && address >= limit && address < base {
            let used = stack_lowest_used(limit, base);
            return (Some(stack_region_used(address, limit, base, used)), None);
        }
    }
    // Pile d'un autre fil : le ramasse-miettes la parcourt depuis le pointeur
    // de pile qu'il a relevé en arrêtant ce fil (#1574).
    if let Some((limit, base)) = crate::process::thread_stack_containing(address) {
        let used = stack_lowest_used(limit, base);
        return (Some(stack_region_used(address, limit, base, used)), None);
    }
    if let Some(answer) = procmap_query(address) {
        return answer;
    }
    let Ok(text) = std::fs::read_to_string("/proc/self/maps") else {
        return (None, None);
    };
    let region = maps_region(&text, address);
    let next = if region.is_none() {
        maps_ranges(&text)
            .map(|(lo, _)| lo)
            .filter(|lo| *lo > address)
            .min()
    } else {
        None
    };
    (region, next)
}

/// Requête `PROCMAP_QUERY` (linux/fs.h, Linux 6.11+) : le noyau rend la
/// seule VMA voulue au lieu d'imprimer tout `/proc/self/maps` (#1165).
#[repr(C)]
#[derive(Default)]
struct ProcmapQuery {
    size: u64,
    query_flags: u64,
    query_addr: u64,
    vma_start: u64,
    vma_end: u64,
    vma_flags: u64,
    vma_page_size: u64,
    vma_offset: u64,
    inode: u64,
    dev_major: u32,
    dev_minor: u32,
    vma_name_size: u32,
    build_id_size: u32,
    vma_name_addr: u64,
    build_id_addr: u64,
}

const PROCMAP_QUERY: libc::c_ulong =
    (3 << 30) | ((std::mem::size_of::<ProcmapQuery>() as libc::c_ulong) << 16) | (0x66 << 8) | 17;
const PROCMAP_QUERY_VMA_READABLE: u64 = 0x01;
const PROCMAP_QUERY_VMA_WRITABLE: u64 = 0x02;
const PROCMAP_QUERY_VMA_EXECUTABLE: u64 = 0x04;
const PROCMAP_QUERY_COVERING_OR_NEXT_VMA: u64 = 0x10;

/// `/proc/self/maps` ouvert une fois pour l'ioctl ; `None` quand le noyau
/// ne connaît pas `PROCMAP_QUERY` (repli sur la lecture du texte).
fn procmap_fd() -> Option<&'static std::sync::Mutex<std::fs::File>> {
    static FD: std::sync::OnceLock<Option<std::sync::Mutex<std::fs::File>>> =
        std::sync::OnceLock::new();
    FD.get_or_init(|| {
        let file = std::fs::File::open("/proc/self/maps").ok()?;
        let mut q = ProcmapQuery {
            size: std::mem::size_of::<ProcmapQuery>() as u64,
            query_flags: PROCMAP_QUERY_COVERING_OR_NEXT_VMA,
            ..Default::default()
        };
        use std::os::fd::AsRawFd;
        let r = unsafe { libc::ioctl(file.as_raw_fd(), PROCMAP_QUERY, &mut q) };
        let known = r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT);
        known.then(|| std::sync::Mutex::new(file))
    })
    .as_ref()
}

/// Réponse de `linux_region` par `PROCMAP_QUERY`, ou `None` pour le repli.
fn procmap_query(address: usize) -> Option<(Option<MemoryBasicInformation>, Option<usize>)> {
    use std::os::fd::AsRawFd;
    let file = procmap_fd()?.lock().unwrap_or_else(|e| e.into_inner());
    let mut q = ProcmapQuery {
        size: std::mem::size_of::<ProcmapQuery>() as u64,
        query_flags: PROCMAP_QUERY_COVERING_OR_NEXT_VMA,
        query_addr: address as u64,
        ..Default::default()
    };
    if unsafe { libc::ioctl(file.as_raw_fd(), PROCMAP_QUERY, &mut q) } != 0 {
        return match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ENOENT) => Some((None, None)),
            _ => None,
        };
    }
    let (lo, hi) = (q.vma_start as usize, q.vma_end as usize);
    if address < lo {
        return Some((None, Some(lo)));
    }
    let f = q.vma_flags;
    Some((
        Some(vma_region(
            address,
            lo,
            hi,
            f & PROCMAP_QUERY_VMA_READABLE != 0,
            f & PROCMAP_QUERY_VMA_WRITABLE != 0,
            f & PROCMAP_QUERY_VMA_EXECUTABLE != 0,
            q.inode != 0,
        )),
        None,
    ))
}

/// MEMORY_BASIC_INFORMATION d'une VMA Linux [lo, hi) vue depuis `address`.
fn vma_region(
    address: usize,
    lo: usize,
    hi: usize,
    r: bool,
    w: bool,
    x: bool,
    mapped: bool,
) -> MemoryBasicInformation {
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_PRIVATE: u32 = 0x20000;
    const MEM_MAPPED: u32 = 0x40000;
    let page = address & !4095;
    let protect = match (r, w, x) {
        (false, false, false) => 1,
        (true, false, false) => 2,
        (true, true, false) | (false, true, false) => 4,
        (_, false, true) => 0x20,
        (_, true, true) => 0x40,
    };
    MemoryBasicInformation {
        base_address: page as *mut c_void,
        allocation_base: lo as *mut c_void,
        allocation_protect: protect,
        partition_id: 0,
        region_size: hi - page,
        state: MEM_COMMIT,
        protect,
        kind: if mapped { MEM_MAPPED } else { MEM_PRIVATE },
    }
}

/// Bornes (début, fin) de chaque ligne de `/proc/<pid>/maps`.
fn maps_ranges(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    text.lines().filter_map(|line| {
        let (lo, hi) = line.split_whitespace().next()?.split_once('-')?;
        Some((
            usize::from_str_radix(lo, 16).ok()?,
            usize::from_str_radix(hi, 16).ok()?,
        ))
    })
}

/// Région d'un texte `/proc/<pid>/maps` qui contient `address`.
fn maps_region(text: &str, address: usize) -> Option<MemoryBasicInformation> {
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let (range, perms) = (parts.next()?, parts.next()?);
        let (lo, hi) = range.split_once('-')?;
        let (lo, hi) = (
            usize::from_str_radix(lo, 16).ok()?,
            usize::from_str_radix(hi, 16).ok()?,
        );
        if address < lo || address >= hi {
            continue;
        }
        let p = perms.as_bytes();
        let inode = parts.nth(2).unwrap_or("0");
        return Some(vma_region(
            address,
            lo,
            hi,
            p[0] == b'r',
            p[1] == b'w',
            p[2] == b'x',
            inode != "0",
        ));
    }
    None
}
pub unsafe extern "win64" fn virtual_query(
    addr: *const c_void,
    info: *mut MemoryBasicInformation,
    length: usize,
) -> usize {
    const PAGE: usize = 4096;
    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_FREE: u32 = 0x10000;
    let required = std::mem::size_of::<MemoryBasicInformation>();
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    if length < required {
        crate::process::set_last_error(122);
        return 0;
    }
    let address = addr as usize;
    let page = address & !(PAGE - 1);
    let maps = allocs();
    let region = maps
        .iter()
        .find(|(base, r)| address >= **base && address < **base + r.size);
    let result = if let Some((&base, r)) = region {
        let idx = (page - base) / PAGE;
        let committed = r.pages.committed(idx);
        let protect = if committed { r.pages.get(idx) } else { 1 };
        let (first, last) = r.pages.run_bounds(idx);
        MemoryBasicInformation {
            base_address: (base + first * PAGE) as *mut c_void,
            allocation_base: base as *mut c_void,
            allocation_protect: r.allocation_protection,
            partition_id: 0,
            region_size: (last - first) * PAGE,
            state: if committed { MEM_COMMIT } else { MEM_RESERVE },
            protect,
            kind: r.kind,
        }
    } else {
        let (linux, linux_next) = linux_region(address);
        if let Some(r) = linux {
            r
        } else {
            // La plage libre s'arrête à la prochaine réservation ou projection.
            let next = maps
                .keys()
                .copied()
                .filter(|b| *b > page)
                .chain(linux_next)
                .min()
                .unwrap_or(0x0000_7fff_ffff_ffffusize);
            let len = next.saturating_sub(page).max(PAGE);
            MemoryBasicInformation {
                base_address: page as *mut c_void,
                allocation_base: std::ptr::null_mut(),
                allocation_protect: 0,
                partition_id: 0,
                region_size: len,
                state: MEM_FREE,
                protect: 1,
                kind: 0,
            }
        }
    };
    if crate::log::enabled(crate::log::Level::Trace) {
        if let Some(n) = crate::dlls::mmap::named_view_at(address) {
            crate::trace!(
                "VirtualQuery(0x{address:x}, vue de {n}) : base 0x{:x}, taille {}, état 0x{:x}",
                result.base_address as usize,
                result.region_size,
                result.state
            );
        }
    }
    std::ptr::write_unaligned(info, result);
    required
}
/// Plus haute adresse d'un programme Windows 64 bits (0x7FFFFFFEFFFF).
const USER_SPACE_END: usize = 0x7FFF_FFFF_0000;

/// VirtualQueryEx : pour un autre processus (enfant, ou processus qui nous a
/// désignés comme le gestionnaire de plantage de Chromium, #1729), les
/// régions viennent de son `/proc/<pid>/maps` ; un trou entre deux régions
/// est MEM_FREE, et au-delà de l'espace utilisateur ERROR_INVALID_PARAMETER
/// arrête le parcours, comme sous Windows.
pub unsafe extern "win64" fn virtual_query_ex(
    process: usize,
    addr: *const c_void,
    info: *mut MemoryBasicInformation,
    length: usize,
) -> usize {
    if is_current_process_handle(process) {
        return virtual_query(addr, info, length);
    }
    let Some(pid) = process_os_pid(process) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let required = std::mem::size_of::<MemoryBasicInformation>();
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    if length < required {
        crate::process::set_last_error(24); // ERROR_BAD_LENGTH
        return 0;
    }
    let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/maps")) else {
        crate::process::set_last_error(5);
        return 0;
    };
    match foreign_region(&text, addr as usize) {
        Some(r) => {
            std::ptr::write_unaligned(info, r);
            required
        }
        None => {
            crate::process::set_last_error(87);
            0
        }
    }
}

/// Région d'un autre processus d'après son `maps` ; None au-delà de
/// l'espace utilisateur.
fn foreign_region(text: &str, address: usize) -> Option<MemoryBasicInformation> {
    const PAGE: usize = 4096;
    if address >= USER_SPACE_END {
        return None;
    }
    if let Some(r) = maps_region(text, address) {
        let end = (r.base_address as usize + r.region_size).min(USER_SPACE_END);
        return Some(MemoryBasicInformation {
            region_size: end - r.base_address as usize,
            ..r
        });
    }
    let page = address & !(PAGE - 1);
    let next = maps_ranges(text)
        .map(|(lo, _)| lo)
        .filter(|&lo| lo > page)
        .min()
        .unwrap_or(USER_SPACE_END)
        .min(USER_SPACE_END);
    Some(MemoryBasicInformation {
        base_address: page as *mut c_void,
        allocation_base: std::ptr::null_mut(),
        allocation_protect: 0,
        partition_id: 0,
        region_size: next - page,
        state: 0x10000, // MEM_FREE
        protect: 1,
        kind: 0,
    })
}
pub extern "win64" fn flush_instruction_cache(
    _process: usize,
    _addr: *const c_void,
    _size: usize,
) -> i32 {
    1
}
/// Millisecondes écoulées depuis le démarrage du système, veille comprise,
/// comme GetTickCount sous Windows (#534). CLOCK_BOOTTIME est monotone ;
/// l'ancienne version comptait depuis le premier appel et rendait 0.
pub fn boot_millis() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) } == 0 {
        return ts.tv_sec as u64 * 1000 + ts.tv_nsec as u64 / 1_000_000;
    }
    CLOCK_START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}
pub extern "win64" fn get_tick_count() -> u32 {
    boot_millis() as u32
}
pub extern "win64" fn get_tick_count64() -> u64 {
    boot_millis()
}
pub unsafe extern "win64" fn get_current_process_id() -> u32 {
    libc::getpid() as u32
}
fn same_sync(a: &SyncHandle, b: &SyncHandle) -> bool {
    match (a, b) {
        (SyncHandle::Event(x), SyncHandle::Event(y)) => Arc::ptr_eq(x, y),
        (SyncHandle::Mutex(x), SyncHandle::Mutex(y)) => Arc::ptr_eq(x, y),
        (SyncHandle::Thread(x), SyncHandle::Thread(y)) => Arc::ptr_eq(x, y),
        (SyncHandle::Process(x), SyncHandle::Process(y)) => Arc::ptr_eq(x, y),
        (SyncHandle::CompletionPort(x), SyncHandle::CompletionPort(y)) => Arc::ptr_eq(x, y),
        (SyncHandle::Semaphore(x), SyncHandle::Semaphore(y)) => Arc::ptr_eq(x, y),
        _ => false,
    }
}
fn sync_kind(obj: &SyncHandle) -> u32 {
    match obj {
        SyncHandle::Event(_) => SHARED_KIND_EVENT,
        SyncHandle::Mutex(_) => SHARED_KIND_MUTEX,
        SyncHandle::Semaphore(_) => SHARED_KIND_SEMAPHORE,
        _ => 0,
    }
}

/// Objet nommé `key` partagé avec les autres processus du compte (#20).
/// `obj` : l'objet à publier si le nom est libre (Create*), None pour
/// seulement ouvrir (Open*). Rend l'objet à utiliser et vrai s'il existait ;
/// Err(6) si le nom désigne un objet d'un autre type ; None : pas d'objet
/// de ce nom ailleurs (ou partage indisponible).
fn share_named(
    key: &str,
    want: u32,
    obj: Option<&SyncHandle>,
) -> Option<Result<(SyncHandle, bool), u32>> {
    use crate::dlls::inherit::SharedWord;
    use crate::dlls::named_objects as named;
    let mut made: Option<SharedWord> = None;
    let opened = {
        let mut init = |f: &std::fs::File, _: &std::path::Path| -> bool {
            let Some(obj) = obj else {
                return false;
            };
            // Page réservée avant la projection : sur un tmpfs plein, la
            // première écriture plantait au lieu d'échouer (#1905).
            if !crate::dlls::inherit::reserve_page(std::os::fd::AsRawFd::as_raw_fd(f)) {
                return false;
            }
            let Some(w) = named::dup(f).and_then(SharedWord::map) else {
                return false;
            };
            let (state, aux, manual) = match obj {
                SyncHandle::Event(e) => (
                    u32::from(e.is_set(&lock(&e.signaled))),
                    0,
                    u32::from(e.manual_reset),
                ),
                SyncHandle::Mutex(m) => {
                    let st = lock(&m.state);
                    match st.owner {
                        Some(_) => (os_thread_id(), st.recursion as u32, 0),
                        None => (0, 0, 0),
                    }
                }
                SyncHandle::Semaphore(sem) => {
                    let c = lock(&sem.count);
                    (c.0 as u32, c.1 as u32, 0)
                }
                _ => return false,
            };
            w.slot(0).store(state, Ordering::Release);
            w.slot(1).store(aux, Ordering::Release);
            w.slot(3).store(manual, Ordering::Release);
            w.slot(2).store(want, Ordering::Release);
            made = Some(w);
            true
        };
        let create: Option<&mut dyn FnMut(&std::fs::File, &std::path::Path) -> bool> =
            if obj.is_some() { Some(&mut init) } else { None };
        named::open(named::SYNC, key, create)?
    };
    if opened.created {
        let (obj, w) = (obj?.clone(), made?);
        let attached = match &obj {
            SyncHandle::Event(e) => e.shared.set(w).is_ok(),
            SyncHandle::Mutex(m) => m.shared.set(w).is_ok(),
            SyncHandle::Semaphore(sem) => sem.shared.set(w).is_ok(),
            _ => false,
        };
        return attached.then_some(Ok((obj, false)));
    }
    let Some(w) = SharedWord::map(opened.fd) else {
        named::release(named::SYNC, key);
        return None;
    };
    if w.slot(2).load(Ordering::Acquire) != want {
        named::release(named::SYNC, key);
        return Some(Err(6));
    }
    let found = match want {
        SHARED_KIND_EVENT => {
            let manual = w.slot(3).load(Ordering::Acquire) != 0;
            EventObject::adopt(manual, w)
        }
        SHARED_KIND_MUTEX => MutexObject::adopt(w),
        _ => SemaphoreObject::adopt(w),
    };
    Some(Ok((found, true)))
}

pub(crate) fn add_sync(obj: SyncHandle, name: Option<String>) -> usize {
    let Some(name) = name else {
        return add_sync_named(obj, None);
    };
    let kind = kind_label(sync_kind(&obj));
    let h = add_sync_named(obj, Some(name.clone()));
    let err = crate::process::last_error();
    remember_name(h, &name);
    crate::trace!(
        "Create{kind}({name}) = 0x{h:x}, clé {:?}, {} (erreur {err})",
        crate::dlls::named_objects::name_key(&name),
        match (h, err) {
            (0, _) => "refusé",
            (_, 183) => "existait déjà",
            _ => "créé",
        }
    );
    h
}

fn add_sync_named(obj: SyncHandle, name: Option<String>) -> usize {
    let obj = if let Some(name) = name {
        let key = crate::dlls::named_objects::name_key(&name);
        let mut names = lock(SYNC_NAMES.get_or_init(|| Mutex::new(HashMap::new())));
        if let Some((old, count)) = names.get_mut(&key) {
            let compatible = matches!(
                (&obj, &*old),
                (SyncHandle::Event(_), SyncHandle::Event(_))
                    | (SyncHandle::Mutex(_), SyncHandle::Mutex(_))
                    | (SyncHandle::Semaphore(_), SyncHandle::Semaphore(_))
            );
            if !compatible {
                crate::process::set_last_error(6);
                return 0;
            }
            *count += 1;
            crate::process::set_last_error(183);
            old.clone()
        } else {
            // Même nom dans un autre processus du compte (#20) ?
            let obj = match share_named(&key, sync_kind(&obj), Some(&obj)) {
                Some(Ok((shared, existed))) => {
                    if existed {
                        crate::process::set_last_error(183);
                    }
                    shared
                }
                Some(Err(e)) => {
                    crate::process::set_last_error(e);
                    return 0;
                }
                None => {
                    crate::trace!(
                        "objet nommé {name} : partage entre processus indisponible, objet local"
                    );
                    obj
                }
            };
            crate::dlls::named_objects::retain(crate::dlls::named_objects::SYNC, &key);
            names.insert(key, (obj.clone(), 1));
            obj
        }
    } else {
        obj
    };
    let h = next_handle();
    lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new()))).insert(h, obj);
    h
}
/// Type d'objet du noyau d'un handle, tel que le nomme
/// NtQueryObject(ObjectTypeInformation), ou None s'il n'existe pas.
pub(crate) fn object_type_name(h: usize) -> Option<&'static str> {
    if h == crate::dlls::security::TOKEN_HANDLE || matches!(h as isize, -6..=-4) {
        return Some("Token");
    }
    if h == get_current_process() {
        return Some("Process");
    }
    if h == get_current_thread() {
        return Some("Thread");
    }
    if fd_of_handle(h).is_some() {
        return Some("File");
    }
    if crate::dlls::mmap::export(h).is_some() {
        return Some("Section");
    }
    if crate::dlls::object_directory::is_directory(h) {
        return Some("Directory");
    }
    if crate::dlls::object_directory::is_symbolic_link(h) {
        return Some("SymbolicLink");
    }
    let Some(sync) = lookup_sync(h) else {
        // Clé du registre ouverte (#2413).
        return crate::registry::key_nt_name(h).map(|_| "Key");
    };
    Some(match sync {
        SyncHandle::Event(_) => "Event",
        SyncHandle::Mutex(_) => "Mutant",
        SyncHandle::Thread(_) => "Thread",
        SyncHandle::Process(_) => "Process",
        SyncHandle::CompletionPort(_) => "IoCompletion",
        SyncHandle::Semaphore(_) => "Semaphore",
    })
}
/// Le handle est-il un événement de CreateEvent ?
pub(crate) fn is_event_handle(h: usize) -> bool {
    matches!(lookup_sync(h), Some(SyncHandle::Event(_)))
}
/// NtQueryEvent : (réinitialisation manuelle, signalé), sans consommer.
pub(crate) fn event_state(h: usize) -> Option<(bool, bool)> {
    let Some(SyncHandle::Event(e)) = lookup_sync(h) else {
        return None;
    };
    let local = lock(&e.signaled);
    Some((e.manual_reset, e.is_set(&local)))
}

/// NtQuerySemaphore : (compteur, maximum).
pub(crate) fn semaphore_state(h: usize) -> Option<(i32, i32)> {
    let Some(SyncHandle::Semaphore(s)) = lookup_sync(h) else {
        return None;
    };
    if let Some(w) = s.shared.get() {
        return Some((
            w.slot(0).load(Ordering::Acquire) as i32,
            w.slot(1).load(Ordering::Acquire) as i32,
        ));
    }
    let c = lock(&s.count);
    Some((c.0, c.1))
}

pub(crate) fn lookup_sync(h: usize) -> Option<SyncHandle> {
    lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&h)
        .cloned()
}
fn remove_sync(h: usize) -> bool {
    forget_name(h);
    let Some(obj) = lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&h) else {
        return false;
    };
    let mut names = lock(SYNC_NAMES.get_or_init(|| Mutex::new(HashMap::new())));
    let mut dead = None;
    for (name, (named, count)) in names.iter_mut() {
        if same_sync(&obj, named) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                dead = Some(name.clone());
            }
            break;
        }
    }
    if let Some(name) = dead {
        names.remove(&name);
        crate::dlls::named_objects::release(crate::dlls::named_objects::SYNC, &name);
    }
    true
}
/// WINLUX_TRACE (#2072) : nom des handles d'objets nommés, pour tracer
/// leurs signalements et leurs attentes entre processus (connexion de
/// steam.exe au webhelper, #1995). Rempli seulement quand la trace est
/// active.
static TRACED_NAMES: Mutex<Option<HashMap<usize, String>>> = Mutex::new(None);

fn trace_on() -> bool {
    crate::log::enabled(crate::log::Level::Trace)
}

fn remember_name(h: usize, name: &str) {
    if h != 0 && trace_on() {
        lock(&TRACED_NAMES)
            .get_or_insert_with(HashMap::new)
            .insert(h, name.to_string());
    }
}

fn forget_name(h: usize) {
    if trace_on() {
        if let Some(m) = lock(&TRACED_NAMES).as_mut() {
            m.remove(&h);
        }
    }
}

/// Nom de l'objet du handle `h` s'il est nommé et la trace active.
fn traced_name(h: usize) -> Option<String> {
    if !trace_on() {
        return None;
    }
    lock(&TRACED_NAMES).as_ref()?.get(&h).cloned()
}

fn kind_label(kind: u32) -> &'static str {
    match kind {
        SHARED_KIND_EVENT => "Event",
        SHARED_KIND_MUTEX => "Mutex",
        SHARED_KIND_SEMAPHORE => "Semaphore",
        _ => "objet",
    }
}

fn named_event(name: *const u8) -> Option<String> {
    if name.is_null() {
        None
    } else {
        let s = unsafe { crate::dlls::cstr(name) };
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}
/// Attente sans délai sur `cv`. Avec la trace des fils, une attente qui
/// dure [`fil_trace::LONG_WAIT`] depuis `start` est notée une fois (`told`),
/// avec ce que décrit `what` (#430). L'appelant reboucle sur sa condition.
fn wait_noting<'a, T>(
    cv: &Condvar,
    guard: std::sync::MutexGuard<'a, T>,
    start: std::time::Instant,
    told: &mut bool,
    what: impl FnOnce(&T) -> String,
) -> std::sync::MutexGuard<'a, T> {
    use crate::dlls::fil_trace;
    if *told || !fil_trace::active() {
        return cv
            .wait(guard)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    let left = fil_trace::LONG_WAIT.saturating_sub(start.elapsed());
    if left.is_zero() {
        *told = true;
        fil_trace::note_long_wait(&what(&guard));
        return cv
            .wait(guard)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    cv.wait_timeout(guard, left)
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .0
}

fn wait_condvar<'a, T>(
    cv: &Condvar,
    guard: std::sync::MutexGuard<'a, T>,
    timeout: u32,
) -> (std::sync::MutexGuard<'a, T>, bool) {
    if timeout == u32::MAX {
        (
            cv.wait(guard)
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            false,
        )
    } else {
        let (g, r) = cv
            .wait_timeout(guard, std::time::Duration::from_millis(timeout as u64))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (g, r.timed_out())
    }
}
fn wait_event(e: &EventObject, timeout: u32) -> u32 {
    let start = std::time::Instant::now();
    loop {
        let gate = sync_gate();
        let mut state = lock(&e.signaled);
        if e.take(&mut state) {
            return 0;
        }
        if timeout == 0 {
            return 258;
        }
        let left = if timeout == u32::MAX {
            u32::MAX
        } else {
            let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            if elapsed >= timeout {
                return 258;
            }
            timeout - elapsed
        };
        drop(gate);
        if let Some(w) = e.shared.get() {
            // Signalé par un autre processus : attente sur la page partagée.
            drop(state);
            w.wait(left.min(50));
            continue;
        }
        let (next, _) = wait_condvar(&e.changed, state, left);
        drop(next);
    }
}
fn wait_semaphore(sem: &SemaphoreObject, timeout: u32) -> u32 {
    let start = std::time::Instant::now();
    if let Some(w) = sem.shared.get() {
        loop {
            if SemaphoreObject::shared_try(w) {
                return 0;
            }
            let Some(left) = time_left(start, timeout) else {
                return 258;
            };
            w.wait_while(0, left.min(50));
        }
    }
    loop {
        let gate = sync_gate();
        let mut state = lock(&sem.count);
        if sem.shared.get().is_some() {
            drop(state);
            drop(gate);
            return wait_semaphore(sem, time_left(start, timeout).unwrap_or(0));
        }
        if state.0 > 0 {
            state.0 -= 1;
            return 0;
        }
        if timeout == 0 {
            return 258;
        }
        let left = if timeout == u32::MAX {
            u32::MAX
        } else {
            let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            if elapsed >= timeout {
                return 258;
            }
            timeout - elapsed
        };
        drop(gate);
        let (next, _) = wait_condvar(&sem.changed, state, left);
        drop(next);
    }
}
/// Temps restant d'une attente commencée à `start` (None : écoulé).
fn time_left(start: std::time::Instant, timeout: u32) -> Option<u32> {
    if timeout == u32::MAX {
        return Some(u32::MAX);
    }
    let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
    (elapsed < timeout).then(|| timeout - elapsed)
}
fn wait_mutex(m: &MutexObject, timeout: u32) -> u32 {
    let me = std::thread::current().id();
    let start = std::time::Instant::now();
    let mut told_flag = false;
    let long_told = &mut told_flag;
    if let Some(w) = m.shared.get() {
        loop {
            if let Some(abandoned) = MutexObject::shared_try(w) {
                return if abandoned { 0x80 } else { 0 };
            }
            let Some(left) = time_left(start, timeout) else {
                return 258;
            };
            let owner = w.slot(0).load(Ordering::Acquire);
            if owner != 0 {
                w.wait_while(owner, left.min(50));
            }
        }
    }
    loop {
        let gate = sync_gate();
        let mut s = lock(&m.state);
        if m.shared.get().is_some() {
            // Passé dans une page partagée pendant l'attente (#767).
            drop(s);
            drop(gate);
            return wait_mutex(m, time_left(start, timeout).unwrap_or(0));
        }
        if s.owner.as_ref() == Some(&me) {
            s.recursion = s.recursion.saturating_add(1);
            return 0;
        }
        if s.owner.is_none() {
            s.owner = Some(me);
            s.owner_os = os_thread_id();
            s.recursion = 1;
            if *long_told {
                crate::dlls::fil_trace::note_long_wait_end(
                    "section critique ou mutex",
                    start.elapsed(),
                );
            }
            return 0;
        }
        if timeout == 0 {
            return 258;
        }
        let left = if timeout == u32::MAX {
            u32::MAX
        } else {
            let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            if elapsed >= timeout {
                return 258;
            }
            timeout - elapsed
        };
        drop(gate);
        s.waiters += 1;
        let mut next = if left == u32::MAX {
            let mut told = *long_told;
            let next = wait_noting(&m.changed, s, start, &mut told, |s| {
                format!("section critique ou mutex tenu par le fil {}", s.owner_os)
            });
            *long_told = told;
            next
        } else {
            wait_condvar(&m.changed, s, left).0
        };
        next.waiters -= 1;
        drop(next);
    }
}
fn wait_thread(t: &ThreadObject, timeout: u32) -> u32 {
    let start = std::time::Instant::now();
    let foreign = t.is_foreign();
    loop {
        if foreign {
            t.refresh_foreign();
        }
        let gate = sync_gate();
        let s = lock(&t.state);
        if s.finished {
            return 0;
        }
        if timeout == 0 {
            return 258;
        }
        let left = if timeout == u32::MAX {
            u32::MAX
        } else {
            let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
            if elapsed >= timeout {
                return 258;
            }
            timeout - elapsed
        };
        drop(gate);
        let left = if foreign {
            left.min(FOREIGN_THREAD_POLL_MS)
        } else {
            left
        };
        let (next, _) = wait_condvar(&t.changed, s, left);
        drop(next);
    }
}
fn poll_process(p: &ProcessObject) -> bool {
    let mut s = lock(&p.state);
    if let Some(pid) = s.foreign {
        // Un processus terminé que son parent n'a pas encore réclamé reste
        // un zombie : il est fini, son handle doit être signalé (#1859).
        if !os_process_alive(pid) || os_process_zombie(pid) {
            s.foreign = None;
            s.exit_code = 0;
            p.changed.notify_all();
        }
        return s.foreign.is_none();
    }
    if let Some(child) = s.child.as_mut() {
        match child.try_wait() {
            Ok(Some(status)) => {
                s.exit_code = child_exit_code(child.id(), status);
                s.child = None;
                p.changed.notify_all();
            }
            Ok(None) => {}
            Err(_) => {
                s.exit_code = 1;
                s.child = None;
                p.changed.notify_all();
            }
        }
    }
    s.child.is_none()
}
fn wait_process(p: &ProcessObject, timeout: u32) -> u32 {
    let start = std::time::Instant::now();
    let mut pidfd: Option<Option<std::os::fd::OwnedFd>> = None;
    loop {
        let gate = sync_gate();
        if poll_process(p) {
            return 0;
        }
        if timeout == 0 {
            return 258;
        }
        drop(gate);
        let Some(left) = time_left(start, timeout) else {
            return 258;
        };
        // Attente sur le pidfd plutôt qu'une relecture toutes les 2 ms
        // (#3123) ; sans pidfd, relecture toutes les MULTI_CAP_MS.
        match pidfd.get_or_insert_with(|| open_pidfd(p)) {
            Some(fd) => {
                use std::os::fd::AsRawFd;
                let mut pfd = libc::pollfd {
                    fd: fd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                let t = if left == u32::MAX {
                    -1
                } else {
                    left.min(i32::MAX as u32) as i32
                };
                // SAFETY : un pollfd valide.
                let rc = unsafe { libc::poll(&mut pfd, 1, t) };
                if rc > 0 && !poll_process(p) {
                    // pidfd prêt mais processus pas fini (zombie d'un autre
                    // parent) : on repasse à la relecture.
                    pidfd = Some(None);
                }
            }
            None => std::thread::sleep(std::time::Duration::from_millis(
                left.min(MULTI_CAP_MS) as u64
            )),
        }
    }
}
fn try_mutex(m: &MutexObject) -> bool {
    let _gate = sync_gate();
    let me = std::thread::current().id();
    let mut s = lock(&m.state);
    if s.owner.as_ref() == Some(&me) {
        s.recursion = s.recursion.saturating_add(1);
        true
    } else if s.owner.is_none() {
        s.owner = Some(me);
        s.owner_os = os_thread_id();
        s.recursion = 1;
        true
    } else {
        false
    }
}
fn leave_mutex(m: &MutexObject) -> bool {
    if let Some(w) = m.shared.get() {
        if w.slot(0).load(Ordering::Acquire) != os_thread_id() {
            crate::process::set_last_error(288);
            return false;
        }
        let depth = w.slot(1).load(Ordering::Acquire);
        if depth > 1 {
            w.slot(1).store(depth - 1, Ordering::Release);
        } else {
            w.slot(1).store(0, Ordering::Release);
            w.slot(0).store(0, Ordering::Release);
            w.wake();
            wake_multi_waiters(m);
        }
        return true;
    }
    let gate = sync_gate();
    let me = std::thread::current().id();
    let mut s = lock(&m.state);
    if m.shared.get().is_some() {
        drop(s);
        drop(gate);
        return leave_mutex(m);
    }
    if s.owner.as_ref() != Some(&me) {
        crate::process::set_last_error(288);
        return false;
    }
    if s.recursion > 1 {
        s.recursion -= 1;
    } else {
        s.recursion = 0;
        s.owner = None;
        if s.waiters > 0 {
            m.changed.notify_one();
        }
        drop(s);
        wake_multi_waiters(m);
    }
    true
}
fn critical_object(cs: usize) -> Option<Arc<MutexObject>> {
    lock(CRITICALS.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&cs)
        .cloned()
}
/// Après une prise : le fil courant tient la section.
/// RTL_CRITICAL_SECTION x86 : 24 octets, champs de 4 octets.
unsafe fn update_critical_fields(cs: *mut c_void, m: &MutexObject) {
    let depth = lock(&m.state).recursion;
    write_critical_fields(cs, depth);
}
/// Remet à zéro une CRITICAL_SECTION (40 octets en 64 bits, 24 en x86 :
/// écrire la forme 64 bits déborderait sur les données voisines).
unsafe fn reset_critical_fields(cs: *mut c_void, lock_count: i32, spin: usize) {
    if crate::wow32::active() {
        let p = cs as *mut u32;
        for (i, v) in [0, lock_count as u32, 0, 0, 0, spin as u32]
            .into_iter()
            .enumerate()
        {
            p.add(i).write_unaligned(v);
        }
        return;
    }
    std::ptr::write(
        cs as *mut CriticalSection,
        CriticalSection {
            debug_info: std::ptr::null_mut(),
            lock_count,
            recursion_count: 0,
            owning_thread: 0,
            lock_semaphore: 0,
            spin_count: spin,
        },
    );
}
pub unsafe extern "win64" fn initialize_critical_section(cs: *mut c_void) {
    if cs.is_null() {
        crate::process::set_last_error(87);
        return;
    }
    reset_critical_fields(cs, -1, 0);
    lock(CRITICALS.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(cs as usize, Arc::new(MutexObject::new(false)));
}
pub unsafe extern "win64" fn initialize_critical_section_and_spin_count(
    cs: *mut c_void,
    spin: u32,
) -> i32 {
    initialize_critical_section(cs);
    if cs.is_null() {
        return 0;
    }
    reset_critical_fields(cs, -1, spin as usize);
    1
}
/// SetCriticalSectionSpinCount (Microsoft Learn, synchapi.h) : « returns the
/// previous spin count for the critical section » (#2569). Le compte est
/// rangé dans le champ SpinCount de la section, comme à l'initialisation.
pub unsafe extern "win64" fn set_critical_section_spin_count(cs: *mut c_void, spin: u32) -> u32 {
    if cs.is_null() {
        return 0;
    }
    if crate::wow32::active() {
        let p = (cs as *mut u32).add(5);
        let old = p.read_unaligned();
        p.write_unaligned(spin);
        return old;
    }
    let c = cs as *mut CriticalSection;
    let old = (*c).spin_count as u32;
    (*c).spin_count = spin as usize;
    old
}
pub unsafe extern "win64" fn initialize_critical_section_ex(
    cs: *mut c_void,
    spin: u32,
    flags: u32,
) -> i32 {
    // Drapeaux RTL_CRITICAL_SECTION_FLAG_* (octet haut : NO_DEBUG_INFO,
    // DYNAMIC_SPIN, STATIC_INIT, RESOURCE_TYPE, FORCE_DEBUG_INFO…) : aucun
    // ne change le comportement ici ; le reste est réservé.
    if flags & !0xFF00_0000 != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    initialize_critical_section_and_spin_count(cs, spin & 0x00FF_FFFF)
}
pub unsafe extern "win64" fn enter_critical_section(cs: *mut c_void) {
    let Some(m) = critical_object(cs as usize) else {
        crate::process::set_last_error(87);
        return;
    };
    let _ = wait_mutex(&m, u32::MAX);
    update_critical_fields(cs, &m);
}
pub unsafe extern "win64" fn try_enter_critical_section(cs: *mut c_void) -> i32 {
    let Some(m) = critical_object(cs as usize) else {
        crate::process::set_last_error(87);
        return 0;
    };
    if try_mutex(&m) {
        update_critical_fields(cs, &m);
        1
    } else {
        0
    }
}
pub unsafe extern "win64" fn leave_critical_section(cs: *mut c_void) {
    let Some(m) = critical_object(cs as usize) else {
        crate::process::set_last_error(87);
        return;
    };
    // Les champs publics sont écrits tant que la section est encore tenue :
    // une fois rendue, un autre fil peut la prendre, finir et réutiliser sa
    // mémoire (souvent sur sa pile). Écrits après coup, ils écrasaient la
    // trame qui l'occupait désormais, ici le cookie de pile de V8 (#639).
    let depth = {
        let s = lock(&m.state);
        (s.owner.as_ref() == Some(&std::thread::current().id())).then_some(s.recursion)
    };
    if let Some(depth) = depth {
        write_critical_fields(cs, depth.saturating_sub(1));
    }
    let _ = leave_mutex(&m);
}

/// Champs publics d'une section tenue `depth` fois par le fil courant
/// (0 : libre).
unsafe fn write_critical_fields(cs: *mut c_void, depth: usize) {
    let (lock_count, owner) = if depth == 0 {
        (-1, 0)
    } else {
        (0, get_current_thread_id() as usize)
    };
    let recursion = depth.min(i32::MAX as usize) as i32;
    if crate::wow32::active() {
        let p = cs as *mut u32;
        p.add(1).write_unaligned(lock_count as u32);
        p.add(2).write_unaligned(recursion as u32);
        p.add(3).write_unaligned(owner as u32);
        return;
    }
    let p = cs as *mut CriticalSection;
    (*p).lock_count = lock_count;
    (*p).recursion_count = recursion;
    (*p).owning_thread = owner;
}
pub unsafe extern "win64" fn delete_critical_section(cs: *mut c_void) {
    if cs.is_null() {
        return;
    }
    lock(CRITICALS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&(cs as usize));
    reset_critical_fields(cs, 0, 0);
}
pub unsafe extern "win64" fn create_thread(
    _attrs: usize,
    stack: usize,
    start: usize,
    param: usize,
    flags: u32,
    id: *mut u32,
) -> usize {
    static NEXT_THREAD: AtomicU32 = AtomicU32::new(1);
    // CREATE_SUSPENDED (4) et STACK_SIZE_PARAM_IS_A_RESERVATION (0x10000) :
    // la pile d'un thread Linux est de toute façon réservée, pas engagée.
    if start == 0 || flags & !0x10004 != 0 {
        crate::process::set_last_error(if start == 0 { 87 } else { 50 });
        return 0;
    }
    let seq = NEXT_THREAD.fetch_add(1, Ordering::Relaxed);
    let state = Arc::new(ThreadObject::new(flags & 4 != 0));
    let handle = add_sync(SyncHandle::Thread(state.clone()), None);
    let mut builder = std::thread::Builder::new().name(format!("win-thread-{seq}"));
    if stack != 0 {
        builder = builder.stack_size(stack.max(64 * 1024));
    }
    let thread = state.clone();
    if let Err(e) = builder.spawn(move || {
        let os_tid = libc::syscall(libc::SYS_gettid) as i32;
        let _ = thread.rust_id.set(std::thread::current().id());
        super::thread_ctl::register(os_tid, &thread.slot);
        register_thread_object(os_tid, &thread);
        let mut s = lock(&thread.state);
        // L'identifiant rendu par CreateThread est celui que
        // GetCurrentThreadId donnera dans le thread : le créateur attend
        // qu'il soit connu, même pour un thread créé suspendu.
        s.win_tid = os_tid as u32;
        thread.changed.notify_all();
        while s.suspend_count != 0 {
            s = thread
                .changed
                .wait(s)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        s.running = true;
        drop(s);
        {
            // Même verrou que SetThreadAffinityMask/SetThreadPriority :
            // une demande faite pendant le démarrage n'est jamais perdue.
            let mut pending = lock(&thread.pending_cpus);
            if let Some(cpus) = pending.take() {
                crate::cpu::set_affinity(os_tid, &cpus);
            }
            super::kernel32_cpu::thread_started(os_tid, thread.priority.load(Ordering::Relaxed));
            thread.os_tid.store(os_tid, Ordering::Release);
        }
        CURRENT_THREAD.with(|c| *c.borrow_mut() = Some(thread.clone()));
        crate::process::thread_attach_current();
        let jump: *mut u64 = lock(&thread.exit_jump).as_mut_ptr();
        // Second retour (valeur 1) : ExitThread a déjà enregistré le code
        // et signalé le handle ; le thread se termine simplement ici.
        if winlux_thread_setjmp(jump) == 0 {
            let code = super::thread_ctl::root_call(start, param);
            finish_current_thread(code);
        }
        std::hint::black_box(&thread);
    }) {
        // Toujours journalisé, avec les limites en cause (#767).
        crate::log_warn!(
            "process",
            "CreateThread refusé ({e}) : {}",
            crate::crash::thread_limits_report()
        );
        remove_sync(handle);
        crate::process::set_last_error(8);
        return 0;
    }
    let tid = {
        let mut s = lock(&state.state);
        while s.win_tid == 0 {
            s = state
                .changed
                .wait(s)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        s.win_tid
    };
    if !id.is_null() {
        *id = tid;
    }
    handle
}

thread_local! {
    /// Objet de thread Win32 du thread courant (None pour le thread
    /// principal et les threads Rust internes).
    static CURRENT_THREAD: std::cell::RefCell<Option<Arc<ThreadObject>>> =
        const { std::cell::RefCell::new(None) };
    /// Objet de thread créé pour un thread qui ne vient pas de CreateThread
    /// (thread principal, threads de Winlux qui exécutent du code invité) :
    /// marqué terminé à la fin du thread.
    static ADOPTED: AdoptedThread = const { AdoptedThread(std::cell::RefCell::new(None)) };
}

struct AdoptedThread(std::cell::RefCell<Option<Arc<ThreadObject>>>);
impl Drop for AdoptedThread {
    fn drop(&mut self) {
        if let Some(thread) = self.0.borrow_mut().take() {
            let tid = thread.os_tid.load(Ordering::Acquire);
            super::thread_ctl::unregister(tid, &thread.slot);
            unregister_thread_object(tid);
            let mut s = lock(&thread.state);
            s.exit_code = 0;
            s.finished = true;
            thread.changed.notify_all();
            wake_multi_waiters(&*thread);
        }
    }
}

/// Threads Win32 vivants par tid Linux (OpenThread).
static THREADS_BY_TID: OnceLock<Mutex<HashMap<i32, std::sync::Weak<ThreadObject>>>> =
    OnceLock::new();
fn register_thread_object(tid: i32, t: &Arc<ThreadObject>) {
    lock(THREADS_BY_TID.get_or_init(|| Mutex::new(HashMap::new()))).insert(tid, Arc::downgrade(t));
}
fn unregister_thread_object(tid: i32) {
    lock(THREADS_BY_TID.get_or_init(|| Mutex::new(HashMap::new()))).remove(&tid);
}
/// Threads Windows vivants du processus (WINLUX_THREAD_DUMP, #2147).
pub(crate) fn thread_slots() -> Vec<(i32, Arc<ThreadObject>)> {
    let mut v: Vec<(i32, Arc<ThreadObject>)> =
        lock(THREADS_BY_TID.get_or_init(|| Mutex::new(HashMap::new())))
            .iter()
            .filter_map(|(&t, w)| Some((t, w.upgrade()?)))
            .collect();
    v.sort_by_key(|(t, _)| *t);
    v
}
fn thread_object_by_tid(tid: i32) -> Option<Arc<ThreadObject>> {
    lock(THREADS_BY_TID.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&tid)
        .and_then(std::sync::Weak::upgrade)
}

/// Objet de thread Win32 du thread courant, créé au besoin (thread
/// principal, threads internes) : DuplicateHandle(GetCurrentThread()) en
/// donne un vrai handle, que coreclr passe ensuite à SuspendThread depuis
/// le thread du ramasse-miettes.
pub(crate) fn current_thread_object() -> Arc<ThreadObject> {
    if let Some(t) = CURRENT_THREAD
        .try_with(|c| c.borrow().clone())
        .ok()
        .flatten()
    {
        return t;
    }
    if let Some(t) = ADOPTED.try_with(|a| a.0.borrow().clone()).ok().flatten() {
        return t;
    }
    let tid = unsafe { libc::syscall(libc::SYS_gettid) as i32 };
    let t = Arc::new(ThreadObject::new(false));
    {
        let mut s = lock(&t.state);
        s.win_tid = tid as u32;
        s.running = true;
    }
    t.os_tid.store(tid, Ordering::Release);
    let _ = t.rust_id.set(std::thread::current().id());
    if ADOPTED
        .try_with(|a| *a.0.borrow_mut() = Some(t.clone()))
        .is_ok()
    {
        super::thread_ctl::register(tid, &t.slot);
        register_thread_object(tid, &t);
    }
    t
}

/// Thread visé par un handle : pseudo-handle, handle de thread, ou rien.
fn thread_object_of(h: usize) -> Option<Arc<ThreadObject>> {
    if h == get_current_thread() {
        return Some(current_thread_object());
    }
    match lookup_sync(h)? {
        SyncHandle::Thread(t) => Some(t),
        _ => None,
    }
}

fn is_current(t: &ThreadObject) -> bool {
    t.os_tid.load(Ordering::Acquire) == unsafe { libc::syscall(libc::SYS_gettid) as i32 }
}

/// tid d'un thread démarré (None s'il attend encore son démarrage).
fn running_tid(t: &ThreadObject) -> Option<i32> {
    let s = lock(&t.state);
    s.running.then_some(s.win_tid as i32)
}

/// `GetThreadIOPendingFlag` : les E/S de Winlux sont synchrones vues du
/// thread (les E/S « overlapped » se terminent dans l'appel ou sur un autre
/// thread), donc aucun thread n'a d'E/S en attente. Le pool de threads de
/// .NET 9 la consulte depuis chaque thread de travail (#1072).
pub unsafe extern "win64" fn get_thread_io_pending_flag(_thread: usize, pending: *mut i32) -> i32 {
    if pending.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    *pending = 0;
    1
}

/// `SuspendThread`.
pub extern "win64" fn suspend_thread(h: usize) -> u32 {
    let Some(t) = thread_object_of(h) else {
        crate::process::set_last_error(6);
        return u32::MAX;
    };
    if t.is_foreign() {
        // Fil d'un autre processus (#2024, #3320) : accepté sans rien faire
        // seulement si son processus est déjà arrêté (NtSuspendProcess,
        // comme crashpad avant son instantané) ; sinon refus net.
        return foreign_suspend_count(&t);
    }
    {
        let mut s = lock(&t.state);
        if s.finished {
            crate::process::set_last_error(5);
            return u32::MAX;
        }
        if !s.running {
            // Pas encore démarré : il attend que le compte retombe à 0.
            let prev = s.suspend_count as u32;
            if prev >= super::thread_ctl::MAXIMUM_SUSPEND_COUNT {
                crate::process::set_last_error(super::thread_ctl::ERROR_SIGNAL_REFUSED);
                return u32::MAX;
            }
            s.suspend_count += 1;
            return prev;
        }
    }
    let Some(tid) = running_tid(&t) else {
        return 0;
    };
    match super::thread_ctl::suspend(&t.slot, tid) {
        Ok(prev) => prev,
        Err(e) => {
            crate::process::set_last_error(e);
            u32::MAX
        }
    }
}

/// `GetThreadContext`.
pub unsafe extern "win64" fn get_thread_context(h: usize, ctx: *mut u8) -> i32 {
    if ctx.is_null() {
        crate::process::set_last_error(998);
        return 0;
    }
    let Some(t) = thread_object_of(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if t.is_foreign() {
        // Fil d'un autre processus (#3320) : Rip et Rsp seulement, lus dans
        // /proc par le processus appelant, sous le contrôle ptrace du noyau.
        return foreign_get_context(&t, ctx);
    }
    if is_current(&t) {
        super::thread_ctl::get_own_context(ctx);
        return 1;
    }
    let Some(tid) = running_tid(&t) else {
        // Créé suspendu, jamais démarré : pas encore de registres.
        crate::process::set_last_error(31);
        return 0;
    };
    if super::thread_ctl::get_context(&t.slot, tid, ctx) {
        1
    } else {
        crate::process::set_last_error(5);
        0
    }
}

/// `SetThreadContext`.
pub unsafe extern "win64" fn set_thread_context(h: usize, ctx: *const u8) -> i32 {
    if ctx.is_null() {
        crate::process::set_last_error(998);
        return 0;
    }
    let Some(t) = thread_object_of(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if t.is_foreign() {
        crate::process::set_last_error(5);
        return 0;
    }
    if is_current(&t) {
        let flags = (ctx.add(0x30) as *const u32).read_unaligned();
        if flags & 0x1 != 0 {
            let mut copy = seh_context_copy(ctx);
            super::seh::rtl_restore_context(copy.as_mut_ptr(), std::ptr::null_mut());
        }
        return 1;
    }
    let Some(tid) = running_tid(&t) else {
        crate::process::set_last_error(31);
        return 0;
    };
    if super::thread_ctl::set_context(&t.slot, tid, ctx) {
        1
    } else {
        crate::process::set_last_error(5);
        0
    }
}

unsafe fn seh_context_copy(ctx: *const u8) -> Vec<u8> {
    std::slice::from_raw_parts(ctx, super::seh::CONTEXT_SIZE).to_vec()
}

/// `OpenThread` : handle vers un thread de ce processus par son identifiant.
pub extern "win64" fn open_thread(_access: u32, inherit: i32, tid: u32) -> usize {
    let me = unsafe { libc::syscall(libc::SYS_gettid) as u32 };
    let t = if tid == me {
        Some(current_thread_object())
    } else {
        thread_object_by_tid(tid as i32)
    };
    let Some(t) = t.or_else(|| open_foreign_thread(tid as i32)) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let h = add_sync(SyncHandle::Thread(t), None);
    crate::dlls::inherit::set(h, inherit != 0);
    h
}

/// Fil `tid` d'un autre processus du même compte (#2024). Sous Windows,
/// OpenThread ouvre le fil de tout processus du même compte : crashpad
/// ouvre ainsi chaque fil du processus planté. Refusé pour un fil d'un
/// autre compte, ou d'un processus qui n'est pas le sien (tid de /proc
/// absent de /proc/<pid>/task).
fn open_foreign_thread(tid: i32) -> Option<Arc<ThreadObject>> {
    let pid = foreign_thread_pid(tid)?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/stat")).ok()?;
    let (_, start) = thread_stat_state_start(&stat)?;
    let t = ThreadObject::new(false);
    t.os_tid.store(tid, Ordering::Release);
    t.foreign_pid.store(pid, Ordering::Release);
    t.foreign_start.store(start, Ordering::Release);
    lock(&t.state).win_tid = tid as u32;
    Some(Arc::new(t))
}

/// PID du processus d'un fil `tid` d'un autre processus du même compte
/// réel, d'après /proc/<tid>/status (Tgid, Uid).
fn foreign_thread_pid(tid: i32) -> Option<i32> {
    if tid <= 0 {
        return None;
    }
    let status = std::fs::read_to_string(format!("/proc/{tid}/status")).ok()?;
    let pid = foreign_thread_owner(
        &status,
        unsafe { libc::getuid() },
        std::process::id() as i32,
    )?;
    std::path::Path::new(&format!("/proc/{pid}/task/{tid}"))
        .exists()
        .then_some(pid)
}

/// Garde-fou de sécurité de #2024 : le processus (Tgid) du fil décrit par
/// `status`, seulement si son uid réel est `my_uid` et que ce n'est pas le
/// processus courant. Un fil d'un autre compte ne s'ouvre jamais.
fn foreign_thread_owner(status: &str, my_uid: u32, my_pid: i32) -> Option<i32> {
    let field = |name: &str| -> Option<u32> {
        status
            .lines()
            .find_map(|l| l.strip_prefix(name))?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    let pid = field("Tgid:")? as i32;
    let uid = field("Uid:")?;
    (uid == my_uid && pid != my_pid).then_some(pid)
}

/// État (champ 3) et starttime (champ 22) d'une ligne de
/// /proc/<pid>/task/<tid>/stat ; le nom (champ 2) peut contenir espaces et
/// parenthèses, d'où la lecture après la dernière « ) » (proc(5)).
fn thread_stat_state_start(stat: &str) -> Option<(char, u64)> {
    let rest = &stat[stat.rfind(')')? + 1..];
    let mut fields = rest.split_whitespace();
    let state = fields.next()?.chars().next()?;
    // Après l'état (champ 3), le starttime est le 19e champ suivant.
    let start = fields.nth(18)?.parse().ok()?;
    Some((state, start))
}

/// Pointeur de pile et d'instruction d'un fil, d'après
/// /proc/<pid>/task/<tid>/syscall (proc(5)) : « nr a1 … a6 sp pc » dans un
/// appel système, « -1 sp pc » bloqué hors appel, « running » s'il tourne
/// (rien alors).
fn syscall_sp_pc(text: &str) -> Option<(u64, u64)> {
    let fields: Vec<&str> = text.split_whitespace().collect();
    if fields.len() < 3 {
        return None;
    }
    let hex = |f: &str| u64::from_str_radix(f.strip_prefix("0x")?, 16).ok();
    Some((
        hex(fields[fields.len() - 2])?,
        hex(fields[fields.len() - 1])?,
    ))
}

/// Garde-fou de #3320, refait à chaque appel : l'état du fil si son status
/// et sa ligne stat disent toujours le même compte réel (`my_uid`), le même
/// processus (`pid`, jamais le courant) et le même starttime qu'à
/// l'ouverture. Un tid réattribué à un autre processus est refusé.
fn foreign_thread_still_same(
    status: &str,
    stat: &str,
    my_uid: u32,
    my_pid: i32,
    pid: i32,
    start: u64,
) -> Option<char> {
    let owner = foreign_thread_owner(status, my_uid, my_pid)?;
    let (state, now_start) = thread_stat_state_start(stat)?;
    (owner == pid && now_start == start).then_some(state)
}

impl ThreadObject {
    /// État actuel d'un fil d'un autre processus, s'il est toujours celui
    /// ouvert par OpenThread (#3320). Lu par le processus appelant, avec
    /// ses propres droits.
    fn foreign_state(&self) -> Option<char> {
        let pid = self.foreign_pid.load(Ordering::Acquire);
        let tid = self.os_tid.load(Ordering::Acquire);
        if pid == 0 || tid <= 0 {
            return None;
        }
        let status = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/status")).ok()?;
        let stat = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/stat")).ok()?;
        foreign_thread_still_same(
            &status,
            &stat,
            unsafe { libc::getuid() },
            std::process::id() as i32,
            pid,
            self.foreign_start.load(Ordering::Acquire),
        )
    }
}

/// SuspendThread et ResumeThread sur un fil d'un autre processus (#3320) :
/// 1 (« suspendu par la suspension du processus ») et rien d'autre, ni
/// signal ni compteur, seulement si ce fil est arrêté (état T) ; sinon
/// ERROR_ACCESS_DENIED. Crashpad suspend le processus planté avant de
/// lire ses fils et écarte tout fil dont SuspendThread échoue.
fn foreign_suspend_count(t: &ThreadObject) -> u32 {
    if t.foreign_state() == Some('T') {
        1
    } else {
        crate::process::set_last_error(5);
        u32::MAX
    }
}

/// GetThreadContext sur un fil d'un autre processus (#3320) : Rip et Rsp
/// de /proc/<pid>/task/<tid>/syscall, que le noyau ne laisse lire qu'à un
/// appelant autorisé à s'y attacher (ptrace, Yama). ContextFlags ne vaut
/// que CONTEXT_AMD64 : SegCs, SegSs et EFlags ne sont pas connus, donc
/// CONTEXT_CONTROL n'est pas annoncé ; le reste du CONTEXT est laissé tel
/// que l'appelant l'a passé.
unsafe fn foreign_get_context(t: &ThreadObject, ctx: *mut u8) -> i32 {
    const CONTEXT_AMD64: u32 = 0x0010_0000;
    let pid = t.foreign_pid.load(Ordering::Acquire);
    let tid = t.os_tid.load(Ordering::Acquire);
    let read = || {
        t.foreign_state()?;
        let text = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/syscall")).ok()?;
        let regs = syscall_sp_pc(&text)?;
        // Revérifié après la lecture : le fil lu est toujours celui ouvert.
        t.foreign_state()?;
        Some(regs)
    };
    let Some((sp, pc)) = read() else {
        crate::process::set_last_error(5);
        return 0;
    };
    (ctx.add(0x30) as *mut u32).write_unaligned(CONTEXT_AMD64);
    (ctx.add(0x98) as *mut u64).write_unaligned(sp);
    (ctx.add(0xF8) as *mut u64).write_unaligned(pc);
    1
}

impl ThreadObject {
    pub(crate) fn is_foreign(&self) -> bool {
        self.foreign_pid.load(Ordering::Acquire) != 0
    }

    /// Fil d'un autre processus : relu dans /proc, marqué fini quand il
    /// n'existe plus ou n'est plus qu'un zombie. Son code de sortie n'est
    /// pas connu d'ici : 0. Vrai s'il est fini.
    fn refresh_foreign(&self) -> bool {
        let pid = self.foreign_pid.load(Ordering::Acquire);
        if pid == 0 {
            return lock(&self.state).finished;
        }
        let tid = self.os_tid.load(Ordering::Acquire);
        let alive = std::fs::read_to_string(format!("/proc/{pid}/task/{tid}/stat"))
            .ok()
            .and_then(|s| {
                let i = s.rfind(')')?;
                s[i + 1..].trim_start().chars().next()
            })
            .is_some_and(|c| c != 'Z' && c != 'X');
        let mut s = lock(&self.state);
        if !alive && !s.finished {
            s.finished = true;
            s.exit_code = 0;
            self.changed.notify_all();
        }
        s.finished
    }
}

/// Champs de THREAD_BASIC_INFORMATION pour un handle de fil (#2024) :
/// (code de sortie ou STATUS_PENDING, TEB, PID, TID, priorité relative).
/// Le TEB d'un fil d'un autre processus est lu dans l'annuaire que ce
/// processus publie (`process::foreign_teb_of_tid`).
pub(crate) fn thread_basic_info(h: usize) -> Option<(u32, usize, u32, u32, i32)> {
    let me = std::process::id();
    if h == get_current_thread() {
        let tid = unsafe { libc::syscall(libc::SYS_gettid) as u32 };
        return Some((0x103, crate::process::teb(), me, tid, 0));
    }
    let Some(SyncHandle::Thread(t)) = lookup_sync(h) else {
        return None;
    };
    let finished = t.refresh_foreign();
    let tid = t.os_tid.load(Ordering::Acquire);
    let pid = match t.foreign_pid.load(Ordering::Acquire) {
        0 => me as i32,
        p => p,
    };
    let teb = if finished || tid == 0 {
        0
    } else if pid == me as i32 {
        crate::process::teb_of_tid(tid).unwrap_or(0)
    } else {
        crate::process::foreign_teb_of_tid(pid, tid).unwrap_or(0)
    };
    let s = lock(&t.state);
    let status = if s.finished { s.exit_code } else { 0x103 };
    let win_tid = if s.win_tid != 0 {
        s.win_tid
    } else {
        tid as u32
    };
    Some((
        status,
        teb,
        pid as u32,
        win_tid,
        t.priority.load(Ordering::Relaxed),
    ))
}

/// Relecture d'un fil d'un autre processus pendant une attente : rien ne
/// nous prévient de sa fin.
const FOREIGN_THREAD_POLL_MS: u32 = 10;

/// Termine le thread Win32 courant : rappels DLL_THREAD_DETACH, libération
/// du TEB, puis signalement du handle avec son code de sortie. Appelé à la
/// fin naturelle de la procédure du thread et par ExitThread.
/// `ExitThread` : enregistre le code, signale le handle puis revient au pont
/// de thread par le contexte sauvé à son démarrage. Sur un thread qui n'a
/// pas été créé par CreateThread (thread principal, threads internes), on
/// retombe sur pthread_exit.
pub(crate) fn exit_current_thread(code: u32) -> ! {
    let jump = CURRENT_THREAD
        .try_with(|c| c.borrow().as_ref().map(|t| lock(&t.exit_jump).as_mut_ptr()))
        .ok()
        .flatten();
    finish_current_thread(code);
    match jump {
        Some(jump) => unsafe { winlux_thread_longjmp(jump, 1) },
        None => unsafe { libc::pthread_exit(code as usize as *mut c_void) },
    }
}

pub(crate) fn finish_current_thread(code: u32) {
    // WINLUX_THREAD_TRACE / WINLUX_APITRACE (#2405) : fin du fil.
    super::fil_trace::note_end(code);
    crate::process::thread_detach_current();
    release_iocp_slots_for_current_thread();
    let thread = CURRENT_THREAD
        .try_with(|c| c.borrow_mut().take())
        .ok()
        .flatten();
    if let Some(thread) = thread {
        let tid = thread.os_tid.load(Ordering::Acquire);
        super::thread_ctl::unregister(tid, &thread.slot);
        unregister_thread_object(tid);
        let _gate = sync_gate();
        let mut s = lock(&thread.state);
        s.exit_code = code;
        s.finished = true;
        thread.changed.notify_all();
        wake_multi_waiters(&*thread);
    }
}
pub(crate) fn split_windows_command_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut arg = String::new();
    let mut chars = line.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if c == '\\' {
            let mut slashes = 1usize;
            while chars.peek() == Some(&'\\') {
                chars.next();
                slashes += 1;
            }
            if chars.peek() == Some(&'"') {
                chars.next();
                arg.extend(std::iter::repeat_n('\\', slashes / 2));
                if slashes % 2 == 1 {
                    arg.push('"')
                } else {
                    quoted = !quoted;
                }
            } else {
                arg.extend(std::iter::repeat_n('\\', slashes));
            }
            continue;
        }
        if c == '"' {
            quoted = !quoted;
            continue;
        }
        if c.is_whitespace() && !quoted {
            if !arg.is_empty() {
                out.push(std::mem::take(&mut arg));
            }
            continue;
        }
        arg.push(c);
    }
    if !arg.is_empty() {
        out.push(arg);
    }
    out
}
fn process_error(e: &std::io::Error) -> u32 {
    io_error_code(e)
}
/// Variables de l'hôte Linux qu'un programme Windows ne transmet pas de
/// lui-même dans un bloc d'environnement : affichage, session, bus, et la
/// configuration de Winlux. Elles passent sous les valeurs du bloc.
fn linux_plumbing_env() -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    const KEEP: &[&str] = &[
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_RUNTIME_DIR",
        "XDG_SESSION_TYPE",
        "DBUS_SESSION_BUS_ADDRESS",
        "PULSE_SERVER",
    ];
    std::env::vars_os()
        .filter(|(k, _)| {
            let k = k.to_string_lossy();
            KEEP.contains(&k.as_ref())
                || (k.starts_with("WINLUX_")
                    && !matches!(k.as_ref(), "WINLUX_COMMAND_LINE" | "WINLUX_SERVICE_NAME"))
        })
        .collect()
}

unsafe fn parse_environment_block(
    block: *const c_void,
    unicode: bool,
) -> Result<Option<Vec<(String, String)>>, u32> {
    if block.is_null() {
        return Ok(None);
    }
    let mut env = HashMap::<String, (String, String)>::new();
    if unicode {
        let p = block as *const u16;
        let mut off = 0usize;
        loop {
            if off >= 524_288 {
                return Err(87);
            }
            let mut end = off;
            while end < 524_288 && *p.add(end) != 0 {
                end += 1;
            }
            if end == 524_288 {
                return Err(87);
            }
            if end == off {
                break;
            }
            let entry = String::from_utf16(std::slice::from_raw_parts(p.add(off), end - off))
                .map_err(|_| 1113u32)?;
            off = end + 1;
            insert_env_entry(&entry, &mut env);
        }
    } else {
        let p = block as *const u8;
        let mut off = 0usize;
        loop {
            if off >= 1_048_576 {
                return Err(87);
            }
            let mut end = off;
            while end < 1_048_576 && *p.add(end) != 0 {
                end += 1;
            }
            if end == 1_048_576 {
                return Err(87);
            }
            if end == off {
                break;
            }
            let entry = crate::dlls::decode_ansi(std::slice::from_raw_parts(p.add(off), end - off));
            off = end + 1;
            insert_env_entry(&entry, &mut env);
        }
    }
    Ok(Some(env.into_values().collect()))
}
fn insert_env_entry(entry: &str, env: &mut HashMap<String, (String, String)>) {
    let start = if entry.starts_with('=') { 1 } else { 0 };
    if let Some(i) = entry[start..].find('=') {
        let split = start + i;
        let name = &entry[..split];
        let value = &entry[split + 1..];
        if !name.is_empty() {
            env.insert(name.to_lowercase(), (name.to_string(), value.to_string()));
        }
    }
}
/// Descripteur Linux d'un handle de fichier ou d'un handle standard.
pub(crate) fn fd_of_handle(h: usize) -> Option<i32> {
    use std::os::unix::io::AsRawFd;
    let h = canon_std(h);
    match h as isize {
        -10 => return Some(0),
        -11 => return Some(1),
        -12 => return Some(2),
        _ => {}
    }
    let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
    match handles.get(&h)? {
        FileHandle::File(f) => Some(lock(f).as_raw_fd()),
    }
}
/// Le descripteur est-il un tube (CreatePipe, `|` du shell) ?
/// Tube anonyme (FIFO) ou tube nommé (socket Unix) : une lecture de 0 octet
/// y signifie que l'autre bout est fermé.
/// Attend qu'un tube ait des données à lire. Faux : tube fermé à l'autre
/// bout sans rien à lire (ERROR_BROKEN_PIPE).
/// Lecture synchrone d'un tube en attente dans un fil : CancelSynchronousIo
/// la réveille par son eventfd (#644).
struct SyncPipeWait {
    cancelled: std::sync::atomic::AtomicBool,
    wake: std::os::fd::OwnedFd,
}

/// Attentes de lecture synchrone en cours, par identifiant de fil Windows.
fn sync_pipe_waits() -> &'static Mutex<HashMap<u32, Arc<SyncPipeWait>>> {
    static W: OnceLock<Mutex<HashMap<u32, Arc<SyncPipeWait>>>> = OnceLock::new();
    W.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Issue de l'attente d'un tube lisible.
#[derive(Debug, PartialEq)]
enum PipeWait {
    Readable,
    Closed,
    Cancelled,
}

/// Attend qu'un tube soit lisible, comme une lecture synchrone de Windows :
/// CancelSynchronousIo sur ce fil l'interrompt (ERROR_OPERATION_ABORTED).
/// libuv ferme ainsi ses tubes : il annule la lecture de zéro octet de son
/// fil de lecture et attend qu'il en sorte (#644).
fn wait_pipe_readable_cancellable(fd: i32) -> PipeWait {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    let raw = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    if raw < 0 {
        return if wait_pipe_readable(fd) {
            PipeWait::Readable
        } else {
            PipeWait::Closed
        };
    }
    let me = get_current_thread_id();
    let wait = Arc::new(SyncPipeWait {
        cancelled: std::sync::atomic::AtomicBool::new(false),
        wake: unsafe { OwnedFd::from_raw_fd(raw) },
    });
    lock(sync_pipe_waits()).insert(me, wait.clone());
    let outcome = loop {
        let mut p = [
            libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wait.wake.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        if wait.cancelled.load(Ordering::Acquire) {
            break PipeWait::Cancelled;
        }
        let r = unsafe { libc::poll(p.as_mut_ptr(), 2, -1) };
        if r < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            break PipeWait::Closed;
        }
        if wait.cancelled.load(Ordering::Acquire) {
            break PipeWait::Cancelled;
        }
        if p[0].revents & libc::POLLIN != 0 {
            break PipeWait::Readable;
        }
        if p[0].revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            break PipeWait::Closed;
        }
    };
    let mut waits = lock(sync_pipe_waits());
    if waits.get(&me).is_some_and(|w| Arc::ptr_eq(w, &wait)) {
        waits.remove(&me);
    }
    outcome
}

/// CancelSynchronousIo : vrai si le fil `tid` attendait une lecture
/// synchrone de tube, désormais annulée.
pub(crate) fn cancel_sync_pipe_wait(tid: u32) -> bool {
    use std::os::fd::AsRawFd;
    let Some(wait) = lock(sync_pipe_waits()).get(&tid).cloned() else {
        return false;
    };
    wait.cancelled.store(true, Ordering::Release);
    let one: u64 = 1;
    unsafe {
        libc::write(
            wait.wake.as_raw_fd(),
            (&one as *const u64).cast(),
            std::mem::size_of::<u64>(),
        )
    };
    true
}

fn wait_pipe_readable(fd: i32) -> bool {
    loop {
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let r = unsafe { libc::poll(&mut p, 1, -1) };
        if r < 0 {
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return false;
        }
        if p.revents & libc::POLLIN != 0 {
            return true;
        }
        if p.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return false;
        }
    }
}
fn fd_is_pipe(fd: i32) -> bool {
    file_type_of_fd(fd) == 3
}
/// Entrée/sortie standard d'un enfant d'après un handle de STARTUPINFO :
/// 0 ou INVALID_HANDLE_VALUE → rien (/dev/null), sinon une copie du fd.
fn stdio_for_handle(h: usize, _which: i32) -> Option<std::process::Stdio> {
    if h == 0 || h == usize::MAX {
        return Some(std::process::Stdio::null());
    }
    let fd = fd_of_handle(h)?;
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return None;
    }
    let owned = unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(copy) };
    Some(std::process::Stdio::from(owned))
}
/// Handle de processus Windows pour un enfant lancé ailleurs (ShellExecuteEx).
pub(crate) fn add_child_process(child: Child) -> usize {
    let object = Arc::new(ProcessObject {
        state: Mutex::new(ProcessState {
            pid: child.id() as i32,
            child: Some(child),
            foreign: None,
            exit_code: 259,
            suspended: false,
        }),
        changed: Condvar::new(),
    });
    add_sync(SyncHandle::Process(object), None)
}
#[repr(C)]
pub struct SecurityAttributes {
    pub length: u32,
    pub descriptor: *mut c_void,
    pub inherit: i32,
}
/// `CreatePipe` : tube anonyme Linux, lu et écrit par ReadFile/WriteFile.
pub unsafe extern "win64" fn create_pipe(
    read: *mut usize,
    write: *mut usize,
    sa: *const SecurityAttributes,
    _size: u32,
) -> i32 {
    if read.is_null() || write.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let mut fds = [0i32; 2];
    if libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) != 0 {
        crate::process::set_last_error(8);
        return 0;
    }
    let r: File = std::os::unix::io::FromRawFd::from_raw_fd(fds[0]);
    let w: File = std::os::unix::io::FromRawFd::from_raw_fd(fds[1]);
    *read = insert_file(r);
    *write = insert_file(w);
    crate::dlls::inherit::from_security_attributes(*read, sa as usize);
    crate::dlls::inherit::from_security_attributes(*write, sa as usize);
    1
}

/// Nom de programme Windows (`.exe`, `.com`) : sans fichier, CreateProcess échoue.
fn is_windows_program_name(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("com"))
}

/// ERROR_PATH_NOT_FOUND si le dossier du programme manque, sinon
/// ERROR_FILE_NOT_FOUND.
fn missing_program_error(path: &std::path::Path) -> u32 {
    match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() && !dir.is_dir() => 3,
        _ => 2,
    }
}

unsafe fn create_process_common(
    application: Option<String>,
    command_line: *const u8,
    inherit_handles: i32,
    creation_flags: u32,
    environment: Option<Vec<(String, String)>>,
    current_directory: *const u8,
    startup: *const StartupInfoA,
    info: *mut ProcessInformation,
) -> i32 {
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    // Le débogage (DEBUG_PROCESS, DEBUG_ONLY_THIS_PROCESS) n'est pas pris en
    // charge ; les classes de priorité, consoles, groupes et
    // STARTUPINFOEX sont acceptés (sans effet ou traduits plus bas).
    if creation_flags & (0x1 | 0x2) != 0 {
        crate::process::set_last_error(50);
        return 0;
    }
    if !startup.is_null() && (*startup).cb < std::mem::size_of::<StartupInfoA>() as u32 {
        crate::process::set_last_error(87);
        return 0;
    }
    let line = if command_line.is_null() {
        String::new()
    } else {
        crate::dlls::cstr(command_line)
    };
    crate::trace!(
        "CreateProcess : application {application:?}, ligne {line:?}, options {creation_flags:#x}"
    );
    let mut args = split_windows_command_line(&line);
    let app_dir =
        crate::loader::main_module().and_then(|m| m.path.parent().map(|d| d.to_path_buf()));
    let exe = if let Some(app) = application {
        if !args.is_empty() {
            args.remove(0);
        }
        app
    } else if !args.is_empty() {
        // `C:\Program Files\App\app.exe arg` sans guillemets : comme Windows,
        // on essaie les préfixes de plus en plus longs.
        let mut taken = 1;
        if !line.trim_start().starts_with('"') {
            for n in 2..=args.len() {
                let candidate = args[..n].join(" ");
                if crate::launch::looks_like_path(&candidate)
                    && crate::launch::find_program(&candidate, app_dir.as_deref()).is_some()
                {
                    taken = n;
                }
            }
        }
        args.drain(..taken).collect::<Vec<_>>().join(" ")
    } else {
        crate::process::set_last_error(87);
        return 0;
    };
    let mut host_path = crate::launch::find_program(&exe, app_dir.as_deref())
        .unwrap_or_else(|| crate::paths::to_linux(&exe));
    if !host_path.exists() && crate::dlls::shell32::is_explorer(&exe) {
        // `explorer.exe [/select,]CHEMIN` : l'Explorateur Winlux de la session,
        // comme par ShellExecute (une seule version de l'Explorateur).
        if let Some(Ok((opener, argv))) = crate::dlls::shell32::explorer(&args.join(" ")) {
            host_path = opener;
            args = argv;
        }
    }
    // Fichier de commandes (.bat, .cmd) : exécuté par le cmd.exe intégré,
    // avec la ligne `cmd.exe /c ""fichier" arguments"` (#684).
    let line = if host_path.is_file()
        && host_path.extension().is_some_and(|e| {
            let e = e.to_string_lossy().to_ascii_lowercase();
            e == "bat" || e == "cmd"
        }) {
        let win = crate::paths::to_windows(&host_path);
        // Arguments tels que l'appelant les a écrits, guillemets compris.
        let (_, raw) = crate::cmd::split_program_word(&line);
        let raw = raw.trim();
        let tail = if raw.is_empty() {
            format!("\"\"{win}\"\"")
        } else {
            format!("\"\"{win}\" {raw}\"")
        };
        host_path = crate::paths::builtin_tool_path("cmd.exe");
        args = vec!["/c".to_string(), tail.clone()];
        format!("C:\\Windows\\system32\\cmd.exe /c {tail}")
    } else {
        line
    };
    // msiexec.exe, reg.exe et regedit.exe intégrés : pas de fichier sur disque.
    let mut builtin_tool = host_path.as_os_str() == "cmd.exe"
        || (crate::paths::is_program_stub(&host_path) && crate::cmd::is_cmd(&host_path));
    if (!host_path.exists() || crate::paths::is_program_stub(&host_path))
        && crate::msi::is_msiexec(&host_path)
    {
        // msiexec.exe est intégré au runtime : `winlux msiexec.exe …`.
        host_path = crate::paths::builtin_tool_path("msiexec.exe");
        builtin_tool = true;
    }
    if (!host_path.exists() || crate::paths::is_program_stub(&host_path))
        && (crate::registry::cli::is_reg(&host_path)
            || crate::registry::cli::is_regedit(&host_path)
            || crate::cmd::is_cmd(&host_path)
            || crate::cmd::powershell::is_powershell(&host_path)
            || crate::cmd::tools::tool_name(&host_path).is_some())
    {
        // reg.exe, regedit.exe et cmd.exe sont intégrés au runtime eux aussi.
        let name = host_path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let name = if name.ends_with(".exe") || name.ends_with(".com") {
            name
        } else {
            format!("{name}.exe")
        };
        // Le chemin absolu du fichier témoin de l'outil, pas un nom que
        // l'enfant chercherait de nouveau dans son dossier courant, où un
        // autre programme du même nom passerait avant l'outil (#1562, #1563).
        host_path = if crate::cmd::powershell::is_powershell(&host_path) {
            crate::paths::powershell_stub().unwrap_or_else(|| std::path::PathBuf::from(name))
        } else {
            crate::paths::builtin_tool_path(&name)
        };
        builtin_tool = true;
    }
    // Programme Windows introuvable (Powershell.exe lancé par ScreenToGif) :
    // échec rendu à l'appelant, comme sous Windows, au lieu de lancer un
    // runtime qui écrit « lecture impossible » sur stderr (#1133).
    if !builtin_tool && !host_path.exists() && is_windows_program_name(&host_path) {
        crate::trace!("CreateProcess : {exe:?} introuvable");
        crate::process::set_last_error(missing_program_error(&host_path));
        return 0;
    }
    // Un « .exe » qui est en réalité un programme Linux (ELF ou script
    // « #! », par exemple un lien bash.exe → /usr/bin/bash) s'exécute
    // directement : c'est ainsi que les outils Linux s'offrent aux
    // programmes Windows qui cherchent un .exe (Git Bash de Claude Code).
    let is_pe = !crate::launch::is_linux_program(&host_path)
        && (host_path
            .extension()
            .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("exe"))
            || (host_path.is_file() && crate::launch::is_windows_program(&host_path))
            // Fichier témoin d'un outil intégré (more.com) : `winlux témoin`.
            || (builtin_tool && crate::paths::is_program_stub(&host_path)));
    let suspended = creation_flags & 4 != 0;
    let mut target = Vec::<std::ffi::OsString>::new();
    if is_pe {
        let runtime = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                crate::process::set_last_error(process_error(&e));
                return 0;
            }
        };
        target.push(runtime.into_os_string());
        target.push(host_path.into_os_string());
        target.extend(args.iter().map(std::ffi::OsString::from));
    } else if crate::launch::is_desktop_entry(&host_path) {
        // Lanceur d'appli Linux : on exécute sa ligne `Exec=`.
        let files = crate::launch::linux_args(&args);
        let Some((argv, _terminal)) = crate::launch::desktop_command(&host_path, &files) else {
            crate::process::set_last_error(193);
            return 0;
        };
        target.extend(argv.into_iter().map(std::ffi::OsString::from));
    } else {
        // Appli Linux : les chemins Windows des arguments deviennent Linux.
        // Un outil Linux déguisé en .exe (bash.exe pour Git Bash) reçoit en
        // plus ses scripts avec les chemins Windows et MSYS traduits.
        let disguised = crate::launch::is_disguised_linux_tool(&host_path);
        target.push(host_path.into_os_string());
        target.extend(
            crate::launch::linux_args(&args)
                .into_iter()
                .map(|a| {
                    if disguised {
                        crate::launch::msys_script(&a)
                    } else {
                        a
                    }
                })
                .map(std::ffi::OsString::from),
        );
    }
    // Même .exe que nous (enfants de Chromium) : même adresse d'image (#767).
    let same_base = if is_pe {
        target
            .get(1)
            .and_then(|p| crate::loader::base_for_child(std::path::Path::new(p)))
    } else {
        None
    };
    // Programme Windows suspendu : il se fige lui-même une fois chargé
    // (image, DLL et PEB en place, aucun code du programme exécuté),
    // comme sous Windows. Le bac à sable de Chromium lit puis écrit alors
    // sa mémoire (ReadProcessMemory, WriteProcessMemory) avant ResumeThread.
    let mut cmd = if suspended && !is_pe {
        let mut c = Command::new("/bin/sh");
        c.arg("-c")
            .arg("kill -STOP $$; exec \"$@\"")
            .arg("winlux-suspended")
            .args(target.iter());
        c
    } else {
        let mut i = target.into_iter();
        let exe = i.next().unwrap();
        let mut c = Command::new(exe);
        c.args(i);
        c
    };
    if !current_directory.is_null() {
        let cwd = crate::paths::to_linux(&crate::dlls::cstr(current_directory));
        cmd.current_dir(cwd);
    }
    // EXTENDED_STARTUPINFO_PRESENT + PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE :
    // le programme s'attache à la pseudo-console (pty) de CreatePseudoConsole.
    let mut pseudo_console = false;
    // Le descripteur 2 de l'enfant est-il la sortie d'erreur que le
    // programme lui donne (STARTF_USESTDHANDLES) ? (#2515)
    let mut program_stderr = false;
    if creation_flags & 0x0008_0000 != 0
        && !startup.is_null()
        && (*startup).cb as usize >= std::mem::size_of::<StartupInfoA>() + 8
    {
        let list = std::ptr::read_unaligned(
            (startup as *const u8).add(std::mem::size_of::<StartupInfoA>()) as *const usize,
        );
        if let Some(console) = crate::dlls::kernel32_node::proc_thread_attribute(
            list,
            crate::dlls::kernel32_node::PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
        ) {
            if !crate::dlls::console_input::attach_pseudo_console(&mut cmd, console) {
                crate::process::set_last_error(6);
                return 0;
            }
            pseudo_console = true;
        }
    }
    // STARTF_USESTDHANDLES : entrée, sortie et erreur du programme lancé
    // (tubes de CreatePipe, fichiers, ou handles standard du parent).
    if !pseudo_console && !startup.is_null() && (*startup).flags & 0x100 != 0 {
        let s = &*startup;
        match (
            stdio_for_handle(s.std_input, 0),
            stdio_for_handle(s.std_output, 1),
            stdio_for_handle(s.std_error, 2),
        ) {
            (Some(i), Some(o), Some(e)) => {
                cmd.stdin(i).stdout(o).stderr(e);
                program_stderr = true;
            }
            _ => {
                crate::process::set_last_error(6);
                return 0;
            }
        }
    }
    // Handles hérités par un programme Windows (voir `inherit`) :
    // STARTUPINFOEX.lpAttributeList (décalage 104) peut en restreindre la
    // liste (PROC_THREAD_ATTRIBUTE_HANDLE_LIST).
    let passed = if is_pe && inherit_handles != 0 {
        let list = if creation_flags & 0x80000 != 0 && !startup.is_null() && (*startup).cb >= 112 {
            crate::dlls::kernel32_node::attribute_handle_list(std::ptr::read_unaligned(
                (startup as *const u8).add(104) as *const usize,
            ))
        } else {
            None
        };
        Some(crate::dlls::inherit::prepare(list.as_deref()))
    } else {
        None
    };
    // DETACHED_PROCESS / CREATE_NEW_PROCESS_GROUP : nouveau groupe de processus.
    if !pseudo_console && creation_flags & (0x8 | 0x200) != 0 {
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    }
    if let Some(env) = environment {
        cmd.env_clear();
        if is_pe {
            // Un bloc d'environnement Windows ne connaît pas l'affichage ni
            // la configuration de Winlux : Chromium en construit un sans
            // DISPLAY pour son processus GPU, qui basculait alors sans
            // fenêtre et échouait en boucle (#996).
            for (key, value) in linux_plumbing_env() {
                cmd.env(key, value);
            }
        }
        for (key, value) in env {
            cmd.env(key, value);
        }
    }
    // Programme Windows : il reçoit la ligne de commande exacte de
    // l'appelant, premier mot compris (Claude Code se relance sous le nom
    // « rg » pour servir de ripgrep).
    if is_pe && !line.trim().is_empty() {
        cmd.env("WINLUX_COMMAND_LINE", &line);
    }
    cmd.env_remove(crate::dlls::inherit::ENV);
    cmd.env_remove(crate::process::SUSPENDED_ENV);
    cmd.env_remove(crate::loader::SAME_BASE_ENV);
    forget_parent_identity(&mut cmd);
    if !is_pe {
        // Programme Linux : il retrouve le thème Qt de la session (#1773).
        crate::session_env::restore_for_linux(&mut cmd);
    }
    if let Some(b) = same_base.as_ref() {
        cmd.env(crate::loader::SAME_BASE_ENV, b);
    }
    if suspended && is_pe {
        cmd.env(crate::process::SUSPENDED_ENV, "1");
    }
    if let Some(p) = passed.as_ref().filter(|p| !p.env.is_empty()) {
        cmd.env(crate::dlls::inherit::ENV, &p.env);
    }
    // Guichet de handles de l'enfant (DuplicateHandle vers lui, même
    // suspendu) : ouvert ici, hérité, renommé d'après son PID.
    cmd.env_remove(crate::dlls::handle_broker::ENV);
    // Lignes de diagnostic de l'enfant (#2515) : jamais dans la sortie
    // d'erreur qu'un programme Windows lui donne, que son parent lit comme
    // une donnée ; elles vont à notre propre descripteur de diagnostic,
    // passé en copie héritable le temps du lancement.
    cmd.env_remove(crate::log::DIAG_FD_ENV);
    let _diag_copy: Option<std::os::fd::OwnedFd> =
        if is_pe && (program_stderr || pseudo_console || crate::log::diag_fd() != 2) {
            let d = crate::log::diag_fd();
            let copy = if d >= 0 {
                libc::fcntl(d, libc::F_DUPFD, 3)
            } else {
                -1
            };
            cmd.env(crate::log::DIAG_FD_ENV, copy.to_string());
            (copy >= 0).then(|| <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(copy))
        } else {
            None
        };
    // Gestionnaire de crashpad connu : l'enfant le désigne à son tour pour
    // qu'il puisse lire sa mémoire (#767).
    cmd.env_remove(CRASH_HANDLER_ENV);
    if let Some(pid) = crash_handler_pid() {
        cmd.env(CRASH_HANDLER_ENV, pid.to_string());
    }
    let desk = if is_pe {
        crate::dlls::handle_broker::prepare_child()
    } else {
        None
    };
    if let Some(d) = desk.as_ref() {
        cmd.env(crate::dlls::handle_broker::ENV, d.env());
    }
    cmd.env_remove("WINLUX_EXIT_CODE_FILE");
    cmd.env_remove("WINLUX_CRASH_MARK_FILE");
    let code_file = if is_pe {
        exit_code_channel(&mut cmd)
    } else {
        None
    };
    if pseudo_console {
        crate::thunks::api_topic(
            "pseudoconsole",
            format_args!("CreateProcess on a pseudo console: {cmd:?}"),
        );
    }
    let spawned = cmd.spawn();
    if pseudo_console {
        match spawned.as_ref() {
            Ok(c) => crate::thunks::api_topic(
                "pseudoconsole",
                format_args!("pseudo console program pid {}", c.id()),
            ),
            Err(e) => crate::thunks::api_topic(
                "pseudoconsole",
                format_args!("pseudo console program not started: {e}"),
            ),
        }
    }
    match spawned.as_ref() {
        Ok(c) => remember_code_file(c.id(), code_file),
        Err(_) => {
            if let Some(f) = code_file {
                let _ = std::fs::remove_file(f);
            }
        }
    }
    // Les copies héritables restent chez l'enfant ; le parent les ferme.
    drop(passed);
    if let (Some(d), Ok(c)) = (desk, spawned.as_ref()) {
        d.launched(c.id());
    }
    if let (true, Ok(c)) = (suspended && is_pe, spawned.as_ref()) {
        crate::sandbox_fallback::note_child(c.id(), &line, same_base.is_some());
        // Sous Windows, CreateProcess rend la main avec l'enfant déjà figé.
        // Ici l'enfant se fige lui-même (SIGSTOP) : attendre qu'il le soit,
        // sinon un ResumeThread trop rapide envoie SIGCONT avant le SIGSTOP
        // et l'enfant reste figé pour toujours.
        wait_until_stopped(c.id());
    }
    // Gestionnaire de plantage de crashpad (Chromium, Electron) : il lit
    // notre mémoire pour écrire son rapport. Linux (Yama) ne laisse un
    // enfant lire son parent que si celui-ci l'a désigné.
    if let Ok(c) = spawned.as_ref() {
        if is_pe && line.contains("--type=crashpad-handler") {
            libc::prctl(libc::PR_SET_PTRACER, c.id() as libc::c_ulong, 0, 0, 0);
            CRASH_HANDLER.store(c.id() as i32, Ordering::Relaxed);
        }
    }
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            crate::trace!("CreateProcess({:?}) : échec {e}", cmd.get_program());
            crate::process::set_last_error(process_error(&e));
            return 0;
        }
    };
    let pid = child.id();
    crate::trace!(
        "CreateProcess({:?} {:?}) = pid {pid}{}",
        cmd.get_program(),
        cmd.get_args().collect::<Vec<_>>(),
        if suspended { " (suspendu)" } else { "" }
    );
    if suspended {
        let mut status = 0;
        let waited = loop {
            let r = libc::waitpid(pid as i32, &mut status, libc::WUNTRACED);
            if r >= 0 {
                break r;
            }
            if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            let _ = child.kill();
            let _ = child.wait();
            crate::process::set_last_error(31);
            return 0;
        };
        if waited != pid as i32 || (status & 0xff) != 0x7f {
            let _ = child.kill();
            let _ = child.wait();
            crate::process::set_last_error(31);
            return 0;
        }
    }
    let object = Arc::new(ProcessObject {
        state: Mutex::new(ProcessState {
            pid: child.id() as i32,
            child: Some(child),
            foreign: None,
            exit_code: 259,
            suspended,
        }),
        changed: Condvar::new(),
    });
    let process_handle = add_sync(SyncHandle::Process(object.clone()), None);
    let thread_handle = add_sync(SyncHandle::Process(object), None);
    // Lancé par un membre d'un job : l'enfant le rejoint (#19).
    crate::dlls::jobs::on_child_created(pid as i32, process_handle, creation_flags);
    std::ptr::write(
        info,
        ProcessInformation {
            process: process_handle,
            thread: thread_handle,
            process_id: pid,
            thread_id: pid,
        },
    );
    1
}
/// Ce qui désigne le processus lui-même et ne passe pas à ses enfants :
/// - WINLUX_SERVICE_NAME : seul le processus créé par le gestionnaire de
///   services est le service ; ce qu'il lance pose ses propres questions
///   d'autorisation et service_process ne doit pas le prendre pour le
///   service (#3385) ;
/// - WINLUX_SHELL_APP : le mode de l'application intégrée (Explorateur,
///   Store…) ; une image ouverte depuis l'Explorateur portait sinon sa
///   classe de fenêtre, son icône et son nom dans le Gestionnaire des
///   tâches (#89). winlux-shell-app le pose lui-même pour chaque mode.
pub(crate) fn forget_parent_identity(cmd: &mut Command) {
    cmd.env_remove("WINLUX_SERVICE_NAME");
    cmd.env_remove("WINLUX_SHELL_APP");
}

pub unsafe extern "win64" fn create_process_a(
    application: *const u8,
    command_line: *const u8,
    process_attributes: usize,
    thread_attributes: usize,
    inherit: i32,
    flags: u32,
    environment: *const c_void,
    current_directory: *const u8,
    startup: *const StartupInfoA,
    info: *mut ProcessInformation,
) -> i32 {
    if application.is_null() && command_line.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let app = if application.is_null() {
        None
    } else {
        Some(crate::dlls::cstr(application))
    };
    let env = match parse_environment_block(environment, flags & 0x400 != 0) {
        Ok(e) => e,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let _ = (process_attributes, thread_attributes);
    create_process_common(
        app,
        command_line,
        inherit,
        flags,
        env,
        current_directory,
        startup,
        info,
    )
}
pub unsafe extern "win64" fn create_process_w(
    application: *const u16,
    command_line: *mut u16,
    process_attributes: usize,
    thread_attributes: usize,
    inherit: i32,
    flags: u32,
    environment: *const c_void,
    current_directory: *const u16,
    startup: *const StartupInfoA,
    info: *mut ProcessInformation,
) -> i32 {
    let app = if application.is_null() {
        None
    } else {
        let s = match cstring_from_wide(application) {
            Ok(s) => s,
            Err(e) => {
                crate::process::set_last_error(e);
                return 0;
            }
        };
        Some(s.to_string_lossy().into_owned())
    };
    let line = if command_line.is_null() {
        None
    } else {
        let n = crate::printf::wide_len(command_line);
        let s = match String::from_utf16(std::slice::from_raw_parts(command_line, n)) {
            Ok(s) => s,
            Err(_) => {
                crate::process::set_last_error(1113);
                return 0;
            }
        };
        let bytes = crate::dlls::encode_ansi(&s);
        match std::ffi::CString::new(bytes) {
            Ok(c) => Some(c),
            Err(_) => {
                crate::process::set_last_error(87);
                return 0;
            }
        }
    };
    crate::log_debug!("process", "CreateProcessW {app:?} {line:?}");
    if app.is_none() && line.is_none() {
        crate::process::set_last_error(87);
        return 0;
    }
    let cwd = if current_directory.is_null() {
        None
    } else {
        match cstring_from_wide(current_directory) {
            Ok(s) => Some(s),
            Err(e) => {
                crate::process::set_last_error(e);
                return 0;
            }
        }
    };
    let env = match parse_environment_block(environment, flags & 0x400 != 0) {
        Ok(e) => e,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let _ = (process_attributes, thread_attributes);
    create_process_common(
        app,
        line.as_ref()
            .map_or(std::ptr::null(), |s| s.as_ptr() as *const u8),
        inherit,
        flags,
        env,
        cwd.as_ref()
            .map_or(std::ptr::null(), |s| s.as_ptr() as *const u8),
        startup,
        info,
    )
}
pub unsafe extern "win64" fn open_process(_access: u32, inherit: i32, pid: u32) -> usize {
    if pid == 0 || pid > i32::MAX as u32 {
        crate::process::set_last_error(87);
        return 0;
    }
    if pid == libc::getpid() as u32 {
        // Vrai handle vers soi (jamais -1, qui vaut INVALID_HANDLE_VALUE) :
        // crashpad ouvre ainsi son propre processus, héritable, et passe la
        // valeur à son gestionnaire sur la ligne de commande.
        let h = add_sync(foreign_process(pid as i32), None);
        crate::dlls::inherit::set(h, inherit != 0);
        return h;
    }
    // Les PID Windows sont les PID Linux : tout processus vivant s'ouvre, les
    // droits réels sont vérifiés par le noyau au moment d'agir (kill, nice).
    if !os_process_alive(pid as i32) {
        crate::process::set_last_error(87);
        return 0;
    }
    let object = Arc::new(ProcessObject {
        state: Mutex::new(ProcessState {
            pid: pid as i32,
            child: None,
            foreign: Some(pid as i32),
            exit_code: 259,
            suspended: false,
        }),
        changed: Condvar::new(),
    });
    add_sync(SyncHandle::Process(object), None)
}
/// Vrai tant que le processus existe (zombie compris : il n'est pas réclamé).
fn os_process_alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}
/// Processus terminé mais pas encore réclamé par son parent (zombie). Un
/// meneur de groupe sorti seul (ExitThread du fil principal) apparaît aussi
/// « Z » tant que ses autres fils tournent : il n'est fini que s'il ne reste
/// plus que lui dans /proc/<pid>/task.
pub(crate) fn os_process_zombie(pid: i32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let state = stat
        .rfind(')')
        .and_then(|i| stat[i + 1..].trim_start().chars().next());
    if !matches!(state, Some('Z' | 'X')) {
        return false;
    }
    std::fs::read_dir(format!("/proc/{pid}/task")).map_or(true, |d| d.count() <= 1)
}
pub unsafe extern "win64" fn get_exit_code_process(handle: usize, code: *mut u32) -> i32 {
    if code.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let Some(SyncHandle::Process(p)) = lookup_sync(handle) else {
        crate::process::set_last_error(6);
        return 0;
    };
    poll_process(&p);
    *code = lock(&p.state).exit_code;
    1
}
pub unsafe extern "win64" fn terminate_process(handle: usize, code: u32) -> i32 {
    if is_current_process_handle(handle) {
        // TerminateProcess(GetCurrentProcess()) : le processus s'arrête tout de
        // suite, sans rendre la main ni lancer les destructeurs (Crashpad,
        // Chromium et les CRT s'en servent comme d'un abort).
        terminate_self(code);
    }
    let Some(SyncHandle::Process(p)) = lookup_sync(handle) else {
        crate::process::set_last_error(6);
        return 0;
    };
    // Enfant de Chromium tué avant d'avoir démarré : son bac à sable n'a
    // pas pu être préparé (voir sandbox_fallback). La question est posée
    // avant de verrouiller le processus.
    let (child_pid, still_suspended) = {
        let s = lock(&p.state);
        (s.child.as_ref().map(|c| c.id() as i32), s.suspended)
    };
    if let Some(pid) = child_pid {
        crate::sandbox_fallback::on_terminate(pid, still_suspended);
    }
    let mut s = lock(&p.state);
    let target = s
        .foreign
        .or_else(|| s.child.as_ref().map(|c| c.id() as i32));
    if let Some(pid) = target {
        // Crashpad arrête ainsi le processus qui a planté : sans cette
        // ligne, l'enfant disparaissait sans laisser de trace.
        let line = format!(
            "winlux: TerminateProcess du processus {pid} (code {code:#x}) demandé par le processus {}",
            std::process::id()
        );
        eprintln!("{line}");
        crate::thunks::api_note(&line);
    }
    if let Some(pid) = s.foreign {
        // TerminateProcess est immédiat sous Windows : SIGKILL.
        if libc::kill(pid, libc::SIGKILL) != 0 {
            let gone = std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH);
            crate::process::set_last_error(if gone { 87 } else { 5 });
            return 0;
        }
        s.exit_code = code;
        return 1;
    }
    let Some(child) = s.child.as_mut() else {
        crate::process::set_last_error(5);
        return 0;
    };
    crate::dlls::handle_broker::forget_pid(child.id() as i32);
    // TerminateProcess fixe le code : le fichier de l'enfant ne compte plus.
    if let Some(f) = child_code_files().remove(&child.id()) {
        let _ = std::fs::remove_file(f);
    }
    if child.kill().is_err() {
        crate::process::set_last_error(5);
        return 0;
    }
    if let Some(mut child) = s.child.take() {
        let _ = child.wait();
    }
    s.exit_code = code;
    p.changed.notify_all();
    wake_multi_waiters(&*p);
    1
}
/// Ce que désigne un handle, pour la trace des fils (#2161) : « fil 1234
/// vivant », « fil 1234 fini (0) », « événement »… Lecture seule.
pub(crate) fn describe_handle(h: usize) -> String {
    if h == (-2isize) as usize {
        return format!("fil courant {}", unsafe { libc::syscall(libc::SYS_gettid) });
    }
    if h == usize::MAX {
        return "processus courant".into();
    }
    match lookup_sync(h) {
        Some(SyncHandle::Thread(t)) => {
            let s = lock(&t.state);
            if s.finished {
                format!("fil {} fini ({:#x})", s.win_tid, s.exit_code)
            } else {
                format!("fil {} vivant", s.win_tid)
            }
        }
        Some(SyncHandle::Process(_)) => "processus".into(),
        Some(SyncHandle::Event(_)) => "événement".into(),
        Some(SyncHandle::Mutex(_)) => "mutex".into(),
        Some(SyncHandle::Semaphore(_)) => "sémaphore".into(),
        Some(SyncHandle::CompletionPort(_)) => "port de complétion".into(),
        None => "autre".into(),
    }
}
pub unsafe extern "win64" fn get_exit_code_thread(handle: usize, code: *mut u32) -> i32 {
    if code.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    match lookup_sync(handle) {
        Some(SyncHandle::Thread(t)) => {
            t.refresh_foreign();
            let s = lock(&t.state);
            *code = if s.finished { s.exit_code } else { 259 };
            1
        }
        Some(SyncHandle::Process(p)) => {
            poll_process(&p);
            *code = lock(&p.state).exit_code;
            1
        }
        _ => {
            crate::process::set_last_error(6);
            0
        }
    }
}
pub extern "win64" fn resume_thread(handle: usize) -> u32 {
    let Some(obj) = lookup_sync(handle) else {
        crate::process::set_last_error(6);
        return u32::MAX;
    };
    match obj {
        SyncHandle::Thread(t) if t.is_foreign() => foreign_suspend_count(&t),
        SyncHandle::Thread(t) => {
            let _gate = sync_gate();
            let mut s = lock(&t.state);
            if s.finished {
                crate::process::set_last_error(6);
                return u32::MAX;
            }
            if s.running {
                drop(s);
                return super::thread_ctl::resume(&t.slot);
            }
            let old = s.suspend_count;
            if old > 0 {
                s.suspend_count -= 1;
                if s.suspend_count == 0 {
                    t.changed.notify_all();
                }
            }
            old.min(u32::MAX as usize) as u32
        }
        SyncHandle::Process(p) => {
            let mut s = lock(&p.state);
            if !s.suspended {
                return 0;
            }
            let Some(c) = s.child.as_mut() else {
                crate::process::set_last_error(6);
                return u32::MAX;
            };
            if unsafe { libc::kill(c.id() as i32, libc::SIGCONT) } != 0 {
                crate::process::set_last_error(5);
                return u32::MAX;
            }
            s.suspended = false;
            1
        }
        _ => {
            crate::process::set_last_error(6);
            u32::MAX
        }
    }
}
/// Extrait le descripteur de fichier Linux (fd) depuis un handle Windows.
/// Utilisé par le module mmap pour CreateFileMappingA.
pub fn handle_to_fd(h: usize) -> i32 {
    use std::os::unix::io::AsRawFd;
    let h = canon_std(h);
    match h as isize {
        -10 => return 0,
        -11 => return 1,
        -12 => return 2,
        _ => {}
    }
    let handles = lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
    match handles.get(&h) {
        Some(FileHandle::File(f)) => lock(f).as_raw_fd(),
        _ => -1,
    }
}
pub extern "win64" fn close_handle(handle: usize) -> i32 {
    // Pseudo-handles (processus -1, thread -2, jetons -4 à -6) : fermer ne
    // fait rien et réussit, comme sous Windows (crashpad de Warzone 2100).
    if matches!(handle as isize, -6..=-1) {
        return 1;
    }
    // Événement de WSACreateEvent fermé par CloseHandle (#1360).
    if lookup_sync(handle).is_none() && crate::dlls::ws2_32::is_wsa_event(handle) {
        return crate::dlls::ws2_32::wsa_close_event(handle);
    }
    // \Device\Afd (mio, #1766) : ses sondages en cours sont annulés.
    crate::dlls::afd::closed(handle);
    if matches!(handle, STD_INPUT_REAL | STD_OUTPUT_REAL | STD_ERROR_REAL) {
        // Fermer un handle standard ne ferme pas le terminal de Winlux.
        return 1;
    }
    // Jeton d'accès (OpenProcessToken) : partagé, rien à libérer. Chromium
    // (Electron) vérifie que sa fermeture réussit.
    if handle == crate::dlls::security::TOKEN_HANDLE {
        return 1;
    }
    // Demande d'éveil de PowerCreateRequest (PowerSaveBlocker de Chromium,
    // #1067).
    if crate::dlls::powrprof::close_request(handle) {
        return 1;
    }
    if handle == 1
        || handle == 2
        || handle == (-10isize) as usize
        || handle == (-11isize) as usize
        || handle == (-12isize) as usize
    {
        crate::process::set_last_error(6);
        return 0;
    }
    crate::dlls::ntdll_file::forget_dir_cursor(handle);
    crate::dlls::named_pipes::close_server(handle);
    crate::dlls::inherit::set(handle, false);
    if crate::dlls::kernel32_node::close_snapshot(handle)
        || crate::dlls::jobs::close(handle)
        || crate::dlls::kernel32_releve::close(handle)
        || crate::dlls::object_directory::close(handle)
    {
        return 1;
    }
    // Effacement à la fermeture : au nom actuel du fichier, qui a pu être
    // renommé depuis son ouverture (#1885).
    let doomed = lock(delete_on_close()).remove(&handle).and_then(|_| {
        crate::dlls::doomed::forget(handle);
        doomed_on_close(handle_to_fd(handle))
    });
    if lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new())))
        .remove(&handle)
        .is_some()
    {
        // Fermer un handle annule ses E/S en attente : elles finissent sur
        // ERROR_OPERATION_ABORTED, avec leur paquet au port. libuv ferme un
        // tube puis attend cette fin avant de lâcher sa boucle (#430).
        cancel_pending_io_of(handle);
        lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&handle);
        lock(overlapped_handles()).remove(&handle);
        set_pipe_nowait(handle, false);
        forget_dir_watcher(handle);
        if let Some((path, dev, ino)) = doomed {
            // Le nom doit toujours désigner le même fichier : jamais un
            // autre qui l'aurait pris entre-temps.
            let same = std::fs::symlink_metadata(&path).is_ok_and(|m| {
                use std::os::unix::fs::MetadataExt;
                m.dev() == dev && m.ino() == ino
            });
            let removed = if !same {
                Err(std::io::Error::other("nom repris par un autre fichier"))
            } else if path.is_dir() {
                std::fs::remove_dir(&path)
            } else {
                std::fs::remove_file(&path)
            };
            crate::trace!(
                "CloseHandle({handle:#x}) : effacement à la fermeture de {} = {}",
                path.display(),
                removed.map_or_else(|e| e.to_string(), |_| "ok".into())
            );
        }
        1
    } else if crate::dlls::mmap::close_mapping(handle) || remove_sync(handle) {
        remove_waitable_timer(handle);
        1
    } else {
        crate::trace!("CloseHandle({handle:#x}) : handle inconnu");
        crate::process::set_last_error(6);
        0
    }
}
pub unsafe extern "win64" fn create_event_a(
    _sec: usize,
    manual: i32,
    initial: i32,
    name: *const u8,
) -> usize {
    let obj = SyncHandle::Event(Arc::new(EventObject::new(manual != 0, initial != 0)));
    let h = create_sync(obj, named_event(name));
    crate::dlls::inherit::from_security_attributes(h, _sec);
    h
}

/// Create{Event,Mutex,Semaphore,WaitableTimer} : GetLastError est remis à 0
/// avant la création, puis vaut ERROR_ALREADY_EXISTS (183) seulement si
/// l'objet nommé existait, comme Windows (#2079). Un IPCWrapper (flux maître
/// de Steam) teste GetLastError() pour savoir s'il a créé l'objet : nous
/// laissions la valeur d'un appel précédent (122, ou un 183 resté d'un
/// CreateFileMapping qui faisait croire qu'un canal neuf existait déjà).
fn create_sync(obj: SyncHandle, name: Option<String>) -> usize {
    crate::process::set_last_error(0);
    add_sync(obj, name)
}
pub extern "win64" fn set_event(h: usize) -> i32 {
    if signal_event(h) {
        return 1;
    }
    crate::process::set_last_error(6);
    0
}

/// SetEvent sans toucher à la dernière erreur : faux si `h` n'est pas un
/// événement ouvert.
fn signal_event(h: usize) -> bool {
    let Some(SyncHandle::Event(v)) = lookup_sync(h) else {
        // Événement de WSACreateEvent : hEvent d'un WSASend de Chromium,
        // signalé à la fin de l'E/S (#1360).
        return crate::dlls::ws2_32::is_wsa_event(h) && crate::dlls::ws2_32::wsa_set_event(h) != 0;
    };
    if let Some(n) = traced_name(h) {
        crate::trace!("SetEvent({n}, 0x{h:x})");
    }
    let _gate = sync_gate();
    v.store(&mut lock(&v.signaled), true);
    if let Some(w) = v.shared.get() {
        w.wake();
    }
    if v.manual_reset {
        v.changed.notify_all()
    } else {
        v.changed.notify_one()
    }
    wake_multi_waiters(&*v);
    true
}
pub extern "win64" fn reset_event(h: usize) -> i32 {
    let Some(SyncHandle::Event(v)) = lookup_sync(h) else {
        if crate::dlls::ws2_32::is_wsa_event(h) {
            return crate::dlls::ws2_32::wsa_reset_event(h);
        }
        crate::process::set_last_error(6);
        return 0;
    };
    if let Some(n) = traced_name(h) {
        crate::trace!("ResetEvent({n}, 0x{h:x})");
    }
    let _gate = sync_gate();
    v.store(&mut lock(&v.signaled), false);
    1
}
pub unsafe extern "win64" fn create_mutex_a(_sec: usize, initial: i32, name: *const u8) -> usize {
    let obj = SyncHandle::Mutex(Arc::new(MutexObject::new(initial != 0)));
    create_sync(obj, named_event(name))
}
pub extern "win64" fn release_mutex(h: usize) -> i32 {
    let Some(SyncHandle::Mutex(m)) = lookup_sync(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let ok = leave_mutex(&m);
    if let Some(n) = traced_name(h) {
        crate::trace!("ReleaseMutex({n}, 0x{h:x}) = {ok}");
    }
    i32::from(ok)
}

/// System.Threading.Mutex de la mscorlib Winlux (#1988) : le mutex .NET est
/// le mutex nommé de kernel32, donc partagé avec les autres processus du
/// compte (#20). Rend le handle (0 en cas d'échec) et le dernier code
/// d'erreur : 183 quand le nom existait déjà.
pub(crate) fn clr_mutex_create(owned: bool, name: Option<&str>) -> (usize, u32) {
    crate::process::set_last_error(0);
    let c = name
        .filter(|n| !n.is_empty())
        .and_then(|n| std::ffi::CString::new(n).ok());
    let h = unsafe {
        create_mutex_a(
            0,
            owned as i32,
            c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr().cast()),
        )
    };
    (h, crate::process::last_error())
}
/// Semaphore de la mscorlib (#1988) : sémaphore de kernel32, nommé ou non.
pub(crate) fn clr_semaphore_create(initial: i32, maximum: i32, name: Option<&str>) -> (usize, u32) {
    crate::process::set_last_error(0);
    let c = name
        .filter(|n| !n.is_empty())
        .and_then(|n| std::ffi::CString::new(n).ok());
    let h = unsafe {
        create_semaphore_a(
            0,
            initial,
            maximum,
            c.as_ref().map_or(std::ptr::null(), |c| c.as_ptr().cast()),
        )
    };
    (h, crate::process::last_error())
}
/// Mutex.OpenExisting et Semaphore.OpenExisting (#1988) : 0 et le code
/// d'erreur (2 = introuvable, 6 = le nom désigne un autre type d'objet).
pub(crate) fn clr_sync_open(name: &str, semaphore: bool) -> (usize, u32) {
    crate::process::set_last_error(0);
    let kind = if semaphore {
        SHARED_KIND_SEMAPHORE
    } else {
        SHARED_KIND_MUTEX
    };
    let h = open_sync_by_name(name, kind, false);
    (h, crate::process::last_error())
}

unsafe fn open_named_sync(name: *const u8, event: bool, inherit: bool) -> usize {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let kind = if event {
        SHARED_KIND_EVENT
    } else {
        SHARED_KIND_MUTEX
    };
    open_sync_by_name(&crate::dlls::cstr(name), kind, inherit)
}
/// Open{Event,Mutex,Semaphore} : objet nommé de ce processus, ou d'un autre
/// processus du même compte (#20). `inherit` (bInheritHandle) rend le handle
/// héritable par les enfants, comme OpenFileMapping (#2114).
fn open_sync_by_name(name: &str, kind: u32, inherit: bool) -> usize {
    let h = open_sync_by_name_inner(name, kind);
    remember_name(h, name);
    if h != 0 && inherit {
        crate::dlls::inherit::set(h, true);
    }
    crate::trace!(
        "Open{}({name}) = 0x{h:x} (erreur {})",
        kind_label(kind),
        if h == 0 {
            crate::process::last_error()
        } else {
            0
        }
    );
    h
}

fn open_sync_by_name_inner(name: &str, kind: u32) -> usize {
    let key = crate::dlls::named_objects::name_key(name);
    let mut names = lock(SYNC_NAMES.get_or_init(|| Mutex::new(HashMap::new())));
    if !names.contains_key(&key) {
        match share_named(&key, kind, None) {
            Some(Ok((obj, _))) => {
                crate::dlls::named_objects::retain(crate::dlls::named_objects::SYNC, &key);
                names.insert(key.clone(), (obj, 0));
            }
            Some(Err(e)) => {
                crate::process::set_last_error(e);
                return 0;
            }
            None => {
                crate::process::set_last_error(2);
                return 0;
            }
        }
    }
    let Some((object, count)) = names.get_mut(&key) else {
        crate::process::set_last_error(2);
        return 0;
    };
    if sync_kind(object) != kind {
        crate::process::set_last_error(6);
        return 0;
    }
    let h = next_handle();
    lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new()))).insert(h, object.clone());
    *count += 1;
    h
}
/// OpenSemaphoreW
pub unsafe extern "win64" fn open_semaphore_w(
    _access: u32,
    inherit: i32,
    name: *const u16,
) -> usize {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    open_sync_by_name(
        &crate::dlls::wstr(name),
        SHARED_KIND_SEMAPHORE,
        inherit != 0,
    )
}
/// OpenSemaphoreA
pub unsafe extern "win64" fn open_semaphore_a(
    _access: u32,
    inherit: i32,
    name: *const u8,
) -> usize {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    open_sync_by_name(
        &crate::dlls::cstr(name),
        SHARED_KIND_SEMAPHORE,
        inherit != 0,
    )
}
#[cfg(test)]
mod reviewed_named_sync_tests {
    use super::*;
    #[test]
    fn ouverture_heritable_des_objets_nommes() {
        // #2114 : bInheritHandle=TRUE rend un handle héritable au lieu de refuser avec 50.
        let _teb = crate::process::test_teb();
        unsafe {
            let ev = create_event_a(0, 1, 0, b"winlux-2114-ev\0".as_ptr());
            let mx = create_mutex_a(0, 0, b"winlux-2114-mx\0".as_ptr());
            let se = create_semaphore_a(0, 1, 2, b"winlux-2114-se\0".as_ptr());
            assert!(ev != 0 && mx != 0 && se != 0);
            let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
            let opened = [
                open_event_a(0x1F0003, 1, b"winlux-2114-ev\0".as_ptr()),
                crate::dlls::kernel32_ext::open_event_w(
                    0x1F0003,
                    1,
                    wide("winlux-2114-ev").as_ptr(),
                ),
                open_mutex_a(0x1F0001, 1, b"winlux-2114-mx\0".as_ptr()),
                crate::dlls::kernel32_legacy::open_mutex_w(
                    0x1F0001,
                    1,
                    wide("winlux-2114-mx").as_ptr(),
                ),
                open_semaphore_a(0x1F0003, 1, b"winlux-2114-se\0".as_ptr()),
                open_semaphore_w(0x1F0003, 1, wide("winlux-2114-se").as_ptr()),
            ];
            for (i, &h) in opened.iter().enumerate() {
                assert_ne!(
                    h,
                    0,
                    "ouverture {i}, erreur {}",
                    crate::process::last_error()
                );
                assert!(crate::dlls::inherit::is(h), "ouverture {i} héritable");
            }
            let simple = open_event_a(0x1F0003, 0, b"winlux-2114-ev\0".as_ptr());
            assert!(simple != 0 && !crate::dlls::inherit::is(simple));
            for h in opened.into_iter().chain([simple, ev, mx, se]) {
                assert_eq!(close_handle(h), 1);
            }
        }
    }
    #[test]
    fn opened_event_keeps_name_alive_until_last_close() {
        unsafe {
            let name = b"winlux-reviewed-event\0";
            let first = create_event_a(0, 1, 1, name.as_ptr());
            let second = open_event_a(0, 0, name.as_ptr());
            assert_ne!(second, 0);
            assert_eq!(open_mutex_a(0, 0, name.as_ptr()), 0);
            assert_eq!(close_handle(first), 1);
            let third = open_event_a(0, 0, name.as_ptr());
            assert_ne!(third, 0);
            assert_eq!(wait_for_single_object(third, 0), 0);
            assert_eq!(close_handle(second), 1);
            assert_eq!(close_handle(third), 1);
            assert_eq!(open_event_a(0, 0, name.as_ptr()), 0);
            let mutex = create_mutex_a(0, 0, name.as_ptr());
            let opened = open_mutex_a(0, 0, name.as_ptr());
            assert_ne!(opened, 0);
            assert_eq!(close_handle(mutex), 1);
            assert_eq!(close_handle(opened), 1);
        }
    }
}
#[cfg(test)]
mod created_last_error_tests {
    use super::*;

    /// Création réussie : GetLastError vaut 0, ou 183 si le nom existait,
    /// jamais la valeur d'un appel précédent (#2079).
    #[test]
    fn creation_reussie_remet_last_error_a_zero() {
        let _teb = crate::process::test_teb();
        unsafe {
            let name = format!("winlux-2079-{}\0", std::process::id());
            let n = name.as_ptr();
            for named in [false, true] {
                let p = if named { n } else { std::ptr::null() };
                // 183 resté d'un appel précédent : pas « existait déjà ».
                crate::process::set_last_error(183);
                let ev = create_event_a(0, 1, 0, p);
                assert_ne!(ev, 0);
                assert_eq!(crate::process::last_error(), 0, "CreateEvent nommé={named}");
                crate::process::set_last_error(122);
                let again = create_event_a(0, 1, 0, p);
                assert_eq!(
                    crate::process::last_error(),
                    if named { 183 } else { 0 },
                    "second CreateEvent nommé={named}"
                );
                close_handle(again);
                close_handle(ev);
            }
            let m = format!("winlux-2079-m-{}\0", std::process::id());
            crate::process::set_last_error(122);
            let mx = create_mutex_a(0, 0, m.as_ptr());
            assert_ne!(mx, 0);
            assert_eq!(crate::process::last_error(), 0, "CreateMutex");
            close_handle(mx);
            crate::process::set_last_error(122);
            let sem = create_semaphore_a(0, 0, 1, std::ptr::null());
            assert_ne!(sem, 0);
            assert_eq!(crate::process::last_error(), 0, "CreateSemaphore");
            close_handle(sem);
            crate::process::set_last_error(122);
            let t = create_waitable_timer_a(0, 1, std::ptr::null());
            assert_ne!(t, 0);
            assert_eq!(crate::process::last_error(), 0, "CreateWaitableTimer");
            close_handle(t);
        }
    }
}
pub unsafe extern "win64" fn open_event_a(_access: u32, inherit: i32, name: *const u8) -> usize {
    open_named_sync(name, true, inherit != 0)
}
pub unsafe extern "win64" fn open_mutex_a(_access: u32, inherit: i32, name: *const u8) -> usize {
    open_named_sync(name, false, inherit != 0)
}
pub extern "win64" fn wait_for_single_object(h: usize, timeout: u32) -> u32 {
    if !trace_on() {
        return wait_for_single_object_inner(h, timeout);
    }
    let start = std::time::Instant::now();
    let r = wait_for_single_object_inner(h, timeout);
    if let Some(n) = traced_name(h) {
        crate::trace!("WaitForSingleObject({n}, 0x{h:x}, {timeout} ms) = 0x{r:x}");
    } else {
        trace_long_wait("WaitForSingleObject", &[h], timeout, r, start);
    }
    r
}

/// WINLUX_TRACE (#2072) : attente d'au moins 200 ms sur des handles
/// anonymes, avec le type de chaque objet, pour savoir où un processus
/// s'est arrêté sans attente nommée visible.
fn trace_long_wait(api: &str, hs: &[usize], timeout: u32, r: u32, start: std::time::Instant) {
    let took = start.elapsed();
    if took < std::time::Duration::from_millis(200) {
        return;
    }
    let what: Vec<String> = hs
        .iter()
        .map(|&h| format!("{} 0x{h:x}", object_type_name(h).unwrap_or("?")))
        .collect();
    crate::trace!(
        "{api}([{}], {timeout} ms) = 0x{r:x} après {} ms (fil {})",
        what.join(", "),
        took.as_millis(),
        os_thread_id()
    );
}
fn wait_for_single_object_inner(h: usize, timeout: u32) -> u32 {
    // Entrée de la console (terminal) : signalée quand une touche attend.
    if crate::dlls::console_input::is_console_input(h) {
        return if crate::dlls::console_input::wait(timeout) {
            0
        } else {
            258
        };
    }
    let Some(obj) = lookup_sync(h) else {
        // Événement de WSACreateEvent : Chromium (serveur DevTools) l'attend
        // par ObjectWatcher, donc par WaitForSingleObject (#1351).
        if crate::dlls::ws2_32::is_wsa_event(h) {
            return wait_wsa_events(&[h], timeout);
        }
        crate::process::set_last_error(6);
        return u32::MAX;
    };
    match obj {
        // Événement associé à une socket par WSAEventSelect : la pile réseau
        // de Windows le signale ; ici, l'attente interroge la socket.
        SyncHandle::Event(e) if crate::dlls::ws2_32::has_socket_assoc(h) => {
            let start = std::time::Instant::now();
            let obj = SyncHandle::Event(e.clone());
            let waiter = MultiWait::register(&[&obj]);
            let mut none = None;
            loop {
                waiter.arm();
                if crate::dlls::ws2_32::handle_ready(h) || wait_event(&e, 0) == 0 {
                    return 0;
                }
                let Some(left) = time_left(start, timeout) else {
                    return 258;
                };
                let mut fds = Vec::new();
                let cap = wait_sources(&obj, h, &mut none, &mut fds);
                waiter.block(fds, multi_sleep(left, cap));
            }
        }
        SyncHandle::Event(e) => wait_event(&e, timeout),
        SyncHandle::Mutex(m) => wait_mutex(&m, timeout),
        SyncHandle::Thread(t) => wait_thread(&t, timeout),
        SyncHandle::Process(p) => wait_process(&p, timeout),
        SyncHandle::CompletionPort(p) => wait_iocp(&p, timeout),
        SyncHandle::Semaphore(sem) => wait_semaphore(&sem, timeout),
    }
}
// ============================================================
//  Point de réveil commun des attentes sur plusieurs objets (#3123)
// ============================================================
//
// WaitForMultipleObjects « bloque » le fil jusqu'à ce qu'un objet (ou tous)
// soit signalé, sans consommer de processeur (Learn, WaitForMultipleObjects,
// Remarks). Chaque attente « plusieurs objets » inscrit l'eventfd de son fil
// sous l'adresse de chaque objet attendu ; tout changement d'état qui peut
// rendre un objet signalé (SetEvent, minuteur, ReleaseMutex,
// ReleaseSemaphore, fin d'un fil ou d'un processus, paquet de port de
// complétion) écrit dans les eventfd inscrits sous cet objet. L'attente
// dort dans poll(2) sur cet eventfd, plus les sockets (WSAEventSelect) et
// les pidfd des processus attendus. Seuls les objets partagés qu'un autre
// processus peut changer sans nous prévenir gardent une relecture, toutes
// les MULTI_CAP_MS millisecondes.

/// Relecture des objets qu'un autre processus peut signaler sans passer par
/// `wake_multi_waiters` (page partagée, processus sans pidfd).
const MULTI_CAP_MS: u32 = 10;
static MULTI_WAITING: AtomicUsize = AtomicUsize::new(0);
static MULTI_FDS: OnceLock<Mutex<HashMap<usize, Vec<i32>>>> = OnceLock::new();
fn multi_fds() -> &'static Mutex<HashMap<usize, Vec<i32>>> {
    MULTI_FDS.get_or_init(|| Mutex::new(HashMap::new()))
}
/// Adresse d'un objet de synchronisation, clé des inscriptions.
fn sync_key(o: &SyncHandle) -> usize {
    match o {
        SyncHandle::Event(x) => Arc::as_ptr(x) as usize,
        SyncHandle::Mutex(x) => Arc::as_ptr(x) as usize,
        SyncHandle::Thread(x) => Arc::as_ptr(x) as usize,
        SyncHandle::Process(x) => Arc::as_ptr(x) as usize,
        SyncHandle::CompletionPort(x) => Arc::as_ptr(x) as usize,
        SyncHandle::Semaphore(x) => Arc::as_ptr(x) as usize,
    }
}
/// Réveille les attentes « plusieurs objets » inscrites sous `obj`, après
/// un changement de son état. Sans attente en cours, une lecture atomique.
fn wake_multi_waiters<T>(obj: &T) {
    std::sync::atomic::fence(Ordering::SeqCst);
    if MULTI_WAITING.load(Ordering::SeqCst) == 0 {
        return;
    }
    let key = obj as *const T as usize;
    let map = lock(multi_fds());
    let Some(fds) = map.get(&key) else {
        return;
    };
    let one: u64 = 1;
    for &fd in fds {
        // SAFETY : eventfd inscrit par un fil vivant, 8 octets.
        unsafe {
            libc::write(fd, &one as *const u64 as *const c_void, 8);
        }
    }
}
/// eventfd du fil, créé à sa première attente « plusieurs objets ».
struct WakeFd(i32);
impl Drop for WakeFd {
    fn drop(&mut self) {
        if self.0 >= 0 {
            // Fil sorti en pleine attente : aucune inscription ne doit
            // survivre à son eventfd, dont le numéro sera réutilisé.
            if let Some(m) = MULTI_FDS.get() {
                lock(m).retain(|_, v| {
                    v.retain(|&f| f != self.0);
                    !v.is_empty()
                });
            }
            // SAFETY : descripteur créé par eventfd et possédé ici.
            unsafe {
                libc::close(self.0);
            }
        }
    }
}
thread_local! {
    // SAFETY : eventfd sans pointeur.
    static WAKE_FD: WakeFd =
        WakeFd(unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) });
}
/// Inscription d'une attente sur plusieurs objets, retirée à sa fin.
struct MultiWait {
    fd: i32,
    keys: Vec<usize>,
}
impl MultiWait {
    fn register(objects: &[&SyncHandle]) -> MultiWait {
        let fd = WAKE_FD.try_with(|w| w.0).unwrap_or(-1);
        let keys: Vec<usize> = if fd >= 0 {
            objects.iter().map(|o| sync_key(o)).collect()
        } else {
            Vec::new()
        };
        if !keys.is_empty() {
            let mut map = lock(multi_fds());
            for &k in &keys {
                map.entry(k).or_default().push(fd);
            }
        }
        // Inscrit avant de relire l'état des objets : un changement
        // postérieur à la lecture trouve l'inscription.
        MULTI_WAITING.fetch_add(1, Ordering::SeqCst);
        std::sync::atomic::fence(Ordering::SeqCst);
        MultiWait { fd, keys }
    }
    /// Vide l'eventfd avant de relire l'état des objets.
    fn arm(&self) {
        if self.fd >= 0 {
            let mut v: u64 = 0;
            // SAFETY : eventfd non bloquant, 8 octets.
            unsafe {
                libc::read(self.fd, &mut v as *mut u64 as *mut c_void, 8);
            }
        }
    }
    /// Dort jusqu'à un réveil, un descripteur de `extra` prêt, ou `ms`
    /// millisecondes (u32::MAX : sans limite).
    fn block(&self, mut extra: Vec<libc::pollfd>, ms: u32) {
        if self.fd < 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms.min(MULTI_CAP_MS) as u64));
            return;
        }
        extra.push(libc::pollfd {
            fd: self.fd,
            events: libc::POLLIN,
            revents: 0,
        });
        let t = if ms == u32::MAX {
            -1
        } else {
            ms.min(i32::MAX as u32) as i32
        };
        // SAFETY : `extra` est un tableau valide pour la durée de l'appel.
        unsafe { libc::poll(extra.as_mut_ptr(), extra.len() as libc::nfds_t, t) };
        // Socket fermée pendant l'attente : poll répondrait aussitôt à
        // chaque tour, on relit au rythme de la relecture.
        if extra.iter().any(|p| p.revents & libc::POLLNVAL != 0) {
            std::thread::sleep(std::time::Duration::from_millis(ms.min(MULTI_CAP_MS) as u64));
        }
    }
}
impl Drop for MultiWait {
    fn drop(&mut self) {
        if !self.keys.is_empty() {
            let mut map = lock(multi_fds());
            for k in &self.keys {
                if let Some(v) = map.get_mut(k) {
                    if let Some(i) = v.iter().position(|&f| f == self.fd) {
                        v.swap_remove(i);
                    }
                    if v.is_empty() {
                        map.remove(k);
                    }
                }
            }
        }
        MULTI_WAITING.fetch_sub(1, Ordering::SeqCst);
    }
}
/// pidfd du processus attendu (Linux 5.3) : lisible quand il se termine.
fn open_pidfd(p: &ProcessObject) -> Option<std::os::fd::OwnedFd> {
    let pid = {
        let s = lock(&p.state);
        match (s.foreign, s.child.as_ref()) {
            (Some(pid), _) => pid,
            (None, Some(c)) => c.id() as i32,
            (None, None) => return None,
        }
    };
    // SAFETY : appel système sans pointeur.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
    // SAFETY : descripteur neuf, possédé par l'OwnedFd.
    (fd >= 0).then(|| unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) })
}
/// Sources de réveil d'un objet non signalé : ajoute à `fds` ses sockets ou
/// son pidfd ; vrai s'il faut aussi le relire toutes les MULTI_CAP_MS.
fn wait_sources(
    o: &SyncHandle,
    h: usize,
    pidfd: &mut Option<Option<std::os::fd::OwnedFd>>,
    fds: &mut Vec<libc::pollfd>,
) -> bool {
    use std::os::fd::AsRawFd;
    match o {
        SyncHandle::Event(e) => {
            fds.extend(crate::dlls::ws2_32::wait_fds(h));
            e.shared.get().is_some()
        }
        SyncHandle::Mutex(m) => m.shared.get().is_some(),
        SyncHandle::Semaphore(sem) => sem.shared.get().is_some(),
        SyncHandle::Process(p) => match pidfd.get_or_insert_with(|| open_pidfd(p)) {
            Some(fd) => {
                fds.push(libc::pollfd {
                    fd: fd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                });
                false
            }
            None => true,
        },
        // Un fil d'un autre processus se relit (#2024).
        SyncHandle::Thread(t) => t.is_foreign(),
        SyncHandle::CompletionPort(_) => false,
    }
}
/// Durée du prochain sommeil : le temps restant, ramené à MULTI_CAP_MS si
/// un objet attendu doit être relu.
fn multi_sleep(left: u32, cap: bool) -> u32 {
    if cap {
        left.min(MULTI_CAP_MS)
    } else {
        left
    }
}

/// Attente d'objets mêlée à d'autres descripteurs, pour
/// MsgWaitForMultipleObjects (#3170) : le fil dort dans poll(2) jusqu'au
/// signal d'un objet, d'un descripteur de `extra` (connexion X11, éveil de
/// la file de messages) ou du délai, au lieu de relire toutes les 10 ms.
pub(crate) struct ObjectWait {
    hs: Vec<usize>,
    objects: Vec<Option<SyncHandle>>,
    pidfds: Vec<Option<Option<std::os::fd::OwnedFd>>>,
    waiter: MultiWait,
}

impl ObjectWait {
    pub(crate) fn new(hs: &[usize]) -> ObjectWait {
        let objects: Vec<Option<SyncHandle>> = hs.iter().map(|&h| lookup_sync(h)).collect();
        let waiter = MultiWait::register(&objects.iter().flatten().collect::<Vec<_>>());
        ObjectWait {
            hs: hs.to_vec(),
            pidfds: hs.iter().map(|_| None).collect(),
            objects,
            waiter,
        }
    }

    /// À appeler avant de relire l'état des objets et de la file.
    pub(crate) fn arm(&self) {
        self.waiter.arm();
    }

    /// Dort au plus `ms` millisecondes. Un objet sans source de réveil
    /// (objet partagé entre processus, entrée console) ramène le sommeil à
    /// MULTI_CAP_MS, comme pour WaitForMultipleObjects.
    pub(crate) fn block(&mut self, extra: &[i32], ms: u32) {
        let mut fds: Vec<libc::pollfd> = extra
            .iter()
            .filter(|&&fd| fd >= 0)
            .map(|&fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        let mut cap = false;
        for (i, &h) in self.hs.iter().enumerate() {
            match &self.objects[i] {
                Some(o) => cap |= wait_sources(o, h, &mut self.pidfds[i], &mut fds),
                None => {
                    let sock = crate::dlls::ws2_32::wait_fds(h);
                    cap |= sock.is_empty();
                    fds.extend(sock);
                }
            }
        }
        self.waiter.block(fds, multi_sleep(ms, cap));
    }
}

/// Attente « un seul parmi » qui contient des événements de WSACreateEvent
/// (#1351) : ceux-ci, et les autres handles, sont interrogés sans attente
/// jusqu'au premier prêt. Un événement WSA est à réinitialisation manuelle :
/// l'interroger ne le consomme pas.
fn wait_wsa_events(hs: &[usize], timeout: u32) -> u32 {
    let start = std::time::Instant::now();
    let objects: Vec<Option<SyncHandle>> = hs.iter().map(|&h| lookup_sync(h)).collect();
    let waiter = MultiWait::register(&objects.iter().flatten().collect::<Vec<_>>());
    let mut pidfds: Vec<Option<Option<std::os::fd::OwnedFd>>> = hs.iter().map(|_| None).collect();
    loop {
        waiter.arm();
        for (i, &h) in hs.iter().enumerate() {
            let ready = if objects[i].is_none() {
                if !crate::dlls::ws2_32::is_wsa_event(h) {
                    crate::process::set_last_error(6);
                    return u32::MAX;
                }
                crate::dlls::ws2_32::handle_ready(h)
            } else {
                match wait_for_single_object(h, 0) {
                    0 => true,
                    0x80 => return 0x80 + i as u32,
                    u32::MAX => return u32::MAX,
                    _ => false,
                }
            };
            if ready {
                return i as u32;
            }
        }
        let Some(left) = time_left(start, timeout) else {
            return 258;
        };
        if timeout == 0 {
            return 258;
        }
        let mut fds = Vec::new();
        let mut cap = false;
        for (i, &h) in hs.iter().enumerate() {
            match &objects[i] {
                Some(o) => cap |= wait_sources(o, h, &mut pidfds[i], &mut fds),
                None => fds.extend(crate::dlls::ws2_32::wait_fds(h)),
            }
        }
        waiter.block(fds, multi_sleep(left, cap));
    }
}
pub unsafe extern "win64" fn wait_for_multiple_objects(
    count: u32,
    handles: *const usize,
    wait_all: i32,
    timeout: u32,
) -> u32 {
    let names: Vec<String> = if trace_on() && !handles.is_null() && (1..=64).contains(&count) {
        std::slice::from_raw_parts(handles, count as usize)
            .iter()
            .map(|&h| traced_name(h).unwrap_or_else(|| format!("0x{h:x}")))
            .collect()
    } else {
        Vec::new()
    };
    let start = std::time::Instant::now();
    let r = wait_for_multiple_objects_inner(count, handles, wait_all, timeout);
    if names.len() != count as usize {
        return r;
    }
    if names.iter().all(|n| n.starts_with("0x")) {
        trace_long_wait(
            "WaitForMultipleObjects",
            std::slice::from_raw_parts(handles, count as usize),
            timeout,
            r,
            start,
        );
        return r;
    }
    crate::trace!(
        "WaitForMultipleObjects([{}], tous {}, {timeout} ms) = 0x{r:x}",
        names.join(", "),
        wait_all != 0
    );
    r
}
unsafe fn wait_for_multiple_objects_inner(
    count: u32,
    handles: *const usize,
    wait_all: i32,
    timeout: u32,
) -> u32 {
    if count == 0 || count > 64 || handles.is_null() {
        crate::process::set_last_error(87);
        return u32::MAX;
    }
    let hs = std::slice::from_raw_parts(handles, count as usize);
    if wait_all == 0
        && hs
            .iter()
            .any(|&h| lookup_sync(h).is_none() && crate::dlls::ws2_32::is_wsa_event(h))
    {
        return wait_wsa_events(hs, timeout);
    }
    let mut objects = Vec::with_capacity(hs.len());
    for &h in hs {
        let Some(o) = lookup_sync(h) else {
            crate::process::set_last_error(6);
            return u32::MAX;
        };
        objects.push(o);
    }
    let start = std::time::Instant::now();
    if wait_all != 0 {
        for i in 0..objects.len() {
            if objects[..i].iter().any(|o| same_sync(o, &objects[i])) {
                crate::process::set_last_error(87);
                return u32::MAX;
            }
        }
        let waiter = MultiWait::register(&objects.iter().collect::<Vec<_>>());
        let mut pidfds: Vec<Option<Option<std::os::fd::OwnedFd>>> =
            objects.iter().map(|_| None).collect();
        loop {
            waiter.arm();
            let gate = sync_gate();
            let me = std::thread::current().id();
            let each: Vec<bool> = objects
                .iter()
                .zip(hs)
                .map(|(o, &h)| match o {
                    SyncHandle::Event(e) => {
                        e.is_set(&lock(&e.signaled)) || crate::dlls::ws2_32::handle_ready(h)
                    }
                    SyncHandle::Mutex(m) => match m.shared.get() {
                        Some(w) => MutexObject::shared_ready(w),
                        None => {
                            let s = lock(&m.state);
                            s.owner.is_none() || s.owner.as_ref() == Some(&me)
                        }
                    },
                    SyncHandle::Thread(t) => t.refresh_foreign(),
                    SyncHandle::Process(p) => poll_process(p),
                    SyncHandle::CompletionPort(p) => iocp_is_signaled(p),
                    SyncHandle::Semaphore(sem) => match sem.shared.get() {
                        Some(w) => w.slot(0).load(Ordering::Acquire) > 0,
                        None => lock(&sem.count).0 > 0,
                    },
                })
                .collect();
            if each.iter().all(|&r| r) {
                for o in &objects {
                    match o {
                        SyncHandle::Event(e) => {
                            e.take(&mut lock(&e.signaled));
                        }
                        SyncHandle::Mutex(m) => {
                            if let Some(w) = m.shared.get() {
                                MutexObject::shared_try(w);
                                continue;
                            }
                            let mut s = lock(&m.state);
                            if s.owner.as_ref() == Some(&me) {
                                s.recursion = s.recursion.saturating_add(1);
                            } else {
                                s.owner = Some(me);
                                s.owner_os = os_thread_id();
                                s.recursion = 1;
                            }
                        }
                        SyncHandle::Semaphore(sem) => match sem.shared.get() {
                            Some(w) => {
                                SemaphoreObject::shared_try(w);
                            }
                            None => lock(&sem.count).0 -= 1,
                        },
                        SyncHandle::Thread(_)
                        | SyncHandle::Process(_)
                        | SyncHandle::CompletionPort(_) => {}
                    }
                }
                return 0;
            }
            drop(gate);
            if timeout == 0 {
                return 258;
            }
            let Some(left) = time_left(start, timeout) else {
                return 258;
            };
            // Seuls les objets pas encore signalés comptent : une socket
            // déjà prête ne doit pas faire tourner l'attente des autres.
            let mut fds = Vec::new();
            let mut cap = false;
            for (i, o) in objects.iter().enumerate() {
                if !each[i] {
                    cap |= wait_sources(o, hs[i], &mut pidfds[i], &mut fds);
                }
            }
            waiter.block(fds, multi_sleep(left, cap));
        }
    }
    let waiter = MultiWait::register(&objects.iter().collect::<Vec<_>>());
    let mut pidfds: Vec<Option<Option<std::os::fd::OwnedFd>>> =
        objects.iter().map(|_| None).collect();
    loop {
        waiter.arm();
        for (i, obj) in objects.iter().enumerate() {
            let ready = match obj {
                // WinSCP (PuTTY) attend ainsi ses sockets (#1340).
                SyncHandle::Event(e) => {
                    wait_event(e, 0) == 0 || crate::dlls::ws2_32::handle_ready(hs[i])
                }
                SyncHandle::Mutex(m) => match wait_mutex(m, 0) {
                    0 => true,
                    0x80 => return 0x80 + i as u32,
                    _ => false,
                },
                SyncHandle::Thread(t) => wait_thread(t, 0) == 0,
                SyncHandle::Process(p) => poll_process(p),
                SyncHandle::CompletionPort(p) => iocp_is_signaled(p),
                SyncHandle::Semaphore(sem) => wait_semaphore(sem, 0) == 0,
            };
            if ready {
                return i as u32;
            }
        }
        if timeout == 0 {
            return 258;
        }
        let Some(left) = time_left(start, timeout) else {
            return 258;
        };
        let mut fds = Vec::new();
        let mut cap = false;
        for (i, o) in objects.iter().enumerate() {
            cap |= wait_sources(o, hs[i], &mut pidfds[i], &mut fds);
        }
        waiter.block(fds, multi_sleep(left, cap));
    }
}
/// Variables cachées « =C: » (dossier courant de chaque lecteur) : Windows
/// les admet en tête de nom, l'environnement Linux non. `_wchdir` du CRT
/// Microsoft écrit « =C: » après SetCurrentDirectoryW et échoue si
/// SetEnvironmentVariableW refuse (Steam, #1380).
fn hidden_env() -> std::sync::MutexGuard<'static, Vec<(String, String)>> {
    static V: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
    V.lock().unwrap_or_else(|e| e.into_inner())
}
fn is_hidden_env_name(name: &str) -> bool {
    name.len() > 1 && name.starts_with('=') && !name[1..].contains('=')
}
pub(crate) fn env_value(name: &str) -> Option<String> {
    if is_hidden_env_name(name) {
        return hidden_env()
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone());
    }
    if let Some(windows) = crate::paths::driver_cache_windows_value(name) {
        return Some(windows);
    }
    std::env::var_os(name)
        .or_else(|| {
            std::env::vars_os()
                .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name))
                .map(|(_, v)| v)
        })
        .map(|v| v.to_string_lossy().into_owned())
}
fn set_env_value(name: &str, value: Option<&str>) -> Result<(), u32> {
    if is_hidden_env_name(name) {
        let mut v = hidden_env();
        v.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        if let Some(val) = value {
            v.push((name.to_string(), val.to_string()));
        }
        return Ok(());
    }
    if name.is_empty() || name.contains('=') || name.contains('\0') {
        return Err(87);
    }
    match value {
        // Cache des pilotes graphiques : chemin Windows traduit (#1683).
        Some(v) if crate::paths::set_driver_cache_var(name, v) => {}
        Some(v) => std::env::set_var(name, v),
        None => {
            crate::paths::set_driver_cache_var(name, "");
            std::env::remove_var(name)
        }
    }
    Ok(())
}
fn write_a_text(s: &str, buf: *mut u8, size: u32) -> u32 {
    let b = crate::dlls::encode_ansi(s);
    if buf.is_null() || size as usize <= b.len() {
        b.len().saturating_add(1).min(u32::MAX as usize) as u32
    } else {
        unsafe {
            std::ptr::copy_nonoverlapping(b.as_ptr(), buf, b.len());
            *buf.add(b.len()) = 0;
        }
        b.len() as u32
    }
}
fn write_w_text(s: &str, buf: *mut u16, size: u32) -> u32 {
    unsafe { crate::dlls::put_w(s, buf, size) }
}
unsafe fn cstring_from_wide(s: *const u16) -> Result<std::ffi::CString, u32> {
    if s.is_null() {
        return Err(87);
    }
    let n = crate::printf::wide_len(s);
    let text = String::from_utf16(std::slice::from_raw_parts(s, n)).map_err(|_| 1113u32)?;
    std::ffi::CString::new(text).map_err(|_| 87)
}
fn module_path(module: usize) -> Option<String> {
    if module == 0 {
        crate::loader::main_module().map(|m| crate::paths::to_windows(&m.path))
    } else {
        crate::loader::find_module_by_addr(module)
            .map(|m| crate::paths::to_windows(&m.path))
            // DLL système intégrée : son chemin sous Windows (#1113).
            .or_else(|| crate::dlls::builtin_file_path(module))
            // Image chargée par DONT_RESOLVE_DLL_REFERENCES (#1809).
            .or_else(|| {
                (module & crate::loader::DATA_HANDLE_BITS == 0)
                    .then(|| crate::loader::data_image(module))
                    .flatten()
                    .filter(|m| m.base == module)
                    .map(|m| crate::paths::to_windows(&m.path))
            })
    }
}
pub unsafe extern "win64" fn get_environment_variable_a(
    name: *const u8,
    buf: *mut u8,
    size: u32,
) -> u32 {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let n = crate::dlls::cstr(name);
    let Some(v) = env_value(&n) else {
        crate::process::set_last_error(203);
        return 0;
    };
    if v.is_empty() {
        if !buf.is_null() && size > 0 {
            *buf = 0;
        }
        return 0;
    }
    let ret = write_a_text(&v, buf, size);
    if ret > size {
        crate::process::set_last_error(122);
        ret
    } else {
        ret
    }
}
pub unsafe extern "win64" fn set_environment_variable_a(name: *const u8, value: *const u8) -> i32 {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let n = crate::dlls::cstr(name);
    let v = if value.is_null() {
        None
    } else {
        Some(crate::dlls::cstr(value))
    };
    match set_env_value(&n, v.as_deref()) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(e);
            0
        }
    }
}
pub unsafe extern "win64" fn get_current_directory_a(size: u32, buf: *mut u8) -> u32 {
    let Ok(p) = std::env::current_dir() else {
        crate::process::set_last_error(31);
        return 0;
    };
    let ret = write_a_text(&crate::paths::to_windows(&p), buf, size);
    if ret > size {
        crate::process::set_last_error(122);
    }
    ret
}
pub unsafe extern "win64" fn set_current_directory_a(path: *const u8) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    set_current_directory_str(&crate::dlls::cstr(path))
}
/// Corps commun de `set_current_directory_a` et `set_current_directory_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn set_current_directory_str(path: &str) -> i32 {
    let p = crate::paths::to_linux(path);
    match std::env::set_current_dir(&p) {
        Ok(()) => {
            crate::process::publish_current_directory();
            1
        }
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            0
        }
    }
}
/// GetTempPath : TMP, puis TEMP, sinon le dossier temporaire du profil
/// (`%LOCALAPPDATA%\\Temp`), comme le documente Microsoft. Jamais /tmp par
/// défaut : c'est un tmpfs, et un installateur qui y décompresse des
/// centaines de Mo épuise la mémoire (#2326).
pub(crate) fn temp_path() -> String {
    // Une valeur en forme de chemin Linux (« /tmp ») vient de la session
    // Linux qui a lancé le runtime, pas du programme Windows : elle désigne
    // un tmpfs en mémoire et sortait Z:\tmp\ au lieu du dossier du profil
    // (#1647, #2326). Une valeur Windows, même Z:\…, reste suivie.
    let p = ["TMP", "TEMP"]
        .iter()
        .find_map(|k| {
            env_value(k).filter(|v| !v.trim().is_empty() && !v.trim_start().starts_with('/'))
        })
        .map(|v| crate::paths::to_linux(&v))
        .filter(|p| p.is_absolute())
        .unwrap_or_else(crate::paths::profile_temp);
    let _ = std::fs::create_dir_all(&p);
    let mut s = crate::paths::to_windows(&p);
    if !s.ends_with('\\') {
        s.push('\\');
    }
    s
}
pub unsafe extern "win64" fn get_temp_path_a(size: u32, buf: *mut u8) -> u32 {
    let ret = write_a_text(&temp_path(), buf, size);
    if ret > size {
        crate::process::set_last_error(122);
    }
    ret
}
pub unsafe extern "win64" fn get_module_file_name_a(module: usize, buf: *mut u8, size: u32) -> u32 {
    let Some(s) = module_path(module) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if buf.is_null() || size == 0 {
        crate::process::set_last_error(122);
        return 0;
    }
    let b = crate::dlls::encode_ansi(&s);
    if b.len() >= size as usize {
        // Tampon trop petit : chemin tronqué, terminé, nSize renvoyé et
        // ERROR_INSUFFICIENT_BUFFER (comportement Windows XP et suivants).
        let n = size as usize - 1;
        std::ptr::copy_nonoverlapping(b.as_ptr(), buf, n);
        *buf.add(n) = 0;
        crate::process::set_last_error(122);
        return size;
    }
    write_a_text(&s, buf, size)
}
pub unsafe extern "win64" fn get_file_attributes_a(path: *const u8) -> u32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return u32::MAX;
    }
    get_file_attributes_str(&crate::dlls::cstr(path))
}
/// Corps commun de `get_file_attributes_a` et `get_file_attributes_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
/// Attributs d'une DLL système intégrée, présente pour le programme mais
/// sans fichier sur le disque (#1113).
const BUILTIN_FILE_ATTRIBUTES: u32 = 0x20; // FILE_ATTRIBUTE_ARCHIVE

/// Fichier introuvable mais DLL système intégrée : remplit `data` comme
/// pour un fichier présent (taille et dates nulles).
unsafe fn builtin_attribute_data(
    e: &std::io::Error,
    win_path: &str,
    data: *mut Win32FileAttributeData,
) -> bool {
    if e.kind() != std::io::ErrorKind::NotFound || !crate::dlls::is_builtin_system_file(win_path) {
        return false;
    }
    std::ptr::write_bytes(
        data as *mut u8,
        0,
        std::mem::size_of::<Win32FileAttributeData>(),
    );
    (*data).attributes = BUILTIN_FILE_ATTRIBUTES;
    true
}

unsafe fn get_file_attributes_str(path: &str) -> u32 {
    let p = crate::paths::to_linux(path);
    match crate::dlls::winfile::attributes(&p) {
        Ok((a, _)) => a,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && crate::dlls::is_builtin_system_file(path) =>
        {
            BUILTIN_FILE_ATTRIBUTES
        }
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            u32::MAX
        }
    }
}
pub unsafe extern "win64" fn delete_file_a(path: *const u8) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    delete_file_str(&crate::dlls::cstr(path))
}
/// Corps commun de `delete_file_a` et `delete_file_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn delete_file_str(path: &str) -> i32 {
    let r = delete_file_str_inner(path);
    crate::trace!(
        "DeleteFile({path}) = {r} (erreur {})",
        if r == 0 {
            crate::process::last_error()
        } else {
            0
        }
    );
    r
}
unsafe fn delete_file_str_inner(path: &str) -> i32 {
    let p = crate::paths::to_linux(path);
    match std::fs::remove_file(&p) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            0
        }
    }
}
pub unsafe extern "win64" fn create_directory_a(path: *const u8, _sec: usize) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    create_directory_str(&crate::dlls::cstr(path), _sec)
}
/// Corps commun de `create_directory_a` et `create_directory_w` : le chemin est déjà décodé
/// (ANSI pour « A », UTF-16 pour « W »), sans repasser par la page de code.
unsafe fn create_directory_str(path: &str, _sec: usize) -> i32 {
    let r = create_directory_str_inner(path, _sec);
    crate::trace!(
        "CreateDirectory({path}) = {r} (erreur {})",
        if r == 0 {
            crate::process::last_error()
        } else {
            0
        }
    );
    r
}
unsafe fn create_directory_str_inner(path: &str, _sec: usize) -> i32 {
    let p = crate::paths::to_linux(path);
    match std::fs::create_dir(&p) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            0
        }
    }
}
pub unsafe extern "win64" fn create_file_w(
    path: *const u16,
    access: u32,
    share: u32,
    sec: usize,
    creation: u32,
    flags: u32,
    template: usize,
) -> usize {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return usize::MAX;
        }
    };
    let h = create_file_str(
        &s.to_string_lossy(),
        access,
        share,
        sec,
        creation,
        flags,
        template,
    );
    crate::trace!(
        "CreateFileW({}, accès {access:#x}, disposition {creation}, options {flags:#x}) = {h:#x} (erreur {})",
        s.to_string_lossy(),
        crate::process::last_error()
    );
    h
}
pub unsafe extern "win64" fn get_environment_variable_w(
    name: *const u16,
    buf: *mut u16,
    size: u32,
) -> u32 {
    let n = match cstring_from_wide(name) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let Some(v) = env_value(&n.to_string_lossy()) else {
        crate::process::set_last_error(203);
        return 0;
    };
    if v.is_empty() {
        if !buf.is_null() && size > 0 {
            *buf = 0;
        }
        return 0;
    }
    let ret = write_w_text(&v, buf, size);
    if ret > size {
        crate::process::set_last_error(122);
    }
    ret
}
pub unsafe extern "win64" fn set_environment_variable_w(
    name: *const u16,
    value: *const u16,
) -> i32 {
    let n = match cstring_from_wide(name) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let v = if value.is_null() {
        None
    } else {
        match cstring_from_wide(value) {
            Ok(s) => Some(s),
            Err(e) => {
                crate::process::set_last_error(e);
                return 0;
            }
        }
    };
    let value = v.map(|s| s.to_string_lossy().into_owned());
    match set_env_value(&n.to_string_lossy(), value.as_deref()) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(e);
            0
        }
    }
}
pub unsafe extern "win64" fn get_current_directory_w(size: u32, buf: *mut u16) -> u32 {
    let Ok(p) = std::env::current_dir() else {
        crate::process::set_last_error(31);
        return 0;
    };
    let ret = write_w_text(&crate::paths::to_windows(&p), buf, size);
    if ret > size {
        crate::process::set_last_error(122);
    }
    ret
}
pub unsafe extern "win64" fn set_current_directory_w(path: *const u16) -> i32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    set_current_directory_str(&s.to_string_lossy())
}
pub unsafe extern "win64" fn get_temp_path_w(size: u32, buf: *mut u16) -> u32 {
    let ret = write_w_text(&temp_path(), buf, size);
    if ret > size {
        crate::process::set_last_error(122);
    }
    ret
}
pub unsafe extern "win64" fn get_module_file_name_w(
    module: usize,
    buf: *mut u16,
    size: u32,
) -> u32 {
    let Some(s) = module_path(module) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if buf.is_null() || size == 0 {
        crate::process::set_last_error(122);
        return 0;
    }
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.len() >= size as usize {
        let n = size as usize - 1;
        std::ptr::copy_nonoverlapping(w.as_ptr(), buf, n);
        *buf.add(n) = 0;
        crate::process::set_last_error(122);
        return size;
    }
    write_w_text(&s, buf, size)
}
pub unsafe extern "win64" fn get_file_attributes_w(path: *const u16) -> u32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return u32::MAX;
        }
    };
    let path = s.to_string_lossy();
    let r = get_file_attributes_str(&path);
    crate::trace!("GetFileAttributesW({path}) = {r:#x}");
    r
}
pub unsafe extern "win64" fn delete_file_w(path: *const u16) -> i32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    delete_file_str(&s.to_string_lossy())
}
pub unsafe extern "win64" fn create_directory_w(path: *const u16, sec: usize) -> i32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    create_directory_str(&s.to_string_lossy(), sec)
}
/// `GetFullPathName` travaille sur le texte, comme Windows : pas d'accès
/// disque, liens non suivis, `C:\Users\<nom>\Documents` reste tel quel.
fn full_windows_path(name: &str) -> Result<String, u32> {
    if name.is_empty() {
        return Err(87);
    }
    Ok(crate::paths::full_windows(name))
}
pub unsafe extern "win64" fn get_full_path_name_a(
    name: *const u8,
    size: u32,
    buf: *mut u8,
    file_part: *mut *mut u8,
) -> u32 {
    if name.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let path = match full_windows_path(&crate::dlls::cstr(name)) {
        Ok(p) => p,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let bytes = crate::dlls::encode_ansi(&path);
    let needed = bytes.len().saturating_add(1);
    if needed > u32::MAX as usize {
        crate::process::set_last_error(87);
        return 0;
    }
    if buf.is_null() || (size as usize) < needed {
        if !file_part.is_null() {
            *file_part = std::ptr::null_mut();
        }
        return needed as u32;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, bytes.len());
    *buf.add(bytes.len()) = 0;
    if !file_part.is_null() {
        let offset = bytes
            .iter()
            .rposition(|b| *b == b'\\' || *b == b'/')
            .map_or(0, |i| i + 1);
        *file_part = buf.add(offset);
    }
    bytes.len() as u32
}
pub unsafe extern "win64" fn get_full_path_name_w(
    name: *const u16,
    size: u32,
    buf: *mut u16,
    file_part: *mut *mut u16,
) -> u32 {
    let wide = match cstring_from_wide(name) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let path = match full_windows_path(&wide.to_string_lossy()) {
        Ok(p) => p,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let text: Vec<u16> = path.encode_utf16().collect();
    let needed = text.len().saturating_add(1);
    if needed > u32::MAX as usize {
        crate::process::set_last_error(87);
        return 0;
    }
    if buf.is_null() || (size as usize) < needed {
        if !file_part.is_null() {
            *file_part = std::ptr::null_mut();
        }
        return needed as u32;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr(), buf, text.len());
    *buf.add(text.len()) = 0;
    if !file_part.is_null() {
        let offset = text
            .iter()
            .rposition(|c| *c == (b'\\' as u16) || *c == (b'/' as u16))
            .map_or(0, |i| i + 1);
        *file_part = buf.add(offset);
    }
    text.len() as u32
}
/// Copie comme CopyFile : contenu et attributs, et **date de dernière
/// écriture conservée** (documentation de CopyFile). `std::fs::copy` mettait
/// l'heure courante : SteamService comparait les dates de ses deux copies,
/// se croyait périmé à chaque démarrage et relançait sa mise à jour sans
/// fin (#1949).
fn copy_keeping_write_time(
    source: &std::path::Path,
    target: &std::path::Path,
) -> std::io::Result<u64> {
    let n = std::fs::copy(source, target)?;
    if let Ok(modified) = std::fs::metadata(source).and_then(|m| m.modified()) {
        if let Ok(f) = std::fs::File::open(target) {
            let _ = f.set_modified(modified);
        }
    }
    Ok(n)
}
pub unsafe extern "win64" fn copy_file_a(
    src: *const u8,
    dst: *const u8,
    fail_if_exists: i32,
) -> i32 {
    if src.is_null() || dst.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let source = crate::paths::to_linux(&crate::dlls::cstr(src));
    let target = crate::paths::to_linux(&crate::dlls::cstr(dst));
    if fail_if_exists != 0 && target.exists() {
        crate::process::set_last_error(80);
        return 0;
    }
    if let Some(code) = crate::image_lock::refuse_write(&target, "CopyFile") {
        crate::process::set_last_error(code);
        return 0;
    }
    match copy_keeping_write_time(&source, &target) {
        Ok(_) => 1,
        Err(e) => {
            crate::process::set_last_error(two_paths_error_code(&e, &source, &target));
            0
        }
    }
}
pub unsafe extern "win64" fn copy_file_w(
    src: *const u16,
    dst: *const u16,
    fail_if_exists: i32,
) -> i32 {
    let s = match cstring_from_wide(src) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let d = match cstring_from_wide(dst) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let source = crate::paths::to_linux(&s.to_string_lossy());
    let target = crate::paths::to_linux(&d.to_string_lossy());
    if fail_if_exists != 0 && target.exists() {
        crate::process::set_last_error(80);
        return 0;
    }
    if let Some(code) = crate::image_lock::refuse_write(&target, "CopyFile") {
        crate::process::set_last_error(code);
        return 0;
    }
    match copy_keeping_write_time(&source, &target) {
        Ok(_) => 1,
        Err(e) => {
            crate::process::set_last_error(two_paths_error_code(&e, &source, &target));
            0
        }
    }
}
pub unsafe extern "win64" fn move_file_a(src: *const u8, dst: *const u8) -> i32 {
    if src.is_null() || dst.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let s = crate::paths::to_linux(&crate::dlls::cstr(src));
    let d = crate::paths::to_linux(&crate::dlls::cstr(dst));
    if d.exists() {
        crate::process::set_last_error(183); // ERROR_ALREADY_EXISTS
        return 0;
    }
    match std::fs::rename(&s, &d) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(two_paths_error_code(&e, &s, &d));
            0
        }
    }
}
pub unsafe extern "win64" fn move_file_w(src: *const u16, dst: *const u16) -> i32 {
    let s = match cstring_from_wide(src) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let d = match cstring_from_wide(dst) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let s = crate::paths::to_linux(&s.to_string_lossy());
    let d = crate::paths::to_linux(&d.to_string_lossy());
    if d.exists() {
        // Comme MoveFileA et MoveFileEx sans MOVEFILE_REPLACE_EXISTING (#2118).
        crate::process::set_last_error(183); // ERROR_ALREADY_EXISTS
        return 0;
    }
    match std::fs::rename(&s, &d) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(two_paths_error_code(&e, &s, &d));
            0
        }
    }
}
/// `RemoveDirectory` sur un lien vers un dossier supprime le lien, jamais
/// le contenu de la cible (comportement Windows pour les liens et jonctions).
fn remove_dir_or_link(p: &std::path::Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.file_type().is_symlink() => {
            if p.is_dir() {
                std::fs::remove_file(p)
            } else {
                Err(std::io::Error::from_raw_os_error(libc::ENOTDIR))
            }
        }
        _ => std::fs::remove_dir(p),
    }
}
pub unsafe extern "win64" fn remove_directory_a(path: *const u8) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let p = crate::paths::to_linux(&crate::dlls::cstr(path));
    match remove_dir_or_link(&p) {
        Ok(()) => 1,
        Err(e) => {
            crate::process::set_last_error(path_error_code(&e, &p));
            0
        }
    }
}
pub unsafe extern "win64" fn remove_directory_w(path: *const u16) -> i32 {
    let s = match cstring_from_wide(path) {
        Ok(s) => s,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let path = s.to_string_lossy();
    let p = crate::paths::to_linux(&path);
    match remove_dir_or_link(&p) {
        Ok(()) => {
            crate::trace!("RemoveDirectory({path}) = 1");
            1
        }
        Err(e) => {
            let code = path_error_code(&e, &p);
            crate::trace!("RemoveDirectory({path}) = 0 (erreur {code})");
            crate::process::set_last_error(code);
            0
        }
    }
}
pub extern "win64" fn sleep(ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(ms as u64));
}
pub extern "win64" fn tls_alloc() -> u32 {
    let mut slots = lock(TLS_SLOTS.get_or_init(|| Mutex::new(vec![0; TLS_LIMIT])));
    let Some((i, slot)) = slots.iter_mut().enumerate().find(|(_, g)| **g == 0) else {
        crate::process::set_last_error(8);
        return u32::MAX;
    };
    let _ = crate::process::clear_tls_value_all_threads(i as u32);
    let generation = TLS_GENERATION.fetch_add(1, Ordering::Relaxed).max(1);
    *slot = generation;
    crate::process::set_last_error(0);
    i as u32
}
pub extern "win64" fn tls_free(i: u32) -> i32 {
    let mut slots = lock(TLS_SLOTS.get_or_init(|| Mutex::new(vec![0; TLS_LIMIT])));
    let Some(slot) = slots.get_mut(i as usize) else {
        crate::process::set_last_error(87);
        return 0;
    };
    if *slot == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let _ = crate::process::clear_tls_value_all_threads(i);
    *slot = 0;
    crate::process::set_last_error(0);
    1
}
pub unsafe extern "win64" fn tls_set_value(i: u32, v: *mut c_void) -> i32 {
    let slots = lock(TLS_SLOTS.get_or_init(|| Mutex::new(vec![0; TLS_LIMIT])));
    if slots.get(i as usize).copied().unwrap_or(0) == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if !crate::process::set_tls_value(i, v as usize) {
        crate::process::set_last_error(87);
        return 0;
    }
    crate::process::set_last_error(0);
    1
}
pub extern "win64" fn tls_get_value(i: u32) -> *mut c_void {
    let slots = lock(TLS_SLOTS.get_or_init(|| Mutex::new(vec![0; TLS_LIMIT])));
    if slots.get(i as usize).copied().unwrap_or(0) == 0 {
        crate::process::set_last_error(87);
        return std::ptr::null_mut();
    }
    let value = crate::process::tls_value(i).unwrap_or(0);
    crate::process::set_last_error(0);
    value as *mut c_void
}
pub unsafe extern "win64" fn write_console_w(
    _h: usize,
    buf: *const u16,
    n: u32,
    written: *mut u32,
    _r: usize,
) -> i32 {
    if n != 0 && buf.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let units = if n == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(buf, n as usize)
    };
    let x = String::from_utf16_lossy(units);
    let ok = if canon_std(_h) == (-12isize) as usize {
        let _ = std::io::Write::flush(&mut std::io::stdout());
        std::io::Write::write_all(&mut std::io::stderr(), x.as_bytes()).is_ok()
    } else {
        let mut out = std::io::stdout();
        std::io::Write::write_all(&mut out, x.as_bytes())
            .and_then(|_| std::io::Write::flush(&mut out))
            .is_ok()
    };
    if !ok {
        return 0;
    }
    if !written.is_null() {
        *written = n;
    }
    1
}
pub extern "win64" fn query_performance_frequency(out: *mut i64) -> i32 {
    unsafe {
        if out.is_null() {
            return 0;
        }
        out.write_unaligned(1_000_000_000);
    }
    1
}
/// QueryPerformanceCounter : nanosecondes de CLOCK_MONOTONIC, la même
/// horloge que ntdll!RtlQueryPerformanceCounter et NtQueryPerformanceCounter.
/// Sous Windows, le compteur a une origine commune à tous les processus.
/// L'ancienne version comptait depuis le démarrage du processus : les
/// processus de Chromium vivaient alors dans des temps décalés de plusieurs
/// minutes, et le renderer de Discord attendait des échéances de viz
/// placées loin dans le futur (page noire, #1886).
pub extern "win64" fn query_performance_counter(out: *mut i64) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe {
        crate::dlls::ntdll::rtl_query_performance_counter(out);
    }
    1
}
/// QueryUnbiasedInterruptTime : temps depuis le démarrage en unités de
/// 100 ns, hors veille (horloge CLOCK_MONOTONIC de Linux, qui s'arrête
/// pendant la suspension). Utilisé par .NET (Flow Launcher, #953).
pub extern "win64" fn query_unbiased_interrupt_time(out: *mut u64) -> i32 {
    if out.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
        out.write_unaligned(ts.tv_sec as u64 * 10_000_000 + ts.tv_nsec as u64 / 100);
    }
    1
}
/// Fichier où écrire le code de sortie Windows complet (`WINLUX_EXIT_CODE_FILE`,
/// posé par winlux-open, #1205) : le statut de sortie Linux n'en garde que
/// l'octet de poids faible (0x780148E0 affiché « code 224 »).
static EXIT_CODE_FILE: OnceLock<std::ffi::CString> = OnceLock::new();

/// Lu une fois au démarrage, tant qu'il n'y a qu'un fil, puis retiré de
/// l'environnement : un programme lancé par celui-ci n'y écrit pas son code.
pub fn exit_code_file_init() {
    if let Some(path) = std::env::var_os("WINLUX_EXIT_CODE_FILE") {
        // Appelé au début de main, avant tout autre fil.
        std::env::remove_var("WINLUX_EXIT_CODE_FILE");
        use std::os::unix::ffi::OsStrExt;
        if let Ok(path) = std::ffi::CString::new(path.as_bytes()) {
            if !path.as_bytes().is_empty() {
                let _ = EXIT_CODE_FILE.set(path);
            }
        }
    }
}

/// Fichier marqué quand le processus finit sur une exception non gérée
/// (`WINLUX_CRASH_MARK_FILE`, posé par winlux-open, #2272). Une sortie
/// volontaire (ExitProcess, exit), quel que soit son code, ne le touche pas :
/// comme sous Windows, elle n'affiche rien.
static CRASH_MARK_FILE: OnceLock<std::ffi::CString> = OnceLock::new();

/// Lu au démarrage comme `exit_code_file_init`, puis retiré de
/// l'environnement : un programme lancé par celui-ci n'y écrit pas.
pub fn crash_mark_file_init() {
    if let Some(path) = std::env::var_os("WINLUX_CRASH_MARK_FILE") {
        std::env::remove_var("WINLUX_CRASH_MARK_FILE");
        use std::os::unix::ffi::OsStrExt;
        if let Ok(path) = std::ffi::CString::new(path.as_bytes()) {
            if !path.as_bytes().is_empty() {
                let _ = CRASH_MARK_FILE.set(path);
            }
        }
    }
}

/// Remet les fichiers du code de sortie et de la marque de plantage dans
/// l'environnement d'un exec qui continue ce même processus (relance x86 de
/// wow32) : lus puis retirés au démarrage, ils manquaient au runtime relancé,
/// et winlux-open prenait toute sortie volontaire d'un programme 32 bits
/// pour un plantage (Steam et son code 42 de redémarrage, #1045).
pub fn keep_exit_files_across_exec(cmd: &mut std::process::Command) {
    use std::os::unix::ffi::OsStrExt;
    if let Some(path) = EXIT_CODE_FILE.get() {
        cmd.env(
            "WINLUX_EXIT_CODE_FILE",
            std::ffi::OsStr::from_bytes(path.as_bytes()),
        );
    }
    if let Some(path) = CRASH_MARK_FILE.get() {
        cmd.env(
            "WINLUX_CRASH_MARK_FILE",
            std::ffi::OsStr::from_bytes(path.as_bytes()),
        );
    }
}

/// Vrai quand un lanceur (winlux-open) attend la marque de plantage et
/// l'affichera lui-même (#3183).
pub fn crash_marked() -> bool {
    CRASH_MARK_FILE.get().is_some()
}

/// Note que le processus finit sur une exception non gérée (faute matérielle
/// ou logicielle) ; sûr dans un gestionnaire de signal (open/write).
pub fn record_crash() {
    let Some(path) = CRASH_MARK_FILE.get() else {
        return;
    };
    let text = b"exception\n";
    // SAFETY: chemin terminé par NUL, tampon statique ; appels sûrs en signal.
    unsafe {
        let fd = libc::open(
            path.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            0o600,
        );
        if fd >= 0 {
            libc::write(fd, text.as_ptr().cast(), text.len());
            libc::close(fd);
        }
    }
}

/// Texte écrit pour un code : « 0x780148E0 ». Sans allocation.
fn exit_code_text(code: u32) -> [u8; 11] {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut text = *b"0x00000000\n";
    for i in 0..8 {
        text[9 - i] = HEX[((code >> (4 * i)) & 0xF) as usize];
    }
    text
}

/// Statut Linux d'un code de sortie Windows. Le noyau ne garde que l'octet
/// bas du code passé à `_exit` ; sous Windows, GetExitCodeProcess rend le
/// DWORD entier (Learn, ExitProcess, GetExitCodeProcess). Un code non nul
/// dont l'octet bas vaut 0 (0x80131500, 0xC0000100, 0x100…) serait lu 0, un
/// succès : il sort en 1, l'échec générique (EXIT_FAILURE). Les autres
/// codes gardent leur octet bas (1602 → 66, 3010 → 194). Le code complet
/// reste dans WINLUX_EXIT_CODE_FILE (#2267). Sûr dans un gestionnaire de
/// signal (#2758).
pub const fn linux_exit_status(code: u32) -> i32 {
    if code != 0 && code & 0xFF == 0 {
        1
    } else {
        code as i32
    }
}

/// Écrit le code complet ; sûr dans un gestionnaire de signal (open/write).
pub fn record_exit_code(code: u32) {
    let Some(path) = EXIT_CODE_FILE.get() else {
        return;
    };
    let text = exit_code_text(code);
    // SAFETY: chemin terminé par NUL, tampon local ; appels sûrs en signal.
    unsafe {
        let fd = libc::open(
            path.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC,
            0o600,
        );
        if fd >= 0 {
            libc::write(fd, text.as_ptr().cast(), text.len());
            libc::close(fd);
        }
    }
}

/// Code de sortie complet d'un enfant lancé par CreateProcess (#2267) :
/// le statut Linux n'en garde que 8 bits (3010 lu 194, 1602 lu 66), alors
/// que `GetExitCodeProcess` rend un DWORD. L'enfant l'écrit dans un fichier
/// (`WINLUX_EXIT_CODE_FILE`, #1205) que le parent relit à sa fin. Clé : PID.
static CHILD_CODE_FILES: OnceLock<Mutex<HashMap<u32, std::path::PathBuf>>> = OnceLock::new();

fn child_code_files() -> std::sync::MutexGuard<'static, HashMap<u32, std::path::PathBuf>> {
    lock(CHILD_CODE_FILES.get_or_init(|| Mutex::new(HashMap::new())))
}

/// Crée le fichier du code de sortie d'un enfant et le lui désigne.
pub(crate) fn exit_code_channel(cmd: &mut Command) -> Option<std::path::PathBuf> {
    let dir = std::env::temp_dir();
    for _ in 0..8 {
        let n = NEXT_CODE_FILE.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("winlux-code-{}-{n}", std::process::id()));
        let created = std::os::unix::fs::OpenOptionsExt::mode(
            OpenOptions::new().write(true).create_new(true),
            0o600,
        )
        .open(&path);
        if created.is_ok() {
            cmd.env("WINLUX_EXIT_CODE_FILE", &path);
            return Some(path);
        }
    }
    None
}
static NEXT_CODE_FILE: AtomicU32 = AtomicU32::new(0);

/// Enfant lancé : son fichier de code est retenu jusqu'à sa fin.
pub(crate) fn remember_code_file(pid: u32, path: Option<std::path::PathBuf>) {
    if let Some(path) = path {
        child_code_files().insert(pid, path);
    }
}

/// Code « 0x780148E0 » écrit par `record_exit_code`.
fn parse_exit_code_text(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix("0x")?;
    (hex.len() == 8).then(|| u32::from_str_radix(hex, 16).ok())?
}

/// Code de sortie Windows d'un enfant terminé : le code complet qu'il a
/// écrit, sinon le statut Linux. Le fichier est supprimé.
pub(crate) fn child_exit_code(pid: u32, status: std::process::ExitStatus) -> u32 {
    let linux = status.code().unwrap_or(1) as u32;
    let Some(path) = child_code_files().remove(&pid) else {
        return linux;
    };
    let full = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| parse_exit_code_text(&t));
    let _ = std::fs::remove_file(&path);
    // Fichier vide : l'enfant est mort sans écrire (signal), statut Linux.
    // Il est créé neuf pour cet enfant, qui le retire de son environnement
    // dès son démarrage : rien d'autre n'y écrit.
    full.unwrap_or(linux)
}

/// Fin du processus avec un code Windows complet : écrit pour le parent,
/// puis `exit` (atexit et destructeurs, comme `std::process::exit`).
pub fn exit_with(code: i32) -> ! {
    record_exit_code(code as u32);
    std::process::exit(linux_exit_status(code as u32))
}

#[cfg(test)]
mod tests_code_enfant {
    use super::*;

    /// #2272 : la marque de plantage n'est écrite que par `record_crash`
    /// (exception non gérée), jamais par une sortie avec code.
    #[test]
    fn marque_de_plantage_distincte_du_code() {
        let dir = std::env::temp_dir().join(format!("winlux-2272-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mark = dir.join("plantage");
        let _ = CRASH_MARK_FILE.set(std::ffi::CString::new(mark.to_str().unwrap()).unwrap());
        let mark = std::path::PathBuf::from(CRASH_MARK_FILE.get().unwrap().to_str().unwrap());
        let _ = std::fs::remove_file(&mark);
        record_exit_code(1);
        assert!(
            !mark.exists(),
            "un code de sortie ne marque pas de plantage"
        );
        record_crash();
        assert_eq!(std::fs::read_to_string(&mark).unwrap(), "exception\n");
        let _ = std::fs::remove_file(&mark);
        let _ = std::fs::remove_dir(&dir);
    }
    use std::os::unix::process::ExitStatusExt;

    /// #2267 : le code écrit par l'enfant prime sur ses 8 bits Linux ;
    /// fichier vide (mort par signal) ou absent, le statut Linux reste.
    #[test]
    fn code_complet_de_l_enfant() {
        assert_eq!(parse_exit_code_text("0x00000BC2\n"), Some(3010));
        assert_eq!(parse_exit_code_text("0xE0434352"), Some(0xE0434352));
        assert_eq!(parse_exit_code_text(""), None);
        assert_eq!(parse_exit_code_text("0x63A"), None);
        let mut cmd = Command::new("true");
        let path = exit_code_channel(&mut cmd).unwrap();
        std::fs::write(&path, exit_code_text(1602)).unwrap();
        remember_code_file(4_000_001, Some(path.clone()));
        assert_eq!(
            child_exit_code(4_000_001, std::process::ExitStatus::from_raw(66 << 8)),
            1602
        );
        assert!(!path.exists(), "fichier du code supprimé");
        let path = exit_code_channel(&mut cmd).unwrap();
        remember_code_file(4_000_002, Some(path));
        assert_eq!(
            child_exit_code(4_000_002, std::process::ExitStatus::from_raw(9)),
            1
        );
        assert_eq!(
            child_exit_code(4_000_003, std::process::ExitStatus::from_raw(42 << 8)),
            42
        );
    }

    /// #2758 : un code non nul dont l'octet bas vaut 0 ne sort plus en 0 ;
    /// les autres gardent leur octet bas.
    #[test]
    fn statut_linux_jamais_nul_pour_un_echec() {
        assert_eq!(linux_exit_status(0), 0);
        for code in [0x8013_1500, 0xC000_0100, 0x100, 0x1_0000] {
            assert_eq!(linux_exit_status(code), 1, "{code:#x}");
        }
        assert_eq!(linux_exit_status(1602) & 0xFF, 66);
        assert_eq!(linux_exit_status(3010) & 0xFF, 194);
        assert_eq!(linux_exit_status(0xC000_0005) & 0xFF, 5);
        assert_eq!(linux_exit_status(0xFFFF_FFFF) & 0xFF, 255);
    }

    /// #89 : l'image ouverte depuis l'Explorateur n'hérite pas de son mode
    /// (WINLUX_SHELL_APP), même passé dans un bloc d'environnement explicite.
    #[test]
    fn enfant_sans_mode_d_application_integree() {
        let mut cmd = Command::new("/bin/true");
        cmd.env("WINLUX_SHELL_APP", "explorer")
            .env("WINLUX_SHELL_PATH", "C:\\");
        forget_parent_identity(&mut cmd);
        let envs: Vec<_> = cmd.get_envs().collect();
        assert!(envs.contains(&(std::ffi::OsStr::new("WINLUX_SHELL_APP"), None)));
        assert!(envs.contains(&(std::ffi::OsStr::new("WINLUX_SERVICE_NAME"), None)));
        assert!(envs.contains(&(
            std::ffi::OsStr::new("WINLUX_SHELL_PATH"),
            Some(std::ffi::OsStr::new("C:\\"))
        )));
    }

    const ENFANT_SERVICE: &str = "WINLUX_TEST_ENFANT_SERVICE_3385";

    /// #3385 : un programme lancé par CreateProcess (lpEnvironment NULL)
    /// depuis un service n'hérite pas du nom du service. Le binaire de test
    /// est relancé comme un service (WINLUX_SERVICE_NAME posé sur sa seule
    /// commande, comme spawn_service) : rien n'est changé dans
    /// l'environnement de ce processus.
    #[test]
    fn enfant_d_un_service_sans_nom_de_service() {
        let name = format!("WinluxTest{}", std::process::id());
        let out = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "dlls::kernel32::tests_code_enfant::service_qui_lance_un_enfant",
                "--test-threads=1",
                "--include-ignored",
                "--nocapture",
            ])
            .env(ENFANT_SERVICE, "1")
            .env("WINLUX_SERVICE_NAME", &name)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned()
            + &String::from_utf8_lossy(&out.stderr);
        println!("{text}");
        assert!(text.contains("1 passed"), "service simulé : {text}");
    }

    /// Service simulé de `enfant_d_un_service_sans_nom_de_service`.
    #[test]
    #[ignore = "lancé comme processus enfant"]
    fn service_qui_lance_un_enfant() {
        if std::env::var_os(ENFANT_SERVICE).is_none() {
            return;
        }
        let name = std::env::var("WINLUX_SERVICE_NAME").unwrap();
        // L'enfant reste vivant 2 s, le temps que service_process parcoure
        // /proc, puis sort en 3 s'il voit le nom du service.
        let app = std::ffi::CString::new("/bin/sh").unwrap();
        let line = std::ffi::CString::new(
            "sh -c \"sleep 2; test -z \\\"$WINLUX_SERVICE_NAME\\\" || exit 3\"",
        )
        .unwrap();
        let startup = StartupInfoA {
            cb: std::mem::size_of::<StartupInfoA>() as u32,
            reserved: std::ptr::null_mut(),
            desktop: std::ptr::null_mut(),
            title: std::ptr::null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_chars: 0,
            y_chars: 0,
            fill_attribute: 0,
            flags: 0,
            show_window: 0,
            reserved2_size: 0,
            reserved2: std::ptr::null_mut(),
            std_input: 0,
            std_output: 0,
            std_error: 0,
        };
        let mut info = ProcessInformation {
            process: 0,
            thread: 0,
            process_id: 0,
            thread_id: 0,
        };
        let ok = unsafe {
            create_process_a(
                app.as_ptr() as *const u8,
                line.as_ptr() as *const u8,
                0,
                0,
                0,
                0,
                std::ptr::null(),
                std::ptr::null(),
                &startup,
                &mut info,
            )
        };
        assert_eq!(ok, 1);
        std::thread::sleep(std::time::Duration::from_millis(300));
        // Le service est ce processus, que service_process écarte : l'enfant
        // vivant ne doit pas être pris pour lui.
        let found =
            crate::dlls::advapi32_services::service_process(std::path::Path::new("/proc"), &name);
        println!("service_process({name}) depuis le service : {found:?}");
        assert_eq!(found, None, "l'enfant est pris pour le service");
        assert_eq!(wait_for_single_object(info.process, 10_000), 0);
        let mut code = 0;
        assert_eq!(unsafe { get_exit_code_process(info.process, &mut code) }, 1);
        println!("code de l'enfant : {code}");
        assert_eq!(code, 0, "l'enfant a hérité de WINLUX_SERVICE_NAME");
        close_handle(info.thread);
        close_handle(info.process);
    }

    const ENFANT_SORTIE: &str = "WINLUX_TEST_ENFANT_SORTIE_2758";

    /// Processus enfant de `exitprocess_0x80131500_vu_comme_un_echec`.
    #[test]
    #[ignore = "lancé comme processus enfant"]
    fn enfant_exitprocess_0x80131500() {
        if std::env::var_os(ENFANT_SORTIE).is_some() {
            flush_and_exit(0x8013_1500u32 as i32);
        }
    }

    /// #2758 : ExitProcess(0x80131500) (COR_E_EXCEPTION), vu d'un shell
    /// Linux : statut 1, plus 0. Relancé dans un processus enfant, car
    /// flush_and_exit termine le processus.
    #[test]
    fn exitprocess_0x80131500_vu_comme_un_echec() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "dlls::kernel32::tests_code_enfant::enfant_exitprocess_0x80131500",
                "--test-threads=1",
                "--include-ignored",
            ])
            .env(ENFANT_SORTIE, "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(1));
    }
}

/// Arrêt immédiat du processus courant : vide la sortie puis `_exit`, sans
/// atexit ni destructeurs, comme TerminateProcess sous Windows.
pub fn terminate_self(code: u32) -> ! {
    crate::trace!("TerminateProcess(processus courant) : fin, code {code:#x}");
    // WINLUX_WOW32_HISTORY (#2368) : historique écrit à toute fin.
    crate::wow32::dump_history_at_exit(&format!("TerminateProcess (code {code:#x})"));
    record_exit_code(code);
    crate::dlls::jobs::on_exit();
    crate::dlls::named_objects::on_exit();
    crate::dlls::doomed::on_exit();
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let _ = std::io::Write::flush(&mut std::io::stderr());
    crate::dlls::console_input::restore();
    // SAFETY: _exit termine le processus sans revenir.
    unsafe { libc::_exit(linux_exit_status(code)) }
}

pub fn flush_and_exit(code: i32) -> ! {
    // WINLUX_WOW32_HISTORY (#2368) : ExitProcess, fail-fast, _invoke_watson.
    crate::wow32::dump_history_at_exit(&format!("fin du processus (code {:#x})", code as u32));
    // Les jobs KILL_ON_JOB_CLOSE du processus se ferment avec lui (#19).
    crate::dlls::jobs::on_exit();
    crate::dlls::named_objects::on_exit();
    crate::dlls::doomed::on_exit();
    let _ = std::io::Write::flush(&mut std::io::stdout());
    crate::dlls::console_input::restore();
    crate::dlls::handle_broker::forget();
    crate::log::journal_event("session", &format!("fin du programme (code {code})"));
    crate::trace!("ExitProcess : fin, code {:#x}", code as u32);
    record_exit_code(code as u32);
    let _ = std::io::Write::flush(&mut std::io::stderr());
    // ExitProcess ne rend jamais la main au code de l'invité : pas de
    // `exit()` de la glibc, dont les gestionnaires atexit et destructeurs TLS
    // tournaient pendant que les autres threads x86 continuaient. Steam et
    // PyInstaller x86 y plantaient en lisant [0+8] après « fin » (#1440).
    // SAFETY : sorties vidées ci-dessus, _exit termine tout le processus.
    unsafe {
        libc::fflush(std::ptr::null_mut());
        libc::_exit(linux_exit_status(code as u32))
    }
}

// ---------- Fonctions supplémentaires kernel32 ----------

// --- HeapCreate / HeapDestroy / HeapSize ---
static HEAPS: OnceLock<Mutex<HashMap<usize, ()>>> = OnceLock::new();
pub unsafe extern "win64" fn heap_create(_options: u32, _initial: usize, _max: usize) -> usize {
    let h = next_handle();
    lock(HEAPS.get_or_init(|| Mutex::new(HashMap::new()))).insert(h, ());
    h
}
pub unsafe extern "win64" fn heap_destroy(heap: usize) -> i32 {
    lock(HEAPS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&heap);
    1
}
pub unsafe extern "win64" fn heap_size(_heap: usize, _flags: u32, p: *const c_void) -> usize {
    if p.is_null() {
        return usize::MAX;
    }
    let allocs = lock(HEAP_ALLOCS.get().unwrap());
    allocs.get(&(p as usize)).copied().unwrap_or(usize::MAX)
}
pub unsafe extern "win64" fn heap_validate(_heap: usize, _flags: u32, _p: *const c_void) -> i32 {
    1
}
pub unsafe extern "win64" fn heap_set_information(
    _heap: usize,
    _class: u32,
    _info: *const c_void,
    _size: usize,
) -> i32 {
    1
}

// --- FindFirstFileA/W / FindNextFileA/W / FindClose ---
#[repr(C)]
pub struct Win32FindDataA {
    pub attributes: u32,
    pub creation_time: [u32; 2],
    pub last_access_time: [u32; 2],
    pub last_write_time: [u32; 2],
    pub file_size_high: u32,
    pub file_size_low: u32,
    pub reserved0: u32,
    pub reserved1: u32,
    pub file_name: [u8; 260],
    pub alternate_name: [u8; 14],
}

struct FindState {
    entries: Vec<(String, std::fs::Metadata)>,
    pos: usize,
}
static FIND_HANDLES: OnceLock<Mutex<HashMap<usize, FindState>>> = OnceLock::new();

fn glob_match(pattern: &str, name: &str) -> bool {
    if pattern == "*" || pattern == "*.*" {
        return true;
    }
    let pl = pattern.to_ascii_lowercase();
    let nl = name.to_ascii_lowercase();
    let mut pi = pl.as_bytes().iter().peekable();
    let mut ni = nl.as_bytes().iter().peekable();
    fn m(
        p: &mut std::iter::Peekable<std::slice::Iter<u8>>,
        n: &mut std::iter::Peekable<std::slice::Iter<u8>>,
    ) -> bool {
        loop {
            match p.peek() {
                None => return n.peek().is_none(),
                Some(&&b'*') => {
                    p.next();
                    if p.peek().is_none() {
                        return true;
                    }
                    while n.peek().is_some() {
                        let mut p2 = p.clone();
                        let mut n2 = n.clone();
                        if m(&mut p2, &mut n2) {
                            return true;
                        }
                        n.next();
                    }
                    return false;
                }
                Some(&&b'?') => {
                    p.next();
                    if n.next().is_none() {
                        return false;
                    }
                }
                Some(&&c) => {
                    if n.next() != Some(&c) {
                        return false;
                    }
                    p.next();
                }
            }
        }
    }
    m(&mut pi, &mut ni)
}

unsafe fn fill_find_data_a(data: *mut Win32FindDataA, name: &str, meta: &std::fs::Metadata) {
    std::ptr::write_bytes(data, 0, 1);
    let d = &mut *data;
    d.attributes = if meta.is_dir() { 0x10 } else { 0x80 }; // FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_NORMAL
    if name.starts_with('.') {
        d.attributes |= 0x02;
    } // FILE_ATTRIBUTE_HIDDEN
    if crate::dlls::winfile::session_file(name.as_bytes()) {
        d.attributes |= 0x06; // HIDDEN | SYSTEM : lanceur de la session (#3000)
    }
    let size = meta.len();
    d.file_size_low = size as u32;
    d.file_size_high = (size >> 32) as u32;
    // Write the name
    let bytes = crate::dlls::encode_ansi(name);
    let n = bytes.len().min(259);
    d.file_name[..n].copy_from_slice(&bytes[..n]);
}

pub unsafe extern "win64" fn find_first_file_a(
    pattern: *const u8,
    data: *mut Win32FindDataA,
) -> usize {
    if pattern.is_null() || data.is_null() {
        crate::process::set_last_error(87);
        return usize::MAX;
    }
    let pat_str = crate::dlls::cstr(pattern);
    let path = crate::paths::to_linux(&pat_str);
    let (dir, file_pattern) = match path.parent() {
        Some(d) if d.as_os_str().is_empty() => (
            std::path::PathBuf::from("."),
            path.file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| "*".into()),
        ),
        Some(d) => (
            d.to_path_buf(),
            path.file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_else(|| "*".into()),
        ),
        None => {
            crate::process::set_last_error(3);
            return usize::MAX;
        }
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        crate::process::set_last_error(3);
        return usize::MAX;
    };
    let mut entries = Vec::new();
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if glob_match(&file_pattern, &name) {
            if let Ok(meta) = entry.metadata() {
                entries.push((name, meta));
            }
        }
    }
    if entries.is_empty() {
        crate::process::set_last_error(18);
        return usize::MAX;
    } // ERROR_NO_MORE_FILES
    fill_find_data_a(data, &entries[0].0, &entries[0].1);
    let h = next_handle();
    lock(FIND_HANDLES.get_or_init(|| Mutex::new(HashMap::new())))
        .insert(h, FindState { entries, pos: 1 });
    h
}

pub unsafe extern "win64" fn find_next_file_a(handle: usize, data: *mut Win32FindDataA) -> i32 {
    if data.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let mut handles = lock(FIND_HANDLES.get_or_init(|| Mutex::new(HashMap::new())));
    let Some(state) = handles.get_mut(&handle) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if state.pos >= state.entries.len() {
        crate::process::set_last_error(18);
        return 0;
    }
    let (name, meta) = &state.entries[state.pos];
    fill_find_data_a(data, name, meta);
    state.pos += 1;
    1
}

pub extern "win64" fn find_close(handle: usize) -> i32 {
    lock(FIND_HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).remove(&handle);
    1
}

// --- SRW Locks (Slim Reader/Writer) ---
// L'état vit dans le mot du verrou lui-même, comme sous Windows : un mot
// nul est un verrou libre. Un programme qui remet le mot à zéro
// (SRWLOCK_INIT) ou réutilise la mémoire d'un objet libéré retrouve donc
// un verrou libre ; avec un état tenu à part et indexé par l'adresse, un
// verrou resté « pris » dans une mémoire réutilisée bloquait pour toujours
// (runtime msys2 de Git pour Windows). Seuls les 32 bits de poids faible
// servent, aussi pour les programmes 32 bits ; l'attente est un futex.
const SRW_EXCLUSIVE: u32 = 1;
/// Un fil dort sur le futex : la libération doit le réveiller.
const SRW_SLEEPERS: u32 = 2;
/// Un écrivain attend : les nouveaux lecteurs patientent pour ne pas
/// l'affamer.
const SRW_WRITER_WAITING: u32 = 4;
/// Un lecteur de plus (bits 3 et au-delà).
const SRW_READER: u32 = 8;

fn srw_word(p: usize) -> &'static AtomicU32 {
    unsafe { &*(p as *const AtomicU32) }
}

/// Attente d'un SRW, pour la trace des longues attentes.
struct SrwWait {
    p: usize,
    mode: &'static str,
    start: std::time::Instant,
    told: bool,
}

impl SrwWait {
    fn new(p: usize, mode: &'static str) -> Self {
        SrwWait {
            p,
            mode,
            start: std::time::Instant::now(),
            told: false,
        }
    }

    /// Délai du prochain sommeil : jusqu'au seuil des longues attentes, puis
    /// sans fin une fois l'attente notée (état du mot à ce moment-là).
    fn timeout(&mut self, seen: u32) -> Option<std::time::Duration> {
        use crate::dlls::fil_trace;
        if self.told || !fil_trace::active() {
            return None;
        }
        let left = fil_trace::LONG_WAIT.saturating_sub(self.start.elapsed());
        if !left.is_zero() {
            return Some(left);
        }
        self.told = true;
        fil_trace::note_long_wait(&format!(
            "SRW 0x{:x} {} ({}, lecteurs {}, écrivain en attente : {})",
            self.p,
            self.mode,
            if seen & SRW_EXCLUSIVE != 0 {
                "tenu en exclusif"
            } else {
                "sans exclusif"
            },
            seen / SRW_READER,
            if seen & SRW_WRITER_WAITING != 0 {
                "oui"
            } else {
                "non"
            }
        ));
        None
    }

    fn done(&self) {
        if self.told {
            crate::dlls::fil_trace::note_long_wait_end(
                &format!("SRW 0x{:x} {}", self.p, self.mode),
                self.start.elapsed(),
            );
        }
    }
}

/// Note qu'on va dormir (avec `flags` en plus), puis dort tant que le mot
/// vaut ce qu'on y a vu.
fn srw_sleep(w: &AtomicU32, seen: u32, flags: u32, wait: &mut SrwWait) {
    let want = seen | SRW_SLEEPERS | flags;
    if want != seen
        && w.compare_exchange(seen, want, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return;
    }
    let timeout = wait.timeout(want);
    unsafe { super::msvcp140::futex_wait(w, want, timeout) };
}

fn srw_wake(w: &AtomicU32, before: u32) {
    if before & SRW_SLEEPERS != 0 {
        w.fetch_and(!SRW_SLEEPERS, Ordering::AcqRel);
        unsafe { super::msvcp140::futex_wake(w, i32::MAX) };
    }
}

pub extern "win64" fn initialize_srw_lock(p: usize) {
    if p != 0 {
        unsafe {
            std::ptr::write_bytes(p as *mut u8, 0, crate::wow32::pointer_size());
        }
    }
}
pub extern "win64" fn acquire_srw_lock_exclusive(p: usize) {
    if p == 0 {
        return;
    }
    let w = srw_word(p);
    let mut wait = SrwWait::new(p, "exclusif");
    loop {
        let s = w.load(Ordering::Acquire);
        if s & SRW_EXCLUSIVE == 0 && s < SRW_READER {
            if w.compare_exchange(
                s,
                (s | SRW_EXCLUSIVE) & !SRW_WRITER_WAITING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
            {
                wait.done();
                return;
            }
            continue;
        }
        srw_sleep(w, s, SRW_WRITER_WAITING, &mut wait);
    }
}
pub extern "win64" fn release_srw_lock_exclusive(p: usize) {
    if p == 0 {
        return;
    }
    let w = srw_word(p);
    let before = w.fetch_and(!SRW_EXCLUSIVE, Ordering::AcqRel);
    srw_wake(w, before);
}
pub extern "win64" fn acquire_srw_lock_shared(p: usize) {
    if p == 0 {
        return;
    }
    let w = srw_word(p);
    let mut wait = SrwWait::new(p, "partagé");
    loop {
        let s = w.load(Ordering::Acquire);
        if s & (SRW_EXCLUSIVE | SRW_WRITER_WAITING) == 0 {
            if w.compare_exchange(s, s + SRW_READER, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                wait.done();
                return;
            }
            continue;
        }
        srw_sleep(w, s, 0, &mut wait);
    }
}
pub extern "win64" fn release_srw_lock_shared(p: usize) {
    if p == 0 {
        return;
    }
    let w = srw_word(p);
    let mut s = w.load(Ordering::Acquire);
    loop {
        if s < SRW_READER {
            return; // Pas de lecteur : libération en trop, ignorée.
        }
        match w.compare_exchange(s, s - SRW_READER, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(now) => s = now,
        }
    }
    if s - SRW_READER < SRW_READER {
        srw_wake(w, s);
    }
}
pub extern "win64" fn try_acquire_srw_lock_exclusive(p: usize) -> u8 {
    if p == 0 {
        return 0;
    }
    let w = srw_word(p);
    let s = w.load(Ordering::Acquire);
    (s & SRW_EXCLUSIVE == 0
        && s < SRW_READER
        && w.compare_exchange(s, s | SRW_EXCLUSIVE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()) as u8
}
pub extern "win64" fn try_acquire_srw_lock_shared(p: usize) -> u8 {
    if p == 0 {
        return 0;
    }
    let w = srw_word(p);
    let mut s = w.load(Ordering::Acquire);
    while s & SRW_EXCLUSIVE == 0 {
        match w.compare_exchange(s, s + SRW_READER, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return 1,
            Err(now) => s = now,
        }
    }
    0
}

// --- Condition Variables ---
// Même table pour kernel32 et les RtlSleepConditionVariable* de ntdll.
pub(crate) struct CondVarState {
    cv: Condvar,
    mu: Mutex<()>,
}
static COND_VARS: OnceLock<Mutex<HashMap<usize, Arc<CondVarState>>>> = OnceLock::new();

pub(crate) fn get_condvar(p: usize) -> Arc<CondVarState> {
    let mut map = lock(COND_VARS.get_or_init(|| Mutex::new(HashMap::new())));
    map.entry(p)
        .or_insert_with(|| {
            Arc::new(CondVarState {
                cv: Condvar::new(),
                mu: Mutex::new(()),
            })
        })
        .clone()
}

/// Attente sur une variable de condition : `release` relâche le verrou
/// applicatif une fois le mutex interne pris (un réveil émis entre les deux
/// n'est donc jamais perdu), `reacquire` le reprend avant de rendre la main.
/// Renvoie vrai si le délai a expiré.
pub(crate) fn condvar_sleep(
    cv: usize,
    ms: u32,
    release: impl FnOnce(),
    reacquire: impl FnOnce(),
) -> bool {
    let cond = get_condvar(cv);
    let guard = cond.mu.lock().unwrap_or_else(|e| e.into_inner());
    release();
    let timed_out = if ms == u32::MAX {
        let (start, mut told) = (std::time::Instant::now(), false);
        let g = wait_noting(&cond.cv, guard, start, &mut told, |_| {
            format!("variable de condition 0x{cv:x}")
        });
        // Un réveil sans signal est permis : la notation faite, on attend
        // le vrai signal sans délai.
        if !told
            && crate::dlls::fil_trace::active()
            && start.elapsed() >= crate::dlls::fil_trace::LONG_WAIT
        {
            crate::dlls::fil_trace::note_long_wait(&format!("variable de condition 0x{cv:x}"));
            drop(
                cond.cv
                    .wait(g)
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
            );
            told = true;
        } else {
            drop(g);
        }
        if told {
            crate::dlls::fil_trace::note_long_wait_end(
                &format!("variable de condition 0x{cv:x}"),
                start.elapsed(),
            );
        }
        false
    } else {
        let (g, result) = cond
            .cv
            .wait_timeout(guard, std::time::Duration::from_millis(ms as u64))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(g);
        result.timed_out()
    };
    reacquire();
    timed_out
}

pub extern "win64" fn initialize_condition_variable(p: usize) {
    if p != 0 {
        unsafe {
            std::ptr::write_bytes(p as *mut u8, 0, crate::wow32::pointer_size());
        }
    }
}
pub extern "win64" fn sleep_condition_variable_srw(
    cv: usize,
    srw: usize,
    ms: u32,
    flags: u32,
) -> i32 {
    // CONDITION_VARIABLE_LOCKMODE_SHARED (1) : le SRW est tenu en partagé.
    let shared = flags & 1 != 0;
    let timed_out = condvar_sleep(
        cv,
        ms,
        || {
            if shared {
                release_srw_lock_shared(srw)
            } else {
                release_srw_lock_exclusive(srw)
            }
        },
        || {
            if shared {
                acquire_srw_lock_shared(srw)
            } else {
                acquire_srw_lock_exclusive(srw)
            }
        },
    );
    if timed_out {
        crate::process::set_last_error(1460); // ERROR_TIMEOUT (libc++ le teste)
        0
    } else {
        1
    }
}
pub extern "win64" fn sleep_condition_variable_cs(cv: usize, cs: usize, ms: u32) -> i32 {
    let timed_out = condvar_sleep(
        cv,
        ms,
        || unsafe { leave_critical_section(cs as *mut c_void) },
        || unsafe { enter_critical_section(cs as *mut c_void) },
    );
    if timed_out {
        crate::process::set_last_error(1460); // ERROR_TIMEOUT (libc++ le teste)
        0
    } else {
        1
    }
}
pub extern "win64" fn wake_condition_variable(cv: usize) {
    let cond = get_condvar(cv);
    // Prendre `mu` : un dormeur qui a relâché le verrou applicatif mais n'est
    // pas encore dans `wait` ne doit pas rater le réveil.
    let _g = cond.mu.lock().unwrap_or_else(|e| e.into_inner());
    cond.cv.notify_one();
}
pub extern "win64" fn wake_all_condition_variable(cv: usize) {
    let cond = get_condvar(cv);
    let _g = cond.mu.lock().unwrap_or_else(|e| e.into_inner());
    cond.cv.notify_all();
}

// --- InitOnce ---
// Le mot INIT_ONCE porte l'état dans ses deux bits bas (0 : jamais commencé,
// 1 : initialisation en cours, 2 : terminée) et le contexte dans les bits
// hauts, comme sous Windows. Les prétendants attendent sous un verrou global
// (Mutex + Condvar) que le premier termine : une seule initialisation, sans
// course entre deux threads qui lisent « pas encore fait » en même temps.
const INIT_ONCE_CHECK_ONLY: u32 = 1;
const INIT_ONCE_ASYNC: u32 = 2;
const INIT_ONCE_INIT_FAILED: u32 = 4;
static INIT_ONCE_GATE: OnceLock<(Mutex<()>, Condvar)> = OnceLock::new();
fn init_once_gate() -> &'static (Mutex<()>, Condvar) {
    INIT_ONCE_GATE.get_or_init(|| (Mutex::new(()), Condvar::new()))
}
pub extern "win64" fn init_once_begin_initialize(
    init_once: usize,
    flags: u32,
    pending: *mut i32,
    context: *mut usize,
) -> i32 {
    if init_once == 0 || pending.is_null() || flags & !(INIT_ONCE_CHECK_ONLY | INIT_ONCE_ASYNC) != 0
    {
        crate::process::set_last_error(87);
        return 0;
    }
    let (mu, cv) = init_once_gate();
    let mut guard = mu.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let value = unsafe { crate::wow32::read_ptr(init_once) };
        match value & 3 {
            2 => {
                unsafe {
                    *pending = 0;
                    if !context.is_null() {
                        *context = value & !3;
                    }
                }
                return 1;
            }
            0 if flags & INIT_ONCE_CHECK_ONLY != 0 => {
                crate::process::set_last_error(1001); // ERROR_GEN_FAILURE : rien n'a encore été fait
                unsafe { *pending = 1 };
                return 0;
            }
            0 => {
                // Mode asynchrone : plusieurs initialisations concurrentes sont
                // permises, seule la première InitOnceComplete est retenue.
                if flags & INIT_ONCE_ASYNC == 0 {
                    unsafe { crate::wow32::write_ptr(init_once, 1) };
                }
                unsafe { *pending = 1 };
                return 1;
            }
            _ => {
                if flags & INIT_ONCE_CHECK_ONLY != 0 {
                    crate::process::set_last_error(1001);
                    unsafe { *pending = 1 };
                    return 0;
                }
                if flags & INIT_ONCE_ASYNC != 0 {
                    unsafe { *pending = 1 };
                    return 1;
                }
                guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
        }
    }
}
pub extern "win64" fn init_once_complete(init_once: usize, flags: u32, context: usize) -> i32 {
    if init_once == 0 || context & 3 != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let (mu, cv) = init_once_gate();
    let _guard = mu.lock().unwrap_or_else(|e| e.into_inner());
    let value = unsafe { crate::wow32::read_ptr(init_once) };
    if value & 3 == 2 {
        // Déjà terminée par un autre initialiseur (mode asynchrone).
        crate::process::set_last_error(1001);
        return 0;
    }
    let new = if flags & INIT_ONCE_INIT_FAILED != 0 {
        0
    } else {
        context | 2
    };
    unsafe { crate::wow32::write_ptr(init_once, new) };
    cv.notify_all();
    1
}
pub extern "win64" fn init_once_initialize(init_once: usize) {
    if init_once != 0 {
        unsafe {
            std::ptr::write_bytes(init_once as *mut u8, 0, crate::wow32::pointer_size());
        }
    }
}
/// `InitOnceExecuteOnce` : exécute `callback(init_once, parameter, context)`
/// une seule fois ; les autres threads attendent qu'il ait terminé.
pub unsafe extern "win64" fn init_once_execute_once(
    init_once: usize,
    callback: usize,
    parameter: usize,
    context: *mut usize,
) -> i32 {
    if init_once == 0 || callback == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let mut pending = 0;
    if init_once_begin_initialize(init_once, 0, &mut pending, context) == 0 {
        return 0;
    }
    if pending == 0 {
        return 1;
    }
    let f: extern "win64" fn(usize, usize, *mut usize) -> i32 = std::mem::transmute(callback);
    let mut produced = 0usize;
    let ok = f(init_once, parameter, &mut produced) != 0;
    if !context.is_null() {
        *context = produced;
    }
    init_once_complete(
        init_once,
        if ok { 0 } else { INIT_ONCE_INIT_FAILED },
        if ok { produced & !3 } else { 0 },
    );
    i32::from(ok)
}
// --- Fiber Local Storage (FLS) ---
static FLS_CALLBACKS: OnceLock<Mutex<HashMap<u32, usize>>> = OnceLock::new();

pub extern "win64" fn fls_alloc(callback: usize) -> u32 {
    // FlsGetValue/FlsSetValue lisent les mêmes cases TEB que TlsGetValue :
    // l'index doit donc venir de la même table que TlsAlloc, sinon le premier
    // FlsAlloc (CRT) et le premier TlsAlloc (application) partagent la case 0.
    let slot = tls_alloc();
    if slot != u32::MAX && callback != 0 {
        lock(FLS_CALLBACKS.get_or_init(|| Mutex::new(HashMap::new()))).insert(slot, callback);
    }
    slot
}
pub extern "win64" fn fls_free(slot: u32) -> i32 {
    lock(FLS_CALLBACKS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&slot);
    tls_free(slot)
}
pub extern "win64" fn fls_get_value(slot: u32) -> *mut c_void {
    crate::process::tls_value(slot).unwrap_or(0) as *mut c_void
}
pub unsafe extern "win64" fn fls_set_value(slot: u32, data: *mut c_void) -> i32 {
    crate::process::set_tls_value(slot, data as usize);
    1
}

// --- Interlocked SList ---
// Même implémentation que RtlInterlockedPushEntrySList & co. (ntdll) : une
// seule table et un verrou global, l'en-tête de 16 octets ne pouvant pas être
// mis à jour atomiquement sans CMPXCHG16B.
pub extern "win64" fn initialize_slist_head(head: usize) {
    unsafe { super::ntdll::rtl_initialize_slist_head(head as *mut u8) }
}
pub unsafe extern "win64" fn interlocked_push_entry_slist(head: usize, entry: usize) -> usize {
    super::ntdll::rtl_interlocked_push_entry_slist(head as *mut u8, entry as *mut u8) as usize
}
pub unsafe extern "win64" fn interlocked_pop_entry_slist(head: usize) -> usize {
    super::ntdll::rtl_interlocked_pop_entry_slist(head as *mut u8) as usize
}
pub unsafe extern "win64" fn interlocked_flush_slist(head: usize) -> usize {
    super::ntdll::rtl_interlocked_flush_slist(head as *mut u8) as usize
}
pub unsafe extern "win64" fn query_depth_slist(head: usize) -> u16 {
    super::ntdll::rtl_query_depth_slist(head as *const u8)
}
// --- Encode/Decode Pointer ---
pub extern "win64" fn encode_pointer(ptr: usize) -> usize {
    pointer_xor(ptr)
}
pub extern "win64" fn decode_pointer(ptr: usize) -> usize {
    pointer_xor(ptr)
}
/// Programme x86 : valeur codée sur 32 bits, comme un pointeur de ce
/// programme ; sinon la passerelle la signale « au-dessus de 4 Go » (#1642).
fn pointer_xor(ptr: usize) -> usize {
    let v = ptr ^ 0xDEAD_BEEF_CAFE_BABE;
    if crate::wow32::active() {
        v as u32 as usize
    } else {
        v
    }
}

// --- Helpers (hostname, date/time without chrono/nix) ---
pub(crate) fn get_hostname_string() -> String {
    let mut buf = [0u8; 256];
    if unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) } == 0 {
        let len = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..len]).into_owned()
    } else {
        "WINLUX".into()
    }
}

// --- GetLogicalDrives, GetComputerName, GetUserName ---
pub extern "win64" fn get_logical_drives() -> u32 {
    // C:, Z: et les lecteurs dynamiques (images montées, lecteurs réseau).
    0x04 | 0x0200_0000 | crate::mounts::drive_mask()
}

pub unsafe extern "win64" fn get_computer_name_a(buf: *mut u8, size: *mut u32) -> i32 {
    if buf.is_null() || size.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let name = get_hostname_string();
    let upper = name.to_ascii_uppercase();
    let n = upper.len();
    if (*size as usize) <= n {
        *size = (n + 1) as u32;
        crate::process::set_last_error(122);
        return 0;
    }
    std::ptr::copy_nonoverlapping(upper.as_bytes().as_ptr(), buf, n);
    *buf.add(n) = 0;
    *size = n as u32;
    1
}

pub unsafe extern "win64" fn get_computer_name_w(buf: *mut u16, size: *mut u32) -> i32 {
    if buf.is_null() || size.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let name = get_hostname_string();
    let upper = name.to_ascii_uppercase();
    let n = upper.encode_utf16().count() as u32;
    if *size <= n {
        *size = n + 1;
        crate::process::set_last_error(111);
        return 0;
    }
    crate::dlls::put_w(&upper, buf, *size);
    *size = n;
    1
}

// --- GetLocaleInfoA/W ---

// --- GetDateFormatA/W, GetTimeFormatA/W (basic) ---

// --- GetNumberOfProcessors ---
pub extern "win64" fn get_active_processor_count(_group: u16) -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
}

// --- Waitable Timer (stubs) ---
// --- Minuteurs (CreateWaitableTimer) ---
// Un minuteur est un événement de la table des handles (donc attendable par
// WaitForSingleObject/WaitForMultipleObjects) ; SetWaitableTimer programme un
// thread qui le signale à l'échéance puis à chaque période. La génération
// invalide les programmations précédentes (CancelWaitableTimer, nouveau
// SetWaitableTimer, CloseHandle).
static WAITABLE_TIMERS: OnceLock<Mutex<HashMap<usize, Arc<AtomicUsize>>>> = OnceLock::new();
fn waitable_timers() -> &'static Mutex<HashMap<usize, Arc<AtomicUsize>>> {
    WAITABLE_TIMERS.get_or_init(|| Mutex::new(HashMap::new()))
}
fn remove_waitable_timer(h: usize) -> bool {
    match lock(waitable_timers()).remove(&h) {
        Some(generation) => {
            generation.fetch_add(1, Ordering::AcqRel);
            true
        }
        None => false,
    }
}
pub unsafe extern "win64" fn create_waitable_timer_a(
    _attr: usize,
    manual: i32,
    name: *const u8,
) -> usize {
    let obj = SyncHandle::Event(Arc::new(EventObject::new(manual != 0, false)));
    let h = create_sync(obj, named_event(name));
    if h != 0 {
        lock(waitable_timers()).insert(h, Arc::new(AtomicUsize::new(0)));
    }
    h
}
pub unsafe extern "win64" fn create_waitable_timer_w(
    attr: usize,
    manual: i32,
    name: *const u16,
) -> usize {
    let n = sync_name_w(name);
    create_waitable_timer_a(
        attr,
        manual,
        n.as_ref().map_or(std::ptr::null(), |c| c.as_ptr().cast()),
    )
}
/// OpenWaitableTimerW : minuteur nommé de ce processus. Le handle ouvert
/// partage le compteur d'armement du minuteur d'origine.
pub unsafe extern "win64" fn open_waitable_timer_w(
    access: u32,
    inherit: i32,
    name: *const u16,
) -> usize {
    let Some(n) = sync_name_w(name) else {
        crate::process::set_last_error(87);
        return 0;
    };
    let h = open_event_a(access, inherit, n.as_ptr().cast());
    if h == 0 {
        return 0;
    }
    let Some(SyncHandle::Event(obj)) = lookup_sync(h) else {
        return h;
    };
    let timers: Vec<(usize, Arc<AtomicUsize>)> = lock(waitable_timers())
        .iter()
        .map(|(&t, g)| (t, g.clone()))
        .collect();
    let generation = timers.into_iter().find_map(|(t, g)| match lookup_sync(t) {
        Some(SyncHandle::Event(o)) if Arc::ptr_eq(&o, &obj) => Some(g),
        _ => None,
    });
    match generation {
        Some(g) => {
            lock(waitable_timers()).insert(h, g);
            h
        }
        None => {
            // Le nom désigne un événement, pas un minuteur.
            close_handle(h);
            crate::process::set_last_error(6);
            0
        }
    }
}
pub unsafe extern "win64" fn create_waitable_timer_ex_w(
    attr: usize,
    name: *const u16,
    flags: u32,
    _access: u32,
) -> usize {
    // CREATE_WAITABLE_TIMER_MANUAL_RESET = 1.
    create_waitable_timer_w(attr, i32::from(flags & 1 != 0), name)
}
pub unsafe extern "win64" fn set_waitable_timer(
    h: usize,
    due: *const i64,
    period: i32,
    routine: usize,
    arg: usize,
    _resume: i32,
) -> i32 {
    let Some(generation) = lock(waitable_timers()).get(&h).cloned() else {
        crate::process::set_last_error(6);
        return 0;
    };
    let Some(SyncHandle::Event(event)) = lookup_sync(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if due.is_null() || period < 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let due = due.read_unaligned();
    // Échéance : relative (négative, en unités de 100 ns) ou absolue (FILETIME).
    let first = if due <= 0 {
        std::time::Duration::from_nanos((-due) as u64 * 100)
    } else {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| (d.as_nanos() / 100) as i64)
            + crate::intl::tz::FILETIME_UNIX_EPOCH;
        std::time::Duration::from_nanos((due - now).max(0) as u64 * 100)
    };
    let my_generation = generation.fetch_add(1, Ordering::AcqRel) + 1;
    event.store(&mut lock(&event.signaled), false);
    let period = std::time::Duration::from_millis(period as u64);
    // pfnCompletionRoutine (Learn, SetWaitableTimer) : appelée par le fil qui
    // a armé le minuteur, quand il attend en mode alertable, avec
    // (lpArgToCompletionRoutine, dwTimerLowValue, dwTimerHighValue). DirectSound
    // de PortAudio (Audacity) ne cadence son traitement que par cette routine :
    // l'ignorer laissait lecture et enregistrement muets (#3117).
    let apc = (routine != 0).then(|| {
        (
            std::thread::current().id(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    });
    let spawned = std::thread::Builder::new()
        .name("winlux-waitable-timer".into())
        .spawn(move || {
            let mut wait = first;
            loop {
                std::thread::sleep(wait);
                if generation.load(Ordering::Acquire) != my_generation {
                    return;
                }
                {
                    let _gate = sync_gate();
                    event.store(&mut lock(&event.signaled), true);
                    if let Some(w) = event.shared.get() {
                        w.wake();
                    }
                    event.changed.notify_all();
                    wake_multi_waiters(&*event);
                }
                // Une seule routine en attente par minuteur : un fil qui
                // n'attend jamais en mode alertable n'accumule rien.
                if let Some((thread, pending)) = &apc {
                    if !pending.swap(true, Ordering::AcqRel) {
                        let at = filetime_now();
                        queue_apc(
                            *thread,
                            Apc::Timer(routine, arg, at as u32, (at >> 32) as u32, pending.clone()),
                        );
                    }
                }
                if period.is_zero() {
                    return;
                }
                wait = period;
            }
        });
    if spawned.is_err() {
        crate::process::set_last_error(8);
        return 0;
    }
    1
}
pub extern "win64" fn cancel_waitable_timer(h: usize) -> i32 {
    match lock(waitable_timers()).get(&h) {
        Some(generation) => {
            generation.fetch_add(1, Ordering::AcqRel);
            1
        }
        None => {
            crate::process::set_last_error(6);
            0
        }
    }
}
// --- GetFileInformationByHandle ---
#[repr(C)]
pub struct ByHandleFileInformation {
    pub attributes: u32,
    pub creation_time: [u32; 2],
    pub last_access_time: [u32; 2],
    pub last_write_time: [u32; 2],
    pub volume_serial: u32,
    pub file_size_high: u32,
    pub file_size_low: u32,
    pub number_of_links: u32,
    pub file_index_high: u32,
    pub file_index_low: u32,
}

/// GetFileInformationByHandle, lu par fstat sur le descripteur du handle :
/// fichier, dossier, mais aussi handle standard redirigé vers un fichier,
/// /dev/null ou un terminal (Python 3.12 x86, #1436). Seuls les
/// fichiers ouverts par CreateFile étaient reconnus.
pub unsafe extern "win64" fn get_file_information_by_handle(
    handle: usize,
    info: *mut ByHandleFileInformation,
) -> i32 {
    if info.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let fd = handle_to_fd(handle);
    if fd < 0 {
        crate::process::set_last_error(6);
        return 0;
    }
    let mut st: libc::stat = std::mem::zeroed();
    if libc::fstat(fd, &mut st) != 0 {
        crate::process::set_last_error(6);
        return 0;
    }
    let is_dir = st.st_mode & libc::S_IFMT == libc::S_IFDIR;
    let mut attrs = if is_dir { 0x10 } else { 0 };
    if st.st_mode & libc::S_IFMT == libc::S_IFREG && st.st_mode & 0o222 == 0 {
        attrs |= 0x1;
    }
    if attrs == 0 {
        attrs = 0x80;
    }
    let ft = |t: i64| -> [u32; 2] { [t as u32, (t >> 32) as u32] };
    let modified = unix_to_filetime(st.st_mtime, st.st_mtime_nsec);
    let changed = unix_to_filetime(st.st_ctime, st.st_ctime_nsec);
    let size = if st.st_mode & libc::S_IFMT == libc::S_IFREG {
        st.st_size as u64
    } else {
        0
    };
    std::ptr::write_bytes(info, 0, 1);
    let i = &mut *info;
    i.attributes = attrs;
    i.creation_time = ft(modified.min(changed));
    i.last_access_time = ft(unix_to_filetime(st.st_atime, st.st_atime_nsec));
    i.last_write_time = ft(modified);
    i.volume_serial = st.st_dev as u32;
    i.file_size_high = (size >> 32) as u32;
    i.file_size_low = size as u32;
    i.number_of_links = (st.st_nlink as u32).max(1);
    i.file_index_high = (st.st_ino >> 32) as u32;
    i.file_index_low = st.st_ino as u32;
    1
}

/// Date Unix (secondes, nanosecondes) → FILETIME.
fn unix_to_filetime(secs: i64, nsecs: i64) -> i64 {
    secs * 10_000_000 + nsecs / 100 + 116_444_736_000_000_000
}

/// GetFileInformationByHandleEx : FileBasicInfo (0), FileStandardInfo (1),
/// FileNameInfo (2), FileAttributeTagInfo (9) et FileIdInfo (18), lus par
/// fstat sur le descripteur du handle (fichier ou dossier).
pub unsafe extern "win64" fn get_file_information_by_handle_ex(
    handle: usize,
    class: u32,
    out: *mut u8,
    size: u32,
) -> i32 {
    let fd = handle_to_fd(handle);
    if fd < 0 {
        crate::process::set_last_error(6);
        return 0;
    }
    // Listes de dossier (FileIdBothDirectory(Restart)Info,
    // FileFullDirectory(Restart)Info) : celles de NtQueryDirectoryFile.
    // `remove_dir_all` de la bibliothèque Rust parcourt ainsi le dossier à
    // effacer ; sans elles le dossier restait (rm-* de Discord, #1885).
    if let Some((nt, restart)) = match class {
        10 => Some((37, false)),
        11 => Some((37, true)),
        14 => Some((2, false)),
        15 => Some((2, true)),
        _ => None,
    } {
        let mut iosb = [0u64; 2];
        let st = crate::dlls::ntdll_file::NtQueryDirectoryFile(
            handle,
            0,
            0,
            0,
            iosb.as_mut_ptr() as *mut std::ffi::c_void,
            out,
            size,
            nt,
            0,
            std::ptr::null(),
            u8::from(restart),
        );
        if st != 0 {
            crate::process::set_last_error(match st {
                0x8000_0006 => 18,  // STATUS_NO_MORE_FILES → ERROR_NO_MORE_FILES
                0x8000_0005 => 234, // STATUS_BUFFER_OVERFLOW → ERROR_MORE_DATA
                _ => crate::dlls::ntdll::rtl_nt_status_to_dos_error(st as i32),
            });
            return 0;
        }
        return 1;
    }
    let mut st: libc::stat = std::mem::zeroed();
    if libc::fstat(fd, &mut st) != 0 {
        crate::process::set_last_error(6);
        return 0;
    }
    let is_dir = st.st_mode & libc::S_IFMT == libc::S_IFDIR;
    let path = std::fs::read_link(format!("/proc/self/fd/{fd}")).ok();
    let hidden = path
        .as_ref()
        .and_then(|p| p.file_name())
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    let mut attrs = if is_dir { 0x10 } else { 0 };
    if st.st_mode & 0o222 == 0 {
        attrs |= 0x1;
    }
    if hidden {
        attrs |= 0x2;
    }
    if attrs == 0 {
        attrs = 0x80;
    }
    let need = |n: u32| -> bool {
        if out.is_null() || size < n {
            crate::process::set_last_error(24); // ERROR_BAD_LENGTH
            false
        } else {
            std::ptr::write_bytes(out, 0, n as usize);
            true
        }
    };
    let put64 = |o: usize, v: i64| (out.add(o) as *mut i64).write_unaligned(v);
    let put32 = |o: usize, v: u32| (out.add(o) as *mut u32).write_unaligned(v);
    match class {
        0 => {
            if !need(40) {
                return 0;
            }
            let modified = unix_to_filetime(st.st_mtime, st.st_mtime_nsec);
            put64(
                0,
                modified.min(unix_to_filetime(st.st_ctime, st.st_ctime_nsec)),
            );
            put64(8, unix_to_filetime(st.st_atime, st.st_atime_nsec));
            put64(16, modified);
            put64(24, unix_to_filetime(st.st_ctime, st.st_ctime_nsec));
            put32(32, attrs);
        }
        1 => {
            if !need(24) {
                return 0;
            }
            let len = if is_dir { 0 } else { st.st_size };
            put64(0, st.st_blocks * 512);
            put64(8, len);
            put32(16, st.st_nlink as u32);
            *out.add(21) = u8::from(is_dir);
        }
        2 => {
            let wide: Vec<u16> = if let Some(name) = crate::dlls::named_pipes::file_name(handle) {
                name
            } else {
                let Some(p) = path else {
                    crate::process::set_last_error(6);
                    return 0;
                };
                let win = crate::paths::to_windows(&p);
                let rest = win.get(2..).unwrap_or(&win);
                rest.encode_utf16().collect()
            };
            if out.is_null() || size < 4 {
                crate::process::set_last_error(24);
                return 0;
            }
            put32(0, (wide.len() * 2) as u32);
            let room = (size as usize - 4) / 2;
            let n = wide.len().min(room);
            std::ptr::copy_nonoverlapping(wide.as_ptr(), out.add(4) as *mut u16, n);
            if n < wide.len() {
                crate::process::set_last_error(234); // ERROR_MORE_DATA
                return 0;
            }
        }
        9 => {
            if !need(8) {
                return 0;
            }
            put32(0, attrs);
        }
        18 => {
            if !need(24) {
                return 0;
            }
            put64(0, st.st_dev as i64);
            put64(8, st.st_ino as i64);
        }
        _ => {
            crate::process::set_last_error(87);
            return 0;
        }
    }
    1
}

// --- Surveillance de dossiers : ReadDirectoryChangesW et FindFirstChangeNotification ---
//
// Moteur inotify dans `dirwatch.rs`. Un dossier ouvert par CreateFile garde
// son surveillant jusqu'à CloseHandle : les changements survenus entre deux
// appels sont rendus au suivant, comme sous Windows.

type SharedWatcher = Arc<Mutex<crate::dlls::dirwatch::Watcher>>;
static DIR_WATCHERS: OnceLock<Mutex<HashMap<usize, SharedWatcher>>> = OnceLock::new();
fn dir_watchers() -> &'static Mutex<HashMap<usize, SharedWatcher>> {
    DIR_WATCHERS.get_or_init(|| Mutex::new(HashMap::new()))
}
const ERROR_NOTIFY_ENUM_DIR: u32 = 1022;
const ERROR_OPERATION_ABORTED: u32 = 995;

/// Chemin Linux d'un handle de fichier (lien /proc/self/fd).
fn handle_path(h: usize) -> Option<std::path::PathBuf> {
    let fd = fd_of_handle(h)?;
    std::fs::read_link(format!("/proc/self/fd/{fd}")).ok()
}

fn watcher_for(h: usize, subtree: bool, filter: u32) -> Result<SharedWatcher, u32> {
    if let Some(found) = lock(dir_watchers()).get(&h).cloned() {
        lock(&found).set_filter(filter);
        return Ok(found);
    }
    let Some(path) = handle_path(h) else {
        return Err(6);
    };
    if !path.is_dir() {
        return Err(1); // ERROR_INVALID_FUNCTION : pas un dossier
    }
    let watcher = crate::dlls::dirwatch::Watcher::new(&path, subtree, filter).map_err(|e| {
        if e.raw_os_error() == Some(libc::ENOSPC) || e.raw_os_error() == Some(libc::EMFILE) {
            8 // plus de surveillances inotify disponibles
        } else {
            io_error_code(&e)
        }
    })?;
    crate::trace!("ReadDirectoryChangesW : surveillance de {path:?} (sous-arbre {subtree}, filtre {filter:#x})");
    let shared = Arc::new(Mutex::new(watcher));
    lock(dir_watchers()).insert(h, shared.clone());
    Ok(shared)
}

/// Oublie le surveillant d'un handle fermé (appelé par CloseHandle), et
/// met fin aux ReadDirectoryChangesW synchrones en cours sur ce handle.
pub(crate) fn forget_dir_watcher(h: usize) {
    cancel_sync_dir_waits(h);
    lock(dir_watchers()).remove(&h);
}

type SyncDirWaits = Mutex<Vec<(usize, Arc<std::sync::atomic::AtomicBool>)>>;

/// ReadDirectoryChangesW synchrones en cours : handle et drapeau
/// d'annulation. L'appel s'inscrit dès son entrée, avant de créer son
/// surveillant inotify, qui peut prendre longtemps sur un gros arbre : une
/// annulation ou une fermeture arrivée entre-temps n'est pas perdue (#565).
fn sync_dir_waits() -> &'static SyncDirWaits {
    static WAITS: OnceLock<SyncDirWaits> = OnceLock::new();
    WAITS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Annule les ReadDirectoryChangesW synchrones en cours sur `h` ; rend
/// leur nombre. CancelIoEx(h, NULL) les annule comme sous Windows : Lite XL
/// réveille ainsi le fil de sa surveillance de dossier (#565).
fn cancel_sync_dir_waits(h: usize) -> usize {
    let waits = lock(sync_dir_waits());
    let mut n = 0;
    for (handle, cancelled) in waits.iter() {
        if *handle == h {
            cancelled.store(true, Ordering::Release);
            n += 1;
        }
    }
    n
}

/// Inscription d'un ReadDirectoryChangesW synchrone, retirée à sa fin.
struct SyncDirWait(Arc<std::sync::atomic::AtomicBool>);
impl SyncDirWait {
    fn new(h: usize) -> Self {
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        lock(sync_dir_waits()).push((h, flag.clone()));
        SyncDirWait(flag)
    }
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
impl Drop for SyncDirWait {
    fn drop(&mut self) {
        lock(sync_dir_waits()).retain(|(_, f)| !Arc::ptr_eq(f, &self.0));
    }
}

// File d'APC par thread : routines d'achèvement (ReadDirectoryChangesW,
// ReadFileEx…) et QueueUserAPC, exécutées pendant une attente « alertable ».
#[derive(Clone)]
enum Apc {
    /// PAPCFUNC(param)
    User(usize, usize),
    /// LPOVERLAPPED_COMPLETION_ROUTINE(erreur, octets, overlapped)
    Completion(usize, u32, u32, usize),
    /// PTIMERAPCROUTINE(argument, heure basse, heure haute) d'un minuteur
    /// d'attente ; le drapeau dit qu'un appel attend déjà ce fil.
    Timer(usize, usize, u32, u32, Arc<std::sync::atomic::AtomicBool>),
}
static APC_QUEUES: OnceLock<(Mutex<HashMap<ThreadId, VecDeque<Apc>>>, Condvar)> = OnceLock::new();
fn apc_queues() -> &'static (Mutex<HashMap<ThreadId, VecDeque<Apc>>>, Condvar) {
    APC_QUEUES.get_or_init(|| (Mutex::new(HashMap::new()), Condvar::new()))
}
fn queue_apc(thread: ThreadId, apc: Apc) {
    let (queues, changed) = apc_queues();
    lock(queues).entry(thread).or_default().push_back(apc);
    changed.notify_all();
}
fn apc_pending() -> bool {
    let me = std::thread::current().id();
    lock(&apc_queues().0)
        .get(&me)
        .is_some_and(|q| !q.is_empty())
}
/// Exécute les APC du thread courant ; vrai si au moins une a tourné.
pub(crate) fn run_apcs() -> bool {
    let me = std::thread::current().id();
    let mut ran = false;
    loop {
        let next = lock(&apc_queues().0)
            .get_mut(&me)
            .and_then(VecDeque::pop_front);
        let Some(apc) = next else {
            return ran;
        };
        ran = true;
        unsafe {
            match apc {
                Apc::User(func, param) => {
                    let f: extern "win64" fn(usize) = std::mem::transmute(func);
                    f(param);
                }
                Apc::Completion(func, error, bytes, overlapped) => {
                    let f: extern "win64" fn(u32, u32, usize) = std::mem::transmute(func);
                    f(error, bytes, overlapped);
                }
                Apc::Timer(func, arg, low, high, pending) => {
                    pending.store(false, Ordering::Release);
                    let f: extern "win64" fn(usize, u32, u32) = std::mem::transmute(func);
                    f(arg, low, high);
                }
            }
        }
    }
}
/// Attente alertable : APC en attente → elles tournent et on rend
/// WAIT_IO_COMPLETION (0xC0) ; sinon `wait(tranche)` jusqu'au délai.
pub(crate) fn alertable_wait(ms: u32, mut wait: impl FnMut(u32) -> u32) -> u32 {
    const WAIT_IO_COMPLETION: u32 = 0xC0;
    const WAIT_TIMEOUT: u32 = 258;
    if run_apcs() {
        return WAIT_IO_COMPLETION;
    }
    let start = std::time::Instant::now();
    loop {
        let elapsed = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let left = if ms == u32::MAX {
            u32::MAX
        } else {
            ms.saturating_sub(elapsed)
        };
        let result = wait(left.min(15));
        if result != WAIT_TIMEOUT {
            return result;
        }
        if run_apcs() {
            return WAIT_IO_COMPLETION;
        }
        if left <= 15 {
            return WAIT_TIMEOUT;
        }
    }
}

/// `QueueUserAPC` : pour le thread courant (pseudo-handle GetCurrentThread).
pub unsafe extern "win64" fn queue_user_apc(func: usize, thread: usize, param: usize) -> u32 {
    if func == 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if thread == get_current_thread() {
        queue_apc(std::thread::current().id(), Apc::User(func, param));
        return 1;
    }
    // Autre thread : l'APC tourne à sa prochaine attente alertable.
    if let Some(SyncHandle::Thread(t)) = lookup_sync(thread) {
        if let Some(id) = t.rust_id.get() {
            if !lock(&t.state).finished {
                queue_apc(*id, Apc::User(func, param));
                return 1;
            }
        }
    }
    crate::process::set_last_error(6);
    0
}

/// Copie un lot de changements dans le tampon de l'appelant.
unsafe fn deliver_changes(
    watcher: &SharedWatcher,
    buf: *mut c_void,
    len: u32,
    extended: bool,
) -> (u32, u32) {
    match lock(watcher).take(len as usize, extended) {
        crate::dlls::dirwatch::Batch::Records(data) => {
            std::ptr::copy_nonoverlapping(data.as_ptr(), buf as *mut u8, data.len());
            (data.len() as u32, 0)
        }
        crate::dlls::dirwatch::Batch::Overflow => (0, ERROR_NOTIFY_ENUM_DIR),
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn read_directory_changes(
    h: usize,
    buf: *mut c_void,
    len: u32,
    subtree: i32,
    filter: u32,
    bytes: *mut u32,
    ov: usize,
    routine: usize,
    extended: bool,
) -> i32 {
    if buf.is_null() || filter == 0 || filter & !crate::dlls::dirwatch::FILTER_ALL != 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    let sync_wait = (ov == 0).then(|| SyncDirWait::new(h));
    let watcher = match watcher_for(h, subtree != 0, filter) {
        Ok(w) => w,
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    if ov == 0 {
        // Synchrone : attend le premier changement, jusqu'à CancelIoEx ou
        // CloseHandle sur ce handle.
        let sync_wait = sync_wait.expect("inscrit plus haut");
        loop {
            if sync_wait.cancelled() || !lock(dir_watchers()).contains_key(&h) {
                // Fermé pendant la création du surveillant : ne pas le
                // laisser inscrit sous un handle mort.
                if sync_wait.cancelled()
                    && !lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).contains_key(&h)
                {
                    lock(dir_watchers()).remove(&h);
                }
                crate::process::set_last_error(ERROR_OPERATION_ABORTED);
                return 0;
            }
            if lock(&watcher).wait(200) {
                break;
            }
        }
        let (n, error) = deliver_changes(&watcher, buf, len, extended);
        if !bytes.is_null() {
            *bytes = n;
        }
        crate::process::set_last_error(error);
        return 1;
    }
    if ov_misaligned(ov) {
        crate::process::set_last_error(87);
        return 0;
    }
    // Asynchrone : un fil attend, puis remplit le tampon et signale
    // l'événement, le port de complétion ou la routine d'achèvement.
    let operation = Arc::new(IoOperation {
        file_handle: h,
        issuing_thread: std::thread::current().id(),
        state: Mutex::new(IoResult {
            done: false,
            signalled: false,
            bytes: 0,
            error: 0,
        }),
        changed: Condvar::new(),
        cancelled: std::sync::atomic::AtomicBool::new(false),
    });
    {
        let mut ops = lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new())));
        if ops.get(&ov).is_some_and(|op| !lock(&op.state).done) {
            crate::process::set_last_error(997);
            return 0;
        }
        ops.insert(ov, operation.clone());
    }
    ov_set(ov, 0x103, 0); // STATUS_PENDING
                          // Les handles de Winlux se suivent : le bit bas n'est pas un drapeau ici.
    let event = ov_event(ov);
    if event != 0 {
        let _ = reset_event(event);
    }
    let completion = lock(IOCP_ASSOCIATIONS.get_or_init(|| Mutex::new(HashMap::new())))
        .get(&h)
        .cloned();
    let issuer = std::thread::current().id();
    let (buf, op) = (buf as usize, operation.clone());
    let spawned = std::thread::Builder::new()
        .name("winlux-dirwatch".into())
        .spawn(move || {
            let error = loop {
                if op.cancelled.load(Ordering::Acquire) || !lock(dir_watchers()).contains_key(&h) {
                    break ERROR_OPERATION_ABORTED;
                }
                if lock(&watcher).wait(100) {
                    break 0;
                }
            };
            let (count, error) = if error == 0 {
                // Débordement : succès avec 0 octet, l'appli relit le dossier.
                let (count, _) =
                    unsafe { deliver_changes(&watcher, buf as *mut c_void, len, extended) };
                (count, 0)
            } else {
                (0, error)
            };
            unsafe {
                let status = match error {
                    0 if count == 0 => 0x10C, // STATUS_NOTIFY_ENUM_DIR
                    0 => 0,
                    _ => 0xC000_0120, // STATUS_CANCELLED
                };
                ov_set(ov, status, count as usize);
            }
            op.note_result(count, error);
            if event != 0 {
                let _ = set_event(event);
            }
            op.mark_signalled();
            if let Some((port, key)) = completion {
                post_iocp(
                    &port,
                    CompletionPacket {
                        bytes: count,
                        key,
                        overlapped: ov,
                        error,
                    },
                );
            }
            if routine != 0 {
                queue_apc(issuer, Apc::Completion(routine, error, count, ov));
            }
        });
    if spawned.is_err() {
        lock(IO_OPERATIONS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&ov);
        crate::process::set_last_error(8);
        return 0;
    }
    if !bytes.is_null() {
        *bytes = 0;
    }
    crate::process::set_last_error(997);
    1
}

/// `ReadDirectoryChangesW` : synchrone, OVERLAPPED + événement, port de
/// complétion ou routine d'achèvement (APC du thread appelant).
pub unsafe extern "win64" fn read_directory_changes_w(
    h: usize,
    buf: *mut c_void,
    len: u32,
    subtree: i32,
    filter: u32,
    bytes: *mut u32,
    ov: usize,
    routine: usize,
) -> i32 {
    read_directory_changes(h, buf, len, subtree, filter, bytes, ov, routine, false)
}

/// `ReadDirectoryChangesExW` : classe 1 (FILE_NOTIFY_INFORMATION) ou
/// 2 (FILE_NOTIFY_EXTENDED_INFORMATION : dates, taille, attributs, id).
#[allow(clippy::too_many_arguments)]
pub unsafe extern "win64" fn read_directory_changes_ex_w(
    h: usize,
    buf: *mut c_void,
    len: u32,
    subtree: i32,
    filter: u32,
    bytes: *mut u32,
    ov: usize,
    routine: usize,
    class: u32,
) -> i32 {
    match class {
        1 => read_directory_changes(h, buf, len, subtree, filter, bytes, ov, routine, false),
        2 => read_directory_changes(h, buf, len, subtree, filter, bytes, ov, routine, true),
        _ => {
            crate::process::set_last_error(87);
            0
        }
    }
}

// FindFirstChangeNotification : un événement Windows qu'un fil signale à
// chaque changement ; FindNextChangeNotification le réarme.
static CHANGE_NOTIFICATIONS: OnceLock<Mutex<HashMap<usize, Arc<std::sync::atomic::AtomicBool>>>> =
    OnceLock::new();
fn change_notifications() -> &'static Mutex<HashMap<usize, Arc<std::sync::atomic::AtomicBool>>> {
    CHANGE_NOTIFICATIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Code Windows d'un échec de FindFirstChangeNotification : dossier refusé
/// à l'application (ERROR_ACCESS_DENIED), absent (ERROR_PATH_NOT_FOUND),
/// ou fichier qui n'est pas un dossier (ERROR_DIRECTORY). 7-Zip affiche ce
/// code quand il ne peut pas ouvrir un dossier (#483).
fn change_notification_error(linux: &std::path::Path, e: &std::io::Error) -> u32 {
    if crate::permissions::is_denied_path(linux) {
        5
    } else if e.raw_os_error() == Some(libc::ENOTDIR) {
        if linux.exists() {
            267
        } else {
            3
        }
    } else {
        io_error_code(e)
    }
}

fn find_first_change_notification(path: &str, subtree: bool, filter: u32) -> usize {
    if filter == 0 || filter & !crate::dlls::dirwatch::FILTER_ALL != 0 {
        crate::process::set_last_error(87);
        return usize::MAX;
    }
    let linux = crate::paths::to_linux(path);
    let mut watcher = match crate::dlls::dirwatch::Watcher::new(&linux, subtree, filter) {
        Ok(w) => w,
        Err(e) => {
            crate::process::set_last_error(change_notification_error(&linux, &e));
            return usize::MAX;
        }
    };
    let event = add_sync(
        SyncHandle::Event(Arc::new(EventObject::new(true, false))),
        None,
    );
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    lock(change_notifications()).insert(event, stop.clone());
    let spawned = std::thread::Builder::new()
        .name("winlux-change-notify".into())
        .spawn(move || {
            while !stop.load(Ordering::Acquire) {
                if watcher.wait(150) {
                    watcher.clear();
                    let _ = set_event(event);
                }
            }
        });
    if spawned.is_err() {
        lock(change_notifications()).remove(&event);
        remove_sync(event);
        crate::process::set_last_error(8);
        return usize::MAX;
    }
    event
}

pub unsafe extern "win64" fn find_first_change_notification_w(
    path: *const u16,
    subtree: i32,
    filter: u32,
) -> usize {
    if path.is_null() {
        crate::process::set_last_error(87);
        return usize::MAX;
    }
    find_first_change_notification(&crate::dlls::wstr(path), subtree != 0, filter)
}

pub unsafe extern "win64" fn find_first_change_notification_a(
    path: *const u8,
    subtree: i32,
    filter: u32,
) -> usize {
    if path.is_null() {
        crate::process::set_last_error(87);
        return usize::MAX;
    }
    find_first_change_notification(&crate::dlls::cstr(path), subtree != 0, filter)
}

pub extern "win64" fn find_next_change_notification(h: usize) -> i32 {
    if !lock(change_notifications()).contains_key(&h) {
        crate::process::set_last_error(6);
        return 0;
    }
    reset_event(h)
}

pub extern "win64" fn find_close_change_notification(h: usize) -> i32 {
    let Some(stop) = lock(change_notifications()).remove(&h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    stop.store(true, Ordering::Release);
    remove_sync(h);
    1
}

// --- CreateNamedPipeA / ConnectNamedPipe (stubs) ---
pub unsafe extern "win64" fn create_named_pipe_a(
    name: *const u8,
    open_mode: u32,
    pipe_mode: u32,
    max: u32,
    _out_size: u32,
    _in_size: u32,
    timeout: u32,
    _sa: usize,
) -> usize {
    if name.is_null() {
        crate::process::set_last_error(123);
        return usize::MAX;
    }
    let h = crate::dlls::named_pipes::create(
        &crate::dlls::cstr(name),
        open_mode,
        pipe_mode,
        max,
        timeout,
    );
    if h != usize::MAX && pipe_mode & PIPE_NOWAIT != 0 {
        set_pipe_nowait(h, true);
    }
    crate::dlls::inherit::from_security_attributes(h, _sa);
    h
}
pub extern "win64" fn connect_named_pipe(h: usize, ov: usize) -> i32 {
    crate::dlls::named_pipes::connect(h, ov)
}
pub extern "win64" fn disconnect_named_pipe(h: usize) -> i32 {
    crate::dlls::named_pipes::disconnect(h)
}

// --- CreateFileMappingA/W, MapViewOfFile, UnmapViewOfFile (stubs) ---
pub unsafe extern "win64" fn create_file_mapping_a(
    _file: usize,
    _sa: usize,
    _protect: u32,
    _high: u32,
    _low: u32,
    _name: *const u8,
) -> usize {
    next_handle()
}
pub unsafe extern "win64" fn create_file_mapping_w(
    _file: usize,
    _sa: usize,
    _protect: u32,
    _high: u32,
    _low: u32,
    _name: *const u16,
) -> usize {
    next_handle()
}

static MAPPINGS: OnceLock<Mutex<HashMap<usize, Vec<u8>>>> = OnceLock::new();

pub unsafe extern "win64" fn map_view_of_file(
    _mapping: usize,
    _access: u32,
    _high: u32,
    _low: u32,
    bytes: usize,
) -> *mut c_void {
    let size = if bytes == 0 { 4096 } else { bytes };
    let mem = vec![0u8; size];
    let ptr = mem.as_ptr() as *mut c_void;
    lock(MAPPINGS.get_or_init(|| Mutex::new(HashMap::new()))).insert(ptr as usize, mem);
    ptr
}
pub unsafe extern "win64" fn unmap_view_of_file(base: *const c_void) -> i32 {
    lock(MAPPINGS.get_or_init(|| Mutex::new(HashMap::new()))).remove(&(base as usize));
    1
}

// --- GetUserNameA/W ---
pub unsafe extern "win64" fn get_user_name_a(buf: *mut u8, size: *mut u32) -> i32 {
    if buf.is_null() || size.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let name = std::env::var("USER").unwrap_or_else(|_| "user".into());
    let n = name.len();
    if (*size as usize) <= n {
        *size = (n + 1) as u32;
        crate::process::set_last_error(122);
        return 0;
    }
    std::ptr::copy_nonoverlapping(name.as_bytes().as_ptr(), buf, n);
    *buf.add(n) = 0;
    *size = (n + 1) as u32;
    1
}

// --- GetPrivateProfileStringA/W, WritePrivateProfileStringA ---
pub unsafe extern "win64" fn get_private_profile_string_a(
    _section: *const u8,
    _key: *const u8,
    default: *const u8,
    buf: *mut u8,
    size: u32,
    _file: *const u8,
) -> u32 {
    // Stub: always return the default
    if buf.is_null() || size == 0 {
        return 0;
    }
    if default.is_null() {
        *buf = 0;
        return 0;
    }
    crate::dlls::put_a(&crate::dlls::cstr(default), buf, size)
}
pub unsafe extern "win64" fn write_private_profile_string_a(
    _section: *const u8,
    _key: *const u8,
    _value: *const u8,
    _file: *const u8,
) -> i32 {
    1
}

// --- GetLongPathNameA/W, GetShortPathNameA/W ---
pub unsafe extern "win64" fn get_long_path_name_a(short: *const u8, buf: *mut u8, cap: u32) -> u32 {
    if short.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let s = crate::dlls::cstr(short);
    if get_file_attributes_str(&s) == u32::MAX {
        return 0; // #2117 : chemin absent, code posé (2 ou 3)
    }
    crate::dlls::put_a(&s, buf, cap)
}
pub unsafe extern "win64" fn get_long_path_name_w(
    short: *const u16,
    buf: *mut u16,
    cap: u32,
) -> u32 {
    if short.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let s = crate::dlls::wstr(short);
    if get_file_attributes_str(&s) == u32::MAX {
        return 0; // #2117 : chemin absent, code posé (2 ou 3)
    }
    crate::dlls::put_w(&s, buf, cap)
}
pub unsafe extern "win64" fn get_short_path_name_a(long: *const u8, buf: *mut u8, cap: u32) -> u32 {
    get_long_path_name_a(long, buf, cap)
}
pub unsafe extern "win64" fn get_short_path_name_w(
    long: *const u16,
    buf: *mut u16,
    cap: u32,
) -> u32 {
    get_long_path_name_w(long, buf, cap)
}

// --- CompareStringA/W, CompareStringOrdinal ---
pub unsafe extern "win64" fn compare_string_a(
    _locale: u32,
    flags: u32,
    s1: *const u8,
    n1: i32,
    s2: *const u8,
    n2: i32,
) -> i32 {
    // Comme CompareStringW et CompareStringEx : une chaîne absente est un
    // paramètre invalide, pas une tranche construite sur un pointeur nul.
    if s1.is_null() || s2.is_null() {
        set_last_error(87);
        return 0;
    }
    let a = if n1 < 0 {
        crate::dlls::cstr(s1)
    } else {
        crate::dlls::decode_ansi(std::slice::from_raw_parts(s1, n1 as usize))
    };
    let b = if n2 < 0 {
        crate::dlls::cstr(s2)
    } else {
        crate::dlls::decode_ansi(std::slice::from_raw_parts(s2, n2 as usize))
    };
    let (a, b): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
    compare_result(&a, &b, flags)
}

/// CompareStringA/W appliquent `dwCmpFlags` comme CompareStringEx (#2255) :
/// sans NORM_IGNORECASE, deux chaînes qui ne diffèrent que par la casse ne
/// sont pas égales.
fn compare_result(a: &[u16], b: &[u16], flags: u32) -> i32 {
    match super::nls::compare(a, b, flags) {
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Equal => 2,
        std::cmp::Ordering::Greater => 3,
    }
}

pub unsafe extern "win64" fn compare_string_w(
    _locale: u32,
    flags: u32,
    s1: *const u16,
    n1: i32,
    s2: *const u16,
    n2: i32,
) -> i32 {
    if s1.is_null() || s2.is_null() {
        set_last_error(87);
        return 0;
    }
    let len = |p: *const u16, n: i32| {
        if n < 0 {
            crate::printf::wide_len(p)
        } else {
            n as usize
        }
    };
    let a = std::slice::from_raw_parts(s1, len(s1, n1));
    let b = std::slice::from_raw_parts(s2, len(s2, n2));
    compare_result(a, b, flags)
}
pub unsafe extern "win64" fn compare_string_ordinal(
    s1: *const u16,
    n1: i32,
    s2: *const u16,
    n2: i32,
    ignore_case: i32,
) -> i32 {
    if s1.is_null() || s2.is_null() {
        set_last_error(87);
        return 0;
    }
    let a = if n1 < 0 {
        crate::dlls::wstr(s1)
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(s1, n1 as usize))
    };
    let b = if n2 < 0 {
        crate::dlls::wstr(s2)
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(s2, n2 as usize))
    };
    let (aa, bb) = if ignore_case != 0 {
        (a.to_lowercase(), b.to_lowercase())
    } else {
        (a, b)
    };
    match aa.cmp(&bb) {
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Equal => 2,
        std::cmp::Ordering::Greater => 3,
    }
}

// --- GetStringTypeA/W ---
pub unsafe extern "win64" fn get_string_type_w(
    _info_type: u32,
    src: *const u16,
    count: i32,
    char_type: *mut u16,
) -> i32 {
    if src.is_null() || char_type.is_null() {
        crate::process::set_last_error(87);
        return 0;
    }
    let n = if count < 0 {
        crate::printf::wide_len(src)
    } else {
        count as usize
    };
    for i in 0..n {
        let ch = char::from_u32(*src.add(i) as u32).unwrap_or('\0');
        let mut t: u16 = 0;
        if ch.is_uppercase() {
            t |= 0x01;
        } // C1_UPPER
        if ch.is_lowercase() {
            t |= 0x02;
        } // C1_LOWER
        if ch.is_ascii_digit() {
            t |= 0x04;
        } // C1_DIGIT
        if ch.is_whitespace() {
            t |= 0x08;
        } // C1_SPACE
        if ch.is_ascii_punctuation() {
            t |= 0x10;
        } // C1_PUNCT
        if ch.is_control() {
            t |= 0x20;
        } // C1_CNTRL
        if ch.is_ascii_hexdigit() {
            t |= 0x80;
        } // C1_XDIGIT
        if ch.is_alphabetic() {
            t |= 0x100;
        } // C1_ALPHA
        *char_type.add(i) = t;
    }
    1
}

// --- LCMapStringA/W (basic) ---
/// LCMapStringW (#3257), selon Learn (LCMapStringEx) : `src_count` ne
/// vaut jamais 0 (négatif : chaîne terminée, zéro compris dans le
/// résultat) ; `dst_count` 0 demande la taille ; un tampon trop petit
/// rend 0 et ERROR_INSUFFICIENT_BUFFER sans rien tronquer ; une clé de
/// tri (LCMAP_SORTKEY) est un tableau d'octets compté en octets.
pub unsafe extern "win64" fn lc_map_string_w(
    _locale: u32,
    flags: u32,
    src: *const u16,
    src_count: i32,
    dst: *mut u16,
    dst_count: i32,
) -> i32 {
    if src.is_null() || src_count == 0 || dst_count < 0 || (dst.is_null() && dst_count != 0) {
        crate::process::set_last_error(87);
        return 0;
    }
    let n = if src_count < 0 {
        crate::printf::wide_len(src) + 1
    } else {
        src_count as usize
    };
    let source = std::slice::from_raw_parts(src, n);
    let r = lc_map_into(flags, source, dst, dst_count);
    if lcmap_diag() {
        let hex = |u: &[u16]| {
            u.iter()
                .take(8)
                .map(|u| format!("{u:04x}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let out = if r > 0 && flags & super::nls::LCMAP_SORTKEY == 0 && !dst.is_null() {
            hex(std::slice::from_raw_parts(dst, r as usize))
        } else {
            String::new()
        };
        crate::thunks::api_note(&format!(
            "winlux[lcmap] {} drapeaux {flags:#x} source [{}] ({n}) taille {dst_count} = {r} [{out}] erreur {}",
            libc::syscall(libc::SYS_gettid),
            hex(source),
            crate::process::last_error()
        ));
    }
    r
}

/// Diagnostic `WINLUX_DIAG_LCMAP=1` (#3219), sous `WINLUX_APITRACE` : une
/// ligne `winlux[lcmap]` par appel de LCMapStringW/Ex dans le journal
/// d'API, avec les 8 premiers caractères source et rendus en hexadécimal
/// et la taille du tampon, que la trace des retours ne montre pas.
fn lcmap_diag() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("WINLUX_DIAG_LCMAP").is_ok_and(|v| !v.is_empty() && v != "0"))
}

unsafe fn lc_map_into(flags: u32, source: &[u16], dst: *mut u16, dst_count: i32) -> i32 {
    let (bytes, units) = match super::nls::lc_map(flags, source) {
        Ok(super::nls::LcMapped::Key(k)) => (k, None),
        Ok(super::nls::LcMapped::Text(t)) => (Vec::new(), Some(t)),
        Err(e) => {
            crate::process::set_last_error(e);
            return 0;
        }
    };
    let len = units.as_ref().map_or(bytes.len(), |t| t.len());
    if dst_count == 0 {
        return len as i32;
    }
    if len > dst_count as usize {
        crate::process::set_last_error(122);
        return 0;
    }
    // Copie tolérant le chevauchement : Learn admet src == dst pour la casse.
    match units {
        Some(t) => std::ptr::copy(t.as_ptr(), dst, len),
        None => std::ptr::copy(bytes.as_ptr(), dst as *mut u8, len),
    }
    len as i32
}

// ---------- API supplémentaires pour Electron / Chromium ----------

pub unsafe extern "win64" fn get_product_info(
    _major: u32,
    _minor: u32,
    _sp_major: u32,
    _sp_minor: u32,
    product_type: *mut u32,
) -> i32 {
    if !product_type.is_null() {
        *product_type = 0x30;
    } // PRODUCT_PROFESSIONAL
    1
}

pub unsafe extern "win64" fn get_system_time(st: *mut u16) {
    if st.is_null() {
        return;
    }
    let now = chrono_utc_fields();
    let fields: [u16; 8] = [now.0, now.1, now.2, now.3, now.4, now.5, now.6, now.7];
    std::ptr::copy_nonoverlapping(fields.as_ptr(), st, 8);
}

fn chrono_utc_fields() -> (u16, u16, u16, u16, u16, u16, u16, u16) {
    let mut tv = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    unsafe {
        libc::gettimeofday(&mut tv, std::ptr::null_mut());
    }
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::gmtime_r(&tv.tv_sec, &mut tm);
    }
    (
        (tm.tm_year + 1900) as u16,
        (tm.tm_mon + 1) as u16,
        tm.tm_wday as u16,
        tm.tm_mday as u16,
        tm.tm_hour as u16,
        tm.tm_min as u16,
        tm.tm_sec as u16,
        (tv.tv_usec / 1000) as u16,
    )
}

pub unsafe extern "win64" fn get_process_times(
    _proc: usize,
    creation: *mut u64,
    exit: *mut u64,
    kernel: *mut u64,
    user: *mut u64,
) -> i32 {
    process_or_thread_times(libc::RUSAGE_SELF, creation, exit, kernel, user)
}

/// Temps processeur réels (getrusage) en unités de 100 ns. GetProcessTimes
/// rendait le temps écoulé depuis le premier GetTickCount comme temps
/// « utilisateur » : faux dès que GetTickCount compte depuis le démarrage.
unsafe fn process_or_thread_times(
    who: i32,
    creation: *mut u64,
    exit: *mut u64,
    kernel: *mut u64,
    user: *mut u64,
) -> i32 {
    let mut usage: libc::rusage = core::mem::zeroed();
    if libc::getrusage(who, &mut usage) != 0 {
        usage = core::mem::zeroed();
    }
    let ticks = |t: libc::timeval| t.tv_sec as u64 * 10_000_000 + t.tv_usec as u64 * 10;
    if !creation.is_null() {
        *creation = 132_000_000_000_000_000;
    }
    if !exit.is_null() {
        *exit = 0;
    }
    if !kernel.is_null() {
        *kernel = ticks(usage.ru_stime);
    }
    if !user.is_null() {
        *user = ticks(usage.ru_utime);
    }
    1
}

pub unsafe extern "win64" fn get_thread_times(
    _thread: usize,
    creation: *mut u64,
    exit: *mut u64,
    kernel: *mut u64,
    user: *mut u64,
) -> i32 {
    process_or_thread_times(libc::RUSAGE_THREAD, creation, exit, kernel, user)
}

pub unsafe extern "win64" fn set_handle_information(h: usize, mask: u32, flags: u32) -> i32 {
    crate::dlls::inherit::set_information(h, mask, flags);
    1
}
pub unsafe extern "win64" fn get_handle_information(h: usize, flags: *mut u32) -> i32 {
    if !flags.is_null() {
        *flags = crate::dlls::inherit::information(h);
    }
    1
}
/// Processus désigné par un handle, vu de DuplicateHandle : nous-mêmes, ou
/// un autre processus (PID Linux, et s'il est encore suspendu).
enum DupSide {
    Me,
    Other(i32, bool),
    Invalid,
}
fn dup_side(process: usize) -> DupSide {
    // 0 : toléré comme le processus courant (anciens appelants internes).
    if process == 0 || is_current_process_handle(process) {
        return DupSide::Me;
    }
    match lookup_sync(process) {
        Some(SyncHandle::Process(p)) => {
            let s = lock(&p.state);
            match s.child.as_ref().map(|c| c.id() as i32).or(s.foreign) {
                Some(pid) => DupSide::Other(pid, s.suspended),
                None => DupSide::Invalid,
            }
        }
        _ => DupSide::Invalid,
    }
}

/// DuplicateHandle : copie d'un handle d'un processus dans un autre (#236).
/// Entre deux processus distincts, la copie passe par leur guichet
/// (`handle_broker`) ; Chromium et Electron s'en servent pour donner
/// mémoire partagée, événements et fichiers à leurs enfants.
pub unsafe extern "win64" fn duplicate_handle(
    src_process: usize,
    src_handle: usize,
    dst_process: usize,
    dst_handle: *mut usize,
    access: u32,
    inherit: i32,
    options: u32,
) -> i32 {
    let src = dup_side(src_process);
    // Sans destination, seul DUPLICATE_CLOSE_SOURCE a un sens : fermer le
    // handle chez la source.
    let dst = if dst_process == 0 && options & 1 != 0 {
        None
    } else {
        Some(dup_side(dst_process))
    };
    let fail = |code: u32| {
        if !dst_handle.is_null() {
            *dst_handle = 0;
        }
        crate::process::set_last_error(code);
        0
    };
    let done = |h: usize| {
        if !dst_handle.is_null() {
            *dst_handle = h;
        }
        1
    };
    use crate::dlls::handle_broker as broker;
    match (src, dst) {
        (DupSide::Invalid, _) | (_, Some(DupSide::Invalid)) => fail(6),
        (DupSide::Me, Some(DupSide::Me)) => {
            duplicate_local(src_handle, dst_handle, access, inherit, options)
        }
        (DupSide::Me, None) => {
            close_handle(src_handle);
            1
        }
        (DupSide::Other(pid, _), None) => match broker::close_remote(pid, src_handle) {
            Ok(()) => 1,
            Err(code) => fail(code),
        },
        (DupSide::Me, Some(DupSide::Other(pid, suspended))) => {
            // Copie locale aux droits demandés, envoyée puis fermée.
            let mut copy = 0usize;
            if duplicate_local(src_handle, &mut copy, access, 0, options & !1) == 0 {
                let code = crate::process::last_error();
                if options & 1 != 0 {
                    close_handle(src_handle);
                }
                return fail(code);
            }
            let sent = broker::put(pid, copy, inherit != 0, suspended);
            if copy != src_handle {
                close_handle(copy);
            }
            if options & 1 != 0 {
                close_handle(src_handle);
            }
            crate::trace!("DuplicateHandle({src_handle:#x}) vers le processus {pid} : {sent:?}");
            note_dup(src_handle, &format!("to process {pid}"), options, &sent);
            match sent {
                Ok(h) => done(h),
                Err(code) => fail(code),
            }
        }
        (DupSide::Other(pid, _), Some(DupSide::Me)) => {
            let got = broker::get(pid, src_handle, access, options, inherit != 0);
            crate::trace!("DuplicateHandle({src_handle:#x}) depuis le processus {pid} : {got:?}");
            note_dup(src_handle, &format!("from process {pid}"), options, &got);
            match got {
                Ok(h) => done(h),
                Err(code) => fail(code),
            }
        }
        (DupSide::Other(from, _), Some(DupSide::Other(to, suspended))) => {
            let r = if from == to {
                // Copie à l'intérieur d'un même autre processus.
                broker::forward(from, src_handle, to, access, options, inherit != 0, false)
            } else {
                broker::forward(
                    from,
                    src_handle,
                    to,
                    access,
                    options,
                    inherit != 0,
                    suspended,
                )
            };
            note_dup(
                src_handle,
                &format!("from process {from} to process {to}"),
                options,
                &r,
            );
            match r {
                Ok(h) => done(h),
                Err(code) => fail(code),
            }
        }
    }
}

/// Note de trace d'API d'un DuplicateHandle entre deux processus (#653) :
/// handle d'origine (et nom du tube s'il est suivi), sens, options, et
/// numéro obtenu ou code d'erreur.
fn note_dup(src: usize, way: &str, options: u32, result: &Result<usize, u32>) {
    let label = crate::dlls::named_pipes::watched_label(src)
        .map(|l| format!(" ({l})"))
        .unwrap_or_default();
    let result = match result {
        Ok(h) => format!("{h:#x}"),
        Err(code) => format!("error {code}"),
    };
    crate::thunks::api_topic(
        crate::dlls::handle_broker::TRACE_TOPIC,
        format_args!("DuplicateHandle({src:#x}{label}) {way}, options {options:#x} = {result}"),
    );
}

/// DuplicateHandle à l'intérieur du processus courant.
unsafe fn duplicate_local(
    src_handle: usize,
    dst_handle: *mut usize,
    access: u32,
    inherit: i32,
    options: u32,
) -> i32 {
    // Mapping (mémoire partagée de Chromium) : même mémoire, nouveau handle,
    // avec des droits jamais plus larges que ceux de l'original.
    if let Some(r) = crate::dlls::mmap::duplicate_mapping(src_handle, access, options) {
        return match r {
            Ok(h) => {
                if options & 1 != 0 {
                    close_handle(src_handle);
                }
                crate::dlls::inherit::set(h, inherit != 0);
                if !dst_handle.is_null() {
                    *dst_handle = h;
                }
                1
            }
            Err(code) => {
                if !dst_handle.is_null() {
                    *dst_handle = 0;
                }
                // DUPLICATE_CLOSE_SOURCE ferme l'original même en cas d'échec.
                if options & 1 != 0 {
                    close_handle(src_handle);
                }
                crate::process::set_last_error(code);
                0
            }
        };
    }
    // Un fichier ou un tube reçoit un vrai double (son propre fd) : fermer
    // l'original ne ferme pas la copie, comme sous Windows.
    let std_fd = match canon_std(src_handle) as isize {
        -10 => Some(0),
        -11 => Some(1),
        -12 => Some(2),
        _ => None,
    };
    // Pseudo-handles (processus et thread courants) : Windows rend un vrai
    // handle vers le même objet ; ici il reste utilisable tel quel.
    let pseudo = src_handle == get_current_process() || src_handle == get_current_thread();
    let copy = if src_handle == get_current_process() {
        // Vrai handle vers soi-même, désigné par le PID : Chromium refuse le
        // pseudo-handle (-1, égal à INVALID_HANDLE_VALUE) dans un ScopedHandle,
        // et crashpad passe la copie héritable à son gestionnaire.
        let h = next_handle();
        insert_sync_at(h, foreign_process(std::process::id() as i32));
        Some(h)
    } else if src_handle == get_current_thread() {
        // Vrai handle vers le thread courant : coreclr le garde pour
        // suspendre ce thread depuis le ramasse-miettes ; le pseudo-handle
        // y désignerait le thread du ramasse-miettes lui-même.
        Some(add_sync(SyncHandle::Thread(current_thread_object()), None))
    } else if pseudo {
        Some(src_handle)
    } else if let Some(fd) = std_fd.filter(|&fd| libc::isatty(fd) == 1) {
        // La console (terminal) reste la console : la copie est le handle
        // standard réel, que les fonctions Console reconnaissent.
        Some([STD_INPUT_REAL, STD_OUTPUT_REAL, STD_ERROR_REAL][fd as usize])
    } else if let Some(fd) = std_fd {
        let new_fd = libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3);
        (new_fd >= 0).then(|| insert_file(std::os::unix::io::FromRawFd::from_raw_fd(new_fd)))
    } else if let Some(h) = duplicate_handle_impl(src_handle) {
        Some(h)
    } else if src_handle == crate::dlls::security::TOKEN_HANDLE {
        // Jeton unique du compte (voir security.rs) : la copie est lui-même.
        Some(src_handle)
    } else if let Some(h) = crate::dlls::electron_win32::duplicate_user_object(src_handle) {
        // Station de fenêtres ou bureau (#2443).
        Some(h)
    } else if let Some(h) = crate::dlls::object_directory::duplicate(src_handle) {
        // Répertoire d'objets ouvert par NtOpenDirectoryObject (#3004).
        Some(h)
    } else {
        // Objet de synchronisation (événement, mutex, sémaphore, thread,
        // processus, port de complétion) : nouveau numéro de handle vers le
        // même objet partagé par comptage de références (Arc). Fermer la
        // copie ne ferme pas l'original ; un objet nommé compte un
        // utilisateur de plus.
        lookup_sync(src_handle).map(add_sync_reference)
    };
    let Some(result) = copy else {
        if !dst_handle.is_null() {
            *dst_handle = 0;
        }
        crate::dlls::handle_origin::refused(src_handle, "DuplicateHandle");
        crate::process::set_last_error(6);
        return 0;
    };
    if options & 1 != 0 && std_fd.is_none() && !pseudo {
        close_handle(src_handle);
    }
    if result != src_handle || !pseudo {
        crate::dlls::inherit::set(result, inherit != 0);
    }
    if !dst_handle.is_null() {
        *dst_handle = result;
    }
    1
}

/// Nouveau handle vers un objet de synchronisation existant (DuplicateHandle).
fn add_sync_reference(obj: SyncHandle) -> usize {
    {
        let mut names = lock(SYNC_NAMES.get_or_init(|| Mutex::new(HashMap::new())));
        for (named, count) in names.values_mut() {
            if same_sync(&obj, named) {
                *count += 1;
                break;
            }
        }
    }
    let h = next_handle();
    lock(SYNCS.get_or_init(|| Mutex::new(HashMap::new()))).insert(h, obj);
    h
}

/// Nom large d'objet de synchronisation converti pour les variantes A
/// (None pour un objet anonyme).
unsafe fn sync_name_w(name: *const u16) -> Option<std::ffi::CString> {
    if name.is_null() {
        None
    } else {
        std::ffi::CString::new(crate::dlls::wstr(name)).ok()
    }
}
pub unsafe extern "win64" fn create_event_w(
    _sa: usize,
    manual: i32,
    initial: i32,
    name: *const u16,
) -> usize {
    let n = sync_name_w(name);
    create_event_a(
        _sa,
        manual,
        initial,
        n.as_ref().map_or(std::ptr::null(), |c| c.as_ptr().cast()),
    )
}
pub unsafe extern "win64" fn create_mutex_w(_sa: usize, owner: i32, name: *const u16) -> usize {
    let n = sync_name_w(name);
    create_mutex_a(
        _sa,
        owner,
        n.as_ref().map_or(std::ptr::null(), |c| c.as_ptr().cast()),
    )
}

pub extern "win64" fn get_process_id(process: usize) -> u32 {
    match process_id_of(process) {
        Some(pid) => pid as u32,
        None => {
            crate::process::set_last_error(6);
            0
        }
    }
}

pub unsafe extern "win64" fn get_module_handle_ex_w(
    flags: u32,
    module: *const u16,
    handle: *mut usize,
) -> i32 {
    if handle.is_null() {
        return 0;
    }
    if flags & 4 != 0 {
        // GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS : `module` est une adresse,
        // jamais un nom. Sans module à cette adresse : ERROR_MOD_NOT_FOUND.
        let address = module as usize;
        if let Some(m) = crate::loader::find_module_by_addr(address) {
            module_handle_ex_ref(flags, m.base);
            *handle = m.base;
            return 1;
        }
        *handle = 0;
        crate::process::set_last_error(126);
        return 0;
    }
    let name = if module.is_null() {
        String::new()
    } else {
        crate::dlls::wstr(module)
    };
    if name.is_empty() {
        if let Some(m) = crate::loader::main_module() {
            *handle = m.base;
            return 1;
        }
    }
    if let Some(h) = crate::dlls::module_handle(&name).filter(|_| !real_file_not_loaded(&name)) {
        module_handle_ex_ref(flags, h);
        *handle = h;
        return 1;
    }
    *handle = 0;
    crate::process::set_last_error(126);
    0
}

/// Référence prise par GetModuleHandleEx sur une DLL réelle : une de plus
/// (à rendre par FreeLibrary), aucune avec UNCHANGED_REFCOUNT (2), ou
/// l'épinglage définitif avec PIN (1).
fn module_handle_ex_ref(flags: u32, base: usize) {
    if flags & 1 != 0 {
        crate::loader::pin(base);
    } else if flags & 2 == 0 {
        crate::loader::increment_ref(base);
    }
}

/// Variantes « Ex » (Vista) : drapeaux au lieu de booléens, droits d'accès ignorés.
pub unsafe extern "win64" fn create_event_ex_w(
    sa: usize,
    name: *const u16,
    flags: u32,
    _access: u32,
) -> usize {
    create_event_w(
        sa,
        i32::from(flags & 1 != 0),
        i32::from(flags & 2 != 0),
        name,
    )
}
pub unsafe extern "win64" fn create_mutex_ex_w(
    sa: usize,
    name: *const u16,
    flags: u32,
    _access: u32,
) -> usize {
    create_mutex_w(sa, i32::from(flags & 1 != 0), name)
}
pub unsafe extern "win64" fn create_semaphore_ex_w(
    sa: usize,
    initial: i32,
    maximum: i32,
    name: *const u16,
    _flags: u32,
    _access: u32,
) -> usize {
    create_semaphore_w(sa, initial, maximum, name)
}
/// AreFileApisANSI : les API de fichiers « A » utilisent la page ANSI.
pub extern "win64" fn are_file_apis_ansi() -> i32 {
    1
}
pub unsafe extern "win64" fn create_semaphore_w(
    _sa: usize,
    initial: i32,
    maximum: i32,
    _name: *const u16,
) -> usize {
    if initial < 0 || maximum <= 0 || initial > maximum {
        crate::process::set_last_error(87);
        return 0;
    }
    let obj = SyncHandle::Semaphore(Arc::new(SemaphoreObject::new(initial, maximum)));
    let name = (!_name.is_null())
        .then(|| crate::dlls::wstr(_name))
        .filter(|n| !n.is_empty());
    create_sync(obj, name)
}
pub unsafe extern "win64" fn create_semaphore_a(
    sa: usize,
    initial: i32,
    maximum: i32,
    name: *const u8,
) -> usize {
    let wide: Option<Vec<u16>> =
        named_event(name).map(|n| n.encode_utf16().chain(Some(0)).collect());
    create_semaphore_w(
        sa,
        initial,
        maximum,
        wide.as_ref().map_or(std::ptr::null(), |w| w.as_ptr()),
    )
}
/// ReleaseSemaphore : ajoute `count` au compteur sans dépasser le maximum
/// (ERROR_TOO_MANY_POSTS sinon), renvoie l'ancienne valeur dans `prev`.
pub unsafe extern "win64" fn release_semaphore(h: usize, count: i32, prev: *mut i32) -> i32 {
    if let Some(n) = traced_name(h) {
        crate::trace!("ReleaseSemaphore({n}, 0x{h:x}, {count})");
    }
    let Some(SyncHandle::Semaphore(sem)) = lookup_sync(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    if count <= 0 {
        crate::process::set_last_error(87);
        return 0;
    }
    if let Some(w) = sem.shared.get() {
        let c = w.slot(0);
        let max = w.slot(1).load(Ordering::Acquire);
        let mut v = c.load(Ordering::Acquire);
        loop {
            if v.checked_add(count as u32).is_none_or(|n| n > max) {
                crate::process::set_last_error(298);
                return 0;
            }
            match c.compare_exchange(v, v + count as u32, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(now) => v = now,
            }
        }
        if !prev.is_null() {
            *prev = v as i32;
        }
        w.wake();
        wake_multi_waiters(&*sem);
        return 1;
    }
    let gate = sync_gate();
    let mut state = lock(&sem.count);
    if sem.shared.get().is_some() {
        drop(state);
        drop(gate);
        return release_semaphore(h, count, prev);
    }
    if state.0.checked_add(count).is_none_or(|n| n > state.1) {
        crate::process::set_last_error(298);
        return 0;
    }
    if !prev.is_null() {
        *prev = state.0;
    }
    state.0 += count;
    drop(state);
    for _ in 0..count {
        sem.changed.notify_one();
    }
    wake_multi_waiters(&*sem);
    1
}

pub unsafe extern "win64" fn sleep_ex(ms: u32, alertable: i32) -> u32 {
    if alertable == 0 {
        sleep(ms);
        return 0;
    }
    // Réveillé par une APC (routine d'achèvement, QueueUserAPC).
    match alertable_wait(ms, |slice| {
        let (queues, changed) = apc_queues();
        let me = std::thread::current().id();
        let guard = lock(queues);
        if guard.get(&me).is_some_and(|q| !q.is_empty()) {
            return 0;
        }
        let _ = changed.wait_timeout(guard, std::time::Duration::from_millis(slice as u64));
        if apc_pending() {
            0
        } else {
            258
        }
    }) {
        0xC0 => 0xC0,
        0 if run_apcs() => 0xC0,
        _ => 0,
    }
}

pub unsafe extern "win64" fn wait_for_single_object_ex(h: usize, ms: u32, alertable: i32) -> u32 {
    if alertable == 0 {
        return wait_for_single_object(h, ms);
    }
    alertable_wait(ms, |slice| wait_for_single_object(h, slice))
}

pub unsafe extern "win64" fn signal_object_and_wait(
    to_signal: usize,
    to_wait: usize,
    ms: u32,
    _alertable: i32,
) -> u32 {
    set_event(to_signal);
    wait_for_single_object(to_wait, ms)
}

pub unsafe extern "win64" fn create_named_pipe_w(
    name: *const u16,
    open_mode: u32,
    pipe_mode: u32,
    max_instances: u32,
    out_size: u32,
    in_size: u32,
    timeout: u32,
    sa: usize,
) -> usize {
    let n = crate::dlls::wstr(name);
    let a = std::ffi::CString::new(n.as_bytes()).unwrap_or_default();
    create_named_pipe_a(
        a.as_ptr() as *const u8,
        open_mode,
        pipe_mode,
        max_instances,
        out_size,
        in_size,
        timeout,
        sa,
    )
}

pub unsafe extern "win64" fn set_named_pipe_handle_state(
    _h: usize,
    _mode: *const u32,
    _max_collect: *const u32,
    _timeout: *const u32,
) -> i32 {
    if !_mode.is_null() {
        set_pipe_nowait(_h, *_mode & PIPE_NOWAIT != 0);
    }
    1
}

/// `PeekNamedPipe` : octets en attente dans un tube (sans les consommer).
/// Un tube vide dont l'écrivain est fermé répond ERROR_BROKEN_PIPE.
pub unsafe extern "win64" fn peek_named_pipe(
    h: usize,
    _buf: *mut u8,
    _size: u32,
    read: *mut u32,
    total: *mut u32,
    left: *mut u32,
) -> i32 {
    let Some(fd) = fd_of_handle(h) else {
        crate::process::set_last_error(6);
        return 0;
    };
    let mut avail: libc::c_int = 0;
    if libc::ioctl(fd, libc::FIONREAD, &mut avail) != 0 {
        crate::process::set_last_error(1);
        return 0;
    }
    if avail == 0 {
        let mut p = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        if libc::poll(&mut p, 1, 0) == 1 && p.revents & libc::POLLHUP != 0 {
            crate::process::set_last_error(109);
            return 0;
        }
    }
    if !read.is_null() {
        *read = 0;
    }
    if !total.is_null() {
        *total = avail.max(0) as u32;
    }
    if !left.is_null() {
        *left = 0;
    }
    1
}

pub unsafe extern "win64" fn get_overlapped_result_ex(
    h: usize,
    ov: *mut Overlapped,
    transferred: *mut u32,
    ms: u32,
    _alertable: i32,
) -> i32 {
    get_overlapped_result(h, ov, transferred, if ms > 0 { 1 } else { 0 })
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
     "GetStdHandle"=>fn get_std_handle,"SetStdHandle"=>fn set_std_handle, "WriteFile"=>fn write_file, "ReadFile"=>fn read_file,"GetOverlappedResult"=>fn get_overlapped_result,"GetOverlappedResultEx"=>fn get_overlapped_result_ex,"CancelIo"=>fn cancel_io,"CancelIoEx"=>fn cancel_io_ex,"CreateIoCompletionPort"=>fn create_io_completion_port,"GetQueuedCompletionStatus"=>fn get_queued_completion_status,"GetQueuedCompletionStatusEx"=>fn get_queued_completion_status_ex,"PostQueuedCompletionStatus"=>fn post_queued_completion_status,"CreateFileA"=>fn create_file_a, "GetFileSize"=>fn get_file_size, "SetFilePointer"=>fn set_file_pointer, "FlushFileBuffers"=>fn flush_file_buffers, "ExitProcess"=>fn exit_process,
     "CreateEventA"=>fn create_event_a,"SetEvent"=>fn super::fil_trace::set_event,"ResetEvent"=>fn super::fil_trace::reset_event,"CreateMutexA"=>fn create_mutex_a,"ReleaseMutex"=>fn super::fil_trace::release_mutex,"WaitForSingleObject"=>fn super::fil_trace::wait_for_single_object,"WaitForMultipleObjects"=>fn super::fil_trace::wait_for_multiple_objects,"GetExitCodeThread"=>fn super::fil_trace::get_exit_code_thread,"ResumeThread"=>fn super::fil_trace::resume_thread,
     "InitializeCriticalSection"=>fn initialize_critical_section,"InitializeCriticalSectionAndSpinCount"=>fn initialize_critical_section_and_spin_count,"InitializeCriticalSectionEx"=>fn initialize_critical_section_ex,"SetCriticalSectionSpinCount"=>fn set_critical_section_spin_count,"EnterCriticalSection"=>fn enter_critical_section,"TryEnterCriticalSection"=>fn try_enter_critical_section,"LeaveCriticalSection"=>fn leave_critical_section,"DeleteCriticalSection"=>fn delete_critical_section,
     "GetCommandLineA"=>fn get_command_line_a,"GetCommandLineW"=>fn get_command_line_w,"GetModuleHandleA"=>fn get_module_handle_a,"GetModuleHandleW"=>fn get_module_handle_w,"GetProcAddress"=>fn get_proc_address,"LoadLibraryA"=>fn load_library_a,"LoadLibraryW"=>fn load_library_w,"FreeLibrary"=>fn free_library,"CreateProcessA"=>fn create_process_a,"CreatePipe"=>fn create_pipe,"CreateProcessW"=>fn create_process_w,"OpenProcess"=>fn open_process,"TerminateProcess"=>fn terminate_process,"GetExitCodeProcess"=>fn get_exit_code_process,"GetCurrentProcess"=>fn get_current_process,"GetCurrentThread"=>fn get_current_thread,"DisableThreadLibraryCalls"=>fn disable_thread_library_calls,"GetCurrentThreadId"=>fn get_current_thread_id,
    "GetLastError"=>fn get_last_error, "SetLastError"=>fn set_last_error, "GetProcessHeap"=>fn get_process_heap,
      "HeapAlloc"=>fn heap_alloc,"HeapReAlloc"=>fn heap_realloc,"HeapFree"=>fn heap_free,"GlobalAlloc"=>fn global_alloc,"GlobalReAlloc"=>fn global_realloc,"GlobalLock"=>fn global_lock,"GlobalUnlock"=>fn global_unlock,"GlobalSize"=>fn global_size,"GlobalFlags"=>fn global_flags,"GlobalFree"=>fn global_free,"VirtualAlloc"=>fn virtual_alloc,"VirtualFree"=>fn virtual_free,"GetWriteWatch"=>fn crate::dlls::write_watch::get_write_watch,"ResetWriteWatch"=>fn crate::dlls::write_watch::reset_write_watch,"VirtualProtect"=>fn virtual_protect,"VirtualQuery"=>fn virtual_query,"VirtualQueryEx"=>fn virtual_query_ex,"FlushInstructionCache"=>fn flush_instruction_cache,
     "GetTickCount"=>fn get_tick_count,"GetTickCount64"=>fn get_tick_count64,"GetCurrentProcessId"=>fn get_current_process_id,"CreateThread"=>fn super::fil_trace::create_thread,"CloseHandle"=>fn super::fil_trace::close_handle,"GetEnvironmentVariableA"=>fn get_environment_variable_a,"SetEnvironmentVariableA"=>fn set_environment_variable_a,
     "GetSystemInfo"=>fn get_system_info,"GetNativeSystemInfo"=>fn get_native_system_info,"GetSystemTimeAsFileTime"=>fn get_system_time_as_file_time,"GetSystemTimePreciseAsFileTime"=>fn get_system_time_as_file_time,"GetLocalTime"=>fn get_local_time,"GetVersion"=>fn get_version,"GetVersionExA"=>fn get_version_ex_a,"GetVersionExW"=>fn get_version_ex_w,
      "GetCurrentDirectoryA"=>fn get_current_directory_a,"SetCurrentDirectoryA"=>fn set_current_directory_a,"GetTempPathA"=>fn get_temp_path_a,"GetTempFileNameA"=>fn get_temp_file_name_a,"GetModuleFileNameA"=>fn get_module_file_name_a,"GetFileAttributesA"=>fn get_file_attributes_a,"GetFileAttributesExA"=>fn get_file_attributes_ex_a,"DeleteFileA"=>fn delete_file_a,"CreateDirectoryA"=>fn create_directory_a,"CreateFileW"=>fn create_file_w,"GetFullPathNameA"=>fn get_full_path_name_a,"CopyFileA"=>fn copy_file_a,"MoveFileA"=>fn move_file_a,"RemoveDirectoryA"=>fn remove_directory_a,
      "GetEnvironmentVariableW"=>fn get_environment_variable_w,"SetEnvironmentVariableW"=>fn set_environment_variable_w,"GetCurrentDirectoryW"=>fn get_current_directory_w,"SetCurrentDirectoryW"=>fn set_current_directory_w,
      "GetTempPathW"=>fn get_temp_path_w,"GetTempFileNameW"=>fn get_temp_file_name_w,"GetModuleFileNameW"=>fn get_module_file_name_w,"GetFileAttributesW"=>fn get_file_attributes_w,"GetFileAttributesExW"=>fn get_file_attributes_ex_w,"DeleteFileW"=>fn delete_file_w,"CreateDirectoryW"=>fn create_directory_w,"GetFullPathNameW"=>fn get_full_path_name_w,"CopyFileW"=>fn copy_file_w,"MoveFileW"=>fn move_file_w,"RemoveDirectoryW"=>fn remove_directory_w,"SetEndOfFile"=>fn set_end_of_file,"Sleep"=>fn sleep,
     "TlsAlloc"=>fn tls_alloc, "TlsFree"=>fn tls_free, "TlsSetValue"=>fn tls_set_value, "TlsGetValue"=>fn tls_get_value,
     "WriteConsoleW"=>fn write_console_w,
    "QueryPerformanceFrequency"=>fn query_performance_frequency, "QueryPerformanceCounter"=>fn query_performance_counter,
     "QueryUnbiasedInterruptTime"=>fn query_unbiased_interrupt_time,
     "GetStartupInfoA"=>fn get_startup_info_a,"GetStartupInfoW"=>fn get_startup_info_w,"SetFilePointerEx"=>fn set_file_pointer_ex,"GetFileSizeEx"=>fn get_file_size_ex,"GetFileType"=>fn get_file_type,
     "SetFileAttributesA"=>fn set_file_attributes_a,"SetFileAttributesW"=>fn set_file_attributes_w,"GetFileTime"=>fn get_file_time,"SetFileTime"=>fn set_file_time,"LockFile"=>fn lock_file,"UnlockFile"=>fn unlock_file,
     "GetDiskFreeSpaceExA"=>fn get_disk_free_space_ex_a,"GetDiskFreeSpaceExW"=>fn get_disk_free_space_ex_w,"GetVolumeInformationA"=>fn get_volume_information_a,"GetVolumeInformationW"=>fn get_volume_information_w,"GetDriveTypeA"=>fn get_drive_type_a,"GetDriveTypeW"=>fn get_drive_type_w,"MoveFileExA"=>fn move_file_ex_a,"MoveFileExW"=>fn move_file_ex_w,
     // --- Nouvelles fonctions supplémentaires ---
     "HeapCreate"=>fn heap_create,"HeapDestroy"=>fn heap_destroy,"HeapSize"=>fn heap_size,"HeapValidate"=>fn heap_validate,"HeapSetInformation"=>fn heap_set_information,
     "FindFirstFileA"=>fn find_first_file_a,"FindNextFileA"=>fn find_next_file_a,"FindClose"=>fn find_close,
     "InitializeSRWLock"=>fn initialize_srw_lock,"AcquireSRWLockExclusive"=>fn acquire_srw_lock_exclusive,"ReleaseSRWLockExclusive"=>fn release_srw_lock_exclusive,"AcquireSRWLockShared"=>fn acquire_srw_lock_shared,"ReleaseSRWLockShared"=>fn release_srw_lock_shared,"TryAcquireSRWLockExclusive"=>fn try_acquire_srw_lock_exclusive,"TryAcquireSRWLockShared"=>fn try_acquire_srw_lock_shared,
     "InitializeConditionVariable"=>fn initialize_condition_variable,"SleepConditionVariableSRW"=>fn sleep_condition_variable_srw,"SleepConditionVariableCS"=>fn sleep_condition_variable_cs,"WakeConditionVariable"=>fn wake_condition_variable,"WakeAllConditionVariable"=>fn wake_all_condition_variable,
     "InitOnceBeginInitialize"=>fn init_once_begin_initialize,"InitOnceComplete"=>fn init_once_complete,"InitOnceInitialize"=>fn init_once_initialize,"InitOnceExecuteOnce"=>fn init_once_execute_once,
     "FlsAlloc"=>fn fls_alloc,"FlsFree"=>fn fls_free,"FlsGetValue"=>fn fls_get_value,"FlsSetValue"=>fn fls_set_value,
     "InitializeSListHead"=>fn initialize_slist_head,"InterlockedPushEntrySList"=>fn interlocked_push_entry_slist,"InterlockedPopEntrySList"=>fn interlocked_pop_entry_slist,"InterlockedFlushSList"=>fn interlocked_flush_slist,"QueryDepthSList"=>fn query_depth_slist,
     "EncodePointer"=>fn encode_pointer,"DecodePointer"=>fn decode_pointer,
     "GetLogicalDrives"=>fn get_logical_drives,"GetComputerNameA"=>fn get_computer_name_a,"GetComputerNameW"=>fn get_computer_name_w,
     "GetActiveProcessorCount"=>fn get_active_processor_count,
     "CreateWaitableTimerA"=>fn create_waitable_timer_a,"CreateWaitableTimerW"=>fn create_waitable_timer_w,"CreateWaitableTimerExW"=>fn create_waitable_timer_ex_w,"SetWaitableTimer"=>fn set_waitable_timer,"CancelWaitableTimer"=>fn cancel_waitable_timer,
     "GetFileInformationByHandle"=>fn get_file_information_by_handle,"GetFileInformationByHandleEx"=>fn get_file_information_by_handle_ex,"ReadDirectoryChangesW"=>fn read_directory_changes_w,"ReadDirectoryChangesExW"=>fn read_directory_changes_ex_w,"FindFirstChangeNotificationW"=>fn find_first_change_notification_w,"FindFirstChangeNotificationA"=>fn find_first_change_notification_a,"FindNextChangeNotification"=>fn find_next_change_notification,"FindCloseChangeNotification"=>fn find_close_change_notification,"QueueUserAPC"=>fn queue_user_apc,"ReadFileEx"=>fn read_file_ex,"WriteFileEx"=>fn write_file_ex,"GetThreadIOPendingFlag"=>fn get_thread_io_pending_flag,
     "CreateNamedPipeA"=>fn create_named_pipe_a,"ConnectNamedPipe"=>fn connect_named_pipe,"DisconnectNamedPipe"=>fn disconnect_named_pipe,
     "CreateFileMappingA"=>fn create_file_mapping_a,"CreateFileMappingW"=>fn create_file_mapping_w,"MapViewOfFile"=>fn map_view_of_file,"UnmapViewOfFile"=>fn unmap_view_of_file,
     "GetUserNameA"=>fn get_user_name_a,
     "GetPrivateProfileStringA"=>fn get_private_profile_string_a,"WritePrivateProfileStringA"=>fn write_private_profile_string_a,
     "GetLongPathNameA"=>fn get_long_path_name_a,"GetLongPathNameW"=>fn get_long_path_name_w,"GetShortPathNameA"=>fn get_short_path_name_a,"GetShortPathNameW"=>fn get_short_path_name_w,
     "CompareStringA"=>fn compare_string_a,"CompareStringW"=>fn compare_string_w,"CompareStringOrdinal"=>fn compare_string_ordinal,
     "GetStringTypeW"=>fn get_string_type_w,
     "LCMapStringW"=>fn lc_map_string_w,
     "OpenEventA"=>fn open_event_a,"OpenMutexA"=>fn open_mutex_a,"OpenSemaphoreW"=>fn open_semaphore_w,"OpenSemaphoreA"=>fn open_semaphore_a,
     "LoadLibraryExA"=>fn load_library_ex_a,"LoadLibraryExW"=>fn load_library_ex_w,
     // --- API Electron / Chromium ---
     "GetProductInfo"=>fn get_product_info,
     "GetSystemTime"=>fn get_system_time,
     "GetProcessTimes"=>fn get_process_times,"GetThreadTimes"=>fn get_thread_times,
     "SetHandleInformation"=>fn set_handle_information,"GetHandleInformation"=>fn get_handle_information,"DuplicateHandle"=>fn duplicate_handle,
     "CreateEventW"=>fn create_event_w,"CreateMutexW"=>fn create_mutex_w,
     "GetProcessId"=>fn get_process_id,"GetModuleHandleExW"=>fn get_module_handle_ex_w,
     "CreateSemaphoreW"=>fn create_semaphore_w,"CreateSemaphoreA"=>fn create_semaphore_a,"CreateSemaphoreExW"=>fn create_semaphore_ex_w,"CreateEventExW"=>fn create_event_ex_w,"CreateMutexExW"=>fn create_mutex_ex_w,"AreFileApisANSI"=>fn are_file_apis_ansi,"ReleaseSemaphore"=>fn super::fil_trace::release_semaphore,
     "SleepEx"=>fn sleep_ex,"WaitForSingleObjectEx"=>fn super::fil_trace::wait_for_single_object_ex,"SignalObjectAndWait"=>fn signal_object_and_wait,
     "CreateNamedPipeW"=>fn create_named_pipe_w,"SetNamedPipeHandleState"=>fn set_named_pipe_handle_state,"PeekNamedPipe"=>fn peek_named_pipe
     }
}

#[cfg(test)]
mod tests {
    use super::copy_keeping_write_time;

    /// Événement partagé avec un autre processus pendant qu'un fil
    /// l'attend déjà sans limite : le SetEvent de l'autre côté le réveille
    /// (fournisseur de tampon distant de Firefox et Thunderbird).
    #[test]
    fn evenement_partage_pendant_une_attente_reveille_le_fil() {
        use std::os::fd::FromRawFd;
        let h = unsafe { super::create_event_w(0, 0, 0, std::ptr::null()) };
        assert_ne!(h, 0);
        let waiter = std::thread::spawn(move || super::wait_for_single_object(h, u32::MAX));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let (fd, manual) = super::share_event(h).expect("partage");
        assert!(!manual);
        // L'autre processus : sa propre projection de la page.
        let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
        let other = crate::dlls::inherit::SharedWord::map(unsafe {
            std::os::fd::OwnedFd::from_raw_fd(copy)
        })
        .expect("projection");
        other.set(true);
        other.wake();
        let start = std::time::Instant::now();
        while !waiter.is_finished() && start.elapsed() < std::time::Duration::from_secs(3) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(waiter.is_finished(), "le fil attend toujours");
        assert_eq!(waiter.join().unwrap(), 0);
        // Événement automatique : le signal a été consommé.
        assert_eq!(other.get(), 0);
        super::close_handle(h);
    }

    /// Un fil créé hors de notre chemin hérite de la base GS (donc du TEB)
    /// de son créateur : son tid de propriétaire de mutex doit rester le sien.
    #[test]
    fn tid_de_mutex_propre_a_chaque_fil_meme_avec_gs_herite() {
        std::thread::spawn(|| {
            let _teb = crate::process::test_teb();
            let t = crate::process::teb();
            let moi = unsafe { libc::syscall(libc::SYS_gettid) as u32 };
            unsafe { *((t + crate::process::TEB_TID) as *mut usize) = moi as usize };
            assert_eq!(super::os_thread_id(), moi);
            let (enfant, vu) = std::thread::spawn(|| {
                (
                    unsafe { libc::syscall(libc::SYS_gettid) as u32 },
                    super::os_thread_id(),
                )
            })
            .join()
            .unwrap();
            assert_eq!(vu, enfant, "tid du créateur pris pour celui du fil");
            assert_ne!(vu, moi);
        })
        .join()
        .unwrap();
    }

    /// LeaveCriticalSection ne réveille plus que s'il y a un dormeur : un fil
    /// bloqué dans EnterCriticalSection doit quand même être réveillé à chaque
    /// libération, y compris après une libération sans dormeur.
    #[test]
    fn section_critique_reveille_le_fil_qui_attend() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static DANS: AtomicU32 = AtomicU32::new(0);
        let mut cs = Box::new([0u8; 64]);
        let p = cs.as_mut_ptr() as usize;
        unsafe {
            super::initialize_critical_section(p as *mut c_void);
            // Libération sans dormeur, récursion comprise.
            super::enter_critical_section(p as *mut c_void);
            super::enter_critical_section(p as *mut c_void);
            super::leave_critical_section(p as *mut c_void);
            super::leave_critical_section(p as *mut c_void);
            for tour in 0..50u32 {
                super::enter_critical_section(p as *mut c_void);
                let fil = std::thread::spawn(move || {
                    super::enter_critical_section(p as *mut c_void);
                    DANS.store(tour + 1, Ordering::SeqCst);
                    super::leave_critical_section(p as *mut c_void);
                });
                std::thread::sleep(std::time::Duration::from_millis(2));
                assert_ne!(DANS.load(Ordering::SeqCst), tour + 1, "section tenue");
                super::leave_critical_section(p as *mut c_void);
                fil.join().unwrap();
                assert_eq!(DANS.load(Ordering::SeqCst), tour + 1, "tour {tour}");
            }
            super::delete_critical_section(p as *mut c_void);
        }
    }

    /// #3117 : SetWaitableTimer appelle sa routine de complétion sur le fil
    /// qui l'a armé, pendant ses attentes alertables, et pas ailleurs ; un
    /// fil qui n'attend pas en mode alertable n'accumule pas d'appels.
    #[test]
    fn minuteur_appelle_sa_routine_en_attente_alertable_3117() {
        use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
        static CALLS: AtomicU32 = AtomicU32::new(0);
        static ARG: AtomicUsize = AtomicUsize::new(0);
        extern "win64" fn routine(arg: usize, low: u32, high: u32) {
            assert!(low != 0 || high != 0, "heure du signal attendue");
            ARG.store(arg, Ordering::Relaxed);
            CALLS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe {
            let t = super::create_waitable_timer_a(0, 0, std::ptr::null());
            assert_ne!(t, 0);
            let due: i64 = -20_000; // 2 ms, relatif
            assert_eq!(
                super::set_waitable_timer(t, &due, 5, routine as *const () as usize, 0x3117, 0),
                1
            );
            // Attente non alertable : la routine ne doit pas tourner.
            super::sleep_ex(60, 0);
            assert_eq!(
                CALLS.load(Ordering::Relaxed),
                0,
                "appel hors attente alertable"
            );
            // Attente alertable : la routine tourne, une seule fois pour tout
            // ce qui s'est accumulé, et l'attente rend WAIT_IO_COMPLETION.
            assert_eq!(super::sleep_ex(1000, 1), 0xC0);
            assert_eq!(CALLS.load(Ordering::Relaxed), 1, "appels accumulés");
            assert_eq!(ARG.load(Ordering::Relaxed), 0x3117);
            // Le minuteur périodique continue de rappeler.
            let t0 = std::time::Instant::now();
            while CALLS.load(Ordering::Relaxed) < 5 {
                assert!(t0.elapsed().as_secs() < 5, "rappel périodique absent");
                super::sleep_ex(50, 1);
            }
            assert_eq!(super::cancel_waitable_timer(t), 1);
            super::sleep_ex(30, 1);
            let n = CALLS.load(Ordering::Relaxed);
            super::sleep_ex(60, 1);
            assert_eq!(
                CALLS.load(Ordering::Relaxed),
                n,
                "rappel après CancelWaitableTimer"
            );
            super::close_handle(t);
        }
    }

    #[test]
    fn compare_string_respecte_la_casse_sans_ignorecase() {
        // #2255 : sans NORM_IGNORECASE, « Abc » et « abc » ne sont pas égales.
        let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (maj, min) = (w("Abc"), w("abc"));
        unsafe {
            let cw = |f, a: &[u16], b: &[u16]| {
                super::compare_string_w(0x400, f, a.as_ptr(), -1, b.as_ptr(), -1)
            };
            assert_ne!(cw(0, &maj, &min), 2);
            assert_eq!(cw(1, &maj, &min), 2); // NORM_IGNORECASE
            assert_eq!(cw(0, &min, &min), 2);
            assert_eq!(cw(0, &w("abc"), &w("abd")), 1);
            assert_eq!(cw(0x2, &w("été"), &w("ete")), 2); // NORM_IGNORENONSPACE
            assert_eq!(
                super::compare_string_w(0x400, 0, maj.as_ptr(), 3, min.as_ptr(), 2),
                3
            );
            let ca = |f, a: &[u8], b: &[u8]| {
                super::compare_string_a(0x400, f, a.as_ptr(), -1, b.as_ptr(), -1)
            };
            assert_ne!(ca(0, b"Abc\0", b"abc\0"), 2);
            assert_eq!(ca(1, b"Abc\0", b"abc\0"), 2);
        }
    }

    #[test]
    fn compte_de_rotation_d_une_section_critique() {
        // #2569 : SetCriticalSectionSpinCount rend l'ancien compte.
        let mut cs = std::mem::MaybeUninit::<[usize; 5]>::zeroed();
        let p = cs.as_mut_ptr() as *mut std::ffi::c_void;
        unsafe {
            assert_eq!(
                super::initialize_critical_section_and_spin_count(p, 4000),
                1
            );
            assert_eq!(super::set_critical_section_spin_count(p, 1500), 4000);
            assert_eq!(super::set_critical_section_spin_count(p, 0), 1500);
            super::delete_critical_section(p);
        }
    }

    #[test]
    fn deplacement_vers_une_destination_existante_rend_183() {
        // #2118 : MoveFileA/W vers un fichier existant rendent ERROR_ALREADY_EXISTS, pas 80.
        let _teb = crate::process::test_teb();
        let dir = std::env::temp_dir().join(format!("winlux-2118-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let w = |p: &std::path::Path| {
            p.display()
                .to_string()
                .encode_utf16()
                .chain([0])
                .collect::<Vec<u16>>()
        };
        let n = |p: &std::path::Path| format!("{}\0", p.display());
        unsafe {
            crate::process::set_last_error(0);
            assert_eq!(super::move_file_w(w(&a).as_ptr(), w(&b).as_ptr()), 0);
            assert_eq!(crate::process::last_error(), 183);
            crate::process::set_last_error(0);
            assert_eq!(super::move_file_a(n(&a).as_ptr(), n(&b).as_ptr()), 0);
            assert_eq!(crate::process::last_error(), 183);
        }
        assert_eq!(std::fs::read(&b).unwrap(), b"b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chemin_long_ou_court_d_un_fichier_absent_echoue() {
        // #2117 : GetLongPathName et GetShortPathName échouent sur un chemin qui n'existe pas.
        let _teb = crate::process::test_teb();
        let dir = std::env::temp_dir().join(format!("winlux-2117-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("present.txt"), b"x").unwrap();
        let present = format!("{}/present.txt", dir.display());
        let absent = format!("{}/absent.txt", dir.display());
        let w = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut buf = [0u16; 512];
        let mut abuf = [0u8; 512];
        unsafe {
            let n = super::get_long_path_name_w(w(&present).as_ptr(), buf.as_mut_ptr(), 512);
            assert_eq!(n as usize, present.len());
            crate::process::set_last_error(122);
            assert_eq!(
                super::get_long_path_name_w(w(&absent).as_ptr(), buf.as_mut_ptr(), 512),
                0
            );
            assert_eq!(crate::process::last_error(), 2);
            crate::process::set_last_error(122);
            assert_eq!(
                super::get_short_path_name_w(w(&absent).as_ptr(), buf.as_mut_ptr(), 512),
                0
            );
            assert_eq!(crate::process::last_error(), 2);
            let a = format!("{absent}\0");
            crate::process::set_last_error(122);
            assert_eq!(
                super::get_long_path_name_a(a.as_ptr(), abuf.as_mut_ptr(), 512),
                0
            );
            assert_eq!(crate::process::last_error(), 2);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn taille_et_position_0xffffffff_remettent_le_code_a_zero() {
        // #2116 : 0xFFFFFFFF rendu par un succès s'accompagne de GetLastError() == 0.
        let _teb = crate::process::test_teb();
        let p = std::env::temp_dir().join(format!("winlux-2116-{}", std::process::id()));
        let f = std::fs::File::create(&p).unwrap();
        f.set_len(0xFFFF_FFFF).unwrap(); // fichier creux
        drop(f);
        let path = format!("{}\0", p.display());
        unsafe {
            let h = super::create_file_a(path.as_ptr(), 0xC000_0000, 3, 0, 3, 0x80, 0);
            assert_ne!(h, usize::MAX);
            let mut high = 7u32;
            crate::process::set_last_error(122);
            assert_eq!(super::get_file_size(h, &mut high), u32::MAX);
            assert_eq!((high, crate::process::last_error()), (0, 0));
            let mut hi = 0i32;
            crate::process::set_last_error(122);
            assert_eq!(super::set_file_pointer(h, -1, &mut hi, 0), u32::MAX);
            assert_eq!((hi, crate::process::last_error()), (0, 0));
            super::close_handle(h);
        }
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn copie_garde_la_date_de_derniere_ecriture() {
        let dir = std::env::temp_dir().join(format!("winlux-copie-date-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("SteamService.exe");
        let dst = dir.join("Copie.exe");
        std::fs::write(&src, b"MZ").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_761_091_200);
        std::fs::File::open(&src)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(copy_keeping_write_time(&src, &dst).unwrap(), 2);
        assert_eq!(std::fs::metadata(&dst).unwrap().modified().unwrap(), old);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dllmain_des_dependances_dans_l_ordre_des_imports() {
        // #1584 : steamui importe libavcodec, SDL3, tier0, video64 et
        // vstdlib ; vstdlib importe tier0, libavcodec importe libavutil.
        // Projection : steamui (déjà à part), puis dans cet ordre.
        let names: Vec<String> = [
            "libavcodec.dll",
            "libavutil.dll",
            "SDL3.dll",
            "tier0_s64.dll",
            "video64.dll",
            "vstdlib_s64.dll",
            "orpheline.dll",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let imports = |i: usize| -> Vec<String> {
            let v: &[&str] = match i {
                0 => &["libavutil.dll", "KERNEL32.dll"],
                4 => &["libavcodec.dll", "TIER0_S64.DLL"],
                5 => &["tier0_s64.dll"],
                _ => &[],
            };
            v.iter().map(|s| s.to_string()).collect()
        };
        let roots: Vec<String> = [
            "libavcodec.dll",
            "SDL3.dll",
            "tier0_s64.dll",
            "video64.dll",
            "vstdlib_s64.dll",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let order = super::init_order(&roots, &names, &imports);
        let pos = |n: &str| order.iter().position(|&i| names[i] == n).unwrap();
        assert_eq!(order.len(), names.len());
        assert!(pos("tier0_s64.dll") < pos("vstdlib_s64.dll"));
        assert!(pos("tier0_s64.dll") < pos("video64.dll"));
        assert!(pos("libavutil.dll") < pos("libavcodec.dll"));
        assert!(pos("libavcodec.dll") < pos("video64.dll"));
        // Ordre des imports de steamui respecté entre DLL indépendantes.
        assert!(pos("libavcodec.dll") < pos("SDL3.dll"));
        assert!(pos("SDL3.dll") < pos("tier0_s64.dll"));
        // DLL qu'aucun import n'atteint : initialisée aussi.
        assert!(order.iter().any(|&i| names[i] == "orpheline.dll"));
    }
    /// #767 : un enfant de Chromium désigne le gestionnaire de crashpad
    /// reçu de son parent, et le transmet à ses propres enfants.
    #[test]
    fn gestionnaire_de_crashpad_designe_par_l_enfant() {
        let parent = unsafe { libc::getppid() };
        std::env::set_var(super::CRASH_HANDLER_ENV, parent.to_string());
        super::adopt_crash_handler();
        std::env::remove_var(super::CRASH_HANDLER_ENV);
        assert_eq!(super::crash_handler_pid(), Some(parent));
        let report = crate::crash::thread_limits_report();
        assert!(
            report.contains("threads ") && report.contains("RLIMIT_NPROC"),
            "{report}"
        );
    }

    #[test]
    fn code_de_sortie_complet_en_hexadecimal() {
        // #1205 : 0x780148E0, pas l'octet de poids faible (224).
        assert_eq!(&super::exit_code_text(0x7801_48E0), b"0x780148E0\n");
        assert_eq!(&super::exit_code_text(0), b"0x00000000\n");
        assert_eq!(&super::exit_code_text(0xC000_0005), b"0xC0000005\n");
    }

    #[test]
    fn programme_windows_absent_echoue_sans_lancer_de_runtime() {
        // #1133 : ScreenToGif lance Powershell.exe ; CreateProcess doit
        // rendre FALSE avec ERROR_FILE_NOT_FOUND, sans processus enfant.
        let _teb = crate::process::test_teb();
        for (line, code) in [
            ("Programme_absent_1133.exe -NoProfile\0", 2),
            ("C:\\dossier_absent_1133\\outil.exe\0", 3),
        ] {
            let mut info = ProcessInformation {
                process: 0,
                thread: 0,
                process_id: 0,
                thread_id: 0,
            };
            set_last_error(0);
            let ok = unsafe {
                create_process_a(
                    std::ptr::null(),
                    line.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    &mut info,
                )
            };
            assert_eq!(ok, 0, "{line}");
            assert_eq!(get_last_error(), code, "{line}");
            assert_eq!(info.process, 0);
        }
    }
    /// GetTickCount64 compte depuis le démarrage du système, pas depuis son
    /// premier appel (#534) : la valeur suit /proc/uptime dès le départ.
    #[test]
    fn tick_count_depuis_le_demarrage() {
        let uptime: f64 = std::fs::read_to_string("/proc/uptime")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let ticks = super::get_tick_count64();
        let expected = (uptime * 1000.0) as u64;
        assert!(ticks + 2000 >= expected, "{ticks} ms, uptime {expected} ms");
    }

    /// GetProcessTimes rend le vrai temps processeur, bien inférieur au temps
    /// écoulé depuis le démarrage du système.
    #[test]
    fn process_times_temps_processeur() {
        let (mut c, mut e, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
        let mut x = 0u64;
        for i in 0..2_000_000u64 {
            x = x.wrapping_mul(31).wrapping_add(i);
        }
        std::hint::black_box(x);
        assert_eq!(
            unsafe { super::get_process_times(0, &mut c, &mut e, &mut k, &mut u) },
            1
        );
        assert!(u > 0, "temps utilisateur nul");
        assert!(
            u / 10_000 < super::get_tick_count64(),
            "temps utilisateur = durée depuis le démarrage"
        );
    }

    /// WaitOnAddress n'est pas dans kernel32.dll sous Windows, seulement dans
    /// KernelBase et api-ms-win-core-synch-l1-2-0 (VLC choisit sa branche
    /// selon ce GetProcAddress, #495).
    #[test]
    fn wait_on_address_absente_de_kernel32_seul() {
        let k32 = crate::dlls::module_handle("KERNEL32.dll").unwrap();
        let kb = crate::dlls::module_handle("kernelbase.dll").unwrap();
        let synch = crate::dlls::module_handle("api-ms-win-core-synch-l1-2-0.dll").unwrap();
        assert_ne!(k32, kb);
        assert_eq!(kb, synch);
        unsafe {
            for f in [
                c"WaitOnAddress",
                c"WakeByAddressAll",
                c"WakeByAddressSingle",
            ] {
                let n = f.as_ptr() as *const u8;
                assert_eq!(super::get_proc_address(k32, n), 0);
                assert_ne!(super::get_proc_address(kb, n), 0);
                assert_ne!(super::get_proc_address(synch, n), 0);
            }
            assert_ne!(
                super::get_proc_address(k32, c"Sleep".as_ptr() as *const u8),
                0
            );
            assert_ne!(
                super::get_proc_address(kb, c"Sleep".as_ptr() as *const u8),
                0
            );
        }
    }

    /// Fermer le jeton d'OpenProcessToken réussit (Chromium le vérifie).
    #[test]
    fn fermer_le_jeton_du_processus_reussit() {
        assert_eq!(super::close_handle(crate::dlls::security::TOKEN_HANDLE), 1);
    }

    #[test]
    fn open_process_ouvre_un_processus_etranger_et_le_termine() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep");
        let pid = child.id();
        unsafe {
            let h = super::open_process(0x1, 0, pid);
            assert_ne!(h, 0);
            assert_eq!(super::get_process_id(h), pid);
            assert_eq!(super::super::kernel32_cpu::set_priority_class(h, 0x4000), 1);
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
            let nice: i32 = stat
                .rsplit(')')
                .next()
                .unwrap()
                .split_whitespace()
                .nth(16)
                .unwrap()
                .parse()
                .unwrap();
            assert_eq!(nice, 10);
            assert_eq!(super::terminate_process(h, 1), 1);
            assert!(child.wait().is_ok());
            assert_eq!(super::open_process(0x1, 0, pid), 0);
            super::close_handle(h);
        }
    }

    use super::*;

    #[test]
    fn variable_cachee_dossier_du_lecteur() {
        // `_wchdir` (CRT Microsoft) : SetCurrentDirectoryW puis « =C: » (#1380).
        let name: Vec<u16> = "=C:".encode_utf16().chain([0]).collect();
        let val: Vec<u16> = "C:\\Program Files (x86)\\Steam"
            .encode_utf16()
            .chain([0])
            .collect();
        unsafe {
            assert_eq!(set_environment_variable_w(name.as_ptr(), val.as_ptr()), 1);
            let mut out = [0u16; 64];
            let n = get_environment_variable_w(name.as_ptr(), out.as_mut_ptr(), 64);
            assert_eq!(
                String::from_utf16_lossy(&out[..n as usize]),
                "C:\\Program Files (x86)\\Steam"
            );
            assert!(std::env::var_os("=C:").is_none());
            assert_eq!(
                set_environment_variable_w(name.as_ptr(), std::ptr::null()),
                1
            );
            assert_eq!(
                get_environment_variable_w(name.as_ptr(), out.as_mut_ptr(), 64),
                0
            );
            let bad: Vec<u16> = "A=B".encode_utf16().chain([0]).collect();
            assert_eq!(set_environment_variable_w(bad.as_ptr(), val.as_ptr()), 0);
        }
    }
    use std::ffi::CString;

    #[test]
    fn load_library_ex_handles_reserved_flags_and_builtin_system_libraries() {
        let _teb = crate::process::test_teb();
        let name: Vec<u16> = "kernel32.dll".encode_utf16().chain(Some(0)).collect();
        let expected = crate::dlls::module_handle("kernel32.dll").unwrap();
        unsafe {
            assert_eq!(load_library_ex_w(name.as_ptr(), 0, 0x800), expected);
            assert_eq!(load_library_ex_w(name.as_ptr(), 0, 0x1000), expected);
            assert_eq!(load_library_ex_w(name.as_ptr(), 1, 0), 0);
            assert_eq!(crate::process::last_error(), 87);
            // Mode données sur une DLL intégrée : son handle, sans rien exécuter.
            assert_eq!(load_library_ex_w(name.as_ptr(), 0, 2), expected);
            assert_eq!(load_library_ex_w(name.as_ptr(), 0, 8 | 0x800), 0);
            assert_eq!(crate::process::last_error(), 87);
            let relative = b"winlux-test-relative.dll\0";
            assert_eq!(load_library_ex_a(relative.as_ptr(), 0, 0x100), 0);
            assert_eq!(crate::process::last_error(), 87);
        }
    }

    /// DLL de ressources minimale (PE32+, une section .rsrc) dont la table
    /// de chaînes contient « Prisme » à l'identifiant 3.
    fn resource_only_dll() -> Vec<u8> {
        let mut f = vec![0u8; 0x400];
        f[0..2].copy_from_slice(b"MZ");
        f[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        f[0x40..0x44].copy_from_slice(b"PE\0\0");
        let w16 = |f: &mut Vec<u8>, o: usize, v: u16| f[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w32 = |f: &mut Vec<u8>, o: usize, v: u32| f[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let coff = 0x44;
        w16(&mut f, coff, 0x8664);
        w16(&mut f, coff + 2, 1);
        w16(&mut f, coff + 16, 240);
        w16(&mut f, coff + 18, 0x2022);
        let opt = coff + 20;
        w16(&mut f, opt, 0x20b);
        f[opt + 24..opt + 32].copy_from_slice(&0x1_8000_0000u64.to_le_bytes());
        w32(&mut f, opt + 32, 0x1000);
        w32(&mut f, opt + 36, 0x200);
        w32(&mut f, opt + 56, 0x2000);
        w32(&mut f, opt + 60, 0x200);
        w16(&mut f, opt + 68, 2);
        w32(&mut f, opt + 108, 16);
        // Répertoire 2 : ressources.
        let mut rsrc = vec![0u8; 0x58];
        let dir = |r: &mut Vec<u8>, at: usize, id: u32, target: u32| {
            r[at + 14..at + 16].copy_from_slice(&1u16.to_le_bytes());
            r[at + 16..at + 20].copy_from_slice(&id.to_le_bytes());
            r[at + 20..at + 24].copy_from_slice(&target.to_le_bytes());
        };
        dir(&mut rsrc, 0, 6, 0x8000_0018);
        dir(&mut rsrc, 0x18, 1, 0x8000_0030);
        dir(&mut rsrc, 0x30, 0x409, 0x48);
        let mut table = Vec::new();
        for i in 0..16u16 {
            if i == 3 {
                table.extend_from_slice(&6u16.to_le_bytes());
                for u in "Prisme".encode_utf16() {
                    table.extend_from_slice(&u.to_le_bytes());
                }
            } else {
                table.extend_from_slice(&0u16.to_le_bytes());
            }
        }
        rsrc[0x48..0x4c].copy_from_slice(&(0x1000u32 + 0x58).to_le_bytes());
        rsrc[0x4c..0x50].copy_from_slice(&(table.len() as u32).to_le_bytes());
        rsrc.extend_from_slice(&table);
        w32(&mut f, opt + 112 + 2 * 8, 0x1000);
        w32(&mut f, opt + 112 + 2 * 8 + 4, rsrc.len() as u32);
        let sec = opt + 240;
        f[sec..sec + 5].copy_from_slice(b".rsrc");
        w32(&mut f, sec + 8, rsrc.len() as u32);
        w32(&mut f, sec + 12, 0x1000);
        w32(&mut f, sec + 16, 0x200);
        w32(&mut f, sec + 20, 0x200);
        w32(&mut f, sec + 36, 0x4000_0040);
        f[0x200..0x200 + rsrc.len()].copy_from_slice(&rsrc);
        f
    }

    /// GetModuleHandle d'un redistribuable dont la vraie DLL est sur le
    /// disque mais pas encore chargée : NULL et 126, pas notre msvcp140
    /// intégrée ; sans fichier, notre DLL intégrée reste servie (#1729).
    #[test]
    fn get_module_handle_redistribuable_present_mais_non_charge() {
        let _teb = crate::process::test_teb();
        let dir = std::env::temp_dir().join(format!("wlx-gmh-{}", std::process::id()));
        let empty = dir.join("vide");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::write(dir.join("msvcp110.dll"), b"MZ").unwrap();
        let name = b"msvcp110.dll\0";
        let wide: Vec<u16> = "msvcp110.dll\0".encode_utf16().collect();
        unsafe {
            crate::loader::with_dll_search(vec![dir.clone()], || {
                crate::process::set_last_error(0);
                assert_eq!(get_module_handle_a(name.as_ptr()), 0);
                assert_eq!(crate::process::last_error(), 126);
                let mut h = 1usize;
                assert_eq!(get_module_handle_ex_w(2, wide.as_ptr(), &mut h), 0);
                assert_eq!(h, 0);
            });
            crate::loader::with_dll_search(vec![empty.clone()], || {
                let h = get_module_handle_a(name.as_ptr());
                assert_ne!(h, 0);
                assert_eq!(crate::dlls::builtin_by_handle(h), Some("msvcp140"));
            });
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_library_ex_en_mode_donnees_pour_les_ressources() {
        let _teb = crate::process::test_teb();
        let name = format!("winlux-donnees-{}.dll", std::process::id());
        let linux = std::path::Path::new("/tmp").join(&name);
        std::fs::write(&linux, resource_only_dll()).unwrap();
        let path = CString::new(format!("Z:\\tmp\\{name}")).unwrap();
        unsafe {
            let h = load_library_ex_a(path.as_ptr().cast(), 0, 0x2);
            assert_ne!(
                h,
                0,
                "fichier de données chargé : {}",
                crate::process::last_error()
            );
            assert_eq!(h & 3, 1, "bit 1 : LOAD_LIBRARY_AS_DATAFILE");
            let mut buf = [0u16; 16];
            let n = crate::dlls::user32::load_string_w(h, 3, buf.as_mut_ptr(), 16);
            assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "Prisme");
            // LoadStringW(…, 0) : pointeur vers la chaîne dans l'image.
            let mut ptr = [0u16; 4];
            assert_eq!(
                crate::dlls::resource::load_string_w(h, 3, ptr.as_mut_ptr(), 0),
                6
            );
            let found = crate::dlls::resource::find_resource_w(h, 1 as *const u16, 6 as *const u16);
            assert_ne!(found, 0, "FindResource sur le handle de données");
            assert!(
                crate::dlls::module_handle(&name).is_none(),
                "invisible pour GetModuleHandle"
            );
            // Deuxième chargement en image de ressources : même image, bit 2.
            let h2 = load_library_ex_a(path.as_ptr().cast(), 0, 0x20);
            assert_eq!(h2 & !3, h & !3);
            assert_eq!(h2 & 3, 2);
            assert_eq!(free_library(h2), 1);
            assert_eq!(free_library(h), 1);
            assert!(crate::loader::data_image(h).is_none(), "image libérée");
            assert_eq!(free_library(h), 0);
            let missing = b"winlux-introuvable-xyz.dll\0";
            assert_eq!(load_library_ex_a(missing.as_ptr(), 0, 0x2), 0);
            assert_eq!(crate::process::last_error(), 2);
        }
        let _ = std::fs::remove_file(linux);
    }

    /// #1809 : DONT_RESOLVE_DLL_REFERENCES (lanceur CEF de Spotify) rend
    /// une base d'image sans marque, que GetModuleFileName, FindResource et
    /// FreeLibrary reconnaissent.
    #[test]
    fn load_library_ex_sans_resoudre_les_references() {
        let _teb = crate::process::test_teb();
        let name = format!("winlux-nonresolue-{}.dll", std::process::id());
        let linux = std::path::Path::new("/tmp").join(&name);
        std::fs::write(&linux, resource_only_dll()).unwrap();
        let windows = format!("Z:\\tmp\\{name}");
        let wide: Vec<u16> = windows.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let h = load_library_ex_w(wide.as_ptr(), 0, 0x1 | 0x8);
            assert_ne!(h, 0, "erreur {}", crate::process::last_error());
            assert_eq!(h & 3, 0, "base d'image sans marque");
            let mut buf = [0u16; 260];
            let n = get_module_file_name_w(h, buf.as_mut_ptr(), 260);
            assert_ne!(n, 0);
            let path = String::from_utf16_lossy(&buf[..n as usize]);
            assert!(path.ends_with(&name), "{path}");
            let found = crate::dlls::resource::find_resource_w(h, 1 as *const u16, 6 as *const u16);
            assert_ne!(found, 0, "FindResource sur l'image non résolue");
            assert_eq!(free_library(h), 1);
            assert!(crate::loader::data_image(h).is_none(), "image libérée");
        }
        let _ = std::fs::remove_file(linux);
    }

    #[test]
    fn create_file_reussi_remet_l_erreur_a_zero() {
        // #1315 : un CreateFileW réussi ne laisse pas l'erreur d'un appel
        // précédent (Claude pour Windows : 122 puis 50 sur config.json).
        init();
        let _teb = crate::process::test_teb();
        let path = format!(
            "Z:\\tmp\\winlux-k32err-{}-{}.json",
            std::process::id(),
            next_handle()
        );
        let path_c = CString::new(path).unwrap();
        let p = path_c.as_ptr() as *const u8;
        let h = unsafe { create_file_a(p, 0xC000_0000, 0, 0, 2, 0, 0) };
        assert_ne!(h, usize::MAX);
        unsafe { close_handle(h) };
        for (creation, flags, expected) in
            [(3, 0x80, 0), (5, 0x80, 0), (4, 0x80, 183), (2, 0x80, 183)]
        {
            crate::process::set_last_error(122);
            let h = unsafe { create_file_a(p, 0xC000_0000, 0, 0, creation, flags, 0) };
            assert_ne!(h, usize::MAX, "disposition {creation}");
            assert_eq!(
                crate::process::last_error(),
                expected,
                "disposition {creation}"
            );
            unsafe { close_handle(h) };
        }
        // GENERIC_READ + OPEN_ALWAYS sur un fichier présent : ouvert, 183
        // (bandeau de l'assistant Visual C++ 2008).
        crate::process::set_last_error(0);
        let h = unsafe { create_file_a(p, 0x8000_0000, 1, 0, 4, 0x80, 0) };
        assert_ne!(h, usize::MAX, "OPEN_ALWAYS en lecture seule");
        assert_eq!(crate::process::last_error(), 183);
        unsafe { close_handle(h) };
        let dir = CString::new("Z:\\tmp").unwrap();
        crate::process::set_last_error(50);
        let h = unsafe { create_file_a(dir.as_ptr() as *const u8, 0x80, 7, 0, 3, 0x0200_0000, 0) };
        assert_ne!(h, usize::MAX);
        assert_eq!(
            crate::process::last_error(),
            0,
            "dossier (FILE_FLAG_BACKUP_SEMANTICS)"
        );
        unsafe { close_handle(h) };
        crate::process::set_last_error(0);
        let h = unsafe { create_file_a(p, 0xC000_0000, 0, 0, 1, 0x80, 0) };
        assert_eq!(h, usize::MAX);
        assert_eq!(
            crate::process::last_error(),
            80,
            "CREATE_NEW sur un fichier existant"
        );
        unsafe { delete_file_a(p) };
    }
    #[test]
    fn informations_etendues_d_un_handle_de_fichier() {
        init();
        let path = format!(
            "Z:\\tmp\\winlux-k32ex-{}-{}.bin",
            std::process::id(),
            next_handle()
        );
        let path_c = CString::new(path.clone()).unwrap();
        let h = unsafe { create_file_a(path_c.as_ptr() as *const u8, 0xC000_0000, 0, 0, 2, 0, 0) };
        assert_ne!(h, usize::MAX);
        let mut done = 0;
        unsafe { write_file(h, b"Prisme".as_ptr(), 6, &mut done, 0) };
        let mut standard = [0u8; 24];
        assert_eq!(
            unsafe { get_file_information_by_handle_ex(h, 1, standard.as_mut_ptr(), 24) },
            1
        );
        assert_eq!(i64::from_le_bytes(standard[8..16].try_into().unwrap()), 6);
        assert_eq!(standard[21], 0); // pas un dossier
        let mut basic = [0u8; 40];
        assert_eq!(
            unsafe { get_file_information_by_handle_ex(h, 0, basic.as_mut_ptr(), 40) },
            1
        );
        assert_eq!(u32::from_le_bytes(basic[32..36].try_into().unwrap()), 0x80);
        assert!(i64::from_le_bytes(basic[16..24].try_into().unwrap()) > 116_444_736_000_000_000);
        let mut name = [0u8; 600];
        assert_eq!(
            unsafe { get_file_information_by_handle_ex(h, 2, name.as_mut_ptr(), 600) },
            1
        );
        let bytes = u32::from_le_bytes(name[..4].try_into().unwrap()) as usize;
        let wide: Vec<u16> = name[4..4 + bytes]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert!(String::from_utf16_lossy(&wide).ends_with(".bin"));
        assert!(String::from_utf16_lossy(&wide).starts_with('\\'));
        let mut small = [0u8; 8];
        assert_eq!(
            unsafe { get_file_information_by_handle_ex(h, 1, small.as_mut_ptr(), 8) },
            0
        );
        assert_eq!(
            unsafe { get_file_information_by_handle_ex(h, 77, small.as_mut_ptr(), 8) },
            0
        );
        close_handle(h);
        let _ = std::fs::remove_file(crate::paths::to_linux(&path));
    }

    #[test]
    fn objets_de_synchronisation_ex() {
        init();
        unsafe {
            // CREATE_EVENT_MANUAL_RESET | CREATE_EVENT_INITIAL_SET : reste signalé.
            let e = create_event_ex_w(0, std::ptr::null(), 3, 0);
            assert_eq!(wait_for_single_object(e, 0), 0);
            assert_eq!(wait_for_single_object(e, 0), 0);
            let s = create_semaphore_ex_w(0, 1, 2, std::ptr::null(), 0, 0);
            assert_eq!(wait_for_single_object(s, 0), 0);
            assert_eq!(wait_for_single_object(s, 0), 0x102);
            let mut prev = -1;
            assert_eq!(release_semaphore(s, 2, &mut prev), 1);
            assert_eq!(prev, 0);
            assert_eq!(release_semaphore(s, 1, &mut prev), 0); // dépasserait le maximum (2)
            assert_eq!(wait_for_single_object(s, 0), 0);
            assert_eq!(wait_for_single_object(s, 0), 0);
            assert_eq!(wait_for_single_object(s, 0), 0x102);
            let m = create_mutex_ex_w(0, std::ptr::null(), 0, 0);
            assert_eq!(wait_for_single_object(m, 0), 0);
            assert_eq!(are_file_apis_ansi(), 1);
            for h in [e, s, m] {
                close_handle(h);
            }
        }
    }

    #[test]
    fn fichiers_win32_font_des_allers_retours_sans_perte() {
        init();
        let path = format!(
            "Z:\\tmp\\winlux-k32-{}-{}.bin",
            std::process::id(),
            next_handle()
        );
        let path_c = CString::new(path).unwrap();
        let h = unsafe { create_file_a(path_c.as_ptr() as *const u8, 0xC000_0000, 0, 0, 2, 0, 0) };
        assert_ne!(h, usize::MAX);
        let payload = [0x00, 0xff, b'W', b'X'];
        let mut done = 99;
        assert_eq!(
            unsafe { write_file(h, payload.as_ptr(), payload.len() as u32, &mut done, 0) },
            1
        );
        assert_eq!(done, payload.len() as u32);
        let mut high = 0;
        assert_eq!(unsafe { get_file_size(h, &mut high) }, payload.len() as u32);
        assert_eq!(high, 0);
        assert_eq!(
            unsafe { set_file_pointer(h, 0, std::ptr::null_mut(), 0) },
            0
        );
        let mut output = [0u8; 4];
        assert_eq!(
            unsafe { read_file(h, output.as_mut_ptr(), output.len() as u32, &mut done, 0) },
            1
        );
        assert_eq!(done, payload.len() as u32);
        assert_eq!(output, payload);
        assert_eq!(close_handle(h), 1);
        assert_eq!(unsafe { delete_file_a(path_c.as_ptr() as *const u8) }, 1);
    }

    #[test]
    fn read_file_ex_appelle_la_routine_a_l_attente_alertable() {
        // QProcess (Qt 5) lit les tubes de ses enfants par ReadFileEx et
        // range son lecteur dans hEvent : la routine reçoit l'OVERLAPPED
        // intact pendant SleepEx alertable, jamais avant.
        use std::sync::atomic::AtomicUsize;
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static BYTES: AtomicUsize = AtomicUsize::new(0);
        static OV: AtomicUsize = AtomicUsize::new(0);
        extern "win64" fn done(error: u32, bytes: u32, ov: usize) {
            assert_eq!(error, 0);
            BYTES.store(bytes as usize, Ordering::SeqCst);
            OV.store(ov, Ordering::SeqCst);
            CALLS.fetch_add(1, Ordering::SeqCst);
        }
        init();
        crate::process::init_thread();
        let path = format!(
            "Z:\\tmp\\winlux-readfileex-{}-{}.bin",
            std::process::id(),
            next_handle()
        );
        let c = CString::new(path).unwrap();
        let h =
            unsafe { create_file_a(c.as_ptr() as *const u8, 0xC0000000, 7, 0, 2, 0x4000_0000, 0) };
        assert_ne!(h, usize::MAX);
        let payload = *b"qprocess";
        let mut ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            event: 0x1234_5678,
        };
        let pov = &mut ov as *mut _ as usize;
        let routine = done as *const () as usize;
        assert_eq!(
            unsafe { write_file_ex(h, payload.as_ptr(), 8, pov, routine) },
            1
        );
        assert_eq!(unsafe { sleep_ex(5000, 1) }, 0xC0, "WAIT_IO_COMPLETION");
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(BYTES.load(Ordering::SeqCst), 8);
        let mut out = [0u8; 8];
        assert_eq!(
            unsafe { read_file_ex(h, out.as_mut_ptr(), 8, pov, routine) },
            1
        );
        // Rien ne tourne hors d'une attente alertable.
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(unsafe { sleep_ex(5000, 1) }, 0xC0);
        assert_eq!(CALLS.load(Ordering::SeqCst), 2);
        assert_eq!(OV.load(Ordering::SeqCst), pov);
        assert_eq!(out, payload);
        assert_eq!(ov.event, 0x1234_5678, "hEvent laissé au programme");
        assert_eq!(close_handle(h), 1);
        assert_eq!(unsafe { delete_file_a(c.as_ptr() as *const u8) }, 1);
    }

    #[test]
    fn lecture_ecriture_overlapped_renvoie_io_pending_puis_resultat() {
        init();
        crate::process::init_thread();
        let path = format!(
            "Z:\\tmp\\winlux-overlapped-{}-{}.bin",
            std::process::id(),
            next_handle()
        );
        let c = CString::new(path).unwrap();
        let h =
            unsafe { create_file_a(c.as_ptr() as *const u8, 0xC0000000, 7, 0, 2, 0x4000_0000, 0) };
        assert_ne!(h, usize::MAX);
        let payload = *b"async";
        let mut ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 7,
            offset_high: 0,
            event: 0,
        };
        let mut transferred = 0;
        assert_eq!(
            unsafe {
                write_file(
                    h,
                    payload.as_ptr(),
                    payload.len() as u32,
                    &mut transferred,
                    &mut ov as *mut _ as usize,
                )
            },
            0
        );
        assert_eq!(crate::process::last_error(), 997);
        assert_eq!(
            unsafe { get_overlapped_result(h, &mut ov, &mut transferred, 1) },
            1
        );
        assert_eq!(transferred, 5);
        let mut output = [0u8; 5];
        ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 7,
            offset_high: 0,
            event: 0,
        };
        assert_eq!(
            unsafe {
                read_file(
                    h,
                    output.as_mut_ptr(),
                    output.len() as u32,
                    &mut transferred,
                    &mut ov as *mut _ as usize,
                )
            },
            0
        );
        assert_eq!(
            unsafe { get_overlapped_result(h, &mut ov, &mut transferred, 1) },
            1
        );
        assert_eq!(transferred, 5);
        assert_eq!(output, payload);
        assert_eq!(close_handle(h), 1);
        assert_eq!(unsafe { delete_file_a(c.as_ptr() as *const u8) }, 1);
    }

    #[test]
    fn cancel_io_ex_annule_une_operation_en_file_dattente() {
        init();
        crate::process::init_thread();
        let path = format!(
            "Z:\\tmp\\winlux-cancel-{}-{}.bin",
            std::process::id(),
            next_handle()
        );
        let c = CString::new(path).unwrap();
        let h =
            unsafe { create_file_a(c.as_ptr() as *const u8, 0xC0000000, 7, 0, 2, 0x4000_0000, 0) };
        assert_ne!(h, usize::MAX);
        let file = {
            let handles = lock(HANDLES.get().unwrap());
            let Some(FileHandle::File(f)) = handles.get(&h) else {
                panic!("file handle absent")
            };
            f.clone()
        };
        let file_guard = lock(&file);
        let mut ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0,
            offset_high: 0,
            event: 0,
        };
        let mut written = 0;
        assert_eq!(
            unsafe {
                write_file(
                    h,
                    b"cancel".as_ptr(),
                    6,
                    &mut written,
                    &mut ov as *mut _ as usize,
                )
            },
            0
        );
        assert_eq!(unsafe { cancel_io_ex(h, &mut ov) }, 1);
        drop(file_guard);
        assert_eq!(
            unsafe { get_overlapped_result(h, &mut ov, &mut written, 1) },
            0
        );
        assert_eq!(crate::process::last_error(), 995);
        assert_eq!(close_handle(h), 1);
        assert_eq!(unsafe { delete_file_a(c.as_ptr() as *const u8) }, 1);
    }

    #[test]
    fn iocp_est_waitable_et_dequeue_des_paquets_en_lot() {
        init();
        let port = create_io_completion_port(usize::MAX, 0, 0, 0);
        assert_ne!(port, 0);
        unsafe {
            assert_eq!(
                post_queued_completion_status(port, 12, 0xabc, std::ptr::null_mut()),
                1
            );
            assert_eq!(
                post_queued_completion_status(port, 34, 0xdef, 0x1234usize as *mut c_void),
                1
            );
        }
        assert_eq!(wait_for_single_object(port, 0), 0);
        let mut entries = [OverlappedEntry {
            completion_key: 0,
            overlapped: std::ptr::null_mut(),
            internal: 0,
            bytes_transferred: 0,
            reserved: 0,
        }; 2];
        let mut count = 0;
        assert_eq!(
            unsafe {
                get_queued_completion_status_ex(port, entries.as_mut_ptr(), 2, &mut count, 0, 0)
            },
            1
        );
        assert_eq!(count, 2);
        assert_eq!(entries[0].completion_key, 0xabc);
        assert_eq!(entries[0].bytes_transferred, 12);
        assert_eq!(entries[1].completion_key, 0xdef);
        assert_eq!(entries[1].bytes_transferred, 34);
        assert_eq!(wait_for_single_object(port, 0), 258);
        assert_eq!(close_handle(port), 1);
    }

    #[test]
    fn iocp_limite_les_threads_actifs_selon_le_concurrency_max() {
        let port = create_io_completion_port(usize::MAX, 0, 0, 1);
        assert_ne!(port, 0);
        unsafe {
            post_queued_completion_status(port, 1, 1, std::ptr::null_mut());
        }
        let (mut bytes, mut key) = (0u32, 0usize);
        let mut ov = std::ptr::null_mut();
        assert_eq!(
            unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 0) },
            1
        );
        assert_eq!(key, 1);
        unsafe {
            post_queued_completion_status(port, 2, 2, std::ptr::null_mut());
        }
        // Le premier fil tourne (boucle active) pendant que le second essaie :
        // il garde sa place, comme sous Windows.
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let got = Arc::new(std::sync::atomic::AtomicI32::new(-1));
        let (d, g) = (done.clone(), got.clone());
        let t = std::thread::spawn(move || {
            let (mut bytes, mut key) = (0u32, 0usize);
            let mut ov = std::ptr::null_mut();
            let r = unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 0) };
            g.store(r, Ordering::SeqCst);
            d.store(true, Ordering::SeqCst);
        });
        while !done.load(Ordering::SeqCst) {
            std::hint::spin_loop();
        }
        t.join().unwrap();
        assert_eq!(got.load(Ordering::SeqCst), 0); // le premier thread tourne et détient le slot
        assert_eq!(
            unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 0) },
            1
        );
        assert_eq!(key, 2);
        assert_eq!(close_handle(port), 1);
    }

    /// #2055 : un fil qui a retiré un paquet puis se bloque ailleurs (ici
    /// dans join) laisse sa place, comme sous Windows.
    #[test]
    fn iocp_place_d_un_fil_bloque_reprise_par_un_autre() {
        let port = create_io_completion_port(usize::MAX, 0, 0, 1);
        unsafe {
            post_queued_completion_status(port, 1, 1, std::ptr::null_mut());
        }
        let (mut bytes, mut key) = (0u32, 0usize);
        let mut ov = std::ptr::null_mut();
        assert_eq!(
            unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 0) },
            1
        );
        unsafe {
            post_queued_completion_status(port, 2, 2, std::ptr::null_mut());
        }
        let second = std::thread::spawn(move || {
            let (mut bytes, mut key) = (0u32, 0usize);
            let mut ov = std::ptr::null_mut();
            let r =
                unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 5000) };
            (r, key)
        })
        .join()
        .unwrap();
        assert_eq!(
            second,
            (1, 2),
            "paquet retiré pendant que le premier fil attend"
        );
        assert_eq!(close_handle(port), 1);
    }

    /// #2055 : ReadFile avec chevauchement remet l'événement à non signalé
    /// au début de l'E/S.
    #[test]
    fn readfile_avec_chevauchement_remet_l_evenement_a_zero() {
        init();
        let mut fds = [0i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let h = next_handle();
        lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).insert(
            h,
            FileHandle::File(Arc::new(Mutex::new(unsafe {
                <std::fs::File as std::os::unix::io::FromRawFd>::from_raw_fd(fds[0])
            }))),
        );
        lock(overlapped_handles()).insert(h);
        let ev = unsafe { create_event_a(0, 1, 1, std::ptr::null()) };
        assert_eq!(wait_for_single_object(ev, 0), 0, "signalé avant l'E/S");
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        ov.event = ev;
        let mut buf = [0u8; 4];
        let r = unsafe {
            read_file(
                h,
                buf.as_mut_ptr(),
                4,
                std::ptr::null_mut(),
                &mut ov as *mut Overlapped as usize,
            )
        };
        assert_eq!((r, ov.internal), (0, 0x103), "E/S en attente");
        assert_eq!(wait_for_single_object(ev, 0), 258, "remis à zéro au début");
        assert_eq!(
            unsafe { libc::write(fds[1], b"abcd".as_ptr().cast(), 4) },
            4
        );
        assert_eq!(wait_for_single_object(ev, 5000), 0, "signalé à la fin");
        assert_eq!(&buf, b"abcd");
        unsafe { libc::close(fds[1]) };
        close_handle(ev);
        close_handle(h);
    }

    static TP_IO_RESULT: Mutex<Option<(usize, u32, usize, usize)>> = Mutex::new(None);

    unsafe extern "win64" fn tp_io_callback(
        _inst: *mut crate::dlls::threadpool::Instance,
        ctx: usize,
        ov: usize,
        result: u32,
        bytes: usize,
        _io: *const crate::dlls::threadpool::Io,
    ) {
        *lock(&TP_IO_RESULT) = Some((ctx, result, bytes, ov));
    }

    /// CreateThreadpoolIo (runtime .NET d'ImageGlass 10) : une lecture avec
    /// chevauchement achevée part au rappel du pool avec ses octets.
    #[test]
    fn threadpool_io_rappelle_a_l_achevement() {
        use crate::dlls::threadpool as tp;
        init();
        let mut fds = [0i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        let h = next_handle();
        lock(HANDLES.get_or_init(|| Mutex::new(HashMap::new()))).insert(
            h,
            FileHandle::File(Arc::new(Mutex::new(unsafe {
                <std::fs::File as std::os::unix::io::FromRawFd>::from_raw_fd(fds[0])
            }))),
        );
        lock(overlapped_handles()).insert(h);
        let io = unsafe { tp::create_threadpool_io(h, Some(tp_io_callback), 0x55, 0) };
        assert!(!io.is_null());
        let mut ov: Box<Overlapped> = Box::new(unsafe { std::mem::zeroed() });
        let ov_addr = &mut *ov as *mut Overlapped as usize;
        let mut buf = Box::new([0u8; 4]);
        unsafe { tp::start_threadpool_io(io) };
        let r = unsafe { read_file(h, buf.as_mut_ptr(), 4, std::ptr::null_mut(), ov_addr) };
        assert_eq!(r, 0, "E/S en attente");
        assert_eq!(
            unsafe { libc::write(fds[1], b"wxyz".as_ptr().cast(), 4) },
            4
        );
        let debut = std::time::Instant::now();
        while lock(&TP_IO_RESULT).is_none() && debut.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(*lock(&TP_IO_RESULT), Some((0x55, 0, 4, ov_addr)));
        assert_eq!(&*buf, b"wxyz");
        unsafe {
            tp::wait_for_threadpool_io_callbacks(io, 0);
            // Une E/S annoncée puis annulée ne laisse rien en suspens.
            tp::start_threadpool_io(io);
            tp::cancel_threadpool_io(io);
            tp::close_threadpool_io(io);
            libc::close(fds[1]);
        }
        close_handle(h);
    }

    extern "win64" fn iocp_one_packet_worker(port: usize) -> u32 {
        let (mut bytes, mut key) = (0u32, 0usize);
        let mut ov = std::ptr::null_mut();
        unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 5000) as u32 }
    }

    #[test]
    fn iocp_libere_le_slot_quand_un_worker_win32_se_termine() {
        init();
        let port = create_io_completion_port(usize::MAX, 0, 0, 1);
        assert_ne!(port, 0);
        unsafe {
            post_queued_completion_status(port, 1, 0x11, std::ptr::null_mut());
        }
        let worker = unsafe {
            create_thread(
                0,
                0,
                iocp_one_packet_worker as *const () as usize,
                port,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(worker, 0);
        assert_eq!(wait_for_single_object(worker, 5000), 0);
        let mut worker_code = 0;
        assert_eq!(unsafe { get_exit_code_thread(worker, &mut worker_code) }, 1);
        assert_eq!(worker_code, 1);
        unsafe {
            post_queued_completion_status(port, 2, 0x22, std::ptr::null_mut());
        }
        let (mut bytes, mut key) = (0u32, 0usize);
        let mut ov = std::ptr::null_mut();
        assert_eq!(
            unsafe { get_queued_completion_status(port, &mut bytes, &mut key, &mut ov, 0) },
            1
        );
        assert_eq!(key, 0x22);
        assert_eq!(bytes, 2);
        close_handle(worker);
        close_handle(port);
    }

    #[test]
    fn evenements_auto_et_manuel_et_mutex_recursif() {
        init();
        let auto = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
        assert_eq!(wait_for_single_object(auto, 0), 258);
        assert_eq!(set_event(auto), 1);
        assert_eq!(wait_for_single_object(auto, 0), 0);
        assert_eq!(wait_for_single_object(auto, 0), 258); // auto-reset consomme le signal
        close_handle(auto);

        let manual = unsafe { create_event_a(0, 1, 0, std::ptr::null()) };
        assert_eq!(set_event(manual), 1);
        assert_eq!(wait_for_single_object(manual, 0), 0);
        assert_eq!(wait_for_single_object(manual, 0), 0); // le signal reste actif
        assert_eq!(reset_event(manual), 1);
        assert_eq!(wait_for_single_object(manual, 0), 258);
        close_handle(manual);

        let mutex = unsafe { create_mutex_a(0, 0, std::ptr::null()) };
        assert_eq!(wait_for_single_object(mutex, 0), 0);
        assert_eq!(wait_for_single_object(mutex, 0), 0); // mutex Win32 récursif
        assert_eq!(release_mutex(mutex), 1);
        assert_eq!(release_mutex(mutex), 1);
        assert_eq!(release_mutex(mutex), 0); // un mutex libre n'appartient pas au thread
        close_handle(mutex);
    }

    #[test]
    fn wait_for_multiple_objects_any_retourne_le_premier_handle_signale() {
        init();
        let a = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
        let b = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
        assert_eq!(set_event(b), 1);
        let handles = [a, b];
        assert_eq!(
            unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 0, 0) },
            1
        );
        assert_eq!(
            unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 1, 0) },
            258
        );
        close_handle(a);
        close_handle(b);
    }

    /// Réveils volontaires du fil Linux `tid` (/proc, #3123).
    fn reveils_du_fil(tid: i32) -> u64 {
        let st = std::fs::read_to_string(format!("/proc/self/task/{tid}/status")).unwrap();
        st.lines()
            .find_map(|l| l.strip_prefix("voluntary_ctxt_switches:"))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    /// WaitForMultipleObjects bloque sans relire les objets en boucle : un
    /// fil qui attend deux événements non signalés ne se réveille pas
    /// pendant 500 ms (une relecture toutes les millisecondes en donnait
    /// ~500), puis rend la main dès SetEvent, en mode « un » comme
    /// « tous » (#3123).
    #[test]
    fn wait_for_multiple_objects_dort_jusqu_au_signal() {
        init();
        for all in [0, 1] {
            let a = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
            let b = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
            let (tx, rx) = std::sync::mpsc::channel();
            let waiter = std::thread::spawn(move || {
                tx.send(unsafe { libc::syscall(libc::SYS_gettid) } as i32)
                    .unwrap();
                let handles = [a, b];
                let r = unsafe { wait_for_multiple_objects(2, handles.as_ptr(), all, u32::MAX) };
                (r, std::time::Instant::now())
            });
            let tid = rx.recv().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            let avant = reveils_du_fil(tid);
            std::thread::sleep(std::time::Duration::from_millis(500));
            let apres = reveils_du_fil(tid);
            println!("mode tous={all} : {} réveils en 500 ms", apres - avant);
            assert!(apres - avant < 10, "{} réveils en 500 ms", apres - avant);
            if all != 0 {
                set_event(a);
                std::thread::sleep(std::time::Duration::from_millis(50));
                assert!(!waiter.is_finished(), "un seul des deux signalé");
            }
            let signal = std::time::Instant::now();
            set_event(b);
            let (r, fin) = waiter.join().unwrap();
            assert_eq!(r, if all != 0 { 0 } else { 1 });
            assert!(fin.duration_since(signal) < std::time::Duration::from_millis(50));
            close_handle(a);
            close_handle(b);
        }
    }

    /// Les autres changements d'état réveillent aussi l'attente : sémaphore
    /// relâché, mutex rendu (#3123).
    #[test]
    fn wait_for_multiple_objects_reveille_par_semaphore_et_mutex() {
        init();
        let ev = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
        let sem = unsafe { create_semaphore_a(0, 0, 1, std::ptr::null()) };
        let attend = |h: usize| {
            std::thread::spawn(move || {
                let handles = [ev, h];
                let t = std::time::Instant::now();
                let r = unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 0, 5000) };
                (r, t.elapsed())
            })
        };
        let w = attend(sem);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(
            unsafe { release_semaphore(sem, 1, std::ptr::null_mut()) },
            1
        );
        let (r, d) = w.join().unwrap();
        assert_eq!(r, 1);
        assert!(d < std::time::Duration::from_millis(1000), "{d:?}");
        close_handle(sem);
        let m = unsafe { create_mutex_a(0, 1, std::ptr::null()) };
        let w = attend(m);
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert_eq!(release_mutex(m), 1);
        let (r, d) = w.join().unwrap();
        assert_eq!(r, 1);
        assert!(d < std::time::Duration::from_millis(1000), "{d:?}");
        close_handle(m);
        close_handle(ev);
    }

    #[test]
    fn wait_all_ne_consomme_aucun_evenement_avant_que_tous_soient_signales() {
        init();
        let a = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
        let b = unsafe { create_event_a(0, 0, 0, std::ptr::null()) };
        let handles = [a, b];
        set_event(b);
        assert_eq!(
            unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 1, 0) },
            258
        );
        assert_eq!(wait_for_single_object(b, 0), 0);
        set_event(b);
        set_event(a);
        assert_eq!(
            unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 1, 0) },
            0
        );
        assert_eq!(wait_for_single_object(a, 0), 258);
        assert_eq!(wait_for_single_object(b, 0), 258);
        close_handle(a);
        close_handle(b);
    }

    #[test]
    fn wait_all_prend_le_mutex_seulement_quand_tout_est_signale() {
        init();
        let mutex = unsafe { create_mutex_a(0, 0, std::ptr::null()) };
        let event = unsafe { create_event_a(0, 1, 0, std::ptr::null()) };
        let handles = [mutex, event];
        assert_eq!(wait_for_single_object(mutex, 0), 0);
        assert_eq!(
            unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 1, 0) },
            258
        );
        let Some(SyncHandle::Mutex(m)) = lookup_sync(mutex) else {
            panic!("mutex absent")
        };
        assert_eq!(release_mutex(mutex), 1);
        assert!(std::thread::spawn(move || {
            let acquired = wait_mutex(&m, 0) == 0;
            if acquired {
                leave_mutex(&m)
            } else {
                false
            }
        })
        .join()
        .unwrap());
        set_event(event);
        assert_eq!(
            unsafe { wait_for_multiple_objects(2, handles.as_ptr(), 1, 0) },
            0
        );
        assert_eq!(release_mutex(mutex), 1);
        assert_eq!(close_handle(mutex), 1);
        assert_eq!(close_handle(event), 1);
    }

    #[test]
    fn section_critique_est_recursive_et_supprimee_proprement() {
        init();
        let mut storage = [0usize; 5];
        let cs = storage.as_mut_ptr() as *mut c_void;
        unsafe {
            initialize_critical_section(cs);
            enter_critical_section(cs);
            enter_critical_section(cs);
            assert_eq!(try_enter_critical_section(cs), 1);
            leave_critical_section(cs);
            leave_critical_section(cs);
            leave_critical_section(cs);
            delete_critical_section(cs);
        }
        assert!(critical_object(cs as usize).is_none());
    }

    #[test]
    fn tls_valide_les_indices_et_invalide_les_valeurs_apres_tls_free() {
        init();
        crate::process::init_thread();
        let i = tls_alloc();
        assert_ne!(i, u32::MAX);
        assert_eq!(unsafe { tls_set_value(i, 0x1234usize as *mut c_void) }, 1);
        assert_eq!(tls_get_value(i) as usize, 0x1234);
        assert_eq!(tls_free(i), 1);
        assert!(tls_get_value(i).is_null());
        assert_eq!(unsafe { tls_set_value(i, std::ptr::null_mut()) }, 0);
        let reused = tls_alloc();
        assert_eq!(reused, i);
        assert!(tls_get_value(reused).is_null());
        tls_free(reused);
    }

    #[test]
    fn api_environnement_wide_sert_a_lire_et_ecrire_les_variables() {
        let key = format!("WINLUX_TEST_WIDE_{}", std::process::id());
        let value = "Ete été";
        let k: Vec<u16> = key.encode_utf16().chain([0]).collect();
        let v: Vec<u16> = value.encode_utf16().chain([0]).collect();
        unsafe {
            assert_eq!(set_environment_variable_w(k.as_ptr(), v.as_ptr()), 1);
            let mut out = [0u16; 32];
            assert_eq!(
                get_environment_variable_w(k.as_ptr(), out.as_mut_ptr(), out.len() as u32),
                value.encode_utf16().count() as u32
            );
            assert_eq!(
                String::from_utf16(&out[..value.encode_utf16().count()]).unwrap(),
                value
            );
            assert_eq!(set_environment_variable_w(k.as_ptr(), std::ptr::null()), 1);
            assert_eq!(
                get_environment_variable_w(k.as_ptr(), out.as_mut_ptr(), out.len() as u32),
                0
            );
        }
    }

    extern "win64" fn thread_returns_42(_param: usize) -> u32 {
        42
    }

    #[test]
    fn create_thread_retourne_un_handle_attendable_et_un_code_de_sortie() {
        init();
        let mut tid = 0;
        let h = unsafe {
            create_thread(
                0,
                0,
                thread_returns_42 as *const () as usize,
                0,
                0,
                &mut tid,
            )
        };
        assert_ne!(h, 0);
        assert_ne!(tid, 0);
        assert_eq!(wait_for_single_object(h, 5_000), 0);
        let mut code = 259;
        assert_eq!(unsafe { get_exit_code_thread(h, &mut code) }, 1);
        assert_eq!(code, 42);
        assert_eq!(close_handle(h), 1);
    }

    /// OpenThread sur le fil d'un autre processus du même compte (#2024) :
    /// handle valide, identifiant, ThreadBasicInformation (processus et
    /// fil), attente qui se termine avec le fil.
    #[test]
    fn open_thread_ouvre_le_fil_d_un_autre_processus() {
        init();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let h = open_thread(0x1F03FF, 0, pid);
        assert_ne!(h, 0, "fil principal d'un autre processus du même compte");
        assert_eq!(thread_id_of_handle(h), Some(pid));
        assert_eq!(wait_for_single_object(h, 0), 258, "vivant");
        let mut b = [0u8; 48];
        let mut n = 0u32;
        let st = unsafe {
            crate::dlls::ntdll::nt_query_information_thread(
                h,
                0,
                b.as_mut_ptr() as *mut c_void,
                48,
                &mut n,
            )
        };
        assert_eq!((st, n), (0, 48));
        let q = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        assert_eq!(q(0) as u32, 0x103, "STATUS_PENDING tant qu'il tourne");
        assert_eq!((q(16), q(24)), (pid as u64, pid as u64), "ClientId");
        // Processus qui tourne : ni suspension ni reprise (#2024, #3320).
        assert_eq!(suspend_thread(h), u32::MAX);
        assert_eq!(resume_thread(h), u32::MAX);
        let mut ctx = vec![0u8; 1232];
        assert_eq!(unsafe { set_thread_context(h, ctx.as_ptr()) }, 0);
        // Processus arrêté (comme par NtSuspendProcess) : Suspend et Resume
        // rendent 1 sans rien faire, le contexte rend Rip et Rsp seulement,
        // SetThreadContext reste refusé (#3320).
        unsafe { libc::kill(pid as i32, libc::SIGSTOP) };
        let stopped = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|s| thread_stat_state_start(&s))
                .is_some_and(|(c, _)| c == 'T')
        });
        assert!(stopped, "enfant arrêté");
        assert_eq!(suspend_thread(h), 1);
        assert_eq!(resume_thread(h), 1);
        let st = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
        assert_eq!(
            thread_stat_state_start(&st).unwrap().0,
            'T',
            "toujours arrêté"
        );
        ctx.fill(0xAA);
        assert_eq!(unsafe { get_thread_context(h, ctx.as_mut_ptr()) }, 1);
        let flags = u32::from_le_bytes(ctx[0x30..0x34].try_into().unwrap());
        assert_eq!(
            flags, 0x0010_0000,
            "CONTEXT_AMD64 seul, sans CONTEXT_CONTROL"
        );
        let rsp = u64::from_le_bytes(ctx[0x98..0xA0].try_into().unwrap());
        let rip = u64::from_le_bytes(ctx[0xF8..0x100].try_into().unwrap());
        assert!(rsp != 0 && rip != 0, "Rsp {rsp:#x} et Rip {rip:#x}");
        assert_eq!(ctx[0x78], 0xAA, "Rax non touché");
        assert_eq!(unsafe { set_thread_context(h, ctx.as_ptr()) }, 0);
        unsafe { libc::kill(pid as i32, libc::SIGCONT) };
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(wait_for_single_object(h, 5_000), 0, "fin du fil vue");
        let mut code = 259;
        assert_eq!(unsafe { get_exit_code_thread(h, &mut code) }, 1);
        assert_ne!(code, 259);
        close_handle(h);
        // Fil inexistant : refus, comme avant.
        assert_eq!(open_thread(0x1F03FF, 0, i32::MAX as u32 - 7), 0);
    }

    /// #3320 : lectures de /proc et garde-fou refait à chaque appel.
    #[test]
    fn fil_etranger_etat_starttime_et_registres_3320() {
        // Nom avec espaces et parenthèses : lu après la dernière « ) ».
        let stat =
            "4243 (a) b (c) T 1 4242 4242 0 -1 4194560 1 2 3 4 5 6 7 8 20 0 1 0 987654 1000 10";
        assert_eq!(thread_stat_state_start(stat), Some(('T', 987654)));
        assert_eq!(thread_stat_state_start("4243 (x) S"), None, "tronquée");
        // Les trois formes de syscall.
        assert_eq!(
            syscall_sp_pc("230 0x1 0x0 0x7ffd10 0x0 0x0 0x0 0x7ffd1000 0x7f00aa\n"),
            Some((0x7ffd1000, 0x7f00aa)),
            "dans un appel système"
        );
        assert_eq!(
            syscall_sp_pc("-1 0x7ffd2000 0x401000\n"),
            Some((0x7ffd2000, 0x401000))
        );
        assert_eq!(syscall_sp_pc("running\n"), None, "il tourne");
        assert_eq!(syscall_sp_pc(""), None, "illisible");
        assert_eq!(syscall_sp_pc("-1 zz 0x1"), None, "malformé");
        // Même compte, même processus, même starttime : l'état ; sinon rien.
        let status = |uid: u32, tgid: i32| {
            format!("Name:\tx\nTgid:\t{tgid}\nPid:\t4243\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n")
        };
        let ok = foreign_thread_still_same(&status(1000, 4242), stat, 1000, 1, 4242, 987654);
        assert_eq!(ok, Some('T'));
        assert_eq!(
            foreign_thread_still_same(&status(1000, 4242), stat, 1000, 1, 4242, 987653),
            None,
            "tid réattribué : autre starttime"
        );
        assert_eq!(
            foreign_thread_still_same(&status(1001, 4242), stat, 1000, 1, 4242, 987654),
            None,
            "autre compte"
        );
        assert_eq!(
            foreign_thread_still_same(&status(1000, 5000), stat, 1000, 1, 4242, 987654),
            None,
            "autre processus"
        );
        // Handle d'un fil mort, puis tid absent : refus (condition A).
        init();
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let h = open_thread(0x1F03FF, 0, pid);
        assert_ne!(h, 0);
        unsafe { libc::kill(pid as i32, libc::SIGSTOP) };
        std::thread::sleep(std::time::Duration::from_millis(100));
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(suspend_thread(h), u32::MAX, "fil disparu");
        let mut ctx = vec![0u8; 1232];
        assert_eq!(unsafe { get_thread_context(h, ctx.as_mut_ptr()) }, 0);
        close_handle(h);
        // En root : un processus arrêté d'un autre compte (uid 65534) ne
        // s'ouvre toujours pas, donc aucune lecture n'est faite (condition B).
        if unsafe { libc::getuid() } == 0 {
            use std::os::unix::process::CommandExt;
            let mut other = std::process::Command::new("sleep")
                .arg("30")
                .uid(65534)
                .gid(65534)
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            unsafe { libc::kill(other.id() as i32, libc::SIGSTOP) };
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert_eq!(
                open_thread(0x1F03FF, 0, other.id()),
                0,
                "autre compte, arrêté"
            );
            other.kill().unwrap();
            other.wait().unwrap();
        }
    }

    /// Garde-fou de sécurité de #2024 : le fil d'un processus d'un autre
    /// compte ne s'ouvre jamais, celui du même compte oui.
    #[test]
    fn open_thread_refuse_le_fil_d_un_autre_compte() {
        let status = |uid: u32| {
            format!("Name:\tx\nTgid:\t4242\nPid:\t4243\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n")
        };
        assert_eq!(foreign_thread_owner(&status(1000), 1000, 1), Some(4242));
        assert_eq!(
            foreign_thread_owner(&status(1001), 1000, 1),
            None,
            "autre compte"
        );
        assert_eq!(foreign_thread_owner(&status(0), 1000, 1), None, "root");
        assert_eq!(
            foreign_thread_owner(&status(1000), 1000, 4242),
            None,
            "soi-même"
        );
        assert_eq!(
            foreign_thread_owner("Name:\tx\n", 1000, 1),
            None,
            "illisible"
        );
        // En root (conteneur) : un vrai processus d'un autre compte.
        if unsafe { libc::getuid() } == 0 {
            use std::os::unix::process::CommandExt;
            init();
            let mut child = std::process::Command::new("sleep")
                .arg("30")
                .uid(65534)
                .gid(65534)
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(100));
            assert_eq!(
                open_thread(0x1F03FF, 0, child.id()),
                0,
                "fil d'un autre compte"
            );
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    /// ThreadBasicInformation d'un fil de ce processus : son vrai TEB.
    #[test]
    fn information_de_base_d_un_fil_d_ici_donne_son_teb() {
        use std::sync::atomic::{AtomicBool, AtomicUsize};
        static TEB: AtomicUsize = AtomicUsize::new(0);
        static FIN: AtomicBool = AtomicBool::new(false);
        extern "win64" fn note_teb(_p: usize) -> u32 {
            TEB.store(crate::process::teb(), Ordering::SeqCst);
            while !FIN.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            0
        }
        init();
        let mut tid = 0;
        let h = unsafe { create_thread(0, 0, note_teb as *const () as usize, 0, 0, &mut tid) };
        assert_ne!(h, 0);
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while TEB.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < limite {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (status, teb, pid, t, _) = thread_basic_info(h).unwrap();
        assert_eq!(status, 0x103);
        assert_eq!(pid, std::process::id());
        assert_eq!(t, tid);
        assert_ne!(teb, 0);
        assert_eq!(teb, TEB.load(Ordering::SeqCst));
        FIN.store(true, Ordering::SeqCst);
        assert_eq!(wait_for_single_object(h, 5_000), 0);
        close_handle(h);
    }

    #[test]
    fn create_thread_suspended_attend_resume_thread() {
        init();
        let h = unsafe {
            create_thread(
                0,
                0,
                thread_returns_42 as *const () as usize,
                0,
                4,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(h, 0);
        assert_eq!(wait_for_single_object(h, 0), 258);
        assert_eq!(resume_thread(h), 1);
        assert_eq!(wait_for_single_object(h, 5_000), 0);
        close_handle(h);
    }

    #[test]
    fn create_process_execute_un_processus_local_et_retourne_son_code() {
        let app = std::ffi::CString::new("/bin/sh").unwrap();
        let line = std::ffi::CString::new("sh -c \"exit 42\"").unwrap();
        let startup = StartupInfoA {
            cb: std::mem::size_of::<StartupInfoA>() as u32,
            reserved: std::ptr::null_mut(),
            desktop: std::ptr::null_mut(),
            title: std::ptr::null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_chars: 0,
            y_chars: 0,
            fill_attribute: 0,
            flags: 0,
            show_window: 0,
            reserved2_size: 0,
            reserved2: std::ptr::null_mut(),
            std_input: 0,
            std_output: 0,
            std_error: 0,
        };
        let mut info = ProcessInformation {
            process: 0,
            thread: 0,
            process_id: 0,
            thread_id: 0,
        };
        assert_eq!(
            unsafe {
                create_process_a(
                    app.as_ptr() as *const u8,
                    line.as_ptr() as *const u8,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                    &startup,
                    &mut info,
                )
            },
            1
        );
        assert_eq!(wait_for_single_object(info.process, 5000), 0);
        let mut code = 0;
        assert_eq!(unsafe { get_exit_code_process(info.process, &mut code) }, 1);
        assert_eq!(code, 42);
        assert_eq!(unsafe { get_exit_code_thread(info.thread, &mut code) }, 1);
        assert_eq!(code, 42);
        close_handle(info.thread);
        close_handle(info.process);
    }

    #[test]
    fn create_process_suspended_ne_demarre_quapres_resume_thread() {
        let app = std::ffi::CString::new("/bin/sh").unwrap();
        let line = std::ffi::CString::new("sh -c \"exit 42\"").unwrap();
        let startup = StartupInfoA {
            cb: std::mem::size_of::<StartupInfoA>() as u32,
            reserved: std::ptr::null_mut(),
            desktop: std::ptr::null_mut(),
            title: std::ptr::null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_chars: 0,
            y_chars: 0,
            fill_attribute: 0,
            flags: 0,
            show_window: 0,
            reserved2_size: 0,
            reserved2: std::ptr::null_mut(),
            std_input: 0,
            std_output: 0,
            std_error: 0,
        };
        let mut info = ProcessInformation {
            process: 0,
            thread: 0,
            process_id: 0,
            thread_id: 0,
        };
        assert_eq!(
            unsafe {
                create_process_a(
                    app.as_ptr() as *const u8,
                    line.as_ptr() as *const u8,
                    0,
                    0,
                    0,
                    4,
                    std::ptr::null(),
                    std::ptr::null(),
                    &startup,
                    &mut info,
                )
            },
            1
        );
        assert_eq!(wait_for_single_object(info.process, 0), 258);
        let mut code = 0;
        assert_eq!(unsafe { get_exit_code_process(info.process, &mut code) }, 1);
        assert_eq!(code, 259);
        assert_eq!(resume_thread(info.thread), 1);
        assert_eq!(wait_for_single_object(info.process, 5000), 0);
        assert_eq!(unsafe { get_exit_code_process(info.process, &mut code) }, 1);
        assert_eq!(code, 42);
        close_handle(info.thread);
        close_handle(info.process);
    }

    /// #1042 : une lecture de zéro octet sur un tube attend des données
    /// (libuv guette ainsi stdin) ; tube fermé et vide : ERROR_BROKEN_PIPE.
    #[test]
    fn zero_byte_read_on_a_pipe_waits_for_data() {
        let _teb = crate::process::test_teb();
        let (mut r, mut w) = (0usize, 0usize);
        unsafe {
            assert_eq!(create_pipe(&mut r, &mut w, std::ptr::null(), 0), 1);
        }
        let writer = w;
        let start = std::time::Instant::now();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let mut n = 0u32;
            unsafe { write_file(writer, b"x".as_ptr(), 1, &mut n, 0) };
        });
        let mut buf = [0u8; 4];
        let mut n = 7u32;
        unsafe {
            assert_eq!(read_file(r, buf.as_mut_ptr(), 0, &mut n, 0), 1);
        }
        assert!(
            start.elapsed() >= std::time::Duration::from_millis(250),
            "rendue sans attendre"
        );
        assert_eq!(n, 0);
        t.join().unwrap();
        // Les données sont toujours là pour la vraie lecture.
        unsafe {
            assert_eq!(read_file(r, buf.as_mut_ptr(), 4, &mut n, 0), 1);
        }
        assert_eq!((n, buf[0]), (1, b'x'));
        close_handle(w);
        unsafe {
            assert_eq!(read_file(r, buf.as_mut_ptr(), 0, &mut n, 0), 0);
        }
        assert_eq!(crate::process::last_error(), 109);
        close_handle(r);
    }

    #[test]
    fn create_process_relie_les_tubes_dentree_et_de_sortie_dune_appli_linux() {
        let _teb = crate::process::test_teb();
        let mut out_r = 0usize;
        let mut out_w = 0usize;
        let mut in_r = 0usize;
        let mut in_w = 0usize;
        unsafe {
            assert_eq!(create_pipe(&mut out_r, &mut out_w, std::ptr::null(), 0), 1);
            assert_eq!(create_pipe(&mut in_r, &mut in_w, std::ptr::null(), 0), 1);
        }
        // Copie du bout de lecture, puis fermeture de l'original (comme Python).
        let mut out_copy = 0usize;
        unsafe {
            assert_eq!(
                duplicate_handle(usize::MAX, out_r, usize::MAX, &mut out_copy, 0, 0, 1),
                1
            );
        }
        assert_ne!(out_copy, out_r);
        let line = std::ffi::CString::new(
            "sh -c \"read l; echo \\\"recu:$l:$1\\\"; echo err >&2; exit 7\" x Z:\\etc",
        )
        .unwrap();
        let startup = StartupInfoA {
            cb: std::mem::size_of::<StartupInfoA>() as u32,
            reserved: std::ptr::null_mut(),
            desktop: std::ptr::null_mut(),
            title: std::ptr::null_mut(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            x_chars: 0,
            y_chars: 0,
            fill_attribute: 0,
            flags: 0x100,
            show_window: 0,
            reserved2_size: 0,
            reserved2: std::ptr::null_mut(),
            std_input: in_r,
            std_output: out_w,
            std_error: out_w,
        };
        let mut info = ProcessInformation {
            process: 0,
            thread: 0,
            process_id: 0,
            thread_id: 0,
        };
        let ok = unsafe {
            create_process_a(
                std::ptr::null(),
                line.as_ptr() as *const u8,
                0,
                0,
                1,
                0x0800_0000 | 0x20,
                std::ptr::null(),
                std::ptr::null(),
                &startup,
                &mut info,
            )
        };
        assert_eq!(ok, 1, "erreur {}", get_last_error());
        close_handle(in_r);
        close_handle(out_w);
        let mut n = 0u32;
        let msg = b"bonjour\n";
        unsafe {
            assert_eq!(
                write_file(in_w, msg.as_ptr(), msg.len() as u32, &mut n, 0),
                1
            );
        }
        close_handle(in_w);
        assert_eq!(wait_for_single_object(info.process, 5000), 0);
        let mut code = 0;
        assert_eq!(unsafe { get_exit_code_process(info.process, &mut code) }, 1);
        assert_eq!(code, 7);
        let mut avail = 0u32;
        unsafe {
            assert_eq!(
                peek_named_pipe(
                    out_copy,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut avail,
                    std::ptr::null_mut()
                ),
                1
            );
        }
        assert!(avail > 0);
        let mut all = Vec::new();
        let mut buf = [0u8; 64];
        loop {
            let mut got = 0u32;
            let r = unsafe { read_file(out_copy, buf.as_mut_ptr(), 64, &mut got, 0) };
            if r == 0 {
                assert_eq!(get_last_error(), 109);
                break;
            }
            all.extend_from_slice(&buf[..got as usize]);
        }
        // Le chemin Windows `Z:\etc` est arrivé en `/etc` dans l'appli Linux.
        assert_eq!(String::from_utf8(all).unwrap(), "recu:bonjour:/etc\nerr\n");
        close_handle(out_copy);
        close_handle(info.thread);
        close_handle(info.process);
    }

    #[test]
    fn create_process_lit_les_blocs_denvironnement_ansi_et_unicode() {
        let ansi = b"PATH=/bin\0WINLUX_CHILD=ansi\0\0";
        let parsed = unsafe { parse_environment_block(ansi.as_ptr() as *const c_void, false) }
            .unwrap()
            .unwrap();
        assert!(parsed.iter().any(|(k, v)| k == "PATH" && v == "/bin"));
        assert!(parsed
            .iter()
            .any(|(k, v)| k == "WINLUX_CHILD" && v == "ansi"));
        let wide: Vec<u16> = "PATH=/bin\0WINLUX_CHILD=unicode\0\0"
            .encode_utf16()
            .collect();
        let parsed = unsafe { parse_environment_block(wide.as_ptr() as *const c_void, true) }
            .unwrap()
            .unwrap();
        assert!(parsed.iter().any(|(k, v)| k == "PATH" && v == "/bin"));
        assert!(parsed
            .iter()
            .any(|(k, v)| k == "WINLUX_CHILD" && v == "unicode"));
        assert!(
            unsafe { parse_environment_block(b"BAD\0\0".as_ptr() as *const c_void, false) }
                .unwrap()
                .unwrap()
                .is_empty()
        );
    }

    /// #2988 : seuls les trois premiers caractères du préfixe sont gardés
    /// (Learn, GetTempFileNameW) ; un préfixe long ou accentué n'est pas
    /// refusé, un préfixe vide reste permis.
    #[test]
    fn prefixe_de_fichier_temporaire_tronque_2988() {
        let d = std::env::temp_dir().join(format!("winlux-2988-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let dir = crate::paths::to_windows(&d);
        let nom = |p: &str| {
            let (path, id) = super::get_temp_file_name(&dir, p, 0).unwrap();
            assert_ne!(id, 0);
            let f = crate::paths::to_linux(&path);
            assert!(f.is_file(), "{path}");
            f.file_name().unwrap().to_string_lossy().into_owned()
        };
        let long = nom("setup");
        println!("préfixe long : {long}");
        assert!(
            long.starts_with("set") && !long.starts_with("setu"),
            "{long}"
        );
        let accents = nom("éèàù");
        println!("préfixe accentué : {accents}");
        assert!(
            accents.starts_with("éèà") && !accents.starts_with("éèàù"),
            "{accents}"
        );
        let vide = nom("");
        assert!(vide.ends_with(".tmp"), "{vide}");
        assert_eq!(super::get_temp_file_name(&dir, "a\\b", 0), Err(87));
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Tests de l'audit kernel32/ntdll (#211) : threads, handles, mémoire
/// globale, SList, SRW, InitOnce, horodatages, locale et chemins de module.
#[cfg(test)]
mod audit_tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    extern "win64" fn thread_records_its_id_then_exits(param: usize) -> u32 {
        unsafe {
            *(param as *mut u32) = get_current_thread_id();
        }
        super::super::kernel32_misc::exit_thread(7)
    }

    #[test]
    fn fichier_supprime_a_la_fermeture_et_create_new_sur_existant() {
        // #1252 : Sumatra PDF portable teste son dossier avec CREATE_NEW et
        // FILE_FLAG_DELETE_ON_CLOSE ; le fichier doit disparaître à la
        // fermeture, et un CREATE_NEW sur un fichier existant rend 80.
        init();
        crate::process::init_thread();
        let path = format!(
            "Z:\\tmp\\winlux-delete-on-close-{}-{}.tmp",
            std::process::id(),
            next_handle()
        );
        let host = crate::paths::to_linux(&path);
        let c = std::ffi::CString::new(path).unwrap();
        let open = |flags: u32| unsafe {
            create_file_a(c.as_ptr() as *const u8, 0xC000_0000, 0, 0, 1, flags, 0)
        };
        let h = open(0x0400_0080);
        assert_ne!(h, usize::MAX);
        assert!(host.exists(), "visible tant que le handle est ouvert");
        assert_eq!(close_handle(h), 1);
        assert!(!host.exists(), "supprimé à la fermeture du handle");
        let h = open(0x80);
        assert_ne!(h, usize::MAX);
        assert_eq!(close_handle(h), 1);
        assert_eq!(open(0x80), usize::MAX);
        assert_eq!(crate::process::last_error(), 80, "ERROR_FILE_EXISTS");
        let _ = std::fs::remove_file(host);
    }

    #[test]
    fn create_thread_rend_l_id_du_thread_et_exit_thread_signale_le_handle() {
        init();
        let mut seen = 0u32;
        let mut tid = 0u32;
        let h = unsafe {
            create_thread(
                0,
                0,
                thread_records_its_id_then_exits as *const () as usize,
                &mut seen as *mut u32 as usize,
                0,
                &mut tid,
            )
        };
        assert_ne!(h, 0);
        assert_ne!(tid, 0);
        // ExitThread signale le handle : WaitForSingleObject rend la main…
        assert_eq!(wait_for_single_object(h, 5_000), 0);
        // … GetExitCodeThread lit le code passé à ExitThread…
        let mut code = 0;
        assert_eq!(unsafe { get_exit_code_thread(h, &mut code) }, 1);
        assert_eq!(code, 7);
        // … et l'id rendu par CreateThread est celui de GetCurrentThreadId.
        assert_eq!(seen, tid);
        assert_eq!(close_handle(h), 1);
    }

    /// #2537 : OVERLAPPED x86 (20 octets : Internal, InternalHigh, Offset à
    /// +8, OffsetHigh à +12, hEvent à +16). Une écriture positionnée sur un
    /// handle synchrone (base::File::Write de Chromium, Google Update) doit
    /// écrire à Offset et remplir les champs de 4 octets ; lu à la
    /// disposition x64, Offset tombait sur hEvent et l'octet suivant.
    /// Vérifié dans un processus neuf (ce test relancé seul), le seul où le
    /// drapeau « programme x86 » peut être levé.
    #[test]
    fn overlapped_x86_ecriture_positionnee() {
        const ENFANT: &str = "WINLUX_TEST_OVERLAPPED_X86";
        let dir = std::env::temp_dir().join(format!("winlux-ov86-{}", std::process::id()));
        if std::env::var_os(ENFANT).is_some() {
            crate::wow32::force_active_for_test();
            let p = std::path::PathBuf::from(std::env::var_os(ENFANT).unwrap());
            let f = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(true)
                .open(&p)
                .unwrap();
            let h = insert_file(f);
            // Bloc x86, aligné sur 4 octets seulement ; après hEvent, des
            // octets non nuls qu'une lecture x64 prendrait pour OffsetHigh.
            let mut bloc = [0u32; 8];
            bloc[2] = 3; // Offset
            bloc[3] = 0; // OffsetHigh
            bloc[4] = 0; // hEvent
            bloc[5] = 0xdead_beef;
            let ov = bloc.as_mut_ptr() as usize + 4;
            let ov = ov - ov % 4;
            unsafe {
                std::ptr::copy(bloc.as_ptr(), ov as *mut u32, 6);
                let mut ecrit = 0u32;
                let r = write_file(h, b"abc".as_ptr(), 3, &mut ecrit, ov);
                assert_eq!(r, 1);
                assert_eq!(ecrit, 3);
                assert_eq!(ov_get(ov), (0, 3), "Internal et InternalHigh sur 4 octets");
                assert_eq!(*((ov + 16) as *const u32), 0, "hEvent intact");
            }
            close_handle(h);
            assert_eq!(std::fs::read(&p).unwrap(), b"\0\0\0abc");
            unsafe { libc::_exit(0) };
        }
        std::fs::create_dir_all(&dir).unwrap();
        let fichier = dir.join("ecrit.bin");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "dlls::kernel32::audit_tests::overlapped_x86_ecriture_positionnee",
                "--test-threads=1",
                "--nocapture",
            ])
            .env(ENFANT, &fichier)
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
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(status.code(), Some(0), "écriture x86 positionnée");
    }

    /// Offset d'un OVERLAPPED aux deux dispositions (#2537).
    #[test]
    fn overlapped_decalages_x86_et_x64() {
        let ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 0x1234,
            offset_high: 1,
            event: 0,
        };
        assert_eq!(
            unsafe { ov_offset(&ov as *const Overlapped as usize) },
            0x1_0000_1234
        );
    }

    #[test]
    fn duplicate_handle_copie_un_objet_de_synchronisation() {
        init();
        let event = unsafe { create_event_a(0, 1, 0, std::ptr::null()) };
        let mut copy = 0usize;
        assert_eq!(
            unsafe { duplicate_handle(usize::MAX, event, usize::MAX, &mut copy, 0, 0, 2) },
            1
        );
        assert_ne!(copy, 0);
        assert_ne!(copy, event);
        // Même objet : signaler la copie réveille l'original.
        assert_eq!(set_event(copy), 1);
        assert_eq!(wait_for_single_object(event, 0), 0);
        // Fermer la copie ne ferme pas l'original.
        assert_eq!(close_handle(copy), 1);
        assert_eq!(reset_event(event), 1);
        assert_eq!(wait_for_single_object(event, 0), 258);
        // DUPLICATE_CLOSE_SOURCE ferme l'original, la copie survit.
        let mut second = 0usize;
        assert_eq!(
            unsafe { duplicate_handle(usize::MAX, event, usize::MAX, &mut second, 0, 0, 1) },
            1
        );
        assert_eq!(close_handle(event), 0);
        assert_eq!(set_event(second), 1);
        assert_eq!(close_handle(second), 1);
        // Handle inconnu : échec ERROR_INVALID_HANDLE.
        crate::process::init_thread();
        let mut none = 1usize;
        assert_eq!(
            unsafe { duplicate_handle(usize::MAX, 0xdead_0000, usize::MAX, &mut none, 0, 0, 0) },
            0
        );
        assert_eq!(none, 0);
        assert_eq!(crate::process::last_error(), 6);
    }

    /// Engagement et protection avec le modificateur CFG 0x40000000, comme
    /// V8 sur son espace de code (#421) : accepté, et la protection gardée
    /// est celle de base.
    #[test]
    fn drapeau_cfg_accepte_par_virtual_alloc_et_virtual_protect() {
        init();
        crate::process::init_thread();
        unsafe {
            let base = virtual_alloc(std::ptr::null_mut(), 0x40000, 0x2000, 0x01);
            assert!(!base.is_null());
            let p = (base as usize + 0x3000) as *mut c_void;
            let r = virtual_alloc(p, 0x3c000 - 0x3000, 0x1000, 0x4000_0040);
            assert_eq!(r, p, "erreur {}", crate::process::last_error());
            let mut ancien = 0u32;
            assert_ne!(virtual_protect(p, 0x1000, 0x4000_0020, &mut ancien), 0);
            assert_eq!(ancien, 0x40);
            assert_ne!(virtual_protect(p, 0x1000, 0x04, &mut ancien), 0);
            assert_eq!(ancien, 0x20);
            // Un drapeau inconnu reste refusé.
            assert!(virtual_alloc(p, 0x1000, 0x1000, 0x1000_0004).is_null());
            assert_eq!(crate::process::last_error(), 87);
            assert_ne!(virtual_free(base, 0, 0x8000), 0);
        }
    }

    /// VirtualAlloc(NULL, 1 Mio, MEM_RESERVE | MEM_TOP_DOWN) réussit, comme
    /// sous Windows (#422), avec ou sans MEM_COMMIT.
    #[test]
    fn mem_top_down_accepte() {
        init();
        crate::process::init_thread();
        unsafe {
            let a = virtual_alloc(std::ptr::null_mut(), 0x10_0000, 0x10_2000, 0x04);
            assert!(!a.is_null(), "erreur {}", crate::process::last_error());
            assert_eq!(a as usize % 0x10000, 0);
            let b = virtual_alloc(std::ptr::null_mut(), 0x1000, 0x10_3000, 0x04);
            assert!(!b.is_null());
            *(b as *mut u8) = 7;
            // Seul, sans réservation ni engagement : refusé comme avant.
            assert!(virtual_alloc(std::ptr::null_mut(), 0x1000, 0x10_0000, 0x04).is_null());
            assert_eq!(crate::process::last_error(), 87);
            assert_ne!(virtual_free(a, 0, 0x8000), 0);
            assert_ne!(virtual_free(b, 0, 0x8000), 0);
        }
    }

    /// Mémoire résidente du processus, en kio (VmRSS).
    fn vm_rss_kio() -> u64 {
        std::fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find_map(|l| l.strip_prefix("VmRSS:"))
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap()
    }

    /// Un gros bloc demandé nul (HeapAlloc avec HEAP_ZERO_MEMORY, GlobalAlloc)
    /// est rendu nul sans que toutes ses pages soient écrites : ni 4 Gio
    /// engagés, ni plusieurs secondes de remplissage.
    #[test]
    fn gros_bloc_nul_sans_toucher_toutes_ses_pages() {
        init();
        const TAILLE: usize = 1 << 30;
        let avant = vm_rss_kio();
        unsafe {
            let p = heap_alloc(0, 8, TAILLE) as *const u8;
            assert!(!p.is_null());
            assert_eq!(*p, 0);
            assert_eq!(*p.add(TAILLE - 1), 0);
            assert!(
                vm_rss_kio() < avant + 256 * 1024,
                "HeapAlloc a touché le bloc"
            );
            assert_ne!(heap_free(0, 0, p as *mut c_void), 0);
        }
        let avant = vm_rss_kio();
        let h = global_alloc(0, TAILLE);
        assert_ne!(h, 0);
        unsafe {
            assert_eq!(*(h as *const u8), 0);
            assert_eq!(*(h as *const u8).add(TAILLE - 1), 0);
        }
        assert!(
            vm_rss_kio() < avant + 256 * 1024,
            "GlobalAlloc a touché le bloc"
        );
        assert_eq!(global_size(h), TAILLE);
        assert_eq!(global_free(h), 0);
    }

    #[test]
    fn global_alloc_fixe_rend_un_pointeur_direct() {
        init();
        // GMEM_FIXED : le handle est le pointeur, GlobalLock le rend tel quel.
        let fixed = global_alloc(0x40, 16);
        assert_ne!(fixed, 0);
        assert_eq!(global_lock(fixed) as usize, fixed);
        unsafe {
            *(fixed as *mut u8) = 0x5a;
        }
        assert_eq!(global_size(fixed), 16);
        let grown = global_realloc(fixed, 4096, 0);
        assert_ne!(grown, 0);
        assert_eq!(global_lock(grown) as usize, grown);
        assert_eq!(unsafe { *(grown as *const u8) }, 0x5a);
        assert_eq!(global_size(grown), 4096);
        assert_eq!(global_free(grown), 0);
        // GMEM_MOVEABLE : handle opaque, distinct du pointeur verrouillé.
        let moveable = global_alloc(0x42, 8);
        assert_ne!(moveable, 0);
        let p = global_lock(moveable) as usize;
        assert_ne!(p, moveable);
        assert_eq!(global_unlock(moveable), 0);
        assert_eq!(global_free(moveable), 0);
        // Un bloc fixe de taille nulle garde un handle unique.
        let a = global_alloc(0, 0);
        let b = global_alloc(0, 0);
        assert_ne!(a, b);
        assert_eq!(global_free(a), 0);
        assert_eq!(global_free(b), 0);
    }

    #[test]
    fn slist_empile_depile_et_vide_sous_verrou() {
        #[repr(C, align(16))]
        struct Entry {
            next: usize,
            value: u32,
        }
        #[repr(C, align(16))]
        struct Head([u8; 16]);
        let mut head = Head([0; 16]);
        let mut entries = [
            Entry { next: 0, value: 1 },
            Entry { next: 0, value: 2 },
            Entry { next: 0, value: 3 },
        ];
        let h = &mut head as *mut Head as usize;
        unsafe {
            initialize_slist_head(h);
            assert_eq!(query_depth_slist(h), 0);
            for e in entries.iter_mut() {
                interlocked_push_entry_slist(h, e as *mut Entry as usize);
            }
            assert_eq!(query_depth_slist(h), 3);
            // Même table que ntdll : RtlQueryDepthSList voit la même pile.
            assert_eq!(
                super::super::ntdll::rtl_query_depth_slist(h as *const u8),
                3
            );
            let top = interlocked_pop_entry_slist(h) as *const Entry;
            assert_eq!((*top).value, 3);
            assert_eq!(query_depth_slist(h), 2);
            let first = interlocked_flush_slist(h) as *const Entry;
            assert_eq!((*first).value, 2);
            assert_eq!(((*first).next as *const Entry).read().value, 1);
            assert_eq!(query_depth_slist(h), 0);
            assert_eq!(interlocked_pop_entry_slist(h), 0);
        }
    }

    /// L'état d'un verrou SRW vit dans son mot : remis à zéro (SRWLOCK_INIT,
    /// mémoire réutilisée), il est libre, même s'il était pris ; un verrou
    /// pris en lecture accepte d'autres lecteurs mais pas d'écrivain.
    #[test]
    fn srw_etat_dans_le_mot() {
        let lock_word = Box::leak(Box::new(0usize)) as *mut usize as usize;
        acquire_srw_lock_exclusive(lock_word);
        assert_ne!(unsafe { *(lock_word as *const usize) }, 0);
        unsafe { *(lock_word as *mut usize) = 0 };
        acquire_srw_lock_shared(lock_word);
        assert_eq!(try_acquire_srw_lock_shared(lock_word), 1);
        assert_eq!(try_acquire_srw_lock_exclusive(lock_word), 0);
        release_srw_lock_shared(lock_word);
        release_srw_lock_shared(lock_word);
        assert_eq!(unsafe { *(lock_word as *const usize) }, 0);
        assert_eq!(try_acquire_srw_lock_exclusive(lock_word), 1);
        release_srw_lock_exclusive(lock_word);
        // Écrivain qui attend des lecteurs, puis lecteurs qui attendent
        // l'écrivain : tout le monde finit par passer.
        acquire_srw_lock_shared(lock_word);
        let writer = std::thread::spawn(move || {
            acquire_srw_lock_exclusive(lock_word);
            release_srw_lock_exclusive(lock_word);
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        release_srw_lock_shared(lock_word);
        writer.join().unwrap();
        let readers: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(move || {
                    for _ in 0..1000 {
                        acquire_srw_lock_shared(lock_word);
                        release_srw_lock_shared(lock_word);
                        acquire_srw_lock_exclusive(lock_word);
                        release_srw_lock_exclusive(lock_word);
                    }
                })
            })
            .collect();
        for r in readers {
            r.join().unwrap();
        }
        assert_eq!(unsafe { *(lock_word as *const usize) } & !2, 0);
    }

    #[test]
    fn srw_lock_bloque_un_second_thread_sans_spin() {
        static ORDER: AtomicU32 = AtomicU32::new(0);
        let lock_word = Box::leak(Box::new(0usize)) as *mut usize as usize;
        initialize_srw_lock(lock_word);
        acquire_srw_lock_exclusive(lock_word);
        assert_eq!(try_acquire_srw_lock_exclusive(lock_word), 0);
        assert_eq!(try_acquire_srw_lock_shared(lock_word), 0);
        let waiter = std::thread::spawn(move || {
            // Le ntdll Rtl* partage le même état que kernel32.
            unsafe {
                super::super::ntdll::rtl_acquire_srw_lock_exclusive(
                    lock_word as *mut std::ffi::c_void,
                )
            };
            let seen = ORDER.fetch_add(1, Ordering::SeqCst);
            release_srw_lock_exclusive(lock_word);
            seen
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        // Le second thread n'a pas pu entrer tant que le verrou était tenu.
        assert_eq!(ORDER.load(Ordering::SeqCst), 0);
        ORDER.fetch_add(1, Ordering::SeqCst);
        release_srw_lock_exclusive(lock_word);
        assert_eq!(waiter.join().unwrap(), 1);
        // Deux lecteurs entrent ensemble ; un écrivain attend qu'ils sortent.
        acquire_srw_lock_shared(lock_word);
        assert_eq!(try_acquire_srw_lock_shared(lock_word), 1);
        assert_eq!(try_acquire_srw_lock_exclusive(lock_word), 0);
        release_srw_lock_shared(lock_word);
        release_srw_lock_shared(lock_word);
        assert_eq!(try_acquire_srw_lock_exclusive(lock_word), 1);
        release_srw_lock_exclusive(lock_word);
    }

    static INIT_ONCE_RUNS: AtomicUsize = AtomicUsize::new(0);
    extern "win64" fn init_once_callback(_once: usize, param: usize, context: *mut usize) -> i32 {
        INIT_ONCE_RUNS.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(50));
        unsafe {
            *context = param;
        }
        1
    }

    #[test]
    fn init_once_execute_once_n_initialise_qu_une_fois_sous_concurrence() {
        let once = Box::leak(Box::new(0usize)) as *mut usize as usize;
        init_once_initialize(once);
        let threads: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(move || {
                    let mut context = 0usize;
                    let ok = unsafe {
                        init_once_execute_once(
                            once,
                            init_once_callback as *const () as usize,
                            0x1230,
                            &mut context,
                        )
                    };
                    (ok, context)
                })
            })
            .collect();
        for t in threads {
            // Tous reçoivent le contexte produit par l'unique initialisation.
            assert_eq!(t.join().unwrap(), (1, 0x1230));
        }
        assert_eq!(INIT_ONCE_RUNS.load(Ordering::SeqCst), 1);
        // Le mot garde l'état « terminé » et le contexte.
        let mut pending = 1;
        let mut context = 0usize;
        assert_eq!(
            init_once_begin_initialize(once, 1, &mut pending, &mut context),
            1
        );
        assert_eq!((pending, context), (0, 0x1230));
    }

    #[test]
    fn system_time_et_file_time_font_l_aller_retour() {
        use crate::intl::api::{file_time_to_system_time, system_time_to_file_time};
        let dates = [
            (1601, 1, 1, 0, 0, 0, 0, 1u16),    // origine FILETIME, lundi
            (1970, 1, 1, 0, 0, 0, 0, 4),       // origine Unix, jeudi
            (2000, 2, 29, 12, 30, 45, 500, 2), // bissextile (divisible par 400)
            (2024, 2, 29, 23, 59, 59, 999, 4), // bissextile
            (2026, 11, 1, 9, 15, 0, 0, 0),     // date de l'audit, dimanche
            (2100, 3, 1, 0, 0, 0, 0, 1),       // 2100 n'est pas bissextile
        ];
        for (year, month, day, hour, minute, second, millis, weekday) in dates {
            let st = crate::intl::tz::SystemTime {
                year,
                month,
                day_of_week: 0,
                day,
                hour,
                minute,
                second,
                millis,
            };
            let mut ft = 0i64;
            assert_eq!(unsafe { system_time_to_file_time(&st, &mut ft) }, 1);
            let mut back = crate::intl::tz::SystemTime::default();
            assert_eq!(unsafe { file_time_to_system_time(&ft, &mut back) }, 1);
            assert_eq!(
                (
                    back.year,
                    back.month,
                    back.day,
                    back.hour,
                    back.minute,
                    back.second,
                    back.millis,
                    back.day_of_week
                ),
                (year, month, day, hour, minute, second, millis, weekday),
                "{year}-{month:02}-{day:02}"
            );
        }
        // Valeurs de référence : 1970-01-01 = 116444736000000000 ;
        // 2026-11-01 09:15:00 UTC = 1793524500 s depuis 1970.
        let unix = crate::intl::tz::SystemTime {
            year: 1970,
            month: 1,
            day: 1,
            ..Default::default()
        };
        let mut ft = 0i64;
        assert_eq!(unsafe { system_time_to_file_time(&unix, &mut ft) }, 1);
        assert_eq!(ft, 116_444_736_000_000_000);
        let audit = crate::intl::tz::SystemTime {
            year: 2026,
            month: 11,
            day: 1,
            hour: 9,
            minute: 15,
            ..Default::default()
        };
        assert_eq!(unsafe { system_time_to_file_time(&audit, &mut ft) }, 1);
        assert_eq!(ft, 116_444_736_000_000_000 + 1_793_524_500 * 10_000_000);
        // 29 février d'une année non bissextile : refusé.
        let bad = crate::intl::tz::SystemTime {
            year: 2023,
            month: 2,
            day: 29,
            ..Default::default()
        };
        assert_eq!(unsafe { system_time_to_file_time(&bad, &mut ft) }, 0);
    }

    #[test]
    fn get_locale_info_w_garde_le_dernier_caractere() {
        let _teb = crate::process::test_teb();
        const LOCALE_SENGLISHLANGUAGENAME: u32 = 0x1001;
        unsafe {
            let need = super::super::nls::get_locale_info_w(
                0x0409,
                LOCALE_SENGLISHLANGUAGENAME,
                std::ptr::null_mut(),
                0,
            );
            assert_eq!(need, 8); // "English" + NUL
            let mut buf = [0xffffu16; 8];
            assert_eq!(
                super::super::nls::get_locale_info_w(
                    0x0409,
                    LOCALE_SENGLISHLANGUAGENAME,
                    buf.as_mut_ptr(),
                    buf.len() as i32
                ),
                8
            );
            assert_eq!(String::from_utf16(&buf[..7]).unwrap(), "English");
            assert_eq!(buf[7], 0);
            // Un caractère de moins : refus, pas de troncature silencieuse.
            let mut short = [0xffffu16; 7];
            assert_eq!(
                super::super::nls::get_locale_info_w(
                    0x0409,
                    LOCALE_SENGLISHLANGUAGENAME,
                    short.as_mut_ptr(),
                    short.len() as i32
                ),
                0
            );
            assert_eq!(crate::process::last_error(), 122);
        }
    }

    #[test]
    fn get_module_file_name_a_tronque_et_signale_le_tampon_insuffisant() {
        let _teb = crate::process::test_teb();
        let image: &'static mut [u8] = Box::leak(vec![0u8; 8192].into_boxed_slice());
        let base = image.as_ptr() as usize;
        let module = crate::loader::Module {
            name: "winlux-audit-trunc.dll".into(),
            path: "/tmp/winlux-audit-trunc.dll".into(),
            base,
            size: image.len(),
            pe: crate::pe::PeImage {
                characteristics: 0,
                entry_rva: 0,
                image_base: 0,
                section_alignment: 0x1000,
                size_of_image: image.len() as u32,
                size_of_headers: 0,
                subsystem: 3,
                dll_characteristics: 0,
                stack_reserve: 0,
                stack_commit: 0,
                dirs: vec![crate::pe::DataDir::default(); 16],
                sections: vec![],
                il_only32: false,
                x86: false,
            },
            tls: None,
            initialized: true,
            refcount: 1,
        };
        crate::loader::MODULES.lock().unwrap().push(module);
        let expected = "Z:\\tmp\\winlux-audit-trunc.dll";
        unsafe {
            let mut full = [0u8; 64];
            let n = get_module_file_name_a(base, full.as_mut_ptr(), full.len() as u32);
            assert_eq!(n as usize, expected.len());
            assert_eq!(std::str::from_utf8(&full[..n as usize]).unwrap(), expected);
            // Tampon trop petit : nSize renvoyé, chaîne tronquée terminée,
            // ERROR_INSUFFICIENT_BUFFER.
            let mut small = [0xaau8; 10];
            crate::process::set_last_error(0);
            assert_eq!(get_module_file_name_a(base, small.as_mut_ptr(), 10), 10);
            assert_eq!(crate::process::last_error(), 122);
            assert_eq!(&small[..9], &expected.as_bytes()[..9]);
            assert_eq!(small[9], 0);
            // Idem en large.
            let mut small_w = [0xaaaau16; 6];
            assert_eq!(get_module_file_name_w(base, small_w.as_mut_ptr(), 6), 6);
            assert_eq!(crate::process::last_error(), 122);
            assert_eq!(String::from_utf16(&small_w[..5]).unwrap(), "Z:\\tm");
            assert_eq!(small_w[5], 0);
        }
        crate::loader::remove_module(base);
    }

    #[test]
    fn read_file_avec_overlapped_est_synchrone_sans_file_flag_overlapped() {
        init();
        crate::process::init_thread();
        let path = format!(
            "Z:\\tmp\\winlux-sync-ov-{}-{}.bin",
            std::process::id(),
            next_handle()
        );
        let c = std::ffi::CString::new(path).unwrap();
        let h = unsafe { create_file_a(c.as_ptr() as *const u8, 0xC0000000, 7, 0, 2, 0, 0) };
        assert_ne!(h, usize::MAX);
        let mut ov = Overlapped {
            internal: 0,
            internal_high: 0,
            offset: 4,
            offset_high: 0,
            event: 0,
        };
        let mut done = 0;
        // Écriture à l'offset 4 de l'OVERLAPPED, terminée au retour.
        assert_eq!(
            unsafe {
                write_file(
                    h,
                    b"sync".as_ptr(),
                    4,
                    &mut done,
                    &mut ov as *mut _ as usize,
                )
            },
            1
        );
        assert_eq!(done, 4);
        assert_eq!(ov.internal, 0);
        let mut out = [0u8; 4];
        ov.offset = 4;
        assert_eq!(
            unsafe {
                read_file(
                    h,
                    out.as_mut_ptr(),
                    4,
                    &mut done,
                    &mut ov as *mut _ as usize,
                )
            },
            1
        );
        assert_eq!((&out, done), (b"sync", 4));
        assert_eq!(unsafe { get_file_size(h, std::ptr::null_mut()) }, 8);
        assert_eq!(close_handle(h), 1);
        assert_eq!(unsafe { delete_file_a(c.as_ptr() as *const u8) }, 1);
    }

    #[test]
    fn get_file_type_distingue_disque_tube_et_caractere() {
        init();
        let mut r = 0usize;
        let mut w = 0usize;
        assert_eq!(
            unsafe { create_pipe(&mut r, &mut w, std::ptr::null(), 0) },
            1
        );
        assert_eq!(get_file_type(r), 3);
        close_handle(r);
        close_handle(w);
        let dev = std::ffi::CString::new("Z:\\dev\\null").unwrap();
        let h = unsafe { create_file_a(dev.as_ptr() as *const u8, 0x80000000, 7, 0, 3, 0, 0) };
        assert_ne!(h, usize::MAX);
        assert_eq!(get_file_type(h), 2);
        close_handle(h);
        let path = format!("Z:\\tmp\\winlux-ftype-{}.bin", std::process::id());
        let c = std::ffi::CString::new(path).unwrap();
        let h = unsafe { create_file_a(c.as_ptr() as *const u8, 0xC0000000, 7, 0, 2, 0, 0) };
        assert_eq!(get_file_type(h), 1);
        close_handle(h);
        unsafe { delete_file_a(c.as_ptr() as *const u8) };
    }

    #[test]
    fn position_negative_rend_error_negative_seek() {
        // #1439 : sonde à -1 depuis la fin d'un fichier vide (CRT de Steam).
        init();
        let _teb = crate::process::test_teb();
        let path = format!("Z:\\tmp\\winlux-negseek-{}.bin", std::process::id());
        let c = std::ffi::CString::new(path).unwrap();
        let h = unsafe { create_file_a(c.as_ptr() as *const u8, 0xC0000000, 7, 0, 2, 0x80, 0) };
        assert_ne!(h, usize::MAX);
        let mut pos = 7i64;
        assert_eq!(unsafe { set_file_pointer_ex(h, -1, &mut pos, 2) }, 0);
        assert_eq!(crate::process::last_error(), 131);
        assert_eq!(unsafe { set_file_pointer_ex(h, -1, &mut pos, 0) }, 0);
        assert_eq!(crate::process::last_error(), 131);
        assert_eq!(
            unsafe { set_file_pointer(h, -1, std::ptr::null_mut(), 1) },
            u32::MAX
        );
        assert_eq!(crate::process::last_error(), 131);
        assert_eq!(unsafe { set_file_pointer_ex(h, 0, &mut pos, 2) }, 1);
        assert_eq!(pos, 0);
        close_handle(h);
        unsafe { delete_file_a(c.as_ptr() as *const u8) };
    }

    #[test]
    fn waitable_timer_est_attendable_et_annulable() {
        init();
        let h = unsafe { create_waitable_timer_a(0, 1, std::ptr::null()) };
        assert_ne!(h, 0);
        let due = -200_000i64; // 20 ms
        assert_eq!(unsafe { set_waitable_timer(h, &due, 0, 0, 0, 0) }, 1);
        assert_eq!(wait_for_single_object(h, 0), 258);
        assert_eq!(wait_for_single_object(h, 5_000), 0);
        let periodic = unsafe { create_waitable_timer_a(0, 0, std::ptr::null()) };
        assert_eq!(
            unsafe { set_waitable_timer(periodic, &due, 20, 0, 0, 0) },
            1
        );
        assert_eq!(wait_for_single_object(periodic, 5_000), 0);
        assert_eq!(wait_for_single_object(periodic, 5_000), 0);
        assert_eq!(cancel_waitable_timer(periodic), 1);
        assert_eq!(close_handle(periodic), 1);
        assert_eq!(close_handle(h), 1);
        assert_eq!(cancel_waitable_timer(h), 0);
    }

    /// Racine NULL : volume du dossier courant (extracteur IExpress des
    /// vcredist 2005), en A comme en W.
    #[test]
    fn volume_information_racine_nulle() {
        let _teb = crate::process::test_teb();
        let mut serial = 0u32;
        let mut fs_a = [0u8; 32];
        let mut fs_w = [0u16; 32];
        unsafe {
            assert_eq!(
                get_volume_information_a(
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                    &mut serial,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    fs_a.as_mut_ptr(),
                    32
                ),
                1
            );
            assert_ne!(serial, 0);
            assert_eq!(crate::dlls::cstr(fs_a.as_ptr()), "WINLUXFS");
            assert_eq!(
                get_volume_information_w(
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    fs_w.as_mut_ptr(),
                    32
                ),
                1
            );
        }
    }

    #[test]
    fn format_message_from_string_sans_arguments_copie_les_insertions() {
        let _teb = crate::process::test_teb();
        use super::super::kernel32_misc::format_message_a;
        let template = b"Fichier %1 : %2!d! octets%n%%%0ignore\0";
        let mut out = [0u8; 64];
        // Sans arguments : %1 et %2!d! restent tels quels, pas de plantage.
        let n = unsafe {
            format_message_a(
                0x400,
                template.as_ptr() as usize,
                0,
                0,
                out.as_mut_ptr(),
                64,
                0,
            )
        };
        assert_eq!(
            std::str::from_utf8(&out[..n as usize]).unwrap(),
            "Fichier %1 : %2!d! octets\r\n%"
        );
        let name = b"a.txt\0";
        let args: [usize; 2] = [name.as_ptr() as usize, 42];
        let n = unsafe {
            format_message_a(
                0x400 | 0x2000,
                template.as_ptr() as usize,
                0,
                0,
                out.as_mut_ptr(),
                64,
                args.as_ptr() as usize,
            )
        };
        assert_eq!(
            std::str::from_utf8(&out[..n as usize]).unwrap(),
            "Fichier a.txt : 42 octets\r\n%"
        );
    }
}

#[cfg(test)]
mod surveillance_de_dossiers {
    use super::*;
    use crate::dlls::dirwatch::{decode, FILE_ACTION_ADDED};
    use std::sync::atomic::AtomicU32;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("winlux-rdcw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn later(path: std::path::PathBuf) {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            std::fs::write(path, b"x").unwrap();
        });
    }

    #[test]
    fn synchrone_puis_overlapped_avec_evenement() {
        let dir = temp("sync");
        let h = insert_file(File::open(&dir).unwrap());
        let mut buffer = vec![0u8; 4096];
        let mut bytes = 0u32;
        later(dir.join("un.txt"));
        let ok = unsafe {
            read_directory_changes_w(
                h,
                buffer.as_mut_ptr() as *mut c_void,
                4096,
                0,
                0x1,
                &mut bytes,
                0,
                0,
            )
        };
        assert_eq!(ok, 1);
        let changes = decode(&buffer[..bytes as usize]);
        assert_eq!(changes[0].action, FILE_ACTION_ADDED);
        assert_eq!(changes[0].name, "un.txt");
        // OVERLAPPED + événement : l'appel rend la main tout de suite.
        let event = unsafe { create_event_a(0, 1, 0, std::ptr::null()) };
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        ov.event = event;
        let ok = unsafe {
            read_directory_changes_w(
                h,
                buffer.as_mut_ptr() as *mut c_void,
                4096,
                0,
                0x1,
                std::ptr::null_mut(),
                &mut ov as *mut Overlapped as usize,
                0,
            )
        };
        assert_eq!(ok, 1);
        later(dir.join("deux.txt"));
        assert_eq!(wait_for_single_object(event, 5000), 0);
        let mut got = 0u32;
        assert_eq!(unsafe { get_overlapped_result(h, &mut ov, &mut got, 1) }, 1);
        assert_eq!(decode(&buffer[..got as usize])[0].name, "deux.txt");
        // Fermer le dossier abandonne une attente en cours.
        let ok = unsafe {
            read_directory_changes_w(
                h,
                buffer.as_mut_ptr() as *mut c_void,
                4096,
                0,
                0x1,
                std::ptr::null_mut(),
                &mut ov as *mut Overlapped as usize,
                0,
            )
        };
        assert_eq!(ok, 1);
        assert_eq!(close_handle(h), 1);
        assert_eq!(wait_for_single_object(event, 5000), 0);
        assert_eq!(unsafe { get_overlapped_result(h, &mut ov, &mut got, 1) }, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #565 : CancelIoEx(h, NULL) puis CloseHandle mettent fin à un
    /// ReadDirectoryChangesW synchrone en cours sur un autre fil (Lite XL).
    #[test]
    fn synchrone_annule_par_cancelioex() {
        crate::process::init_thread();
        let dir = temp("annule");
        let h = insert_file(File::open(&dir).unwrap());
        let attente = |h: usize| {
            std::thread::spawn(move || {
                crate::process::init_thread();
                let mut buffer = vec![0u8; 4096];
                let mut bytes = 0u32;
                let t = std::time::Instant::now();
                let ok = unsafe {
                    read_directory_changes_w(
                        h,
                        buffer.as_mut_ptr() as *mut c_void,
                        4096,
                        1,
                        0x3,
                        &mut bytes,
                        0,
                        0,
                    )
                };
                (ok, crate::process::last_error(), t.elapsed())
            })
        };
        let fil = attente(h);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(unsafe { cancel_io_ex(h, std::ptr::null_mut()) }, 1);
        let (ok, err, duree) = fil.join().unwrap();
        assert_eq!((ok, err), (0, ERROR_OPERATION_ABORTED));
        assert!(duree < std::time::Duration::from_secs(2), "{duree:?}");
        // Rien en cours : ERROR_NOT_FOUND, comme avant.
        assert_eq!(unsafe { cancel_io_ex(h, std::ptr::null_mut()) }, 0);
        assert_eq!(crate::process::last_error(), 1168);
        // Fermeture pendant l'attente : fin de l'appel, rien ne reste inscrit.
        let fil = attente(h);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(close_handle(h), 1);
        let (ok, err, _) = fil.join().unwrap();
        assert_eq!((ok, err), (0, ERROR_OPERATION_ABORTED));
        assert!(!lock(dir_watchers()).contains_key(&h));
        let _ = std::fs::remove_dir_all(&dir);
    }

    static ROUTINE_BYTES: AtomicU32 = AtomicU32::new(0);
    extern "win64" fn routine(error: u32, bytes: u32, _ov: usize) {
        ROUTINE_BYTES.store(if error == 0 { bytes } else { u32::MAX }, Ordering::SeqCst);
    }

    #[test]
    fn routine_d_achevement_pendant_sleepex() {
        let dir = temp("apc");
        let h = insert_file(File::open(&dir).unwrap());
        let mut buffer = vec![0u8; 4096];
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            read_directory_changes_w(
                h,
                buffer.as_mut_ptr() as *mut c_void,
                4096,
                1,
                0x17f,
                std::ptr::null_mut(),
                &mut ov as *mut Overlapped as usize,
                routine as *const () as usize,
            )
        };
        assert_eq!(ok, 1);
        later(dir.join("trois.txt"));
        // Attente alertable : la routine tourne sur ce thread, SleepEx rend 0xC0.
        assert_eq!(unsafe { sleep_ex(5000, 1) }, 0xC0);
        let bytes = ROUTINE_BYTES.load(Ordering::SeqCst);
        assert!(bytes > 0 && bytes != u32::MAX);
        assert_eq!(decode(&buffer[..bytes as usize])[0].name, "trois.txt");
        // Sans APC, une attente alertable expire normalement.
        assert_eq!(unsafe { sleep_ex(30, 1) }, 0);
        close_handle(h);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_first_change_notification() {
        let dir = temp("ffcn");
        let path: Vec<u16> = dir
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let h = unsafe { find_first_change_notification_w(path.as_ptr(), 0, 0x1) };
        assert_ne!(h, usize::MAX);
        assert_eq!(wait_for_single_object(h, 200), 258);
        later(dir.join("quatre.txt"));
        assert_eq!(wait_for_single_object(h, 5000), 0);
        assert_eq!(find_next_change_notification(h), 1);
        assert_eq!(wait_for_single_object(h, 200), 258);
        assert_eq!(find_close_change_notification(h), 1);
        let missing: Vec<u16> = "/nulle/part".encode_utf16().chain(Some(0)).collect();
        assert_eq!(
            unsafe { find_first_change_notification_w(missing.as_ptr(), 0, 0x1) },
            usize::MAX
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod pile_virtual_query {
    #[test]
    fn la_pile_a_une_page_de_garde_comme_sous_windows() {
        let (limit, base) = (0x10_0000usize, 0x20_0000usize);
        let bas = super::stack_region(limit + 10, limit, base);
        assert_eq!((bas.state, bas.allocation_base as usize), (0x2000, limit));
        let garde = super::stack_region(limit + 4096, limit, base);
        assert_eq!(garde.state, 0x1000);
        assert_eq!(garde.protect, 0x104, "PAGE_READWRITE | PAGE_GUARD");
        assert_eq!(garde.region_size, 4096);
        let haut = super::stack_region(base - 8, limit, base);
        assert_eq!((haut.state, haut.protect), (0x1000, 4));
        assert_eq!(haut.base_address as usize + haut.region_size, base);
        assert_eq!(haut.allocation_base as usize, limit);
    }

    #[test]
    fn la_garde_suit_la_partie_touchee_1574() {
        let (limit, base) = (0x10_0000usize, 0x20_0000usize);
        let used = 0x1f_0000;
        let r = |a| super::stack_region_used(a, limit, base, used);
        assert_eq!(
            (r(used - 4096).state, r(used - 4096).protect),
            (0x1000, 0x104)
        );
        assert_eq!(r(used - 4096).base_address as usize, used - 4096);
        assert_eq!(r(used - 8192).state, 0x2000);
        assert_eq!(r(limit).region_size, used - 4096 - limit);
        assert_eq!((r(used).protect, r(used).region_size), (4, base - used));
    }

    /// Parcours de Boehm (GC_get_stack_min) : descendre de région en région
    /// tant que la page est PAGE_READWRITE sans PAGE_GUARD. Rend le nombre
    /// d'appels et le bas trouvé.
    fn boehm_walk(start: usize) -> (usize, usize) {
        let mut info: super::MemoryBasicInformation = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<super::MemoryBasicInformation>();
        let query = |a: usize, info: &mut super::MemoryBasicInformation| unsafe {
            super::virtual_query(a as *const _, info, size)
        };
        assert_eq!(query(start, &mut info), size);
        let mut calls = 1;
        loop {
            let bottom = info.base_address as usize;
            query(bottom - 1, &mut info);
            calls += 1;
            if info.protect & 4 == 0 || info.protect & 0x100 != 0 || calls > 100_000 {
                return (calls, bottom);
            }
        }
    }

    #[test]
    fn le_parcours_de_mono_s_arrete_vite_sur_une_autre_pile_1574() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let t = std::thread::Builder::new()
            .stack_size(32 << 20)
            .spawn(move || {
                crate::process::init_thread();
                let marker = 0u8;
                tx.send(&marker as *const u8 as usize).unwrap();
                stop_rx.recv().ok();
            })
            .unwrap();
        let sp = rx.recv().unwrap();
        let (calls, bottom) = boehm_walk(sp);
        stop_tx.send(()).unwrap();
        t.join().unwrap();
        assert!(
            calls < 200,
            "{calls} appels, bas 0x{bottom:x}, pile 0x{sp:x}"
        );
        assert!(bottom <= sp);
    }
}

/// Attend (au plus 30 s) que le processus `pid` soit arrêté par SIGSTOP,
/// ou qu'il ait disparu. Lit l'état dans /proc/<pid>/stat sans le récolter.
fn wait_until_stopped(pid: u32) {
    let path = format!("/proc/{pid}/stat");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        let state = std::fs::read_to_string(&path).ok().and_then(|t| {
            t.rsplit_once(')')
                .and_then(|(_, r)| r.trim_start().chars().next())
        });
        match state {
            Some('T') | Some('t') | Some('Z') | Some('X') | None => return,
            _ => {}
        }
        if std::time::Instant::now() >= deadline {
            crate::trace!("CreateProcess suspendu : l'enfant {pid} ne s'est pas figé");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[cfg(test)]
mod interrupt_time_tests {
    use super::{query_performance_counter, query_performance_frequency};
    #[test]
    fn qpc_a_la_meme_origine_que_ntdll_et_le_systeme() {
        // #1886 : QueryPerformanceCounter et RtlQueryPerformanceCounter
        // concordent, et l'origine est celle du système (CLOCK_MONOTONIC),
        // commune à tous les processus, pas le démarrage du processus.
        let (mut freq, mut a, mut rtl, mut b) = (0i64, 0i64, 0i64, 0i64);
        assert_eq!(query_performance_frequency(&mut freq), 1);
        assert_eq!(freq, 1_000_000_000);
        assert_eq!(query_performance_counter(&mut a), 1);
        unsafe { crate::dlls::ntdll::rtl_query_performance_counter(&mut rtl) };
        assert_eq!(query_performance_counter(&mut b), 1);
        assert!(a <= rtl && rtl <= b, "{a} {rtl} {b}");
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        let sys = ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64;
        assert!(b <= sys && sys - b < 1_000_000_000, "{b} {sys}");
    }

    /// Compteurs 64 bits écrits dans un tampon aligné sur 4 octets
    /// seulement, comme le LARGE_INTEGER d'un programme x86 : la
    /// compilation de débogage s'arrêtait sur l'écriture alignée (#1654).
    #[test]
    fn compteurs_64_bits_dans_un_tampon_aligne_sur_4() {
        let mut buf = [0u32; 4];
        let p = buf.as_mut_ptr().wrapping_add(1) as *mut u8;
        let p = if (p as usize) % 8 == 0 {
            p.wrapping_add(4)
        } else {
            p
        };
        assert_eq!(super::query_performance_frequency(p as *mut i64), 1);
        assert_eq!(unsafe { (p as *const i64).read_unaligned() }, 1_000_000_000);
        assert_eq!(super::query_performance_counter(p as *mut i64), 1);
        assert!(unsafe { (p as *const i64).read_unaligned() } > 0);
        assert_eq!(super::query_unbiased_interrupt_time(p as *mut u64), 1);
        assert!(unsafe { (p as *const u64).read_unaligned() } > 0);
    }

    #[test]
    fn query_unbiased_interrupt_time_avance_en_100_ns() {
        let (mut a, mut b) = (0u64, 0u64);
        assert_eq!(super::query_unbiased_interrupt_time(&mut a), 1);
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(super::query_unbiased_interrupt_time(&mut b), 1);
        assert!(b - a >= 150_000 && b - a < 50_000_000, "{a} {b}");
        assert_eq!(
            super::query_unbiased_interrupt_time(std::ptr::null_mut()),
            0
        );
    }
}

#[cfg(test)]
mod tests_downlevel {
    /// Acrobat (#1818) : LoadLibraryEx d'un contrat « downlevel » avec
    /// LOAD_LIBRARY_SEARCH_SYSTEM32, puis GetProcAddress.
    #[test]
    fn contrat_downlevel_charge_avec_search_system32() {
        unsafe {
            let h = super::load_library_ex_a(
                c"api-ms-win-downlevel-shell32-l1-1-0.dll".as_ptr().cast(),
                0,
                0x800,
            );
            assert_ne!(h, 0);
            for f in [
                c"CommandLineToArgvW",
                c"SHGetKnownFolderPath",
                c"SHGetFolderPathW",
                c"ShellExecuteExW",
            ] {
                assert_ne!(super::get_proc_address(h, f.as_ptr().cast()), 0, "{f:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests_processus_zombie {
    use super::*;

    #[test]
    fn processus_etranger_fini_mais_non_reclame_est_signale() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id() as i32;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !os_process_zombie(pid) {
            assert!(std::time::Instant::now() < deadline, "jamais zombie");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Zombie : encore « vivant » pour kill(0), mais fini pour Windows.
        assert!(os_process_alive(pid));
        let h = unsafe { open_process(0x0010_0000, 0, pid as u32) };
        assert_ne!(h, 0);
        assert_eq!(wait_for_single_object(h, 2000), 0);
        assert!(!os_process_zombie(std::process::id() as i32));
        unsafe { close_handle(h) };
        child.wait().unwrap();
    }
}

#[cfg(test)]
mod tests_internal_avant_fin_2629 {
    use super::*;

    /// #2629 : dès que l'opération est vue signalée (ce que GetOverlappedResult
    /// attend), `Internal` et `InternalHigh` portent déjà le statut final et
    /// hEvent est signalé.
    /// Le test guette `done` sans relâche pendant que `finish` tourne sur un
    /// autre fil, sur de nombreux tours.
    #[test]
    fn internal_ecrit_avant_la_fin_2629() {
        let _teb = crate::process::test_teb();
        let h = 0x7629_0001usize;
        for tour in 0..2000 {
            let event = unsafe { create_event_a(0, 1, 0, std::ptr::null()) };
            let mut ov: Overlapped = unsafe { std::mem::zeroed() };
            ov.event = event;
            let key = &mut ov as *mut Overlapped as usize;
            let pending = unsafe { begin_overlapped(h, key) }.expect("opération inscrite");
            let op = pending.op.clone();
            let fil = std::thread::spawn(move || pending.finish(37, 0));
            loop {
                if lock(&op.state).signalled {
                    let (status, high) = unsafe { ov_get(key) };
                    assert_eq!(status, 0, "Internal encore en attente au tour {tour}");
                    assert_eq!(high, 37, "InternalHigh non écrit au tour {tour}");
                    assert_eq!(
                        wait_for_single_object(event, 0),
                        0,
                        "événement non signalé au tour {tour}"
                    );
                    break;
                }
                std::hint::spin_loop();
            }
            fil.join().unwrap();
            lock(IO_OPERATIONS.get().unwrap()).remove(&key);
            close_handle(event);
        }
    }
}

#[cfg(test)]
mod tests_pile_garde {
    use super::*;

    /// Faux TEB (StackBase, StackLimit, DeallocationStack) sur une
    /// réservation de 16 pages : la garde descend, StackLimit suit, et près
    /// du bas de la réservation le débordement est signalé.
    #[test]
    fn garde_de_pile_deplacee() {
        const PAGE: usize = 4096;
        unsafe {
            let bottom = virtual_alloc(std::ptr::null_mut(), 16 * PAGE, 0x2000, 0x04) as usize;
            assert_ne!(bottom, 0);
            let top = bottom + 16 * PAGE;
            let guard = top - 3 * PAGE;
            assert!(
                !virtual_alloc((guard + PAGE) as *mut c_void, 2 * PAGE, 0x1000, 0x04).is_null()
            );
            assert!(!virtual_alloc(guard as *mut c_void, PAGE, 0x1000, 0x104).is_null());
            let mut teb = vec![0u8; 0x1500];
            let t = teb.as_mut_ptr() as usize;
            std::ptr::write_unaligned((t + 0x08) as *mut usize, top);
            std::ptr::write_unaligned((t + 0x10) as *mut usize, guard + PAGE);
            std::ptr::write_unaligned((t + 0x1478) as *mut usize, bottom);

            assert!(clear_guard_page(guard + 8));
            assert_eq!(grow_stack_on_guard(t, guard + 8), StackGuard::Grown);
            assert_eq!(std::ptr::read_unaligned((t + 0x10) as *const usize), guard);
            assert_eq!(is_guard_page_try(guard - PAGE), Some(true));
            assert_eq!(is_guard_page_try(guard), Some(false));

            // Hors de la pile décrite : l'exception reste au programme.
            assert_eq!(grow_stack_on_guard(t, top + PAGE), StackGuard::NotStack);
            assert_eq!(grow_stack_on_guard(0, guard), StackGuard::NotStack);

            // Garde sur l'avant-dernière page : plus de place.
            let low = bottom + PAGE;
            assert!(!virtual_alloc(low as *mut c_void, PAGE, 0x1000, 0x104).is_null());
            assert!(clear_guard_page(low));
            assert_eq!(grow_stack_on_guard(t, low), StackGuard::Overflow);
            assert_eq!(virtual_free(bottom as *mut c_void, 0, 0x8000), 1);
        }
    }
}

#[cfg(test)]
mod tests_fermeture_annule {
    use super::*;

    /// Attend un paquet sur `port` pendant 2 s : (erreur, OVERLAPPED).
    fn packet(port: usize) -> Option<(u32, usize)> {
        let (mut n, mut key, mut ov) = (0u32, 0usize, std::ptr::null_mut());
        let ok = unsafe { get_queued_completion_status(port, &mut n, &mut key, &mut ov, 2000) };
        if ov.is_null() {
            return None;
        }
        Some((
            if ok != 0 {
                0
            } else {
                crate::process::last_error()
            },
            ov as usize,
        ))
    }

    /// Fermer un handle annule ses E/S en attente : la lecture d'un tube dont
    /// l'autre bout reste ouvert finit sur ERROR_OPERATION_ABORTED, et son
    /// paquet arrive au port auquel le handle était lié.
    #[test]
    fn fermer_annule_la_lecture_en_attente() {
        let _teb = crate::process::test_teb();
        let (mut r, mut w) = (0usize, 0usize);
        assert_eq!(
            unsafe { create_pipe(&mut r, &mut w, std::ptr::null(), 0) },
            1
        );
        mark_overlapped_handle(r);
        let port = create_io_completion_port(r, 0, 5, 1);
        assert_ne!(port, 0);
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        let at = &mut ov as *mut Overlapped as usize;
        let mut buf = [0u8; 16];
        let rc = unsafe { read_file(r, buf.as_mut_ptr(), 16, std::ptr::null_mut(), at) };
        assert_eq!((rc, crate::process::last_error()), (0, 997));
        std::thread::sleep(std::time::Duration::from_millis(50));
        close_handle(r);
        assert_eq!(packet(port), Some((995, at)));
        close_handle(w);
        close_handle(port);
    }

    /// Un ConnectNamedPipe en attente, puis la fermeture du tube : le paquet
    /// d'abandon arrive au port, même si la fermeture a délié le handle.
    #[test]
    fn fermer_un_tube_nomme_poste_la_fin_de_la_connexion() {
        let _teb = crate::process::test_teb();
        let name: Vec<u16> = format!("\\\\.\\pipe\\winlux-test-ferme-{}", std::process::id())
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let h = unsafe { create_named_pipe_w(name.as_ptr(), 3 | 0x4000_0000, 0, 1, 0, 0, 0, 0) };
        assert_ne!(h, usize::MAX);
        let port = create_io_completion_port(h, 0, 9, 1);
        assert_ne!(port, 0);
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        let at = &mut ov as *mut Overlapped as usize;
        assert_eq!(connect_named_pipe(h, at), 0);
        assert_eq!(crate::process::last_error(), 997);
        std::thread::sleep(std::time::Duration::from_millis(50));
        close_handle(h);
        assert_eq!(packet(port), Some((995, at)));
        close_handle(port);
    }
}

#[cfg(test)]

mod tests_section_rendue_639 {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// #639 : une fois LeaveCriticalSection rendue la section, le fil qui la
    /// rendait n'écrit plus dans sa mémoire. Le fil qui attend la prend, la
    /// supprime et réutilise la mémoire tout de suite, comme un objet de pile
    /// détruit au retour d'une fonction ; la marque posée doit rester.
    #[test]
    fn la_memoire_d_une_section_rendue_n_est_plus_ecrite() {
        init();
        crate::process::init_thread();
        const MARK: u8 = 0xA5;
        for round in 0..3000 {
            let mut mem = Box::new([0u8; 64]);
            let cs = mem.as_mut_ptr() as usize;
            unsafe { initialize_critical_section(cs as *mut c_void) };
            unsafe { enter_critical_section(cs as *mut c_void) };
            let go = Arc::new(AtomicBool::new(false));
            let started = go.clone();
            let releaser = std::thread::spawn(move || {
                crate::process::init_thread();
                unsafe { enter_critical_section(cs as *mut c_void) };
                started.store(true, Ordering::Release);
                unsafe { leave_critical_section(cs as *mut c_void) };
            });
            // Le fil d'aide attend la section : on la lui cède, puis on
            // attend sa prise et on reprend la section après lui.
            unsafe { leave_critical_section(cs as *mut c_void) };
            while !go.load(Ordering::Acquire) {
                std::hint::spin_loop();
            }
            unsafe { enter_critical_section(cs as *mut c_void) };
            unsafe { leave_critical_section(cs as *mut c_void) };
            unsafe { delete_critical_section(cs as *mut c_void) };
            mem.fill(MARK);
            releaser.join().unwrap();
            assert!(
                mem.iter().all(|&b| b == MARK),
                "tour {round} : mémoire réécrite après la reprise : {:02x?}",
                &mem[..24]
            );
        }
    }
}

#[cfg(test)]
mod tests_create_new_existant {
    #[test]
    fn create_new_sur_une_dll_chargee_dit_fichier_existant() {
        // #1151 : NSIS extrait nsDialogs.dll avec CREATE_NEW alors qu'il l'a
        // déjà chargée ; Windows répond ERROR_FILE_EXISTS, pas 32.
        let _teb = crate::process::test_teb();
        let dir = std::env::temp_dir().join(format!("winlux-create-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dll = dir.join("nsDialogs.dll");
        std::fs::write(&dll, b"MZ").unwrap();
        crate::image_lock::hold(&dll);
        let h = unsafe {
            super::create_file_opened(dll.to_str().unwrap(), 0x4000_0000, 0, 0, 1, 0x20, 0)
        };
        assert_eq!(h, usize::MAX);
        assert_eq!(crate::process::last_error(), 80);
        // CREATE_ALWAYS sur la même DLL reste refusé pour partage.
        let h =
            unsafe { super::create_file_opened(dll.to_str().unwrap(), 0x4000_0000, 0, 0, 2, 0, 0) };
        assert_eq!(h, usize::MAX);
        assert_eq!(crate::process::last_error(), 32);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod tests_annule_lecture_644 {
    use super::*;

    /// #644 : CancelSynchronousIo interrompt la lecture de zéro octet qu'un
    /// fil attend sur un tube (fil de lecture de libuv), qui rend
    /// ERROR_OPERATION_ABORTED ; sans lecture en attente, ERROR_NOT_FOUND.
    #[test]
    fn lecture_de_tube_annulee_par_un_autre_fil() {
        init();
        crate::process::init_thread();
        let (mut r, mut w) = (0usize, 0usize);
        assert_eq!(
            unsafe { create_pipe(&mut r, &mut w, std::ptr::null(), 0) },
            1
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            crate::process::init_thread();
            tx.send(get_current_thread_id()).unwrap();
            let mut n = 7u32;
            let ok = unsafe { read_file(r, std::ptr::null_mut(), 0, &mut n, 0) };
            (ok, crate::process::last_error())
        });
        let tid = rx.recv().unwrap();
        // Même chemin que libuv : annuler jusqu'à ce que le fil soit sorti.
        let start = std::time::Instant::now();
        while !cancel_sync_pipe_wait(tid) {
            assert!(start.elapsed().as_secs() < 5, "lecture jamais en attente");
            std::thread::yield_now();
        }
        let (ok, err) = reader.join().unwrap();
        assert_eq!((ok, err), (0, 995));
        assert!(!cancel_sync_pipe_wait(tid), "attente restée inscrite");
        // Le tube reste utilisable : une écriture rend la lecture possible.
        let mut written = 0u32;
        assert_eq!(
            unsafe { write_file(w, b"x".as_ptr(), 1, &mut written, 0) },
            1
        );
        let mut n = 0u32;
        assert_eq!(
            unsafe { read_file(r, std::ptr::null_mut(), 0, &mut n, 0) },
            1
        );
        let _ = close_handle(r);
        let _ = close_handle(w);
    }

    #[test]
    fn sans_lecture_en_attente_rien_a_annuler() {
        init();
        crate::process::init_thread();
        let r = unsafe { crate::dlls::kernel32_node::CancelSynchronousIo(usize::MAX - 1) };
        assert_eq!((r, crate::process::last_error()), (0, 1168));
    }
}

#[cfg(test)]
mod tests_fin_overlapped_611 {
    /// #611 : la fin d'une E/S dont l'événement est déjà fermé ne touche pas
    /// à la dernière erreur du fil qui la signale.
    #[test]
    fn fin_d_es_sur_evenement_ferme_sans_derniere_erreur() {
        std::thread::spawn(|| {
            let _teb = crate::process::test_teb();
            let mut ov = [0usize; 4];
            ov[3] = 0x7ff0_1234; // hEvent : pas un handle ouvert
            crate::process::set_last_error(5);
            super::complete_overlapped(0, ov.as_mut_ptr() as usize, 3, 0);
            assert_eq!(crate::process::last_error(), 5);
            assert_eq!(ov[1], 3);
            assert_eq!(super::set_event(0x7ff0_1234), 0);
            assert_eq!(crate::process::last_error(), 6);
        })
        .join()
        .unwrap();
    }

    /// Un fil d'aide oublie le TEB hérité de son créateur.
    #[test]
    fn fil_d_aide_oublie_le_teb_herite() {
        std::thread::spawn(|| {
            let _teb = crate::process::test_teb();
            crate::process::set_last_error(5);
            std::thread::spawn(move || {
                // La base GS héritée n'est plus lue comme le TEB du fil
                // (own_inherited_base) ; drop_inherited_teb la remet à zéro.
                crate::process::drop_inherited_teb();
                assert_eq!(crate::process::teb(), 0);
                crate::process::set_last_error(6);
            })
            .join()
            .unwrap();
            assert_eq!(crate::process::last_error(), 5);
        })
        .join()
        .unwrap();
    }
}

#[cfg(test)]
mod tests_sources_du_port_430 {
    use super::*;

    /// La note d'un port vide nomme les E/S encore en cours, avec la nature
    /// de leur handle, et oublie celles qui sont finies.
    #[test]
    fn e_s_en_cours_nommees_puis_oubliees() {
        let (mut r, mut w) = (0usize, 0usize);
        assert_eq!(
            unsafe { create_pipe(&mut r, &mut w, std::ptr::null(), 0) },
            1
        );
        let mut ov: Overlapped = unsafe { std::mem::zeroed() };
        let at = &mut ov as *mut Overlapped as usize;
        let pending = unsafe { begin_overlapped(r, at) }.expect("inscrite");
        let text = iocp_pending_sources(None);
        let mark = format!("0x{r:x} ({}) ov 0x{at:x}", describe_handle(r));
        assert!(text.contains(&mark), "{text}");
        pending.finish(0, 0);
        assert!(!iocp_pending_sources(None).contains(&mark));
        close_handle(r);
        close_handle(w);
    }

    /// Pour un port donné, seules les E/S des handles liés à ce port sont
    /// listées.
    #[test]
    fn seules_les_e_s_du_port_sont_listees() {
        let (mut r1, mut w1, mut r2, mut w2) = (0usize, 0usize, 0usize, 0usize);
        unsafe {
            assert_eq!(create_pipe(&mut r1, &mut w1, std::ptr::null(), 0), 1);
            assert_eq!(create_pipe(&mut r2, &mut w2, std::ptr::null(), 0), 1);
        }
        let port_h = create_io_completion_port(r1, 0, 7, 1);
        assert_ne!(port_h, 0);
        let Some(SyncHandle::CompletionPort(port)) = lookup_sync(port_h) else {
            panic!("port");
        };
        let mut ov1: Overlapped = unsafe { std::mem::zeroed() };
        let mut ov2: Overlapped = unsafe { std::mem::zeroed() };
        let (a1, a2) = (
            &mut ov1 as *mut Overlapped as usize,
            &mut ov2 as *mut Overlapped as usize,
        );
        let p1 = unsafe { begin_overlapped(r1, a1) }.unwrap();
        let p2 = unsafe { begin_overlapped(r2, a2) }.unwrap();
        let text = iocp_pending_sources(Some(&port));
        assert!(text.contains(&format!("ov 0x{a1:x}")), "{text}");
        assert!(!text.contains(&format!("ov 0x{a2:x}")), "{text}");
        assert!(text.contains("liées à ce port"), "{text}");
        p1.abandon();
        p2.abandon();
        for h in [r1, w1, r2, w2, port_h] {
            close_handle(h);
        }
    }
}

#[cfg(test)]
mod tests_procmap_query_1165 {
    use super::*;

    /// #1165 : l'ioctl PROCMAP_QUERY rend la même région que la lecture de
    /// `/proc/self/maps`, et une adresse libre est bornée par la projection
    /// Linux suivante.
    #[test]
    fn procmap_query_comme_le_texte_1165() {
        assert_eq!(std::mem::size_of::<ProcmapQuery>(), 104);
        assert_eq!(PROCMAP_QUERY, 0xC068_6611);
        if procmap_fd().is_none() {
            eprintln!("PROCMAP_QUERY absent : repli seul vérifié");
            return;
        }
        unsafe {
            // Loin sous les projections habituelles (32 Tio et au-dessus) :
            // Linux place une projection sans adresse imposée dans le plus
            // haut trou assez grand, et un trou d'une page juste sous les
            // dernières projections était comblé par le premier mmap d'une
            // page d'un autre test en parallèle (#1710). Ici, il reste de
            // plus hauts trous, et le nôtre reste libre.
            let p = (0..64usize)
                .map(|k| {
                    libc::mmap(
                        (0x2000_0000_0000usize + (k << 30)) as *mut c_void,
                        3 * 4096,
                        libc::PROT_READ | libc::PROT_WRITE,
                        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED_NOREPLACE,
                        -1,
                        0,
                    )
                })
                .find(|&q| q != libc::MAP_FAILED)
                .expect("aucune place libre pour les trois pages") as usize;
            // Un trou d'une page au milieu, deux projections autour.
            libc::munmap((p + 4096) as *mut c_void, 4096);
            let (none, next) = procmap_query(p + 4096 + 16).unwrap();
            assert!(none.is_none());
            assert_eq!(next, Some(p + 2 * 4096));
            let mut info = std::mem::zeroed::<MemoryBasicInformation>();
            let n = virtual_query(
                (p + 4096 + 16) as *const c_void,
                &mut info,
                std::mem::size_of::<MemoryBasicInformation>(),
            );
            assert_ne!(n, 0);
            assert_eq!(info.state, 0x10000);
            assert_eq!(info.base_address as usize, p + 4096);
            assert_eq!(info.region_size, 4096);

            let local = 0u64;
            let addrs = [
                p + 8,
                &local as *const u64 as usize,
                procmap_query_comme_le_texte_1165 as fn() as usize,
            ];
            for a in addrs {
                let (Some(q), None) = procmap_query(a).unwrap() else {
                    panic!("0x{a:x} sans région");
                };
                let text = std::fs::read_to_string("/proc/self/maps").unwrap();
                let t = maps_region(&text, a).unwrap();
                assert_eq!(q.base_address, t.base_address, "0x{a:x}");
                assert_eq!(q.allocation_base, t.allocation_base, "0x{a:x}");
                assert_eq!(q.region_size, t.region_size, "0x{a:x}");
                assert_eq!((q.protect, q.kind), (t.protect, t.kind), "0x{a:x}");
            }
            libc::munmap(p as *mut c_void, 4096);
            libc::munmap((p + 2 * 4096) as *mut c_void, 4096);
        }
    }
}

#[cfg(test)]
mod tests_cache_pilotes_1683 {
    use super::*;

    #[test]
    fn variable_de_cache_des_pilotes_traduite_pour_linux_1683() {
        let name = "DXVK_STATE_CACHE_PATH";
        let win = "C:\\Program Files (x86)\\Steam\\steamapps\\shadercache\\827920";
        set_env_value(name, Some(win)).unwrap();
        // Les pilotes Linux lisent un chemin Linux, jamais la forme Windows.
        let linux = std::env::var(name).unwrap();
        assert!(
            linux.starts_with('/'),
            "valeur vue par les pilotes : {linux}"
        );
        assert!(
            !linux.contains('\\'),
            "valeur vue par les pilotes : {linux}"
        );
        assert!(linux.ends_with("steamapps/shadercache/827920"), "{linux}");
        assert_eq!(
            std::path::PathBuf::from(&linux),
            crate::paths::to_linux(win)
        );
        // Le programme relit ce qu'il a écrit.
        assert_eq!(env_value(name).as_deref(), Some(win));
        // Une valeur qui n'est pas un chemin Windows passe telle quelle.
        set_env_value(name, Some("/var/cache/dxvk")).unwrap();
        assert_eq!(std::env::var(name).unwrap(), "/var/cache/dxvk");
        assert_eq!(env_value(name).as_deref(), Some("/var/cache/dxvk"));
        set_env_value(name, None).unwrap();
        assert!(std::env::var_os(name).is_none());
        assert!(env_value(name).is_none());
    }
    /// Les variables de chemin que steamclient64.dll pose pour ses jeux
    /// (relevé du banc, #1683) sont toutes traduites pour les pilotes.
    /// MESA_DISK_CACHE_SINGLE_FILE, posée aussi, est un booléen.
    #[test]
    fn variables_de_steamclient_traduites_1683() {
        for name in [
            "MESA_SHADER_CACHE_DIR",
            "__GL_SHADER_DISK_CACHE_PATH",
            "DXVK_STATE_CACHE_PATH",
            "STEAM_FOSSILIZE_DUMP_PATH",
        ] {
            assert!(crate::paths::DRIVER_CACHE_VARS.contains(&name), "{name}");
        }
        let name = "STEAM_FOSSILIZE_DUMP_PATH";
        let win = "C:\\Program Files (x86)\\Steam\\steamapps\\shadercache\\827920\\fozpipelinesv6";
        set_env_value(name, Some(win)).unwrap();
        assert_eq!(
            std::path::PathBuf::from(std::env::var(name).unwrap()),
            crate::paths::to_linux(win)
        );
        assert_eq!(env_value(name).as_deref(), Some(win));
        set_env_value(name, None).unwrap();
    }
}

#[cfg(test)]
mod tests_pid_apres_fin_650 {
    use super::*;

    #[test]
    fn get_process_id_rend_le_pid_d_un_enfant_termine_650() {
        let child = std::process::Command::new("true").spawn().unwrap();
        let pid = child.id();
        let h = add_child_process(child);
        assert_eq!(get_process_id(h), pid);
        // Fin de l'enfant : le handle est signalé, son PID reste lisible.
        assert_eq!(wait_for_single_object(h, 5000), 0);
        assert_eq!(
            get_process_id(h),
            pid,
            "PID perdu après la fin de l'enfant (#650)"
        );
        // Un processus ouvert par son PID, terminé ensuite, aussi.
        let mut other = std::process::Command::new("sleep")
            .arg("0.2")
            .spawn()
            .unwrap();
        let other_pid = other.id();
        let o = unsafe { open_process(0x0010_0000, 0, other_pid) };
        assert_ne!(o, 0);
        other.wait().unwrap();
        assert_eq!(wait_for_single_object(o, 5000), 0);
        assert_eq!(get_process_id(o), other_pid);
        // Un handle qui n'est pas un processus : 0.
        assert_eq!(get_process_id(0x7fff_0000), 0);
        close_handle(h);
        close_handle(o);
    }
}
