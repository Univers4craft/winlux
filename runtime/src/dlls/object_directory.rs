//! Répertoires du gestionnaire d'objets (`\BaseNamedObjects`,
//! `\Sessions\N\AppContainerNamedObjects\<SID>`…) ouverts par
//! NtOpenDirectoryObject (#2561).
//!
//! Microsoft Learn (ZwOpenDirectoryObject, ntifs.h) : la fonction « opens an
//! existing directory object and returns a handle to the object », et ce
//! handle se libère par ZwClose. Winlux n'a pas d'espace de noms d'objets :
//! les objets nommés vivent dans ses propres tables. Il reconnaît donc les
//! répertoires que Windows crée de lui-même pour une session et pour un
//! AppContainer, et rend pour chacun un handle que CloseHandle et NtClose
//! libèrent. Un autre nom est refusé avec STATUS_OBJECT_NAME_NOT_FOUND, et
//! le refus est journalisé avec le nom demandé.

use std::collections::HashMap;
use std::sync::Mutex;

const STATUS_SUCCESS: i32 = 0;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;
const STATUS_OBJECT_PATH_SYNTAX_BAD: i32 = 0xC000_003Bu32 as i32;
const STATUS_INVALID_HANDLE: i32 = 0xC000_0008u32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;

/// Handle → chemin absolu du répertoire.
static DIRECTORIES: Mutex<Option<HashMap<usize, String>>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<HashMap<usize, String>>> {
    DIRECTORIES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Le répertoire existe-t-il dans l'espace de noms qu'imite Winlux ?
fn known(path: &str) -> bool {
    let parts: Vec<&str> = path.split('\\').collect();
    let session = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let package = |s: &str| s.len() > 9 && s[..9].eq_ignore_ascii_case("S-1-15-2-");
    let eq = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    match parts.as_slice() {
        ["", ""] => true,
        ["", d] => eq(d, "BaseNamedObjects") || eq(d, "Sessions"),
        ["", s, n] => eq(s, "Sessions") && session(n),
        ["", s, n, d] => {
            eq(s, "Sessions")
                && session(n)
                && (eq(d, "BaseNamedObjects") || eq(d, "AppContainerNamedObjects"))
        }
        ["", s, n, d, sid] => {
            eq(s, "Sessions") && session(n) && eq(d, "AppContainerNamedObjects") && package(sid)
        }
        _ => false,
    }
}

/// Répertoires créés par NtCreateDirectoryObject dans ce processus (chemins
/// en minuscules, l'espace de noms ignorant la casse).
static CREATED: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

fn created(path: &str) -> bool {
    CREATED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|c| c.contains(&path.to_ascii_lowercase()))
}

/// Le répertoire existe-t-il, de lui-même ou créé ici ?
fn exists(path: &str) -> bool {
    known(path) || created(path)
}

/// Chemin d'un répertoire ouvert par ce module.
fn path_of(h: usize) -> Option<String> {
    lock().as_ref()?.get(&h).cloned()
}

/// CloseHandle et NtClose : vrai si le handle venait de ce module.
pub(crate) fn close(h: usize) -> bool {
    lock().as_mut().is_some_and(|m| m.remove(&h).is_some()) || close_link(h)
}

/// Liens symboliques ouverts : handle → cible.
static LINKS: Mutex<Option<HashMap<usize, String>>> = Mutex::new(None);

fn links() -> std::sync::MutexGuard<'static, Option<HashMap<usize, String>>> {
    LINKS.lock().unwrap_or_else(|e| e.into_inner())
}

fn close_link(h: usize) -> bool {
    links().as_mut().is_some_and(|m| m.remove(&h).is_some())
}

/// Le handle est-il un lien symbolique (NtQueryObject, « SymbolicLink ») ?
pub(crate) fn is_symbolic_link(h: usize) -> bool {
    links().as_ref().is_some_and(|m| m.contains_key(&h))
}

