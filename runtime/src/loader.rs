//! Chargeur PE : place l'image en mémoire, applique les relocations,
//! relie les imports aux DLL maison (ou à de vraies DLL livrées avec le
//! programme) et prépare le TLS statique.

use crate::dlls;
use crate::pe::*;
use crate::thunks;
use crate::trace;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

thread_local! {
    static DLL_SEARCH: RefCell<Option<Vec<PathBuf>>> = const { RefCell::new(None) };
}

/// Restrict a dynamic load and its dependency loads without changing the
/// process CWD/PATH or leaking search options to unrelated threads.
pub fn with_dll_search<T>(directories: Vec<PathBuf>, operation: impl FnOnce() -> T) -> T {
    struct Restore(Option<Vec<PathBuf>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            DLL_SEARCH.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(DLL_SEARCH.with(|slot| slot.replace(Some(directories))));
    operation()
}

/// Dossiers de recherche réglés par le programme (#1417) :
/// SetDllDirectory (un seul, `Some("")` retire le dossier courant),
/// AddDllDirectory (cookies) et SetDefaultDllDirectories.
#[derive(Default)]
struct UserDllSearch {
    directory: Option<PathBuf>,
    added: Vec<(usize, PathBuf)>,
    next_cookie: usize,
    default_flags: u32,
}
static USER_DLL_SEARCH: Mutex<Option<UserDllSearch>> = Mutex::new(None);

fn user_search<T>(f: impl FnOnce(&mut UserDllSearch) -> T) -> T {
    let mut g = USER_DLL_SEARCH.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(UserDllSearch::default))
}

/// Chemin Windows d'un dossier de recherche ; relatif = au dossier courant.
fn search_dir(dir: &str) -> PathBuf {
    let p = crate::paths::to_linux(dir);
    if p.is_absolute() {
        p
    } else {
        std::env::current_dir().map(|c| c.join(&p)).unwrap_or(p)
    }
}

/// SetDllDirectory : `None` rétablit l'ordre par défaut.
pub fn set_dll_directory(dir: Option<&str>) {
    let d = dir.map(|d| {
        if d.is_empty() {
            PathBuf::new()
        } else {
            search_dir(d)
        }
    });
    user_search(|u| u.directory = d);
}

/// GetDllDirectory : le dossier réglé par SetDllDirectory, en chemin
/// Windows (`None` si aucun).
pub fn dll_directory() -> Option<String> {
    user_search(|u| u.directory.clone()).map(|d| {
        if d.as_os_str().is_empty() {
            String::new()
        } else {
            crate::paths::to_windows(&d)
        }
    })
}

/// AddDllDirectory : chemin absolu exigé ; rend le cookie (0 = refus).
pub fn add_dll_directory(dir: &str) -> usize {
    let p = crate::paths::to_linux(dir);
    if !p.is_absolute() {
        return 0;
    }
    user_search(|u| {
        u.next_cookie += 1;
        let c = 0x1000 + u.next_cookie;
        u.added.push((c, p));
        c
    })
}

pub fn remove_dll_directory(cookie: usize) -> bool {
    user_search(|u| {
        let n = u.added.len();
        u.added.retain(|(c, _)| *c != cookie);
        u.added.len() != n
    })
}

pub fn set_default_dll_directories(flags: u32) {
    user_search(|u| u.default_flags = flags);
}

/// Dossiers d'AddDllDirectory (LOAD_LIBRARY_SEARCH_USER_DIRS).
pub fn user_dll_directories() -> Vec<PathBuf> {
    user_search(|u| u.added.iter().map(|(_, p)| p.clone()).collect())
}

const PAGE: usize = 4096;

#[derive(Clone, Debug)]
pub struct TlsInfo {
    pub raw_start: usize,
    pub raw_end: usize,
    pub index_addr: usize,
    pub callbacks_addr: usize,
    pub zero_fill: usize,
    /// Index TLS du module (entrée du tableau ThreadLocalStoragePointer),
    /// fixé au chargement et rendu au déchargement (#24).
    pub slot: usize,
}

/// Nombre d'entrées du tableau TLS statique d'un TEB (une page).
pub const TLS_MODULE_SLOTS: usize = 512;
static TLS_MODULE_USED: Mutex<[bool; TLS_MODULE_SLOTS]> = Mutex::new([false; TLS_MODULE_SLOTS]);

/// Premier index TLS libre (usize::MAX si les 512 sont pris).
fn alloc_tls_slot() -> usize {
    let mut used = TLS_MODULE_USED.lock().unwrap_or_else(|e| e.into_inner());
    match used.iter().position(|u| !u) {
        Some(i) => {
            used[i] = true;
            i
        }
        None => usize::MAX,
    }
}

/// Rend l'index TLS d'un module déchargé.
pub fn free_tls_slot(slot: usize) {
    if slot < TLS_MODULE_SLOTS {
        TLS_MODULE_USED.lock().unwrap_or_else(|e| e.into_inner())[slot] = false;
    }
}

/// DLL réelles que chaque module tient par ses imports (base → bases) :
/// une référence par DLL importée, rendue quand le module est déchargé (#24).
static DEPENDENCIES: Mutex<Vec<(usize, Vec<usize>)>> = Mutex::new(Vec::new());

/// Dépendances tenues par le module `base`, retirées de la table.
pub fn take_dependencies(base: usize) -> Vec<usize> {
    let mut d = DEPENDENCIES.lock().unwrap_or_else(|e| e.into_inner());
    match d.iter().position(|(b, _)| *b == base) {
        Some(i) => d.remove(i).1,
        None => Vec::new(),
    }
}

/// GET_MODULE_HANDLE_EX_FLAG_PIN : le module ne sera plus déchargé.
pub fn pin(base: usize) {
    let mut mods = MODULES.lock().unwrap();
    if let Some(m) = mods.iter_mut().find(|m| m.base == base) {
        m.refcount = u32::MAX;
    }
}

/// Modules dont le code est en cours d'appel par un thread qui naît ou
/// meurt (DLL_THREAD_ATTACH/DETACH, rappels TLS) : base → (appels en cours,
/// taille à démapper quand le dernier finit). Sous Windows, le verrou du
/// chargeur sépare ces appels de FreeLibrary ; ici, un module libéré
/// pendant un tel appel sort de la liste tout de suite mais n'est démappé
/// qu'à la fin du dernier appel (#1722).
static IN_USE: Mutex<Vec<(usize, u32, Option<usize>)>> = Mutex::new(Vec::new());

/// Un module tenu en mémoire le temps d'un appel de thread.
pub struct ModuleUse(usize);

impl Drop for ModuleUse {
    fn drop(&mut self) {
        let unmap = {
            let mut used = IN_USE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(i) = used.iter().position(|u| u.0 == self.0) else {
                return;
            };
            used[i].1 -= 1;
            if used[i].1 != 0 {
                return;
            }
            used.swap_remove(i).2
        };
        if let Some(size) = unmap {
            libc_munmap(self.0, size);
        }
    }
}

/// Le module `base` s'il est encore chargé et initialisé, tenu en mémoire
/// jusqu'à la fin de la garde rendue : un FreeLibrary concurrent ne le
/// démappe pas sous l'appel (#1722).
pub fn use_module(base: usize) -> Option<(Module, ModuleUse)> {
    let mods = MODULES.lock().unwrap();
    let m = mods.iter().find(|m| m.base == base && m.initialized)?;
    let mut used = IN_USE.lock().unwrap_or_else(|e| e.into_inner());
    match used.iter_mut().find(|u| u.0 == base) {
        Some(u) => u.1 += 1,
        None => used.push((base, 1, None)),
    }
    Some((m.clone(), ModuleUse(base)))
}

/// Démappe un module retiré de la liste, ou le laisse au dernier appel de
/// thread en cours sur lui.
fn unmap_unless_in_use(base: usize, size: usize) {
    {
        let mut used = IN_USE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(u) = used.iter_mut().find(|u| u.0 == base) {
            u.2 = Some(size);
            return;
        }
    }
    libc_munmap(base, size);
}

/// Retire de la liste et démappe un module dont le compteur est tombé à
/// zéro (après son DllMain(DLL_PROCESS_DETACH)). Rend le module retiré.
pub fn unload(base: usize) -> Option<Module> {
    let _serialized = load_lock();
    let m = {
        let mut mods = MODULES.lock().unwrap();
        let pos = mods.iter().position(|m| m.base == base)?;
        if pos == 0 || mods[pos].refcount != 0 {
            return None;
        }
        mods.remove(pos)
    };
    crate::ldr::sync();
    crate::dlls::kernel32::unregister_image(m.base);
    unmap_unless_in_use(m.base, m.size);
    Some(m)
}

/// Un module PE (le .exe ou une DLL réelle) chargé en mémoire.
#[derive(Clone, Debug)]
pub struct Module {
    pub name: String,
    pub path: PathBuf,
    pub base: usize,
    pub size: usize,
    pub pe: PeImage,
    pub tls: Option<TlsInfo>,
    pub initialized: bool,
    pub refcount: u32,
}

impl Module {
    /// Noms des DLL importées, lus dans l'image chargée en mémoire.
    pub fn import_names(&self) -> Vec<String> {
        let dir = self.pe.dir(1);
        let mut names = Vec::new();
        if dir.rva == 0 || dir.size < 20 {
            return names;
        }
        let end = (dir.rva as usize)
            .saturating_add(dir.size as usize)
            .min(self.size);
        let mut desc = dir.rva as usize;
        while desc + 20 <= end && names.len() < 512 {
            // SAFETY: le descripteur est dans l'image mappée (borné par `size`).
            let name_rva =
                unsafe { ((self.base + desc + 12) as *const u32).read_unaligned() } as usize;
            if name_rva == 0 || name_rva >= self.size {
                break;
            }
            let mut name = String::new();
            for i in 0..260 {
                if name_rva + i >= self.size {
                    break;
                }
                let b = unsafe { *((self.base + name_rva + i) as *const u8) };
                if b == 0 {
                    break;
                }
                name.push(b as char);
            }
            names.push(name);
            desc += 20;
        }
        names
    }
    pub fn entry(&self) -> Option<usize> {
        (self.pe.entry_rva != 0 && !self.pe.il_only32)
            .then(|| self.base + self.pe.entry_rva as usize)
    }
    pub fn contains(&self, addr: usize) -> bool {
        addr >= self.base && addr < self.base + self.size
    }
    pub(crate) fn bytes(&self) -> &'static [u8] {
        unsafe { std::slice::from_raw_parts(self.base as *const u8, self.size) }
    }
    fn cstr_at(&self, rva: u32) -> Option<String> {
        let b = self.bytes().get(rva as usize..)?;
        let end = b.iter().position(|&c| c == 0)?;
        Some(String::from_utf8_lossy(&b[..end]).into_owned())
    }
}

/// Modules PE réels chargés (l'exécutable est toujours le premier).
pub static MODULES: Mutex<Vec<Module>> = Mutex::new(Vec::new());

pub struct ModuleInfo {
    pub name: String,
    pub base: usize,
    pub size: usize,
}

pub fn list_modules() -> Vec<ModuleInfo> {
    MODULES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|m| ModuleInfo {
            name: m.name.clone(),
            base: m.base,
            size: m.size,
        })
        .collect()
}

pub fn find_module_by_addr(addr: usize) -> Option<Module> {
    MODULES
        .lock()
        .unwrap()
        .iter()
        .find(|m| m.contains(addr))
        .cloned()
}

pub fn find_module_by_name(name: &str) -> Option<Module> {
    MODULES
        .lock()
        .unwrap()
        .iter()
        .find(|m| same_module_name(&m.name, name))
        .cloned()
}

/// Vrai si le module chargé `loaded` répond au nom `wanted`. Les noms
/// normalisés se comparent (casse, chemin, « .dll », contrats api-ms-win),
/// sauf pour les redistribuables dont la vraie DLL passe avant la nôtre :
/// msvcp80 à msvcp120 se normalisent tous en msvcp140, mais un vrai
/// msvcp110.dll chargé n'est pas MSVCP80.dll. DevIL.dll (Worms W.M.D)
/// demandait les exports de msvcp80 et recevait le vrai msvcp110 (#1733).
fn same_module_name(loaded: &str, wanted: &str) -> bool {
    let n = dlls::normalize(wanted);
    if dlls::normalize(loaded) != n {
        return false;
    }
    if !dlls::prefers_real_file(&n) {
        return true;
    }
    let base = |s: &str| {
        let l = s.to_ascii_lowercase();
        let l = l.rsplit(['\\', '/']).next().unwrap_or(&l).to_string();
        l.strip_suffix(".dll").map(str::to_string).unwrap_or(l)
    };
    base(loaded) == base(wanted)
}

pub fn find_module_by_path(path: &Path) -> Option<Module> {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    MODULES
        .lock()
        .unwrap()
        .iter()
        .find(|m| m.path == canonical || m.path == path)
        .cloned()
}

