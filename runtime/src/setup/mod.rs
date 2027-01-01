//! Installateurs Windows NSIS et Inno Setup, installés par Winlux lui-même.
//!
//! Les deux formats d'installateurs les plus répandus sont des `.exe` 32 bits
//! qui contiennent leurs fichiers compressés et un « script » d'installation.
//! Plutôt que d'exécuter leur code Windows, Winlux lit ce contenu (format
//! publié par chaque projet), extrait les fichiers, écrit le registre, crée
//! les raccourcis et inscrit l'application dans « Applications installées ».
//! Tout ce qui est créé est noté dans un journal pour une désinstallation
//! propre (`~/.local/share/winlux/setup/`).
//!
//! `winlux setup.exe` (double-clic) passe ici automatiquement ;
//! `winlux --setup …` donne accès aux options (voir `USAGE`).

pub mod appx_signature;
pub mod burn;
pub mod elevation;
pub mod inno;
mod inno_layout;
pub mod license;
pub mod lzma;
pub mod msix;
pub mod nsis;
mod nsis_bzip2;
pub mod programs;
pub mod run;
pub mod sevenz;
pub mod squirrel;
pub mod web;

use crate::dlls::advapi32::{apply_registry_edits, registry_key_is_empty, RegEdit};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

const USAGE: &str = "Winlux : installateurs NSIS et Inno Setup, paquets MSIX et AppX
  winlux --setup installateur.exe [/D=dossier]   installer
        [/nodesktop | --desktop]                  sans raccourci sur le Bureau, ou avec
  winlux --setup paquet.msix|.appx|.msixbundle   installer un paquet MSIX
        [--allow-unverified]                      même d'un éditeur non vérifié (code 3 sinon)
  winlux --setup --info installateur.exe          type, nom, version, dossier
  winlux --setup --license installateur.exe|.msi  contrat de licence (code 1 : aucun)
  winlux --setup --list                           applications installées ainsi
  winlux --setup --uninstall IDENTIFIANT|désinstalleur.exe
  winlux --setup --programs [--out FICHIER]       toutes les applications inscrites
  winlux --setup --remove CLÉ [--out FICHIER]     désinstaller l'une d'elles";

/// Type d'installateur reconnu dans un `.exe`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nsis,
    Inno,
    /// Paquet MSIX ou AppX (archive ZIP, pas un .exe).
    Msix,
    /// Exécutable auto-extractible 7z (installateur de 7-Zip…).
    SevenZip,
    /// Setup.exe Squirrel.Windows (Claude, Slack, Discord…).
    Squirrel,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Nsis => "nsis",
            Kind::Inno => "inno",
            Kind::Msix => "msix",
            Kind::SevenZip => "7z",
            Kind::Squirrel => "squirrel",
        }
    }
}

/// Reconnaît un installateur NSIS ou Inno Setup.
pub fn detect(data: &[u8]) -> Option<Kind> {
    if data.len() < 64 || &data[..2] != b"MZ" {
        return None;
    }
    // Un Setup.exe Squirrel sans paquet complet le télécharge lui-même :
    // il s'exécute comme tout programme (#3022).
    if squirrel::carries_full_package(data) {
        return Some(Kind::Squirrel);
    }
    if inno::find_offsets(data).is_some() {
        return Some(Kind::Inno);
    }
    if nsis::find_header(data).is_some() {
        return Some(Kind::Nsis);
    }
    if sevenz::find_archive(data).is_some() {
        return Some(Kind::SevenZip);
    }
    None
}

/// Lit le début d'un fichier et dit s'il s'agit d'un installateur.
pub fn detect_file(path: &Path) -> Option<Kind> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() < 4096 {
        return None;
    }
    // Projeté, pas lu : lancer claude.exe (300 Mo) en faisait une copie (#997).
    let data = crate::loader::ImageFile::open(path).ok()?;
    detect(&data)
}

/// Résumé d'un installateur (pour l'interface et `--info`).
pub struct Info {
    pub kind: Kind,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub default_dir: String,
}

/// Journal d'exécution (stderr et fichier facultatif).
pub struct Logger {
    pub quiet: bool,
}

impl Logger {
    pub fn log(&mut self, msg: &str) {
        if !self.quiet {
            eprintln!("setup : {msg}");
        }
    }
}

/// Options d'installation communes.
#[derive(Default, Clone)]
pub struct Options {
    /// Dossier d'installation imposé (chemin Windows).
    pub dir: Option<String>,
    /// Pas de raccourci sur le Bureau.
    pub no_desktop: bool,
    /// Raccourci sur le Bureau demandé (case cochée de l'assistant,
    /// `--desktop`) : posé même si l'installateur ne le fait pas (#2295).
    pub desktop: bool,
    /// L'utilisateur a confirmé l'installation d'un paquet MSIX dont
    /// l'éditeur n'est pas vérifié (`--allow-unverified`).
    pub allow_unverified: bool,
    /// Installation sans interface (/S, /SILENT, /VERYSILENT,
    /// /SUPPRESSMSGBOXES) : les boîtes de message de l'installateur ne sont
    /// pas montrées (#2882).
    pub silent: bool,
}

/// Programme (.exe, .dll…) chargé par un processus vivant : Windows refuse
/// de le rouvrir en écriture (ERROR_SHARING_VIOLATION), et l'installateur
/// demande alors de fermer le programme. Le réécrire sur place changerait
/// les pages projetées sous le programme ouvert, qui planterait et perdrait
/// le travail en cours (#2900). `ask` rend vrai pour réessayer : avec un
/// écran, la personne est invitée à fermer le programme (Annuler par
/// défaut) ; sans écran, ou sur Annuler, l'écriture est refusée.
fn wait_image_free(path: &Path, ask: &mut dyn FnMut(&str) -> bool) -> std::io::Result<()> {
    while crate::image_lock::in_use(path) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        crate::trace!(
            "installation : {} en cours d'exécution, écriture suspendue",
            path.display()
        );
        if !ask(&name) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::ResourceBusy,
                format!(
                    "{} est en cours d'exécution (ERROR_SHARING_VIOLATION)",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

/// Texte de la boîte « programme ouvert », dans la langue de l'interface.
fn close_prompt(lang: &str, name: &str) -> (&'static str, String) {
    match lang.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("en") => (
            "Program in use",
            format!("{name} is running.\n\nClose it, then click Retry to continue the installation, or Cancel to stop it."),
        ),
        Some("de") => (
            "Programm wird verwendet",
            format!("{name} wird ausgeführt.\n\nSchließen Sie das Programm und klicken Sie auf „Wiederholen“, um die Installation fortzusetzen, oder auf „Abbrechen“, um sie zu beenden."),
        ),
        Some("es") => (
            "Programa en uso",
            format!("{name} se está ejecutando.\n\nCiérrelo y haga clic en Reintentar para continuar la instalación, o en Cancelar para detenerla."),
        ),
        _ => (
            "Programme en cours d'utilisation",
            format!("{name} est ouvert.\n\nFermez-le, puis cliquez sur Réessayer pour poursuivre l'installation, ou sur Annuler pour l'arrêter."),
        ),
    }
}

/// Réessayer (vrai) ou Annuler (faux, le choix par défaut).
fn ask_close(name: &str) -> bool {
    let (caption, text) = close_prompt(&crate::permissions::interface_lang(), name);
    // MB_RETRYCANCEL | MB_ICONWARNING | MB_DEFBUTTON2
    let answer =
        unsafe { crate::dlls::dialogs::message_box(0, &text, caption, 0x5 | 0x30 | 0x100) };
    answer == 4
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

/// Texte UTF-16 petit-boutiste (arrêté au premier nul si `nul`).
pub fn utf16_text(b: &[u8], nul: bool) -> String {
    let units: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| !nul || u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

pub fn utf16z(s: &str) -> Vec<u8> {
    let mut v: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    v.extend([0, 0]);
    v
}

/// Dossiers Windows standard tels que Winlux les présente (mêmes conventions
/// que le msiexec intégré). Chemins sans barre finale.
pub struct Folders {
    pub x64: bool,
}

impl Folders {
    pub fn program_files(&self) -> &'static str {
        if self.x64 {
            "C:\\Program Files"
        } else {
            "C:\\Program Files (x86)"
        }
    }

    pub fn start_menu() -> &'static str {
        "C:\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu"
    }

    pub fn programs() -> String {
        format!("{}\\Programs", Self::start_menu())
    }

    /// Bureau XDG de l'utilisateur, en chemin Windows.
    pub fn desktop() -> String {
        let home = crate::paths::drive_c();
        let mut dir = home.join("Desktop");
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        if let Ok(text) = std::fs::read_to_string(config.join("user-dirs.dirs")) {
            for line in text.lines() {
                if let Some(v) = line.strip_prefix("XDG_DESKTOP_DIR=") {
                    let v = v.trim_matches('"');
                    let home_s = std::env::var("HOME").unwrap_or_default();
                    dir = PathBuf::from(v.replace("$HOME", &home_s));
                }
            }
        } else if home.join("Bureau").is_dir() {
            dir = home.join("Bureau");
        }
        crate::paths::to_windows(&dir)
            .trim_end_matches('\\')
            .to_string()
    }

    /// Dossier temporaire Windows.
    pub fn temp() -> &'static str {
        "C:\\AppData\\Local\\Temp"
    }
}

