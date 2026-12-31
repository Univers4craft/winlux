//! Registre des lecteurs dynamiques (images disque montées, lecteurs réseau…).
//!
//! Le registre est partagé entre tous les processus Winlux : c'est un fichier
//! texte à colonnes séparées par des tabulations, une ligne par lecteur :
//!
//! `lettre  type  point_de_montage  libellé  ro  source  périphérique  backend  [état]`
//!
//! - `type` : `image` (image disque montée), `network` (FTP, SFTP, SMB…),
//!   `disk` (clé USB, disque NTFS… monté par `winlux --volumes`) ;
//! - `ro` : `1` si le lecteur est en lecture seule ;
//! - `état` (optionnel) : `ok`, `offline` ou `connecting`. Un lecteur hors
//!   ligne est résolu vers un chemin inexistant pour échouer vite.
//!
//! C: (dossier personnel) et Z: (racine Linux) ne passent jamais par ici.

#![allow(dead_code)] // Une partie de l'API sert aux lecteurs réseau.

use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    pub letter: char,
    pub kind: String,
    pub mountpoint: PathBuf,
    pub label: String,
    pub read_only: bool,
    pub source: String,
    pub device: String,
    pub backend: String,
    pub state: String,
}

impl Mount {
    pub fn online(&self) -> bool {
        self.state.is_empty() || self.state == "ok"
    }

    fn to_line(&self) -> String {
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let mut l = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.letter,
            clean(&self.kind),
            clean(&self.mountpoint.to_string_lossy()),
            clean(&self.label),
            if self.read_only { 1 } else { 0 },
            clean(&self.source),
            clean(&self.device),
            clean(&self.backend),
        );
        if !self.state.is_empty() {
            l.push('\t');
            l.push_str(&clean(&self.state));
        }
        l
    }

    fn parse(line: &str) -> Option<Mount> {
        let c: Vec<&str> = line.split('\t').collect();
        if c.len() < 8 {
            return None;
        }
        let letter = c[0].chars().next()?.to_ascii_uppercase();
        if !letter.is_ascii_uppercase() || c[0].len() != 1 {
            return None;
        }
        Some(Mount {
            letter,
            kind: c[1].to_string(),
            mountpoint: PathBuf::from(c[2]),
            label: c[3].to_string(),
            read_only: c[4] == "1",
            source: c[5].to_string(),
            device: c[6].to_string(),
            backend: c[7].to_string(),
            state: c.get(8).map(|s| s.to_string()).unwrap_or_default(),
        })
    }
}

/// Dossier d'état partagé : `/run/winlux` si inscriptible, sinon
/// `$XDG_RUNTIME_DIR/winlux`, sinon le dossier de données Winlux.
pub fn state_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WINLUX_STATE_DIR") {
        return PathBuf::from(d);
    }
    let run = PathBuf::from("/run/winlux");
    if std::fs::create_dir_all(&run).is_ok() && writable(&run) {
        return run;
    }
    if let Some(x) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(x).join("winlux");
    }
    crate::paths::data_dir().unwrap_or_else(|| std::env::temp_dir().join("winlux"))
}

fn writable(p: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap_or_default();
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}

pub fn registry_file() -> PathBuf {
    state_dir().join("mounts.tsv")
}

/// Le registre de root (#1606) : disques, téléphones, images montées par
/// root. Dossier `root/` du dossier d'état, à root seul (0755) : le service
/// des volumes n'agit (démontage, suppression de dossier) que sur des
/// entrées qu'il a écrites lui-même. Les lecteurs des comptes (réseau,
/// images montées sans droits) restent dans `mounts.tsv`, ouvert à tous.
fn root_dir() -> PathBuf {
    state_dir().join("root")
}

fn root_registry_file() -> PathBuf {
    root_dir().join("mounts.tsv")
}

/// Processus de root : écrit et lit le registre de root seul.
fn privileged() -> bool {
    // Tests unitaires : root ou compte selon `WINLUX_TEST_PRIVILEGED`, quel
    // que soit le compte qui les lance (en root ou non).
    #[cfg(test)]
    return std::env::var_os("WINLUX_TEST_PRIVILEGED").is_some();
    #[cfg(not(test))]
    unsafe {
        libc::geteuid() == 0
    }
}

