//! Commandes internes de `cmd.exe` (partie 4, #679), d'après la
//! documentation publique des commandes Windows. Les textes affichés sont
//! écrits pour Winlux.

use super::{set_env, write_to, Io, Shell, Stream};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Noms des commandes internes de cette partie.
pub const NAMES: &[&str] = &[
    "cd", "chdir", "dir", "copy", "move", "del", "erase", "ren", "rename", "md", "mkdir", "rd",
    "rmdir", "type", "cls", "ver", "vol", "path", "title", "pushd", "popd", "pause", "prompt",
    "start", "date", "time", "color", "mklink", "verify", "break", "assoc", "ftype",
];

/// Nom de commande interne au début d'une ligne (`cd..` et `cd\` compris) ;
/// rend le nom et le reste.
pub fn split(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start();
    let end = line
        .find(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | ',' | ';' | '='))
        .unwrap_or(line.len());
    let word = line[..end].to_ascii_lowercase();
    if NAMES.contains(&word.as_str()) {
        return Some((word, &line[end..]));
    }
    // `cd..`, `cd\`, `md\x`, `type.\f` : le nom collé à un chemin.
    for name in ["cd", "chdir", "md", "mkdir", "rd", "rmdir", "dir", "type"] {
        if word.len() > name.len()
            && word.starts_with(name)
            && matches!(word.as_bytes()[name.len()], b'.' | b'\\')
        {
            return Some((name.to_string(), &line[name.len()..]));
        }
    }
    None
}

/// Mots des arguments, guillemets retirés ; les options (`/x`, `/a:d`)
/// à part.
struct Args {
    words: Vec<String>,
    switches: Vec<String>,
}

impl Args {
    fn parse(rest: &str) -> Args {
        let mut words = Vec::new();
        let mut switches = Vec::new();
        let mut cur = String::new();
        let mut quoted = false;
        let mut had_quote = false;
        let mut push = |cur: &mut String, had_quote: &mut bool| {
            if cur.is_empty() && !*had_quote {
                return;
            }
            let w = std::mem::take(cur);
            if !*had_quote && is_switch(&w) {
                switches.extend(split_switches(&w));
            } else {
                words.push(w);
            }
            *had_quote = false;
        };
        for c in rest.chars() {
            match c {
                '"' => {
                    quoted = !quoted;
                    had_quote = true;
                }
                c if !quoted && (c.is_whitespace() || c == ',' || c == ';') => {
                    push(&mut cur, &mut had_quote)
                }
                '/' if !quoted
                    && !cur.is_empty()
                    && !cur.contains('/')
                    && !cur.starts_with('/') =>
                {
                    // `dir C:\x/b` : option collée à un mot.
                    push(&mut cur, &mut had_quote);
                    cur.push('/');
                }
                c => cur.push(c),
            }
        }
        push(&mut cur, &mut had_quote);
        Args { words, switches }
    }

    fn has(&self, s: &str) -> bool {
        self.switches
            .iter()
            .any(|x| x == s || x.starts_with(&format!("{s}:")))
    }
}

fn is_switch(w: &str) -> bool {
    w.starts_with('/')
        && w.len() >= 2
        && w.len() <= 8
        && w[1..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '?' | '/'))
        && !Path::new(w).exists()
}

/// `/q/s` donne `q` et `s`, en minuscules et sans la barre.
fn split_switches(w: &str) -> Vec<String> {
    w.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect()
}

/// Chemin de l'hôte pour un nom écrit dans la commande.
pub fn host(arg: &str) -> PathBuf {
    let a = arg.trim();
    if a.starts_with('/') {
        return PathBuf::from(a);
    }
    let absolute = a.starts_with('\\') || (a.len() >= 2 && a.as_bytes()[1] == b':');
    if absolute {
        return crate::paths::to_linux(a);
    }
    PathBuf::from(a.replace('\\', "/"))
}