/// Langue de l'utilisateur (code Windows), pour choisir les messages.
pub fn user_language() -> u16 {
    let lang = std::env::var("LANGUAGE")
        .ok()
        .filter(|l| !l.is_empty())
        .or_else(|| std::env::var("LC_ALL").ok().filter(|l| !l.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    match lang.get(..2).unwrap_or("") {
        "en" => 0x0409,
        "es" => 0x0C0A,
        "de" => 0x0407,
        "it" => 0x0410,
        _ => 0x040C,
    }
}

/// Programme à lancer au début de la désinstallation (Inno `[UninstallRun]`).
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct RunEntry {
    /// Programme (chemin Windows ou nom).
    pub file: String,
    pub params: String,
    pub workdir: String,
    pub wait: bool,
    /// Ouvert comme par ShellExecute (`shellexec`).
    pub shell: bool,
}

/// Ce que l'installation a créé, pour la désinstallation.
#[derive(Default, Debug)]
pub struct Manifest {
    /// Nom de la clé `Uninstall\…` (identifiant de l'application).
    pub id: String,
    pub kind: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// Dossier d'installation (chemin Windows).
    pub location: String,
    /// Désinstalleur écrit par l'installateur (chemin Linux).
    pub uninstaller: Option<PathBuf>,
    /// Clé complète d'inscription dans « Applications installées ».
    pub uninstall_key: String,
    pub files: Vec<PathBuf>,
    pub dirs: Vec<PathBuf>,
    pub values: Vec<(String, String)>,
    /// Clés à retirer si elles sont vides à la désinstallation.
    pub keys: Vec<String>,
    /// Clés à retirer entièrement.
    pub trees: Vec<String>,
    /// Motifs à effacer à la désinstallation (chemin Windows, type).
    pub deletes: Vec<(String, u8)>,
    /// Programmes lancés au début de la désinstallation.
    pub runs: Vec<RunEntry>,
}

pub fn manifest_dir() -> PathBuf {
    crate::paths::data_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp/winlux"))
        .join("setup")
}

fn manifest_path(id: &str) -> PathBuf {
    let safe: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    manifest_dir().join(format!("{safe}.txt"))
}

impl Manifest {
    pub fn save(&self) -> std::io::Result<()> {
        let mut text = String::from("WINLUX-SETUP-1\n");
        for (k, v) in [
            ("id", &self.id),
            ("kind", &self.kind),
            ("name", &self.name),
            ("version", &self.version),
            ("publisher", &self.publisher),
            ("location", &self.location),
            ("uninstallkey", &self.uninstall_key),
        ] {
            text.push_str(&format!("{k}\t{}\n", clean(v)));
        }
        if let Some(u) = &self.uninstaller {
            text.push_str(&format!("uninstaller\t{}\n", clean(&u.to_string_lossy())));
        }
        for f in &self.files {
            text.push_str(&format!("file\t{}\n", clean(&f.to_string_lossy())));
        }
        for d in &self.dirs {
            text.push_str(&format!("dir\t{}\n", clean(&d.to_string_lossy())));
        }
        for (k, n) in &self.values {
            text.push_str(&format!("value\t{}\t{}\n", clean(k), clean(n)));
        }
        for k in &self.keys {
            text.push_str(&format!("key\t{}\n", clean(k)));
        }
        for k in &self.trees {
            text.push_str(&format!("tree\t{}\n", clean(k)));
        }
        for (p, t) in &self.deletes {
            text.push_str(&format!("delete\t{t}\t{}\n", clean(p)));
        }
        for r in &self.runs {
            text.push_str(&format!(
                "run\t{}\t{}\t{}\t{}\t{}\n",
                u8::from(r.wait),
                u8::from(r.shell),
                clean(&r.workdir),
                clean(&r.file),
                clean(&r.params)
            ));
        }
        let path = manifest_path(&self.id);
        std::fs::create_dir_all(manifest_dir())?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }

    pub fn load(path: &Path) -> Option<Manifest> {
        let text = std::fs::read_to_string(path).ok()?;
        if !text.starts_with("WINLUX-SETUP-1") {
            return None;
        }
        let mut m = Manifest::default();
        for line in text.lines().skip(1) {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts.as_slice() {
                ["id", v] => m.id = v.to_string(),
                ["kind", v] => m.kind = v.to_string(),
                ["name", v] => m.name = v.to_string(),
                ["version", v] => m.version = v.to_string(),
                ["publisher", v] => m.publisher = v.to_string(),
                ["location", v] => m.location = v.to_string(),
                ["uninstallkey", v] => m.uninstall_key = v.to_string(),
                ["uninstaller", v] => m.uninstaller = Some(PathBuf::from(v)),
                ["file", v] => m.files.push(PathBuf::from(v)),
                ["dir", v] => m.dirs.push(PathBuf::from(v)),
                ["value", k, n] => m.values.push((k.to_string(), n.to_string())),
                ["key", k] => m.keys.push(k.to_string()),
                ["tree", k] => m.trees.push(k.to_string()),
                ["delete", t, p] => m.deletes.push((p.to_string(), t.parse().unwrap_or(0))),
                ["run", wait, shell, workdir, file, params] => m.runs.push(RunEntry {
                    wait: *wait == "1",
                    shell: *shell == "1",
                    workdir: workdir.to_string(),
                    file: file.to_string(),
                    params: params.to_string(),
                }),
                _ => {}
            }
        }
        Some(m)
    }

    pub fn all() -> Vec<Manifest> {
        let Ok(dir) = std::fs::read_dir(manifest_dir()) else {
            return Vec::new();
        };
        let mut v: Vec<Manifest> = dir
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
            .filter_map(|e| Manifest::load(&e.path()))
            .collect();
        v.sort_by_key(|a| a.name.to_lowercase());
        v
    }

    pub fn find(id: &str) -> Option<Manifest> {
        Manifest::load(&manifest_path(id)).or_else(|| {
            Manifest::all()
                .into_iter()
                .find(|m| m.id.eq_ignore_ascii_case(id) || m.name.eq_ignore_ascii_case(id))
        })
    }

    /// Manifeste dont `exe` est le désinstalleur.
    pub fn of_uninstaller(exe: &Path) -> Option<Manifest> {
        let target = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
        Manifest::all().into_iter().find(|m| {
            m.uninstaller
                .as_ref()
                .is_some_and(|u| std::fs::canonicalize(u).unwrap_or_else(|_| u.clone()) == target)
        })
    }
}

/// Opérations d'installation qui alimentent le manifeste.
pub struct Installer {
    pub manifest: Manifest,
    pub edits: Vec<RegEdit>,
    files_seen: HashSet<PathBuf>,
    /// Fichiers qui n'existaient pas avant cette installation : effacés si
    /// elle échoue (#1723).
    created: Vec<PathBuf>,
    pub log: Logger,
    /// Choix de l'utilisateur pour le raccourci du Bureau (#2295) :
    /// `Some(false)` aucun, `Some(true)` un, `None` ce que fait l'installateur.
    pub desktop: Option<bool>,
    /// Un raccourci a été posé sur le Bureau.
    desktop_done: bool,
    /// Premier raccourci du menu Démarrer vers un programme qui n'est pas
    /// un désinstalleur : (nom, cible, arguments, dossier, description).
    menu_app: Option<(String, String, String, String, String)>,
}

/// Clé de registre sous sa racine (`hklm\Software\…`). La casse des
/// sous-clés est gardée telle que le programme l'écrit : le registre la
/// conserve et la compare sans en tenir compte (#830).
pub fn reg_key(root: &str, sub: &str) -> String {
    let sub = sub.trim_matches('\\');
    if sub.is_empty() {
        root.to_string()
    } else {
        format!("{root}\\{sub}")
    }
}

impl Installer {
    pub fn new(kind: Kind, log: Logger) -> Installer {
        Installer {
            manifest: Manifest {
                kind: kind.name().into(),
                ..Default::default()
            },
            edits: Vec::new(),
            files_seen: HashSet::new(),
            created: Vec::new(),
            log,
            desktop: None,
            desktop_done: false,
            menu_app: None,
        }
    }

    /// Raccourci du Bureau demandé par l'utilisateur et que l'installateur
    /// n'a pas posé : copie de son raccourci du menu Démarrer (#2295).
    pub fn ensure_desktop(&mut self) {
        if self.desktop != Some(true) || self.desktop_done {
            return;
        }
        let Some((name, target, args, workdir, desc)) = self.menu_app.clone() else {
            return;
        };
        let link = format!("{}\\{name}", Folders::desktop());
        match self.shortcut(&link, &target, &args, &workdir, &desc) {
            Ok(()) => self
                .log
                .log(&format!("raccourci du Bureau ajouté : {name}")),
            Err(e) => self.log.log(&format!("raccourci du Bureau : {e}")),
        }
    }

    /// Crée un dossier (chemin Windows) et retient ceux qui n'existaient pas.
    pub fn mkdirs_win(&mut self, win: &str) -> std::io::Result<PathBuf> {
        let path = crate::paths::to_linux(win);
        self.mkdirs(&path)?;
        Ok(path)
    }

    pub fn mkdirs(&mut self, path: &Path) -> std::io::Result<()> {
        let mut missing = Vec::new();
        let mut p = path.to_path_buf();
        while !p.exists() {
            missing.push(p.clone());
            if !p.pop() {
                break;
            }
        }
        std::fs::create_dir_all(path)?;
        for d in missing.into_iter().rev() {
            if !self.manifest.dirs.contains(&d) {
                self.manifest.dirs.push(d);
            }
        }
        Ok(())
    }

    /// Ouvre un fichier en écriture (chemin Windows), dossiers compris.
    pub fn create_file(&mut self, win: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
        let path = self.prepare_file(win)?;
        let f = std::fs::File::create(&path)?;
        Ok((path, f))
    }

    /// Contrôles et suivi d'un fichier à poser, sans l'ouvrir : dossier
    /// refusé, droits d'une version en lecture seule, programme ouvert
    /// (attente ou abandon), fichier créé noté pour rollback et manifeste.
    /// Pour qui le remplace d'un coup par un rename (NSIS, #1635).
    pub fn prepare_file(&mut self, win: &str) -> std::io::Result<PathBuf> {
        let path = crate::paths::to_linux(win);
        // Un dossier (C:\ lui-même, nom vide) n'est jamais ouvert comme un
        // fichier, et ses droits ne sont pas touchés (#1722, #1723).
        let existing = std::fs::symlink_metadata(&path).ok();
        if existing.as_ref().is_some_and(|m| m.is_dir()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::IsADirectory,
                format!("{} est un dossier", path.display()),
            ));
        }
        if let Some(parent) = path.parent() {
            self.mkdirs(parent)?;
        }
        // Un fichier en lecture seule d'une version précédente : écriture
        // rendue au seul propriétaire. `set_readonly` à faux ouvrirait
        // l'écriture au groupe et à tous (0o222, #1722).
        if let Some(meta) = existing.filter(|m| m.is_file()) {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode();
            if mode & 0o200 == 0 {
                let _ =
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode | 0o200));
            }
        } else {
            self.created.push(path.clone());
        }
        wait_image_free(&path, &mut |name| {
            crate::dlls::gui::backend_is_interactive() && ask_close(name)
        })?;
        self.note_file(&path);
        Ok(path)
    }

    /// Installation en échec : efface les fichiers qu'elle a créés et les
    /// dossiers qu'elle a créés devenus vides, du plus profond au plus haut
    /// (#1723). Les fichiers qui existaient avant restent.
    pub fn rollback(&mut self) {
        for f in self.created.drain(..).rev() {
            let _ = std::fs::remove_file(&f);
        }
        for d in self.manifest.dirs.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    }

    /// Fichiers laissés pendant l'installation dans des dossiers qu'elle a
    /// créés, sans passer par le journal : écrits par un outil que
    /// l'installateur a lancé (vlc-cache-gen.exe et son plugins.dat, #159).
    /// Ils appartiennent à l'application et partent avec elle ; un dossier
    /// qui existait déjà n'est jamais parcouru.
    pub fn adopt_untracked_files(&mut self) {
        let mut stack: Vec<PathBuf> = self.manifest.dirs.clone();
        let mut seen = std::collections::HashSet::new();
        while let Some(dir) = stack.pop() {
            if !seen.insert(dir.clone()) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let Ok(t) = e.file_type() else { continue };
                let path = e.path();
                if t.is_dir() {
                    if !self.manifest.dirs.contains(&path) {
                        self.manifest.dirs.push(path.clone());
                    }
                    stack.push(path);
                } else if self.manifest.uninstaller.as_ref() != Some(&path) {
                    self.note_file(&path);
                }
            }
        }
    }

    pub fn note_file(&mut self, path: &Path) {
        if self.files_seen.insert(path.to_path_buf()) {
            self.manifest.files.push(path.to_path_buf());
        }
    }

    pub fn write_file(&mut self, win: &str, data: &[u8]) -> std::io::Result<PathBuf> {
        use std::io::Write;
        let (path, mut f) = self.create_file(win)?;
        f.write_all(data)?;
        Ok(path)
    }

    /// Raccourci Windows (.lnk, ou .url pour une adresse web).
    pub fn shortcut(
        &mut self,
        link: &str,
        target: &str,
        args: &str,
        workdir: &str,
        desc: &str,
    ) -> std::io::Result<()> {
        let lower = target.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let link = link
                .strip_suffix(".lnk")
                .map(|l| format!("{l}.url"))
                .unwrap_or_else(|| link.to_string());
            let body = format!("[InternetShortcut]\r\nURL={target}\r\n");
            self.write_file(&link, body.as_bytes())?;
            return Ok(());
        }
        if is_desktop_link(link) {
            if self.desktop == Some(false) {
                // Case décochée dans l'assistant (#2295).
                self.log
                    .log(&format!("raccourci du Bureau non créé (refusé) : {link}"));
                return Ok(());
            }
            self.desktop_done = true;
        } else if self.menu_app.is_none() && is_menu_app_link(link, target) {
            let name = link.rsplit('\\').next().unwrap_or(link).to_string();
            self.menu_app = Some((
                name,
                target.into(),
                args.into(),
                workdir.into(),
                desc.into(),
            ));
        }
        let bytes = crate::msi::shortcut_bytes(target, args, workdir, desc);
        hide_desktop_link(link);
        self.write_file(link, &bytes)?;
        Ok(())
    }

    /// Écrit une valeur de registre (type Windows, octets bruts).
    pub fn reg_set(&mut self, key: &str, name: &str, kind: u32, bytes: Vec<u8>, track: bool) {
        self.reg_note_key(key);
        if track {
            let v = (key.to_lowercase(), name.to_lowercase());
            if !self.manifest.values.contains(&v) {
                self.manifest.values.push(v);
            }
        }
        self.edits.push(RegEdit::Set {
            key: key.into(),
            name: name.into(),
            kind,
            bytes,
        });
    }

    pub fn reg_str(&mut self, key: &str, name: &str, value: &str) {
        self.reg_set(key, name, 1, utf16z(value), false);
    }

    pub fn reg_dword(&mut self, key: &str, name: &str, value: u32) {
        self.reg_set(key, name, 4, value.to_le_bytes().to_vec(), false);
    }

    /// Retient les clés créées par l'installation (la clé et ses parents
    /// qui n'existaient pas) : retirées à la désinstallation si vides.
    pub fn reg_note_key(&mut self, key: &str) {
        let lower = key.to_lowercase();
        let parts: Vec<&str> = lower.split('\\').collect();
        for n in 2..=parts.len() {
            let k = parts[..n].join("\\");
            if !self.manifest.keys.contains(&k) && !crate::dlls::advapi32::registry_key_exists(&k) {
                self.manifest.keys.push(k);
            }
        }
        self.edits.push(RegEdit::Key(key.into()));
    }

    pub fn reg_delete_value(&mut self, key: &str, name: &str) {
        self.edits.push(RegEdit::DeleteValue {
            key: key.into(),
            name: name.into(),
        });
    }

    pub fn reg_delete_tree(&mut self, key: &str) {
        self.edits.push(RegEdit::DeleteTree(key.into()));
    }

    /// Applique les écritures en attente (le registre est relu par les
    /// lectures suivantes du script).
    pub fn flush_registry(&mut self) -> bool {
        if self.edits.is_empty() {
            return true;
        }
        let ok = apply_registry_edits(&self.edits);
        self.edits.clear();
        ok
    }

    /// Inscrit l'application dans « Applications installées » si le script
    /// ne l'a pas fait, puis enregistre le manifeste.
    pub fn finish(mut self) -> Result<Manifest, String> {
        if !self.flush_registry() {
            return Err("écriture du registre impossible".into());
        }
        if self.manifest.id.is_empty() {
            self.manifest.id = self.manifest.name.clone();
        }
        if self.manifest.uninstall_key.is_empty() {
            let key = format!(
                "hklm\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}",
                self.manifest.id
            );
            self.manifest.uninstall_key = key.clone();
            let m = &self.manifest;
            let (name, version, publisher, location) = (
                m.name.clone(),
                m.version.clone(),
                m.publisher.clone(),
                m.location.clone(),
            );
            self.reg_str(&key, "DisplayName", &name);
            if !version.is_empty() {
                self.reg_str(&key, "DisplayVersion", &version);
            }
            if !publisher.is_empty() {
                self.reg_str(&key, "Publisher", &publisher);
            }
            if !location.is_empty() {
                self.reg_str(&key, "InstallLocation", &location);
            }
            let id = self.manifest.id.clone();
            self.reg_str(
                &key,
                "UninstallString",
                &format!("winlux --setup --uninstall \"{id}\""),
            );
            self.reg_dword(&key, "NoModify", 1);
            self.reg_dword(&key, "NoRepair", 1);
            if !self.flush_registry() {
                return Err("écriture du registre impossible".into());
            }
        }
        // Date et taille affichées par « Applications installées ».
        let key = self.manifest.uninstall_key.clone();
        let has =
            |name: &str| crate::dlls::advapi32::read_registry_value_internal(&key, name).is_some();
        let size_known = crate::dlls::advapi32::read_registry_value_internal(&key, "EstimatedSize")
            .is_some_and(|b| b.iter().any(|&x| x != 0));
        let (date, size) = (has("InstallDate"), size_known);
        if !date {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let (y, m, d) = crate::msi::civil((secs / 86_400) as i64);
            self.reg_str(&key, "InstallDate", &format!("{y:04}{m:02}{d:02}"));
        }
        if !size {
            let bytes: u64 = self
                .manifest
                .files
                .iter()
                .filter_map(|f| std::fs::metadata(f).ok())
                .map(|m| m.len())
                .sum();
            self.reg_dword(
                &key,
                "EstimatedSize",
                (bytes / 1024).min(u32::MAX as u64) as u32,
            );
        }
        if (!date || !size) && !self.flush_registry() {
            return Err("écriture du registre impossible".into());
        }
        self.manifest
            .save()
            .map_err(|e| format!("journal d'installation : {e}"))?;
        Ok(self.manifest)
    }
}

