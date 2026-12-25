//! Un cas de test par processus fils.
//!
//! Le fils hérite de l'espace d'adressage du test (fork), s'enferme dans un
//! dossier temporaire (HOME, préfixe Winlux, dossier courant) sans accès à
//! l'affichage ni au bus de session, exécute le cas, puis rend deux mots au
//! parent par une page partagée. Le parent classe l'issue : fin normale,
//! signal (plantage), délai dépassé (blocage) ou sortie anormale (panique).

use std::path::Path;

/// Délai d'un cas, en secondes, avant que le fils ne soit tué par SIGALRM.
pub const DELAI_S: u32 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// Le cas est allé au bout ; deux mots rendus par le fils.
    Fini(u64, u64),
    /// Tué par un signal (SIGSEGV, SIGBUS, SIGABRT, SIGILL…).
    Signal(i32),
    /// Toujours en cours après le délai.
    Delai,
    /// Sorti sans finir (panique : code 101).
    Sortie(i32),
}

impl Issue {
    pub fn plantage(self) -> bool {
        !matches!(self, Issue::Fini(..))
    }
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match *self {
            Issue::Fini(a, b) => write!(f, "fini (0x{a:x}, {b})"),
            Issue::Signal(s) => write!(f, "PLANTAGE : signal {s} ({})", nom_signal(s)),
            Issue::Delai => write!(f, "BLOCAGE : plus de {DELAI_S} s"),
            Issue::Sortie(c) => write!(f, "SORTIE ANORMALE : code {c} (panique ?)"),
        }
    }
}

fn nom_signal(s: i32) -> &'static str {
    match s {
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGBUS => "SIGBUS",
        libc::SIGABRT => "SIGABRT",
        libc::SIGILL => "SIGILL",
        libc::SIGFPE => "SIGFPE",
        libc::SIGTRAP => "SIGTRAP",
        libc::SIGKILL => "SIGKILL",
        _ => "?",
    }
}

/// Exécute `cas` dans un processus fils et rend son issue. Un blocage est
/// rejoué jusqu'à trois fois, après une courte pause : le fork a pu copier
/// un verrou tenu à cet instant par un autre test (chargeur, tas), et ce
/// faux blocage ne se reproduit pas. Sur une machine d'intégration chargée,
/// une seule reprise ne suffisait pas (RtlGetVersion bloqué deux fois).
pub fn isole(delai: u32, cas: impl Fn() -> (u64, u64)) -> Issue {
    let mut issue = une_fois(delai, &cas);
    for essai in 1..=3u64 {
        if issue != Issue::Delai {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100 * essai));
        issue = une_fois(delai, &cas);
    }
    issue
}

fn une_fois(delai: u32, cas: &dyn Fn() -> (u64, u64)) -> Issue {
    unsafe {
        let page = libc::mmap(
            std::ptr::null_mut(),
            4096,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        assert!(page != libc::MAP_FAILED, "page partagée impossible");
        let mots = page as *mut u64;
        mots.write_volatile(0);
        let pid = libc::fork();
        assert!(pid >= 0, "fork impossible");
        if pid == 0 {
            libc::alarm(delai);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(cas));
            match r {
                Ok((a, b)) => {
                    mots.add(1).write_volatile(a);
                    mots.add(2).write_volatile(b);
                    mots.write_volatile(1);
                    libc::_exit(0);
                }
                Err(_) => libc::_exit(101),
            }
        }
        let mut statut = 0;
        while libc::waitpid(pid, &mut statut, 0) < 0 {
            if *libc::__errno_location() != libc::EINTR {
                break;
            }
        }
        let issue = if libc::WIFSIGNALED(statut) {
            match libc::WTERMSIG(statut) {
                libc::SIGALRM => Issue::Delai,
                s => Issue::Signal(s),
            }
        } else {
            let code = libc::WEXITSTATUS(statut);
            if code == 0 && mots.read_volatile() == 1 {
                Issue::Fini(mots.add(1).read_volatile(), mots.add(2).read_volatile())
            } else {
                Issue::Sortie(code)
            }
        };
        libc::munmap(page, 4096);
        issue
    }
}

/// Dans le fils seulement : tout ce que le cas pourrait écrire ou lire du
/// côté de l'utilisateur est redirigé vers `dossier`, et aucune fenêtre ni
/// notification ne peut atteindre la session ouverte.
pub fn bac_a_sable(dossier: &Path) {
    let _ = std::fs::create_dir_all(dossier);
    for var in [
        "HOME",
        "WINLUX_HOME",
        "WINLUX_DRIVE_C",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_RUNTIME_DIR",
        "TMPDIR",
    ] {
        std::env::set_var(var, dossier);
    }
    for var in [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "DBUS_SESSION_BUS_ADDRESS",
        "PULSE_SERVER",
    ] {
        std::env::remove_var(var);
    }
    let _ = std::env::set_current_dir(dossier);
}

/// Dossier temporaire propre à ce test et à ce processus.
pub fn dossier_temporaire(nom: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("winlux-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// Entier lu dans l'environnement (décimal ou 0x…).
pub fn env_u64(nom: &str) -> Option<u64> {
    let v = std::env::var(nom).ok()?;
    let v = v.trim();
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => v.parse().ok(),
    }
}

#[test]
fn l_isolement_classe_les_issues() {
    assert_eq!(isole(DELAI_S, || (7, 8)), Issue::Fini(7, 8));
    assert_eq!(
        // Une vraie faute d'accès : raise(SIGSEGV) passerait par le
        // gestionnaire de débordement de pile de std, qui la laisse filer.
        isole(DELAI_S, || unsafe {
            std::ptr::write_volatile(std::hint::black_box(8usize) as *mut u8, 1);
            (0, 0)
        }),
        Issue::Signal(libc::SIGSEGV)
    );
    assert_eq!(
        isole(DELAI_S, || panic!("panique voulue")),
        Issue::Sortie(101)
    );
    assert_eq!(
        isole(1, || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            (0, 0)
        }),
        Issue::Delai
    );
}