/// Chemin Windows d'un chemin de l'hôte, pour l'affichage.
fn shown(p: &Path) -> String {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|d| d.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    crate::paths::to_windows(&normalize(&abs))
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// `*` et `?` sans casse ; `*.*` vaut `*`.
pub fn wildcard_match(pattern: &str, name: &str) -> bool {
    let pattern = if pattern == "*.*" { "*" } else { pattern };
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ni < n.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ni;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && (p[pi] == '*' || (p[pi] == '.' && pi + 1 == p.len())) {
        pi += 1;
    }
    pi == p.len()
}

fn has_wildcard(s: &str) -> bool {
    s.contains(['*', '?'])
}

/// Fichiers désignés par un argument (avec jokers sur le dernier élément).
pub fn expand(arg: &str) -> Vec<PathBuf> {
    let path = host(arg);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !has_wildcard(&name) {
        return vec![path];
    }
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| wildcard_match(&name, &e.file_name().to_string_lossy()))
        .map(|e| {
            if dir == Path::new(".") && path.parent().is_none_or(|p| p.as_os_str().is_empty()) {
                PathBuf::from(e.file_name())
            } else {
                e.path()
            }
        })
        .collect();
    found.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    found
}

fn err(io: &Io, out: &mut dyn Write, text: &str) {
    write_to(io, 2, out, &format!("{text}\n"));
}

fn print(io: &Io, out: &mut dyn Write, text: &str) {
    write_to(io, 1, out, text);
}

/// Exécute une commande interne ; rend son code.
pub fn run(sh: &mut Shell, name: &str, rest: &str, io: &Io, out: &mut dyn Write) -> i32 {
    let args = Args::parse(rest);
    if args.has("?") {
        print(
            io,
            out,
            &format!("{name} : commande interne de cmd.exe de Winlux.\n"),
        );
        return 0;
    }
    match name {
        "cd" | "chdir" => cd(rest, io, out),
        "dir" => dir(&args, io, out),
        "copy" => copy(&args, io, out),
        "move" => move_(&args, io, out),
        "del" | "erase" => del(&args, io, out),
        "ren" | "rename" => ren(&args, io, out),
        "md" | "mkdir" => md(&args, io, out),
        "rd" | "rmdir" => rd(&args, io, out),
        "type" => type_(&args, io, out),
        "cls" => {
            let tty = matches!(io.streams[1], Stream::Inherit) && unsafe { libc::isatty(1) } == 1;
            print(io, out, if tty { "\x1b[H\x1b[2J\x1b[3J" } else { "\x0c" });
            0
        }
        "ver" => {
            print(io, out, "\nWinlux cmd.exe [Version 10.0.19045]\n");
            0
        }
        "vol" => {
            print(
                io,
                out,
                " Le lecteur C: n'a pas de nom.\n Numéro de série : 574C-5558\n",
            );
            0
        }
        "path" => path(rest, io, out),
        "start" => start(rest, io, out),
        "date" | "time" => {
            let value = super::vars::dynamic(&name.to_ascii_uppercase(), 0).unwrap_or_default();
            if args.has("t") {
                // `/t` : sans les secondes pour l'heure.
                let shown = if name == "time" {
                    time_short(&value)
                } else {
                    value
                };
                print(io, out, &format!("{shown}\n"));
                0
            } else if args.words.is_empty() {
                let label = if name == "date" { "Date" } else { "Heure" };
                print(io, out, &format!("{label} actuelle : {value}\n"));
                0
            } else {
                write_to(
                    io,
                    2,
                    out,
                    &format!("{name} : l'horloge du système ne se règle pas depuis Winlux.\n"),
                );
                1
            }
        }
        "color" => color(rest, io, out),
        "mklink" => mklink(&args, io, out),
        "verify" | "break" => {
            match args
                .words
                .first()
                .map(|w| w.to_ascii_lowercase())
                .as_deref()
            {
                None if name == "verify" => print(io, out, "VERIFY est désactivé.\n"),
                None | Some("on") | Some("off") => {}
                Some(_) => {
                    write_to(io, 2, out, &format!("{name} : ON ou OFF attendu.\n"));
                    return 1;
                }
            }
            0
        }
        "assoc" | "ftype" => {
            // Les associations de fichiers de Winlux sont celles du bureau
            // Linux : rien à lister ni à changer ici.
            if let Some(w) = args.words.first() {
                if !rest.contains('=') {
                    write_to(
                        io,
                        2,
                        out,
                        &format!("{name} : aucune association pour {w}.\n"),
                    );
                    return 1;
                }
            }
            0
        }
        "prompt" => {
            // `prompt` seul : invite par défaut ; sinon le texte devient
            // %PROMPT% (#688).
            let text = rest.trim();
            if text.is_empty() {
                std::env::remove_var("PROMPT");
            } else {
                std::env::set_var("PROMPT", text);
            }
            0
        }
        "title" => {
            let tty = matches!(io.streams[1], Stream::Inherit) && unsafe { libc::isatty(1) } == 1;
            if tty {
                print(io, out, &format!("\x1b]0;{}\x07", rest.trim()));
            }
            0
        }
        "pushd" => {
            let target = rest.trim().trim_matches('"');
            if target.is_empty() {
                let list: String = sh
                    .dir_stack
                    .iter()
                    .rev()
                    .map(|d| format!("{}\n", shown(d)))
                    .collect();
                print(io, out, &list);
                return 0;
            }
            let Ok(cur) = std::env::current_dir() else {
                return 1;
            };
            match std::env::set_current_dir(host(target)) {
                Ok(()) => {
                    sh.dir_stack.push(cur);
                    0
                }
                Err(_) => {
                    err(io, out, &format!("{target} : dossier introuvable."));
                    1
                }
            }
        }
        "popd" => {
            if let Some(d) = sh.dir_stack.pop() {
                let _ = std::env::set_current_dir(d);
            }
            0
        }
        "pause" => {
            print(io, out, "Appuyez sur Entrée pour continuer . . . ");
            let _ = super::read_line(&io.streams[0]);
            print(io, out, "\n");
            0
        }
        _ => 1,
    }
}

