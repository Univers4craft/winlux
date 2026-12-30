//! Petits outils de commande que les fichiers de commandes appellent comme
//! des programmes (`find`, `findstr`, `sort`, `more`, `where`, `timeout`,
//! `choice`, `hostname`, `whoami`, `chcp`), partie 7 (#690). Ils tournent
//! dans un processus à part, comme un `.exe`, pour pouvoir lire un tube.
//! Écrits d'après leur documentation publique ; les textes sont de Winlux.

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

/// Noms des outils (sans `.exe` ni `.com`).
pub const NAMES: &[&str] = &[
    "find", "findstr", "sort", "more", "where", "timeout", "choice", "hostname", "whoami", "chcp",
];

/// Nom d'outil d'un chemin ou d'un nom (`C:\Windows\system32\find.exe`).
pub fn tool_name(path: &Path) -> Option<&'static str> {
    let full = path.to_string_lossy();
    let base = full.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let base = base.strip_suffix(".exe").unwrap_or(&base);
    let base = base.strip_suffix(".com").unwrap_or(base).to_string();
    NAMES.iter().copied().find(|n| *n == base)
}

/// Point d'entrée : `winlux find.exe …`.
pub fn main(name: &str, args: &[String]) -> i32 {
    crate::paths::install_windows_env();
    let tail = command_tail(args);
    let argv = crate::dlls::kernel32::split_windows_command_line(&tail);
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let code = run(name, &tail, &argv, &mut std::io::stdin().lock(), &mut out);
    let _ = out.flush();
    code
}

/// Ligne après le nom de l'outil : celle de l'appelant Windows si connue.
fn command_tail(args: &[String]) -> String {
    if let Some(line) = std::env::var("WINLUX_COMMAND_LINE")
        .ok()
        .filter(|l| !l.trim().is_empty())
    {
        std::env::remove_var("WINLUX_COMMAND_LINE");
        return super::split_program_word(&line).1.to_string();
    }
    super::linux_args_tail(args)
}

/// Exécute un outil ; `tail` est la ligne brute, `argv` ses mots.
pub fn run(
    name: &str,
    tail: &str,
    argv: &[String],
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> i32 {
    match name {
        "find" => find(tail, input, out),
        "findstr" => findstr(argv, input, out),
        "sort" => sort(argv, input, out),
        "more" => more(argv, input, out),
        "where" => where_cmd(argv, out),
        "timeout" => timeout(argv, out),
        "choice" => choice(argv, input, out),
        "hostname" => {
            let _ = writeln!(out, "{}", host_name());
            0
        }
        "whoami" => {
            let user = std::env::var("USERNAME").unwrap_or_else(|_| "utilisateur".into());
            let _ = writeln!(
                out,
                "{}\\{}",
                host_name().to_lowercase(),
                user.to_lowercase()
            );
            0
        }
        "chcp" => {
            let code = argv
                .first()
                .map(|a| a.trim().to_string())
                .unwrap_or_default();
            match code.parse::<u32>() {
                Ok(n) if n > 0 => {
                    let _ = writeln!(out, "Page de codes active : {n}");
                    0
                }
                _ if code.is_empty() => {
                    let _ = writeln!(out, "Page de codes active : 65001");
                    0
                }
                _ => {
                    eprintln!("chcp : page de codes invalide : {code}");
                    1
                }
            }
        }
        _ => 9009,
    }
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| {
            let mut buf = [0u8; 256];
            // SAFETY: tampon local, taille donnée.
            let r = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
            if r != 0 {
                return "WINLUX".into();
            }
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            String::from_utf8_lossy(&buf[..end]).to_uppercase()
        })
}

/// Est-ce une option (`/x`) ? Un chemin Linux (`/tmp/a.txt`) n'en est pas
/// une.
fn switch(a: &str) -> Option<String> {
    let s = a.strip_prefix('/')?;
    if s.is_empty() || is_linux_path(a) {
        return None;
    }
    Some(s.to_ascii_lowercase())
}