/// Propriétaire attendu des fichiers du registre de root : toujours root
/// (uid 0). Seuls les tests unitaires, qui ne tournent pas en root en CI,
/// nomment le compte qui joue root (`WINLUX_TEST_ROOT_UID`).
fn root_uid() -> u32 {
    #[cfg(test)]
    if let Some(uid) = std::env::var("WINLUX_TEST_ROOT_UID")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return uid;
    }
    0
}

/// Dossier ou fichier du registre de root digne de confiance : pas un lien,
/// à root, sans droit d'écriture pour le groupe ni les autres.
fn trusted(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    !meta.file_type().is_symlink() && meta.uid() == root_uid() && meta.mode() & 0o022 == 0
}

/// Crée (root) ou vérifie le dossier du registre de root. Un dossier posé
/// d'avance par un compte, à ce nom dans le dossier ouvert à tous, est mis
/// de côté puis remplacé.
fn ensure_root_dir() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let dir = root_dir();
    // L'init le crée avant toute session ; sinon (tests, ancienne image)
    // root le crée ici. Un nom posé d'avance par un compte est mis de côté
    // sous un nom imprévisible, en quelques essais au plus.
    for _ in 0..8 {
        match std::fs::symlink_metadata(&dir) {
            Ok(meta) if meta.is_dir() && trusted(&meta) => return Ok(dir),
            Ok(_) => {
                let mut rnd = [0u8; 8];
                let _ = unsafe { libc::getrandom(rnd.as_mut_ptr().cast(), rnd.len(), 0) };
                let aside =
                    dir.with_file_name(format!("root.refuse.{:016x}", u64::from_ne_bytes(rnd)));
                crate::log_warn!(
                    "volumes",
                    "{} n'appartient pas à root : mis de côté ({})",
                    dir.display(),
                    aside.display()
                );
                match std::fs::rename(&dir, &aside) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => continue,
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        match std::fs::DirBuilder::new().mode(0o755).create(&dir) {
            Ok(()) => {
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755))?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        // Revérifié : un compte a pu reposer quelque chose entre les deux.
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("{} : dossier de root introuvable", dir.display()),
    ))
}

/// Registre de root lu par tous : seulement si dossier et fichier sont à
/// root et protégés en écriture.
fn read_root_registry() -> Vec<Mount> {
    let dir = root_dir();
    match std::fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() && trusted(&meta) => {}
        _ => return Vec::new(),
    }
    read_registry_checked(&root_registry_file(), true)
}

fn parse_all(text: &str) -> Vec<Mount> {
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(Mount::parse)
        .collect()
}

/// Tous les lecteurs dynamiques déclarés : ceux de root, puis ceux des
/// comptes sur les lettres restées libres. Root ne lit que les siens
/// (#1606) : rien de ce qu'un compte écrit ne guide ses actions.
pub fn list() -> Vec<Mount> {
    let mut all = read_root_registry();
    if privileged() {
        return all;
    }
    for m in read_registry(&registry_file()) {
        if !all.iter().any(|x| x.letter == m.letter) {
            all.push(m);
        }
    }
    all.sort_by_key(|x| x.letter);
    all
}

/// Lettres de l'autre registre, interdites à celui qu'on écrit : un compte
/// ne prend jamais une lettre de root. Root ignore celles des comptes (un
/// compte ne peut pas lui prendre toutes les lettres), et la sienne gagne
/// à la lecture.
fn other_letters() -> Vec<char> {
    if privileged() {
        Vec::new()
    } else {
        read_root_registry().iter().map(|m| m.letter).collect()
    }
}

/// Registre lu sans suivre de lien ni bloquer sur un tube posé à sa place
/// (#1534) : seulement un fichier ordinaire.
fn read_registry(path: &std::path::Path) -> Vec<Mount> {
    read_registry_checked(path, false)
}

/// `owned` : le fichier doit en plus être à root et protégé en écriture.
fn read_registry_checked(path: &std::path::Path, owned: bool) -> Vec<Mount> {
    use std::io::Read;
    let mut text = String::new();
    match open_regular(path, std::fs::OpenOptions::new().read(true)) {
        Ok(f) if owned && !f.metadata().map(|m| trusted(&m)).unwrap_or(false) => Vec::new(),
        Ok(mut f) => {
            let _ = f.read_to_string(&mut text);
            parse_all(&text)
        }
        Err(_) => Vec::new(),
    }
}