/// Adresse de l'image principale du parent, transmise à un enfant qui
/// exécute le même .exe (#767). Sous Windows, l'ASLR place une image à la
/// même adresse dans tous les processus jusqu'au redémarrage, et le bac à
/// sable de Chromium tue l'enfant suspendu dont l'image n'est pas à la même
/// adresse que la sienne (il y recopie ses variables au même décalage).
pub const SAME_BASE_ENV: &str = "WINLUX_BASE_IMAGE";
static INHERITED_BASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Lu une fois au démarrage, avant le chargement de l'image principale.
pub fn take_inherited_base() {
    if let Some(v) = std::env::var_os(SAME_BASE_ENV) {
        // SAFETY : appelé au démarrage, avant tout autre thread.
        unsafe { std::env::remove_var(SAME_BASE_ENV) };
        let hex = v.to_string_lossy();
        if let Ok(b) = usize::from_str_radix(hex.trim_start_matches("0x"), 16) {
            if b != 0 && b % ALLOCATION_GRANULARITY == 0 {
                INHERITED_BASE.store(b, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}

/// Valeur de `SAME_BASE_ENV` pour un enfant qui lance `exe` : l'adresse de
/// notre image principale s'il s'agit du même fichier.
pub fn base_for_child(exe: &Path) -> Option<String> {
    let main = main_module()?;
    let same = main.path == exe
        || std::fs::canonicalize(exe).is_ok_and(|c| c == main.path)
        || std::fs::canonicalize(&main.path)
            .is_ok_and(|c| Some(c) == std::fs::canonicalize(exe).ok());
    same.then(|| format!("{:x}", main.base))
}

pub fn main_module() -> Option<Module> {
    MODULES.lock().unwrap().first().cloned()
}

pub fn increment_ref(base: usize) {
    let mut mods = MODULES.lock().unwrap();
    if let Some(m) = mods.iter_mut().find(|m| m.base == base) {
        m.refcount = m.refcount.saturating_add(1);
    }
}

#[allow(dead_code)]
pub fn decrement_ref(base: usize) -> Option<u32> {
    let mut mods = MODULES.lock().unwrap();
    if let Some(m) = mods.iter_mut().find(|m| m.base == base) {
        m.refcount = m.refcount.saturating_sub(1);
        Some(m.refcount)
    } else {
        None
    }
}

#[allow(dead_code)]
pub fn remove_module(base: usize) -> Option<Module> {
    let mut mods = MODULES.lock().unwrap();
    if let Some(pos) = mods.iter().position(|m| m.base == base) {
        if pos == 0 {
            return None;
        }
        Some(mods.remove(pos))
    } else {
        None
    }
}

/// Images chargées comme simples données par LoadLibraryEx
/// (LOAD_LIBRARY_AS_DATAFILE, _EXCLUSIVE ou AS_IMAGE_RESOURCE) : sections
/// projetées en lecture seule pour leurs ressources, sans imports, sans
/// relocations ni DllMain. Elles n'apparaissent pas dans MODULES, donc ni
/// GetModuleHandle ni GetProcAddress ne les voient, comme sous Windows.
pub static DATA_IMAGES: Mutex<Vec<Module>> = Mutex::new(Vec::new());

/// Marque des handles de données : Windows renvoie l'adresse de l'image
/// avec le bit 1 (fichier de données) ou 2 (image de ressources).
pub const DATA_HANDLE_BITS: usize = 3;

/// Charge `path` comme données ; renvoie le handle (adresse | `tag`) ou la
/// base du module déjà chargé normalement.
pub fn load_data(path: &Path, tag: usize) -> Result<usize, String> {
    let _serialized = load_lock();
    if let Some(existing) = find_module_by_path(path) {
        increment_ref(existing.base);
        return Ok(existing.base);
    }
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    {
        let mut data = DATA_IMAGES.lock().unwrap();
        if let Some(m) = data.iter_mut().find(|m| m.path == canonical) {
            m.refcount = m.refcount.saturating_add(1);
            return Ok(m.base | tag);
        }
    }
    // Projeté, pas lu : seules les pages des en-têtes et des sections sont
    // touchées, et seule l'image copiée reste ; lire tout le fichier coûtait
    // sa taille en mémoire pour un chargement « ressources seulement »
    // (#3244, comme #3164).
    let file = ImageFile::open(path).map_err(|e| format!("{} : {e}", path.display()))?;
    let pe = PeImage::parse_resources(&file).map_err(|e| format!("{} : {e}", path.display()))?;
    let size = round_up(pe.size_of_image as usize, PAGE);
    let base = unsafe { map_aligned(size).ok_or("mémoire insuffisante pour l'image")? };
    unsafe {
        let dst = std::slice::from_raw_parts_mut(base as *mut u8, size);
        let hs = (pe.size_of_headers as usize).min(file.len()).min(size);
        dst[..hs].copy_from_slice(&file[..hs]);
        for s in &pe.sections {
            if s.raw_size == 0 || s.raw_ptr == 0 || s.raw_ptr as usize >= file.len() {
                // Au-delà de la fin du fichier (.exe tronqué, #1916) : rien à lire.
                continue;
            }
            let start = s.raw_ptr as usize;
            let mut n = (s.raw_size as usize).min(file.len().saturating_sub(start));
            if s.virtual_size != 0 {
                n = n.min(s.virtual_size as usize);
            }
            let d = s.rva as usize;
            if d >= size {
                continue;
            }
            let n = n.min(size - d);
            dst[d..d + n].copy_from_slice(&file[start..start + n]);
        }
        libc::mprotect(base as *mut libc::c_void, size, libc::PROT_READ);
    }
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    trace!("{} chargé comme données à 0x{base:x}", path.display());
    DATA_IMAGES.lock().unwrap().push(Module {
        name,
        path: canonical,
        base,
        size,
        pe,
        tls: None,
        initialized: true,
        refcount: 1,
    });
    Ok(base | tag)
}

/// Image de données qui commence à `base` (bits de marque retirés).
pub fn data_image(handle: usize) -> Option<Module> {
    let base = handle & !DATA_HANDLE_BITS;
    DATA_IMAGES
        .lock()
        .unwrap()
        .iter()
        .find(|m| m.base == base)
        .cloned()
}

/// FreeLibrary d'un handle de données : `None` s'il n'en est pas un.
pub fn free_data(handle: usize) -> Option<()> {
    let base = handle & !DATA_HANDLE_BITS;
    let mut data = DATA_IMAGES.lock().unwrap();
    let pos = data.iter().position(|m| m.base == base)?;
    data[pos].refcount = data[pos].refcount.saturating_sub(1);
    if data[pos].refcount == 0 {
        let m = data.remove(pos);
        unsafe {
            libc::munmap(m.base as *mut libc::c_void, m.size);
        }
    }
    Some(())
}

/// Taille à partir de laquelle une section est projetée depuis le fichier
/// plutôt que copiée (#997).
const FILE_BACKED_MIN: usize = 1 << 20;

/// Fichier PE projeté en lecture seule. Ses pages restent dans le cache du
/// noyau au lieu d'occuper la mémoire du processus (#997).
pub(crate) struct ImageFile {
    file: std::fs::File,
    ptr: *const u8,
    len: usize,
}

impl ImageFile {
    /// Garde le programme principal ouvert pour toute la vie du processus
    /// (#1387) : le contrôle parental (root) lit `/proc/<pid>/fd` et prend
    /// l'empreinte du fichier réellement chargé, quel que soit le chemin
    /// Windows qui l'a désigné (UNC, `\\?\`, lettre montée), l'espace de
    /// montage, ou un fichier mis à sa place depuis. Fermé à l'exec.
    pub(crate) fn keep_open(&self) -> bool {
        use std::os::fd::AsRawFd;
        // SAFETY : duplique un descripteur valide ; le double n'est jamais fermé.
        unsafe { libc::fcntl(self.file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) >= 0 }
    }

    pub(crate) fn open(path: &Path) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len() as usize;
        let ptr = if len == 0 {
            std::ptr::NonNull::<u8>::dangling().as_ptr() as *const u8
        } else {
            let p = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ,
                    libc::MAP_PRIVATE,
                    file.as_raw_fd(),
                    0,
                )
            };
            if p == libc::MAP_FAILED {
                return Err(std::io::Error::last_os_error());
            }
            p as *const u8
        };
        Ok(ImageFile { file, ptr, len })
    }

    /// Projette `len` octets du fichier (depuis `offset`) à l'adresse `at`
    /// de l'image, en copie privée inscriptible. Rend le nombre d'octets
    /// projetés : 0 si la projection échoue (l'appelant copie alors).
    fn map_pages(&self, at: usize, offset: usize, len: usize) -> usize {
        use std::os::fd::AsRawFd;
        if len == 0
            || !offset.is_multiple_of(PAGE)
            || !at.is_multiple_of(PAGE)
            || offset + len > self.len
        {
            return 0;
        }
        let p = unsafe {
            libc::mmap(
                at as *mut _,
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_FIXED,
                self.file.as_raw_fd(),
                offset as libc::off_t,
            )
        };
        if p == libc::MAP_FAILED || p as usize != at {
            return 0;
        }
        len
    }

    /// Comme `map_pages`, pour une section mal alignée dans le .exe : elle
    /// est projetée depuis sa copie alignée de `~/.cache/winlux/images`,
    /// partagée par tous les processus du même programme (#1388).
    fn map_cached(&self, image: &Path, at: usize, offset: usize, len: usize) -> usize {
        use std::os::fd::AsRawFd;
        if len == 0 || !at.is_multiple_of(PAGE) || offset + len > self.len {
            return 0;
        }
        let Ok(meta) = self.file.metadata() else {
            return 0;
        };
        let Some(cache) =
            crate::image_cache::section_file(image, &meta, offset, &self[offset..offset + len])
        else {
            return 0;
        };
        let p = unsafe {
            libc::mmap(
                at as *mut _,
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_FIXED,
                cache.as_raw_fd(),
                0,
            )
        };
        if p == libc::MAP_FAILED || p as usize != at {
            return 0;
        }
        len
    }
}

impl std::ops::Deref for ImageFile {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for ImageFile {
    fn drop(&mut self) {
        if self.len != 0 {
            unsafe {
                libc::munmap(self.ptr as *mut _, self.len);
            }
        }
    }
}

fn round_up(v: usize, a: usize) -> usize {
    (v + a - 1) & !(a - 1)
}

/// Fin de l'espace d'adresses utilisateur d'un processus 64 bits sous
/// Windows (128 Tio, 0x7FFF_FFFF_FFFF). Un noyau à cinq niveaux de pages
/// accepterait une projection au-delà : une image dont l'adresse préférée y
/// tombe est relogée en dessous, comme sous Windows (#1422).
const USER_SPACE_END: usize = 0x8000_0000_0000;

unsafe fn map_at(hint: usize, size: usize, fixed: bool) -> Option<usize> {
    if fixed
        && hint
            .checked_add(size)
            .is_none_or(|end| end > USER_SPACE_END)
    {
        return None;
    }
    let flags =
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | if fixed { libc::MAP_FIXED_NOREPLACE } else { 0 };
    let p = libc::mmap(
        hint as *mut _,
        size,
        libc::PROT_READ | libc::PROT_WRITE,
        flags,
        -1,
        0,
    );
    if p == libc::MAP_FAILED {
        return None;
    }
    if fixed && p as usize != hint {
        // Ancien noyau ignorant MAP_FIXED_NOREPLACE : l'adresse n'est pas celle demandée.
        libc::munmap(p, size);
        return None;
    }
    Some(p as usize)
}

/// Granularité d'allocation de Windows : une image relogée y est toujours
/// placée sur 64 Kio, et coreclr refuse un en-tête dont l'ImageBase ne
/// l'est pas (PEDecoder::CheckNTHeaders).
const ALLOCATION_GRANULARITY: usize = 0x10000;

/// Réserve `size` octets à une adresse alignée sur la granularité
/// d'allocation de Windows, en rendant au noyau les marges inutilisées.
unsafe fn map_aligned(size: usize) -> Option<usize> {
    let raw = map_at(0, size + ALLOCATION_GRANULARITY, false)?;
    let base = round_up(raw, ALLOCATION_GRANULARITY);
    if base > raw {
        libc::munmap(raw as *mut _, base - raw);
    }
    let tail = raw + size + ALLOCATION_GRANULARITY - (base + size);
    if tail > 0 {
        libc::munmap((base + size) as *mut _, tail);
    }
    Some(base)
}

/// Verrou de chargement, réentrant pour le même thread : deux threads qui
/// appellent LoadLibrary en même temps sont sérialisés (comme par le verrou
/// du chargeur Windows), mais un module chargé depuis la résolution des
/// imports ou depuis DllMain reprend le verrou sans s'interbloquer.
struct LoadLock {
    state: Mutex<(Option<std::thread::ThreadId>, usize)>,
    released: std::sync::Condvar,
}
static LOAD_LOCK: LoadLock = LoadLock {
    state: Mutex::new((None, 0)),
    released: std::sync::Condvar::new(),
};
struct LoadGuard;
impl Drop for LoadGuard {
    fn drop(&mut self) {
        let mut s = LOAD_LOCK
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.1 -= 1;
        if s.1 == 0 {
            s.0 = None;
            LOAD_LOCK.released.notify_all();
        }
    }
}
fn load_lock() -> LoadGuard {
    let me = std::thread::current().id();
    let mut s = LOAD_LOCK
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    while s.0.is_some_and(|owner| owner != me) {
        s = LOAD_LOCK
            .released
            .wait(s)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
    s.0 = Some(me);
    s.1 += 1;
    LoadGuard
}

/// Charge un module et toutes ses dépendances. Renvoie l'index dans MODULES.
pub fn load(path: &Path, force_reloc: bool) -> Result<Module, String> {
    let _serialized = load_lock();
    if let Some(existing) = find_module_by_path(path) {
        increment_ref(existing.base);
        return Ok(existing);
    }
    let m = load_unlocked(path, force_reloc)?;
    let before: Vec<usize> = MODULES.lock().unwrap().iter().map(|x| x.base).collect();
    // Une liaison qui échoue (import introuvable, protection impossible) ne
    // laisse pas un module à moitié lié dans la liste : GetModuleHandle ne
    // doit pas le trouver et un nouveau LoadLibrary doit réessayer.
    let linked = if m.pe.il_only32 {
        protect(&m)
    } else {
        resolve_imports(&m).and_then(|()| protect(&m))
    };
    if let Err(e) = linked {
        remove_module(m.base);
        crate::image_lock::release(path);
        crate::ldr::sync();
        if let Some(t) = &m.tls {
            free_tls_slot(t.slot);
        }
        crate::dlls::kernel32::unregister_image(m.base);
        unsafe {
            libc::munmap(m.base as *mut libc::c_void, m.size);
        }
        return Err(e);
    }
    // Une référence par DLL réelle importée : celle qu'on vient de charger
    // pour nous a déjà la sienne (son premier chargement), une DLL déjà là
    // en prend une de plus.
    let mut deps: Vec<usize> = Vec::new();
    for name in m.import_names() {
        if let Some(d) = find_module_by_name(&name) {
            if d.base != m.base && !deps.contains(&d.base) {
                if before.contains(&d.base) {
                    increment_ref(d.base);
                }
                deps.push(d.base);
            }
        }
    }
    if !deps.is_empty() {
        DEPENDENCIES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((m.base, deps));
    }
    Ok(m)
}

/// Projette l'image et l'ajoute à MODULES ; la liaison (imports, protections)
/// reste à faire par `load`.
/// Le prochain chargement est celui du programme principal (#1387) : le
/// fichier même qui est projeté reste ouvert, pour le contrôle parental.
static KEEP_NEXT_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn keep_next_open() {
    KEEP_NEXT_OPEN.store(true, std::sync::atomic::Ordering::SeqCst);
}

fn load_unlocked(path: &Path, force_reloc: bool) -> Result<Module, String> {
    // Projection du fichier, pas une copie en mémoire (#997) : claude.exe
    // pèse 300 Mo, et la copie s'ajoutait à l'image elle-même.
    let file = ImageFile::open(path).map_err(|e| format!("{} : {e}", path.display()))?;
    if KEEP_NEXT_OPEN.swap(false, std::sync::atomic::Ordering::SeqCst) && !file.keep_open() {
        return Err(format!(
            "{} : programme impossible à garder ouvert",
            path.display()
        ));
    }
    let pe = PeImage::parse_il_only(&file).map_err(|e| format!("{} : {e}", path.display()))?;
    if !pe.il_only32 && pe.x86 != crate::wow32::active() {
        return Err(format!(
            "{} : {}",
            path.display(),
            if pe.x86 {
                "DLL 32 bits, impossible à charger dans un programme 64 bits"
            } else {
                "DLL 64 bits, impossible à charger dans un programme 32 bits"
            }
        ));
    }
    let size = round_up(pe.size_of_image as usize, PAGE);
    let relocs_stripped = pe.characteristics & 0x0001 != 0;
    let has_relocs = pe.dir(DIR_BASERELOC).size != 0;

    let base = unsafe {
        let preferred = if pe.il_only32 {
            // Assembly IL seul : n'importe où, comme le fait Windows 64 bits.
            Some(map_aligned(size).ok_or("mémoire insuffisante pour l'image")?)
        } else if pe.x86 {
            // Programme 32 bits : son adresse préférée (sous 2 Go en
            // général) d'abord, sinon n'importe où sous la limite.
            map_at(pe.image_base as usize, size, true)
        } else if force_reloc && has_relocs {
            // Même .exe que le parent : à la même adresse que chez lui.
            match INHERITED_BASE.swap(0, std::sync::atomic::Ordering::Relaxed) {
                0 => None,
                b => map_at(b, size, true),
            }
        } else {
            map_at(pe.image_base as usize, size, true)
        };
        match preferred {
            Some(b) => b,
            // Sans table de relocations mais sans IMAGE_FILE_RELOCS_STRIPPED,
            // l'image n'a aucune adresse à corriger : Windows la place
            // ailleurs (assemblies .NET générées, comme celles de Paint.NET).
            None if !relocs_stripped && !has_relocs => {
                map_aligned(size).ok_or("mémoire insuffisante pour l'image")?
            }
            None if relocs_stripped => {
                return Err(format!(
                    "{} : impossible de placer l'image à son adresse fixe 0x{:x} et elle n'a pas de relocations",
                    path.display(),
                    pe.image_base
                ))
            }
            None => map_aligned(size).ok_or("mémoire insuffisante pour l'image")?,
        }
    };
    // Jusqu'au succès, toute sortie en erreur (section hors du fichier,
    // relocation invalide) rend la projection : un LoadLibrary refusé ne
    // doit pas laisser l'image en mémoire, et un programme qui réessaie en
    // boucle ne doit pas l'accumuler.
    let mut projection = Projection { base, size };
    if pe.x86 && base + size > crate::wow32::limit() {
        return Err(format!(
            "{} : pas de place sous 0x{:x} pour l'image 32 bits",
            path.display(),
            crate::wow32::limit()
        ));
    }
    trace!(
        "chargement de {} à 0x{base:x} (préférée 0x{:x}, {} octets)",
        path.display(),
        pe.image_base,
        size
    );

    // En-têtes puis sections.
    unsafe {
        let dst = std::slice::from_raw_parts_mut(base as *mut u8, size);
        let hs = (pe.size_of_headers as usize).min(file.len());
        dst[..hs].copy_from_slice(&file[..hs]);
        for s in &pe.sections {
            if s.raw_size == 0 || s.characteristics & SCN_CNT_UNINITIALIZED != 0 && s.raw_ptr == 0 {
                continue;
            }
            let start = s.raw_ptr as usize;
            // Données de section au-delà de la fin du fichier : .exe tronqué.
            // Windows refuse l'image (ERROR_BAD_EXE_FORMAT) ; ici aussi, au
            // lieu de paniquer sur la tranche (#1916).
            if start >= file.len() {
                return Err(format!(
                    "{} : fichier tronqué ({} octets), la section {} commence à {start} (image invalide)",
                    path.display(),
                    file.len(),
                    s.name
                ));
            }
            let mut n = (s.raw_size as usize).min(file.len().saturating_sub(start));
            if s.virtual_size != 0 {
                n = n.min(s.virtual_size as usize);
            }
            let d = s.rva as usize;
            if d + n > size {
                return Err(format!(
                    "{} : section {} déborde de l'image",
                    path.display(),
                    s.name
                ));
            }
            // Grande section alignée sur la page dans le fichier (le code
            // JavaScript embarqué de claude.exe, 170 Mo) : ses pages sont
            // projetées depuis le fichier, comme le fait Windows pour une
            // image. Le noyau ne les lit qu'au besoin et peut les rendre sous
            // pression mémoire ; une écriture en fait une copie privée.
            // Section mal alignée dans le fichier (le code de claude.exe,
            // 161 Mo) : projetée depuis une copie alignée en cache, au lieu
            // d'une copie anonyme par processus (#1388).
            let mapped = if n < FILE_BACKED_MIN || !d.is_multiple_of(PAGE) {
                0
            } else if start.is_multiple_of(PAGE) {
                file.map_pages(base + d, start, n / PAGE * PAGE)
            } else {
                file.map_cached(path, base + d, start, n / PAGE * PAGE)
            };
            dst[d + mapped..d + n].copy_from_slice(&file[start + mapped..start + n]);
        }
    }

    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut m = Module {
        name,
        path: std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
        base,
        size,
        pe,
        tls: None,
        initialized: false,
        refcount: 1,
    };

    if m.pe.il_only32 {
        // Ni relocations, ni imports (mscoree), ni point d'entrée : le CLR
        // lit les métadonnées directement dans l'image projetée.
        projection.garder();
        crate::image_lock::hold(path);
        MODULES.lock().unwrap().push(m.clone());
        crate::ldr::sync();
        return Ok(m);
    }
    let delta = base.wrapping_sub(m.pe.image_base as usize);
    if delta != 0 {
        apply_relocations(&m, delta)?;
        // ImageBase dans l'en-tête en mémoire reflète la vraie adresse, comme
        // sous Windows. e_lfanew vient du fichier : s'il désigne un point
        // hors des en-têtes projetés (au-delà de SizeOfImage), l'écriture
        // tomberait dans une autre projection ou une page absente.
        let pe_off = unsafe { ((base + 0x3c) as *const u32).read_unaligned() } as usize;
        let (champ, largeur) = if m.pe.x86 {
            (pe_off + 24 + 28, 4)
        } else {
            (pe_off + 24 + 24, 8)
        };
        let entetes = (m.pe.size_of_headers as usize).min(size);
        if champ.checked_add(largeur).is_some_and(|fin| fin <= entetes) {
            unsafe {
                if m.pe.x86 {
                    ((base + champ) as *mut u32).write_unaligned(base as u32);
                } else {
                    ((base + champ) as *mut u64).write_unaligned(base as u64);
                }
            }
        }
    }
    m.tls = if m.pe.x86 {
        read_tls32(&m)
    } else {
        read_tls(&m)
    }
    .map(|mut t| {
        t.slot = alloc_tls_slot();
        t
    });

    projection.garder();
    // Image en cours d'exécution : plus d'écriture ni de troncature tant que
    // ce processus vit, comme sous Windows (#1917). Posé une fois l'image
    // acceptée : un chargement refusé ne verrouille pas le fichier.
    crate::image_lock::hold(path);
    MODULES.lock().unwrap().push(m.clone());
    crate::ldr::sync();
    Ok(m)
}

/// Projection d'une image en cours de chargement, rendue au noyau si le
/// chargement échoue avant `garder`.
struct Projection {
    base: usize,
    size: usize,
}

impl Projection {
    fn garder(&mut self) {
        self.size = 0;
    }
}

impl Drop for Projection {
    fn drop(&mut self) {
        if self.size != 0 {
            libc_munmap(self.base, self.size);
        }
    }
}

fn apply_relocations(m: &Module, delta: usize) -> Result<(), String> {
    let d = m.pe.dir(DIR_BASERELOC);
    let b = m.bytes();
    let mut off = d.rva as usize;
    let end = off + d.size as usize;
    let mut count = 0usize;
    while off + 8 <= end {
        let page = rd32(b, off).ok_or("relocations tronquées")? as usize;
        let bsize = rd32(b, off + 4).ok_or("relocations tronquées")? as usize;
        if bsize < 8 {
            break;
        }
        for i in 0..(bsize - 8) / 2 {
            let e = rd16(b, off + 8 + i * 2).ok_or("relocations tronquées")?;
            let (ty, ofs) = (e >> 12, (e & 0xfff) as usize);
            let addr = m.base + page + ofs;
            if page + ofs + 8 > m.size && ty != 0 {
                return Err("relocation hors de l'image".into());
            }
            unsafe {
                match ty {
                    0 => {}
                    10 => {
                        let p = addr as *mut u64;
                        p.write_unaligned(p.read_unaligned().wrapping_add(delta as u64));
                    }
                    3 => {
                        let p = addr as *mut u32;
                        p.write_unaligned(p.read_unaligned().wrapping_add(delta as u32));
                    }
                    t => return Err(format!("type de relocation {t} non pris en charge")),
                }
            }
            count += 1;
        }
        off += bsize;
    }
    trace!("{} relocations appliquées (décalage 0x{delta:x})", count);
    Ok(())
}

fn read_tls(m: &Module) -> Option<TlsInfo> {
    let d = m.pe.dir(DIR_TLS);
    if d.rva == 0 {
        return None;
    }
    let b = m.bytes();
    let o = d.rva as usize;
    Some(TlsInfo {
        raw_start: rd64(b, o)? as usize,
        raw_end: rd64(b, o + 8)? as usize,
        index_addr: rd64(b, o + 16)? as usize,
        callbacks_addr: rd64(b, o + 24)? as usize,
        zero_fill: rd32(b, o + 32)? as usize,
        slot: usize::MAX,
    })
}

/// Répertoire TLS d'une image x86 : mêmes champs sur 4 octets.
fn read_tls32(m: &Module) -> Option<TlsInfo> {
    let d = m.pe.dir(DIR_TLS);
    if d.rva == 0 {
        return None;
    }
    let b = m.bytes();
    let o = d.rva as usize;
    Some(TlsInfo {
        raw_start: rd32(b, o)? as usize,
        raw_end: rd32(b, o + 4)? as usize,
        index_addr: rd32(b, o + 8)? as usize,
        callbacks_addr: rd32(b, o + 12)? as usize,
        zero_fill: rd32(b, o + 16)? as usize,
        slot: usize::MAX,
    })
}

enum Want {
    Name(String),
    Ordinal(u16),
}

/// Résout un import : DLL maison d'abord, puis DLL réelle à côté du .exe.
fn resolve_one(dll: &str, want: &Want, importer: &Module) -> Result<usize, String> {
    let ndll = dlls::normalize(dll);
    // Redistribuables (msvcp140…) : la vraie DLL, si une appli ou un
    // installeur l'a déposée, est plus complète que la version maison.
    let real_first = dlls::prefers_real_file(&ndll)
        && (find_module_by_name(dll).is_some() || find_dll_file(dll, &importer.path).is_some());
    if dlls::is_builtin(&ndll) && !real_first {
        if importer.pe.x86 {
            let n = match want {
                Want::Name(n) => n.clone(),
                // Import par numéro d'ordre (comctl32 #410…, #2876).
                Want::Ordinal(o) => format!("#{o}"),
            };
            if let Some(stub) = crate::wow32::override_stub(dll, &n) {
                return Ok(stub);
            }
        }
        let found = match want {
            Want::Name(n) => dlls::lookup(&ndll, n),
            // Les DLL intégrées exportent leurs ordinaux sous le nom « #n ».
            Want::Ordinal(o) => dlls::lookup(&ndll, &format!("#{o}")),
        };
        let label = match want {
            Want::Name(n) => n.clone(),
            Want::Ordinal(o) => format!("#{o}"),
        };
        return Ok(match found {
            Some(a) => {
                if importer.pe.x86 {
                    let traced = thunks::api_trace(dll, &label, a);
                    crate::wow32::import_stub(dll, &label, a, traced)
                } else {
                    thunks::api_export(dll, &label, a)
                }
            }
            None => {
                let stub = thunks::missing_stub(dll, &label);
                if importer.pe.x86 {
                    crate::wow32::missing_stub(dll, &label, stub)
                } else {
                    stub
                }
            }
        });
    }
    let module = match find_module_by_name(dll) {
        Some(m) => m,
        None => {
            let p = find_dll_file(dll, &importer.path).ok_or_else(|| {
                format!("DLL introuvable : {dll} (ni intégrée à Winlux, ni présente à côté du programme)")
            })?;
            load(&p, false)?
        }
    };
    if module.pe.x86 != importer.pe.x86 {
        return Err(format!(
            "{dll} : DLL {} bits, importée par un module {} bits",
            if module.pe.x86 { 32 } else { 64 },
            if importer.pe.x86 { 32 } else { 64 }
        ));
    }
    let r = match want {
        Want::Name(n) => export_by_name(&module, n),
        Want::Ordinal(o) => export_by_ordinal(&module, *o as u32),
    };
    Ok(match r {
        Some(a) => a,
        None => {
            let label = match want {
                Want::Name(n) => n.clone(),
                Want::Ordinal(o) => format!("#{o}"),
            };
            let stub = thunks::missing_stub(dll, &label);
            if importer.pe.x86 {
                crate::wow32::missing_stub(dll, &label, stub)
            } else {
                stub
            }
        }
    })
}

/// `C:\Windows\System32` côté Linux.
pub fn system32_dir() -> PathBuf {
    crate::paths::to_linux("C:\\Windows\\System32")
}

pub fn find_dll_file(dll: &str, importer: &Path) -> Option<PathBuf> {
    if dll.contains(['/', '\\']) || dll.as_bytes().get(1) == Some(&b':') {
        let path = crate::paths::to_linux(dll);
        if path.is_file() {
            return Some(path);
        }
        if path.extension().is_none() {
            let path = crate::paths::to_linux(&format!("{dll}.dll"));
            if path.is_file() {
                return Some(path);
            }
        }
        return None;
    }
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(scoped) = DLL_SEARCH.with(|slot| slot.borrow().clone()) {
        dirs = scoped;
    } else {
        if let Some(d) = importer.parent() {
            dirs.push(d.to_path_buf());
        }
        // Windows cherche les dépendances dans le dossier du .exe, pas dans
        // celui de la DLL qui les importe : les modules d'Audacity rangés
        // dans modules\ trouvent ainsi ogg.dll posée à côté d'Audacity.exe.
        if let Some(d) = main_module().and_then(|m| m.path.parent().map(Path::to_path_buf)) {
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        // SetDllDirectory : son dossier vient juste après celui de
        // l'appli et retire le dossier courant de la recherche (Xonotic
        // range zlib1.dll et ses autres DLL dans bin64\). Avec
        // SetDefaultDllDirectories(USER_DIRS ou DEFAULT_DIRS), les dossiers
        // d'AddDllDirectory sont cherchés eux aussi.
        let (directory, user_dirs) = user_search(|u| {
            let user = if u.default_flags & (0x400 | 0x1000) != 0 {
                u.added.iter().map(|(_, p)| p.clone()).collect()
            } else {
                Vec::new()
            };
            (u.directory.clone(), user)
        });
        if let Some(d) = directory.as_ref().filter(|d| !d.as_os_str().is_empty()) {
            dirs.push(d.clone());
        }
        dirs.extend(user_dirs);
        // Ordre de Windows : dossier de l'appli, puis System32 (où les
        // installeurs déposent les redistribuables), puis le dossier courant.
        dirs.push(system32_dir());
        if directory.is_none() {
            if let Ok(c) = std::env::current_dir() {
                dirs.push(c);
            }
        }
        if let Some(path) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&path));
        }
    }
    let want = dll.to_ascii_lowercase();
    let want_dll = if want.ends_with(".dll") {
        want.clone()
    } else {
        format!("{want}.dll")
    };
    // Assemblies du manifeste de l'exe (partagées dans WinSxS, puis
    // privées) : elles passent avant le dossier de l'appli (#3195, #1113).
    if DLL_SEARCH.with(|slot| slot.borrow().is_none()) {
        if let Some(p) = private_assembly_file(&want, &want_dll) {
            return Some(p);
        }
        // Une DLL a son propre manifeste (mfc80.dll dépend de
        // Microsoft.VC80.CRT) : ses assemblies partagées valent pour ses
        // imports (#1113).
        if let Some(m) = find_module_by_path(importer)
            .filter(|m| main_module().is_none_or(|exe| exe.base != m.base))
        {
            if let Some(text) = dlls::resource::dll_manifest(m.base) {
                if let Some((_, p)) = shared_assembly_files(&text, &winsxs_dir(), m.pe.x86)
                    .into_iter()
                    .find(|(n, _)| *n == want || *n == want_dll)
                {
                    return Some(p);
                }
            }
        }
    }
    for d in dirs {
        // Windows ignore la casse : on cherche sans en tenir compte.
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                if n == want || n == want_dll {
                    return Some(e.path());
                }
            }
        }
    }
    // Écart voulu : une CRT Visual C++ 2005/2008 chargée sans manifeste
    // (LoadLibrary depuis une DLL, manifeste absent) se prend dans WinSxS,
    // où l'installe son redistribuable (#1113).
    let x86 = find_module_by_path(importer)
        .or_else(main_module)
        .is_none_or(|m| m.pe.x86);
    winsxs_runtime_file(&winsxs_dir(), &want_dll, x86)
}