/// Cible des liens symboliques que Winlux sert. `\SystemRoot` désigne le
/// dossier de Windows ; Winlux le place en C:\Windows (GetWindowsDirectory),
/// et rend la cible sous la forme `\??\C:\Windows`, que ses fonctions de
/// fichiers ouvrent. Le runtime msys2 de Git pour Windows lit ce lien au
/// démarrage et s'arrête s'il manque.
fn link_target(path: &str) -> Option<String> {
    if let Some(t) = CREATED_LINKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&path.to_ascii_lowercase()).cloned())
    {
        return Some(t);
    }
    if path.eq_ignore_ascii_case("\\SystemRoot") {
        let mut buf = [0u16; 260];
        let n = unsafe {
            crate::dlls::kernel32_misc::get_windows_directory_w(buf.as_mut_ptr(), buf.len() as u32)
        } as usize;
        let dir = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        return Some(format!("\\??\\{dir}"));
    }
    None
}

/// Liens créés par le programme (NtCreateSymbolicLinkObject) : nom en
/// minuscules → cible.
static CREATED_LINKS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// ntdll!NtCreateSymbolicLinkObject(LinkHandle, DesiredAccess,
/// ObjectAttributes, LinkTarget) (Learn, ZwCreateSymbolicLinkObject) : le
/// lien vit tant que le processus tourne, et NtOpenSymbolicLinkObject le
/// retrouve. Un nom déjà pris rend STATUS_OBJECT_NAME_COLLISION.
pub unsafe extern "win64" fn nt_create_symbolic_link_object(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
    target: *const u8,
) -> i32 {
    if handle.is_null() || target.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let path = match requested(attrs) {
        Ok(p) => p,
        Err(status) => return status,
    };
    let len = std::ptr::read_unaligned(target as *const u16) as usize / 2;
    let buf = std::ptr::read_unaligned(target.add(8) as *const *const u16);
    let text = if buf.is_null() || len == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(buf, len))
    };
    if link_target(&path).is_some() || exists(&path) {
        return STATUS_OBJECT_NAME_COLLISION;
    }
    CREATED_LINKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(path.to_ascii_lowercase(), text.clone());
    let h = crate::dlls::kernel32::new_handle_number();
    links().get_or_insert_with(HashMap::new).insert(h, text);
    *handle = h;
    STATUS_SUCCESS
}

/// ntdll!NtOpenSymbolicLinkObject(LinkHandle, DesiredAccess,
/// ObjectAttributes) (Learn, ZwOpenSymbolicLinkObject). Un lien inconnu
/// rend STATUS_OBJECT_NAME_NOT_FOUND et le nom est journalisé.
pub unsafe extern "win64" fn nt_open_symbolic_link_object(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let path = match requested(attrs) {
        Ok(p) => p,
        Err(status) => return status,
    };
    let Some(target) = link_target(&path) else {
        crate::log_warn!(
            "process",
            "NtOpenSymbolicLinkObject : lien « {path} » inconnu de Winlux"
        );
        return STATUS_OBJECT_NAME_NOT_FOUND;
    };
    let h = crate::dlls::kernel32::new_handle_number();
    links().get_or_insert_with(HashMap::new).insert(h, target);
    *handle = h;
    STATUS_SUCCESS
}

/// ntdll!NtQuerySymbolicLinkObject(LinkHandle, LinkTarget, ReturnedLength)
/// (Learn, ZwQuerySymbolicLinkObject) : copie la cible dans la
/// UNICODE_STRING fournie (Buffer et MaximumLength posés par l'appelant).
/// Trop petite : STATUS_BUFFER_TOO_SMALL, et ReturnedLength reçoit la
/// longueur nécessaire en octets. Le zéro final est ajouté s'il tient.
pub unsafe extern "win64" fn nt_query_symbolic_link_object(
    handle: usize,
    target: *mut u8,
    returned: *mut u32,
) -> i32 {
    let Some(text) = links().as_ref().and_then(|m| m.get(&handle).cloned()) else {
        return STATUS_INVALID_HANDLE;
    };
    if target.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let bytes = wide.len() * 2;
    if !returned.is_null() {
        std::ptr::write_unaligned(returned, bytes as u32);
    }
    let max = std::ptr::read_unaligned(target.add(2) as *const u16) as usize;
    let buf = std::ptr::read_unaligned(target.add(8) as *const *mut u16);
    if buf.is_null() || max < bytes {
        return STATUS_BUFFER_TOO_SMALL;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), buf, wide.len());
    if max >= bytes + 2 {
        *buf.add(wide.len()) = 0;
    }
    std::ptr::write_unaligned(target as *mut u16, bytes as u16);
    STATUS_SUCCESS
}

