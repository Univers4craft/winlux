//! Fonctions kernel32 de toujours, encore importées par les programmes
//! Delphi / C++Builder et MSVC 32 bits (WinSCP, #486) : table d'atomes,
//! SetHandleCount, IsBadReadPtr, OpenMutexW, GetSystemTimes…

use std::collections::HashMap;
use std::sync::Mutex;

use crate::process::set_last_error;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_INVALID_HANDLE: u32 = 6;
const MAXINTATOM: usize = 0xC000;

// ---------- Atomes ----------

/// Table d'atomes (une seule pour les tables locale et globale : un seul
/// programme par processus). Atome chaîne = 0xC000 + rang.
#[derive(Default)]
struct Atoms {
    names: Vec<Option<(String, u32)>>,
    by_name: HashMap<String, u16>,
}

static ATOMS: Mutex<Option<Atoms>> = Mutex::new(None);

/// `#123` ou MAKEINTATOM(123) : atome entier, rendu tel quel.
fn integer_atom(name: &str) -> Option<u16> {
    let n: u32 = name.strip_prefix('#')?.parse().ok()?;
    (n > 0 && (n as usize) < MAXINTATOM).then_some(n as u16)
}

enum Name {
    Int(u16),
    Text(String),
}

unsafe fn name_of(p: usize, wide: bool) -> Option<Name> {
    if p == 0 {
        return None;
    }
    if p < 0x10000 {
        return (p > 0 && p < MAXINTATOM).then_some(Name::Int(p as u16));
    }
    let s = if wide {
        super::wstr(p as *const u16)
    } else {
        super::cstr(p as *const u8)
    };
    if s.is_empty() || s.chars().count() > 255 {
        return None;
    }
    Some(match integer_atom(&s) {
        Some(a) => Name::Int(a),
        None => Name::Text(s),
    })
}

fn add_atom(p: usize, wide: bool) -> u16 {
    let Some(name) = (unsafe { name_of(p, wide) }) else {
        set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    };
    let text = match name {
        Name::Int(a) => return a,
        Name::Text(t) => t,
    };
    let key = text.to_lowercase();
    let mut g = super::lock(&ATOMS);
    let t = g.get_or_insert_with(Atoms::default);
    if let Some(&a) = t.by_name.get(&key) {
        if let Some(Some((_, count))) = t.names.get_mut(a as usize - MAXINTATOM) {
            *count += 1;
        }
        return a;
    }
    let slot = t
        .names
        .iter()
        .position(Option::is_none)
        .unwrap_or(t.names.len());
    if slot >= 0x3FFF {
        set_last_error(8); // ERROR_NOT_ENOUGH_MEMORY
        return 0;
    }
    if slot == t.names.len() {
        t.names.push(None);
    }
    t.names[slot] = Some((text, 1));
    let atom = (MAXINTATOM + slot) as u16;
    t.by_name.insert(key, atom);
    atom
}

fn find_atom(p: usize, wide: bool) -> u16 {
    let Some(name) = (unsafe { name_of(p, wide) }) else {
        set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    };
    let text = match name {
        Name::Int(a) => return a,
        Name::Text(t) => t,
    };
    let g = super::lock(&ATOMS);
    match g.as_ref().and_then(|t| t.by_name.get(&text.to_lowercase())) {
        Some(&a) => a,
        None => {
            set_last_error(ERROR_FILE_NOT_FOUND);
            0
        }
    }
}

fn delete_atom(atom: u16) -> u16 {
    if (atom as usize) < MAXINTATOM {
        return 0;
    }
    let mut g = super::lock(&ATOMS);
    let Some(t) = g.as_mut() else {
        set_last_error(ERROR_INVALID_HANDLE);
        return atom;
    };
    let i = atom as usize - MAXINTATOM;
    let gone = match t.names.get_mut(i) {
        Some(Some((_, count))) => {
            *count -= 1;
            *count == 0
        }
        _ => {
            set_last_error(ERROR_INVALID_HANDLE);
            return atom;
        }
    };
    if gone {
        if let Some((name, _)) = t.names[i].take() {
            t.by_name.remove(&name.to_lowercase());
        }
    }
    0
}

pub(crate) fn atom_name(atom: u16) -> Option<String> {
    if atom == 0 {
        return None;
    }
    if (atom as usize) < MAXINTATOM {
        return Some(format!("#{atom}"));
    }
    let g = super::lock(&ATOMS);
    g.as_ref()?
        .names
        .get(atom as usize - MAXINTATOM)?
        .as_ref()
        .map(|(n, _)| n.clone())
}

