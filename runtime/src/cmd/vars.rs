//! Variables de `cmd.exe` (partie 3, #675), d'après la documentation
//! publique de `set`, `setlocal` et `cmd /v` : expansion `%VAR%` avec ses
//! modificateurs, expansion retardée `!VAR!`, arithmétique de `set /a` et
//! variables dynamiques.

/// Applique un modificateur (`~début,longueur` ou `ancien=nouveau`) à une
/// valeur ; `None` si le modificateur est mal formé.
pub fn apply_modifier(value: &str, modifier: &str) -> Option<String> {
    if let Some(range) = modifier.strip_prefix('~') {
        let chars: Vec<char> = value.chars().collect();
        let n = chars.len() as i64;
        let (start, len) = match range.split_once(',') {
            Some((s, l)) => (parse_signed(s)?, Some(parse_signed(l)?)),
            None => (parse_signed(range)?, None),
        };
        let start = if start < 0 {
            (n + start).max(0)
        } else {
            start.min(n)
        };
        let end = match len {
            None => n,
            Some(l) if l < 0 => (n + l).max(start),
            Some(l) => (start + l).min(n),
        };
        return Some(
            chars[start as usize..end.max(start) as usize]
                .iter()
                .collect(),
        );
    }
    let (old, new) = modifier.split_once('=')?;
    if old.is_empty() {
        return None;
    }
    let lower = value.to_lowercase();
    if let Some(prefix) = old.strip_prefix('*') {
        // `*texte=nouveau` : tout jusqu'à la première occurrence comprise.
        if prefix.is_empty() {
            return None;
        }
        return Some(match lower.find(&prefix.to_lowercase()) {
            Some(at) => format!("{new}{}", &value[at + prefix.len()..]),
            None => value.to_string(),
        });
    }
    let needle = old.to_lowercase();
    let mut out = String::new();
    let mut i = 0;
    while let Some(at) = lower[i..].find(&needle) {
        out.push_str(&value[i..i + at]);
        out.push_str(new);
        i += at + needle.len();
    }
    out.push_str(&value[i..]);
    Some(out)
}

fn parse_signed(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return Some(0);
    }
    super::parse_number(s).map(|v| v as i64)
}

/// Expansion `%…%` de la ligne lue : une variable inconnue reste telle
/// quelle (règle de la ligne de commande), `%%` aussi.
pub fn expand_percent(line: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%').filter(|&e| e > 0) else {
            out.push('%');
            rest = after;
            continue;
        };
        let inner = &after[..end];
        let expanded = match inner.split_once(':') {
            Some((name, modifier)) => lookup(name).and_then(|v| apply_modifier(&v, modifier)),
            None => lookup(inner),
        };
        match expanded {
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
    out.push_str(rest);
    out
}

/// Expansion retardée `!…!`, au moment d'exécuter la commande : une
/// variable inconnue devient vide ; `^!` donne un `!`.
pub fn expand_delayed(text: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    if !text.contains('!') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '^' && chars.get(i + 1) == Some(&'!') {
            out.push('!');
            i += 2;
            continue;
        }
        if c != '!' {
            out.push(c);
            i += 1;
            continue;
        }
        let Some(len) = chars[i + 1..].iter().position(|&c| c == '!') else {
            // `!` seul : supprimé, comme le fait cmd.
            i += 1;
            continue;
        };
        let inner: String = chars[i + 1..i + 1 + len].iter().collect();
        let value = match inner.split_once(':') {
            Some((name, modifier)) => lookup(name).and_then(|v| apply_modifier(&v, modifier)),
            None => lookup(&inner),
        };
        out.push_str(&value.unwrap_or_default());
        i += len + 2;
    }
    out
}

