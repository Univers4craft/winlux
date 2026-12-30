//! Fichiers de commandes `.bat` et `.cmd` (partie 5, #684), d'après la
//! documentation publique de `call`, `goto`, `if`, `for`, `shift` et des
//! paramètres de commandes : lecture des lignes logiques, paramètres `%0`
//! à `%9`, `%*` et leurs modificateurs `%~dpnxfsatz`, boucles `for`.

use super::builtins::{host, wildcard_match};
use super::parse::ForLoop;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Un niveau d'exécution : le fichier, ou un sous-programme `call :label`.
pub struct Frame {
    pub lines: Rc<Vec<String>>,
    pub pc: usize,
    /// `%0`, `%1`… (`shift` retire le premier).
    pub params: Vec<String>,
    /// `%*` : les paramètres d'origine, `shift` n'y touche pas.
    pub star: String,
    /// Chemin Windows complet du fichier, pour `%~f0` avant tout `shift`.
    pub full0: String,
    pub shifted: bool,
    /// Nombre de `setlocal` ouverts à l'entrée : les autres sont fermés à
    /// la sortie (endlocal implicite).
    pub locals_at_start: usize,
}

/// Lignes d'un fichier de commandes : UTF-8, sinon Windows-1252 ; fins de
/// ligne CRLF ou LF.
pub fn read_lines(path: &Path) -> std::io::Result<Vec<String>> {
    let bytes = std::fs::read(path)?;
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => e.into_bytes().iter().map(|&b| cp1252(b)).collect(),
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    Ok(text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l).to_string())
        .collect())
}

fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013,
        0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    match b {
        0x80..=0x9F => char::from_u32(HIGH[(b - 0x80) as usize] as u32).unwrap_or('?'),
        _ => b as char,
    }
}

/// Ligne logique qui commence à `start` : `^` en fin de ligne la poursuit
/// sur la suivante, une parenthèse ouverte aussi (bloc sur plusieurs
/// lignes). Rend la ligne et l'indice de la ligne suivante.
pub fn logical_line(lines: &[String], start: usize) -> (String, usize) {
    let mut out = String::new();
    let mut i = start;
    loop {
        let Some(line) = lines.get(i) else {
            return (out, i);
        };
        i += 1;
        let trailing = line.len() - line.trim_end_matches('^').len();
        let continued = trailing % 2 == 1;
        let piece = if continued {
            &line[..line.len() - 1]
        } else {
            line.as_str()
        };
        out.push_str(piece);
        if continued {
            continue;
        }
        if paren_depth(&out) > 0 && i < lines.len() {
            out.push('\n');
            continue;
        }
        return (out, i);
    }
}