fn is_linux_path(a: &str) -> bool {
    a[1..].contains('/') || std::path::Path::new(a).exists()
}

/// Lignes d'un fichier (UTF-8, sinon octet par octet), sans fin de ligne.
fn file_lines(path: &str) -> std::io::Result<Vec<String>> {
    let bytes = std::fs::read(super::builtins::host(path))?;
    Ok(text_lines(bytes))
}

fn input_lines(input: &mut dyn BufRead) -> Vec<String> {
    let mut bytes = Vec::new();
    let _ = input.read_to_end(&mut bytes);
    text_lines(bytes)
}

fn text_lines(bytes: Vec<u8>) -> Vec<String> {
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
    };
    let mut lines: Vec<String> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// Fichiers désignés (jokers développés), noms tels qu'à afficher.
fn files_of(arg: &str) -> Vec<String> {
    if arg.contains(['*', '?']) {
        let (prefix, _) = arg
            .rsplit_once(['\\', '/'])
            .map(|(p, f)| (format!("{p}\\"), f))
            .unwrap_or((String::new(), arg));
        super::builtins::expand(arg)
            .into_iter()
            .filter(|p| p.is_file())
            .map(|p| {
                format!(
                    "{prefix}{}",
                    p.file_name().unwrap_or_default().to_string_lossy()
                )
            })
            .collect()
    } else {
        vec![arg.to_string()]
    }
}

/// `find [/v] [/c] [/n] [/i] "chaîne" [fichiers…]`.
fn find(tail: &str, input: &mut dyn BufRead, out: &mut dyn Write) -> i32 {
    // La chaîne est entre guillemets ; elle peut contenir des blancs.
    let mut invert = false;
    let mut count = false;
    let mut number = false;
    let mut ignore = false;
    let mut needle = None;
    let mut files = Vec::new();
    let mut rest = tail.trim_start();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('"') {
            let end = r.find('"').unwrap_or(r.len());
            if needle.is_none() {
                needle = Some(r[..end].to_string());
            } else {
                files.push(r[..end].to_string());
            }
            rest = r.get(end + 1..).unwrap_or("").trim_start();
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = rest[end..].trim_start();
        match switch(word).as_deref() {
            Some("v") => invert = true,
            Some("c") => count = true,
            Some("n") => number = true,
            Some("i") => ignore = true,
            Some("off") | Some("offline") => {}
            Some(_) => {
                eprintln!("find : option inconnue : {word}");
                return 2;
            }
            None if needle.is_none() => {
                eprintln!("find : la chaîne cherchée doit être entre guillemets.");
                return 2;
            }
            None => files.extend(files_of(word)),
        }
    }
    let Some(needle) = needle else {
        eprintln!("find : chaîne à chercher attendue.");
        return 2;
    };
    let needle_cmp = if ignore {
        needle.to_lowercase()
    } else {
        needle.clone()
    };
    let matches = |line: &str| {
        let hit = if ignore {
            line.to_lowercase().contains(&needle_cmp)
        } else {
            line.contains(&needle_cmp)
        };
        hit != invert
    };
    let mut found = false;
    let mut error = false;
    let mut show = |name: Option<&str>, lines: &[String], out: &mut dyn Write| {
        let hits: Vec<(usize, &String)> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| matches(l))
            .collect();
        found |= !hits.is_empty();
        match (name, count) {
            (Some(n), true) => {
                let _ = writeln!(out, "\n---------- {}: {}", n.to_uppercase(), hits.len());
            }
            (None, true) => {
                let _ = writeln!(out, "{}", hits.len());
            }
            (name, false) => {
                if let Some(n) = name {
                    let _ = writeln!(out, "\n---------- {}", n.to_uppercase());
                }
                for (i, l) in hits {
                    if number {
                        let _ = writeln!(out, "[{}]{l}", i + 1);
                    } else {
                        let _ = writeln!(out, "{l}");
                    }
                }
            }
        }
    };
    if files.is_empty() {
        let lines = input_lines(input);
        show(None, &lines, out);
    } else {
        for f in &files {
            match file_lines(f) {
                Ok(lines) => show(Some(f), &lines, out),
                Err(_) => {
                    eprintln!("find : fichier introuvable : {f}");
                    error = true;
                }
            }
        }
    }
    if error {
        2
    } else if found {
        0
    } else {
        1
    }
}