fn cd(rest: &str, io: &Io, out: &mut dyn Write) -> i32 {
    let mut target = rest.trim();
    if target.len() >= 2 && target[..2].eq_ignore_ascii_case("/d") {
        target = target[2..].trim_start();
    }
    let target = target.trim_matches('"').trim_end();
    if target.is_empty() {
        let cwd = std::env::current_dir()
            .map(|d| shown(&d))
            .unwrap_or_default();
        print(io, out, &format!("{cwd}\n"));
        return 0;
    }
    // `cd C:` seul : affiche le dossier courant du lecteur.
    if target.len() == 2 && target.ends_with(':') {
        let cwd = std::env::current_dir()
            .map(|d| shown(&d))
            .unwrap_or_default();
        print(io, out, &format!("{cwd}\n"));
        return 0;
    }
    match std::env::set_current_dir(host(target)) {
        Ok(()) => 0,
        Err(_) => {
            err(io, out, &format!("{target} : chemin introuvable."));
            1
        }
    }
}

fn modified(meta: &std::fs::Metadata) -> String {
    // Secondes signées : un fichier d'avant 1970 garde sa date (#719) ;
    // `duration_since(UNIX_EPOCH)` échouait et donnait 1970.
    let secs = std::os::unix::fs::MetadataExt::mtime(meta) as libc::time_t;
    // SAFETY: localtime_r écrit dans une structure locale.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02}  {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Filtre `/a` : `d` dossiers, `-d` fichiers, `h` cachés ; sans `/a`, les
/// cachés sont omis.
fn attr_filter(args: &Args) -> impl Fn(&str, bool) -> bool {
    let spec = args
        .switches
        .iter()
        .find(|s| s.starts_with('a'))
        .map(|s| s[1..].trim_start_matches(':').to_string());
    move |name: &str, is_dir: bool| match &spec {
        None => !hidden(name),
        Some(s) if s.is_empty() => true,
        Some(s) => {
            let mut ok = true;
            let mut neg = false;
            for c in s.chars() {
                match c {
                    '-' => {
                        neg = true;
                        continue;
                    }
                    'd' => ok &= is_dir != neg,
                    'h' => ok &= hidden(name) != neg,
                    _ => {}
                }
                neg = false;
            }
            ok
        }
    }
}

fn dir(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    let bare = args.has("b");
    let recurse = args.has("s");
    let keep = attr_filter(args);
    let targets: Vec<String> = if args.words.is_empty() {
        vec!["*".into()]
    } else {
        args.words.clone()
    };
    let mut total_files = 0u64;
    let mut total_bytes = 0u64;
    let mut any = false;
    for t in &targets {
        let p = host(t);
        let (dir, pattern) = if p.is_dir() {
            (p.clone(), "*".to_string())
        } else {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "*".into());
            let parent = p
                .parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            (parent, name)
        };
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            let mut entries: Vec<_> = std::fs::read_dir(&d)
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
            let mut lines = String::new();
            let (mut files, mut bytes) = (0u64, 0u64);
            for e in &entries {
                let name = e.file_name().to_string_lossy().into_owned();
                let Ok(meta) = std::fs::metadata(e.path()) else {
                    continue;
                };
                let is_dir = meta.is_dir();
                if recurse && is_dir && !hidden(&name) {
                    stack.push(e.path());
                }
                if !wildcard_match(&pattern, &name) || !keep(&name, is_dir) {
                    continue;
                }
                any = true;
                if bare {
                    lines.push_str(&if recurse {
                        shown(&e.path())
                    } else {
                        name.clone()
                    });
                    lines.push('\n');
                } else if is_dir {
                    lines.push_str(&format!("{}    <DOSSIER>       {name}\n", modified(&meta)));
                } else {
                    files += 1;
                    bytes += meta.len();
                    lines.push_str(&format!("{} {:>16} {name}\n", modified(&meta), meta.len()));
                }
            }
            if lines.is_empty() {
                continue;
            }
            if bare {
                print(io, out, &lines);
            } else {
                print(io, out, &format!("\n Contenu de {}\n\n{lines}", shown(&d)));
                print(
                    io,
                    out,
                    &format!("{files:>16} fichier(s) {bytes:>16} octets\n"),
                );
                total_files += files;
                total_bytes += bytes;
            }
        }
    }
    if !any {
        err(io, out, "Aucun fichier ne correspond.");
        return 1;
    }
    if !bare && recurse {
        print(
            io,
            out,
            &format!("\n     Total :\n{total_files:>16} fichier(s) {total_bytes:>16} octets\n"),
        );
    }
    0
}