/// Parenthèses ouvertes restant à fermer (hors guillemets, `^` et `rem`).
pub fn paren_depth(text: &str) -> i32 {
    let mut depth = 0;
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut at_line_start = true;
    while let Some(c) = chars.next() {
        if at_line_start && !c.is_whitespace() {
            at_line_start = false;
            // Ligne de commentaire dans un bloc : `rem …` ou `::…`.
            let rest: String = std::iter::once(c).chain(chars.clone()).take(4).collect();
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("::") || lower == "rem" || lower.starts_with("rem ") {
                for n in chars.by_ref() {
                    if n == '\n' {
                        at_line_start = true;
                        break;
                    }
                }
                continue;
            }
        }
        match c {
            '\n' => at_line_start = true,
            '"' => quoted = !quoted,
            '^' if !quoted => {
                chars.next();
            }
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// Nom d'étiquette d'une ligne `:nom`, sans casse ; `None` sinon.
pub fn label_of(line: &str) -> Option<String> {
    let t = line.trim_start().trim_start_matches('@');
    let name = t.strip_prefix(':')?;
    if name.starts_with(':') {
        return None;
    }
    let end = name
        .find(|c: char| {
            c.is_whitespace() || matches!(c, '+' | ':' | ',' | ';' | '=' | '&' | '|' | '<' | '>')
        })
        .unwrap_or(name.len());
    Some(name[..end].to_ascii_lowercase())
}

/// Ligne qui suit l'étiquette : cherchée après `from`, puis depuis le
/// début, comme le fait cmd.
pub fn find_label(lines: &[String], label: &str, from: usize) -> Option<usize> {
    let want = label.trim_start_matches(':').to_ascii_lowercase();
    let order = (from..lines.len()).chain(0..from.min(lines.len()));
    for i in order {
        if label_of(&lines[i]).as_deref() == Some(want.as_str()) {
            return Some(i + 1);
        }
    }
    None
}

/// Paramètres d'un appel, découpés comme les découpe cmd (blancs, `,`,
/// `;`, `=` ; guillemets gardés).
pub fn split_params(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in text.chars() {
        if c == '"' {
            quoted = !quoted;
            cur.push(c);
        } else if !quoted && (c.is_whitespace() || matches!(c, ',' | ';' | '=')) {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

const MODIFIERS: &str = "fdpnxsatz";

/// Applique `%~…` : `mods` est la suite de lettres (vide pour `%~1`).
pub fn modify(value: &str, mods: &str) -> String {
    let plain = value.trim_matches('"');
    if mods.is_empty() {
        return plain.to_string();
    }
    let wants_path = mods.chars().any(|c| "fdpnxs".contains(c));
    let full = full_windows_path(plain);
    let mut parts = Vec::new();
    let host_path = host(&full);
    let meta = std::fs::metadata(&host_path).ok();
    if mods.contains('a') {
        parts.push(match &meta {
            Some(m) if m.is_dir() => "d--------".to_string(),
            Some(m) if m.permissions().readonly() => "-ra------".to_string(),
            Some(_) => "--a------".to_string(),
            None => String::new(),
        });
    }
    if mods.contains('t') {
        parts.push(meta.as_ref().map(time_of).unwrap_or_default());
    }
    if mods.contains('z') {
        parts.push(
            meta.as_ref()
                .filter(|m| m.is_file())
                .map(|m| m.len().to_string())
                .unwrap_or_default(),
        );
    }
    if wants_path {
        let only_f = mods.contains('f') && !mods.chars().any(|c| "dpnx".contains(c));
        if only_f {
            parts.push(full);
        } else {
            let (drive, rest) = if full.len() >= 2 && full.as_bytes()[1] == b':' {
                (&full[..2], &full[2..])
            } else {
                ("", full.as_str())
            };
            let (dir, file) = match rest.rfind('\\') {
                Some(i) => (&rest[..=i], &rest[i + 1..]),
                None => ("", rest),
            };
            let (stem, ext) = match file.rfind('.') {
                Some(i) if i > 0 => (&file[..i], &file[i..]),
                _ => (file, ""),
            };
            let mut s = String::new();
            if mods.contains('d') || mods.contains('f') {
                s.push_str(drive);
            }
            if mods.contains('p') || mods.contains('f') {
                s.push_str(dir);
            }
            if mods.contains('n') || mods.contains('f') {
                s.push_str(stem);
            }
            if mods.contains('x') || mods.contains('f') {
                s.push_str(ext);
            }
            parts.push(s);
        }
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

fn time_of(meta: &std::fs::Metadata) -> String {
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
        "{:02}/{:02}/{:04} {:02}:{:02}",
        tm.tm_mday,
        tm.tm_mon + 1,
        tm.tm_year + 1900,
        tm.tm_hour,
        tm.tm_min
    )
}

/// Chemin Windows complet d'un nom (relatif au dossier courant).
pub fn full_windows_path(value: &str) -> String {
    let v = value.replace('/', "\\");
    let absolute = v.starts_with("\\\\")
        || (v.len() >= 3 && v.as_bytes()[1] == b':' && v.as_bytes()[2] == b'\\');
    let joined = if absolute {
        v
    } else if value.starts_with('/') {
        crate::paths::to_windows(Path::new(value))
    } else {
        let cwd = std::env::current_dir()
            .map(|d| crate::paths::to_windows(&d))
            .unwrap_or_else(|_| "C:\\".into());
        let cwd = cwd.trim_end_matches('\\');
        if v.starts_with('\\') {
            format!("{}{v}", &cwd[..2.min(cwd.len())])
        } else if v.is_empty() {
            format!("{cwd}\\")
        } else {
            format!("{cwd}\\{v}")
        }
    };
    // `.` et `..`.
    let (prefix, rest) = if joined.len() >= 2 && joined.as_bytes()[1] == b':' {
        (joined[..2].to_string(), joined[2..].to_string())
    } else {
        (String::new(), joined.clone())
    };
    let trailing = rest.ends_with('\\') && rest.len() > 1;
    let mut parts: Vec<&str> = Vec::new();
    for p in rest.split('\\') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let mut out = format!("{prefix}\\{}", parts.join("\\"));
    if trailing && !out.ends_with('\\') {
        out.push('\\');
    }
    out
}

/// Remplace dans `body` les variables de boucle (`%x`, `%~nxx`) par leurs
/// valeurs ; une variable sans valeur reste telle quelle.
pub fn substitute(body: &str, vars: &[(char, String)]) -> String {
    let value_of = |c: char| vars.iter().find(|(v, _)| *v == c).map(|(_, s)| s.as_str());
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        if chars.get(i + 1) == Some(&'~') {
            let start = i + 2;
            let mut end = start;
            while end < chars.len() && MODIFIERS.contains(chars[end]) {
                end += 1;
            }
            // La lettre de la variable peut être aussi une lettre de
            // modificateur (`%~nf` avec la variable f) : on prend la plus
            // longue suite de modificateurs suivie d'une variable connue.
            let mut done = false;
            for k in (start..=end).rev() {
                if let Some(&v) = chars.get(k) {
                    if let Some(val) = value_of(v) {
                        let mods: String = chars[start..k].iter().collect();
                        out.push_str(&modify(val, &mods));
                        i = k + 1;
                        done = true;
                        break;
                    }
                }
            }
            if done {
                continue;
            }
        } else if let Some(&v) = chars.get(i + 1) {
            if let Some(val) = value_of(v) {
                out.push_str(val);
                i += 2;
                continue;
            }
        }
        out.push('%');
        i += 1;
    }
    out
}

/// Mots de l'ensemble d'un `for` (blancs, `,`, `;` ; guillemets gardés).
fn set_words(set: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in set.chars() {
        if c == '"' {
            quoted = !quoted;
            cur.push(c);
        } else if !quoted && (c.is_whitespace() || c == ',' || c == ';' || c == '=') {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Entrées d'un dossier dont le nom correspond au modèle, triées.
fn matching(dir: &Path, pattern: &str, want_dirs: bool) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_type()
                .map(|t| t.is_dir() == want_dirs)
                .unwrap_or(false)
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && wildcard_match(pattern, n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Valeurs d'un mot avec jokers : le préfixe tel qu'écrit, plus le nom.
fn glob_word(word: &str, want_dirs: bool) -> Vec<String> {
    let w = word.trim_matches('"');
    let (prefix, pattern) = match w.rfind(['\\', '/']) {
        Some(i) => (&w[..=i], &w[i + 1..]),
        None => ("", w),
    };
    let dir: PathBuf = if prefix.is_empty() {
        PathBuf::from(".")
    } else {
        host(prefix)
    };
    matching(&dir, pattern, want_dirs)
        .into_iter()
        .map(|n| format!("{prefix}{n}"))
        .collect()
}

/// Options de `for /f`.
#[derive(Debug, PartialEq, Eq)]
pub struct FOptions {
    pub eol: Option<char>,
    pub skip: usize,
    pub delims: Vec<char>,
    /// Numéros de jetons (à partir de 1) ; `rest` : `*` final.
    pub tokens: Vec<usize>,
    pub rest: bool,
    pub usebackq: bool,
}

pub fn parse_f_options(opts: &str) -> Result<FOptions, String> {
    let mut o = FOptions {
        eol: Some(';'),
        skip: 0,
        delims: vec![' ', '\t'],
        tokens: vec![1],
        rest: false,
        usebackq: false,
    };
    let mut rest = opts.trim_start();
    while !rest.is_empty() {
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("usebackq") {
            o.usebackq = true;
            rest = rest[8..].trim_start();
        } else if lower.starts_with("eol=") {
            let mut chars = rest[4..].chars();
            o.eol = chars.next();
            rest = chars.as_str().trim_start();
        } else if lower.starts_with("skip=") {
            let digits: String = rest[5..].chars().take_while(char::is_ascii_digit).collect();
            o.skip = digits
                .parse()
                .map_err(|_| "skip= : nombre attendu".to_string())?;
            rest = rest[5 + digits.len()..].trim_start();
        } else if lower.starts_with("delims=") {
            // `delims=` va jusqu'à la fin, sauf une autre option après un
            // blanc final : on s'arrête au premier mot-clé connu.
            let after = &rest[7..];
            let mut end = after.len();
            for kw in [" usebackq", " eol=", " skip=", " tokens="] {
                if let Some(i) = after.to_ascii_lowercase().find(kw) {
                    end = end.min(i);
                }
            }
            o.delims = after[..end].chars().collect();
            rest = after[end..].trim_start();
        } else if lower.starts_with("tokens=") {
            let spec: String = rest[7..]
                .chars()
                .take_while(|c| !c.is_whitespace())
                .collect();
            rest = rest[7 + spec.len()..].trim_start();
            let mut list = Vec::new();
            let mut star = false;
            for part in spec.split(',') {
                let part = if let Some(p) = part.strip_suffix('*') {
                    star = true;
                    p
                } else {
                    part
                };
                if part.is_empty() {
                    continue;
                }
                match part.split_once('-') {
                    Some((a, b)) => {
                        let (a, b): (usize, usize) = (
                            a.parse().map_err(|_| "tokens=".to_string())?,
                            b.parse().map_err(|_| "tokens=".to_string())?,
                        );
                        list.extend(a..=b);
                    }
                    None => list.push(part.parse().map_err(|_| "tokens=".to_string())?),
                }
            }
            list.sort_unstable();
            list.dedup();
            o.tokens = list;
            o.rest = star;
        } else {
            return Err(format!("{rest} : option de for /f inconnue"));
        }
    }
    Ok(o)
}

/// Valeurs des variables pour une ligne de `for /f` ; `None` si la ligne
/// ne donne aucun jeton.
pub fn f_tokens(line: &str, o: &FOptions, var: char) -> Option<Vec<(char, String)>> {
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && o.delims.contains(&chars[i]) {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let s = i;
        while i < chars.len() && !o.delims.contains(&chars[i]) {
            i += 1;
        }
        pieces.push((s, i));
    }
    let mut vals = Vec::new();
    let mut letter = var as u32;
    let mut last_end = 0;
    for &t in &o.tokens {
        let v = pieces.get(t - 1).map(|&(s, e)| {
            last_end = e;
            chars[s..e].iter().collect::<String>()
        });
        if let Some(v) = v {
            vals.push((char::from_u32(letter)?, v));
        }
        letter += 1;
    }
    if o.rest {
        let max = o.tokens.last().copied().unwrap_or(0);
        let start = pieces.get(max).map(|&(s, _)| s);
        if let Some(s) = start {
            vals.push((char::from_u32(letter)?, chars[s..].iter().collect()));
        }
        let _ = last_end;
    }
    if vals.is_empty() {
        None
    } else {
        Some(vals)
    }
}

/// Source d'une boucle `for /f`.
pub enum FSource {
    Text(String),
    Command(String),
    Files(Vec<String>),
}

pub fn f_source(set: &str, usebackq: bool) -> FSource {
    let t = set.trim();
    let (lit, cmd) = if usebackq { ('\'', '`') } else { ('"', '\'') };
    if t.len() >= 2 && t.starts_with(lit) && t.ends_with(lit) {
        return FSource::Text(t[1..t.len() - 1].to_string());
    }
    if t.len() >= 2 && t.starts_with(cmd) && t.ends_with(cmd) {
        return FSource::Command(t[1..t.len() - 1].to_string());
    }
    FSource::Files(
        set_words(t)
            .into_iter()
            .map(|w| w.trim_matches('"').to_string())
            .collect(),
    )
}

/// Assignations de chaque tour d'une boucle `for` sans `/f`.
pub fn simple_items(f: &ForLoop) -> Result<Vec<Vec<(char, String)>>, String> {
    let one = |v: String| vec![(f.var, v)];
    let words = set_words(&f.set);
    let has_wild = |w: &str| w.contains(['*', '?']);
    Ok(match f.kind.as_str() {
        "" => words
            .iter()
            .flat_map(|w| {
                if has_wild(w) {
                    glob_word(w, false)
                } else {
                    vec![w.clone()]
                }
            })
            .map(one)
            .collect(),
        "d" => words
            .iter()
            .flat_map(|w| {
                if has_wild(w) {
                    glob_word(w, true)
                } else {
                    vec![w.clone()]
                }
            })
            .map(one)
            .collect(),
        "l" => {
            let nums: Vec<i64> = words
                .iter()
                .map(|w| super::parse_number(w).map(i64::from).unwrap_or(0))
                .collect();
            let (start, step, end) = (
                nums.first().copied().unwrap_or(0),
                nums.get(1).copied().unwrap_or(0),
                nums.get(2).copied().unwrap_or(0),
            );
            let mut out = Vec::new();
            let mut i = start;
            while step != 0
                && ((step > 0 && i <= end) || (step < 0 && i >= end))
                && out.len() < 1_000_000
            {
                out.push(one(i.to_string()));
                i += step;
            }
            out
        }
        "r" => {
            let root_win = full_windows_path(f.root.as_deref().unwrap_or("."));
            let root_win = root_win.trim_end_matches('\\').to_string();
            let mut dirs = vec![(host(&root_win), root_win)];
            let mut out = Vec::new();
            while let Some((dir, win)) = dirs.pop() {
                for w in &words {
                    if has_wild(w) {
                        for name in matching(&dir, w.trim_matches('"'), false) {
                            out.push(one(format!("{win}\\{name}")));
                        }
                    } else {
                        out.push(one(format!("{win}\\{}", w.trim_matches('"'))));
                    }
                }
                let mut subs = matching(&dir, "*", true);
                subs.reverse();
                for s in subs {
                    dirs.push((dir.join(&s), format!("{win}\\{s}")));
                }
            }
            out
        }
        other => return Err(format!("for /{other} : non pris en charge")),
    })
}
