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
//! dans les parties suivantes (#428). Partie 2 (#672) : enchaînements,
//! blocs, redirections et tubes (module `parse`).

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

pub mod batch;
pub mod builtins;
pub mod parse;
pub mod powershell;
pub mod prompt;
pub mod tools;
pub mod vars;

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
    /// `/v:on` : expansion retardée `!VAR!`.
    pub delayed: bool,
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
            "v:on" => opts.delayed = true,
            "v:off" => opts.delayed = false,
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
    vars::expand_percent(line, lookup)
}

/// Variable d'environnement sans casse, avec les variables dynamiques.
fn env_lookup(name: &str, errorlevel: i32) -> Option<String> {
    // Une variable posée par `set` l'emporte sur la variable dynamique du
    // même nom, comme dans cmd.
    std::env::vars_os()
        .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.to_string_lossy().into_owned())
        .or_else(|| vars::dynamic(name, errorlevel))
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
    /// `set …` : le reste de la ligne.
    Set(String),
    /// `setlocal [options]`
    SetLocal(String),
    /// `endlocal`
    EndLocal,
    /// `goto étiquette`
    Goto(String),
    /// `call …`
    Call(String),
    /// `shift [/n]`
    Shift(String),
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
    let word_end = lower
        .find(|c: char| c.is_whitespace() || c == '/' || c == '"')
        .unwrap_or(lower.len());
    for (kw, glue) in [("goto", ":"), ("call", ":"), ("shift", "/")] {
        if let Some(after) = lower.strip_prefix(kw) {
            if after.is_empty() || after.starts_with(char::is_whitespace) || after.starts_with(glue)
            {
                let rest = line[kw.len()..].trim_start().to_string();
                return match kw {
                    "goto" => Action::Goto(rest),
                    "call" => Action::Call(rest),
                    _ => Action::Shift(rest),
                };
            }
        }
    }
    match &lower[..word_end] {
        "set" => return Action::Set(line[3..].trim_start().to_string()),
        "setlocal" => return Action::SetLocal(line[8..].trim().to_string()),
        "endlocal" => return Action::EndLocal,
        _ => {}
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
                code = Some(parse_number(number).unwrap_or(0));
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
pub(crate) fn parse_number(w: &str) -> Option<i32> {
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
    /// Fichier de commandes, exécuté par cet interpréteur (partie 5).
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
        "find" => Some("find.exe"),
        "findstr" => Some("findstr.exe"),
        "sort" => Some("sort.exe"),
        "more" => Some("more.com"),
        "where" => Some("where.exe"),
        "timeout" => Some("timeout.exe"),
        "choice" => Some("choice.exe"),
        "hostname" => Some("hostname.exe"),
        "whoami" => Some("whoami.exe"),
        "chcp" => Some("chcp.com"),
        // Relais PowerShell de Winlux (#1040, #1519) : sous Windows, le
        // dossier de powershell.exe est dans le PATH.
        "powershell" | "pwsh" => Some("powershell.exe"),
        _ => None,
    };
    let found = find_with_pathext(name);
    match (found, builtin) {
        // Un outil Linux du même nom (find, sort, more…) n'a pas les mêmes
        // options : l'outil de Winlux passe avant (#690).
        (Some(p), Some(b))
            if crate::launch::is_linux_program(&p) && !name.contains(['/', '\\']) =>
        {
            let _ = p;
            Some(Launch::Builtin(b))
        }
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
    // Une extension hors de %PATHEXT% fait partie du nom : `vc_redist.x86`
    // est cherché en `vc_redist.x86.exe`, comme le fait cmd (#1567).
    if has_pathext(name) {
        // find_program ne cherche que des .exe dans le dossier courant :
        // `t.cmd` ou `outil.com` y sont pris tels quels (#1568).
        if name.contains(['\\', '/', ':']) {
            return None;
        }
        let p = std::env::current_dir().ok()?.join(name);
        return p.is_file().then_some(p);
    }
    for ext in [".com", ".exe", ".bat", ".cmd"] {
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

/// Le nom finit-il par une extension de %PATHEXT% (.com, .exe, .bat, .cmd) ?
fn has_pathext(name: &str) -> bool {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|e| matches!(e.as_str(), "com" | "exe" | "bat" | "cmd"))
}

/// Interpréteur : l'état d'une session `cmd.exe`.
pub struct Shell {
    pub errorlevel: i32,
    pub echo: bool,
    /// Expansion retardée `!VAR!` active.
    pub delayed: bool,
    /// Dans un fichier de commandes : `setlocal` n'a d'effet que là, et
    /// `set /a` n'y affiche pas son résultat.
    pub in_batch: bool,
    /// Environnements gardés par `setlocal`, avec l'état de l'expansion
    /// retardée.
    locals: Vec<(Vec<(std::ffi::OsString, std::ffi::OsString)>, bool)>,
    /// Dossiers gardés par `pushd`.
    pub dir_stack: Vec<PathBuf>,
    /// Fichiers de commandes et sous-programmes en cours.
    frames: Vec<batch::Frame>,
    /// Saut demandé par `goto`, `exit /b`, ou fin d'un fichier remplacé
    /// par un autre ; les commandes restantes de la ligne sont abandonnées.
    control: Option<Control>,
}

/// Changement du cours d'un fichier de commandes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Control {
    Goto(String),
    ExitB(i32),
    EndFile,
}

/// Fin demandée par `exit`.
pub struct ExitRequest(pub i32);

/// Où va un descripteur standard d'une commande.
#[derive(Debug)]
pub enum Stream {
    /// Celui de cmd.exe lui-même (pour une commande interne : le `out`
    /// donné à `run_line`).
    Inherit,
    File(std::fs::File),
}

impl Stream {
    fn dup(&self, fd: i32) -> std::io::Result<Stream> {
        match self {
            Stream::File(f) => f.try_clone().map(Stream::File),
            Stream::Inherit => {
                // SAFETY: dup d'un descripteur standard ouvert.
                let n = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
                if n < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                use std::os::fd::FromRawFd;
                Ok(Stream::File(unsafe { std::fs::File::from_raw_fd(n) }))
            }
        }
    }

    fn stdio(&self) -> std::io::Result<std::process::Stdio> {
        Ok(match self {
            Stream::Inherit => std::process::Stdio::inherit(),
            Stream::File(f) => f.try_clone()?.into(),
        })
    }
}

/// Entrée, sortie et erreur d'une commande.
#[derive(Debug)]
pub struct Io {
    pub streams: [Stream; 3],
}

impl Io {
    pub fn inherit() -> Io {
        Io {
            streams: [Stream::Inherit, Stream::Inherit, Stream::Inherit],
        }
    }

    fn try_clone(&self) -> std::io::Result<Io> {
        Ok(Io {
            streams: [
                self.streams[0].dup(0)?,
                self.streams[1].dup(1)?,
                self.streams[2].dup(2)?,
            ],
        })
    }

    /// Hérite de tout, sauf ce qui est déjà un fichier (copié).
    fn child(&self) -> std::io::Result<Io> {
        let one = |i: usize| match &self.streams[i] {
            Stream::Inherit => Ok(Stream::Inherit),
            Stream::File(f) => f.try_clone().map(Stream::File),
        };
        Ok(Io {
            streams: [one(0)?, one(1)?, one(2)?],
        })
    }

    /// Applique les redirections, dans l'ordre écrit.
    fn redirect(&self, redirs: &[parse::Redir]) -> Result<Io, String> {
        let mut io = self.child().map_err(|e| e.to_string())?;
        for r in redirs {
            let fd = r.fd as usize;
            if fd > 2 {
                // Descripteurs 3 à 9 : pas de sens hors des fichiers de
                // commandes ; ignorés.
                continue;
            }
            let stream = match &r.kind {
                parse::RedirKind::Dup(src) => {
                    let src = *src as usize;
                    if src > 2 {
                        continue;
                    }
                    io.streams[src].dup(src as i32).map_err(|e| e.to_string())?
                }
                parse::RedirKind::Read(name) => Stream::File(
                    std::fs::File::open(redirect_path(name))
                        .map_err(|_| format!("{name} : fichier introuvable."))?,
                ),
                parse::RedirKind::Write(name) | parse::RedirKind::Append(name) => {
                    let append = matches!(r.kind, parse::RedirKind::Append(_));
                    let f = std::fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .append(append)
                        .truncate(!append)
                        .open(redirect_path(name))
                        .map_err(|e| format!("{name} : écriture impossible ({e})."))?;
                    Stream::File(f)
                }
            };
            io.streams[fd] = stream;
        }
        Ok(io)
    }
}

/// Fichier d'une redirection : `nul` (avec ou sans extension, dans
/// n'importe quel dossier) est le périphérique nul.
fn redirect_path(name: &str) -> PathBuf {
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let stem = base.split('.').next().unwrap_or(base);
    if stem.eq_ignore_ascii_case("nul") {
        return PathBuf::from("/dev/null");
    }
    if name.starts_with('/') {
        return PathBuf::from(name);
    }
    crate::paths::to_linux(name)
}

/// Commande lancée et pas encore attendue (tubes).
enum Running {
    Done(i32),
    Child {
        child: std::process::Child,
        linux: bool,
    },
}

impl Running {
    fn wait(self) -> i32 {
        match self {
            Running::Done(code) => code,
            Running::Child { mut child, linux } => {
                let pid = child.id();
                match child.wait() {
                    Ok(status) if status.code().is_some() => {
                        if linux {
                            status.code().unwrap_or(1)
                        } else {
                            crate::dlls::kernel32::child_exit_code(pid, status) as i32
                        }
                    }
                    Ok(status) => {
                        if !linux {
                            let _ = crate::dlls::kernel32::child_exit_code(pid, status);
                        }
                        128 + std::os::unix::process::ExitStatusExt::signal(&status).unwrap_or(0)
                    }
                    Err(_) => 1,
                }
            }
        }
    }
}

fn write_to(io: &Io, fd: usize, out: &mut dyn Write, text: &str) {
    match &io.streams[fd] {
        Stream::File(f) => {
            let mut f = f;
            let _ = f.write_all(text.as_bytes());
        }
        Stream::Inherit if fd == 2 => {
            let _ = std::io::stderr().write_all(text.as_bytes());
        }
        Stream::Inherit => {
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
    }
}

impl Shell {
    pub fn new(echo: bool) -> Self {
        Shell {
            errorlevel: 0,
            echo,
            delayed: false,
            in_batch: false,
            locals: Vec::new(),
            dir_stack: Vec::new(),
            frames: Vec::new(),
            control: None,
        }
    }

    /// `endlocal` : rend l'environnement gardé par le dernier `setlocal`.
    pub fn end_local(&mut self) {
        let Some((saved, delayed)) = self.locals.pop() else {
            return;
        };
        let keep: std::collections::HashSet<_> = saved.iter().map(|(k, _)| k.clone()).collect();
        for (k, _) in std::env::vars_os() {
            if !keep.contains(&k) {
                std::env::remove_var(&k);
            }
        }
        for (k, v) in saved {
            if std::env::var_os(&k).as_ref() != Some(&v) {
                std::env::set_var(&k, &v);
            }
        }
        self.delayed = delayed;
    }

    /// Commande `set` ; rend le code de sortie.
    fn set(&mut self, rest: &str, io: &Io, out: &mut dyn Write) -> i32 {
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("/a") {
            let expr = &rest[2..];
            let mut env = EnvVars;
            return match vars::evaluate(expr, &mut env) {
                Ok(value) => {
                    if !self.in_batch {
                        write_to(io, 1, out, &value.to_string());
                    }
                    0
                }
                Err(e) => {
                    write_to(io, 2, out, &format!("set /a : {}\n", e.message));
                    e.code
                }
            };
        }
        if lower.starts_with("/p") {
            let assignment = strip_set_quotes(rest[2..].trim_start());
            let Some((name, prompt)) = assignment.split_once('=') else {
                write_to(io, 2, out, "set /p : syntaxe NOM=invite attendue.\n");
                return 1;
            };
            write_to(io, 1, out, prompt);
            let Some(line) = read_line(&io.streams[0]) else {
                return 1;
            };
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                return 1;
            }
            set_env(name, line);
            return 0;
        }
        let assignment = strip_set_quotes(rest);
        match assignment.split_once('=') {
            None => {
                // `set` ou `set PRÉFIXE` : liste triée sans casse.
                let prefix = assignment.trim().to_ascii_lowercase();
                let mut list: Vec<(String, String)> = std::env::vars_os()
                    .map(|(k, v)| {
                        (
                            k.to_string_lossy().into_owned(),
                            v.to_string_lossy().into_owned(),
                        )
                    })
                    .filter(|(k, _)| {
                        !k.starts_with("WINLUX_") && k.to_ascii_lowercase().starts_with(&prefix)
                    })
                    .collect();
                if list.is_empty() {
                    write_to(
                        io,
                        2,
                        out,
                        &format!(
                            "Aucune variable d'environnement {} définie.\n",
                            assignment.trim()
                        ),
                    );
                    return 1;
                }
                list.sort_by_key(|(k, _)| k.to_ascii_lowercase());
                let text: String = list.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
                write_to(io, 1, out, &text);
                0
            }
            Some(("", _)) => {
                write_to(io, 2, out, "set : nom de variable attendu avant =.\n");
                1
            }
            Some((name, value)) => {
                set_env(name, value);
                0
            }
        }
    }

    /// Exécute un fichier de commandes ; rend son code.
    pub fn run_batch(
        &mut self,
        path: &Path,
        typed: &str,
        args: &str,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<i32, ExitRequest> {
        let lines = match batch::read_lines(path) {
            Ok(l) => l,
            Err(e) => {
                write_to(
                    io,
                    2,
                    out,
                    &format!("{typed} : lecture impossible ({e}).\n"),
                );
                return Ok(1);
            }
        };
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let mut params = vec![typed.to_string()];
        params.extend(batch::split_params(args));
        let frame = batch::Frame {
            lines: std::rc::Rc::new(lines),
            pc: 0,
            params,
            star: args.trim().to_string(),
            full0: crate::paths::to_windows(&abs),
            shifted: false,
            locals_at_start: self.locals.len(),
        };
        self.run_frame(frame, io, out)
    }

    /// Exécute un niveau (fichier ou sous-programme) jusqu'à sa fin,
    /// `goto :eof` ou `exit /b`.
    fn run_frame(
        &mut self,
        frame: batch::Frame,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<i32, ExitRequest> {
        if self.frames.len() >= 256 {
            write_to(
                io,
                2,
                out,
                "Trop d'appels imbriqués dans les fichiers de commandes.\n",
            );
            return Ok(1);
        }
        let locals_at_start = frame.locals_at_start;
        self.frames.push(frame);
        let result = self.frame_loop(io, out);
        self.frames.pop();
        while self.locals.len() > locals_at_start {
            self.end_local();
        }
        self.in_batch = !self.frames.is_empty();
        result.map(|()| self.errorlevel)
    }

    fn frame_loop(&mut self, io: &Io, out: &mut dyn Write) -> Result<(), ExitRequest> {
        self.in_batch = true;
        loop {
            let (line, next) = {
                let f = self.frames.last().expect("niveau en cours");
                if f.pc >= f.lines.len() {
                    return Ok(());
                }
                batch::logical_line(&f.lines, f.pc)
            };
            self.frames.last_mut().expect("niveau en cours").pc = next;
            if line.trim_start().starts_with(':') {
                continue;
            }
            let expanded = self.expand_batch_line(&line);
            if self.echo {
                let shown = expanded.trim();
                if !shown.is_empty() && !shown.starts_with('@') {
                    let cwd = std::env::current_dir()
                        .map(|d| crate::paths::to_windows(&d))
                        .unwrap_or_default();
                    write_to(io, 1, out, &format!("\n{cwd}>{shown}\n"));
                }
            }
            match parse::parse(&expanded) {
                Ok(node) => {
                    self.errorlevel = self.exec(&node, io, out)?;
                }
                Err(parse::SyntaxError(what)) => {
                    write_to(
                        io,
                        2,
                        out,
                        &format!("{what} : syntaxe de la commande incorrecte.\n"),
                    );
                    self.errorlevel = 255;
                    return Ok(());
                }
            }
            match self.control.take() {
                None => {}
                Some(Control::Goto(label)) => {
                    let l = label.trim_start_matches(':');
                    if l.eq_ignore_ascii_case("eof") {
                        return Ok(());
                    }
                    let f = self.frames.last_mut().expect("niveau en cours");
                    match batch::find_label(&f.lines, l, f.pc) {
                        Some(pc) => f.pc = pc,
                        None => {
                            write_to(io, 2, out, &format!("Étiquette introuvable : {l}\n"));
                            self.errorlevel = 1;
                            return Ok(());
                        }
                    }
                }
                Some(Control::ExitB(code)) => {
                    self.errorlevel = code;
                    return Ok(());
                }
                Some(Control::EndFile) => return Ok(()),
            }
        }
    }

    /// Expansion `%…%` d'une ligne du niveau en cours.
    fn expand_batch_line(&self, line: &str) -> String {
        let level = self.errorlevel;
        let Some(f) = self.frames.last() else {
            return expand_vars(line, &|n| env_lookup(n, level));
        };
        let param = |n: usize, mods: &str| -> String {
            let raw = f.params.get(n).cloned().unwrap_or_default();
            match mods {
                "" => raw,
                "~" => batch::modify(&raw, ""),
                m if n == 0 && !f.shifted => batch::modify(&f.full0, m),
                m => batch::modify(&raw, m),
            }
        };
        vars::expand_batch(line, &|n| env_lookup(n, level), &param, &f.star)
    }

    /// `call :étiquette …`, `call fichier.bat …` ou `call commande`.
    fn call(&mut self, rest: &str, io: &Io, out: &mut dyn Write) -> Result<i32, ExitRequest> {
        let rest = rest.trim();
        if let Some(label_text) = rest.strip_prefix(':') {
            let Some(parent) = self.frames.last() else {
                write_to(
                    io,
                    2,
                    out,
                    "call : une étiquette ne s'appelle que dans un fichier de commandes.\n",
                );
                return Ok(1);
            };
            let (label, args) = match label_text.find(char::is_whitespace) {
                Some(i) => (&label_text[..i], &label_text[i..]),
                None => (label_text, ""),
            };
            let Some(pc) = batch::find_label(&parent.lines, label, parent.pc) else {
                write_to(io, 2, out, &format!("Étiquette introuvable : {label}\n"));
                return Ok(1);
            };
            let mut params = vec![format!(":{label}")];
            params.extend(batch::split_params(args));
            let frame = batch::Frame {
                lines: parent.lines.clone(),
                pc,
                params,
                star: args.trim().to_string(),
                full0: parent.full0.clone(),
                shifted: false,
                locals_at_start: self.locals.len(),
            };
            return self.run_frame(frame, io, out);
        }
        // Seconde expansion des variables, propre à `call`.
        let text = self.expand_batch_line(rest);
        let (program, args) = split_first_word(&text);
        if let Some(Launch::Batch(path)) = resolve(&program) {
            return self.run_batch(&path, program.trim_matches('"'), args, io, out);
        }
        match parse::parse(&text) {
            Ok(node) => self.exec(&node, io, out),
            Err(parse::SyntaxError(what)) => {
                write_to(
                    io,
                    2,
                    out,
                    &format!("{what} : syntaxe de la commande incorrecte.\n"),
                );
                Ok(255)
            }
        }
    }

    /// Expansion retardée `!var!` au moment d'exécuter, si elle est active.
    fn late(&self, text: &str) -> String {
        if self.delayed && text.contains('!') {
            let level = self.errorlevel;
            vars::expand_delayed(text, &|n| env_lookup(n, level))
        } else {
            text.to_string()
        }
    }

    /// Condition d'un `if`.
    fn condition(&self, cond: &parse::Cond) -> bool {
        use parse::Cond;
        let cond = &match cond {
            Cond::Exist(p) => Cond::Exist(self.late(p)),
            Cond::Defined(n) => Cond::Defined(self.late(n)),
            Cond::Compare {
                left,
                op,
                right,
                ignore_case,
            } => Cond::Compare {
                left: self.late(left),
                op: op.clone(),
                right: self.late(right),
                ignore_case: *ignore_case,
            },
            other => other.clone(),
        };
        match cond {
            Cond::ErrorLevel(n) => self.errorlevel >= *n,
            Cond::CmdExtVersion(n) => 2 >= *n,
            Cond::Defined(name) => {
                std::env::vars_os().any(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name))
            }
            Cond::Exist(path) => {
                let p = path.trim_matches('"');
                if p.contains(['*', '?']) {
                    builtins::expand(p).iter().any(|f| f.exists())
                } else {
                    builtins::host(p).exists()
                }
            }
            Cond::Compare {
                left,
                op,
                right,
                ignore_case,
            } => {
                let (l, r) = if *ignore_case {
                    (left.to_lowercase(), right.to_lowercase())
                } else {
                    (left.clone(), right.clone())
                };
                if op == "==" {
                    return l == r;
                }
                let ord = match (
                    parse_number(l.trim_matches('"')),
                    parse_number(r.trim_matches('"')),
                ) {
                    (Some(a), Some(b)) => a.cmp(&b),
                    _ => l.cmp(&r),
                };
                use std::cmp::Ordering::*;
                match op.as_str() {
                    "equ" => ord == Equal,
                    "neq" => ord != Equal,
                    "lss" => ord == Less,
                    "leq" => ord != Greater,
                    "gtr" => ord == Greater,
                    _ => ord != Less,
                }
            }
        }
    }

    /// Boucle `for`.
    fn exec_for(
        &mut self,
        f: &parse::ForLoop,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<i32, ExitRequest> {
        let late;
        let f = if self.delayed && f.set.contains('!') {
            late = parse::ForLoop {
                set: self.late(&f.set),
                ..f.clone()
            };
            &late
        } else {
            f
        };
        let items = if f.kind == "f" {
            self.for_f_items(f, io, out)
        } else {
            batch::simple_items(f)
        };
        let items = match items {
            Ok(i) => i,
            Err(msg) => {
                write_to(io, 2, out, &format!("{msg}\n"));
                return Ok(1);
            }
        };
        let mut code = self.errorlevel;
        for item in items {
            let body = batch::substitute(&f.body, &item);
            match parse::parse(&body) {
                Ok(node) => {
                    code = self.exec(&node, io, out)?;
                    self.errorlevel = code;
                }
                Err(parse::SyntaxError(what)) => {
                    write_to(
                        io,
                        2,
                        out,
                        &format!("{what} : syntaxe de la commande incorrecte.\n"),
                    );
                    return Ok(255);
                }
            }
            if self.control.is_some() {
                break;
            }
        }
        Ok(code)
    }

    /// Tours d'une boucle `for /f`.
    fn for_f_items(
        &mut self,
        f: &parse::ForLoop,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<Vec<Vec<(char, String)>>, String> {
        let o = batch::parse_f_options(f.options.as_deref().unwrap_or(""))?;
        let text = match batch::f_source(&f.set, o.usebackq) {
            batch::FSource::Text(t) => t,
            batch::FSource::Files(files) => {
                let mut all = String::new();
                for file in files {
                    match std::fs::read(builtins::host(&file)) {
                        Ok(b) => {
                            all.push_str(&String::from_utf8_lossy(&b));
                            if !all.ends_with('\n') {
                                all.push('\n');
                            }
                        }
                        Err(_) => return Err(format!("{file} : fichier introuvable.")),
                    }
                }
                all
            }
            batch::FSource::Command(command) => {
                // Sortie d'une commande : exécutée par un interpréteur à
                // part, sa sortie standard dans un fichier temporaire.
                // Fichier privé (0600, créé sans suivre de lien existant),
                // retiré du dossier aussitôt ouvert : relu par sa poignée.
                let mut file = None;
                for attempt in 0..16u32 {
                    let tmp = std::env::temp_dir().join(format!(
                        "winlux-cmd-for-{}-{:x}-{attempt}",
                        std::process::id(),
                        vars::random_u32()
                    ));
                    use std::os::unix::fs::OpenOptionsExt;
                    if let Ok(f) = std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .create_new(true)
                        .mode(0o600)
                        .open(&tmp)
                    {
                        let _ = std::fs::remove_file(&tmp);
                        file = Some(f);
                        break;
                    }
                }
                let mut file =
                    file.ok_or_else(|| "for /f : fichier temporaire impossible.".to_string())?;
                let writer = file.try_clone().map_err(|e| e.to_string())?;
                let sub_io = Io {
                    streams: [
                        Stream::Inherit,
                        Stream::File(writer),
                        match &io.streams[2] {
                            Stream::File(f) => {
                                f.try_clone().map(Stream::File).unwrap_or(Stream::Inherit)
                            }
                            Stream::Inherit => Stream::Inherit,
                        },
                    ],
                };
                let mut sub = Shell::new(false);
                sub.delayed = self.delayed;
                let saved: Vec<_> = std::env::vars_os().collect();
                let _ = sub.run_line_io(&command, &sub_io, out);
                // Comme un processus à part : ses variables ne restent pas.
                let keep: std::collections::HashSet<_> =
                    saved.iter().map(|(k, _)| k.clone()).collect();
                for (k, _) in std::env::vars_os() {
                    if !keep.contains(&k) {
                        std::env::remove_var(&k);
                    }
                }
                for (k, v) in saved {
                    if std::env::var_os(&k).as_ref() != Some(&v) {
                        std::env::set_var(&k, &v);
                    }
                }
                drop(sub_io);
                use std::io::{Read, Seek};
                let mut b = Vec::new();
                let _ = file.seek(std::io::SeekFrom::Start(0));
                let _ = file.read_to_end(&mut b);
                String::from_utf8_lossy(&b).into_owned()
            }
        };
        let mut items = Vec::new();
        for line in text.lines().skip(o.skip) {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || o.eol.is_some_and(|c| line.starts_with(c)) {
                continue;
            }
            if let Some(v) = batch::f_tokens(line, &o, f.var) {
                items.push(v);
            }
        }
        Ok(items)
    }

    /// Une ligne de commande avec des entrées-sorties données.
    pub fn run_line_io(
        &mut self,
        line: &str,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<(), ExitRequest> {
        let level = self.errorlevel;
        let expanded = expand_vars(line, &|n| env_lookup(n, level));
        match parse::parse(&expanded) {
            Ok(node) => self.errorlevel = self.exec(&node, io, out)?,
            Err(parse::SyntaxError(what)) => {
                write_to(
                    io,
                    2,
                    out,
                    &format!("{what} : syntaxe de la commande incorrecte.\n"),
                );
                self.errorlevel = 255;
            }
        }
        Ok(())
    }

    /// Exécute une ligne ; `Err` quand elle demande de quitter.
    pub fn run_line(&mut self, line: &str, out: &mut dyn Write) -> Result<(), ExitRequest> {
        let level = self.errorlevel;
        let expanded = expand_vars(line, &|n| env_lookup(n, level));
        match parse::parse(&expanded) {
            Ok(node) => {
                self.errorlevel = self.exec(&node, &Io::inherit(), out)?;
            }
            Err(parse::SyntaxError(what)) => {
                eprintln!("{what} : syntaxe de la commande incorrecte.");
                self.errorlevel = 255;
            }
        }
        Ok(())
    }

    fn exec(
        &mut self,
        node: &parse::Node,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<i32, ExitRequest> {
        use parse::Node;
        match node {
            Node::Seq(a, b) => {
                self.errorlevel = self.exec(a, io, out)?;
                if self.control.is_some() {
                    return Ok(self.errorlevel);
                }
                self.exec(b, io, out)
            }
            Node::If {
                cond,
                not,
                then,
                otherwise,
            } => {
                if self.condition(cond) != *not {
                    self.exec(then, io, out)
                } else if let Some(o) = otherwise {
                    self.exec(o, io, out)
                } else {
                    Ok(self.errorlevel)
                }
            }
            Node::For(f) => self.exec_for(f, io, out),
            Node::And(a, b) => {
                let code = self.exec(a, io, out)?;
                self.errorlevel = code;
                if self.control.is_some() {
                    return Ok(code);
                }
                if code == 0 {
                    self.exec(b, io, out)
                } else {
                    Ok(code)
                }
            }
            Node::Or(a, b) => {
                let code = self.exec(a, io, out)?;
                self.errorlevel = code;
                if self.control.is_some() {
                    return Ok(code);
                }
                if code != 0 {
                    self.exec(b, io, out)
                } else {
                    Ok(code)
                }
            }
            Node::Pipe(..) => self.exec_pipe(node, io, out),
            _ => self.start(node, io, out).map(Running::wait),
        }
    }

    /// `a | b | c` : les commandes sont lancées de la dernière à la
    /// première, chacune écrivant dans le tube que lit la suivante, puis
    /// attendues ; le code est celui de la dernière.
    fn exec_pipe(
        &mut self,
        node: &parse::Node,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<i32, ExitRequest> {
        let mut stages = Vec::new();
        let mut cur = node;
        while let parse::Node::Pipe(a, b) = cur {
            stages.push(&**b);
            cur = a;
        }
        stages.push(cur);
        let count = stages.len();
        let mut stdout_for_next: Option<Stream> = None;
        let mut running = Vec::new();
        for (i, stage) in stages.into_iter().enumerate() {
            let Ok(mut stage_io) = io.child() else {
                return Ok(1);
            };
            if let Some(w) = stdout_for_next.take() {
                stage_io.streams[1] = w;
            }
            if i + 1 < count {
                match std::io::pipe() {
                    Ok((r, w)) => {
                        stage_io.streams[0] =
                            Stream::File(std::fs::File::from(std::os::fd::OwnedFd::from(r)));
                        stdout_for_next = Some(Stream::File(std::fs::File::from(
                            std::os::fd::OwnedFd::from(w),
                        )));
                    }
                    Err(e) => {
                        eprintln!("tube impossible ({e}).");
                        return Ok(1);
                    }
                }
            }
            let started = self.start(stage, &stage_io, out);
            drop(stage_io);
            running.push(started?);
        }
        let mut code = 0;
        for (i, r) in running.into_iter().enumerate() {
            let c = r.wait();
            if i == 0 {
                code = c;
            }
        }
        Ok(code)
    }

    /// Lance une commande simple ou un bloc ; un programme n'est pas
    /// attendu.
    fn start(
        &mut self,
        node: &parse::Node,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<Running, ExitRequest> {
        use parse::Node;
        match node {
            Node::Group { body, redirs } => {
                let io = match io.redirect(redirs) {
                    Ok(io) => io,
                    Err(msg) => {
                        eprintln!("{msg}");
                        return Ok(Running::Done(1));
                    }
                };
                self.exec(body, &io, out).map(Running::Done)
            }
            Node::Simple { text, redirs } => {
                let io = match io.redirect(redirs) {
                    Ok(io) => io,
                    Err(msg) => {
                        eprintln!("{msg}");
                        return Ok(Running::Done(1));
                    }
                };
                self.start_simple(text, &io, out)
            }
            other => {
                let io = io.try_clone().map_err(|_| ExitRequest(1))?;
                self.exec(other, &io, out).map(Running::Done)
            }
        }
    }

    fn start_simple(
        &mut self,
        text: &str,
        io: &Io,
        out: &mut dyn Write,
    ) -> Result<Running, ExitRequest> {
        let delayed;
        let text = if self.delayed && text.contains('!') {
            let level = self.errorlevel;
            delayed = vars::expand_delayed(text, &|n| env_lookup(n, level));
            delayed.as_str()
        } else {
            text
        };
        Ok(match classify(text) {
            Action::Set(rest) => Running::Done(self.set(&rest, io, out)),
            Action::Goto(rest) => {
                let label = rest.split_whitespace().next().unwrap_or("").to_string();
                if label.is_empty() || self.frames.is_empty() {
                    write_to(
                        io,
                        2,
                        out,
                        "goto : étiquette attendue, dans un fichier de commandes.\n",
                    );
                    return Ok(Running::Done(1));
                }
                self.control = Some(Control::Goto(label));
                Running::Done(self.errorlevel)
            }
            Action::Shift(rest) => {
                if let Some(f) = self.frames.last_mut() {
                    let n = rest
                        .trim()
                        .strip_prefix('/')
                        .and_then(|d| d.parse::<usize>().ok())
                        .filter(|n| *n <= 8)
                        .unwrap_or(0);
                    if f.params.len() > n {
                        f.params.remove(n);
                    }
                    f.shifted = true;
                }
                Running::Done(self.errorlevel)
            }
            Action::Call(rest) => Running::Done(self.call(&rest, io, out)?),
            Action::SetLocal(options) => {
                if self.in_batch {
                    self.locals
                        .push((std::env::vars_os().collect(), self.delayed));
                    for opt in options.split_whitespace() {
                        match opt.to_ascii_lowercase().as_str() {
                            "enabledelayedexpansion" => self.delayed = true,
                            "disabledelayedexpansion" => self.delayed = false,
                            _ => {}
                        }
                    }
                }
                Running::Done(0)
            }
            Action::EndLocal => {
                self.end_local();
                Running::Done(self.errorlevel)
            }
            Action::Nothing => Running::Done(self.errorlevel),
            Action::Echo(t) => {
                write_to(
                    io,
                    1,
                    out,
                    &format!("{}\n", t.trim_end_matches(['\r', '\n'])),
                );
                Running::Done(0)
            }
            Action::SetEcho(on) => {
                self.echo = on;
                Running::Done(0)
            }
            Action::EchoState => {
                let state = if self.echo { "on" } else { "off" };
                write_to(io, 1, out, &format!("ECHO is {state}.\n"));
                Running::Done(0)
            }
            Action::Exit { code, batch_only } => {
                let code = code.unwrap_or(self.errorlevel);
                if batch_only && !self.frames.is_empty() {
                    self.control = Some(Control::ExitB(code));
                    return Ok(Running::Done(code));
                }
                return Err(ExitRequest(code));
            }
            Action::Run { program, args } => {
                if let Some((name, rest)) = builtins::split(text) {
                    return Ok(Running::Done(builtins::run(self, &name, rest, io, out)));
                }
                if let Some(Launch::Batch(path)) = resolve(&program) {
                    // Sans `call`, le fichier appelé remplace celui en cours.
                    let inside = !self.frames.is_empty();
                    let code = self.run_batch(&path, program.trim_matches('"'), &args, io, out)?;
                    if inside {
                        self.control = Some(Control::EndFile);
                    }
                    return Ok(Running::Done(code));
                }
                let _ = out.flush();
                start_program(&program, &args, io)
            }
        })
    }
}

/// `set "NOM=valeur" reste` : ce qui est entre le premier guillemet et le
/// dernier.
fn strip_set_quotes(rest: &str) -> &str {
    let t = rest.trim_start();
    if let Some(inner) = t.strip_prefix('"') {
        if let Some(end) = inner.rfind('"') {
            return &inner[..end];
        }
        return inner;
    }
    rest
}

/// Pose (ou retire, valeur vide) une variable. Le nom est sans casse,
/// comme sous Windows : une variable existante garde l'écriture de son nom
/// (`set path=…` modifie `PATH`).
fn set_env(name: &str, value: &str) {
    let existing: Vec<_> = std::env::vars_os()
        .map(|(k, _)| k)
        .filter(|k| k.to_string_lossy().eq_ignore_ascii_case(name))
        .collect();
    let keep = existing.first().cloned();
    for k in &existing {
        std::env::remove_var(k);
    }
    if value.is_empty() || name.contains('\0') {
        return;
    }
    match keep {
        Some(k) => std::env::set_var(k, value),
        None => std::env::set_var(name, value),
    }
}

/// Une ligne de l'entrée, octet par octet pour ne rien prendre de plus.
fn read_line(stream: &Stream) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    let read = |b: &mut [u8]| -> std::io::Result<usize> {
        match stream {
            Stream::File(f) => {
                let mut f = f;
                f.read(b)
            }
            Stream::Inherit => std::io::stdin().read(b),
        }
    };
    loop {
        match read(&mut byte) {
            Ok(1) => {
                if byte[0] == b'\n' {
                    break;
                }
                bytes.push(byte[0]);
            }
            _ if bytes.is_empty() => return None,
            _ => break,
        }
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Variables de `set /a` : l'environnement du processus.
struct EnvVars;

impl vars::ArithVars for EnvVars {
    fn get(&self, name: &str) -> Option<String> {
        env_lookup(name, 0).filter(|_| {
            std::env::vars_os().any(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name))
        })
    }
    fn set(&mut self, name: &str, value: i32) {
        set_env(name, &value.to_string());
    }
}

/// Lance un programme sans l'attendre.
fn start_program(program: &str, args: &str, io: &Io) -> Running {
    let shown = program.trim_matches('"');
    let Some(target) = resolve(program) else {
        write_to(
            io,
            2,
            &mut std::io::sink(),
            &format!("'{shown}' : commande, programme ou fichier de commandes inconnu.\n"),
        );
        return Running::Done(NOT_FOUND);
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
            // Chemin absolu du témoin de l'outil, pour qu'un programme du
            // même nom dans le dossier courant ne passe pas avant (#1562).
            match crate::paths::powershell_stub().filter(|_| *name == "powershell.exe") {
                Some(stub) => c.arg(stub),
                None => c.arg(crate::paths::builtin_tool_path(name)),
            };
            c.args(&argv);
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
                format!("{program} {}", args.trim_start()).trim_end(),
            );
            c
        }
        Launch::Batch(p) => {
            // Dans un tube ou par `start` : un cmd.exe à part l'exécute.
            let win = crate::paths::to_windows(p);
            let tail = if args.trim().is_empty() {
                format!("/c \"\"{win}\"\"")
            } else {
                format!("/c \"\"{win}\" {}\"", args.trim())
            };
            let mut c = Command::new(runtime());
            c.arg("cmd.exe");
            c.env("WINLUX_COMMAND_LINE", format!("cmd.exe {tail}"));
            c
        }
    };
    for (i, s) in io.streams.iter().enumerate() {
        let Ok(stdio) = s.stdio() else {
            return Running::Done(1);
        };
        match i {
            0 => cmd.stdin(stdio),
            1 => cmd.stdout(stdio),
            _ => cmd.stderr(stdio),
        };
    }
    // Code complet d'un programme Windows (3010, 1602…), que le statut
    // Linux tronque à 8 bits (#2267).
    let linux = matches!(target, Launch::Linux(_));
    let code_file = if linux {
        None
    } else {
        crate::dlls::kernel32::exit_code_channel(&mut cmd)
    };
    match cmd.spawn() {
        Ok(child) => {
            crate::dlls::kernel32::remember_code_file(child.id(), code_file);
            Running::Child { child, linux }
        }
        Err(e) => {
            write_to(
                io,
                2,
                &mut std::io::sink(),
                &format!("'{shown}' : lancement impossible ({e}).\n"),
            );
            Running::Done(NOT_FOUND)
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
pub(crate) fn split_program_word(line: &str) -> (&str, &str) {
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
    shell.delayed = opts.delayed;
    let stdout = std::io::stdout();
    if opts.mode != Mode::Interactive && !opts.command.trim().is_empty() {
        if let Err(ExitRequest(code)) = shell.run_line(&opts.command, &mut stdout.lock()) {
            return code;
        }
    }
    if opts.mode == Mode::RunAndExit {
        return shell.errorlevel;
    }
    // `/k` ou sans option : invite interactive (partie 6, #688).
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let tty = unsafe { libc::isatty(0) } == 1;
    if tty {
        prompt::keep_alive_on_interrupt();
    }
    interactive(
        &mut shell,
        &mut input,
        &mut stdout.lock(),
        opts.mode == Mode::Interactive,
        tty,
    )
}

/// Boucle de l'invite : lit les commandes jusqu'à la fin de l'entrée ou
/// `exit`. Sur un terminal, celui-ci affiche la frappe ; sur une entrée
/// redirigée, la commande lue suit l'invite, pour qu'un journal montre ce
/// qui a tourné.
pub fn interactive(
    shell: &mut Shell,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    banner: bool,
    tty: bool,
) -> i32 {
    if banner {
        let _ = write!(out, "{}", prompt::BANNER);
    }
    let mut line = String::new();
    loop {
        if shell.echo {
            let cwd = std::env::current_dir()
                .map(|d| crate::paths::to_windows(&d))
                .unwrap_or_default();
            let spec = std::env::var("PROMPT")
                .ok()
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| prompt::DEFAULT.to_string());
            let _ = write!(
                out,
                "\n{}",
                prompt::render(&spec, &cwd, shell.dir_stack.len())
            );
            let _ = out.flush();
        }
        let mut text = String::new();
        loop {
            line.clear();
            match input.read_line(&mut line) {
                Ok(0) | Err(_) if text.is_empty() => {
                    if shell.echo && tty {
                        let _ = writeln!(out);
                    }
                    return shell.errorlevel;
                }
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if shell.echo && !tty {
                let _ = writeln!(out, "{}", line.trim_end_matches(['\r', '\n']));
            }
            text.push_str(&line);
            match prompt::needs_more(&text) {
                Some(kept) => {
                    text = kept;
                    let _ = write!(out, "{}", prompt::MORE);
                    let _ = out.flush();
                }
                None => break,
            }
        }
        let text = text.trim_end_matches(['\r', '\n']);
        if let Err(ExitRequest(code)) = shell.run_line(text, out) {
            return code;
        }
    }
}

#[cfg(test)]
mod tests;
