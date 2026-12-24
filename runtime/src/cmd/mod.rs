//! `cmd.exe` fourni par Winlux, première partie : lancement non interactif.
//!
//! Interpréteur écrit pour Winlux d'après la documentation publique des
//! commandes Windows (page « cmd » de Microsoft Learn), sans rien reprendre
//! d'une autre réimplémentation. Cette partie couvre :
//!
//! - les options `/c`, `/k`, `/s`, `/q`, `/d`, `/a`, `/u`, `/t:`, `/e:`,
//!   `/f:` et `/v:` (les dernières sont acceptées et sans effet ici) ;
//! - la règle documentée des guillemets qui suivent `/c` et `/k` ;
//! - l'expansion `%VAR%` ;
//! - les commandes internes `exit`, `echo` et `rem` ;
//! - le lancement des programmes Windows, des outils intégrés au runtime
//!   (`reg`, `regedit`, `msiexec`, `cmd`) et des programmes Linux.
//!
//! Les enchaînements (`&`, `&&`, `||`), les redirections, les autres
//! commandes internes, les fichiers `.bat` et l'invite interactive viennent
//! dans les parties suivantes (#428).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Code rendu quand la commande n'est ni interne ni un programme trouvé.
pub const NOT_FOUND: i32 = 9009;

/// Le chemin désigne-t-il `cmd` ou `cmd.exe` ?
pub fn is_cmd(exe: &Path) -> bool {
    let text = exe.to_string_lossy();
    let name = text.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    name == "cmd" || name == "cmd.exe"
}

/// Ce que demandent les options de la ligne de `cmd.exe`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// `/c` : exécuter puis quitter ; `/k` : exécuter puis rester.
    pub mode: Mode,
    /// `/s` : guillemets extérieurs toujours retirés.
    pub strip_quotes: bool,
    /// `/q` : pas d'écho des commandes.
    pub quiet: bool,
    /// Commande qui suit `/c` ou `/k`, telle quelle.
    pub command: String,
}

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub enum Mode {
    /// Ni `/c` ni `/k` : interpréteur qui lit ses commandes.
    #[default]
    Interactive,
    RunAndExit,
    RunAndStay,
}

/// Lit les options en tête de la ligne (ce qui suit `cmd.exe`).
pub fn parse_options(tail: &str) -> Options {
    let mut opts = Options::default();
    let mut rest = tail.trim_start();
    while let Some(after) = rest.strip_prefix('/') {
        let end = after
            .find(|c: char| c.is_whitespace() || c == '/' || c == '"')
            .unwrap_or(after.len());
        let switch = after[..end].to_ascii_lowercase();
        let next = &after[end..];
        match switch.as_str() {
            "c" | "r" => {
                opts.mode = Mode::RunAndExit;
                opts.command = next.trim_start().to_string();
                break;
            }
            "k" => {
                opts.mode = Mode::RunAndStay;
                opts.command = next.trim_start().to_string();
                break;
            }
            "s" => opts.strip_quotes = true,
            "q" => opts.quiet = true,
            // /d, /a, /u, /t:fg, /e:on|off, /f:on|off, /v:on|off : acceptées.
            _ => {}
        }
        rest = next.trim_start();
    }
    if opts.mode != Mode::Interactive {
        opts.command = outer_quotes(&opts.command, opts.strip_quotes);
    }
    opts
}

/// Règle documentée de `cmd /?` pour une commande qui commence par un
/// guillemet : ils sont gardés seulement sans `/s`, avec exactement deux
/// guillemets, sans caractère spécial `&<>()@^|` entre eux, avec au moins
/// un espace entre eux et quand le texte entre guillemets nomme un
/// exécutable. Sinon le premier guillemet et le dernier sont retirés.
pub fn outer_quotes(command: &str, strip: bool) -> String {
    let cmd = command.trim_end_matches(['\r', '\n']);
    if !cmd.starts_with('"') {
        return cmd.to_string();
    }
    let quotes = cmd.matches('"').count();
    let keep = !strip && quotes == 2 && {
        let close = cmd[1..].find('"').map(|i| i + 1).unwrap_or(0);
        let inner = &cmd[1..close];
        !inner.contains(['&', '<', '>', '(', ')', '@', '^', '|'])
            && inner.contains(char::is_whitespace)
            && crate::launch::find_program(inner, None).is_some()
    };
    if keep {
        return cmd.to_string();
    }
    let without_first = &cmd[1..];
    match without_first.rfind('"') {
        Some(last) => format!("{}{}", &without_first[..last], &without_first[last + 1..]),
        None => without_first.to_string(),
    }
}