/// Variables dynamiques documentées, quand l'environnement n'a pas de
/// variable du même nom.
pub fn dynamic(name: &str, errorlevel: i32) -> Option<String> {
    Some(match name.to_ascii_uppercase().as_str() {
        "ERRORLEVEL" => errorlevel.to_string(),
        "CD" => crate::paths::to_windows(&std::env::current_dir().ok()?),
        "CMDCMDLINE" => std::env::var("WINLUX_CMD_LINE").ok()?,
        "CMDEXTVERSION" => "2".into(),
        "RANDOM" => random_15().to_string(),
        "DATE" => date_time().0,
        "TIME" => date_time().1,
        _ => return None,
    })
}

fn random_15() -> u32 {
    let mut b = [0u8; 2];
    // SAFETY: tampon local de 2 octets.
    let n = unsafe { libc::getrandom(b.as_mut_ptr().cast(), 2, 0) };
    if n == 2 {
        (u16::from_le_bytes(b) & 0x7FFF) as u32
    } else {
        std::process::id() & 0x7FFF
    }
}

/// `%DATE%` et `%TIME%` à l'heure locale, sous la forme de la langue
/// (anglais des États-Unis : `mm/dd/yyyy` et point décimal ; ailleurs
/// `dd/mm/yyyy` et virgule).
fn date_time() -> (String, String) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as libc::time_t;
    // SAFETY: localtime_r écrit dans une structure locale.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm
    };
    let lang = std::env::var("LC_ALL")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("LC_TIME").ok().filter(|v| !v.is_empty()))
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();
    let us = lang.starts_with("en_US") || lang.is_empty() || lang == "C" || lang.starts_with("C.");
    let cs = now.subsec_millis() / 10;
    let (d, m, y) = (tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900);
    if us {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let day = DAYS[tm.tm_wday.clamp(0, 6) as usize];
        (
            format!("{day} {m:02}/{d:02}/{y}"),
            format!(
                "{:>2}:{:02}:{:02}.{cs:02}",
                tm.tm_hour, tm.tm_min, tm.tm_sec
            ),
        )
    } else {
        (
            format!("{d:02}/{m:02}/{y}"),
            format!(
                "{:>2}:{:02}:{:02},{cs:02}",
                tm.tm_hour, tm.tm_min, tm.tm_sec
            ),
        )
    }
}

// ---------- set /a ----------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(i32),
    Ident(String),
    Op(&'static str),
    Open,
    Close,
    Comma,
}

/// Erreur de `set /a`, avec le code que rend cmd.
#[derive(Debug, PartialEq, Eq)]
pub struct ArithError {
    pub message: String,
    pub code: i32,
}

/// Codes d'erreur documentés de `set /a`.
pub const ERR_SYNTAX: i32 = 1073750988;
pub const ERR_DIV_ZERO: i32 = 1073750993;
pub const ERR_MISSING_OPERAND: i32 = 1073750990;
pub const ERR_UNBALANCED: i32 = 1073750991;
pub const ERR_INVALID_NUMBER: i32 = 1073750992;

const OPS: [&str; 22] = [
    "<<=", ">>=", "*=", "/=", "%=", "+=", "-=", "&=", "^=", "|=", "<<", ">>", "*", "/", "%", "+",
    "-", "&", "^", "|", "=", "!",
];

fn tokenize(expr: &str) -> Result<Vec<Tok>, ArithError> {
    let chars: Vec<char> = expr.chars().filter(|&c| c != '"').collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let n = super::parse_number(&text).ok_or_else(|| ArithError {
                message: format!("{text} : nombre invalide (les nombres sont décimaux, hexadécimaux 0x… ou octaux 0…)."),
                code: ERR_INVALID_NUMBER,
            })?;
            toks.push(Tok::Num(n));
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' || c == '.' || c == '#' || c == '@' {
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !"()+-*/%<>&^|=!~,".contains(chars[i])
            {
                i += 1;
            }
            toks.push(Tok::Ident(chars[start..i].iter().collect()));
            continue;
        }
        match c {
            '(' => toks.push(Tok::Open),
            ')' => toks.push(Tok::Close),
            ',' => toks.push(Tok::Comma),
            '~' => toks.push(Tok::Op("~")),
            _ => {
                let rest: String = chars[i..(i + 3).min(chars.len())].iter().collect();
                let Some(op) = OPS.iter().find(|op| rest.starts_with(**op)) else {
                    return Err(ArithError {
                        message: "opérateur manquant dans l'expression.".into(),
                        code: ERR_SYNTAX,
                    });
                };
                toks.push(Tok::Op(op));
                i += op.len();
                continue;
            }
        }
        i += 1;
    }
    Ok(toks)
}