/// Élément d'une expression de `findstr /r`.
#[derive(Debug, Clone)]
enum Atom {
    Any,
    Char(char),
    Class(Vec<(char, char)>, bool),
    WordStart,
    WordEnd,
}

#[derive(Debug, Clone)]
struct Piece {
    atom: Atom,
    star: bool,
}

/// Expression de `findstr` : `.`, `*`, `^`, `$`, `[…]`, `[^…]`, `\<`,
/// `\>` et `\x` (caractère littéral).
#[derive(Debug, Clone)]
pub struct Pattern {
    pieces: Vec<Piece>,
    anchored_start: bool,
    anchored_end: bool,
}

impl Pattern {
    pub fn regex(text: &str) -> Pattern {
        let mut chars: Vec<char> = text.chars().collect();
        let anchored_start = chars.first() == Some(&'^');
        if anchored_start {
            chars.remove(0);
        }
        let anchored_end =
            chars.last() == Some(&'$') && !(chars.len() >= 2 && chars[chars.len() - 2] == '\\');
        if anchored_end {
            chars.pop();
        }
        let mut pieces: Vec<Piece> = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            i += 1;
            let atom = match c {
                '.' => Atom::Any,
                '*' if !pieces.is_empty() => {
                    if let Some(p) = pieces.last_mut() {
                        p.star = true;
                    }
                    continue;
                }
                '\\' => match chars.get(i) {
                    Some('<') => {
                        i += 1;
                        Atom::WordStart
                    }
                    Some('>') => {
                        i += 1;
                        Atom::WordEnd
                    }
                    Some(&n) => {
                        i += 1;
                        Atom::Char(n)
                    }
                    None => Atom::Char('\\'),
                },
                '[' => {
                    let mut negate = false;
                    if chars.get(i) == Some(&'^') {
                        negate = true;
                        i += 1;
                    }
                    let mut ranges = Vec::new();
                    let mut first = true;
                    while i < chars.len() && (chars[i] != ']' || first) {
                        let a = chars[i];
                        first = false;
                        if chars.get(i + 1) == Some(&'-')
                            && chars.get(i + 2).is_some_and(|&b| b != ']')
                        {
                            ranges.push((a, chars[i + 2]));
                            i += 3;
                        } else {
                            ranges.push((a, a));
                            i += 1;
                        }
                    }
                    i += 1;
                    Atom::Class(ranges, negate)
                }
                c => Atom::Char(c),
            };
            pieces.push(Piece { atom, star: false });
        }
        Pattern {
            pieces,
            anchored_start,
            anchored_end,
        }
    }

    pub fn literal(text: &str) -> Pattern {
        Pattern {
            pieces: text
                .chars()
                .map(|c| Piece {
                    atom: Atom::Char(c),
                    star: false,
                })
                .collect(),
            anchored_start: false,
            anchored_end: false,
        }
    }

    /// Cherche le motif dans `line` ; `begin`/`end`/`whole` : `/b`, `/e`,
    /// `/x`.
    pub fn is_match(&self, line: &str, ignore: bool, begin: bool, end: bool) -> bool {
        let l: Vec<char> = if ignore {
            line.to_lowercase().chars().collect()
        } else {
            line.chars().collect()
        };
        let start_anchor = begin || self.anchored_start;
        let end_anchor = end || self.anchored_end;
        let starts: Vec<usize> = if start_anchor {
            vec![0]
        } else {
            (0..=l.len()).collect()
        };
        starts
            .into_iter()
            .any(|s| self.at(&l, s, 0, end_anchor, ignore))
    }

    fn at(&self, l: &[char], pos: usize, k: usize, end_anchor: bool, ignore: bool) -> bool {
        let Some(p) = self.pieces.get(k) else {
            return !end_anchor || pos == l.len();
        };
        let one = |i: usize| -> Option<usize> {
            match &p.atom {
                Atom::WordStart => {
                    let before = i
                        .checked_sub(1)
                        .and_then(|j| l.get(j))
                        .is_some_and(|c| c.is_alphanumeric() || *c == '_');
                    let here = l.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
                    (!before && here).then_some(i)
                }
                Atom::WordEnd => {
                    let before = i
                        .checked_sub(1)
                        .and_then(|j| l.get(j))
                        .is_some_and(|c| c.is_alphanumeric() || *c == '_');
                    let here = l.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
                    (before && !here).then_some(i)
                }
                atom => {
                    let c = *l.get(i)?;
                    let ok = match atom {
                        Atom::Any => true,
                        Atom::Char(x) => {
                            if ignore {
                                x.to_lowercase().eq(std::iter::once(c))
                            } else {
                                *x == c
                            }
                        }
                        Atom::Class(ranges, negate) => {
                            let inside = ranges.iter().any(|&(a, b)| {
                                let (a, b) = if ignore {
                                    (a.to_ascii_lowercase(), b.to_ascii_lowercase())
                                } else {
                                    (a, b)
                                };
                                a <= c && c <= b
                            });
                            inside != *negate
                        }
                        _ => false,
                    };
                    ok.then_some(i + 1)
                }
            }
        };
        if p.star {
            // Le plus possible, puis en reculant.
            let mut positions = vec![pos];
            let mut cur = pos;
            while let Some(n) = one(cur) {
                if n == cur {
                    break;
                }
                positions.push(n);
                cur = n;
            }
            positions
                .into_iter()
                .rev()
                .any(|q| self.at(l, q, k + 1, end_anchor, ignore))
        } else {
            match one(pos) {
                Some(n) => self.at(l, n, k + 1, end_anchor, ignore),
                None => false,
            }
        }
    }
}