/// Remplace `%NOM%` par la variable d'environnement (nom sans casse).
/// Une variable inconnue reste telle quelle, comme dans `cmd /c` ; `%%`
/// isolé est gardé.
pub fn expand_vars(line: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match lookup(name) {
                    Some(value) => {
                        out.push_str(&value);
                        rest = &after[end + 1..];
                    }
                    None => {
                        out.push('%');
                        rest = after;
                    }
                }
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Variable d'environnement sans casse, avec les variables dynamiques.
fn env_lookup(name: &str, errorlevel: i32) -> Option<String> {
    match name.to_ascii_uppercase().as_str() {
        "ERRORLEVEL" => return Some(errorlevel.to_string()),
        "CD" => {
            return std::env::current_dir()
                .ok()
                .map(|d| crate::paths::to_windows(&d))
        }
        "CMDCMDLINE" => return std::env::var("WINLUX_CMD_LINE").ok(),
        _ => {}
    }
    std::env::vars_os()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.to_string_lossy().into_owned())
}

/// Premier mot d'une ligne (guillemets compris) et le reste, brut.
pub fn split_first_word(line: &str) -> (String, &str) {
    let line = line.trim_start();
    let mut word = String::new();
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => {
                quoted = !quoted;
                word.push(c);
            }
            c if !quoted && c.is_whitespace() => return (word, &line[i..]),
            c => word.push(c),
        }
    }
    (word, "")
}

/// Ce que l'interpréteur fait d'une ligne.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Rien à faire (ligne vide, `rem`).
    Nothing,
    /// Afficher ce texte (saut de ligne compris).
    Echo(String),
    /// `echo` seul : l'état de l'écho.
    EchoState,
    /// `echo on` ou `echo off`.
    SetEcho(bool),
    /// Quitter avec ce code ; `batch_only` pour `exit /b`.
    Exit { code: Option<i32>, batch_only: bool },
    /// Lancer un programme : nom tel qu'écrit et arguments bruts.
    Run { program: String, args: String },
}

/// Analyse une ligne déjà débarrassée de ses variables.
pub fn classify(line: &str) -> Action {
    let line = line.trim_start_matches(|c: char| c.is_whitespace() || c == '@');
    if line.trim().is_empty() {
        return Action::Nothing;
    }
    let lower = line.to_ascii_lowercase();
    // `echo.`, `echo:`, `echo(` : ligne vide ou texte sans l'état de l'écho.
    if lower.starts_with("echo") {
        let rest = &line[4..];
        match rest.chars().next() {
            None => return Action::EchoState,
            Some('.' | ':' | '(' | '/' | '\\' | '+' | '[' | ']' | ',' | ';' | '=') => {
                return Action::Echo(rest[1..].to_string())
            }
            Some(c) if c.is_whitespace() => {
                let text = &rest[1..];
                let word = text.trim().to_ascii_lowercase();
                return match word.as_str() {
                    "" => Action::EchoState,
                    "on" => Action::SetEcho(true),
                    "off" => Action::SetEcho(false),
                    _ => Action::Echo(text.to_string()),
                };
            }
            _ => {}
        }
    }
    if lower == "rem"
        || lower.starts_with("rem ")
        || lower.starts_with("rem\t")
        || lower.starts_with("rem/")
    {
        return Action::Nothing;
    }
    if lower == "exit"
        || lower.starts_with("exit ")
        || lower.starts_with("exit\t")
        || lower.starts_with("exit/")
    {
        let mut batch_only = false;
        let mut code = None;
        for word in line[4..].split_whitespace() {
            let lower = word.to_ascii_lowercase();
            let number = match lower.strip_prefix("/b") {
                Some(rest) => {
                    batch_only = true;
                    rest
                }
                None => lower.as_str(),
            };
            if code.is_none() && !number.is_empty() {
                // Valeur non numérique : 0.
                code = Some(parse_code(number).unwrap_or(0));
            }
        }
        return Action::Exit { code, batch_only };
    }
    let (program, args) = split_first_word(line);
    Action::Run {
        program,
        args: args.to_string(),
    }
}

/// Nombre décimal, hexadécimal `0x` ou octal `0`, comme `exit` et `set /a`.
fn parse_code(w: &str) -> Option<i32> {
    let (neg, digits) = match w.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, w.strip_prefix('+').unwrap_or(w)),
    };
    let value = if let Some(h) = digits
        .strip_prefix("0x")
        .or_else(|| digits.strip_prefix("0X"))
    {
        i64::from_str_radix(h, 16).ok()?
    } else if digits.len() > 1 && digits.starts_with('0') {
        i64::from_str_radix(&digits[1..], 8).ok()?
    } else {
        digits.parse::<i64>().ok()?
    };
    let value = if neg { -value } else { value };
    Some(value as i32)
}