/// Fichiers des assemblies privées déclarées par le manifeste de l'exe,
/// calculés une fois par exe (clé : son adresse de base).
static PRIVATE_ASSEMBLIES: Mutex<Option<(usize, Vec<(String, PathBuf)>)>> = Mutex::new(None);

/// Learn, « Assembly Searching Sequence » : une assembly privée nommée
/// `<nom>` se cherche dans `<appdir>\<nom>.dll`, `<appdir>\<nom>.manifest`,
/// `<appdir>\<nom>\<nom>.dll` puis `<appdir>\<nom>\<nom>.manifest` ; les
/// `<file name=…>` de son manifeste se chargent depuis le dossier de ce
/// manifeste. Chromium installé range ainsi chrome_elf.dll dans
/// `Application\<version>\` (#3195).
fn private_assembly_file(want: &str, want_dll: &str) -> Option<PathBuf> {
    let exe = main_module()?;
    let mut g = PRIVATE_ASSEMBLIES.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().map(|(b, _)| *b) != Some(exe.base) {
        let manifest = dlls::resource::manifest(exe.base).or_else(|| {
            let mut side = exe.path.clone().into_os_string();
            side.push(".manifest");
            std::fs::read_to_string(side).ok()
        });
        // Assemblies partagées (WinSxS) d'abord, puis privées : Learn,
        // « Assembly Searching Sequence » (#1113).
        let files = match (manifest, exe.path.parent()) {
            (Some(m), Some(appdir)) => {
                let mut files = shared_assembly_files(&m, &winsxs_dir(), exe.pe.x86);
                files.extend(private_assembly_files(&m, appdir));
                files
            }
            _ => Vec::new(),
        };
        *g = Some((exe.base, files));
    }
    let (_, files) = g.as_ref()?;
    files
        .iter()
        .find(|(n, _)| n == want || n == want_dll)
        .map(|(_, p)| p.clone())
}