/// Efface les fichiers correspondant à un motif Windows (`*` et `?` dans le
/// dernier composant). `kind` : 0 fichiers, 1 fichiers et sous-dossiers,
/// 2 dossier s'il est vide.
pub fn delete_pattern(pattern: &str, kind: u8) {
    let path = crate::paths::to_linux(pattern);
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let name = name.to_string_lossy().to_string();
    if kind == 2 {
        let _ = std::fs::remove_dir(&path);
        return;
    }
    let matches: Vec<PathBuf> = if name.contains('*') || name.contains('?') {
        std::fs::read_dir(parent)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| wildcard(&name, &e.file_name().to_string_lossy()))
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default()
    } else {
        vec![path.clone()]
    };
    for m in matches {
        if m.is_dir() {
            if kind == 1 {
                let _ = std::fs::remove_dir_all(&m);
            }
        } else {
            let _ = std::fs::remove_file(&m);
        }
    }
}

/// Correspondance de motif Windows (insensible à la casse).
pub fn wildcard(pattern: &str, name: &str) -> bool {
    fn rec(p: &[char], n: &[char]) -> bool {
        match (p.first(), n.first()) {
            (None, None) => true,
            (Some('*'), _) => rec(&p[1..], n) || (!n.is_empty() && rec(p, &n[1..])),
            (Some('?'), Some(_)) => rec(&p[1..], &n[1..]),
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b) && rec(&p[1..], &n[1..]),
            _ => false,
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    // « *.* » désigne tout fichier, avec ou sans extension.
    if pattern == "*.*" {
        return true;
    }
    rec(&p, &n)
}

/// Retire tout ce qu'une installation a créé.
pub fn remove(m: &Manifest, log: &mut Logger) {
    // [UninstallRun] : avant de retirer les fichiers, comme Windows (l'outil
    // lancé est souvent celui de l'application : désinscription, arrêt…).
    for r in &m.runs {
        let outcome = run::program(&r.file, &r.params, &r.workdir, r.wait, r.shell);
        let what = format!("{} {}", r.file, r.params);
        log.log(&run::describe(what.trim(), &outcome));
    }
    for (pattern, kind) in &m.deletes {
        delete_pattern(pattern, *kind);
    }
    for f in &m.files {
        let _ = std::fs::remove_file(f);
    }
    if let Some(u) = &m.uninstaller {
        let _ = std::fs::remove_file(u);
    }
    let mut dirs = m.dirs.clone();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = std::fs::remove_dir(d); // seulement si vide
    }
    let mut edits: Vec<RegEdit> = m
        .values
        .iter()
        .map(|(k, n)| RegEdit::DeleteValue {
            key: k.clone(),
            name: n.clone(),
        })
        .collect();
    for t in &m.trees {
        edits.push(RegEdit::DeleteTree(t.clone()));
    }
    if !m.uninstall_key.is_empty() {
        edits.push(RegEdit::DeleteTree(m.uninstall_key.clone()));
    }
    apply_registry_edits(&edits);
    let mut keys = m.keys.clone();
    keys.sort_by_key(|k| std::cmp::Reverse(k.matches('\\').count()));
    keys.dedup();
    for k in keys {
        if registry_key_is_empty(&k) {
            apply_registry_edits(&[RegEdit::DeleteTree(k)]);
        }
    }
    let _ = std::fs::remove_file(manifest_path(&m.id));
    log.log(&format!("{} est désinstallé.", m.name));
    // Quel que soit le chemin (--remove, --uninstall, désinstalleur) : le
    // lanceur « Nom » du Bureau part avec le raccourci.
    refresh_launchers();
}