/// Ce que `Run` lance.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    /// Outil intégré au runtime, sous ce nom.
    Builtin(&'static str),
    /// Programme Windows sur le disque, exécuté par Winlux.
    Pe(PathBuf),
    /// Programme Linux (ELF ou script), lancé tel quel.
    Linux(PathBuf),
    /// Fichier de commandes : pas encore pris en charge (partie 5).
    Batch(PathBuf),
}

/// Trouve ce qu'un nom de programme désigne.
pub fn resolve(program: &str) -> Option<Launch> {
    let name = program.trim_matches('"');
    if name.is_empty() {
        return None;
    }
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let base = base.strip_suffix(".exe").unwrap_or(&base);
    let builtin = match base {
        "cmd" => Some("cmd.exe"),
        "reg" => Some("reg.exe"),
        "regedit" | "regedt32" => Some("regedit.exe"),
        "msiexec" => Some("msiexec.exe"),
        _ => None,
    };
    let found = find_with_pathext(name);
    match (found, builtin) {
        (Some(p), _) if crate::launch::is_linux_program(&p) => Some(Launch::Linux(p)),
        (Some(p), Some(b)) if !is_pe_file(&p) => Some(Launch::Builtin(b)),
        (Some(p), _) => {
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if ext == "bat" || ext == "cmd" {
                Some(Launch::Batch(p))
            } else {
                Some(Launch::Pe(p))
            }
        }
        (None, Some(b)) => Some(Launch::Builtin(b)),
        (None, None) => None,
    }
}

fn is_pe_file(p: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 2];
    std::fs::File::open(p)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == *b"MZ"
}