/// (nom en minuscules, chemin) de chaque fichier des assemblies privées
/// dont dépend `manifest`, résolues sous `appdir`.
pub fn private_assembly_files(manifest: &str, appdir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for dep in manifest.split("<dependentAssembly").skip(1) {
        let dep = dep.split("</dependentAssembly").next().unwrap_or(dep);
        let Some(identity) = xml_tag(dep, "assemblyIdentity") else {
            continue;
        };
        let Some(name) = xml_attr(identity, "name") else {
            continue;
        };
        if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
            continue;
        }
        let sub = child_ci(appdir, &name);
        // Étapes 2 et 4 : une DLL qui porte le nom de l'assembly.
        for dir in [Some(appdir.to_path_buf()), sub.clone()]
            .into_iter()
            .flatten()
        {
            if let Some(p) = child_ci(&dir, &format!("{name}.dll")) {
                out.push((format!("{}.dll", name.to_ascii_lowercase()), p));
            }
        }
        // Étapes 3 et 5 : un manifeste qui liste les fichiers.
        for dir in [Some(appdir.to_path_buf()), sub].into_iter().flatten() {
            let Some(m) = child_ci(&dir, &format!("{name}.manifest")) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&m) else {
                continue;
            };
            for f in text.split("<file").skip(1) {
                if !f.starts_with(|c: char| c.is_ascii_whitespace()) {
                    continue;
                }
                let tag = f.split('>').next().unwrap_or("");
                let Some(file) = xml_attr(tag, "name") else {
                    continue;
                };
                if file.contains(['/', '\\']) {
                    continue;
                }
                if let Some(p) = child_ci(&dir, &file) {
                    out.push((file.to_ascii_lowercase(), p));
                }
            }
            break;
        }
    }
    out
}

/// `C:\Windows\WinSxS` côté Linux.
fn winsxs_dir() -> PathBuf {
    crate::paths::to_linux("C:\\Windows\\WinSxS")
}

/// Version d'assembly `a.b.c.d`.
fn assembly_version(s: &str) -> Option<[u16; 4]> {
    let mut v = [0u16; 4];
    let mut parts = s.trim().split('.');
    for slot in &mut v {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}

/// Dossiers et fichiers de `dir` (nom en minuscules, chemin).
fn entries_ci(dir: &Path) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().to_ascii_lowercase(),
                        e.path(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Version demandée après la stratégie d'éditeur (Learn, « Publisher
/// Configuration Files ») : un `<bindingRedirect oldVersion="a-b"
/// newVersion="c"/>` posé dans WinSxS par l'installeur de l'assembly. Le
/// dossier de la stratégie se nomme
/// `<arch>_policy.<majeur>.<mineur>.<nom>_<jeton>_…`, rangé directement
/// dans WinSxS (Vista et suivants, manifeste aussi dans `Manifests\`) ou
/// dans `Policies\` (XP, fichiers `<version>.policy`). La plus haute
/// redirection qui couvre la version demandée l'emporte.
fn publisher_policy(
    winsxs: &[(String, PathBuf)],
    root: &Path,
    prefix: &str,
    version: [u16; 4],
) -> [u16; 4] {
    let mut files = Vec::new();
    let policies = child_ci(root, "Policies")
        .map(|d| entries_ci(&d))
        .unwrap_or_default();
    for (n, p) in winsxs.iter().chain(policies.iter()) {
        if n.starts_with(prefix) && p.is_dir() {
            files.extend(entries_ci(p));
        }
    }
    if let Some(manifests) = child_ci(root, "Manifests") {
        files.extend(
            entries_ci(&manifests)
                .into_iter()
                .filter(|(n, _)| n.starts_with(prefix)),
        );
    }
    let mut best: Option<[u16; 4]> = None;
    for (n, p) in files {
        if !(n.ends_with(".policy") || n.ends_with(".manifest")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        for tag in text.split("<bindingRedirect").skip(1) {
            let tag = tag.split('>').next().unwrap_or("");
            let (Some(old), Some(new)) = (xml_attr(tag, "oldVersion"), xml_attr(tag, "newVersion"))
            else {
                continue;
            };
            let Some(new) = assembly_version(&new) else {
                continue;
            };
            let (low, high) = match old.split_once('-') {
                Some((a, b)) => (assembly_version(a), assembly_version(b)),
                None => (assembly_version(&old), assembly_version(&old)),
            };
            let (Some(low), Some(high)) = (low, high) else {
                continue;
            };
            if low <= version && version <= high && best.is_none_or(|b| new > b) {
                best = Some(new);
            }
        }
    }
    best.unwrap_or(version)
}

/// (nom en minuscules, chemin) de chaque fichier des assemblies partagées
/// (celles qui ont un `publicKeyToken`) dont dépend `manifest`, trouvées
/// dans `winsxs` (#1113). Learn, « Assembly Searching Sequence » : une
/// assembly partagée se cherche d'abord dans WinSxS, après la stratégie
/// d'éditeur, dans le dossier `<arch>_<nom>_<jeton>_<version>_<langue>_…`
/// (Vista et suivants, langue `none` pour une assembly neutre ; `x-ww`
/// sous XP). Écart voulu avec Windows : sans dossier de la version exacte,
/// la plus haute version installée de même majeur.mineur, plus récente que
/// celle demandée, est prise.
pub fn shared_assembly_files(manifest: &str, winsxs: &Path, x86: bool) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut listing: Option<Vec<(String, PathBuf)>> = None;
    for dep in manifest.split("<dependentAssembly").skip(1) {
        let dep = dep.split("</dependentAssembly").next().unwrap_or(dep);
        let Some(identity) = xml_tag(dep, "assemblyIdentity") else {
            continue;
        };
        let attr = |a: &str| xml_attr(identity, a).map(|v| v.trim().to_ascii_lowercase());
        let (Some(name), Some(token), Some(version)) = (
            attr("name"),
            attr("publicKeyToken"),
            attr("version").as_deref().and_then(assembly_version),
        ) else {
            continue;
        };
        // Noms reconstruits en chemin : ni séparateur ni « .. ».
        let safe = |s: &str| {
            !s.is_empty()
                && !s.contains("..")
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        };
        if !safe(&name) || !safe(&token) || token == "null" {
            continue;
        }
        let arch = match attr("processorArchitecture").as_deref() {
            None | Some("") | Some("*") => if x86 { "x86" } else { "amd64" }.to_string(),
            Some(a) if safe(a) => a.to_string(),
            Some(_) => continue,
        };
        let language = attr("language").filter(|l| !l.is_empty() && l != "*" && l != "neutral");
        let entries = listing.get_or_insert_with(|| entries_ci(winsxs));
        let policy = format!(
            "{arch}_policy.{}.{}.{name}_{token}_",
            version[0], version[1]
        );
        let version = publisher_policy(entries, winsxs, &policy, version);
        let prefix = format!("{arch}_{name}_{token}_");
        let mut exact = None;
        let mut higher: Option<([u16; 4], PathBuf)> = None;
        for (n, p) in entries.iter() {
            let Some(rest) = n.strip_prefix(&prefix) else {
                continue;
            };
            let mut parts = rest.split('_');
            let (Some(v), Some(lang)) = (parts.next().and_then(assembly_version), parts.next())
            else {
                continue;
            };
            let lang_ok = match &language {
                Some(l) => lang == l,
                None => lang == "none" || lang == "x-ww",
            };
            if !lang_ok || !p.is_dir() {
                continue;
            }
            if v == version {
                exact = Some(p.clone());
            } else if v[..2] == version[..2]
                && v > version
                && higher.as_ref().is_none_or(|(h, _)| v > *h)
            {
                higher = Some((v, p.clone()));
            }
        }
        let Some(dir) = exact.or(higher.map(|(_, p)| p)) else {
            continue;
        };
        out.extend(entries_ci(&dir).into_iter().filter(|(_, p)| p.is_file()));
    }
    out
}

/// Assembly WinSxS des bibliothèques Visual C++ 2005 et 2008 (`msvcp80`,
/// `mfc90u`…), pour `winsxs_runtime_file`.
fn runtime_assembly(dll: &str) -> Option<String> {
    let stem = dll.strip_suffix(".dll")?;
    for ver in ["80", "90"] {
        let Some(head) = stem.strip_suffix(ver).or_else(|| {
            ["u", "d", "ud"]
                .iter()
                .find_map(|s| stem.strip_suffix(s)?.strip_suffix(ver))
        }) else {
            continue;
        };
        let family = match head {
            "msvcr" | "msvcp" | "msvcm" => "crt",
            "mfc" | "mfcm" => "mfc",
            "atl" => "atl",
            _ => continue,
        };
        return Some(format!("microsoft.vc{ver}.{family}"));
    }
    None
}

/// `dll` (en minuscules) d'une bibliothèque Visual C++ 2005/2008, dans la
/// plus haute version de son assembly installée dans `winsxs` pour
/// l'architecture voulue, quel que soit le jeton (#1113).
pub fn winsxs_runtime_file(winsxs: &Path, dll: &str, x86: bool) -> Option<PathBuf> {
    let name = runtime_assembly(dll)?;
    let prefix = format!("{}_{name}_", if x86 { "x86" } else { "amd64" });
    let mut best: Option<([u16; 4], PathBuf)> = None;
    for (n, dir) in entries_ci(winsxs) {
        let Some(rest) = n.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts = rest.split('_').skip(1);
        let (Some(v), Some(lang)) = (parts.next().and_then(assembly_version), parts.next()) else {
            continue;
        };
        if !(lang == "none" || lang == "x-ww") || best.as_ref().is_some_and(|(b, _)| *b >= v) {
            continue;
        }
        if let Some((_, f)) = entries_ci(&dir)
            .into_iter()
            .find(|(f, p)| f == dll && p.is_file())
        {
            best = Some((v, f));
        }
    }
    best.map(|(_, p)| p)
}

/// Contenu de la première balise `<tag …>` de `xml`.
fn xml_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{tag}"))? + tag.len() + 1;
    let rest = &xml[start..];
    Some(&rest[..rest.find('>').unwrap_or(rest.len())])
}

/// Valeur de l'attribut `attr` (guillemets simples ou doubles).
fn xml_attr(tag: &str, attr: &str) -> Option<String> {
    let mut rest = tag;
    while let Some(i) = rest.find(attr) {
        let before_ok = i == 0 || rest.as_bytes()[i - 1].is_ascii_whitespace();
        let after = rest[i + attr.len()..].trim_start();
        if before_ok {
            if let Some(after) = after.strip_prefix('=') {
                let after = after.trim_start();
                let q = after.chars().next()?;
                if q == '"' || q == '\'' {
                    let v = &after[1..];
                    return Some(v[..v.find(q)?].to_string());
                }
            }
        }
        rest = &rest[i + attr.len()..];
    }
    None
}

/// Entrée de `dir` nommée `name`, sans tenir compte de la casse.
fn child_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let want = name.to_ascii_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().to_ascii_lowercase() == want)
        .map(|e| e.path())
}