pub fn get(letter: char) -> Option<Mount> {
    let l = letter.to_ascii_uppercase();
    list().into_iter().find(|m| m.letter == l)
}

/// Lettres réservées hors registre : C:, Z: et les `WINLUX_DRIVE_X`.
fn reserved(letter: char) -> bool {
    letter == 'C' || letter == 'Z' || std::env::var_os(format!("WINLUX_DRIVE_{letter}")).is_some()
}

fn first_free(used: &[Mount]) -> Option<char> {
    ('D'..='Y').find(|&l| !reserved(l) && !used.iter().any(|m| m.letter == l))
}

/// Première lettre libre de D: à Y: (les lecteurs réseau partent de Y: vers le bas).
pub fn alloc_letter() -> Option<char> {
    first_free(&list())
}

/// Plus longue attente du verrou (#1534) : le dossier d'état est ouvert à
/// tous (1777), un compte peut tenir `mounts.lock` aussi longtemps qu'il veut.
/// Le service des volumes (root) n'attend que quelques secondes et réessaie
/// à son passage suivant ; un compte attend plus, mais jamais sans fin.
const ROOT_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
const USER_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// `flock(LOCK_EX)`, au plus `wait`. Rend faux si le verrou n'a pas été
/// obtenu à temps.
fn lock_exclusive(fd: std::os::unix::io::RawFd, wait: std::time::Duration) -> bool {
    let until = std::time::Instant::now() + wait;
    loop {
        if unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Ouvre un fichier ordinaire du dossier d'état : jamais à travers un lien
/// symbolique (un compte y ferait pointer root vers un fichier du système),
/// sans bloquer sur un tube nommé posé à sa place, et refusé s'il n'est pas
/// un fichier ordinaire (#1534).
fn open_regular(
    path: &std::path::Path,
    opts: &mut std::fs::OpenOptions,
) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = opts
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} : pas un fichier ordinaire", path.display()),
        ));
    }
    Ok(f)
}

/// Lit, modifie et réécrit le registre sous son verrou, en une opération.
static LAST_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Vrai si le dernier `with_lock` n'a pas pu écrire le registre (verrou
/// occupé, dossier ou fichier refusé…) ; remis à faux à la lecture.
pub fn last_failed() -> bool {
    LAST_FAILED.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn with_lock<T>(
    f: impl FnOnce(&mut Vec<Mount>) -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut own_error = false;
    let r = with_lock_inner(|all| {
        let res = f(all);
        own_error = res.is_err();
        res
    });
    // Échec du verrou, du dossier ou de l'écriture : à réessayer. Une
    // erreur de la fonction elle-même (lettre déjà prise) ne l'est pas.
    if r.is_err() && !own_error {
        LAST_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    r
}

fn with_lock_inner<T>(f: impl FnOnce(&mut Vec<Mount>) -> std::io::Result<T>) -> std::io::Result<T> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::os::unix::io::AsRawFd;
    let root = privileged();
    let dir = if root {
        std::fs::create_dir_all(state_dir())?;
        ensure_root_dir()?
    } else {
        let d = state_dir();
        std::fs::create_dir_all(&d)?;
        d
    };
    let lock_path = dir.join("mounts.lock");
    // flock n'a pas besoin d'écrire : lecture seule si le fichier existe, pour
    // qu'un verrou partagé créé par root reste utilisable par les comptes.
    // Celui de root est à lui seul (0600) : aucun compte ne peut le tenir.
    let lock_mode = if root { 0o600 } else { 0o666 };
    let lock = match open_regular(&lock_path, std::fs::OpenOptions::new().read(true)) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let f = open_regular(
                &lock_path,
                std::fs::OpenOptions::new()
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .mode(lock_mode),
            )?;
            let _ = f.set_permissions(std::fs::Permissions::from_mode(lock_mode));
            f
        }
        Err(e) => return Err(e),
    };
    let wait = if root { ROOT_LOCK_WAIT } else { USER_LOCK_WAIT };
    if !lock_exclusive(lock.as_raw_fd(), wait) {
        // Jamais d'écriture sans le verrou : l'appelant réessaie plus tard.
        crate::log_warn!(
            "volumes",
            "verrou {} tenu plus de {} s : registre laissé tel quel",
            lock_path.display(),
            wait.as_secs()
        );
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("{} : verrou occupé", lock_path.display()),
        ));
    }
    let file = dir.join("mounts.tsv");
    let mut all = read_registry_checked(&file, root);
    let r = f(&mut all)?;
    // Nom imprévisible, créé neuf (O_EXCL, sans suivre de lien) : rien de
    // posé d'avance par un compte n'est suivi, tronqué ni retiré (#1534).
    let (tmp, mut out) = {
        let mut tries = 0;
        loop {
            let mut rnd = [0u8; 8];
            let _ = unsafe { libc::getrandom(rnd.as_mut_ptr().cast(), rnd.len(), 0) };
            let name = format!(
                "mounts.tsv.{}.{:016x}",
                std::process::id(),
                u64::from_ne_bytes(rnd)
            );
            let path = dir.join(name);
            match open_regular(
                &path,
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o644),
            ) {
                Ok(f) => break (path, f),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && tries < 8 => tries += 1,
                Err(e) => return Err(e),
            }
        }
    };
    {
        for m in all.iter() {
            writeln!(out, "{}", m.to_line())?;
        }
        // Sans fsync, une coupure juste après le rename pouvait laisser un
        // mounts.tsv vide (les lettres de lecteur disparaissaient).
        out.sync_all()?;
    }
    std::fs::rename(&tmp, &file)?;
    unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_UN) };
    Ok(r)
}

