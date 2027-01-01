//! Cas tordus de la correspondance Windows ↔ Linux.

use super::*;
use std::ffi::OsString;

/// Profil de test : dossier personnel, lecteur C:, dossiers XDG français et
/// registre des lecteurs isolés dans un dossier temporaire.
struct Env {
    _guard: std::sync::MutexGuard<'static, ()>,
    saved: Vec<(&'static str, Option<OsString>)>,
    root: PathBuf,
    home: PathBuf,
}

impl Env {
    fn new(tag: &str) -> Env {
        let guard = crate::mounts::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("winlux-paths-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        for d in [
            "Mes documents",
            "Bureau",
            "Téléchargements",
            "Public",
            ".config",
        ] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(
            home.join(".config/user-dirs.dirs"),
            "# généré par xdg-user-dirs-update\n\
             XDG_DESKTOP_DIR=\"$HOME/Bureau\"\n\
             XDG_DOCUMENTS_DIR=\"$HOME/Mes documents\"\n\
             XDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\n\
             XDG_PUBLICSHARE_DIR=\"$HOME/Public\"\n\
             XDG_MUSIC_DIR=\"$HOME/\"\n",
        )
        .unwrap();
        let vars = [
            ("WINLUX_HOME", home.clone().into_os_string()),
            ("WINLUX_DRIVE_C", home.clone().into_os_string()),
            ("XDG_CONFIG_HOME", home.join(".config").into_os_string()),
            ("WINLUX_STATE_DIR", root.join("state").into_os_string()),
        ];
        let mut saved = Vec::new();
        for (k, v) in vars {
            saved.push((k, std::env::var_os(k)));
            std::env::set_var(k, v);
        }
        Env {
            _guard: guard,
            saved,
            root,
            home,
        }
    }