fn resolve_imports(m: &Module) -> Result<(), String> {
    let b = m.bytes();
    let d = m.pe.dir(DIR_IMPORT);
    if d.rva != 0 {
        let mut o = d.rva as usize;
        loop {
            let ilt = rd32(b, o).ok_or("imports tronqués")? as usize;
            let name = rd32(b, o + 12).ok_or("imports tronqués")?;
            let iat = rd32(b, o + 16).ok_or("imports tronqués")? as usize;
            if name == 0 && iat == 0 {
                break;
            }
            let dll = m.cstr_at(name).ok_or("nom de DLL illisible")?;
            fill_thunks(m, &dll, if ilt != 0 { ilt } else { iat }, iat)?;
            o = o.checked_add(20).ok_or("table des imports trop grande")?;
        }
    }
    // A linker-generated delay thunk calls the PE's __delayLoadHelper2 on first
    // use. Do not replace it or eagerly load optional DLLs: the application may
    // never need them, or may implement its own failure/fallback hooks.
    let d = m.pe.dir(DIR_DELAY_IMPORT);
    if d.rva != 0 {
        let mut o = d.rva as usize;
        let end = o
            .checked_add(d.size as usize)
            .filter(|end| *end <= m.size)
            .ok_or("répertoire d'imports différés hors de l'image")?;
        loop {
            if o.checked_add(32).is_none_or(|next| next > end) {
                return Err("descripteur d'import différé tronqué".into());
            }
            let attrs = rd32(b, o).ok_or("imports différés tronqués")?;
            let name = rd32(b, o + 4).ok_or("imports différés tronqués")?;
            let hmod = rd32(b, o + 8).ok_or("imports différés tronqués")?;
            let iat = rd32(b, o + 12).ok_or("imports différés tronqués")?;
            let int = rd32(b, o + 16).ok_or("imports différés tronqués")?;
            if name == 0 && iat == 0 && int == 0 {
                break;
            }
            if attrs & !1 != 0 {
                return Err("attributs d'import différé invalides".into());
            }
            let name = delay_rva(m, attrs, name)?;
            let hmod = delay_rva(m, attrs, hmod)?;
            let iat = delay_rva(m, attrs, iat)?;
            let int = delay_rva(m, attrs, int)?;
            let dll = m.cstr_at(name as u32).ok_or("nom de DLL illisible")?;
            if name == 0 || iat == 0 || int == 0 || dll.is_empty() {
                return Err("table d'import différé invalide".into());
            }
            if hmod != 0 && hmod.checked_add(8).is_none_or(|end| end > m.size) {
                return Err("handle d'import différé hors de l'image".into());
            }
            let bound = delay_rva(
                m,
                attrs,
                rd32(b, o + 20).ok_or("imports différés tronqués")?,
            )?;
            let unload = delay_rva(
                m,
                attrs,
                rd32(b, o + 24).ok_or("imports différés tronqués")?,
            )?;
            let width = if m.pe.x86 { 4 } else { 8 };
            let rd = |b: &[u8], o: usize| {
                if m.pe.x86 {
                    rd32(b, o).map(u64::from)
                } else {
                    rd64(b, o)
                }
            };
            let mut index = 0usize;
            loop {
                let offset = index
                    .checked_mul(width)
                    .ok_or("table différée trop grande")?;
                let source = int
                    .checked_add(offset)
                    .ok_or("table différée trop grande")?;
                let target = iat
                    .checked_add(offset)
                    .ok_or("table différée trop grande")?;
                let value = rd(b, source).ok_or("INT différée tronquée")?;
                rd(b, target).ok_or("IAT différée tronquée")?;
                for table in [bound, unload].into_iter().filter(|table| *table != 0) {
                    rd(
                        b,
                        table
                            .checked_add(offset)
                            .ok_or("table différée trop grande")?,
                    )
                    .ok_or("table auxiliaire différée tronquée")?;
                }
                if value == 0 {
                    break;
                }
                if value & (1 << (width * 8 - 1)) == 0 {
                    // Ancien format (VC6, 7-Zip x86) : l'INT contient des
                    // adresses, comme le reste du descripteur.
                    let value = if attrs & 1 == 0 {
                        let va =
                            u32::try_from(value).map_err(|_| "nom d'import différé invalide")?;
                        delay_rva(m, attrs, va)? as u64
                    } else {
                        value
                    };
                    let rva = u32::try_from(value)
                        .ok()
                        .and_then(|value| value.checked_add(2))
                        .ok_or("nom d'import différé invalide")?;
                    m.cstr_at(rva).ok_or("nom d'import différé illisible")?;
                }
                index += 1;
            }
            trace!("{dll} : {index} import(s) différé(s), thunks du programme conservés");
            o = o
                .checked_add(32)
                .ok_or("table des imports différés trop grande")?;
        }
    }
    Ok(())
}

fn delay_rva(m: &Module, attrs: u32, value: u32) -> Result<usize, String> {
    if value == 0 {
        return Ok(0);
    }
    if attrs & 1 != 0 {
        let rva = value as usize;
        if rva >= m.size {
            return Err("import différé hors de l'image".into());
        }
        Ok(rva)
    } else {
        let va = value as u64;
        let base = m.base as u64;
        if va < base || va - base >= m.size as u64 {
            return Err("adresse d'import différé invalide".into());
        }
        Ok((va - base) as usize)
    }
}

/// Liste de fonctions bornée : les 60 premières, puis leur nombre.
fn shorten(names: &[String]) -> String {
    const MAX: usize = 60;
    let mut text = names[..names.len().min(MAX)].join(", ");
    if names.len() > MAX {
        text.push_str(&format!(" … (+{} autres)", names.len() - MAX));
    }
    text
}

/// Noms (ou « #ordinal ») des fonctions d'une table d'imports.
fn import_names(m: &Module, lookup_rva: usize) -> Vec<String> {
    let b = m.bytes();
    let (width, ordinal_flag) = if m.pe.x86 {
        (4, 1u64 << 31)
    } else {
        (8, 1u64 << 63)
    };
    let mut names = Vec::new();
    for i in 0..65_536usize {
        let Some(t) = lookup_rva.checked_add(i * width).and_then(|lo| {
            if m.pe.x86 {
                rd32(b, lo).map(u64::from)
            } else {
                rd64(b, lo)
            }
        }) else {
            break;
        };
        if t == 0 {
            break;
        }
        names.push(if t & ordinal_flag != 0 {
            format!("#{}", t & 0xffff)
        } else {
            m.cstr_at((t & 0x7fff_ffff) as u32 + 2)
                .unwrap_or_else(|| "?".into())
        });
    }
    names
}

/// Diagnostic `WINLUX_TRACE_IMPORTS=1` : une ligne par import relié (module
/// qui importe, DLL, nom ou ordinal, adresse rendue), pour savoir ce qu'un
/// programme demande à Winlux quand la trace d'API ne montre pas l'appel
/// attendu (#1111). Seuls les noms de la table d'imports sont écrits.
fn trace_import(m: &Module, dll: &str, want: &Want, addr: usize) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| {
        std::env::var_os("WINLUX_TRACE_IMPORTS").is_some_and(|v| !v.is_empty() && v != "0")
    }) {
        return;
    }
    let me = m
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let what = match want {
        Want::Name(n) => n.clone(),
        Want::Ordinal(o) => format!("#{o}"),
    };
    eprintln!("winlux: import {me} : {dll}!{what} = {addr:#x}");
}

fn fill_thunks(m: &Module, dll: &str, lookup_rva: usize, iat_rva: usize) -> Result<(), String> {
    let b = m.bytes();
    // Entrées de 4 octets en PE32, ordinal signalé par le bit 31.
    let (width, ordinal_flag) = if m.pe.x86 {
        (4, 1u64 << 31)
    } else {
        (8, 1u64 << 63)
    };
    let mut i: usize = 0;
    loop {
        let lo = i
            .checked_mul(width)
            .and_then(|n| lookup_rva.checked_add(n))
            .ok_or("table d'importations trop grande")?;
        let t = if m.pe.x86 {
            rd32(b, lo).map(u64::from)
        } else {
            rd64(b, lo)
        }
        .ok_or("table d'imports tronquée")?;
        if t == 0 {
            break;
        }
        let want = if t & ordinal_flag != 0 {
            Want::Ordinal((t & 0xffff) as u16)
        } else {
            Want::Name(
                m.cstr_at((t & 0x7fff_ffff) as u32 + 2)
                    .ok_or("nom d'import illisible")?,
            )
        };
        let addr = match resolve_one(dll, &want, m) {
            Ok(a) => {
                trace_import(m, dll, &want, a);
                a
            }
            // DLL absente : le message nomme le module qui l'importe et les
            // fonctions qu'il en attend, pour qu'un seul passage au banc
            // dise tout ce qu'il faut fournir (#1792).
            Err(e) if e.starts_with("DLL introuvable") => {
                let me = m
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                // Déjà détaillé par un module plus profond : on ne nomme que
                // le chaînon, pour que le message reste court (#1816).
                if e.contains(" ; importée par ") {
                    return Err(format!("{e} ← {me}"));
                }
                return Err(format!(
                    "{e} ; importée par {me} : {}",
                    shorten(&import_names(m, lookup_rva))
                ));
            }
            Err(e) => return Err(e),
        };
        let dst = i
            .checked_mul(width)
            .and_then(|n| iat_rva.checked_add(n))
            .ok_or("IAT trop grande")?;
        if dst.checked_add(width).is_none_or(|x| x > m.size) {
            return Err("IAT hors de l'image".into());
        }
        // Rien n'oblige l'IAT d'un PE 64 bits à être alignée sur 8 : celle
        // de Rufus 4.16 est à une adresse multiple de 4 seulement. Une
        // écriture alignée y est un comportement indéfini.
        unsafe {
            if m.pe.x86 {
                ((m.base + dst) as *mut u32).write_unaligned(addr as u32);
            } else {
                ((m.base + dst) as *mut usize).write_unaligned(addr);
            }
        }
        i += 1;
    }
    trace!("{dll} : {i} import(s) reliés");
    Ok(())
}

fn exports(m: &Module) -> Option<(usize, usize, usize, usize, usize, usize, usize)> {
    let d = m.pe.dir(DIR_EXPORT);
    if d.rva == 0 {
        return None;
    }
    let b = m.bytes();
    let o = d.rva as usize;
    Some((
        rd32(b, o + 16)? as usize, // base ordinal
        rd32(b, o + 20)? as usize, // nb fonctions
        rd32(b, o + 24)? as usize, // nb noms
        rd32(b, o + 28)? as usize, // table des fonctions
        rd32(b, o + 32)? as usize, // table des noms
        rd32(b, o + 36)? as usize, // table des ordinaux
        d.size as usize,
    ))
}