/// Ajoute un lecteur ; refuse une lettre déjà occupée ou réservée.
pub fn add(m: Mount) -> std::io::Result<()> {
    let taken = other_letters();
    with_lock(|all| {
        if reserved(m.letter)
            || taken.contains(&m.letter)
            || all.iter().any(|x| x.letter == m.letter)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("lettre {}: déjà utilisée", m.letter),
            ));
        }
        all.push(m);
        all.sort_by_key(|x| x.letter);
        Ok(())
    })
}

/// Réserve la première lettre libre et ajoute le lecteur en une opération.
pub fn add_auto(mut m: Mount) -> std::io::Result<char> {
    let taken = other_letters();
    with_lock(|all| {
        let l = ('D'..='Y')
            .find(|&l| !reserved(l) && !taken.contains(&l) && !all.iter().any(|m| m.letter == l))
            .ok_or_else(|| std::io::Error::other("aucune lettre de lecteur libre"))?;
        m.letter = l;
        all.push(m);
        all.sort_by_key(|x| x.letter);
        Ok(l)
    })
}

pub fn remove(letter: char) -> std::io::Result<Option<Mount>> {
    let l = letter.to_ascii_uppercase();
    with_lock(|all| {
        let pos = all.iter().position(|m| m.letter == l);
        Ok(pos.map(|i| all.remove(i)))
    })
}

/// Change l'état (`ok`, `offline`, `connecting`) d'un lecteur.
#[allow(dead_code)]
pub fn set_state(letter: char, state: &str) -> std::io::Result<()> {
    let l = letter.to_ascii_uppercase();
    with_lock(|all| {
        for m in all.iter_mut().filter(|m| m.letter == l) {
            m.state = state.to_string();
        }
        Ok(())
    })
}

/// Racine Linux d'une lettre dynamique, pour `paths::to_linux`.
pub fn root_of(letter: char) -> Option<PathBuf> {
    let m = get(letter)?;
    Some(if m.online() {
        m.mountpoint
    } else {
        PathBuf::from(format!("/nonexistent/winlux-offline/{}", m.letter))
    })
}

/// Masque de bits `GetLogicalDrives` des lecteurs dynamiques.
pub fn drive_mask() -> u32 {
    list()
        .iter()
        .fold(0, |acc, m| acc | 1 << (m.letter as u32 - 'A' as u32))
}

/// Valeur `GetDriveType` : 2 amovible, 3 fixe, 4 réseau, 5 CD, `None` sinon.
pub fn drive_type(letter: char) -> Option<u32> {
    get(letter).map(|m| match m.kind.as_str() {
        "network" => 4,
        // Disque branché : fixe (3) s'il est interne, amovible sinon.
        "disk" if m.backend.split(':').nth(1) == Some("fixed") => 3,
        "image" if m.source.to_ascii_lowercase().ends_with(".iso") => 5,
        _ => 2,
    })
}