/// Accès aux variables pour `set /a`.
pub trait ArithVars {
    fn get(&self, name: &str) -> Option<String>;
    fn set(&mut self, name: &str, value: i32);
}

/// Calcule une expression de `set /a` (analyseur d'entiers écrit ici, rien
/// n'est exécuté) ; rend la valeur de la dernière
/// sous-expression (séparées par des virgules).
pub fn evaluate(expr: &str, vars: &mut dyn ArithVars) -> Result<i32, ArithError> {
    let toks = tokenize(expr)?;
    if toks.is_empty() {
        return Err(ArithError {
            message: "expression vide.".into(),
            code: ERR_SYNTAX,
        });
    }
    let mut p = Arith { toks, pos: 0, vars };
    let mut value = p.assign()?;
    while p.peek() == Some(&Tok::Comma) {
        p.pos += 1;
        value = p.assign()?;
    }
    if p.pos < p.toks.len() {
        let code = if p.peek() == Some(&Tok::Close) {
            ERR_UNBALANCED
        } else {
            ERR_SYNTAX
        };
        return Err(ArithError {
            message: "opérateur manquant ou parenthèse en trop.".into(),
            code,
        });
    }
    Ok(value)
}

struct Arith<'a> {
    toks: Vec<Tok>,
    pos: usize,
    vars: &'a mut dyn ArithVars,
}

/// Niveaux binaires, du plus faible au plus fort.
const LEVELS: [&[&str]; 6] = [
    &["|"],
    &["^"],
    &["&"],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "%"],
];

impl Arith<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn missing() -> ArithError {
        ArithError {
            message: "opérande manquant.".into(),
            code: ERR_MISSING_OPERAND,
        }
    }

    fn var(&self, name: &str) -> i32 {
        self.vars
            .get(name)
            .and_then(|v| super::parse_number(v.trim()))
            .unwrap_or(0)
    }

    fn assign(&mut self) -> Result<i32, ArithError> {
        if let (Some(Tok::Ident(name)), Some(Tok::Op(op))) = (
            self.toks.get(self.pos).cloned(),
            self.toks.get(self.pos + 1).cloned(),
        ) {
            if op.ends_with('=') && !matches!(op, "!") {
                self.pos += 2;
                let rhs = self.assign()?;
                let value = if op == "=" {
                    rhs
                } else {
                    binary(&op[..op.len() - 1], self.var(&name), rhs)?
                };
                self.vars.set(&name, value);
                return Ok(value);
            }
        }
        self.level(0)
    }

    fn level(&mut self, n: usize) -> Result<i32, ArithError> {
        if n == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.level(n + 1)?;
        while let Some(Tok::Op(op)) = self.peek().cloned() {
            if !LEVELS[n].contains(&op) {
                break;
            }
            self.pos += 1;
            let right = self.level(n + 1)?;
            left = binary(op, left, right)?;
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<i32, ArithError> {
        match self.peek().cloned() {
            Some(Tok::Op("-")) => {
                self.pos += 1;
                Ok(self.unary()?.wrapping_neg())
            }
            Some(Tok::Op("+")) => {
                self.pos += 1;
                self.unary()
            }
            Some(Tok::Op("!")) => {
                self.pos += 1;
                Ok((self.unary()? == 0) as i32)
            }
            Some(Tok::Op("~")) => {
                self.pos += 1;
                Ok(!self.unary()?)
            }
            Some(Tok::Open) => {
                self.pos += 1;
                let mut v = self.assign()?;
                while self.peek() == Some(&Tok::Comma) {
                    self.pos += 1;
                    v = self.assign()?;
                }
                if self.peek() != Some(&Tok::Close) {
                    return Err(ArithError {
                        message: "parenthèse fermante manquante.".into(),
                        code: ERR_UNBALANCED,
                    });
                }
                self.pos += 1;
                Ok(v)
            }
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(n)
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                Ok(self.var(&name))
            }
            _ => Err(Self::missing()),
        }
    }
}