/// Transferts d'export en cours sur ce fil, et leur limite.
const MAX_TRANSFERTS: u32 = 16;
thread_local! {
    static TRANSFERTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn export_addr(m: &Module, idx: usize) -> Option<usize> {
    let (_, nfun, _, funcs, _, _, _) = exports(m)?;
    if idx >= nfun {
        return None;
    }
    let rva = rd32(m.bytes(), funcs + idx * 4)? as usize;
    if rva == 0 {
        return None;
    }
    let d = m.pe.dir(DIR_EXPORT);
    if rva >= d.rva as usize && rva < d.rva as usize + d.size as usize {
        // Export « transféré » : « AUTREDLL.Fonction ». Une chaîne qui
        // revient sur elle-même (A.f → A.f, ou A.f → B.f → A.f) épuisait
        // la pile : au-delà de MAX_TRANSFERTS, l'export est introuvable.
        let profondeur = TRANSFERTS.with(|t| t.get());
        if profondeur >= MAX_TRANSFERTS {
            return None;
        }
        TRANSFERTS.with(|t| t.set(profondeur + 1));
        struct Retour;
        impl Drop for Retour {
            fn drop(&mut self) {
                TRANSFERTS.with(|t| t.set(t.get().saturating_sub(1)));
            }
        }
        let _retour = Retour;
        let fwd = m.cstr_at(rva as u32)?;
        let (dll, func) = fwd.split_once('.')?;
        let want = match func.strip_prefix('#') {
            Some(n) => Want::Ordinal(n.parse().ok()?),
            None => Want::Name(func.to_string()),
        };
        return resolve_one(&format!("{dll}.dll"), &want, m).ok();
    }
    Some(m.base + rva)
}

pub fn export_by_name(m: &Module, name: &str) -> Option<usize> {
    let (_, _, nnames, _, names, ords, _) = exports(m)?;
    let b = m.bytes();
    for i in 0..nnames {
        let nrva = rd32(b, names + i * 4)?;
        if m.cstr_at(nrva).as_deref() == Some(name) {
            let idx = rd16(b, ords + i * 2)? as usize;
            return export_addr(m, idx);
        }
    }
    None
}

pub fn export_by_ordinal(m: &Module, ord: u32) -> Option<usize> {
    let (base, ..) = exports(m)?;
    export_addr(m, (ord as usize).checked_sub(base)?)
}

fn protect(m: &Module) -> Result<(), String> {
    // mmap initially creates RW pages. Record exactly the permissions applied
    // below, including gaps, rather than reporting loaded images as MEM_FREE.
    let mut pages = vec![0x04; round_up(m.size, PAGE) / PAGE];
    if (m.pe.section_alignment as usize) < PAGE {
        // Petites sections non alignées sur la page : tout reste lisible, inscriptible et exécutable.
        let result = unsafe {
            libc::mprotect(
                m.base as *mut _,
                m.size,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
            )
        };
        if result != 0 {
            return Err(format!(
                "protection de {} : {}",
                m.name,
                std::io::Error::last_os_error()
            ));
        }
        pages.fill(0x40);
        crate::dlls::kernel32::register_image(m.base, pages);
        return Ok(());
    }
    unsafe {
        if libc::mprotect(
            m.base as *mut _,
            round_up(m.pe.size_of_headers as usize, PAGE).max(PAGE),
            libc::PROT_READ,
        ) != 0
        {
            return Err(format!(
                "protection des en-têtes de {} : {}",
                m.name,
                std::io::Error::last_os_error()
            ));
        }
        let headers =
            (round_up(m.pe.size_of_headers as usize, PAGE).max(PAGE) / PAGE).min(pages.len());
        pages[..headers].fill(0x02);
        for s in &m.pe.sections {
            let len = round_up(s.virtual_size.max(s.raw_size) as usize, PAGE);
            if len == 0 {
                continue;
            }
            let mut prot = 0;
            if s.characteristics & SCN_MEM_READ != 0 {
                prot |= libc::PROT_READ;
            }
            if s.characteristics & SCN_MEM_WRITE != 0 {
                prot |= libc::PROT_READ | libc::PROT_WRITE;
            }
            if s.characteristics & SCN_MEM_EXECUTE != 0 {
                prot |= libc::PROT_READ | libc::PROT_EXEC;
            }
            // Section sans aucun droit (caractéristiques abîmées ou nulles) :
            // lisible quand même. Le runtime relit l'image après cette
            // protection (DLL importées, exports, manifeste, ressources) ;
            // une page sans accès y faisait planter winlux lui-même au lieu
            // du programme.
            if prot == 0 {
                prot = libc::PROT_READ;
            }
            if libc::mprotect(
                (m.base + s.rva as usize) as *mut _,
                len.min(m.size - s.rva as usize),
                prot,
            ) != 0
            {
                return Err(format!(
                    "protection d'une section de {} : {}",
                    m.name,
                    std::io::Error::last_os_error()
                ));
            }
            let first = s.rva as usize / PAGE;
            let last = (first + len / PAGE).min(pages.len());
            let windows = match prot {
                0 => 0x01,
                libc::PROT_READ => 0x02,
                p if p == libc::PROT_READ | libc::PROT_WRITE => 0x04,
                p if p == libc::PROT_READ | libc::PROT_EXEC => 0x20,
                _ => 0x40,
            };
            pages[first..last].fill(windows);
        }
    }
    crate::dlls::kernel32::register_image(m.base, pages);
    Ok(())
}

/// Marque un module comme initialisé ; renvoie faux s'il l'était déjà.
pub fn mark_initialized(base: usize) -> bool {
    let mut mods = MODULES.lock().unwrap();
    match mods.iter_mut().find(|m| m.base == base) {
        Some(m) if !m.initialized => {
            m.initialized = true;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    /// Un vrai msvcp110.dll chargé ne répond pas à MSVCP80.dll ni à
    /// msvcp120.dll, même nom normalisé (msvcp140) ; la casse, le chemin et
    /// « .dll » restent libres, et les autres alias aussi (#1733).
    #[test]
    fn nom_de_module_des_redistribuables_sans_alias() {
        assert!(super::same_module_name("msvcp110.dll", "MSVCP110.DLL"));
        assert!(super::same_module_name("msvcp110.dll", "msvcp110"));
        assert!(super::same_module_name(
            "msvcp110.dll",
            "C:\\Windows\\SysWOW64\\msvcp110.dll"
        ));
        assert!(!super::same_module_name("msvcp110.dll", "MSVCP80.dll"));
        assert!(!super::same_module_name("msvcp110.dll", "msvcp120.dll"));
        assert!(!super::same_module_name("msvcp110.dll", "msvcp140.dll"));
        assert!(!super::same_module_name("msvcp140.dll", "msvcp110.dll"));
        assert!(super::same_module_name("KERNEL32.dll", "kernel32"));
        assert!(!super::same_module_name("user32.dll", "gdi32.dll"));
    }

    /// #3244 : un chargement en données (LoadLibraryEx AS_DATAFILE,
    /// DONT_RESOLVE_DLL_REFERENCES) ne lit pas tout le fichier. PE32+ minimal
    /// (une section .rsrc vide) suivi de 64 Mo : moins de 1 Mo lu par ce fil.
    #[test]
    fn chargement_en_donnees_sans_lire_le_fichier_3244() {
        fn lus() -> u64 {
            std::fs::read_to_string("/proc/thread-self/io")
                .ok()
                .and_then(|s| {
                    s.lines()
                        .find(|l| l.starts_with("rchar:"))
                        .and_then(|l| l[6..].trim().parse().ok())
                })
                .unwrap_or(0)
        }
        let mut f = vec![0u8; 0x400];
        let w16 = |f: &mut Vec<u8>, o: usize, v: u16| f[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let w32 = |f: &mut Vec<u8>, o: usize, v: u32| f[o..o + 4].copy_from_slice(&v.to_le_bytes());
        f[0..2].copy_from_slice(b"MZ");
        w32(&mut f, 0x3c, 0x40);
        f[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        w16(&mut f, coff, 0x8664);
        w16(&mut f, coff + 2, 1);
        w16(&mut f, coff + 16, 0xf0);
        w16(&mut f, coff + 18, 0x2022);
        let opt = coff + 20;
        w16(&mut f, opt, 0x20b);
        w32(&mut f, opt + 32, 0x1000);
        w32(&mut f, opt + 36, 0x200);
        w32(&mut f, opt + 56, 0x2000);
        w32(&mut f, opt + 60, 0x200);
        w16(&mut f, opt + 68, 2);
        w32(&mut f, opt + 108, 16);
        w32(&mut f, opt + 108 + 4 + 2 * 8, 0x1000);
        w32(&mut f, opt + 108 + 8 + 2 * 8, 16);
        let sec = opt + 0xf0;
        f[sec..sec + 5].copy_from_slice(b".rsrc");
        w32(&mut f, sec + 8, 16);
        w32(&mut f, sec + 12, 0x1000);
        w32(&mut f, sec + 16, 0x200);
        w32(&mut f, sec + 20, 0x200);
        let dir = std::env::temp_dir().join(format!("winlux-3244-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Gros.dll");
        std::fs::write(&path, &f).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(64 << 20)
            .unwrap();
        let before = lus();
        let handle = load_data(&path, 2);
        let read = lus() - before;
        if let Ok(h) = handle {
            free_data(h);
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(handle.is_ok(), "{handle:?}");
        assert!(
            read < 1 << 20,
            "{read} octets lus pour un chargement en données"
        );
    }

    use super::*;

    /// #1417 : SetDllDirectory("bin64") puis LoadLibrary("zlib1.dll") :
    /// la DLL rangée dans ce dossier est trouvée, et plus après le retour à
    /// l'ordre par défaut. AddDllDirectory ne compte qu'avec
    /// SetDefaultDllDirectories(USER_DIRS).
    #[test]
    fn set_dll_directory_and_user_dirs_are_searched() {
        let base = std::env::temp_dir().join(format!("winlux-dlldir-{}", std::process::id()));
        let sub = base.join("bin64");
        let other = base.join("plugins");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(sub.join("ZLIB1.dll"), b"MZ").unwrap();
        std::fs::write(other.join("plug.dll"), b"MZ").unwrap();
        let importer = base.join("xonotic.exe");
        let win = |p: &Path| format!("Z:{}", p.display()).replace('/', "\\");
        assert_eq!(find_dll_file("zlib1.dll", &importer), None);
        set_dll_directory(Some(&win(&sub)));
        assert_eq!(
            find_dll_file("zlib1.dll", &importer),
            Some(sub.join("ZLIB1.dll"))
        );
        set_dll_directory(None);
        assert_eq!(find_dll_file("zlib1.dll", &importer), None);

        let cookie = add_dll_directory(&win(&other));
        assert_ne!(cookie, 0);
        assert_eq!(add_dll_directory("relatif\\dossier"), 0);
        assert_eq!(find_dll_file("plug", &importer), None);
        set_default_dll_directories(0x1000);
        assert_eq!(
            find_dll_file("plug", &importer),
            Some(other.join("plug.dll"))
        );
        assert!(remove_dll_directory(cookie));
        assert!(!remove_dll_directory(cookie));
        assert_eq!(find_dll_file("plug", &importer), None);
        set_default_dll_directories(0);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// #997 : le fichier PE est projeté, pas copié, et une grande section
    /// alignée est projetée depuis le disque en copie privée.
    #[test]
    fn image_file_is_mapped_and_sections_are_private_copies() {
        let path =
            std::env::temp_dir().join(format!("winlux-image-file-{}.bin", std::process::id()));
        let bytes: Vec<u8> = (0..3 * PAGE + 100).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let file = ImageFile::open(&path).unwrap();
        assert_eq!(&file[..], &bytes[..]);
        unsafe {
            let region = map_aligned(4 * PAGE).unwrap();
            // Pas aligné : rien n'est projeté, l'appelant copie.
            assert_eq!(file.map_pages(region + 1, 0, PAGE), 0);
            assert_eq!(
                file.map_pages(region, PAGE, 3 * PAGE),
                0,
                "au-delà du fichier"
            );
            assert_eq!(file.map_pages(region, PAGE, 2 * PAGE), 2 * PAGE);
            let mapped = std::slice::from_raw_parts_mut(region as *mut u8, 2 * PAGE);
            assert_eq!(&mapped[..], &bytes[PAGE..3 * PAGE]);
            // Une écriture (relocation) reste privée : le fichier ne change pas.
            mapped[0] ^= 0xff;
            libc::munmap(region as *mut _, 4 * PAGE);
        }
        drop(file);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert!(ImageFile::open(&path.with_extension("absent")).is_err());
        std::fs::write(&path, b"").unwrap();
        assert!(ImageFile::open(&path).unwrap().is_empty());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn restricted_dll_search_does_not_fall_back_and_restores_scope() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("winlux-dll-search-{}-{unique}", std::process::id()));
        let allowed = root.join("allowed");
        let outside = root.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let filename = format!("winlux-search-{unique}.dll");
        let module = outside.join(&filename);
        std::fs::write(&module, b"lookup-only fixture, never executed").unwrap();
        let importer = outside.join("application.exe");
        with_dll_search(vec![allowed.clone()], || {
            assert!(find_dll_file(&filename, &importer).is_none());
            with_dll_search(vec![outside.clone()], || {
                assert_eq!(
                    find_dll_file(&filename.to_uppercase(), &importer),
                    Some(module.clone())
                );
            });
            assert!(find_dll_file(&filename, &importer).is_none());
            let (name, importer) = (filename.clone(), importer.clone());
            assert_eq!(
                std::thread::spawn(move || find_dll_file(&name, &importer))
                    .join()
                    .unwrap(),
                Some(module.clone())
            );
        });
        assert_eq!(find_dll_file(&filename, &importer), Some(module.clone()));
        let absolute = crate::paths::to_windows(&module);
        assert_eq!(find_dll_file(&absolute, &importer), Some(module));
        assert!(
            find_dll_file(&format!("Z:\\missing-winlux-folder\\{filename}"), &importer).is_none()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    fn put32(b: &mut [u8], o: usize, v: u32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn resout_un_export_par_nom_et_par_ordinal() {
        let mut image = vec![0u8; 0x400];
        // IMAGE_EXPORT_DIRECTORY à 0x100 : base ordinal 7, une fonction,
        // un nom, puis les trois tables aux RVAs 0x180/0x190/0x1a0.
        put32(&mut image, 0x110, 7);
        put32(&mut image, 0x114, 1);
        put32(&mut image, 0x118, 1);
        put32(&mut image, 0x11c, 0x180);
        put32(&mut image, 0x120, 0x190);
        put32(&mut image, 0x124, 0x1a0);
        put32(&mut image, 0x180, 0x250);
        put32(&mut image, 0x190, 0x1b0);
        image[0x1b0..0x1b0 + 5].copy_from_slice(b"demo\0");
        image[0x1a0..0x1a2].copy_from_slice(&0u16.to_le_bytes());
        image[0x250] = 0xc3;
        let mut dirs = vec![DataDir::default(); 16];
        dirs[DIR_EXPORT] = DataDir {
            rva: 0x100,
            size: 0x80,
        };
        let m = Module {
            name: "demo.dll".into(),
            path: "demo.dll".into(),
            base: image.as_ptr() as usize,
            size: image.len(),
            pe: PeImage {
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
                dirs,
                sections: vec![],
                il_only32: false,
                x86: false,
            },
            tls: None,
            initialized: false,
            refcount: 1,
        };
        assert_eq!(export_by_name(&m, "demo"), Some(m.base + 0x250));
        assert_eq!(export_by_ordinal(&m, 7), Some(m.base + 0x250));
        assert_eq!(export_by_ordinal(&m, 6), None);
    }

    /// PE32+ console minimal pour les tests de chargement : en-têtes de
    /// 0x200 octets, SizeOfImage 0x2000, une section .text (RVA 0x1000,
    /// fichier 0x200..0x400), relocations éventuelles dans les en-têtes.
    fn pe_de_test(image_base: u64, relocs: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 0x400];
        f[0..2].copy_from_slice(b"MZ");
        put32(&mut f, 0x3c, 0x40);
        f[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        f[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        f[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        f[coff + 16..coff + 18].copy_from_slice(&0xf0u16.to_le_bytes());
        f[coff + 18..coff + 20].copy_from_slice(&0x0022u16.to_le_bytes());
        let opt = coff + 20;
        f[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        f[opt + 24..opt + 32].copy_from_slice(&image_base.to_le_bytes());
        put32(&mut f, opt + 32, 0x1000);
        put32(&mut f, opt + 36, 0x200);
        put32(&mut f, opt + 56, 0x2000);
        put32(&mut f, opt + 60, 0x200);
        f[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes());
        put32(&mut f, opt + 108, 16);
        if !relocs.is_empty() {
            f[0x180..0x180 + relocs.len()].copy_from_slice(relocs);
            put32(&mut f, opt + 112 + DIR_BASERELOC * 8, 0x180);
            put32(&mut f, opt + 116 + DIR_BASERELOC * 8, relocs.len() as u32);
        }
        let sec = opt + 0xf0;
        f[sec..sec + 5].copy_from_slice(b".text");
        put32(&mut f, sec + 8, 0x200);
        put32(&mut f, sec + 12, 0x1000);
        put32(&mut f, sec + 16, 0x200);
        put32(&mut f, sec + 20, 0x200);
        put32(&mut f, sec + 36, 0x6000_0020);
        f
    }

    /// ImageBase au-delà de 128 Tio (#1422) : l'image est placée sous la
    /// limite de l'espace utilisateur, pas à son adresse préférée.
    #[test]
    fn image_au_dela_de_128_tio_relogee_en_dessous() {
        let dir = std::env::temp_dir().join(format!("winlux-128to-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("haut.dll");
        std::fs::write(&path, pe_de_test(0x8001_8000_0000, &[])).unwrap();
        let m = load(&path, false).unwrap();
        assert!(m.base + m.size <= USER_SPACE_END, "base 0x{:x}", m.base);
        remove_module(m.base);
        libc_munmap(m.base, m.size);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// L'adresse `base` est-elle libre (rien n'y est projeté) ?
    fn adresse_libre(base: usize) -> bool {
        unsafe {
            match map_at(base, PAGE, true) {
                Some(p) => {
                    libc_munmap(p, PAGE);
                    true
                }
                None => false,
            }
        }
    }

    /// Un chargement refusé après la projection (section au-delà de la fin
    /// du fichier, relocation invalide) rend la mémoire de l'image et ne
    /// laisse pas le fichier verrouillé en écriture.
    #[test]
    fn chargement_refuse_ne_laisse_ni_projection_ni_verrou() {
        let dir = std::env::temp_dir().join(format!("winlux-refus-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // Adresse préférée fixe et inhabituelle : l'image y est projetée,
        // puis la section, annoncée au-delà de la fin du fichier, est refusée.
        // Sous AddressSanitizer, son allocateur occupe déjà le haut de
        // l'espace : on prend la première adresse candidate encore libre.
        let base = [
            0x7e5a_0000_0000usize,
            0x5e5a_0000_0000,
            0x3e5a_0000_0000,
            0x2e5a_0000_0000,
        ]
        .into_iter()
        .find(|&b| adresse_libre(b))
        .expect("aucune adresse candidate libre");
        let mut f = pe_de_test(base as u64, &[]);
        let sec = 0x44 + 20 + 0xf0;
        put32(&mut f, sec + 20, 0x10_0000);
        let tronque = dir.join("tronque.dll");
        std::fs::write(&tronque, &f).unwrap();
        let e = load(&tronque, false).unwrap_err();
        assert!(e.contains("tronqué"), "{e}");
        assert!(adresse_libre(base), "projection laissée après le refus");
        assert!(!crate::image_lock::in_use(&tronque));

        // ImageBase non alignée : relogée ailleurs, et la relocation de
        // type 5 (inconnu ici) fait échouer le chargement après le verrou.
        let mut bloc = Vec::new();
        bloc.extend_from_slice(&0x1000u32.to_le_bytes());
        bloc.extend_from_slice(&10u32.to_le_bytes());
        bloc.extend_from_slice(&(5u16 << 12).to_le_bytes());
        let reloge = dir.join("reloge.dll");
        std::fs::write(&reloge, pe_de_test(0x1_0001, &bloc)).unwrap();
        let e = load(&reloge, false).unwrap_err();
        assert!(e.contains("relocation"), "{e}");
        assert!(find_module_by_path(&reloge).is_none());
        assert!(
            !crate::image_lock::in_use(&reloge),
            "fichier resté verrouillé"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Image relogée dont l'en-tête PE est placé au-delà de SizeOfImage
    /// (e_lfanew = 0x2000 pour une image de 0x1000 octets) : la mise à jour
    /// d'ImageBase en mémoire n'écrit pas hors de la projection.
    #[test]
    fn image_relogee_avec_en_tete_pe_hors_de_l_image() {
        let mut f = vec![0u8; 0x2200];
        f[0..2].copy_from_slice(b"MZ");
        let nt = 0x2000;
        put32(&mut f, 0x3c, nt as u32);
        f[nt..nt + 4].copy_from_slice(b"PE\0\0");
        let coff = nt + 4;
        f[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        f[coff + 16..coff + 18].copy_from_slice(&0xf0u16.to_le_bytes());
        f[coff + 18..coff + 20].copy_from_slice(&0x0022u16.to_le_bytes());
        let opt = coff + 20;
        f[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        // ImageBase non alignée : l'image est forcément relogée.
        f[opt + 24..opt + 32].copy_from_slice(&0x1_0001u64.to_le_bytes());
        put32(&mut f, opt + 32, 0x1000);
        put32(&mut f, opt + 36, 0x200);
        put32(&mut f, opt + 56, 0x1000);
        put32(&mut f, opt + 60, 0x200);
        f[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes());
        put32(&mut f, opt + 108, 16);
        // Relocations : un bloc vide, dans les en-têtes projetés.
        put32(&mut f, 0x100, 0);
        put32(&mut f, 0x104, 8);
        put32(&mut f, opt + 112 + DIR_BASERELOC * 8, 0x100);
        put32(&mut f, opt + 116 + DIR_BASERELOC * 8, 8);
        let dir = std::env::temp_dir().join(format!("winlux-nt-loin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("loin.dll");
        std::fs::write(&path, &f).unwrap();
        // Sans la vérification, l'écriture en base + 0x2030 tombait hors
        // de la projection de 0x1000 octets : SIGSEGV ou corruption.
        let m = load(&path, false).unwrap();
        assert_ne!(m.base, 0x1_0001);
        assert_eq!(unsafe { ((m.base + 0x3c) as *const u32).read() }, 0x2000);
        remove_module(m.base);
        libc_munmap(m.base, m.size);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Section dont les caractéristiques n'accordent aucun droit et qui
    /// porte la table des imports : le chargement et la relecture des noms
    /// de DLL importées ne font pas planter le runtime.
    #[test]
    fn section_sans_droits_reste_lisible_par_le_runtime() {
        let mut f = vec![0u8; 0x600];
        f[0..2].copy_from_slice(b"MZ");
        put32(&mut f, 0x3c, 0x40);
        f[0x40..0x44].copy_from_slice(b"PE\0\0");
        let coff = 0x44;
        f[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        f[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        f[coff + 16..coff + 18].copy_from_slice(&0xf0u16.to_le_bytes());
        f[coff + 18..coff + 20].copy_from_slice(&0x2022u16.to_le_bytes());
        let opt = coff + 20;
        f[opt..opt + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        put32(&mut f, opt + 32, 0x1000);
        put32(&mut f, opt + 36, 0x200);
        put32(&mut f, opt + 56, 0x2000);
        put32(&mut f, opt + 60, 0x200);
        f[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes());
        put32(&mut f, opt + 108, 16);
        // Imports en 0x1000 : KERNEL32.dll!GetTickCount.
        put32(&mut f, opt + 112 + DIR_IMPORT * 8, 0x1000);
        put32(&mut f, opt + 116 + DIR_IMPORT * 8, 40);
        let sec = opt + 0xf0;
        f[sec..sec + 6].copy_from_slice(b".idata");
        put32(&mut f, sec + 8, 0x200);
        put32(&mut f, sec + 12, 0x1000);
        put32(&mut f, sec + 16, 0x200);
        put32(&mut f, sec + 20, 0x200);
        put32(&mut f, sec + 36, 0x0000_0040); // données, ni R ni W ni X
        let d = 0x200;
        put32(&mut f, d, 0x1040); // ILT
        put32(&mut f, d + 12, 0x1080); // nom
        put32(&mut f, d + 16, 0x1060); // IAT
        f[d + 0x40..d + 0x48].copy_from_slice(&0x10a0u64.to_le_bytes());
        f[d + 0x60..d + 0x68].copy_from_slice(&0x10a0u64.to_le_bytes());
        f[d + 0x80..d + 0x8d].copy_from_slice(b"KERNEL32.dll\0");
        f[d + 0xa2..d + 0xaf].copy_from_slice(b"GetTickCount\0");
        let dir = std::env::temp_dir().join(format!("winlux-sans-droits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sansdroits.dll");
        std::fs::write(&path, &f).unwrap();
        let m = load(&path, false).unwrap();
        assert_eq!(m.import_names(), vec!["KERNEL32.dll".to_string()]);
        remove_module(m.base);
        libc_munmap(m.base, m.size);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Un export transféré vers lui-même (« boucle.F » dans boucle.dll) ou
    /// une chaîne qui se referme rendent « introuvable » au lieu d'épuiser
    /// la pile ; la profondeur est rendue ensuite.
    #[test]
    fn export_transfere_en_boucle_ne_deborde_pas_la_pile() {
        // IMAGE_EXPORT_DIRECTORY à 0x100 (taille 0x100) : une fonction
        // « F » dont l'adresse 0x180 tombe dans le répertoire, donc
        // transférée vers la chaîne « boucle.F ».
        let mut image = vec![0u8; 0x400];
        put32(&mut image, 0x110, 1);
        put32(&mut image, 0x114, 1);
        put32(&mut image, 0x118, 1);
        put32(&mut image, 0x11c, 0x140);
        put32(&mut image, 0x120, 0x150);
        put32(&mut image, 0x124, 0x160);
        put32(&mut image, 0x140, 0x180);
        put32(&mut image, 0x150, 0x170);
        image[0x170..0x172].copy_from_slice(b"F\0");
        image[0x180..0x189].copy_from_slice(b"boucle.F\0");
        let mut dirs = vec![DataDir::default(); 16];
        dirs[DIR_EXPORT] = DataDir {
            rva: 0x100,
            size: 0x100,
        };
        let m = Module {
            name: "boucle.dll".into(),
            path: "boucle.dll".into(),
            base: image.as_ptr() as usize,
            size: image.len(),
            pe: PeImage {
                characteristics: IMAGE_FILE_DLL,
                entry_rva: 0,
                image_base: 0,
                section_alignment: 0x1000,
                size_of_image: image.len() as u32,
                size_of_headers: 0,
                subsystem: 3,
                dll_characteristics: 0,
                stack_reserve: 0,
                stack_commit: 0,
                dirs,
                sections: vec![],
                il_only32: false,
                x86: false,
            },
            tls: None,
            initialized: false,
            refcount: 1,
        };
        MODULES.lock().unwrap().push(m.clone());
        // Sur un fil à part : sans la limite, la pile déborde et le test
        // s'arrête par SIGSEGV au lieu d'échouer.
        let base = m.base;
        let r = std::thread::spawn(move || {
            let m = find_module_by_name("boucle.dll").unwrap();
            let a = export_by_name(&m, "F");
            let b = export_by_ordinal(&m, 1);
            (a, b, TRANSFERTS.with(|t| t.get()))
        })
        .join();
        MODULES.lock().unwrap().retain(|x| x.base != base);
        let (a, b, reste) = r.unwrap();
        // Introuvable : au mieux le bouchon « fonction absente », jamais
        // une adresse dans l'image.
        for r in [a, b] {
            assert!(r.is_none_or(|x| x < base || x >= base + 0x400), "{r:x?}");
        }
        assert_eq!(reste, 0);
        drop(image);
    }

    #[test]
    fn valide_les_references_dimports_differees() {
        let m = Module {
            name: "x".into(),
            path: "x".into(),
            base: 0x1000,
            size: 0x1000,
            pe: PeImage {
                characteristics: 0,
                entry_rva: 0,
                image_base: 0,
                section_alignment: 0,
                size_of_image: 0,
                size_of_headers: 0,
                subsystem: 0,
                dll_characteristics: 0,
                stack_reserve: 0,
                stack_commit: 0,
                dirs: vec![DataDir::default(); 16],
                sections: vec![],
                il_only32: false,
                x86: false,
            },
            tls: None,
            initialized: false,
            refcount: 1,
        };
        assert_eq!(delay_rva(&m, 1, 0x120).unwrap(), 0x120);
        assert_eq!(delay_rva(&m, 0, 0x1100).unwrap(), 0x100);
        assert!(delay_rva(&m, 1, 0x2000).is_err());
    }

    #[test]
    fn preserve_le_thunk_differe_sans_charger_une_dll_optionnelle_absente() {
        let mut image = vec![0u8; 0x400];
        put32(&mut image, 0x100, 1); // grAttrs : tous les champs sont des RVA
        put32(&mut image, 0x104, 0x180); // nom de DLL
        put32(&mut image, 0x108, 0x1c0); // HMODULE
        put32(&mut image, 0x10c, 0x1a0); // IAT
        put32(&mut image, 0x110, 0x1b0); // INT
        image[0x180..0x193].copy_from_slice(b"winlux_missing.dll\0");
        put32(&mut image, 0x1b0, 0x1d0); // hint/name RVA
        image[0x1d0..0x1d2].copy_from_slice(&0u16.to_le_bytes());
        image[0x1d2..0x1df].copy_from_slice(b"GetTickCount\0");
        let mut dirs = vec![DataDir::default(); 16];
        dirs[DIR_DELAY_IMPORT] = DataDir {
            rva: 0x100,
            size: 0x40,
        };
        let thunk = image.as_ptr() as usize + 0x250;
        image[0x1a0..0x1a8].copy_from_slice(&(thunk as u64).to_le_bytes());
        let m = Module {
            name: "delay.exe".into(),
            path: "delay.exe".into(),
            base: image.as_ptr() as usize,
            size: image.len(),
            pe: PeImage {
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
                dirs,
                sections: vec![],
                il_only32: false,
                x86: false,
            },
            tls: None,
            initialized: false,
            refcount: 1,
        };
        resolve_imports(&m).unwrap();
        assert_eq!(unsafe { *(m.base as *const usize).add(0x1a0 / 8) }, thunk);
        assert_eq!(unsafe { *(m.base as *const usize).add(0x1c0 / 8) }, 0);
    }
}

fn libc_munmap(base: usize, size: usize) {
    unsafe {
        libc::munmap(base as *mut libc::c_void, size);
    }
}

#[cfg(test)]
mod tests_dll_introuvable {
    /// #1816 : 60 noms au plus, puis leur nombre.
    #[test]
    fn liste_de_fonctions_bornee() {
        let names: Vec<String> = (0..75).map(|i| format!("f{i}")).collect();
        let s = super::shorten(&names);
        assert!(s.starts_with("f0, f1"));
        assert!(s.contains("f59") && !s.contains("f60,"));
        assert!(s.ends_with("… (+15 autres)"));
        assert_eq!(super::shorten(&names[..2]), "f0, f1");
    }
}

#[cfg(test)]
mod tests_assemblies_privees {
    /// #3195 : Chromium installé déclare l'assembly « 160.0.8179.0 » dans
    /// son manifeste ; chrome_elf.dll est dans `<appdir>\160.0.8179.0\`.
    #[test]
    fn dll_d_une_assembly_privee_dans_un_sous_dossier_versionne_3195() {
        let appdir = std::env::temp_dir().join(format!("winlux-sxs-3195-{}", std::process::id()));
        let ver = appdir.join("160.0.8179.0");
        std::fs::create_dir_all(&ver).unwrap();
        std::fs::write(
            ver.join("160.0.8179.0.manifest"),
            "<assembly xmlns='urn:schemas-microsoft-com:asm.v1' manifestVersion='1.0'>\n  \
             <assemblyIdentity name='160.0.8179.0' version='160.0.8179.0' type='win32'/>\n  \
             <file name='chrome_elf.dll'/>\n</assembly>\n",
        )
        .unwrap();
        std::fs::write(ver.join("Chrome_Elf.DLL"), b"MZ").unwrap();
        std::fs::write(appdir.join("chrome_elf.dll.bak"), b"").unwrap();
        let exe_manifest = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<assemblyIdentity name="chrome" version="1.0.0.0" type="win32"/>
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<dependency><dependentAssembly><assemblyIdentity type="win32" name="160.0.8179.0" version="160.0.8179.0" language="*"/></dependentAssembly></dependency>
</assembly>"#;
        let files = super::private_assembly_files(exe_manifest, &appdir);
        assert_eq!(
            files,
            vec![("chrome_elf.dll".to_string(), ver.join("Chrome_Elf.DLL"))]
        );
        // L'identité de l'exe lui-même n'est pas une dépendance.
        std::fs::create_dir_all(appdir.join("chrome")).unwrap();
        std::fs::write(
            appdir.join("chrome").join("chrome.manifest"),
            "<file name='x.dll'/>",
        )
        .unwrap();
        std::fs::write(appdir.join("chrome").join("x.dll"), b"MZ").unwrap();
        assert_eq!(
            super::private_assembly_files(exe_manifest, &appdir).len(),
            1
        );
        // Un nom d'assembly ou de fichier ne sort pas de appdir.
        let evil = r#"<dependentAssembly><assemblyIdentity name="../x"/></dependentAssembly>"#;
        assert!(super::private_assembly_files(evil, &appdir).is_empty());
        // Étape 2 : une DLL portant le nom de l'assembly, à côté de l'exe.
        std::fs::write(appdir.join("Ma.Lib.dll"), b"MZ").unwrap();
        let lib = r#"<dependentAssembly><assemblyIdentity name="Ma.Lib" version="1.0.0.0"/></dependentAssembly>"#;
        assert_eq!(
            super::private_assembly_files(lib, &appdir),
            vec![("ma.lib.dll".to_string(), appdir.join("Ma.Lib.dll"))]
        );
        let _ = std::fs::remove_dir_all(&appdir);
    }
}

#[cfg(test)]
mod tests_winsxs {
    use std::path::Path;

    fn dir(root: &Path, name: &str, files: &[(&str, &str)]) {
        let d = root.join(name);
        std::fs::create_dir_all(&d).unwrap();
        for (f, text) in files {
            std::fs::write(d.join(f), text).unwrap();
        }
    }

    const EXE: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.VC80.CRT" version="8.0.50727.762" processorArchitecture="x86" publicKeyToken="1fc8b3b9a1e18e3b"></assemblyIdentity></dependentAssembly></dependency>
</assembly>"#;

    /// #1113 : la stratégie d'éditeur redirige 762 vers 6195, dont le
    /// dossier WinSxS (disposition Vista) contient msvcp80.dll.
    #[test]
    fn assembly_partagee_par_la_strategie_d_editeur_1113() {
        let root = std::env::temp_dir().join(format!("winlux-winsxs-1113-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let crt = "x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.6195_none_d09154e044272b9a";
        dir(&root, crt, &[("msvcp80.dll", "MZ"), ("msvcr80.dll", "MZ")]);
        dir(
            &root,
            "amd64_microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.6195_none_88e41e092fab0294",
            &[("msvcp80.dll", "MZ")],
        );
        dir(
            &root,
            "x86_policy.8.0.microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.6195_none_f8b4e6f3c9a8e3a1",
            &[(
                "8.0.50727.6195.policy",
                "<assembly><dependency><dependentAssembly>\
                 <assemblyIdentity name='Microsoft.VC80.CRT' processorArchitecture='x86' publicKeyToken='1fc8b3b9a1e18e3b'/>\
                 <bindingRedirect oldVersion='8.0.41204.256-8.0.50608.0' newVersion='8.0.50727.6195'/>\
                 <bindingRedirect oldVersion='8.0.50727.42-8.0.50727.6195' newVersion='8.0.50727.6195'/>\
                 </dependentAssembly></dependency></assembly>",
            )],
        );
        let files = super::shared_assembly_files(EXE, &root, true);
        assert!(
            files.contains(&(
                "msvcp80.dll".to_string(),
                root.join(crt).join("msvcp80.dll")
            )),
            "{files:?}"
        );
        // Programme 64 bits, architecture « * » : le dossier amd64.
        let x64 = EXE.replace(
            "processorArchitecture=\"x86\"",
            "processorArchitecture=\"*\"",
        );
        let files = super::shared_assembly_files(&x64, &root, false);
        assert!(
            files
                .iter()
                .all(|(_, p)| p.to_string_lossy().contains("amd64_"))
                && files.len() == 1,
            "{files:?}"
        );
        // Assembly sans jeton (privée) ou nom qui sort du dossier : ignorée.
        assert!(
            super::shared_assembly_files(&EXE.replace("publicKeyToken", "x"), &root, true)
                .is_empty()
        );
        let evil = EXE.replace("Microsoft.VC80.CRT", "../x");
        assert!(super::shared_assembly_files(&evil, &root, true).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Sans manifeste : la plus haute version de l'assembly de la CRT, pour
    /// l'architecture voulue.
    #[test]
    fn crt_sans_manifeste_1113() {
        let root =
            std::env::temp_dir().join(format!("winlux-winsxs-crt-1113-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old = "x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.762_none_10b2f55f9bffb8f8";
        let new = "x86_microsoft.vc80.crt_1fc8b3b9a1e18e3b_8.0.50727.6195_none_d09154e044272b9a";
        dir(&root, old, &[("msvcp80.dll", "MZ")]);
        dir(&root, new, &[("MSVCP80.dll", "MZ")]);
        dir(
            &root,
            "amd64_microsoft.vc80.crt_1fc8b3b9a1e18e3b_9.0.0.0_none_0",
            &[("msvcp80.dll", "MZ")],
        );
        dir(
            &root,
            "x86_microsoft.vc90.mfc_1fc8b3b9a1e18e3b_9.0.30729.6161_none_0",
            &[("mfc90u.dll", "MZ")],
        );
        let f = |d: &str, x86| super::winsxs_runtime_file(&root, d, x86);
        assert_eq!(
            f("msvcp80.dll", true),
            Some(root.join(new).join("MSVCP80.dll"))
        );
        assert!(f("msvcp80.dll", false)
            .unwrap()
            .starts_with(root.join("amd64_microsoft.vc80.crt_1fc8b3b9a1e18e3b_9.0.0.0_none_0")));
        assert!(f("mfc90u.dll", true).is_some());
        assert_eq!(f("msvcr80.dll", true), None, "fichier absent");
        assert_eq!(f("msvcp140.dll", true), None);
        assert_eq!(f("kernel32.dll", true), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Disposition XP : dossier `…_x-ww_…`, stratégie dans `Policies\`, et
    /// version exacte sans stratégie.
    #[test]
    fn assembly_partagee_disposition_xp_1113() {
        let root =
            std::env::temp_dir().join(format!("winlux-winsxs-xp-1113-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let v762 = "x86_Microsoft.VC80.CRT_1fc8b3b9a1e18e3b_8.0.50727.762_x-ww_6b128700";
        dir(&root, v762, &[("MSVCP80.dll", "MZ")]);
        let files = super::shared_assembly_files(EXE, &root, true);
        assert_eq!(
            files,
            vec![(
                "msvcp80.dll".to_string(),
                root.join(v762).join("MSVCP80.dll")
            )]
        );
        let v6195 = "x86_Microsoft.VC80.CRT_1fc8b3b9a1e18e3b_8.0.50727.6195_x-ww_44262b86";
        dir(&root, v6195, &[("MSVCP80.dll", "MZ")]);
        dir(
            &root.join("Policies"),
            "x86_policy.8.0.Microsoft.VC80.CRT_1fc8b3b9a1e18e3b_x-ww_77c24773",
            &[("8.0.50727.6195.policy", "<bindingRedirect oldVersion=\"8.0.41204.256-8.0.50727.6195\" newVersion=\"8.0.50727.6195\"/>")],
        );
        let files = super::shared_assembly_files(EXE, &root, true);
        assert_eq!(
            files,
            vec![(
                "msvcp80.dll".to_string(),
                root.join(v6195).join("MSVCP80.dll")
            )]
        );
        // Sans stratégie : la plus haute version de même 8.0 si l'exacte manque.
        std::fs::remove_dir_all(root.join("Policies")).unwrap();
        std::fs::remove_dir_all(root.join(v762)).unwrap();
        let files = super::shared_assembly_files(EXE, &root, true);
        assert_eq!(
            files,
            vec![(
                "msvcp80.dll".to_string(),
                root.join(v6195).join("MSVCP80.dll")
            )]
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests_modules_tenus_1722 {
    use super::*;

    fn mapped(base: usize, size: usize) -> bool {
        let mut v = vec![0u8; size.div_ceil(PAGE)];
        unsafe { libc::mincore(base as *mut libc::c_void, size, v.as_mut_ptr()) == 0 }
    }

    fn fake(base: usize, size: usize) -> Module {
        Module {
            name: format!("winlux-1722-{base:x}.dll"),
            path: format!("/tmp/winlux-1722-{base:x}.dll").into(),
            base,
            size,
            pe: crate::pe::PeImage {
                characteristics: 0,
                entry_rva: 0,
                image_base: 0,
                section_alignment: 0x1000,
                size_of_image: size as u32,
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
            refcount: 0,
        }
    }

    /// #1722 : un thread qui s'attache tient le module ; un autre thread le
    /// libère pendant l'appel. Le module sort de la liste tout de suite, mais
    /// ses pages restent là jusqu'à la fin de l'appel, puis sont rendues.
    #[test]
    fn module_libere_pendant_l_attache_d_un_thread_1722() {
        let size = 2 * PAGE;
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        } as usize;
        assert_ne!(base, libc::MAP_FAILED as usize);
        unsafe { *(base as *mut u8) = 0xc3 };
        MODULES.lock().unwrap().push(fake(base, size));

        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let (freed_tx, freed_rx) = std::sync::mpsc::channel::<()>();
        // Thread qui naît : tient le module le temps de son DLL_THREAD_ATTACH.
        let attach = std::thread::spawn(move || {
            let (m, tenu) = use_module(base).expect("module chargé");
            held_tx.send(()).unwrap();
            freed_rx.recv().unwrap();
            // Le module a été libéré par l'autre thread : son code est
            // toujours lisible pendant l'appel.
            let first = unsafe { *(m.base as *const u8) };
            drop(tenu);
            first
        });
        held_rx.recv().unwrap();
        // Autre thread : FreeLibrary du dernier utilisateur (comme `unload`).
        MODULES.lock().unwrap().retain(|m| m.base != base);
        unmap_unless_in_use(base, size);
        assert!(mapped(base, size), "démappé sous l'appel du thread");
        assert!(use_module(base).is_none(), "plus dans la liste");
        freed_tx.send(()).unwrap();
        assert_eq!(attach.join().unwrap(), 0xc3);
        // Fin de l'appel : démappé.
        assert!(!mapped(base, size));
    }

    /// Un module absent ou déjà détaché (DLL_PROCESS_DETACH fait) n'est pas
    /// appelé, et sans appel en cours, la libération démappe tout de suite.
    #[test]
    fn module_detache_ou_sans_appel_en_cours_1722() {
        let size = PAGE;
        let base = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        } as usize;
        let mut m = fake(base, size);
        m.initialized = false;
        MODULES.lock().unwrap().push(m);
        assert!(use_module(base).is_none());
        MODULES.lock().unwrap().retain(|m| m.base != base);
        unmap_unless_in_use(base, size);
        assert!(!mapped(base, size));
    }
}