/// Fichier de l'installateur projeté en lecture seule (#1126) : un
/// installateur NSIS de 723 Mo (SuperTuxKart 1.5) lu par `fs::read` restait
/// entier en mémoire anonyme pendant toute l'installation, et le noyau tuait
/// le processus sur une machine de 3 Go. Projeté (comme `detect_file`, #997),
/// il n'occupe que les pages lues, que le noyau reprend sous pression
/// puisqu'elles sont sur le disque.
fn open_installer(path: &Path) -> Result<crate::loader::ImageFile, String> {
    crate::loader::ImageFile::open(path).map_err(|e| format!("{} : {e}", path.display()))
}

/// Informations sur un installateur.
pub fn info(path: &Path) -> Result<Info, String> {
    if msix::is_package(path) {
        return msix::info(path);
    }
    let data = open_installer(path)?;
    match detect(&data) {
        Some(Kind::Inno) => inno::info(&data),
        Some(Kind::Nsis) => nsis::info(&data, path),
        Some(Kind::SevenZip) => sevenz::info(&data, path),
        Some(Kind::Squirrel) => squirrel::info(&data),
        Some(Kind::Msix) | None => {
            Err("ce programme n'est pas un installateur NSIS ou Inno Setup".into())
        }
    }
}

/// Installe. Renvoie le manifeste enregistré.
pub fn install(path: &Path, opts: &Options, log: Logger) -> Result<Manifest, String> {
    let mut inst;
    let done = if msix::is_package(path) {
        inst = Installer::new(Kind::Msix, log);
        msix::install(path, opts, &mut inst)
    } else {
        let data = open_installer(path)?;
        let kind =
            detect(&data).ok_or("ce programme n'est pas un installateur NSIS ou Inno Setup")?;
        inst = Installer::new(kind, log);
        inst.desktop = if opts.no_desktop {
            Some(false)
        } else if opts.desktop {
            Some(true)
        } else {
            None
        };
        match kind {
            Kind::Inno => inno::install(&data, path, opts, &mut inst),
            Kind::Nsis => nsis::install(&data, path, opts, &mut inst),
            Kind::SevenZip => sevenz::install(&data, path, opts, &mut inst),
            Kind::Squirrel => squirrel::install(&data, opts, &mut inst),
            Kind::Msix => unreachable!("un .exe n'est jamais un paquet MSIX"),
        }
    };
    if let Err(e) = done {
        // Rien ne reste d'une installation en échec (#1723).
        inst.rollback();
        return Err(e);
    }
    inst.ensure_desktop();
    // Réinstallation : les fichiers de l'ancienne version absents de la
    // nouvelle sont retirés, le reste est conservé. Seulement au même
    // endroit : une installation ailleurs (Notepad++ x86 à côté du x64)
    // n'efface pas l'autre (#2882).
    if let Some(old) = Manifest::find(&inst.manifest.id)
        .filter(|old| same_location(&old.location, &inst.manifest.location))
    {
        let keep: HashSet<&PathBuf> = inst.manifest.files.iter().collect();
        for f in old.files.iter().filter(|f| !keep.contains(f)) {
            let _ = std::fs::remove_file(f);
        }
        for d in old.dirs {
            if !inst.manifest.dirs.contains(&d) {
                inst.manifest.dirs.push(d);
            }
        }
    }
    let name = inst.manifest.name.clone();
    let m = inst.finish()?;
    eprintln!("setup : {name} est installé.");
    Ok(m)
}

