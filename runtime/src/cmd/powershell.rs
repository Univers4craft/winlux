//! `powershell.exe` (et `pwsh.exe`) de Winlux : un relais vers l'invite de
//! commandes de Winlux, pas un interpréteur PowerShell.
//!
//! Des programmes lancent PowerShell comme terminal par défaut : le
//! terminal intégré de VSCodium (profil « PowerShell », cherché à
//! `%windir%\System32\WindowsPowerShell\v1.0\powershell.exe`, #1040) et
//! Alacritty (`powershell` sans chemin, #1519). Sans lui, leur terminal ne
//! s'ouvrait pas du tout. Décision du 20/12/2026 (#653) : Winlux choisit
//! lui-même ce qu'il fournit à leur place.
//!
//! - Sans commande (`powershell`, `-NoLogo`, `-NoProfile`…) : une ligne
//!   dit que PowerShell n'est pas fourni, puis l'invite de commandes de
//!   Winlux (`cmd.exe`) s'ouvre dans la même console.
//! - Avec `-NoExit` et une commande (VSCodium y passe son script
//!   d'intégration du terminal) : la commande n'est pas exécutée, c'est
//!   dit, et l'invite s'ouvre quand même, comme le demande `-NoExit`.
//! - Entrée standard redirigée (pas une console) : rien n'est lu ni
//!   exécuté, message et code 1 : l'invite prendrait pour des commandes
//!   cmd un texte écrit pour PowerShell.
//! - Avec une commande ou un script sans `-NoExit` : rien n'est exécuté,
//!   un message sur la sortie d'erreur, code 1. Interpréter du PowerShell
//!   avec cmd donnerait des résultats faux sans le dire.
//!
//! Options d'après la page publique « about_PowerShell_exe » de Microsoft
//! Learn (noms, abréviations, options à valeur) ; les textes sont de
//! Winlux.

use std::path::Path;

/// Le chemin désigne-t-il `powershell` ou `pwsh` (`.exe` facultatif) ?
pub fn is_powershell(exe: &Path) -> bool {
    let text = exe.to_string_lossy();
    let name = text.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    name == "powershell" || name == "pwsh"
}

/// Ce que demande la ligne de PowerShell.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// `-NoExit` : rester dans l'invite après la commande.
    pub no_exit: bool,
    /// `-NoLogo` : pas de ligne d'accueil.
    pub no_logo: bool,
    /// Une commande, un script ou une commande encodée a été demandé.
    pub command: bool,
    /// `-WorkingDirectory` (pwsh) : dossier de départ.
    pub working_directory: Option<String>,
}

/// Options sans valeur : (nom, plus courte abréviation admise).
const FLAGS: &[(&str, usize)] = &[
    ("nologo", 3),
    ("noprofile", 3),
    ("noexit", 3),
    ("noninteractive", 4),
    ("sta", 3),
    ("mta", 3),
    ("login", 1),
    ("interactive", 1),
    ("noprofileloadtime", 11),
];

/// Options suivies d'une valeur.
const VALUED: &[(&str, usize)] = &[
    ("executionpolicy", 2),
    ("windowstyle", 1),
    ("inputformat", 2),
    ("outputformat", 1),
    ("version", 1),
    ("configurationname", 6),
    ("psconsolefile", 3),
    ("workingdirectory", 2),
    ("settingsfile", 8),
    ("customshell", 11),
];

/// Abréviations reconnues hors de la règle du préfixe.
const ALIASES: &[(&str, &str)] = &[
    ("ep", "executionpolicy"),
    ("ex", "executionpolicy"),
    ("if", "inputformat"),
    ("of", "outputformat"),
    ("wd", "workingdirectory"),
    ("ec", "encodedcommand"),
    ("e", "encodedcommand"),
    ("c", "command"),
    ("f", "file"),
];

/// Options qui prennent tout le reste de la ligne : une commande, un
/// script, une commande encodée.
const COMMANDS: &[(&str, usize)] = &[
    ("command", 3),
    ("file", 2),
    ("encodedcommand", 2),
    ("commandwithargs", 8),
];