/// `WinluxMountList(buf, cap)` : écrit en UTF-16 une ligne par lecteur
/// dynamique, `lettre\ttype\tlibellé\tro\tétat\tsource\n`, terminée par un
/// zéro. Renvoie le nombre de lecteurs (ou la taille requise en caractères,
/// négative, si `cap` est insuffisant).
pub unsafe extern "win64" fn winlux_mount_list(buf: *mut u16, cap: u32) -> i32 {
    // Images démontées hors de Winlux (redémarrage, umount manuel) : oubliées.
    crate::diskimage::prune_stale();
    let all = list();
    let mut text = String::new();
    for m in &all {
        let state = if m.state.is_empty() { "ok" } else { &m.state };
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            m.letter,
            m.kind,
            m.label,
            if m.read_only { 1 } else { 0 },
            state,
            m.source
        ));
    }
    let w: Vec<u16> = text.encode_utf16().collect();
    if buf.is_null() || (w.len() + 1) > cap as usize {
        return -((w.len() + 1) as i32);
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, w.len());
    *buf.add(w.len()) = 0;
    all.len() as i32
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "WinluxMountList" => fn winlux_mount_list,
    }
}

/// Sérialise les tests qui changent les variables d'environnement d'état.
#[cfg(test)]
pub static TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(letter: char) -> Mount {
        Mount {
            letter,
            kind: "image".into(),
            mountpoint: PathBuf::from("/run/winlux/media/x"),
            label: "Ubuntu 26.04".into(),
            read_only: true,
            source: "/home/u/ubuntu.iso".into(),
            device: "/dev/loop3".into(),
            backend: "loop".into(),
            state: String::new(),
        }
    }

    #[test]
    fn line_roundtrip() {
        let m = sample('E');
        assert_eq!(Mount::parse(&m.to_line()), Some(m.clone()));
        let mut n = m;
        n.state = "offline".into();
        let p = Mount::parse(&n.to_line()).unwrap();
        assert!(!p.online());
        assert!(Mount::parse("garbage").is_none());
    }

    #[test]
    fn registry_add_remove() {
        let _g = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("winlux-mounts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("WINLUX_STATE_DIR", &dir);
        let l = add_auto(sample('A')).unwrap();
        assert_eq!(l, 'D');
        assert_eq!(add_auto(sample('A')).unwrap(), 'E');
        assert!(add(sample('D')).is_err());
        assert!(add(sample('C')).is_err());
        add(sample('Y')).unwrap();
        assert_eq!(drive_mask(), 1 << 3 | 1 << 4 | 1 << 24);
        assert_eq!(drive_type('Y'), Some(5));
        set_state('Y', "offline").unwrap();
        assert!(root_of('Y').unwrap().starts_with("/nonexistent"));
        assert_eq!(remove('d').unwrap().map(|m| m.letter), Some('D'));
        assert_eq!(alloc_letter(), Some('D'));
        std::env::remove_var("WINLUX_STATE_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1606 : root écrit et lit son propre registre, à lui seul ; les
    /// entrées des comptes ne guident jamais root, et un compte ne prend
    /// jamais une lettre de root.
    #[test]
    fn registre_de_root_separe_1606() {
        use std::os::unix::fs::PermissionsExt;
        let _g = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("winlux-mounts-1606-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("WINLUX_STATE_DIR", &dir);
        // Le compte qui lance les tests joue root (la CI ne tourne pas en root).
        let me = unsafe { libc::geteuid() };
        std::env::set_var("WINLUX_TEST_ROOT_UID", me.to_string());
        // Un compte a posé d'avance un dossier root/ ouvert à tous.
        std::fs::create_dir(dir.join("root")).unwrap();
        std::fs::set_permissions(dir.join("root"), std::fs::Permissions::from_mode(0o777)).unwrap();
        std::fs::write(dir.join("root/mounts.tsv"), sample('F').to_line() + "\n").unwrap();
        // Entrées d'un compte dans le registre partagé, dont une sur D:.
        let mut evil = sample('D');
        evil.kind = "disk".into();
        evil.mountpoint = PathBuf::from("/home/autre");
        std::fs::write(
            dir.join("mounts.tsv"),
            format!("{}\n{}\n", evil.to_line(), sample('E').to_line()),
        )
        .unwrap();
        std::env::set_var("WINLUX_TEST_PRIVILEGED", "1");
        // Root ne voit rien du compte, ni le faux dossier root/.
        assert!(list().is_empty(), "{:?}", list());
        let mut disk = sample('D');
        disk.kind = "disk".into();
        assert_eq!(add_auto(disk).unwrap(), 'D');
        let meta = std::fs::metadata(dir.join("root")).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o755);
        let lock = std::fs::metadata(dir.join("root/mounts.lock")).unwrap();
        assert_eq!(lock.permissions().mode() & 0o777, 0o600);
        assert!(std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("root.refuse.")));
        assert_eq!(list().len(), 1);
        std::env::remove_var("WINLUX_TEST_PRIVILEGED");
        // Un compte : D: de root (pas celui du compte), puis E: du compte.
        let all = list();
        assert_eq!(all.iter().map(|m| m.letter).collect::<String>(), "DE");
        assert_eq!(all[0].mountpoint, PathBuf::from("/run/winlux/media/x"));
        assert!(add(sample('D')).is_err());
        assert_eq!(add_auto(sample('A')).unwrap(), 'F');
        // Fichier de root rendu inscriptible par tous : plus cru.
        std::fs::set_permissions(
            dir.join("root/mounts.tsv"),
            std::fs::Permissions::from_mode(0o666),
        )
        .unwrap();
        assert!(!list()
            .iter()
            .any(|m| m.mountpoint == PathBuf::from("/run/winlux/media/x") && m.kind == "disk"));
        // Registre de root protégé mais à un autre compte que root : écarté.
        std::fs::set_permissions(
            dir.join("root/mounts.tsv"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert_eq!(list()[0].mountpoint, PathBuf::from("/run/winlux/media/x"));
        std::env::set_var("WINLUX_TEST_ROOT_UID", (me + 1).to_string());
        assert!(!list()
            .iter()
            .any(|m| m.mountpoint == PathBuf::from("/run/winlux/media/x") && m.kind == "disk"));
        std::env::remove_var("WINLUX_TEST_ROOT_UID");
        std::env::remove_var("WINLUX_STATE_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #1534 : un compte qui tient le verrou ne fige pas root ; un lien posé
    /// au nom du fichier temporaire n'est ni suivi ni tronqué.
    #[test]
    fn verrou_borne_et_liens_ignores_1534() {
        use std::os::unix::io::AsRawFd;
        let _g = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("winlux-mounts-1534-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Verrou tenu par une autre ouverture : l'attente bornée abandonne.
        let lock = dir.join("mounts.lock");
        let held = std::fs::File::create(&lock).unwrap();
        assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX) }, 0);
        let other = std::fs::File::open(&lock).unwrap();
        let t = std::time::Instant::now();
        assert!(!lock_exclusive(
            other.as_raw_fd(),
            std::time::Duration::from_millis(200)
        ));
        assert!(t.elapsed() >= std::time::Duration::from_millis(200));
        drop(held);
        assert!(lock_exclusive(
            other.as_raw_fd(),
            std::time::Duration::from_millis(200)
        ));
        drop(other);
        // Lien au nom du fichier temporaire : la cible reste intacte.
        let target = dir.join("cible");
        std::fs::write(&target, "secret").unwrap();
        std::os::unix::fs::symlink(
            &target,
            dir.join(format!("mounts.tsv.{}", std::process::id())),
        )
        .unwrap();
        std::env::set_var("WINLUX_STATE_DIR", &dir);
        add(sample('Q')).unwrap();
        std::env::remove_var("WINLUX_STATE_DIR");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "secret");
        let text = std::fs::read_to_string(dir.join("mounts.tsv")).unwrap();
        assert!(text.starts_with("Q\t"), "{text}");
        // Tube nommé posé à la place du registre : lu comme vide, sans
        // bloquer, et jamais pris pour le registre.
        std::fs::remove_file(dir.join("mounts.tsv")).unwrap();
        let fifo = std::ffi::CString::new(dir.join("mounts.tsv").to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o666) }, 0);
        assert!(read_registry(&dir.join("mounts.tsv")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