/// Même dossier d'installation (chemins Windows, sans tenir compte de la
/// casse ni de la barre finale). Un dossier inconnu compte comme le même :
/// la réinstallation garde alors son nettoyage habituel.
fn same_location(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_end_matches('\\').to_ascii_lowercase();
    a.trim().is_empty() || b.trim().is_empty() || norm(a) == norm(b)
}

/// Met à jour les lanceurs du menu et du Bureau (winlux-applications) après
/// une désinstallation : un raccourci retiré ne laisse pas d'icône morte.
fn refresh_launchers() {
    let tool = std::path::Path::new("/usr/bin/winlux-applications");
    if tool.is_file() {
        let _ = std::process::Command::new(tool)
            .arg("refresh")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Raccourci posé sur le Bureau : son nom est inscrit dans `.hidden` AVANT
/// que le fichier n'apparaisse. xfdesktop étiquette un fichier par son nom
/// (« Claude.lnk ») et ne relit pas `.hidden` pour une icône déjà affichée ;
/// winlux-applications pose ensuite le lanceur « Claude » à sa place.
/// Raccourci posé sur un Bureau (celui du compte ou le Bureau public).
fn is_desktop_link(link: &str) -> bool {
    let Some((dir, _)) = link.rsplit_once('\\') else {
        return false;
    };
    dir.eq_ignore_ascii_case(&Folders::desktop()) || dir.to_ascii_lowercase().ends_with("\\desktop")
}

/// Raccourci du menu Démarrer vers le programme lui-même, pas vers son
/// désinstalleur, sa documentation ou un site.
fn is_menu_app_link(link: &str, target: &str) -> bool {
    let link_l = link.to_ascii_lowercase();
    let target_l = target.to_ascii_lowercase();
    let file = target_l.rsplit('\\').next().unwrap_or(&target_l);
    link_l.contains("\\start menu\\")
        && link_l.ends_with(".lnk")
        && file.ends_with(".exe")
        && !file.starts_with("unins")
        && !file.starts_with("uninst")
        && !link_l.contains("uninstall")
        && !link_l.contains("désinstaller")
}

pub(crate) fn hide_desktop_link(link: &str) {
    let desktop = Folders::desktop();
    let Some((dir, name)) = link.rsplit_once('\\') else {
        return;
    };
    if !dir.eq_ignore_ascii_case(&desktop) || !name.to_ascii_lowercase().ends_with(".lnk") {
        return;
    }
    let path = crate::paths::to_linux(&format!("{desktop}\\.hidden"));
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    if current.lines().any(|l| l == name) {
        return;
    }
    let mut text = current;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(name);
    text.push('\n');
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, text);
}

/// Lit un argument chemin (Linux existant ou Windows).
pub(crate) fn host_path(arg: &str) -> PathBuf {
    let p = Path::new(arg);
    if p.exists() {
        return p.to_path_buf();
    }
    crate::paths::to_linux(arg)
}

pub fn uninstall(target: &str, log: &mut Logger) -> i32 {
    let p = host_path(target);
    let m = if p.is_file() {
        Manifest::of_uninstaller(&p)
    } else {
        Manifest::find(target)
    };
    match m {
        Some(m) => {
            remove(&m, log);
            0
        }
        None => {
            log.log(&format!("application inconnue : {target}"));
            1
        }
    }
}

pub fn cli(args: &[String]) -> i32 {
    let mut log = Logger { quiet: false };
    let mut opts = Options::default();
    let mut file = None;
    let mut allow_download = false;
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|k| args.get(k + 1))
        .cloned();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let lower = a.to_ascii_lowercase();
        match lower.as_str() {
            "--list" => {
                for m in Manifest::all() {
                    println!("{}\t{}\t{}\t{}", m.id, m.name, m.version, m.kind);
                }
                return 0;
            }
            "--info" => {
                let Some(p) = args.get(i + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                let host = host_path(p);
                // Anti-triche noyau : pas d'assistant, le lancement refusera
                // avec son message (#1720).
                if let Some(a) = crate::anticheat::in_package(&host) {
                    eprintln!("setup : {} ({})", crate::anticheat::MARKER, a.protection);
                    return 1;
                }
                if host
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("msi"))
                {
                    // Paquet Windows Installer : le dossier se choisit par
                    // ses propriétés, pas par /D= (colonne vide).
                    return match crate::msi::install::package_summary(&host) {
                        Ok((name, version, publisher)) => {
                            println!("msi\t{name}\t{version}\t{publisher}\t");
                            0
                        }
                        Err(code) => {
                            eprintln!("setup : paquet MSI illisible ({code})");
                            1
                        }
                    };
                }
                // Bundle WiX Burn (vc_redist, Python…) : déroulé par le
                // runtime quand on le lance, dossier choisi par le bundle.
                if let Some((name, version, publisher)) = burn::info(&host) {
                    // Sixième colonne : « installed » pour un bundle déjà
                    // installé, que l'assistant propose de modifier (#1118).
                    let state = if burn::installed(&host) {
                        "installed"
                    } else {
                        ""
                    };
                    println!("burn\t{name}\t{version}\t{publisher}\t\t{state}");
                    return 0;
                }
                return match info(&host) {
                    Ok(inf) => {
                        println!(
                            "{}\t{}\t{}\t{}\t{}",
                            inf.kind.name(),
                            inf.name,
                            inf.version,
                            inf.publisher,
                            inf.default_dir
                        );
                        0
                    }
                    Err(e) => {
                        eprintln!("setup : {e}");
                        1
                    }
                };
            }
            "--license" => {
                let Some(p) = args.get(i + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                return match license::of_package(&host_path(p)) {
                    Some(text) => {
                        println!("{text}");
                        0
                    }
                    None => 1,
                };
            }
            "--programs" => {
                let text = programs::format_list(&programs::list());
                match &out {
                    Some(o) => programs::write_out(o, &text),
                    None => print!("{text}"),
                }
                return 0;
            }
            "--remove" => {
                let Some(k) = args.get(i + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                let (rc, msg) = programs::uninstall_key(k);
                if rc == 0 {
                    // msiexec et désinstalleurs externes ne passent pas par
                    // la désinstallation intégrée : lanceurs remis à jour ici.
                    refresh_launchers();
                }
                match &out {
                    Some(o) => {
                        let mut text = format!("code={rc}\nmessage={msg}\n");
                        text.push_str(&programs::format_list(&programs::list()));
                        programs::write_out(o, &text);
                    }
                    None => eprintln!("setup : {msg}"),
                }
                return rc;
            }
            "--uninstall" | "/uninstall" | "-u" => {
                let Some(t) = args.get(i + 1) else {
                    eprintln!("{USAGE}");
                    return 2;
                };
                return uninstall(t, &mut log);
            }
            "--help" | "-h" | "/?" => {
                println!("{USAGE}");
                return 0;
            }
            "/s" | "/silent" | "/verysilent" | "/sp-" | "/suppressmsgboxes" | "/norestart"
            | "--quiet" => {
                log.quiet = lower == "--quiet";
                if matches!(
                    lower.as_str(),
                    "/s" | "/silent" | "/verysilent" | "/suppressmsgboxes"
                ) {
                    opts.silent = true;
                }
            }
            // Options sans interface de Squirrel (#1633).
            "--silent" | "-s" | "-silent" => opts.silent = true,
            "/nodesktop" | "--no-desktop" => opts.no_desktop = true,
            "--desktop" => opts.desktop = true,
            "--allow-unverified" => opts.allow_unverified = true,
            "--allow-download" => allow_download = true,
            _ => {
                if let Some(d) = a.strip_prefix("/D=").or_else(|| a.strip_prefix("/DIR=")) {
                    opts.dir = Some(d.trim_matches('"').to_string());
                } else if let Some(d) = a.strip_prefix("--dir=") {
                    opts.dir = Some(d.to_string());
                } else if (lower.starts_with('/') || lower.starts_with('-'))
                    && !Path::new(a).exists()
                {
                    // Option propre à l'installateur (`/…`, `-…`, `--…`) :
                    // ignorée, jamais prise pour le fichier (#1633).
                } else if file.is_none() {
                    file = Some(a.clone());
                }
            }
        }
        i += 1;
    }
    let Some(file) = file else {
        eprintln!("{USAGE}");
        return 2;
    };
    // Auto-extractible qui lance son propre installateur (paquet MSI porté,
    // ou téléchargeur, #733, #896) : suivi ici, comme au double-clic.
    let path = host_path(&file);
    if let Some(code) = crate::anticheat::check_launch(&path) {
        return code;
    }
    // Droits d'administrateur demandés par l'installateur (#2180).
    if let Err(code) = elevation::require(&path, &[]) {
        return code;
    }
    if detect_file(&path) == Some(Kind::SevenZip) {
        let rest: Vec<String> = args
            .iter()
            .filter(|a| a.starts_with('/') && !Path::new(a.as_str()).exists())
            .cloned()
            .collect();
        if let Some(rc) = sevenz::chain(&path, &rest, allow_download) {
            return rc;
        }
    }
    match install(&path, &opts, log) {
        Ok(_) => 0,
        // Paquet MSIX d'un éditeur non vérifié : le lanceur du double-clic
        // demande une confirmation puis relance avec --allow-unverified.
        Err(e) if e.starts_with(appx_signature::UNVERIFIED) => {
            eprintln!("setup : {e}");
            3
        }
        Err(e) => {
            eprintln!("setup : échec de l'installation : {e}");
            1
        }
    }
}

/// Lecteur d'octets à partir d'un flux (lecture des structures).
pub struct Stream<R: Read> {
    pub inner: R,
}

impl<R: Read> Stream<R> {
    pub fn bytes(&mut self, n: usize) -> Result<Vec<u8>, String> {
        let mut v = vec![0u8; n];
        self.inner
            .read_exact(&mut v)
            .map_err(|e| format!("données tronquées : {e}"))?;
        Ok(v)
    }

    pub fn u32(&mut self) -> Result<u32, String> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

/// Longueur explorée après l'image PE pour trouver les données d'un
/// installateur NSIS ou 7z (#3189). Ces données suivent l'amorce ; quelques
/// installateurs NSIS glissent des octets entre les deux, d'où une marge
/// (4 Mio) plutôt que la position exacte. Au-delà, chercher revenait à lire
/// tout le fichier au lancement de chaque programme ordinaire.
pub const AFTER_IMAGE: usize = 4 << 20;

/// Sections d'un PE : (adresse virtuelle, taille virtuelle, position dans
/// le fichier, taille dans le fichier).
fn pe_sections(data: &[u8]) -> Option<Vec<(usize, usize, usize, usize)>> {
    let pe = le_u32(data, 0x3C)? as usize;
    if data.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let n = u16::from_le_bytes(data.get(pe + 6..pe + 8)?.try_into().ok()?) as usize;
    let opt = u16::from_le_bytes(data.get(pe + 20..pe + 22)?.try_into().ok()?) as usize;
    let sec = pe + 24 + opt;
    (0..n.min(96))
        .map(|i| {
            let s = sec + i * 40;
            Some((
                le_u32(data, s + 12)? as usize,
                le_u32(data, s + 8)? as usize,
                le_u32(data, s + 20)? as usize,
                le_u32(data, s + 16)? as usize,
            ))
        })
        .collect()
}

/// Fin de l'image PE dans le fichier (fin de la dernière section) : là où
/// commencent les données qu'un installateur colle à son amorce.
pub fn pe_end(data: &[u8]) -> Option<usize> {
    Some(
        pe_sections(data)?
            .iter()
            .map(|&(_, _, raw, size)| raw.saturating_add(size))
            .max()
            .unwrap_or(0),
    )
}

/// Octets de la section qui porte le répertoire des ressources :
/// (début, fin) dans le fichier, bornés à sa longueur.
pub fn resource_section(data: &[u8]) -> Option<(usize, usize)> {
    let pe = le_u32(data, 0x3C)? as usize;
    let opt = pe + 24;
    let dirs = match u16::from_le_bytes(data.get(opt..opt + 2)?.try_into().ok()?) {
        0x10B => opt + 96,
        0x20B => opt + 112,
        _ => return None,
    };
    let rva = le_u32(data, dirs + 2 * 8)? as usize;
    if rva == 0 {
        return None;
    }
    let (_, _, raw, size) = pe_sections(data)?
        .into_iter()
        .find(|&(va, vsize, _, size)| rva >= va && rva < va + vsize.max(size))?;
    let end = raw.saturating_add(size).min(data.len());
    (raw < end).then_some((raw, end))
}

pub fn le_u32(d: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(off..off + 4)?.try_into().ok()?))
}