/// `findstr [/b] [/e] [/l] [/r] [/s] [/i] [/x] [/v] [/n] [/m] [/c:texte]
/// [/g:fichier] [/f:fichier] chaînes [fichiers…]`.
fn findstr(argv: &[String], input: &mut dyn BufRead, out: &mut dyn Write) -> i32 {
    let (mut begin, mut end, mut literal, mut recurse, mut ignore, mut whole) =
        (false, false, false, false, false, false);
    let (mut invert, mut number, mut names_only) = (false, false, false);
    let mut patterns: Vec<(String, bool)> = Vec::new();
    let mut words = Vec::new();
    for a in argv {
        let Some(sw) = a
            .strip_prefix('/')
            .filter(|s| !s.is_empty() && !is_linux_path(a))
        else {
            words.push(a.clone());
            continue;
        };
        let lower = sw.to_ascii_lowercase();
        if lower.starts_with("c:") {
            patterns.push((sw[2..].to_string(), true));
            continue;
        }
        if lower.starts_with("g:") {
            match file_lines(&sw[2..]) {
                Ok(lines) => patterns.extend(
                    lines
                        .into_iter()
                        .filter(|l| !l.is_empty())
                        .map(|l| (l, false)),
                ),
                Err(_) => {
                    eprintln!("findstr : fichier introuvable : {}", &sw[2..]);
                    return 2;
                }
            }
            continue;
        }
        for c in lower.chars() {
            match c {
                'b' => begin = true,
                'e' => end = true,
                'l' => literal = true,
                'r' => literal = false,
                's' => recurse = true,
                'i' => ignore = true,
                'x' => whole = true,
                'v' => invert = true,
                'n' => number = true,
                'm' => names_only = true,
                'p' | 'o' | 'a' => {}
                _ => {
                    eprintln!("findstr : option inconnue : /{sw}");
                    return 2;
                }
            }
        }
    }
    let mut words = words.into_iter();
    if patterns.is_empty() {
        let Some(p) = words.next() else {
            eprintln!("findstr : chaîne à chercher attendue.");
            return 2;
        };
        // Plusieurs mots séparés par des blancs : l'un ou l'autre.
        patterns.extend(p.split_whitespace().map(|w| (w.to_string(), false)));
    }
    let compiled: Vec<Pattern> = patterns
        .iter()
        .map(|(p, lit)| {
            let p = if ignore { p.to_lowercase() } else { p.clone() };
            if *lit || literal {
                Pattern::literal(&p)
            } else {
                Pattern::regex(&p)
            }
        })
        .collect();
    let hit = |line: &str| -> bool {
        compiled
            .iter()
            .any(|p| p.is_match(line, ignore, begin || whole, end || whole))
            != invert
    };
    let mut files: Vec<String> = Vec::new();
    for w in words {
        if recurse {
            let (dir, pat) = match w.rsplit_once(['\\', '/']) {
                Some((d, p)) => (d.to_string(), p.to_string()),
                None => (".".to_string(), w.clone()),
            };
            walk(&super::builtins::host(&dir), &dir, &pat, &mut files);
        } else {
            files.extend(files_of(&w));
        }
    }
    let mut found = false;
    if files.is_empty() && argv.iter().all(|a| !a.contains(['*', '?'])) {
        for (i, l) in input_lines(input).iter().enumerate() {
            if hit(l) {
                found = true;
                if number {
                    let _ = writeln!(out, "{}:{l}", i + 1);
                } else {
                    let _ = writeln!(out, "{l}");
                }
            }
        }
    } else {
        let many = files.len() > 1 || recurse;
        for f in &files {
            let Ok(lines) = file_lines(f) else {
                eprintln!("findstr : fichier illisible : {f}");
                continue;
            };
            for (i, l) in lines.iter().enumerate() {
                if !hit(l) {
                    continue;
                }
                found = true;
                if names_only {
                    let _ = writeln!(out, "{f}");
                    break;
                }
                let prefix = if many { format!("{f}:") } else { String::new() };
                if number {
                    let _ = writeln!(out, "{prefix}{}:{l}", i + 1);
                } else {
                    let _ = writeln!(out, "{prefix}{l}");
                }
            }
        }
    }
    if found {
        0
    } else {
        1
    }
}