pub extern "win64" fn add_atom_a(name: usize) -> u16 {
    add_atom(name, false)
}
pub extern "win64" fn add_atom_w(name: usize) -> u16 {
    add_atom(name, true)
}
pub extern "win64" fn find_atom_a(name: usize) -> u16 {
    find_atom(name, false)
}
pub extern "win64" fn find_atom_w(name: usize) -> u16 {
    find_atom(name, true)
}
pub extern "win64" fn delete_atom_k(atom: u16) -> u16 {
    delete_atom(atom)
}
/// GetAtomName : longueur copiée (sans le zéro), 0 si l'atome est inconnu.
pub unsafe extern "win64" fn get_atom_name_a(atom: u16, buf: *mut u8, size: i32) -> u32 {
    let Some(name) = atom_name(atom) else {
        set_last_error(ERROR_INVALID_HANDLE);
        return 0;
    };
    if buf.is_null() || size <= 0 {
        set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    super::put_text_a(&name, buf, size as u32)
}
pub unsafe extern "win64" fn get_atom_name_w(atom: u16, buf: *mut u16, size: i32) -> u32 {
    let Some(name) = atom_name(atom) else {
        set_last_error(ERROR_INVALID_HANDLE);
        return 0;
    };
    if buf.is_null() || size <= 0 {
        set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let w: Vec<u16> = name.encode_utf16().collect();
    let n = w.len().min(size as usize - 1);
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, n);
    *buf.add(n) = 0;
    n as u32
}
pub extern "win64" fn init_atom_table(_size: u32) -> i32 {
    1
}

// ---------- Divers ----------

/// SetHandleCount : sans effet depuis Win32, rend le nombre demandé.
pub extern "win64" fn set_handle_count(n: u32) -> u32 {
    n
}

/// IsBadReadPtr / IsBadWritePtr : vrai pour un pointeur nul (taille non
/// nulle) ou une plage que le processus ne peut pas lire / écrire.
///
/// Lecture : une sonde d'un octet par page (process_vm_readv sur nous-mêmes,
/// qui échoue proprement sur une page absente ou PROT_NONE), sans lire
/// /proc/self/maps. Des jeux (GameMaker, #1135) vérifient ainsi des
/// pointeurs et des chaînes en boucle : relire et analyser la carte
/// mémoire à chaque appel, voire à chaque caractère, les figeait.
fn bad_range(p: usize, len: usize, write: bool) -> i32 {
    if len == 0 {
        return 0;
    }
    if p == 0 || p.checked_add(len).is_none() {
        return 1;
    }
    if !write {
        return (!readable(p, len)) as i32;
    }
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
        return 0;
    };
    let mut at = p;
    let end = p + len;
    while at < end {
        let region = maps.lines().find_map(|l| {
            let mut f = l.split_whitespace();
            let (a, b) = f.next()?.split_once('-')?;
            let (a, b) = (
                usize::from_str_radix(a, 16).ok()?,
                usize::from_str_radix(b, 16).ok()?,
            );
            let perms = f.next()?.as_bytes();
            (a <= at && at < b).then_some((b, perms[0] == b'r', perms[1] == b'w'))
        });
        match region {
            Some((b, r, w)) if r && (!write || w) => at = b,
            _ => return 1,
        }
    }
    0
}

const PAGE: usize = 4096;

/// Vrai si chaque page de `[p, p + len)` se lit (un octet sondé par page).
fn readable(p: usize, len: usize) -> bool {
    // Une plage qui dépasse la fin de l'espace d'adresses ne se lit pas.
    let Some(end) = p.checked_add(len - 1) else {
        return false;
    };
    let last = end & !(PAGE - 1);
    let mut page = p & !(PAGE - 1);
    loop {
        if !probe(page.max(p)) {
            return false;
        }
        if page == last {
            return true;
        }
        page += PAGE;
    }
}

/// Lit un octet à `at` sans risquer de faute : process_vm_readv rend une
/// erreur (EFAULT) au lieu d'un SIGSEGV.
fn probe(at: usize) -> bool {
    let mut byte = 0u8;
    let local = libc::iovec {
        iov_base: (&mut byte as *mut u8).cast(),
        iov_len: 1,
    };
    let remote = libc::iovec {
        iov_base: at as *mut libc::c_void,
        iov_len: 1,
    };
    // SAFETY : un octet vers une variable locale ; l'adresse lue n'est
    // touchée que par le noyau, qui vérifie qu'elle est lisible.
    unsafe { libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0) == 1 }
}