/// Le handle est-il un répertoire d'objets (NtQueryObject) ?
pub(crate) fn is_directory(h: usize) -> bool {
    path_of(h).is_some()
}

/// DuplicateHandle (#3004) : un nouveau numéro pour le même répertoire.
/// Fermer l'un ne ferme pas l'autre. Le broker du bac à sable de Chromium
/// ouvre un répertoire puis en donne une copie à son enfant.
#[track_caller]
pub(crate) fn duplicate(h: usize) -> Option<usize> {
    let path = path_of(h)?;
    let copy = crate::dlls::kernel32::new_handle_number();
    lock().get_or_insert_with(HashMap::new).insert(copy, path);
    Some(copy)
}

/// Chemin à transmettre à un autre processus (`inherit::describe`, #3004).
pub(crate) fn export(h: usize) -> Option<String> {
    path_of(h)
}

/// Reprend dans ce processus, au numéro `h`, un répertoire transmis par un
/// autre (`inherit::adopt_one`, #3004). Seul un chemin que ce module sait
/// ouvrir est repris.
pub(crate) fn adopt(h: usize, path: String) -> bool {
    if !known(&path) {
        return false;
    }
    lock().get_or_insert_with(HashMap::new).insert(h, path);
    true
}

/// Nom complet d'un objet (répertoire racine compris) pour les autres
/// modules de ntdll.
pub(crate) unsafe fn requested_name(attrs: *const u8) -> Result<String, i32> {
    requested(attrs)
}

/// Nom lu dans OBJECT_ATTRIBUTES (x64 : RootDirectory +0x8, ObjectName +0x10).
unsafe fn requested(attrs: *const u8) -> Result<String, i32> {
    if attrs.is_null() {
        return Err(STATUS_INVALID_PARAMETER);
    }
    let root = std::ptr::read_unaligned(attrs.add(0x8) as *const usize);
    let name = std::ptr::read_unaligned(attrs.add(0x10) as *const *const u8);
    let text = if name.is_null() {
        String::new()
    } else {
        let len = std::ptr::read_unaligned(name as *const u16) as usize / 2;
        let buf = std::ptr::read_unaligned(name.add(8) as *const *const u16);
        if buf.is_null() || len == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(buf, len))
        }
    };
    if root != 0 {
        let base = path_of(root).ok_or(STATUS_INVALID_PARAMETER)?;
        if text.is_empty() {
            return Ok(base);
        }
        let base = base.trim_end_matches('\\');
        return Ok(format!("{base}\\{text}"));
    }
    if !text.starts_with('\\') {
        return Err(STATUS_OBJECT_PATH_SYNTAX_BAD);
    }
    Ok(text)
}

/// ntdll!NtOpenDirectoryObject(DirectoryHandle, DesiredAccess, ObjectAttributes).
pub unsafe extern "win64" fn nt_open_directory_object(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
) -> i32 {
    if handle.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let path = match requested(attrs) {
        Ok(p) => p,
        Err(status) => return status,
    };
    let trimmed = if path.len() > 1 {
        path.trim_end_matches('\\')
    } else {
        path.as_str()
    };
    if !exists(trimmed) {
        crate::log_warn!(
            "process",
            "NtOpenDirectoryObject : répertoire « {path} » inconnu de Winlux (#2561)"
        );
        return STATUS_OBJECT_NAME_NOT_FOUND;
    }
    let h = crate::dlls::kernel32::new_handle_number();
    lock()
        .get_or_insert_with(HashMap::new)
        .insert(h, trimmed.to_string());
    *handle = h;
    STATUS_SUCCESS
}