/// Nom complet de l'option `word` (déjà en minuscules, sans tiret), si
/// `word` en est une abréviation admise.
fn matches(word: &str, table: &[(&'static str, usize)]) -> Option<&'static str> {
    table
        .iter()
        .find(|(name, min)| word.len() >= *min && name.starts_with(word))
        .map(|(name, _)| *name)
}

/// Lit les mots de la ligne (après le nom du programme).
pub fn parse(argv: &[String]) -> Request {
    let mut req = Request::default();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        let Some(raw) = arg.strip_prefix('-').or_else(|| arg.strip_prefix('/')) else {
            // Un mot qui n'est pas une option : le début d'une commande.
            req.command = true;
            break;
        };
        let word = raw.to_ascii_lowercase();
        let word = ALIASES
            .iter()
            .find(|(a, _)| *a == word)
            .map(|(_, n)| n.to_string())
            .unwrap_or(word);
        if word.is_empty() || word == "cwa" || matches(&word, COMMANDS).is_some() {
            // `-` seul (commandes lues sur l'entrée), -Command, -File,
            // -EncodedCommand : tout le reste de la ligne leur appartient.
            req.command = true;
            break;
        }
        if let Some(flag) = matches(&word, FLAGS) {
            match flag {
                "noexit" => req.no_exit = true,
                "nologo" => req.no_logo = true,
                _ => {}
            }
        } else if let Some(option) = matches(&word, VALUED) {
            i += 1;
            if option == "workingdirectory" {
                req.working_directory = argv.get(i).cloned();
            }
        } else {
            // Option inconnue : PowerShell la refuse ; ici, comme une
            // commande qui ne sera pas exécutée.
            req.command = true;
            break;
        }
        i += 1;
    }
    req
}

/// Ligne affichée avant l'invite.
pub const NOTICE: &str =
    "Winlux ne fournit pas PowerShell : cette console ouvre l'invite de commandes de Winlux (cmd.exe).\n";
/// Ligne affichée quand une commande PowerShell est ignorée.
pub const SKIPPED: &str =
    "Winlux ne fournit pas PowerShell : la commande PowerShell demandée n'a pas été exécutée.\n";

/// Ce que fera `powershell.exe` pour cette demande.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Invite de commandes, après les lignes données.
    Prompt(String),
    /// Rien d'exécuté : message d'erreur et code 1.
    Refuse,
}

/// `console` : l'entrée standard est un terminal (console ou pseudo-console
/// de Winlux, qui sont des pty). Sur une entrée redirigée, l'invite lirait
/// comme commandes cmd un texte écrit pour PowerShell (`powershell -` ou
/// un script envoyé par un tube) : rien n'est lu, refus.
pub fn outcome(req: &Request, console: bool) -> Outcome {
    if !console || (req.command && !req.no_exit) {
        return Outcome::Refuse;
    }
    let mut text = String::new();
    if req.command {
        text.push_str(SKIPPED);
    }
    if !req.no_logo || req.command {
        text.push_str(NOTICE);
    }
    Outcome::Prompt(text)
}

/// Point d'entrée : `winlux powershell.exe …`.
pub fn main(args: &[String]) -> i32 {
    crate::paths::install_windows_env();
    let tail = match std::env::var("WINLUX_COMMAND_LINE")
        .ok()
        .filter(|l| !l.trim().is_empty())
    {
        Some(line) => {
            std::env::remove_var("WINLUX_COMMAND_LINE");
            super::split_program_word(&line).1.to_string()
        }
        None => super::linux_args_tail(args),
    };
    let argv = crate::dlls::kernel32::split_windows_command_line(&tail);
    let req = parse(&argv);
    crate::trace!("powershell.exe : ligne {tail:?}, {req:?}");
    // SAFETY : isatty ne lit que le descripteur 0.
    let console = unsafe { libc::isatty(0) } == 1;
    match outcome(&req, console) {
        Outcome::Refuse => {
            eprint!("{SKIPPED}");
            1
        }
        Outcome::Prompt(text) => {
            print!("{text}");
            if let Some(dir) = req.working_directory.as_deref() {
                let _ = std::env::set_current_dir(crate::paths::to_linux(dir));
            }
            std::env::remove_var("WINLUX_CMD_LINE");
            super::main(&[])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        crate::dlls::kernel32::split_windows_command_line(s)
    }

    #[test]
    fn noms_de_powershell_1519() {
        for p in [
            "powershell",
            "PowerShell.exe",
            "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
            "pwsh.exe",
            "/home/u/.local/share/winlux/system32/powershell.exe",
        ] {
            assert!(is_powershell(Path::new(p)), "{p}");
        }
        for p in ["cmd.exe", "powershell_ise.exe", "mypowershell.exe"] {
            assert!(!is_powershell(Path::new(p)), "{p}");
        }
    }

    /// #1519 : Alacritty lance `powershell` sans rien : invite.
    #[test]
    fn sans_commande_l_invite_s_ouvre_1519() {
        let r = parse(&words(""));
        assert_eq!(r, Request::default());
        assert_eq!(outcome(&r, true), Outcome::Prompt(NOTICE.to_string()));
        let r = parse(&words(
            "-NoLogo -NoProfile -ExecutionPolicy Bypass -nop -w Hidden",
        ));
        assert!(!r.command && r.no_logo);
        assert_eq!(outcome(&r, true), Outcome::Prompt(String::new()));
    }

    /// #1040 : VSCodium passe `-noexit -command` avec son script
    /// d'intégration : la commande est ignorée, l'invite s'ouvre.
    #[test]
    fn noexit_et_commande_ouvrent_l_invite_1040() {
        let r = parse(&words(
            "-noexit -command \"try { . \\\"C:\\x\\shellIntegration.ps1\\\" } catch {}\"",
        ));
        assert!(r.no_exit && r.command);
        assert_eq!(
            outcome(&r, true),
            Outcome::Prompt(format!("{SKIPPED}{NOTICE}"))
        );
    }

    /// Une commande sans -NoExit n'est pas exécutée par cmd.
    #[test]
    fn commande_seule_refusee() {
        for line in [
            "-NoProfile -Command Get-Date",
            "-c \"echo hi\"",
            "-File script.ps1",
            "-EncodedCommand ZQBjAGgAbwA=",
            "-ec ZQBjAGgAbwA=",
            "Get-ChildItem",
            "-",
            "-NoProfile -InconnueOption",
        ] {
            let r = parse(&words(line));
            assert!(r.command, "{line}");
            assert_eq!(outcome(&r, true), Outcome::Refuse, "{line}");
        }
    }

    /// Entrée redirigée : jamais d'invite cmd qui lirait un texte écrit
    /// pour PowerShell, même sans commande ou avec -NoExit.
    #[test]
    fn entree_redirigee_refusee() {
        for line in [
            "",
            "-NoLogo",
            "-",
            "-NoExit -Command -",
            "-noexit -command x",
        ] {
            assert_eq!(
                outcome(&parse(&words(line)), false),
                Outcome::Refuse,
                "{line}"
            );
        }
    }

    #[test]
    fn dossier_de_depart() {
        let r = parse(&words("-NoLogo -WorkingDirectory C:\\Users -NoExit"));
        assert_eq!(r.working_directory.as_deref(), Some("C:\\Users"));
        assert!(r.no_exit && !r.command);
    }
}