pub extern "win64" fn is_bad_read_ptr(p: usize, len: usize) -> i32 {
    bad_range(p, len, false)
}
pub extern "win64" fn is_bad_write_ptr(p: usize, len: usize) -> i32 {
    bad_range(p, len, true)
}

/// IsBadStringPtrA/W : la chaîne se lit jusqu'à son zéro final ou jusqu'à
/// `max` caractères. Une seule sonde par page traversée.
unsafe fn bad_string(p: usize, max: usize, unit: usize) -> i32 {
    if p == 0 {
        return (max != 0) as i32;
    }
    let mut checked = usize::MAX;
    for i in 0..max {
        let Some(at) = i.checked_mul(unit).and_then(|o| p.checked_add(o)) else {
            return 1;
        };
        let Some(last) = at.checked_add(unit - 1) else {
            return 1;
        };
        for page in [at & !(PAGE - 1), last & !(PAGE - 1)] {
            if page != checked {
                if !probe(page.max(p)) {
                    return 1;
                }
                checked = page;
            }
        }
        let zero = if unit == 1 {
            *(at as *const u8) == 0
        } else {
            (at as *const u16).read_unaligned() == 0
        };
        if zero {
            return 0;
        }
    }
    0
}
pub unsafe extern "win64" fn is_bad_string_ptr_a(p: *const u8, max: usize) -> i32 {
    bad_string(p as usize, max, 1)
}
pub unsafe extern "win64" fn is_bad_string_ptr_w(p: *const u16, max: usize) -> i32 {
    bad_string(p as usize, max, 2)
}

/// OpenMutexW : même chose qu'OpenMutexA, nom converti.
pub unsafe extern "win64" fn open_mutex_w(access: u32, inherit: i32, name: *const u16) -> usize {
    if name.is_null() {
        return super::kernel32::open_mutex_a(access, inherit, std::ptr::null());
    }
    let mut a = super::encode_ansi(&super::wstr(name));
    a.push(0);
    super::kernel32::open_mutex_a(access, inherit, a.as_ptr())
}

/// GetSystemTimes : temps processeur cumulés (inactif, noyau, utilisateur)
/// en unités de 100 ns, lus dans /proc/stat. Comme Windows, le temps noyau
/// inclut le temps inactif.
pub unsafe extern "win64" fn get_system_times(
    idle: *mut u64,
    kernel: *mut u64,
    user: *mut u64,
) -> i32 {
    let text = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    let Some(line) = text.lines().find(|l| l.starts_with("cpu ")) else {
        set_last_error(31);
        return 0;
    };
    let v: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|x| x.parse().ok())
        .collect();
    let at = |i: usize| v.get(i).copied().unwrap_or(0);
    let hz = libc::sysconf(libc::_SC_CLK_TCK).max(1) as u64;
    let to100ns = |ticks: u64| ticks * 10_000_000 / hz;
    let idle_t = to100ns(at(3) + at(4));
    let sys = to100ns(at(2) + at(5) + at(6));
    let usr = to100ns(at(0) + at(1));
    for (p, val) in [(idle, idle_t), (kernel, sys + idle_t), (user, usr)] {
        if !p.is_null() {
            p.write_unaligned(val);
        }
    }
    1
}