fn walk(dir: &Path, shown: &str, pattern: &str, out: &mut Vec<String>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name().to_string_lossy().to_lowercase());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let sep = if shown.starts_with('/') { '/' } else { '\\' };
        let shown_path = if shown == "." {
            name.clone()
        } else {
            format!("{shown}{sep}{name}")
        };
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &shown_path, pattern, out),
            Ok(t) if t.is_file() && super::builtins::wildcard_match(pattern, &name) => {
                out.push(shown_path)
            }
            _ => {}
        }
    }
}

/// `sort [/r] [/+n] [/o fichier] [fichier]`.
fn sort(argv: &[String], input: &mut dyn BufRead, out: &mut dyn Write) -> i32 {
    let mut reverse = false;
    let mut column = 1usize;
    let mut output: Option<String> = None;
    let mut file = None;
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match switch(a).as_deref() {
            Some("r") | Some("reverse") => reverse = true,
            Some("o") | Some("output") => output = it.next().cloned(),
            Some(s) if s.starts_with('+') => column = s[1..].parse().unwrap_or(1).max(1),
            Some(s)
                if s.starts_with("l")
                    || s.starts_with("m")
                    || s.starts_with("t")
                    || s.starts_with("rec") => {}
            Some(_) => {
                eprintln!("sort : option inconnue : {a}");
                return 1;
            }
            None => file = Some(a.clone()),
        }
    }
    let mut lines = match &file {
        Some(f) => match file_lines(f) {
            Ok(l) => l,
            Err(_) => {
                eprintln!("sort : fichier introuvable : {f}");
                return 1;
            }
        },
        None => input_lines(input),
    };
    let key = |l: &String| -> String {
        l.chars()
            .skip(column - 1)
            .collect::<String>()
            .to_lowercase()
    };
    lines.sort_by_key(key);
    if reverse {
        lines.reverse();
    }
    let mut text = String::new();
    for l in lines {
        text.push_str(&l);
        text.push('\n');
    }
    match output {
        Some(o) => match std::fs::write(super::builtins::host(&o), text) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("sort : écriture impossible dans {o} ({e}).");
                1
            }
        },
        None => {
            let _ = out.write_all(text.as_bytes());
            0
        }
    }
}