    fn profile(&self) -> String {
        profile_windows()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        for (k, v) in self.saved.drain(..) {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn noms_interdits_aller_retour() {
    for name in [
        "réunion 10:30.txt",
        "a*b?c\"d<e>f|g",
        "notes.",
        "fin ",
        "points...",
        "a\\b",
        "tab\tligne",
        "normal.txt",
        "日本語.txt",
        ".cache",
    ] {
        let w = win_name(name);
        assert!(
            !w.chars().any(|c| forbidden(c)),
            "{name:?} → {w:?} contient encore un caractère interdit"
        );
        assert!(
            !w.ends_with(['.', ' ']),
            "{w:?} finit par un point ou un espace"
        );
        assert_eq!(linux_name(&w), name);
    }
    assert_eq!(win_name("normal.txt"), "normal.txt");
    assert_eq!(win_name("."), ".");
    assert_eq!(win_name(".."), "..");
    // Un vrai caractère de la zone privée qui ne code rien reste tel quel.
    assert_eq!(linux_name("\u{F041}"), "\u{F041}");
}

#[test]
fn profil_et_dossiers_connus_suivent_xdg() {
    let env = Env::new("profil");
    let user = user_name();
    let docs = env.home.join("Mes documents");
    assert_eq!(
        to_linux(&format!("C:\\Users\\{user}\\Documents\\lettre.odt")),
        docs.join("lettre.odt")
    );
    // Casse, ancien nom « My Documents », séparateurs mélangés.
    assert_eq!(
        to_linux(&format!(
            "c:/USERS//{}\\my documents\\lettre.odt",
            user.to_uppercase()
        )),
        docs.join("lettre.odt")
    );
    assert_eq!(
        to_linux(&format!("C:\\Users\\{user}\\Desktop")),
        env.home.join("Bureau")
    );
    assert_eq!(
        to_linux(&format!("C:\\Users\\{user}\\Downloads\\x.zip")),
        env.home.join("Téléchargements/x.zip")
    );
    // Dossier XDG désactivé (= dossier personnel) : nom anglais par défaut.
    assert_eq!(
        to_linux(&format!("C:\\Users\\{user}\\Music")),
        env.home.join("Music")
    );
    assert_eq!(
        to_linux(&format!("C:\\Users\\{user}\\AppData\\Roaming\\App")),
        env.home.join("AppData/Roaming/App")
    );
    assert_eq!(to_linux(&format!("C:\\Users\\{user}")), env.home);
    // C:\Users lui-même : le dossier des dossiers personnels.
    assert_eq!(to_linux("C:\\Users"), env.home.parent().unwrap());
    assert_eq!(to_linux("C:\\Users\\Public\\x"), env.home.join("Public/x"));
    // Un autre compte n'est pas le dossier personnel.
    assert_eq!(
        to_linux("C:\\Users\\quelquun\\Documents"),
        env.home.join("Users/quelquun/Documents")
    );

    // Dans l'autre sens : forme profil pour les dossiers connus et AppData.
    let p = env.profile();
    assert_eq!(
        to_windows(&docs.join("lettre.odt")),
        format!("{p}\\Documents\\lettre.odt")
    );
    assert_eq!(
        to_windows(&env.home.join("Bureau")),
        format!("{p}\\Desktop")
    );
    assert_eq!(
        to_windows(&env.home.join("AppData/Local/Temp")),
        format!("{p}\\AppData\\Local\\Temp")
    );
    assert_eq!(to_windows(&env.home), "C:\\");
    assert_eq!(
        to_windows(&env.home.join("Program Files/App")),
        "C:\\Program Files\\App"
    );
    assert_eq!(to_windows(Path::new("/usr/share")), "Z:\\usr\\share");
    assert_eq!(to_windows(Path::new("/")), "Z:\\");
    // Un même contexte pour toute une série (polices du registre) rend
    // exactement ce que rend chaque appel isolé.
    let vers = VersWindows::new();
    for chemin in [
        docs.join("lettre.odt"),
        env.home.join("Bureau"),
        env.home.join("AppData/Local/Temp"),
        env.home.clone(),
        env.home.join("Program Files/App"),
        PathBuf::from("/usr/share"),
        PathBuf::from("/"),
        docs.join("lettre.odt"),
    ] {
        assert_eq!(
            vers.convert(&chemin),
            to_windows(&chemin),
            "{}",
            chemin.display()
        );
    }

    let vars = windows_env();
    let get = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    assert_eq!(get("USERPROFILE"), Some(p.clone()));
    assert_eq!(
        get("HOMEPATH"),
        Some(format!("\\Users\\{}", win_name(&user)))
    );
    assert_eq!(get("APPDATA"), Some(format!("{p}\\AppData\\Roaming")));
}

#[test]
fn aller_retour_avec_noms_interdits_et_casse() {
    let env = Env::new("noms");
    let docs = env.home.join("Mes documents");
    let bizarre = docs.join("Réunion 10:30?.txt");
    std::fs::write(&bizarre, b"ordre du jour").unwrap();
    std::fs::write(docs.join("notes."), b"x").unwrap();

    let w = to_windows(&bizarre);
    assert!(!w[2..].contains([':', '?']), "{w}");
    assert_eq!(to_linux(&w), bizarre);
    // Insensible à la casse, même avec des noms codés.
    assert_eq!(to_linux(&w.to_uppercase().replace("C:", "c:")), bizarre);

    let wn = to_windows(&docs.join("notes."));
    assert!(!wn.ends_with('.'));
    assert_eq!(to_linux(&wn), docs.join("notes."));
    // Sans le point final codé, Windows retire le point : c'est « notes ».
    assert_eq!(
        to_linux(&format!("{}\\Documents\\notes.", env.profile())),
        docs.join("notes")
    );
}

#[test]
fn casse_ambigue_prefere_le_nom_exact_puis_l_ordre_alphabetique() {
    let env = Env::new("casse");
    let d = env.home.join("Projets");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("README"), b"1").unwrap();
    std::fs::write(d.join("Readme"), b"2").unwrap();
    assert_eq!(to_linux("C:\\Projets\\Readme"), d.join("Readme"));
    assert_eq!(to_linux("C:\\Projets\\README"), d.join("README"));
    assert_eq!(to_linux("C:\\projets\\readme"), d.join("README"));
    // Création : le dossier prend la bonne casse, le nouveau nom reste tel quel.
    assert_eq!(to_linux("C:\\PROJETS\\Nouveau.TXT"), d.join("Nouveau.TXT"));
    // Dossier intermédiaire absent : le chemin est rendu tel quel.
    assert_eq!(to_linux("C:\\absent\\x"), env.home.join("absent/x"));
    // Préfixe existant dans une autre casse, suite absente : le préfixe
    // garde la casse du disque (~/windows, pas ~/Windows, #1663).
    std::fs::create_dir_all(env.home.join("windows/INF")).unwrap();
    assert_eq!(
        to_linux("C:\\Windows\\Installer\\wix.rmi"),
        env.home.join("windows/Installer/wix.rmi")
    );
}

#[test]
fn normalisation_win32() {
    let env = Env::new("norm");
    let h = &env.home;
    assert_eq!(to_linux("C:\\a\\.\\b\\..\\c"), h.join("a/c"));
    assert_eq!(to_linux("C:\\..\\..\\a"), h.join("a"));
    assert_eq!(
        to_linux("C:\\dossier.\\fichier.txt . "),
        h.join("dossier/fichier.txt")
    );
    assert_eq!(to_linux("C:/a//b///c"), h.join("a/b/c"));
    assert_eq!(
        to_linux("Z:\\etc\\hostname"),
        PathBuf::from("/etc/hostname")
    );
    // \\?\ : aucune normalisation, les chemins longs passent.
    assert_eq!(to_linux("\\\\?\\C:\\a.\\b"), h.join("a./b"));
    assert_eq!(to_linux("\\??\\C:\\x"), h.join("x"));
    // Périphériques.
    assert_eq!(to_linux("NUL"), PathBuf::from("/dev/null"));
    assert_eq!(to_linux("nul:"), PathBuf::from("/dev/null"));
    assert_eq!(to_linux("C:\\Temp\\NUL"), PathBuf::from("/dev/null"));
    assert_eq!(to_linux("\\\\.\\NUL"), PathBuf::from("/dev/null"));
    assert_eq!(to_linux("CONOUT$"), PathBuf::from("/dev/stdout"));
    assert_eq!(to_linux("\\\\.\\C:\\x"), h.join("x"));
    assert_eq!(to_linux(""), PathBuf::new());
    // Lecteur inconnu et partage inconnu : introuvables, jamais C:.
    assert!(to_linux("Q:\\x").starts_with(ABSENT));
    assert!(to_linux("\\\\serveur\\partage\\x").starts_with(ABSENT));
    // \\localhost\c$ = C:.
    assert_eq!(to_linux("\\\\localhost\\C$\\a\\b"), h.join("a/b"));
    assert_eq!(to_linux("\\\\?\\UNC\\127.0.0.1\\c$\\a"), h.join("a"));
}

#[test]
fn partage_reseau_monte() {
    let env = Env::new("unc");
    let mp = env.root.join("mnt-nas");
    std::fs::create_dir_all(mp.join("Photos")).unwrap();
    crate::mounts::add(crate::mounts::Mount {
        letter: 'Y',
        kind: "network".into(),
        mountpoint: mp.clone(),
        label: "NAS".into(),
        read_only: false,
        source: "smb://damien@nas:445/partage".into(),
        device: String::new(),
        backend: "rclone".into(),
        state: String::new(),
    })
    .unwrap();
    assert_eq!(to_linux("\\\\NAS\\Partage\\photos"), mp.join("Photos"));
    assert_eq!(to_linux("Y:\\Photos"), mp.join("Photos"));
    assert_eq!(to_windows(&mp.join("Photos")), "Y:\\Photos");
    assert!(to_linux("\\\\nas\\autre\\x").starts_with(ABSENT));
}

#[test]
fn liens_symboliques() {
    let env = Env::new("liens");
    let docs = env.home.join("Mes documents");
    let ailleurs = env.root.join("disque-data/projets");
    std::fs::create_dir_all(&ailleurs).unwrap();
    std::fs::write(ailleurs.join("plan.txt"), b"x").unwrap();
    std::os::unix::fs::symlink(&ailleurs, docs.join("Projets")).unwrap();
    std::os::unix::fs::symlink(env.root.join("absent"), docs.join("cassé")).unwrap();

    // Le chemin reste celui que l'appli a utilisé (le lien n'est pas suivi).
    let w = to_windows(&docs.join("Projets/plan.txt"));
    assert_eq!(
        w,
        format!("{}\\Documents\\Projets\\plan.txt", env.profile())
    );
    assert_eq!(to_linux(&w), docs.join("Projets/plan.txt"));
    // `..` est résolu sur le texte, comme sous Windows.
    assert_eq!(
        to_linux(&format!("{}\\Documents\\Projets\\..\\x", env.profile())),
        docs.join("x")
    );
    // Un lien cassé est trouvé (on peut le supprimer), même en changeant la casse.
    assert_eq!(
        to_linux(&format!("{}\\Documents\\CASSÉ", env.profile())),
        docs.join("cassé")
    );
    // Le dossier personnel atteint par un lien est reconnu.
    let alias = env.root.join("alias-home");
    std::os::unix::fs::symlink(&env.home, &alias).unwrap();
    std::env::set_var("WINLUX_HOME", &alias);
    std::env::set_var("WINLUX_DRIVE_C", &alias);
    assert_eq!(
        to_windows(&env.home.join("Program Files")),
        "C:\\Program Files"
    );
}

#[test]
fn chemins_longs() {
    let env = Env::new("long");
    let mut w = String::from("\\\\?\\C:\\long");
    let mut linux = env.home.join("long");
    for i in 0..12 {
        let part = format!("dossier-numero-{i:02}-avec-un-nom-assez-long");
        w.push('\\');
        w.push_str(&part);
        linux.push(&part);
    }
    assert!(w.len() > 260);
    let p = to_linux(&w);
    assert_eq!(p, linux);
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("f.txt"), b"ok").unwrap();
    // Sans le préfixe aussi : Winlux n'impose pas la limite MAX_PATH.
    let sans = format!("{}\\f.txt", &w[4..]);
    assert_eq!(std::fs::read(to_linux(&sans)).unwrap(), b"ok");
    assert_eq!(to_linux(&to_windows(&p.join("f.txt"))), p.join("f.txt"));
}

#[test]
fn chemin_complet_calcule_sur_le_texte() {
    let _env = Env::new("full");
    assert_eq!(full_windows("C:\\a\\..\\b\\.\\c"), "C:\\b\\c");
    assert_eq!(full_windows("c:/a//b/"), "c:\\a\\b\\".replacen('c', "C", 1));
    assert_eq!(full_windows("C:\\"), "C:\\");
    assert_eq!(full_windows("C:\\fichier.txt. "), "C:\\fichier.txt");
    assert_eq!(full_windows("\\\\?\\C:\\a\\..\\b"), "\\\\?\\C:\\a\\..\\b");
    assert_eq!(
        full_windows("\\\\serveur\\partage\\a\\..\\b"),
        "\\\\serveur\\partage\\b"
    );
    assert_eq!(full_windows("D:x\\y"), "D:\\x\\y");
    assert_eq!(full_windows("C:\\Temp\\nul"), "\\\\.\\nul");
    // #1098 : les tubes nommés gardent leur préfixe de périphérique.
    assert_eq!(full_windows("\\\\.\\pipe\\Nom_1"), "\\\\.\\pipe\\Nom_1");
    assert_eq!(full_windows("//./pipe/a/./b"), "\\\\.\\pipe\\a\\b");
    assert_eq!(
        crate::dlls::named_pipes::pipe_name(&full_windows("\\\\.\\pipe\\x")).as_deref(),
        Some("x")
    );
    let rel = full_windows("sous\\..\\f.txt");
    assert!(
        rel.ends_with("\\f.txt") && rel.as_bytes()[1] == b':',
        "{rel}"
    );
}

#[test]
fn user_dirs_parse() {
    let h = Path::new("/home/u");
    let t = "XDG_DOCUMENTS_DIR=\"$HOME/Documents\"\nXDG_DESKTOP_DIR = \"/srv/bureau\"\nXDG_X_DIR=\"$HOME\"\n";
    assert_eq!(
        parse_user_dirs(t, "XDG_DOCUMENTS_DIR", h),
        Some(h.join("Documents"))
    );
    assert_eq!(
        parse_user_dirs(t, "XDG_DESKTOP_DIR", h),
        Some(PathBuf::from("/srv/bureau"))
    );
    assert_eq!(parse_user_dirs(t, "XDG_X_DIR", h), None);
    assert_eq!(parse_user_dirs(t, "XDG_MUSIC_DIR", h), None);
}

#[test]
fn chemin_linux_absolu_meme_quand_le_dossier_courant_est_sur_c() {
    let env = Env::new("absolu");
    // C: contient le dossier courant : « \x » vise C:\x, mais « /tmp/x »
    // reste le chemin Linux (cas de la CI, où le dépôt est dans $HOME).
    let cwd = std::env::current_dir().unwrap();
    let c = cwd.parent().unwrap_or(&cwd).to_path_buf();
    std::env::set_var("WINLUX_DRIVE_C", &c);
    assert_eq!(to_linux("/tmp/x"), PathBuf::from("/tmp/x"));
    assert_eq!(to_linux("/usr/bin/sh"), PathBuf::from("/usr/bin/sh"));
    assert_eq!(full_windows("/tmp/x"), "Z:\\tmp\\x");
    assert_eq!(to_linux("\\winlux-racine"), c.join("winlux-racine"));
    drop(env);
}

#[test]
fn programme_lance_par_un_chemin_windows() {
    // `winlux "C:\Program Files (x86)\Steam\steam.exe"` (#1381).
    let env = Env::new("lanceur");
    let d = env.home.join("Program Files (x86)/Steam");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("Steam.exe"), b"MZ").unwrap();
    let exe = d.join("Steam.exe");
    assert_eq!(
        launch_path("C:\\Program Files (x86)\\Steam\\steam.exe".as_ref()),
        exe
    );
    assert_eq!(
        launch_path("c:/program files (x86)/steam/STEAM.EXE".as_ref()),
        exe
    );
    // Un chemin Linux existant ou relatif reste tel quel.
    assert_eq!(launch_path(exe.as_os_str()), exe);
    assert_eq!(
        launch_path("absent.exe".as_ref()),
        PathBuf::from("absent.exe")
    );
}

/// #2326 : un installateur se décompresse dans le dossier temporaire du
/// profil, sur le disque, et %TEMP%/%TMP% le désignent, jamais /tmp.
#[test]
fn dossier_temporaire_du_profil_sur_le_disque() {
    let env = Env::new("temp");
    let temp = profile_temp();
    assert_eq!(temp, env.home.join("AppData/Local/Temp"));
    assert!(temp.is_dir());
    let work = setup_work_dir("sfx");
    assert!(work.starts_with(&temp), "{}", work.display());
    let vars = windows_env();
    for k in ["TEMP", "TMP"] {
        let v = vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(
            v.as_deref().map(to_linux),
            Some(temp.clone()),
            "{k} désigne le dossier du profil"
        );
    }
}

/// #2478 : sur un profil neuf, C:\Program Files, C:\Program Files (x86),
/// C:\ProgramData et le menu Démarrer commun existent dès le lancement.
#[test]
fn dossiers_systeme_presents_sur_un_profil_neuf() {
    let env = Env::new("systeme");
    for rel in SYSTEM_FOLDERS {
        assert!(
            !env.home.join(rel.replace('\\', "/")).exists(),
            "{rel} déjà là"
        );
    }
    // Un dossier existant sous une autre casse n'est pas doublé.
    std::fs::create_dir_all(env.home.join("programdata")).unwrap();
    ensure_system_folders();
    for w in [
        "C:\\Program Files",
        "C:\\Program Files (x86)",
        "C:\\ProgramData\\Microsoft\\Windows\\Start Menu\\Programs",
        "C:\\Windows\\Temp",
        "C:\\Windows\\System32",
    ] {
        assert!(to_linux(w).is_dir(), "{w} absent");
    }
    // #1592 : le dossier système existe, ses outils restent des témoins.
    assert!(to_linux("C:\\Windows\\System32\\cmd.exe").is_file());
    assert!(is_program_stub(&to_linux("C:\\Windows\\System32\\cmd.exe")));
    assert!(!env.home.join("ProgramData").exists(), "ProgramData doublé");
    assert!(env
        .home
        .join("programdata/Microsoft/Windows/Start Menu/Programs")
        .is_dir());
    // Deuxième appel : rien ne change, rien n'échoue.
    ensure_system_folders();
}

/// La forme canonique gardée par dossier rend exactement celle de
/// `std::fs::canonicalize` : dossier lien, fichier lien, fichier absent.
#[test]
fn canonique_par_dossier_egale_canonicalize() {
    use std::os::unix::fs::symlink;
    let root = std::env::temp_dir().join(format!("winlux-canon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("vrai/sous")).unwrap();
    std::fs::write(root.join("vrai/sous/a.ttf"), b"x").unwrap();
    std::fs::write(root.join("vrai/b.ttf"), b"x").unwrap();
    symlink(root.join("vrai"), root.join("lien")).unwrap();
    symlink(root.join("vrai/b.ttf"), root.join("vrai/sous/c.ttf")).unwrap();
    let vers = VersWindows::new();
    for p in [
        root.join("vrai/sous/a.ttf"),
        root.join("lien/sous/a.ttf"),
        root.join("lien/sous/c.ttf"),
        root.join("lien/b.ttf"),
        root.join("lien/absent.ttf"),
        root.join("lien"),
        root.join("vrai/sous/a.ttf"),
        PathBuf::from("/"),
    ] {
        assert_eq!(
            vers.canonicalize(&p),
            std::fs::canonicalize(&p).ok(),
            "{}",
            p.display()
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// #653 : seuls les programmes intégrés de System32 (et regedit.exe de
/// C:\Windows) ont un fichier témoin.
#[test]
fn temoins_des_programmes_integres() {
    // `stub_dir()` est lu deux fois (ici puis dans `is_program_stub`) :
    // sans le verrou, un test voisin qui change XDG_DATA_HOME entre les deux
    // faisait échouer le test au hasard (#1702).
    let _guard = crate::mounts::TEST_ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let c = |p: &str| p.split('\\').map(String::from).collect::<Vec<_>>();
    assert!(program_stub(&c("Windows\\notepad.exe")).is_none());
    assert!(program_stub(&c("Windows\\System32\\notepad.exe")).is_none());
    assert!(program_stub(&c("Programs\\System32\\cmd.exe")).is_none());
    assert!(program_stub(&c("Windows\\System32\\sub\\cmd.exe")).is_none());
    // #1040 : powershell.exe seulement à sa place de Windows.
    assert!(program_stub(&c("Windows\\System32\\powershell.exe")).is_none());
    assert!(program_stub(&c(
        "Windows\\System32\\WindowsPowerShell\\v2.0\\powershell.exe"
    ))
    .is_none());

    assert!(!is_program_stub(Path::new("/usr/bin/cmd.exe")));
    if let Some(d) = stub_dir() {
        assert!(is_program_stub(&d.join("CMD.EXE")));
        assert!(!is_program_stub(&d.join("notepad.exe")));
    }
}

/// #1040 : `WindowsPowerShell\v1.0\powershell.exe` a son fichier témoin,
/// créé dans le dossier de données de Winlux.
#[test]
fn temoin_de_powershell_1040() {
    let env = Env::new("powershell");
    let saved = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", env.root.join("data"));
    let c = |p: &str| p.split('\\').map(String::from).collect::<Vec<_>>();
    let p = program_stub(&c(
        "WINDOWS\\System32\\WindowsPowerShell\\v1.0\\PowerShell.exe",
    ));
    let q = powershell_stub();
    let stub = p.as_deref().is_some_and(is_program_stub);
    match saved {
        Some(v) => std::env::set_var("XDG_DATA_HOME", v),
        None => std::env::remove_var("XDG_DATA_HOME"),
    }
    let p = p.expect("témoin");
    assert!(p.starts_with(env.root.join("data")) && p.is_file(), "{p:?}");
    assert!(p.ends_with("system32/powershell.exe"));
    // Chemin absolu donné à l'enfant par CreateProcess.
    assert_eq!(q.as_deref(), Some(p.as_path()));
    assert!(p.is_absolute() && stub);
}

/// #1562 : un outil intégré est donné à l'enfant par le chemin absolu de
/// son témoin, jamais par un nom nu cherché dans son dossier courant.
#[test]
fn outils_integres_par_chemin_absolu_1562() {
    let env = Env::new("outils");
    let saved = std::env::var_os("XDG_DATA_HOME");
    std::env::set_var("XDG_DATA_HOME", env.root.join("data"));
    let vus: Vec<(PathBuf, bool)> = [
        "cmd.exe",
        "CMD",
        "reg.exe",
        "msiexec.exe",
        "find.exe",
        "regedit.exe",
        "more.com",
        "regedt32.exe",
        "CHCP.COM",
    ]
    .iter()
    .map(|n| {
        let p = builtin_tool_path(n);
        let stub = is_program_stub(&p);
        (p, stub)
    })
    .collect();
    let autre = builtin_tool_path("notepad.exe");
    match saved {
        Some(v) => std::env::set_var("XDG_DATA_HOME", v),
        None => std::env::remove_var("XDG_DATA_HOME"),
    }
    for (p, stub) in &vus {
        assert!(p.is_absolute() && *stub && p.is_file(), "{p:?}");
        assert!(p.starts_with(env.root.join("data")), "{p:?}");
    }
    assert!(vus[1].0.ends_with("system32/cmd.exe"));
    assert!(vus[6].0.ends_with("system32/more.com"));
    assert_eq!(vus[7].0, vus[5].0);
    assert!(vus[8].0.ends_with("system32/chcp.com"));
    assert_eq!(autre, PathBuf::from("notepad.exe"));
}

/// #634 : C:\Windows\System32\drivers\etc est le /etc de Linux, et
/// hosts y existe.
#[test]
fn dossier_etc_des_fichiers_reseau() {
    let _env = Env::new("etc");
    assert_eq!(
        to_linux("C:\\Windows\\System32\\drivers\\etc"),
        PathBuf::from("/etc")
    );
    assert_eq!(
        to_linux("c:\\windows\\system32\\DRIVERS\\ETC\\hosts"),
        PathBuf::from("/etc/hosts")
    );
    assert!(to_linux("C:\\Windows\\System32\\drivers\\etc\\hosts").is_file());
    // Pas de sortie par « .. » ; le reste de System32 ne change pas.
    assert_ne!(
        to_linux("C:\\Windows\\System32\\drivers\\etc\\..\\x"),
        PathBuf::from("/etc/x")
    );
    assert_ne!(
        to_linux("C:\\Windows\\System32\\drivers"),
        PathBuf::from("/etc")
    );
}