const STATUS_OBJECT_NAME_EXISTS: i32 = 0x4000_0000;
const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035u32 as i32;
const STATUS_OBJECT_PATH_NOT_FOUND: i32 = 0xC000_003Au32 as i32;
/// OBJ_OPENIF (Learn, OBJECT_ATTRIBUTES) : ouvrir l'objet s'il existe déjà.
const OBJ_OPENIF: u32 = 0x80;

/// ntdll!NtCreateDirectoryObject(DirectoryHandle, DesiredAccess,
/// ObjectAttributes). Learn (ZwCreateDirectoryObject) : « creates or opens
/// an object-directory object ». Le runtime msys2 (Git pour Windows) y range
/// ses objets nommés. Winlux n'a pas d'espace de noms d'objets : il retient
/// le chemin créé, sous un parent existant, pour que NtOpenDirectoryObject
/// et les noms relatifs le retrouvent. Un nom déjà présent rend
/// STATUS_OBJECT_NAME_EXISTS avec OBJ_OPENIF, STATUS_OBJECT_NAME_COLLISION
/// sinon. Sans nom, le répertoire est anonyme.
pub unsafe extern "win64" fn nt_create_directory_object(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
) -> i32 {
    if handle.is_null() || attrs.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let root = std::ptr::read_unaligned(attrs.add(0x8) as *const usize);
    let name = std::ptr::read_unaligned(attrs.add(0x10) as *const *const u8);
    let flags = std::ptr::read_unaligned(attrs.add(0x18) as *const u32);
    let anonymous =
        root == 0 && (name.is_null() || std::ptr::read_unaligned(name as *const u16) == 0);
    let path = if anonymous {
        String::new()
    } else {
        match requested(attrs) {
            Ok(p) => p.trim_end_matches('\\').to_string(),
            Err(status) => return status,
        }
    };
    let mut status = STATUS_SUCCESS;
    if !anonymous {
        if exists(&path) {
            if flags & OBJ_OPENIF == 0 {
                return STATUS_OBJECT_NAME_COLLISION;
            }
            status = STATUS_OBJECT_NAME_EXISTS;
        } else {
            let parent = match path.rfind('\\') {
                Some(0) => "\\",
                Some(i) => &path[..i],
                None => return STATUS_OBJECT_PATH_SYNTAX_BAD,
            };
            if !exists(parent) {
                return STATUS_OBJECT_PATH_NOT_FOUND;
            }
            CREATED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert_with(Default::default)
                .insert(path.to_ascii_lowercase());
        }
    }
    let h = crate::dlls::kernel32::new_handle_number();
    lock().get_or_insert_with(HashMap::new).insert(h, path);
    *handle = h;
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// UNICODE_STRING (16 octets) puis OBJECT_ATTRIBUTES (48 octets), x64.
    fn attributes(root: usize, name: &[u16], us: &mut [u8; 16], oa: &mut [u8; 48]) {
        let bytes = (name.len() * 2) as u16;
        us[0..2].copy_from_slice(&bytes.to_le_bytes());
        us[2..4].copy_from_slice(&bytes.to_le_bytes());
        us[8..16].copy_from_slice(&(name.as_ptr() as usize).to_le_bytes());
        oa[0..4].copy_from_slice(&48u32.to_le_bytes());
        oa[8..16].copy_from_slice(&root.to_le_bytes());
        oa[16..24].copy_from_slice(&(us.as_ptr() as usize).to_le_bytes());
    }

    #[test]
    fn repertoire_des_objets_d_un_conteneur() {
        let name = wide("\\Sessions\\1\\AppContainerNamedObjects\\S-1-15-2-1-2-3-4-5-6-7");
        let (mut us, mut oa) = ([0u8; 16], [0u8; 48]);
        attributes(0, &name, &mut us, &mut oa);
        let mut h = 0usize;
        let st = unsafe { nt_open_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(is_directory(h));

        // Nom relatif au répertoire ouvert : le même répertoire.
        let empty: Vec<u16> = Vec::new();
        let (mut us2, mut oa2) = ([0u8; 16], [0u8; 48]);
        attributes(h, &empty, &mut us2, &mut oa2);
        let mut h2 = 0usize;
        let st = unsafe { nt_open_directory_object(&mut h2, 0x3, oa2.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert_ne!(h2, h);

        assert_eq!(unsafe { crate::dlls::ntdll::nt_close(h) }, STATUS_SUCCESS);
        assert!(!is_directory(h));
        assert_eq!(crate::dlls::kernel32::close_handle(h2), 1);
        assert!(!is_directory(h2));
    }

    /// #3004 : DuplicateHandle d'un répertoire rend un handle distinct vers
    /// le même chemin ; fermer l'original ne ferme pas la copie ; la copie
    /// se décrit et se reprend comme dans un autre processus.
    #[test]
    fn copie_d_un_repertoire_d_objets_3004() {
        let name = wide("\\Sessions\\1\\BaseNamedObjects");
        let (mut us, mut oa) = ([0u8; 16], [0u8; 48]);
        attributes(0, &name, &mut us, &mut oa);
        let mut h = 0usize;
        let st = unsafe { nt_open_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);

        let mut copie = 0usize;
        let me = crate::dlls::kernel32::get_current_process();
        let ok = unsafe { crate::dlls::kernel32::duplicate_handle(me, h, me, &mut copie, 0, 0, 2) };
        assert_eq!(ok, 1, "DuplicateHandle d'un répertoire d'objets");
        assert_ne!(copie, h);
        assert_eq!(
            crate::dlls::kernel32::object_type_name(copie),
            Some("Directory")
        );
        assert_eq!(crate::dlls::kernel32::close_handle(h), 1);
        assert!(!is_directory(h));
        assert_eq!(
            export(copie).as_deref(),
            Some("\\Sessions\\1\\BaseNamedObjects")
        );

        let (desc, fds) = crate::dlls::inherit::describe(copie, false).expect("transmissible");
        assert!(fds.is_empty());
        assert!(close(copie));
        let repris = crate::dlls::inherit::adopt_one(&desc, 0, |_| None).expect("repris");
        assert_eq!(repris, copie);
        assert!(is_directory(repris));
        assert!(close(repris));

        // Un chemin que Winlux ne sait pas ouvrir n'est pas repris.
        assert!(!adopt(0x7ff0_1000, "\\Inexistant".into()));
        assert!(!is_directory(0x7ff0_1000));
    }

    #[test]
    fn repertoire_inconnu_ou_mal_forme() {
        let mut h = 0usize;
        let name = wide("\\Sessions\\1\\Inexistant");
        let (mut us, mut oa) = ([0u8; 16], [0u8; 48]);
        attributes(0, &name, &mut us, &mut oa);
        let st = unsafe { nt_open_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_OBJECT_NAME_NOT_FOUND);

        let name = wide("BaseNamedObjects");
        attributes(0, &name, &mut us, &mut oa);
        let st = unsafe { nt_open_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_OBJECT_PATH_SYNTAX_BAD);

        let st = unsafe { nt_open_directory_object(&mut h, 0xF, std::ptr::null()) };
        assert_eq!(st, STATUS_INVALID_PARAMETER);

        let name = wide("\\BaseNamedObjects");
        attributes(0, &name, &mut us, &mut oa);
        let st = unsafe { nt_open_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(close(h));
    }

    /// Git pour Windows (msys2) crée ses répertoires d'objets : création
    /// sous un parent existant, réouverture par NtOpenDirectoryObject et
    /// par nom relatif, OBJ_OPENIF, collision et parent absent.
    #[test]
    fn creation_d_un_repertoire_d_objets() {
        let name = wide("\\Sessions\\1\\BaseNamedObjects\\essai-msys-creation");
        let (mut us, mut oa) = ([0u8; 16], [0u8; 48]);
        attributes(0, &name, &mut us, &mut oa);
        let mut h = 0usize;
        let st = unsafe { nt_create_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(is_directory(h));

        let mut h2 = 0usize;
        let st = unsafe { nt_create_directory_object(&mut h2, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_OBJECT_NAME_COLLISION);
        oa[24..28].copy_from_slice(&OBJ_OPENIF.to_le_bytes());
        let st = unsafe { nt_create_directory_object(&mut h2, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_OBJECT_NAME_EXISTS);
        assert!(close(h2));

        let mut h3 = 0usize;
        let st = unsafe { nt_open_directory_object(&mut h3, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(close(h3));

        let enfant = wide("sous");
        let (mut us2, mut oa2) = ([0u8; 16], [0u8; 48]);
        attributes(h, &enfant, &mut us2, &mut oa2);
        let mut h4 = 0usize;
        let st = unsafe { nt_create_directory_object(&mut h4, 0xF, oa2.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(close(h4));
        assert!(close(h));

        let orphelin = wide("\\Sessions\\1\\Absent\\x");
        attributes(0, &orphelin, &mut us, &mut oa);
        let st = unsafe { nt_create_directory_object(&mut h, 0xF, oa.as_ptr()) };
        assert_eq!(st, STATUS_OBJECT_PATH_NOT_FOUND);

        let (us3, mut oa3) = ([0u8; 16], [0u8; 48]);
        let _ = us3;
        oa3[0..4].copy_from_slice(&48u32.to_le_bytes());
        let st = unsafe { nt_create_directory_object(&mut h, 0xF, oa3.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(close(h));
    }

    /// Git pour Windows (msys2) lit \\SystemRoot au démarrage : le lien
    /// s'ouvre, sa cible se lit (taille requise si le tampon est trop
    /// petit), et le handle se ferme comme les autres.
    #[test]
    fn lien_symbolique_systemroot() {
        let name = wide("\\SYSTEMROOT");
        let (mut us, mut oa) = ([0u8; 16], [0u8; 48]);
        attributes(0, &name, &mut us, &mut oa);
        let mut h = 0usize;
        let st = unsafe { nt_open_symbolic_link_object(&mut h, 1, oa.as_ptr()) };
        assert_eq!(st, STATUS_SUCCESS);
        assert!(is_symbolic_link(h));
        assert_eq!(
            crate::dlls::kernel32::object_type_name(h),
            Some("SymbolicLink")
        );

        let attendu = "\\??\\C:\\Windows";
        let mut petit = [0u16; 4];
        let mut cible = [0u8; 16];
        cible[2..4].copy_from_slice(&8u16.to_le_bytes());
        cible[8..16].copy_from_slice(&(petit.as_mut_ptr() as usize).to_le_bytes());
        let mut n = 0u32;
        let st = unsafe { nt_query_symbolic_link_object(h, cible.as_mut_ptr(), &mut n) };
        assert_eq!(st, STATUS_BUFFER_TOO_SMALL);
        assert_eq!(n as usize, attendu.len() * 2);

        let mut grand = [0xFFFFu16; 64];
        cible[2..4].copy_from_slice(&128u16.to_le_bytes());
        cible[8..16].copy_from_slice(&(grand.as_mut_ptr() as usize).to_le_bytes());
        let st = unsafe { nt_query_symbolic_link_object(h, cible.as_mut_ptr(), &mut n) };
        assert_eq!(st, STATUS_SUCCESS);
        let len = u16::from_le_bytes([cible[0], cible[1]]) as usize / 2;
        assert_eq!(String::from_utf16_lossy(&grand[..len]), attendu);
        assert_eq!(grand[len], 0);

        assert_eq!(unsafe { crate::dlls::ntdll::nt_close(h) }, STATUS_SUCCESS);
        assert!(!is_symbolic_link(h));
        let st = unsafe { nt_query_symbolic_link_object(h, cible.as_mut_ptr(), &mut n) };
        assert_eq!(st, STATUS_INVALID_HANDLE);

        let inconnu = wide("\\Inexistant");
        attributes(0, &inconnu, &mut us, &mut oa);
        let st = unsafe { nt_open_symbolic_link_object(&mut h, 1, oa.as_ptr()) };
        assert_eq!(st, STATUS_OBJECT_NAME_NOT_FOUND);
    }
}