/// `more [fichiers…]` : recopie ; sur un terminal, s'arrête à chaque page.
fn more(argv: &[String], input: &mut dyn BufRead, out: &mut dyn Write) -> i32 {
    let files: Vec<&String> = argv.iter().filter(|a| switch(a).is_none()).collect();
    let mut lines = Vec::new();
    if files.is_empty() {
        lines = input_lines(input);
    } else {
        for f in files {
            match file_lines(f) {
                Ok(l) => lines.extend(l),
                Err(_) => {
                    eprintln!("more : fichier introuvable : {f}");
                    return 1;
                }
            }
        }
    }
    let tty = unsafe { libc::isatty(1) == 1 };
    let page = terminal_rows().saturating_sub(1).max(1);
    let mut keys = std::fs::File::open("/dev/tty").ok();
    for (i, l) in lines.iter().enumerate() {
        let _ = writeln!(out, "{l}");
        if tty && keys.is_some() && (i + 1) % page == 0 && i + 1 < lines.len() {
            let _ = write!(out, "-- Suite --");
            let _ = out.flush();
            let mut b = [0u8; 1];
            let mut buf = Vec::new();
            if let Some(k) = keys.as_mut() {
                while k.read(&mut b).unwrap_or(0) == 1 && b[0] != b'\n' {
                    buf.push(b[0]);
                }
            }
            let _ = write!(out, "\r           \r");
            if buf.eq_ignore_ascii_case(b"q") {
                break;
            }
        }
    }
    0
}

fn terminal_rows() -> usize {
    // SAFETY: ioctl TIOCGWINSZ sur la sortie standard, structure locale.
    unsafe {
        let mut ws: libc::winsize = std::mem::zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, &mut ws) == 0 && ws.ws_row > 0 {
            ws.ws_row as usize
        } else {
            25
        }
    }
}