pub fn le_u64(d: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(off..off + 8)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une option inconnue de l'installateur n'est jamais prise pour le
    /// fichier à installer (#1633) : sans fichier, l'aide (code 2).
    #[test]
    fn option_inconnue_pas_un_fichier_1633() {
        assert_eq!(cli(&["--silent".to_string()]), 2);
        assert_eq!(
            cli(&["--une-option-inconnue".to_string(), "-x".to_string()]),
            2
        );
    }

    /// Un programme ouvert n'est jamais réécrit sur place : l'installation
    /// attend qu'il soit fermé, ou s'arrête sur Annuler (#2900).
    #[test]
    fn programme_ouvert_jamais_reecrit() {
        use std::os::fd::AsRawFd;
        let root = std::env::temp_dir().join(format!("winlux-setup-ouvert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("Editeur.exe");
        std::fs::write(&exe, b"MZ ancienne version").unwrap();
        // Le programme « tourne » : son image est tenue comme par le chargeur.
        let held = std::fs::File::open(&exe).unwrap();
        assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_SH) }, 0);

        let mut asked = Vec::new();
        let err = wait_image_free(&exe, &mut |n| {
            asked.push(n.to_string());
            false
        })
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::ResourceBusy);
        assert_eq!(
            asked,
            ["Editeur.exe"],
            "la personne est prévenue, par son nom"
        );
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ ancienne version");

        // Fermé pendant que la boîte est ouverte, puis Réessayer.
        let mut held = Some(held);
        wait_image_free(&exe, &mut |_| {
            held.take();
            true
        })
        .unwrap();
        // Un document n'est jamais concerné.
        let doc = root.join("notes.txt");
        std::fs::write(&doc, b"x").unwrap();
        let tenu = std::fs::File::open(&doc).unwrap();
        unsafe { libc::flock(tenu.as_raw_fd(), libc::LOCK_SH) };
        wait_image_free(&doc, &mut |_| panic!("aucune question pour un document")).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reinstallation_seulement_au_meme_endroit() {
        // #2882 : Notepad++ x86 dans Program Files (x86) ne nettoie pas le
        // Notepad++ x64 de Program Files, même identifiant.
        assert!(!same_location(
            "C:\\Program Files\\Notepad++",
            "C:\\Program Files (x86)\\Notepad++"
        ));
        assert!(same_location(
            "C:\\Program Files\\Notepad++\\",
            "c:\\program files\\notepad++"
        ));
        assert!(same_location("", "C:\\Program Files\\Notepad++"));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard("*.txt", "Lisez-moi.TXT"));
        assert!(wildcard("*.*", "fichier"));
        assert!(wildcard("unins???.*", "unins000.dat"));
        assert!(!wildcard("*.dll", "app.exe"));
    }

    /// #159 : plugins.dat, écrit par vlc-cache-gen.exe pendant
    /// l'installation, entre au journal ; un dossier qui existait avant
    /// l'installation n'est pas parcouru.
    #[test]
    fn fichiers_crees_par_un_outil_adoptes() {
        let root = std::env::temp_dir().join(format!("winlux-setup-adopte-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let avant = root.join("avant");
        std::fs::create_dir_all(&avant).unwrap();
        std::fs::write(avant.join("perso.txt"), b"x").unwrap();
        let win = |p: &Path| crate::paths::to_windows(p);
        let mut inst = Installer::new(Kind::Nsis, Logger { quiet: true });
        let app = avant.join("VLC");
        inst.write_file(&win(&app.join("vlc.exe")), b"MZ").unwrap();
        inst.mkdirs(&app.join("plugins")).unwrap();
        // Écrits par un outil lancé, hors du journal.
        std::fs::write(app.join("plugins").join("plugins.dat"), b"cache").unwrap();
        std::fs::create_dir_all(app.join("plugins").join("sous")).unwrap();
        std::fs::write(app.join("plugins").join("sous").join("a.bin"), b"1").unwrap();
        inst.adopt_untracked_files();
        let files = &inst.manifest.files;
        assert!(files.contains(&app.join("plugins").join("plugins.dat")));
        assert!(files.contains(&app.join("plugins").join("sous").join("a.bin")));
        assert!(
            !files.contains(&avant.join("perso.txt")),
            "dossier d'avant ignoré"
        );
        assert_eq!(files.iter().filter(|f| f.ends_with("vlc.exe")).count(), 1);
        assert!(inst
            .manifest
            .dirs
            .contains(&app.join("plugins").join("sous")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Un dossier n'est jamais ouvert comme fichier ni rendu inscriptible
    /// par tous ; un fichier en lecture seule ne regagne que l'écriture du
    /// propriétaire ; un échec efface ce que l'installation a créé
    /// (#1722, #1723).
    #[test]
    fn droits_preserves_et_echec_nettoye() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("winlux-setup-droits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("perso");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o700)).unwrap();
        let win = |p: &Path| crate::paths::to_windows(p);
        let mut inst = Installer::new(Kind::Inno, Logger { quiet: true });

        let err = inst.create_file(&win(&home)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::IsADirectory);
        let mode = std::fs::metadata(&home).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "droits du dossier touchés : {mode:o}");

        let old = home.join("ancien.txt");
        std::fs::write(&old, b"v1").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o444)).unwrap();
        inst.write_file(&win(&old), b"v2").unwrap();
        let mode = std::fs::metadata(&old).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o644,
            "seul le propriétaire regagne l'écriture : {mode:o}"
        );

        let new = home.join("Programs").join("App").join("app.exe");
        inst.write_file(&win(&new), b"MZ").unwrap();
        assert!(new.is_file());
        inst.rollback();
        assert!(!new.exists());
        assert!(!home.join("Programs").exists(), "dossiers créés retirés");
        assert!(old.is_file(), "un fichier qui existait avant reste");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Appelé avant le chargement d'un `.exe` : désinstalleur connu ou
/// installateur NSIS/Inno Setup. `None` : programme ordinaire.
/// En-tête de l'installateur lisible par le lecteur natif ? Le fichier
/// est projeté, pas lu (#997).
fn native_readable(exe: &Path, kind: Kind) -> Result<(), String> {
    let data = crate::loader::ImageFile::open(exe).map_err(|e| e.to_string())?;
    match kind {
        Kind::Nsis => nsis::readable(&data),
        Kind::Inno => inno::readable(&data),
        _ => Ok(()),
    }
}

pub fn launch(exe: &Path, args: &[String]) -> Option<i32> {
    if !exe.is_file() {
        return None;
    }
    if let Some(m) = Manifest::of_uninstaller(exe) {
        let mut log = Logger { quiet: false };
        remove(&m, &mut log);
        return Some(0);
    }
    // Droits d'administrateur demandés par l'installateur (#2180) : comme
    // sous Windows, la demande d'élévation vient au lancement, avant toute
    // page de l'installateur, contrat compris.
    // Fichier lu une seule fois : chaque lancement d'un .exe ordinaire
    // le parcourait trois fois en entier (#2878).
    let bundle = burn::is_bundle_file(exe);
    let detected = detect_file(exe);
    // Format que le lecteur natif ne sait pas lire (NSIS modifié de 0 A.D.,
    // #1133) : l'installateur est exécuté tel quel, comme sous Windows,
    // plutôt que d'échouer. Le lecteur natif reste le premier essayé.
    if let Some(kind @ (Kind::Nsis | Kind::Inno)) = detected {
        if let Err(e) = native_readable(exe, kind) {
            crate::log_info!(
                "installeur",
                "{} : lecteur {kind:?} de Winlux impuissant ({e}), installateur lancé tel quel",
                exe.display()
            );
            eprintln!("setup : format non lu par Winlux ({e}) : l'installateur est lancé tel quel");
            return None;
        }
    }
    if bundle || detected.is_some() {
        if let Err(code) = elevation::require(exe, &[]) {
            return Some(code);
        }
    }
    // Installateur lancé directement, avec affichage : l'assistant entier
    // s'ouvre et fait l'installation (#1127).
    if matches!(detected, Some(Kind::Nsis | Kind::Inno)) {
        if let Some(code) = license::full_wizard(exe, args) {
            return Some(code);
        }
    }
    // Bundle déjà installé, lancé sans action : page « Modifier » plutôt
    // que le contrat et une nouvelle installation (#1118).
    if bundle {
        if let Some(code) = burn::maintain(exe, args) {
            return Some(code);
        }
    }
    // Contrat de licence ni accepté (assistant) ni couvert par une option
    // silencieuse : sa page s'ouvre, refus = 1602 (#2123). Seulement pour
    // un installateur : un programme ordinaire n'est pas relu (#997).
    if (bundle || matches!(detected, Some(Kind::Nsis | Kind::Inno))) && !license::silent_flag(args)
    {
        if let Some(code) = license::require_acceptance(exe, args) {
            return Some(code);
        }
    }
    // Bundles WiX Burn (vc_redist…) : chaîne de paquets MSI installée ici.
    if let Some(code) = burn::launch(exe, args) {
        return Some(code);
    }
    let kind = if msix::is_package_name(exe) && msix::is_package(exe) {
        Kind::Msix
    } else {
        detected?
    };
    // Auto-extractible qui lance son propre installateur autour d'un paquet
    // MSI (Paint.NET) : le MSI est installé directement.
    let msi = (kind == Kind::SevenZip)
        .then(|| sevenz::chain(exe, args, false))
        .flatten();
    if let Some(code) = msi {
        return Some(code);
    }
    let mut cli_args: Vec<String> = args.to_vec();
    cli_args.push(exe.to_string_lossy().into_owned());
    Some(cli(&cli_args))
}