/// Cherche le programme, puis avec les extensions de `%PATHEXT%` quand le
/// nom n'en a pas.
fn find_with_pathext(name: &str) -> Option<PathBuf> {
    if let Some(p) = crate::launch::find_program(name, None) {
        return Some(p);
    }
    if Path::new(name).extension().is_some() {
        return None;
    }
    for ext in [".com", ".bat", ".cmd"] {
        let candidate = format!("{name}{ext}");
        let p = crate::paths::to_linux(&candidate);
        if (name.contains(['\\', '/', ':'])) && p.is_file() {
            return Some(p);
        }
        if let Ok(dir) = std::env::current_dir() {
            let p = dir.join(&candidate);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Interpréteur : l'état d'une session `cmd.exe`.
pub struct Shell {
    pub errorlevel: i32,
    pub echo: bool,
}

/// Fin demandée par `exit`.
pub struct ExitRequest(pub i32);

impl Shell {
    pub fn new(echo: bool) -> Self {
        Shell {
            errorlevel: 0,
            echo,
        }
    }

    /// Exécute une ligne ; `Err` quand elle demande de quitter.
    pub fn run_line(&mut self, line: &str, out: &mut dyn Write) -> Result<(), ExitRequest> {
        let level = self.errorlevel;
        let expanded = expand_vars(line, &|n| env_lookup(n, level));
        match classify(&expanded) {
            Action::Nothing => {}
            Action::Echo(text) => {
                let _ = writeln!(out, "{}", text.trim_end_matches(['\r', '\n']));
                let _ = out.flush();
            }
            Action::SetEcho(on) => self.echo = on,
            Action::EchoState => {
                let _ = writeln!(out, "ECHO is {}.", if self.echo { "on" } else { "off" });
                let _ = out.flush();
            }
            Action::Exit { code, .. } => {
                return Err(ExitRequest(code.unwrap_or(self.errorlevel)));
            }
            Action::Run { program, args } => {
                let _ = out.flush();
                self.errorlevel = run_program(&program, &args);
            }
        }
        Ok(())
    }
}

/// Lance un programme et attend sa fin ; rend son code de sortie.
fn run_program(program: &str, args: &str) -> i32 {
    let shown = program.trim_matches('"');
    let Some(target) = resolve(program) else {
        eprintln!("'{shown}' : commande, programme ou fichier de commandes inconnu.");
        return NOT_FOUND;
    };
    let argv = crate::dlls::kernel32::split_windows_command_line(args);
    let runtime = || std::env::current_exe().unwrap_or_else(|_| PathBuf::from("winlux"));
    let mut cmd = match &target {
        Launch::Linux(p) => {
            let mut c = Command::new(p);
            c.args(&argv);
            c
        }
        Launch::Builtin(name) => {
            let mut c = Command::new(runtime());
            c.arg(name).args(&argv);
            c.env(
                "WINLUX_COMMAND_LINE",
                format!("{name} {}", args.trim_start()),
            );
            c
        }
        Launch::Pe(p) => {
            let mut c = Command::new(runtime());
            c.arg(p).args(&argv);
            c.env(
                "WINLUX_COMMAND_LINE",
                format!("{program} {}", args.trim_start())
                    .trim_end()
                    .to_string(),
            );
            c
        }
        Launch::Batch(p) => {
            eprintln!(
                "{} : les fichiers de commandes ne sont pas encore pris en charge par cmd.exe de Winlux.",
                crate::paths::to_windows(p)
            );
            return 1;
        }
    };
    // Code complet d'un programme Windows (3010, 1602…), que le statut
    // Linux tronque à 8 bits (#2267).
    let code_file = match target {
        Launch::Linux(_) => None,
        _ => crate::dlls::kernel32::exit_code_channel(&mut cmd),
    };
    let spawned = cmd.spawn().and_then(|mut child| {
        crate::dlls::kernel32::remember_code_file(child.id(), code_file);
        let pid = child.id();
        child.wait().map(|status| (pid, status))
    });
    match spawned {
        Ok((pid, status)) if status.code().is_some() || status.success() => {
            crate::dlls::kernel32::child_exit_code(pid, status) as i32
        }
        Ok((pid, status)) => {
            let _ = crate::dlls::kernel32::child_exit_code(pid, status);
            128 + std::os::unix::process::ExitStatusExt::signal(&status).unwrap_or(0)
        }
        Err(e) => {
            eprintln!("'{shown}' : lancement impossible ({e}).");
            NOT_FOUND
        }
    }
}

/// Ligne de `cmd.exe` après son propre nom : celle de l'appelant Windows
/// quand elle est connue (guillemets intacts), sinon les arguments.
fn command_tail(args: &[String]) -> String {
    if let Some(line) = std::env::var("WINLUX_COMMAND_LINE")
        .ok()
        .filter(|l| !l.trim().is_empty())
    {
        std::env::remove_var("WINLUX_COMMAND_LINE");
        std::env::set_var("WINLUX_CMD_LINE", &line);
        let (_, tail) = split_program_word(&line);
        return tail.to_string();
    }
    linux_args_tail(args)
}

/// Ligne rebâtie depuis des arguments Linux (`winlux cmd.exe /c 'echo "a"'`).
/// cmd ne connaît pas l'échappement `\"` de CommandLineToArgvW : un
/// argument est repris tel quel, entouré de guillemets seulement s'il a des
/// blancs et aucun guillemet.
pub fn linux_args_tail(args: &[String]) -> String {
    args.iter()
        .map(|a| {
            if a.is_empty() || (a.contains(char::is_whitespace) && !a.contains('"')) {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Premier mot d'une ligne de commande Windows (règle de CreateProcess :
/// entre guillemets, ou jusqu'au premier blanc) et le reste.
fn split_program_word(line: &str) -> (&str, &str) {
    let line = line.trim_start();
    if let Some(after) = line.strip_prefix('"') {
        return match after.find('"') {
            Some(end) => (&after[..end], &after[end + 1..]),
            None => (after, ""),
        };
    }
    match line.find(char::is_whitespace) {
        Some(end) => (&line[..end], &line[end..]),
        None => (line, ""),
    }
}

/// Point d'entrée de `cmd.exe` ; rend le code de sortie.
pub fn main(args: &[String]) -> i32 {
    // Lancé depuis Linux : mêmes variables Windows qu'un .exe (%USERNAME%,
    // %SystemRoot%, %ComSpec%…). Lancé par un .exe, il en hérite déjà.
    crate::paths::install_windows_env();
    let opts = parse_options(&command_tail(args));
    let mut shell = Shell::new(!opts.quiet);
    let stdout = std::io::stdout();
    if opts.mode != Mode::Interactive && !opts.command.trim().is_empty() {
        if let Err(ExitRequest(code)) = shell.run_line(&opts.command, &mut stdout.lock()) {
            return code;
        }
    }
    if opts.mode == Mode::RunAndExit {
        return shell.errorlevel;
    }
    // `/k` ou sans option : lire les commandes ligne à ligne jusqu'à la fin
    // de l'entrée ou `exit`. L'invite complète vient avec la partie 6.
    let stdin = std::io::stdin();
    let interactive = unsafe { libc::isatty(0) } == 1;
    let mut line = String::new();
    loop {
        if interactive {
            let cwd = std::env::current_dir()
                .map(|d| crate::paths::to_windows(&d))
                .unwrap_or_default();
            let mut out = stdout.lock();
            let _ = write!(out, "{cwd}>");
            let _ = out.flush();
        }
        line.clear();
        match stdin.lock().read_line(&mut line) {
            Ok(0) | Err(_) => return shell.errorlevel,
            Ok(_) => {}
        }
        if let Err(ExitRequest(code)) = shell.run_line(&line, &mut stdout.lock()) {
            return code;
        }
    }
}

#[cfg(test)]
mod tests;