fn binary(op: &str, a: i32, b: i32) -> Result<i32, ArithError> {
    let div_zero = || ArithError {
        message: "division par zéro.".into(),
        code: ERR_DIV_ZERO,
    };
    Ok(match op {
        "+" => a.wrapping_add(b),
        "-" => a.wrapping_sub(b),
        "*" => a.wrapping_mul(b),
        "/" => {
            if b == 0 {
                return Err(div_zero());
            }
            a.wrapping_div(b)
        }
        "%" => {
            if b == 0 {
                return Err(div_zero());
            }
            a.wrapping_rem(b)
        }
        "<<" => {
            if (0..32).contains(&b) {
                a.wrapping_shl(b as u32)
            } else {
                0
            }
        }
        ">>" => {
            if (0..32).contains(&b) {
                a >> b
            } else if a < 0 {
                -1
            } else {
                0
            }
        }
        "&" => a & b,
        "^" => a ^ b,
        "|" => a | b,
        _ => return Err(Arith::missing()),
    })
}

/// Expansion `%…%` d'une ligne de fichier de commandes : `%%` donne `%`,
/// `%0`…`%9`, `%*` et `%~…N` les paramètres, une variable inconnue devient
/// vide et un `%` seul disparaît.
pub fn expand_batch(
    line: &str,
    lookup: &dyn Fn(&str) -> Option<String>,
    param: &dyn Fn(usize, &str) -> String,
    star: &str,
) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        match chars.get(i + 1) {
            Some('%') => {
                out.push('%');
                i += 2;
            }
            Some('*') => {
                out.push_str(star);
                i += 2;
            }
            Some(d) if d.is_ascii_digit() => {
                out.push_str(&param(*d as usize - '0' as usize, ""));
                i += 2;
            }
            Some('~') => {
                // `%~dp0` : lettres de modificateurs puis un chiffre.
                let mut j = i + 2;
                while j < chars.len() && "fdpnxsatz".contains(chars[j]) {
                    j += 1;
                }
                match chars.get(j) {
                    Some(d) if d.is_ascii_digit() => {
                        let mods: String = chars[i + 2..j].iter().collect();
                        out.push_str(&param(
                            *d as usize - '0' as usize,
                            &if mods.is_empty() { "~".into() } else { mods },
                        ));
                        i = j + 1;
                    }
                    _ => {
                        // Variable de boucle `%~nx` : gardée pour `for`.
                        out.push('%');
                        i += 1;
                    }
                }
            }
            _ => {
                let rest: String = chars[i + 1..].iter().collect();
                match rest.find('%') {
                    Some(end) if end > 0 => {
                        let inner = &rest[..end];
                        let value = match inner.split_once(':') {
                            Some((name, m)) => lookup(name).and_then(|v| apply_modifier(&v, m)),
                            None => lookup(inner),
                        };
                        out.push_str(&value.unwrap_or_default());
                        i += 1 + inner.chars().count() + 1;
                    }
                    _ => i += 1,
                }
            }
        }
    }
    out
}

/// 32 bits aléatoires (noms de fichiers temporaires).
pub fn random_u32() -> u32 {
    let mut b = [0u8; 4];
    // SAFETY: tampon local de 4 octets.
    let n = unsafe { libc::getrandom(b.as_mut_ptr().cast(), 4, 0) };
    if n == 4 {
        u32::from_le_bytes(b)
    } else {
        std::process::id().rotate_left(16) ^ random_15()
    }
}