/// `where [/r dossier] [/q] [/f] [/t] motif…`.
fn where_cmd(argv: &[String], out: &mut dyn Write) -> i32 {
    let mut quiet = false;
    let mut quote = false;
    let mut root: Option<String> = None;
    let mut patterns = Vec::new();
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match switch(a).as_deref() {
            Some("q") => quiet = true,
            Some("f") => quote = true,
            Some("t") => {}
            Some("r") => root = it.next().cloned(),
            Some(_) => {
                eprintln!("where : option inconnue : {a}");
                return 2;
            }
            None => patterns.push(a.clone()),
        }
    }
    if patterns.is_empty() {
        eprintln!("where : motif attendu.");
        return 2;
    }
    let exts: Vec<String> = std::env::var("PATHEXT")
        .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
        .split(';')
        .filter(|e| !e.is_empty())
        .map(|e| e.to_ascii_lowercase())
        .collect();
    let mut dirs: Vec<(PathBuf, String)> = Vec::new();
    let mut results = Vec::new();
    if let Some(r) = &root {
        let mut files = Vec::new();
        for p in &patterns {
            walk(
                &super::builtins::host(r),
                r.trim_end_matches('\\'),
                p,
                &mut files,
            );
            if !p.contains('.') {
                for e in &exts {
                    walk(
                        &super::builtins::host(r),
                        r.trim_end_matches('\\'),
                        &format!("{p}{e}"),
                        &mut files,
                    );
                }
            }
        }
        results.extend(
            files
                .into_iter()
                .map(|f| super::batch::full_windows_path(&f)),
        );
    } else {
        if let Ok(cwd) = std::env::current_dir() {
            let win = crate::paths::to_windows(&cwd);
            dirs.push((cwd, win));
        }
        // C:\Windows\System32, comme dans le PATH de Windows (#1592) : ses
        // outils intégrés (cmd.exe, reg.exe…) y sont trouvés.
        const SYSTEM32: &str = "C:\\Windows\\System32";
        let system32 = crate::paths::to_linux(SYSTEM32);
        if !dirs.iter().any(|(h, _)| *h == system32) {
            dirs.push((system32, SYSTEM32.to_string()));
        }
        let path = std::env::var("PATH").unwrap_or_default();
        let sep = if path.contains(';') { ';' } else { ':' };
        for d in path.split(sep).filter(|d| !d.is_empty()) {
            let host = super::builtins::host(d);
            let win = if d.starts_with('/') {
                crate::paths::to_windows(&host)
            } else {
                d.to_string()
            };
            if !dirs.iter().any(|(h, _)| *h == host) {
                dirs.push((host, win));
            }
        }
        for p in &patterns {
            for (host, win) in &dirs {
                let mut names: Vec<String> = std::fs::read_dir(host)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.file_type().map(|t| !t.is_dir()).unwrap_or(false))
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .chain(
                        win.eq_ignore_ascii_case(SYSTEM32)
                            .then(crate::paths::system32_builtin_names)
                            .into_iter()
                            .flatten()
                            .map(String::from),
                    )
                    .filter(|n| {
                        super::builtins::wildcard_match(p, n)
                            || (!p.contains('.')
                                && exts.iter().any(|e| {
                                    super::builtins::wildcard_match(&format!("{p}{e}"), n)
                                }))
                    })
                    .collect();
                names.sort_by_key(|n| n.to_lowercase());
                names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                for n in names {
                    let full = format!("{}\\{n}", win.trim_end_matches('\\'));
                    if !results.contains(&full) {
                        results.push(full);
                    }
                }
            }
        }
    }
    if results.is_empty() {
        if !quiet {
            eprintln!("where : aucun fichier ne correspond au motif donné.");
        }
        return 1;
    }
    if !quiet {
        for r in results {
            if quote {
                let _ = writeln!(out, "\"{r}\"");
            } else {
                let _ = writeln!(out, "{r}");
            }
        }
    }
    0
}

/// Une touche est-elle prête sur l'entrée standard (terminal) ?
fn key_waiting(ms: i32) -> bool {
    let mut fds = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: poll sur une structure locale.
    unsafe { libc::poll(&mut fds, 1, ms) == 1 }
}

/// `timeout /t secondes [/nobreak]`.
fn timeout(argv: &[String], out: &mut dyn Write) -> i32 {
    let mut secs: Option<i64> = None;
    let mut nobreak = false;
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        match switch(a).as_deref() {
            Some("t") => secs = it.next().and_then(|n| n.parse().ok()),
            Some("nobreak") => nobreak = true,
            Some(_) => {
                eprintln!("timeout : option inconnue : {a}");
                return 1;
            }
            None => secs = a.parse().ok(),
        }
    }
    let Some(secs) = secs.filter(|s| (-1..=99999).contains(s)) else {
        eprintln!("timeout : durée attendue entre -1 et 99999 secondes (/t n).");
        return 1;
    };
    let tty = unsafe { libc::isatty(0) == 1 };
    if !nobreak && !tty {
        eprintln!("timeout : l'entrée est redirigée, impossible d'attendre une touche.");
        return 1;
    }
    let mut left = secs;
    loop {
        if secs >= 0 {
            let _ = write!(
                out,
                "\rAttente : {left} s, {}   ",
                if nobreak {
                    "Ctrl+C pour arrêter"
                } else {
                    "une touche pour continuer"
                }
            );
        } else {
            let _ = write!(out, "\rAppuyez sur une touche pour continuer…");
        }
        let _ = out.flush();
        if secs >= 0 && left <= 0 {
            break;
        }
        if !nobreak && key_waiting(1000) {
            let mut b = [0u8; 64];
            let _ = std::io::stdin().read(&mut b);
            break;
        } else if nobreak || !tty {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        left -= 1;
    }
    let _ = writeln!(out);
    0
}