/// Destination d'une copie ou d'un déplacement : dans le dossier, ou ce
/// nom.
fn dest_for(src: &Path, dest: &Path, many: bool) -> PathBuf {
    if dest.is_dir() || many {
        dest.join(src.file_name().unwrap_or_default())
    } else {
        dest.to_path_buf()
    }
}

fn copy(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    let mut words = args.words.clone();
    // `copy a+b dest` : concaténation.
    let joined = words.iter().any(|w| w.contains('+'));
    if words.is_empty() {
        err(io, out, "copy : fichier source attendu.");
        return 1;
    }
    let dest_word = if words.len() > 1 { words.pop() } else { None };
    let sources: Vec<PathBuf> = words
        .iter()
        .flat_map(|w| {
            w.split('+')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .flat_map(|w| expand(&w))
        .filter(|p| p.is_file())
        .collect();
    if sources.is_empty() {
        err(io, out, "Fichier source introuvable.");
        return 1;
    }
    let dest = dest_word
        .map(|w| host(&w))
        .unwrap_or_else(|| PathBuf::from("."));
    if joined && !dest.is_dir() {
        let mut data = Vec::new();
        for s in &sources {
            match std::fs::read(s) {
                Ok(d) => data.extend(d),
                Err(e) => {
                    err(
                        io,
                        out,
                        &format!("{} : lecture impossible ({e}).", shown(s)),
                    );
                    return 1;
                }
            }
        }
        if let Err(e) = std::fs::write(&dest, data) {
            err(
                io,
                out,
                &format!("{} : écriture impossible ({e}).", shown(&dest)),
            );
            return 1;
        }
        print(io, out, "        1 fichier(s) copié(s).\n");
        return 0;
    }
    let many = sources.len() > 1 && dest.is_dir();
    let mut n = 0;
    for s in &sources {
        let d = dest_for(s, &dest, many);
        if same_file(s, &d) {
            err(
                io,
                out,
                &format!(
                    "{} : un fichier ne peut pas être copié sur lui-même.",
                    shown(s)
                ),
            );
            continue;
        }
        match std::fs::copy(s, &d) {
            Ok(_) => n += 1,
            Err(e) => err(io, out, &format!("{} : copie impossible ({e}).", shown(s))),
        }
    }
    print(io, out, &format!("{n:>9} fichier(s) copié(s).\n"));
    i32::from(n == 0)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn move_(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    if args.words.len() < 2 {
        err(io, out, "move : source et destination attendues.");
        return 1;
    }
    let dest = host(args.words.last().unwrap());
    let sources: Vec<PathBuf> = args.words[..args.words.len() - 1]
        .iter()
        .flat_map(|w| expand(w))
        .filter(|p| p.symlink_metadata().is_ok())
        .collect();
    if sources.is_empty() {
        err(io, out, "Fichier source introuvable.");
        return 1;
    }
    let many = sources.len() > 1;
    let mut n = 0;
    for s in &sources {
        let d = dest_for(s, &dest, many);
        let moved = std::fs::rename(s, &d).or_else(|e| {
            // Autre système de fichiers : copie puis suppression.
            if s.is_file() {
                std::fs::copy(s, &d).and_then(|_| std::fs::remove_file(s))
            } else {
                Err(e)
            }
        });
        match moved {
            Ok(()) => n += 1,
            Err(e) => err(
                io,
                out,
                &format!("{} : déplacement impossible ({e}).", shown(s)),
            ),
        }
    }
    print(io, out, &format!("{n:>9} fichier(s) déplacé(s).\n"));
    i32::from(n == 0)
}

fn confirm(io: &Io, out: &mut dyn Write, question: &str) -> bool {
    print(io, out, &format!("{question} (O/N) ? "));
    let answer = super::read_line(&io.streams[0]).unwrap_or_default();
    matches!(answer.trim().chars().next(), Some('o' | 'O' | 'y' | 'Y'))
}

fn del(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    if args.words.is_empty() {
        err(io, out, "del : fichier attendu.");
        return 1;
    }
    let quiet = args.has("q");
    let recurse = args.has("s");
    let mut code = 0;
    for w in &args.words {
        let p = host(w);
        let (dir, pattern) = if p.is_dir() {
            if !quiet
                && !confirm(
                    io,
                    out,
                    &format!(
                        "{}\\*, tous les fichiers du dossier seront supprimés",
                        shown(&p)
                    ),
                )
            {
                continue;
            }
            (p.clone(), "*".to_string())
        } else {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parent = p
                .parent()
                .filter(|d| !d.as_os_str().is_empty())
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            (parent, name)
        };
        if !has_wildcard(&pattern) && !p.is_dir() && !recurse {
            if !p.exists() {
                err(io, out, &format!("{w} : fichier introuvable."));
                code = 1;
                continue;
            }
            if let Err(e) = std::fs::remove_file(&p) {
                err(io, out, &format!("{w} : suppression impossible ({e})."));
                code = 1;
            }
            continue;
        }
        let mut stack = vec![dir];
        let mut any = false;
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let path = e.path();
                let is_dir = path.is_dir();
                if is_dir {
                    if recurse {
                        stack.push(path);
                    }
                    continue;
                }
                if wildcard_match(&pattern, &e.file_name().to_string_lossy()) {
                    any = true;
                    if let Err(er) = std::fs::remove_file(&path) {
                        err(
                            io,
                            out,
                            &format!("{} : suppression impossible ({er}).", shown(&path)),
                        );
                        code = 1;
                    } else if recurse {
                        print(io, out, &format!("Fichier supprimé - {}\n", shown(&path)));
                    }
                }
            }
        }
        if !any && !p.is_dir() {
            err(io, out, &format!("{w} : fichier introuvable."));
            code = 1;
        }
    }
    code
}

/// Nom donné par un modèle de `ren` (`*.bak`, `?b*`) à un nom existant.
pub fn rename_with(pattern: &str, name: &str) -> String {
    if !has_wildcard(pattern) {
        return pattern.to_string();
    }
    // Cas courant : `*.ext` remplace l'extension, `nom.*` le nom.
    let (stem, ext) = match name.rfind('.') {
        Some(i) => (&name[..i], Some(&name[i + 1..])),
        None => (name, None),
    };
    let (pstem, pext) = match pattern.rfind('.') {
        Some(i) => (&pattern[..i], Some(&pattern[i + 1..])),
        None => (pattern, None),
    };
    let part = |p: &str, src: &str| -> String {
        if p == "*" {
            return src.to_string();
        }
        let mut out = String::new();
        let mut chars = src.chars();
        for c in p.chars() {
            match c {
                '?' => {
                    if let Some(s) = chars.next() {
                        out.push(s);
                    }
                }
                '*' => {
                    out.extend(chars.by_ref());
                }
                c => {
                    out.push(c);
                    chars.next();
                }
            }
        }
        out
    };
    let new_stem = part(pstem, stem);
    match pext {
        Some(pe) => {
            let e = part(pe, ext.unwrap_or(""));
            if e.is_empty() {
                new_stem
            } else {
                format!("{new_stem}.{e}")
            }
        }
        None => new_stem,
    }
}

fn ren(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    if args.words.len() != 2 {
        err(io, out, "ren : ancien nom et nouveau nom attendus.");
        return 1;
    }
    let new = &args.words[1];
    if new.contains(['\\', '/']) {
        err(
            io,
            out,
            "ren : le nouveau nom ne peut pas contenir de dossier.",
        );
        return 1;
    }
    let sources: Vec<PathBuf> = expand(&args.words[0])
        .into_iter()
        .filter(|p| p.symlink_metadata().is_ok())
        .collect();
    if sources.is_empty() {
        err(io, out, "Fichier introuvable.");
        return 1;
    }
    let mut code = 0;
    for s in sources {
        let name = s
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = s.with_file_name(rename_with(new, &name));
        if target.exists() && !same_file(&s, &target) {
            err(
                io,
                out,
                &format!("{} : un fichier de ce nom existe déjà.", shown(&target)),
            );
            code = 1;
            continue;
        }
        if let Err(e) = std::fs::rename(&s, &target) {
            err(
                io,
                out,
                &format!("{} : renommage impossible ({e}).", shown(&s)),
            );
            code = 1;
        }
    }
    code
}

fn md(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    if args.words.is_empty() {
        err(io, out, "md : nom de dossier attendu.");
        return 1;
    }
    let mut code = 0;
    for w in &args.words {
        let p = host(w);
        if p.exists() {
            err(io, out, &format!("{w} : existe déjà."));
            code = 1;
        } else if let Err(e) = std::fs::create_dir_all(&p) {
            err(io, out, &format!("{w} : création impossible ({e})."));
            code = 1;
        }
    }
    code
}

fn rd(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    if args.words.is_empty() {
        err(io, out, "rd : nom de dossier attendu.");
        return 1;
    }
    let mut code = 0;
    for w in &args.words {
        let p = host(w);
        if !p.is_dir() {
            err(io, out, &format!("{w} : dossier introuvable."));
            code = 1;
            continue;
        }
        let result = if args.has("s") {
            if !args.has("q")
                && !confirm(
                    io,
                    out,
                    &format!("{}, le dossier et son contenu seront supprimés", shown(&p)),
                )
            {
                continue;
            }
            std::fs::remove_dir_all(&p)
        } else {
            std::fs::remove_dir(&p)
        };
        if let Err(e) = result {
            let why = if e.raw_os_error() == Some(libc::ENOTEMPTY) {
                "le dossier n'est pas vide".to_string()
            } else {
                e.to_string()
            };
            err(io, out, &format!("{w} : suppression impossible ({why})."));
            code = 1;
        }
    }
    code
}

fn type_(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    if args.words.is_empty() {
        err(io, out, "type : fichier attendu.");
        return 1;
    }
    let files: Vec<PathBuf> = args.words.iter().flat_map(|w| expand(w)).collect();
    let many = files.len() > 1;
    let mut code = 0;
    for f in files {
        match std::fs::read(&f) {
            Ok(data) => {
                if many {
                    err(io, out, &format!("\n{}\n\n", shown(&f)));
                }
                match &io.streams[1] {
                    Stream::File(file) => {
                        let mut file = file;
                        let _ = file.write_all(&data);
                    }
                    Stream::Inherit => {
                        let _ = out.write_all(&data);
                        let _ = out.flush();
                    }
                }
            }
            Err(_) => {
                err(io, out, &format!("{} : fichier introuvable.", shown(&f)));
                code = 1;
            }
        }
    }
    code
}

fn path(rest: &str, io: &Io, out: &mut dyn Write) -> i32 {
    let value = rest.trim();
    if value.is_empty() {
        let p = std::env::var("PATH").unwrap_or_default();
        print(io, out, &format!("PATH={p}\n"));
        return 0;
    }
    let value = value.strip_prefix('=').unwrap_or(value).trim();
    if value == ";" {
        set_env("PATH", "");
    } else {
        set_env("PATH", value);
    }
    0
}

/// `color [fond][texte]` : les 16 couleurs de la console, en séquences
/// ANSI sur un terminal.
fn color(rest: &str, io: &Io, out: &mut dyn Write) -> i32 {
    let spec = rest.trim();
    let tty = matches!(io.streams[1], Stream::Inherit) && unsafe { libc::isatty(1) } == 1;
    if spec.is_empty() {
        if tty {
            print(io, out, "\x1b[0m");
        }
        return 0;
    }
    let digits: Vec<u32> = spec.chars().filter_map(|c| c.to_digit(16)).collect();
    let (bg, fg) = match (digits.len(), spec.len()) {
        (1, 1) => (0, digits[0]),
        (2, 2) => (digits[0], digits[1]),
        _ => {
            write_to(
                io,
                2,
                out,
                "color : un ou deux chiffres hexadécimaux attendus (fond puis texte).\n",
            );
            return 1;
        }
    };
    if bg == fg {
        return 1;
    }
    // Ordre de la console : noir, bleu, vert, cyan, rouge, violet, jaune,
    // blanc ; ANSI : noir, rouge, vert, jaune, bleu, violet, cyan, blanc.
    const ANSI: [u32; 8] = [0, 4, 2, 6, 1, 5, 3, 7];
    let code = |c: u32, base: u32| ANSI[(c & 7) as usize] + if c >= 8 { base + 60 } else { base };
    if tty {
        print(
            io,
            out,
            &format!("\x1b[{};{}m\x1b[2J\x1b[H", code(fg, 30), code(bg, 40)),
        );
    }
    0
}

/// `mklink [/d | /h | /j] lien cible`.
fn mklink(args: &Args, io: &Io, out: &mut dyn Write) -> i32 {
    let [link, target] = args.words.as_slice() else {
        write_to(io, 2, out, "mklink : un lien et une cible attendus.\n");
        return 1;
    };
    let link_host = host(link);
    if link_host.symlink_metadata().is_ok() {
        write_to(io, 2, out, &format!("mklink : {link} existe déjà.\n"));
        return 1;
    }
    let result = if args.has("h") {
        std::fs::hard_link(host(target), &link_host)
    } else {
        // La cible est gardée relative si elle l'est, comme un lien Windows.
        let t = if target.contains(':') || target.starts_with('\\') {
            host(target)
        } else {
            std::path::PathBuf::from(target.replace('\\', "/"))
        };
        std::os::unix::fs::symlink(t, &link_host)
    };
    match result {
        Ok(()) => {
            let kind = if args.has("h") {
                "Lien physique"
            } else if args.has("j") {
                "Jonction"
            } else {
                "Lien symbolique"
            };
            print(io, out, &format!("{kind} créé : {link} -> {target}\n"));
            0
        }
        Err(e) => {
            write_to(io, 2, out, &format!("mklink : {link} : {e}\n"));
            1
        }
    }
}

/// `start ["titre"] [/d dossier] [/wait] [/b] [/min|/max…] programme [args]`.
fn start(rest: &str, io: &Io, out: &mut dyn Write) -> i32 {
    let mut r = rest.trim_start();
    let mut wait = false;
    let mut dir: Option<String> = None;
    let mut titled = false;
    loop {
        // Le premier mot entre guillemets est le titre, avant ou après les
        // options : `start /w "" "...\vc_redist.x86"` des scripts de Steam (#1565).
        if !titled {
            if let Some(after) = r.strip_prefix('"') {
                let end = after.find('"').unwrap_or(after.len());
                r = after.get(end + 1..).unwrap_or("").trim_start();
                titled = true;
                continue;
            }
        }
        if !r.starts_with('/') {
            break;
        }
        let end = r.find(char::is_whitespace).unwrap_or(r.len());
        let token = &r[1..end];
        let sw = token.to_ascii_lowercase();
        r = r[end..].trim_start();
        match sw.as_str() {
            // /W : forme courte de /WAIT, celle des scripts de Steam qui
            // installent les runtimes Visual C++ (`start /w "" "...\vc_redist.x86"`, #1565).
            "wait" | "w" => wait = true,
            "d" | "affinity" | "node" => {
                let (word, after) = super::split_first_word(r);
                if sw == "d" {
                    dir = Some(word.trim_matches('"').to_string());
                }
                r = after.trim_start();
            }
            s if s.starts_with('d') && s.len() > 1 => {
                dir = Some(token[1..].trim_matches('"').to_string())
            }
            "b" | "i" | "min" | "max" | "separate" | "shared" | "low" | "normal" | "high"
            | "realtime" | "abovenormal" | "belownormal" | "machine" => {}
            _ => {
                write_to(io, 2, out, &format!("start : option inconnue : /{sw}\n"));
                return 1;
            }
        }
    }
    let saved = std::env::current_dir().ok();
    if let Some(d) = &dir {
        if std::env::set_current_dir(host(d)).is_err() {
            write_to(io, 2, out, &format!("start : dossier introuvable : {d}\n"));
            return 1;
        }
    }
    let code = start_target(r, wait, io, out);
    if let Some(s) = saved {
        let _ = std::env::set_current_dir(s);
    }
    code
}

fn start_target(line: &str, wait: bool, io: &Io, out: &mut dyn Write) -> i32 {
    let (program, args) = if line.trim().is_empty() {
        ("cmd.exe".to_string(), "")
    } else {
        super::split_first_word(line)
    };
    if super::resolve(&program).is_some() {
        let running = super::start_program(&program, args, io);
        return if wait { running.wait() } else { 0 };
    }
    // Document, dossier ou adresse : l'appli qui les ouvre.
    let file = program.trim_matches('"');
    match crate::dlls::shell32::resolve(file, args) {
        Ok((opener, argv)) => match std::process::Command::new(&opener).args(&argv).spawn() {
            Ok(mut child) => {
                if wait {
                    child.wait().ok().and_then(|s| s.code()).unwrap_or(1)
                } else {
                    0
                }
            }
            Err(e) => {
                write_to(io, 2, out, &format!("start : {file} : {e}\n"));
                1
            }
        },
        Err(_) => {
            write_to(
                io,
                2,
                out,
                &format!("start : rien ne sait ouvrir {file}.\n"),
            );
            9009
        }
    }
}

/// `time /t` : heure et minutes sur deux chiffres (« 00:33 »). %TIME% garde
/// une espace devant une heure à un chiffre (« 0:33:12,45 »), pas la forme
/// courte (#1428).
fn time_short(value: &str) -> String {
    let short = value.get(..5).unwrap_or(value);
    match short.strip_prefix(' ') {
        Some(rest) => format!("0{rest}"),
        None => short.to_string(),
    }
}

#[cfg(test)]
mod tests_time_short {
    #[test]
    fn heure_a_un_chiffre_completee_par_un_zero() {
        assert_eq!(super::time_short(" 0:33:12,45"), "00:33");
        assert_eq!(super::time_short(" 9:05:00.00"), "09:05");
        assert_eq!(super::time_short("14:07:59,99"), "14:07");
    }

    /// #719 : `dir` d'un fichier daté d'avant 1970 montre son année, pas 1970.
    #[test]
    fn dir_date_avant_1970_719() {
        let d = std::env::temp_dir().join(format!("winlux-719-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("negatif");
        let file = std::fs::File::create(&f).unwrap();
        // -100 000 000 s : 31 octobre 1966 à 14 h 13 UTC.
        file.set_modified(std::time::UNIX_EPOCH - std::time::Duration::from_secs(100_000_000))
            .unwrap();
        drop(file);
        let meta = std::fs::metadata(&f).unwrap();
        let shown = super::modified(&meta);
        assert!(shown.starts_with("1966-"), "{shown}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