pub fn exports() -> super::Exports {
    crate::exports! {
        "GlobalAddAtomA" => fn add_atom_a,
        "GlobalAddAtomW" => fn add_atom_w,
        "AddAtomA" => fn add_atom_a,
        "AddAtomW" => fn add_atom_w,
        "GlobalFindAtomA" => fn find_atom_a,
        "GlobalFindAtomW" => fn find_atom_w,
        "FindAtomA" => fn find_atom_a,
        "FindAtomW" => fn find_atom_w,
        "GlobalDeleteAtom" => fn delete_atom_k,
        "DeleteAtom" => fn delete_atom_k,
        "GlobalGetAtomNameA" => fn get_atom_name_a,
        "GlobalGetAtomNameW" => fn get_atom_name_w,
        "GetAtomNameA" => fn get_atom_name_a,
        "GetAtomNameW" => fn get_atom_name_w,
        "InitAtomTable" => fn init_atom_table,
        "SetHandleCount" => fn set_handle_count,
        "IsBadReadPtr" => fn is_bad_read_ptr,
        "IsBadWritePtr" => fn is_bad_write_ptr,
        "IsBadCodePtr" => fn is_bad_read_ptr,
        "IsBadStringPtrA" => fn is_bad_string_ptr_a,
        "IsBadStringPtrW" => fn is_bad_string_ptr_w,
        "OpenMutexW" => fn open_mutex_w,
        "OpenJobObjectA" => fn super::jobs::open_job_object_a,
        "OpenJobObjectW" => fn super::jobs::open_job_object_w,
        "GetSystemTimes" => fn get_system_times,
        "GetStringTypeA" => fn super::common_apps::get_string_type_ex_a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1135 : IsBadReadPtr / IsBadStringPtr sans /proc/self/maps, page
    /// interdite (PROT_NONE) détectée, chaîne arrêtée par son zéro avant.
    #[test]
    fn pointeurs_et_chaines_sondes_par_page_1135() {
        unsafe {
            let base = libc::mmap(
                std::ptr::null_mut(),
                2 * PAGE,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            ) as usize;
            assert_ne!(base as *mut libc::c_void, libc::MAP_FAILED);
            libc::mprotect((base + PAGE) as *mut libc::c_void, PAGE, libc::PROT_NONE);
            let end = base + PAGE;
            assert_eq!(is_bad_read_ptr(base, PAGE), 0);
            assert_eq!(is_bad_read_ptr(end - 8, 16), 1);
            assert_eq!(is_bad_read_ptr(end, 1), 1);
            assert_eq!(is_bad_read_ptr(0, 4), 1);
            assert_eq!(is_bad_read_ptr(0, 0), 0);
            assert_eq!(is_bad_read_ptr(usize::MAX - 2, 16), 1);
            assert_eq!(is_bad_write_ptr(base, 16), 0);
            // Chaîne qui finit juste avant la page interdite.
            let s = (end - 4) as *mut u8;
            s.copy_from(b"abc\0".as_ptr(), 4);
            assert_eq!(is_bad_string_ptr_a(s, 100), 0);
            // Sans zéro : la lecture déborde sur la page interdite.
            s.copy_from(b"abcd".as_ptr(), 4);
            assert_eq!(is_bad_string_ptr_a(s, 100), 1);
            assert_eq!(is_bad_string_ptr_a(s, 4), 0);
            // UTF-16 : un caractère à cheval sur la limite.
            let w = (end - 1) as *const u16;
            assert_eq!(is_bad_string_ptr_w(w, 1), 1);
            let w = (end - 4) as *mut u16;
            w.write_unaligned(0x41);
            w.add(1).write_unaligned(0);
            assert_eq!(is_bad_string_ptr_w(w, 10), 0);
            assert_eq!(is_bad_string_ptr_a(std::ptr::null(), 0), 0);
            assert_eq!(is_bad_string_ptr_a(std::ptr::null(), 1), 1);
            libc::munmap(base as *mut libc::c_void, 2 * PAGE);
        }
    }

    #[test]
    fn atomes_chaines_et_entiers() {
        let a = add_atom_a(c"WinluxAtomeTest".as_ptr() as usize);
        assert!(a as usize >= MAXINTATOM);
        assert_eq!(add_atom_a(c"winluxatometest".as_ptr() as usize), a);
        assert_eq!(find_atom_a(c"WINLUXATOMETEST".as_ptr() as usize), a);
        let mut buf = [0u8; 32];
        let n = unsafe { get_atom_name_a(a, buf.as_mut_ptr(), 32) };
        assert_eq!(&buf[..n as usize], b"WinluxAtomeTest");
        assert_eq!(delete_atom_k(a), 0);
        assert_eq!(find_atom_a(c"WinluxAtomeTest".as_ptr() as usize), a);
        assert_eq!(delete_atom_k(a), 0);
        assert_eq!(find_atom_a(c"WinluxAtomeTest".as_ptr() as usize), 0);
        assert_eq!(add_atom_a(c"#42".as_ptr() as usize), 42);
        assert_eq!(add_atom_a(42), 42);
    }

    #[test]
    fn pointeurs_douteux() {
        let x = [0u8; 16];
        assert_eq!(is_bad_read_ptr(x.as_ptr() as usize, 16), 0);
        assert_eq!(is_bad_read_ptr(0, 4), 1);
        assert_eq!(is_bad_read_ptr(0, 0), 0);
        assert_eq!(is_bad_write_ptr(is_bad_read_ptr as usize, 1), 1);
    }
}