/// `choice [/c choix] [/n] [/cs] [/t délai /d défaut] [/m texte]`.
fn choice(argv: &[String], input: &mut dyn BufRead, out: &mut dyn Write) -> i32 {
    let mut choices = "YN".to_string();
    let mut hide = false;
    let mut case = false;
    let mut delay: Option<u64> = None;
    let mut default: Option<char> = None;
    let mut message = String::new();
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        let lower = a.to_ascii_lowercase();
        match lower.as_str() {
            "/n" => hide = true,
            "/cs" => case = true,
            "/c" => choices = it.next().cloned().unwrap_or_default(),
            "/t" => delay = it.next().and_then(|n| n.parse().ok()),
            "/d" => default = it.next().and_then(|d| d.chars().next()),
            "/m" => message = it.next().cloned().unwrap_or_default(),
            _ if lower.starts_with("/c:") => choices = a[3..].to_string(),
            _ if lower.starts_with("/t:") => {
                // Ancienne forme `/t:c,nn`.
                let v = &a[3..];
                default = v.chars().next();
                delay = v.split(',').nth(1).and_then(|n| n.parse().ok());
            }
            _ if a.starts_with('/') => {
                eprintln!("choice : option inconnue : {a}");
                return 255;
            }
            _ => {
                if !message.is_empty() {
                    message.push(' ');
                }
                message.push_str(a);
            }
        }
    }
    if choices.is_empty() || (delay.is_some() != default.is_some()) {
        eprintln!("choice : /t et /d vont ensemble, et /c ne peut pas être vide.");
        return 255;
    }
    let norm = |c: char| if case { c } else { c.to_ascii_uppercase() };
    let list: Vec<char> = choices.chars().map(norm).collect();
    let index = |c: char| {
        list.iter()
            .position(|&x| x == norm(c))
            .map(|i| i as i32 + 1)
    };
    if let Some(d) = default {
        if index(d).is_none() {
            eprintln!("choice : le choix par défaut ne fait pas partie de la liste.");
            return 255;
        }
    }
    let shown: Vec<String> = choices.chars().map(|c| c.to_string()).collect();
    let prompt = if hide {
        message.clone()
    } else if message.is_empty() {
        format!("[{}]?", shown.join(","))
    } else {
        format!("{message} [{}]?", shown.join(","))
    };
    let _ = write!(out, "{prompt}");
    let _ = out.flush();
    let tty = unsafe { libc::isatty(0) == 1 };
    let deadline = delay.map(|d| std::time::Instant::now() + std::time::Duration::from_secs(d));
    loop {
        if let Some(dl) = deadline {
            let left = dl.saturating_duration_since(std::time::Instant::now());
            if left.is_zero()
                || (tty && !key_waiting(left.as_millis().min(i32::MAX as u128) as i32))
            {
                let d = default.unwrap_or(list[0]);
                let _ = writeln!(out, "{d}");
                return index(d).unwrap_or(1);
            }
        }
        let mut b = [0u8; 1];
        match input.read(&mut b) {
            Ok(1) => {
                let c = b[0] as char;
                if let Some(i) = index(c) {
                    let _ = writeln!(out, "{}", norm(c));
                    return i;
                }
                if tty && !c.is_whitespace() {
                    let _ = write!(out, "\x07");
                    let _ = out.flush();
                }
            }
            _ => match default {
                Some(d) => {
                    let _ = writeln!(out, "{d}");
                    return index(d).unwrap_or(1);
                }
                None => {
                    let _ = writeln!(out);
                    return 255;
                }
            },
        }
    }
}
