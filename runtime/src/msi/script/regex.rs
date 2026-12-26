//! Expressions régulières des scripts (`/…/g` de JScript, objet `RegExp`
//! de VBScript), d'après la syntaxe publique d'ECMAScript 3 : classes,
//! quantificateurs gourmands ou non, groupes capturants ou non,
//! alternatives, ancres, `\b`, références arrière. Recherche par retour
//! arrière, sur les caractères.
//!
//! Le même moteur sert `System.Text.RegularExpressions` du .NET intégré
//! (#733) par `Regex::new_dotnet`, qui lit en plus la syntaxe .NET décrite
//! sur Microsoft Learn (« Regular Expression Language - Quick Reference ») :
//! groupes nommés `(?<nom>…)` numérotés après les groupes anonymes, groupes
//! atomiques `(?>…)`, assertions arrière `(?<=…)` et `(?<!…)`, options en
//! ligne `(?imnsx-imnsx)`, commentaires `(?#…)`, ancres `\A`, `\z`, `\Z`,
//! `\G`, `\k<nom>`, catégories `\p{…}`, classes Unicode pour `\d`, `\w` et
//! `\s`, options Singleline, ExplicitCapture et IgnorePatternWhitespace.

/// Prédicat de classe Unicode (dialecte .NET).
#[derive(Debug, Clone)]
enum Pred {
    Digit,
    Word,
    Space,
    /// `\p{…}` : catégorie générale ou bloc nommé.
    Category(String),
}

/// Fin de ligne pour `$` : ECMAScript (`\n` ou `\r` en multiligne) ou .NET
/// (fin, ou avant un `\n` final ; `\n` seulement en multiligne).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Dialect {
    Ecma,
    Net,
}

#[derive(Debug, Clone)]
enum Re {
    /// Caractère, insensible à la casse.
    Char(char, bool),
    /// `.` : 0 ECMAScript (ni `\n` ni `\r`), 1 .NET (pas `\n`), 2 tout.
    Any(u8),
    /// Intervalles, prédicats (avec leur négation), négation, casse.
    Class(Vec<(char, char)>, Vec<(Pred, bool)>, bool, bool),
    /// `^` : dialecte, multiligne.
    Start(Dialect, bool),
    /// `$` : dialecte, multiligne.
    End(Dialect, bool),
    /// `\A`.
    StartAbs,
    /// `\z`.
    EndAbs,
    /// `\Z` : fin, ou avant un `\n` final.
    EndZ,
    /// `\G` : là où la recherche a commencé.
    Contiguous,
    WordB(bool),
    Group(Box<Re>, Option<usize>),
    /// Assertion : positive ?, vers l'arrière ?
    Look(Box<Re>, bool, bool),
    /// Groupe atomique `(?>…)`.
    Atomic(Box<Re>),
    Cat(Vec<Re>),
    Alt(Vec<Re>),
    Rep(Box<Re>, u32, u32, bool),
    /// Référence arrière, insensible à la casse.
    BackRef(usize, bool),
}

#[derive(Debug, Clone)]
pub struct Regex {
    re: Re,
    groups: usize,
    /// Noms des groupes, indexés par numéro (« 0 », « 1 », « nom »…).
    pub names: Vec<String>,
    /// Début de la recherche en cours, pour `\G`.
    start: std::cell::Cell<usize>,
    /// Dialecte .NET : une référence à un groupe non capturé échoue.
    net: bool,
    /// Garde de la recherche en cours (profondeur, délai).
    guard: Guard,
}

/// Raison d'une recherche interrompue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Abort {
    /// Retours arrière trop profonds pour la pile : un texte très long
    /// sous une répétition faisait déborder la pile et tuait le processus.
    Depth,
    /// Délai de la recherche dépassé (matchTimeout de .NET).
    Timeout,
}

/// Profondeur de récursion permise par défaut : tient dans les 256 Mo de
/// pile des fils qui lancent une recherche (scripts, .NET).
pub const DEFAULT_DEPTH: usize = 100_000;

/// Plus grand numéro de groupe explicite `(?<n>…)` accepté : chaque
/// recherche réserve une case par groupe jusqu'au plus grand numéro.
pub const MAX_GROUP_NUMBER: usize = 10_000;

#[derive(Debug, Clone)]
struct Guard {
    depth: std::cell::Cell<usize>,
    limit: std::cell::Cell<usize>,
    steps: std::cell::Cell<u64>,
    deadline: std::cell::Cell<Option<std::time::Instant>>,
    aborted: std::cell::Cell<Option<Abort>>,
}

impl Default for Guard {
    fn default() -> Self {
        Guard {
            depth: std::cell::Cell::new(0),
            limit: std::cell::Cell::new(DEFAULT_DEPTH),
            steps: std::cell::Cell::new(0),
            deadline: std::cell::Cell::new(None),
            aborted: std::cell::Cell::new(None),
        }
    }
}

pub type Caps = Vec<Option<(usize, usize)>>;

/// Base des numéros provisoires des groupes nommés, renumérotés après coup.
const NAMED: usize = 1 << 40;

/// Options en vigueur pendant la lecture du motif.
#[derive(Clone, Copy)]
struct Flags {
    icase: bool,
    multi: bool,
    single: bool,
    explicit: bool,
    spaces: bool,
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    groups: usize,
    dialect: Dialect,
    f: Flags,
    /// Noms des groupes nommés, dans l'ordre d'apparition.
    named: Vec<String>,
    /// Noms qu'un groupe définit vraiment (`\k<…>` peut les devancer).
    defined: Vec<String>,
}

fn ecma_class(c: char) -> Option<(Vec<(char, char)>, bool)> {
    let digits = vec![('0', '9')];
    let word = vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')];
    let space = vec![
        (' ', ' '),
        ('\t', '\r'),
        ('\u{a0}', '\u{a0}'),
        ('\u{2028}', '\u{2029}'),
        ('\u{feff}', '\u{feff}'),
    ];
    Some(match c {
        'd' => (digits, false),
        'D' => (digits, true),
        'w' => (word, false),
        'W' => (word, true),
        's' => (space, false),
        'S' => (space, true),
        _ => return None,
    })
}

fn net_class(c: char) -> Option<(Pred, bool)> {
    Some(match c {
        'd' => (Pred::Digit, false),
        'D' => (Pred::Digit, true),
        'w' => (Pred::Word, false),
        'W' => (Pred::Word, true),
        's' => (Pred::Space, false),
        'S' => (Pred::Space, true),
        _ => return None,
    })
}

fn plain_escape(c: char) -> char {
    match c {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'f' => '\u{c}',
        'v' => '\u{b}',
        '0' => '\0',
        'e' => '\u{1b}',
        'a' => '\u{7}',
        o => o,
    }
}

/// Caractère de mot au sens .NET : lettre, marque, chiffre décimal ou
/// ponctuation de liaison (approché avec les propriétés de Rust).
fn net_word(c: char) -> bool {
    c.is_alphanumeric()
        || c == '_'
        || matches!(
            c,
            '\u{203f}' | '\u{2040}' | '\u{2054}' | '\u{fe33}' | '\u{fe34}' | '\u{fe4d}'
                ..='\u{fe4f}' | '\u{ff3f}'
        )
        || is_mark(c)
}

/// Marques combinantes (Mn, Mc, Me) des blocs les plus courants.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{483}'..='\u{489}' | '\u{591}'..='\u{5bd}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{900}'..='\u{903}' | '\u{93a}'..='\u{94f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe20}'..='\u{fe2f}')
}

fn is_symbol(c: char) -> bool {
    if c.is_ascii() {
        return "$+<=>^`|~".contains(c);
    }
    matches!(c, '\u{a2}'..='\u{a9}' | '\u{ac}' | '\u{ae}'..='\u{b1}' | '\u{b4}' | '\u{b8}' | '\u{d7}' | '\u{f7}' | '\u{2044}' | '\u{20a0}'..='\u{20cf}' | '\u{2100}'..='\u{214f}' | '\u{2190}'..='\u{23ff}' | '\u{2500}'..='\u{27bf}' | '\u{2900}'..='\u{2bff}')
}

fn is_punct(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation() && !is_symbol(c);
    }
    matches!(c, '\u{a1}' | '\u{a7}' | '\u{ab}' | '\u{b6}' | '\u{b7}' | '\u{bb}' | '\u{bf}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{2043}' | '\u{2045}'..='\u{205e}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}')
}

/// `\p{nom}` : catégories générales (approchées) et quelques blocs nommés.
fn category(name: &str, c: char) -> bool {
    let block = |a: u32, b: u32| (a..=b).contains(&(c as u32));
    match name {
        "L" => c.is_alphabetic() && !c.is_numeric() && !is_mark(c),
        "Lu" => c.is_uppercase(),
        "Ll" => c.is_lowercase(),
        "Lt" => matches!(c, '\u{1c5}' | '\u{1c8}' | '\u{1cb}' | '\u{1f2}'),
        "Lm" | "Lo" => {
            c.is_alphabetic() && !c.is_uppercase() && !c.is_lowercase() && !c.is_numeric()
        }
        "M" | "Mn" | "Mc" | "Me" => is_mark(c),
        "N" => c.is_numeric(),
        "Nd" => {
            c.is_numeric() && c.to_digit(10).is_some()
                || c.is_numeric()
                    && !matches!(c, '\u{b2}' | '\u{b3}' | '\u{b9}' | '\u{bc}'..='\u{be}' | '\u{2150}'..='\u{218f}' | '\u{2460}'..='\u{24ff}')
        }
        "Nl" => block(0x2160, 0x2188),
        "No" => {
            matches!(c, '\u{b2}' | '\u{b3}' | '\u{b9}' | '\u{bc}'..='\u{be}' | '\u{2460}'..='\u{24ff}')
        }
        "P" | "Po" => is_punct(c),
        "Pc" => matches!(
            c,
            '_' | '\u{203f}' | '\u{2040}' | '\u{2054}' | '\u{fe33}' | '\u{fe34}' | '\u{fe4d}'
                ..='\u{fe4f}' | '\u{ff3f}'
        ),
        "Pd" => matches!(
            c,
            '-' | '\u{2010}'
                ..='\u{2015}'
                    | '\u{2e3a}'
                    | '\u{2e3b}'
                    | '\u{301c}'
                    | '\u{fe58}'
                    | '\u{fe63}'
                    | '\u{ff0d}'
        ),
        "Ps" => matches!(
            c,
            '(' | '['
                | '{'
                | '\u{2045}'
                | '\u{3008}'
                | '\u{300a}'
                | '\u{300c}'
                | '\u{300e}'
                | '\u{3010}'
        ),
        "Pe" => matches!(
            c,
            ')' | ']'
                | '}'
                | '\u{2046}'
                | '\u{3009}'
                | '\u{300b}'
                | '\u{300d}'
                | '\u{300f}'
                | '\u{3011}'
        ),
        "Pi" => matches!(
            c,
            '\u{ab}' | '\u{2018}' | '\u{201b}' | '\u{201c}' | '\u{201f}' | '\u{2039}'
        ),
        "Pf" => matches!(c, '\u{bb}' | '\u{2019}' | '\u{201d}' | '\u{203a}'),
        "S" | "Sm" | "Sc" | "Sk" | "So" => match name {
            "Sc" => matches!(c, '$' | '\u{a2}'..='\u{a5}' | '\u{20a0}'..='\u{20cf}'),
            "Sm" => {
                matches!(c, '+' | '<' | '=' | '>' | '|' | '~' | '\u{ac}' | '\u{b1}' | '\u{d7}' | '\u{f7}' | '\u{2190}'..='\u{21ff}' | '\u{2200}'..='\u{22ff}')
            }
            _ => is_symbol(c),
        },
        "Z" => c.is_whitespace() && !c.is_control(),
        "Zs" => c.is_whitespace() && !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}'),
        "Zl" => c == '\u{2028}',
        "Zp" => c == '\u{2029}',
        "C" | "Cc" => c.is_control(),
        "Cf" => {
            matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
        }
        "Co" => block(0xe000, 0xf8ff),
        "IsBasicLatin" => block(0, 0x7f),
        "IsLatin-1Supplement" => block(0x80, 0xff),
        "IsLatinExtended-A" => block(0x100, 0x17f),
        "IsLatinExtended-B" => block(0x180, 0x24f),
        "IsGreek" | "IsGreekandCoptic" => block(0x370, 0x3ff),
        "IsCyrillic" => block(0x400, 0x4ff),
        "IsHebrew" => block(0x590, 0x5ff),
        "IsArabic" => block(0x600, 0x6ff),
        "IsCJKUnifiedIdeographs" => block(0x4e00, 0x9fff),
        "IsHiragana" => block(0x3040, 0x309f),
        "IsKatakana" => block(0x30a0, 0x30ff),
        "IsHangulSyllables" => block(0xac00, 0xd7af),
        "IsGeneralPunctuation" => block(0x2000, 0x206f),
        "IsCurrencySymbols" => block(0x20a0, 0x20cf),
        "IsArrows" => block(0x2190, 0x21ff),
        "IsMathematicalOperators" => block(0x2200, 0x22ff),
        "IsPrivateUseArea" | "IsPrivateUse" => block(0xe000, 0xf8ff),
        _ => false,
    }
}

fn known_category(name: &str) -> bool {
    const ALL: &[&str] = &[
        "L", "Lu", "Ll", "Lt", "Lm", "Lo", "M", "Mn", "Mc", "Me", "N", "Nd", "Nl", "No", "P", "Pc",
        "Pd", "Ps", "Pe", "Pi", "Pf", "Po", "S", "Sm", "Sc", "Sk", "So", "Z", "Zs", "Zl", "Zp",
        "C", "Cc", "Cf", "Cs", "Co", "Cn",
    ];
    ALL.contains(&name) || name.starts_with("Is")
}

impl Pred {
    fn test(&self, c: char) -> bool {
        match self {
            Pred::Digit => category("Nd", c),
            Pred::Word => net_word(c),
            Pred::Space => c.is_whitespace(),
            Pred::Category(n) => category(n, c),
        }
    }
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn net(&self) -> bool {
        self.dialect == Dialect::Net
    }

    /// IgnorePatternWhitespace : blancs et commentaires `#…` sautés.
    fn skip_spaces(&mut self) {
        if !self.f.spaces {
            return;
        }
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.i += 1;
            } else if c == '#' {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
    }

    fn alt(&mut self) -> Result<Re, String> {
        let saved = self.f;
        let mut branches = vec![self.cat()?];
        while self.peek() == Some('|') {
            self.i += 1;
            branches.push(self.cat()?);
        }
        // Une option en ligne `(?i)` vaut jusqu'à la fin du groupe.
        self.f = saved;
        Ok(if branches.len() == 1 {
            branches.pop().unwrap()
        } else {
            Re::Alt(branches)
        })
    }

    fn cat(&mut self) -> Result<Re, String> {
        let mut items = Vec::new();
        loop {
            self.skip_spaces();
            let Some(c) = self.peek() else { break };
            if c == '|' || c == ')' {
                break;
            }
            if let Some(atom) = self.atom()? {
                self.skip_spaces();
                items.push(self.quant(atom)?);
            }
        }
        Ok(Re::Cat(items))
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        self.s[start..self.i]
            .iter()
            .collect::<String>()
            .parse()
            .ok()
    }

    fn quant(&mut self, atom: Re) -> Result<Re, String> {
        let (min, max) = match self.peek() {
            Some('*') => (0, u32::MAX),
            Some('+') => (1, u32::MAX),
            Some('?') => (0, 1),
            Some('{') => {
                let save = self.i;
                self.i += 1;
                let Some(min) = self.number() else {
                    self.i = save;
                    return Ok(atom);
                };
                let max = if self.peek() == Some(',') {
                    self.i += 1;
                    self.number().unwrap_or(u32::MAX)
                } else {
                    min
                };
                if self.peek() != Some('}') {
                    self.i = save;
                    return Ok(atom);
                }
                if min > max {
                    return Err("bornes de répétition dans le désordre".into());
                }
                (min, max) // le `}` est consommé plus bas
            }
            _ => return Ok(atom),
        };
        self.i += 1;
        let greedy = if self.peek() == Some('?') {
            self.i += 1;
            false
        } else {
            true
        };
        if self.net() && matches!(self.peek(), Some('*' | '+' | '?')) {
            return Err("quantificateur imbriqué".into());
        }
        Ok(Re::Rep(Box::new(atom), min, max, greedy))
    }

    /// Nom de groupe jusqu'au délimiteur `end`.
    fn name(&mut self, end: char) -> Result<String, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c != end) {
            let c = self.peek().unwrap();
            if !(c.is_alphanumeric() || c == '_') {
                return Err(format!("caractère « {c} » interdit dans un nom de groupe"));
            }
            self.i += 1;
        }
        if self.peek() != Some(end) || self.i == start {
            return Err("nom de groupe incomplet".into());
        }
        let n: String = self.s[start..self.i].iter().collect();
        self.i += 1;
        Ok(n)
    }

    /// Numéro (provisoire pour un nom) d'un groupe nommé.
    fn named_slot(&mut self, n: &str) -> Result<usize, String> {
        if n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() {
            return match n.parse::<usize>() {
                Ok(k) if k <= MAX_GROUP_NUMBER => Ok(k),
                _ => Err(format!("numéro de groupe {n} trop grand")),
            };
        }
        Ok(match self.named.iter().position(|x| x == n) {
            Some(p) => NAMED + p,
            None => {
                self.named.push(n.to_string());
                NAMED + self.named.len() - 1
            }
        })
    }

    /// Lettres d'options `imnsx` ; rend vrai si `:` suit (groupe), faux si `)`.
    fn options(&mut self) -> Result<bool, String> {
        let mut on = true;
        loop {
            let c = self.peek().ok_or("options en ligne incomplètes")?;
            self.i += 1;
            match c {
                '-' => on = false,
                'i' => self.f.icase = on,
                'm' => self.f.multi = on,
                'n' => self.f.explicit = on,
                's' => self.f.single = on,
                'x' => self.f.spaces = on,
                ':' => return Ok(true),
                ')' => return Ok(false),
                o => return Err(format!("option en ligne « {o} » inconnue")),
            }
        }
    }

    fn group(&mut self) -> Result<Option<Re>, String> {
        let saved = self.f;
        let mut slot: Option<usize> = None;
        let mut look: Option<(bool, bool)> = None;
        let mut atomic = false;
        if self.peek() == Some('?') {
            let next = self.s.get(self.i + 1).copied();
            match next {
                Some(':') => self.i += 2,
                Some('=') => {
                    self.i += 2;
                    look = Some((true, false));
                }
                Some('!') => {
                    self.i += 2;
                    look = Some((false, false));
                }
                Some('>') if self.net() => {
                    self.i += 2;
                    atomic = true;
                }
                Some('#') if self.net() => {
                    while self.peek().is_some_and(|c| c != ')') {
                        self.i += 1;
                    }
                    if self.peek() != Some(')') {
                        return Err("commentaire non fermé".into());
                    }
                    self.i += 1;
                    return Ok(None);
                }
                Some('<') if self.net() && matches!(self.s.get(self.i + 2), Some('=' | '!')) => {
                    look = Some((self.s[self.i + 2] == '=', true));
                    self.i += 3;
                }
                Some('<' | '\'') if self.net() => {
                    let end = if next == Some('<') { '>' } else { '\'' };
                    self.i += 2;
                    let n = self.name(end)?;
                    slot = Some(self.named_slot(&n)?);
                    self.defined.push(n);
                }
                Some(c) if self.net() && "imnsx-".contains(c) => {
                    self.i += 1;
                    if !self.options()? {
                        // `(?i)` : vaut pour la suite du groupe englobant.
                        return Ok(None);
                    }
                }
                _ => return Err("groupe non reconnu".into()),
            }
        } else if !self.f.explicit {
            self.groups += 1;
            slot = Some(self.groups);
        }
        let inner = self.alt()?;
        if self.peek() != Some(')') {
            return Err("parenthèse non fermée".into());
        }
        self.i += 1;
        self.f = saved;
        Ok(Some(match (look, atomic) {
            (Some((pos, behind)), _) => Re::Look(Box::new(inner), pos, behind),
            (None, true) => Re::Atomic(Box::new(inner)),
            _ => Re::Group(Box::new(inner), slot),
        }))
    }

    /// `\p{…}` ou `\P{…}` : nom de la catégorie.
    fn prop(&mut self) -> Result<String, String> {
        if self.peek() != Some('{') {
            return Err("\\p sans accolade".into());
        }
        self.i += 1;
        let start = self.i;
        while self.peek().is_some_and(|c| c != '}') {
            self.i += 1;
        }
        if self.peek() != Some('}') {
            return Err("\\p non fermé".into());
        }
        let n: String = self.s[start..self.i].iter().collect();
        self.i += 1;
        if !known_category(&n) {
            return Err(format!("catégorie Unicode « {n} » inconnue"));
        }
        Ok(n)
    }

    fn atom(&mut self) -> Result<Option<Re>, String> {
        let c = self.peek().ok_or("motif incomplet")?;
        self.i += 1;
        let ic = self.f.icase;
        Ok(Some(match c {
            '.' => Re::Any(match self.dialect {
                Dialect::Ecma => 0,
                Dialect::Net if self.f.single => 2,
                Dialect::Net => 1,
            }),
            '^' => Re::Start(self.dialect, self.f.multi),
            '$' => Re::End(self.dialect, self.f.multi),
            '(' => return self.group(),
            '[' => self.class()?,
            '*' | '+' | '?' if self.net() => {
                return Err(format!("quantificateur « {c} » sans rien à répéter"))
            }
            ')' => return Err("parenthèse fermante en trop".into()),
            '\\' => {
                let e = self.peek().ok_or("\\ final")?;
                self.i += 1;
                if self.net() {
                    if let Some((p, neg)) = net_class(e) {
                        return Ok(Some(Re::Class(Vec::new(), vec![(p, false)], neg, false)));
                    }
                    match e {
                        'A' => return Ok(Some(Re::StartAbs)),
                        'z' => return Ok(Some(Re::EndAbs)),
                        'Z' => return Ok(Some(Re::EndZ)),
                        'G' => return Ok(Some(Re::Contiguous)),
                        'p' | 'P' => {
                            let n = self.prop()?;
                            return Ok(Some(Re::Class(
                                Vec::new(),
                                vec![(Pred::Category(n), false)],
                                e == 'P',
                                false,
                            )));
                        }
                        'k' => {
                            let end = match self.peek() {
                                Some('<') => '>',
                                Some('\'') => '\'',
                                _ => return Err("\\k sans nom".into()),
                            };
                            self.i += 1;
                            let n = self.name(end)?;
                            let slot = self.named_slot(&n)?;
                            return Ok(Some(Re::BackRef(slot, ic)));
                        }
                        'c' => {
                            let l = self.peek().ok_or("\\c final")?;
                            self.i += 1;
                            return Ok(Some(Re::Char(
                                char::from_u32(l.to_ascii_uppercase() as u32 ^ 0x40).unwrap_or(l),
                                ic,
                            )));
                        }
                        '0' => {
                            // \0 puis jusqu'à deux chiffres octaux.
                            let mut v = 0u32;
                            let mut n = 0;
                            while n < 2 && self.peek().is_some_and(|c| ('0'..='7').contains(&c)) {
                                v = v * 8 + self.peek().unwrap().to_digit(8).unwrap();
                                self.i += 1;
                                n += 1;
                            }
                            return Ok(Some(Re::Char(char::from_u32(v).unwrap(), ic)));
                        }
                        _ => {}
                    }
                }
                if let Some((r, neg)) = ecma_class(e) {
                    Re::Class(r, Vec::new(), neg, false)
                } else if e == 'b' {
                    Re::WordB(true)
                } else if e == 'B' {
                    Re::WordB(false)
                } else if e.is_ascii_digit() && e != '0' {
                    self.i -= 1;
                    Re::BackRef(self.number().unwrap_or(0) as usize, ic)
                } else if e == 'x' || e == 'u' {
                    Re::Char(self.hex(if e == 'x' { 2 } else { 4 }), ic)
                } else if self.net() && e.is_ascii_alphabetic() && !"nrtfve".contains(e) {
                    return Err(format!("séquence d'échappement « \\{e} » inconnue"));
                } else {
                    Re::Char(plain_escape(e), ic)
                }
            }
            o => Re::Char(o, ic),
        }))
    }

    fn hex(&mut self, n: usize) -> char {
        let digits: String = self.s[self.i..(self.i + n).min(self.s.len())]
            .iter()
            .collect();
        match u32::from_str_radix(&digits, 16)
            .ok()
            .and_then(char::from_u32)
        {
            Some(c) if digits.len() == n => {
                self.i += n;
                c
            }
            _ => 'x',
        }
    }

    fn class(&mut self) -> Result<Re, String> {
        let mut neg = false;
        if self.peek() == Some('^') {
            neg = true;
            self.i += 1;
        }
        let mut ranges = Vec::new();
        let mut preds = Vec::new();
        let mut first = true;
        loop {
            let c = self.peek().ok_or("crochet non fermé")?;
            self.i += 1;
            if c == ']' && !first {
                break;
            }
            first = false;
            let lo = if c == '\\' {
                let e = self.peek().ok_or("\\ final")?;
                self.i += 1;
                if self.net() {
                    if let Some(p) = net_class(e) {
                        preds.push(p);
                        continue;
                    }
                    if e == 'p' || e == 'P' {
                        let n = self.prop()?;
                        preds.push((Pred::Category(n), e == 'P'));
                        continue;
                    }
                }
                if let Some((r, n)) = ecma_class(e) {
                    if n {
                        // \D, \W, \S dans une classe : complément approché.
                        let mut prev = '\0';
                        for (a, b) in {
                            let mut r = r.clone();
                            r.sort();
                            r
                        } {
                            if a > prev {
                                ranges.push((prev, char::from_u32(a as u32 - 1).unwrap_or(prev)));
                            }
                            prev = char::from_u32(b as u32 + 1).unwrap_or(b);
                        }
                        ranges.push((prev, char::MAX));
                    } else {
                        ranges.extend(r);
                    }
                    continue;
                }
                if e == 'b' {
                    '\u{8}'
                } else if e == 'x' || e == 'u' {
                    self.hex(if e == 'x' { 2 } else { 4 })
                } else {
                    plain_escape(e)
                }
            } else {
                c
            };
            if self.peek() == Some('-') && self.s.get(self.i + 1).is_some_and(|&n| n != ']') {
                if self.net() && self.s.get(self.i + 1) == Some(&'[') {
                    return Err("soustraction de classes non prise en charge".into());
                }
                self.i += 1;
                let mut hi = self.peek().unwrap();
                self.i += 1;
                if hi == '\\' {
                    let e = self.peek().unwrap_or('\\');
                    self.i += 1;
                    hi = if e == 'x' || e == 'u' {
                        self.hex(if e == 'x' { 2 } else { 4 })
                    } else {
                        plain_escape(e)
                    };
                }
                if hi < lo {
                    return Err("intervalle de classe dans le désordre".into());
                }
                ranges.push((lo, hi));
            } else {
                ranges.push((lo, lo));
            }
        }
        Ok(Re::Class(ranges, preds, neg, self.f.icase))
    }
}

/// Renumérote les groupes nommés après les anonymes (règle .NET).
fn renumber(re: &mut Re, map: &dyn Fn(usize) -> usize) {
    match re {
        Re::Group(inner, idx) => {
            if let Some(n) = idx {
                *n = map(*n);
            }
            renumber(inner, map);
        }
        Re::BackRef(n, _) => *n = map(*n),
        Re::Look(inner, ..) | Re::Atomic(inner) | Re::Rep(inner, ..) => renumber(inner, map),
        Re::Cat(items) | Re::Alt(items) => items.iter_mut().for_each(|r| renumber(r, map)),
        _ => {}
    }
}

fn max_group(re: &Re) -> usize {
    match re {
        Re::Group(inner, idx) => idx.unwrap_or(0).max(max_group(inner)),
        Re::Look(inner, ..) | Re::Atomic(inner) | Re::Rep(inner, ..) => max_group(inner),
        Re::Cat(items) | Re::Alt(items) => items.iter().map(max_group).max().unwrap_or(0),
        _ => 0,
    }
}

fn is_word(c: Option<&char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || *c == '_')
}

/// Options de `System.Text.RegularExpressions.RegexOptions`.
pub const OPT_IGNORE_CASE: u32 = 1;
pub const OPT_MULTILINE: u32 = 2;
pub const OPT_EXPLICIT_CAPTURE: u32 = 4;
pub const OPT_SINGLELINE: u32 = 16;
pub const OPT_IGNORE_PATTERN_WHITESPACE: u32 = 32;
pub const OPT_ECMASCRIPT: u32 = 256;

impl Regex {
    pub fn new(pattern: &str, flags: &str) -> Result<Regex, String> {
        let chars: Vec<char> = pattern.chars().collect();
        let f = Flags {
            icase: flags.contains('i'),
            multi: flags.contains('m'),
            single: false,
            explicit: false,
            spaces: false,
        };
        Self::build(&chars, Dialect::Ecma, f).map_err(|e| {
            if e.starts_with("expression") {
                e
            } else {
                format!("expression régulière incorrecte : {pattern}")
            }
        })
    }

    /// Motif au sens de .NET (`RegexOptions` dans `options`). Les chaînes
    /// .NET sont en UTF-16 : l'appelant passe une unité par caractère.
    pub fn new_dotnet(pattern: &[char], options: u32) -> Result<Regex, String> {
        let f = Flags {
            icase: options & OPT_IGNORE_CASE != 0,
            multi: options & OPT_MULTILINE != 0,
            single: options & OPT_SINGLELINE != 0,
            explicit: options & OPT_EXPLICIT_CAPTURE != 0,
            spaces: options & OPT_IGNORE_PATTERN_WHITESPACE != 0,
        };
        let dialect = if options & OPT_ECMASCRIPT != 0 {
            Dialect::Ecma
        } else {
            Dialect::Net
        };
        Self::build(pattern, dialect, f)
    }

    fn build(chars: &[char], dialect: Dialect, f: Flags) -> Result<Regex, String> {
        let mut p = Parser {
            s: chars,
            i: 0,
            groups: 0,
            dialect,
            f,
            named: Vec::new(),
            defined: Vec::new(),
        };
        let mut re = p.alt()?;
        if let Some(n) = p.named.iter().find(|n| !p.defined.contains(n)) {
            return Err(format!("référence au groupe « {n} » inexistant"));
        }
        if p.i != chars.len() {
            return Err(if p.peek() == Some(')') {
                "parenthèse fermante en trop".into()
            } else {
                "expression régulière incorrecte".into()
            });
        }
        // Groupes anonymes 1..n, puis nommés dans l'ordre d'apparition
        // (les noms numériques gardent leur numéro).
        let unnamed = p.groups;
        let explicit_max = {
            let mut m = unnamed;
            fn numeric(re: &Re, m: &mut usize) {
                match re {
                    Re::Group(inner, idx) => {
                        if let Some(n) = idx {
                            if *n < NAMED {
                                *m = (*m).max(*n);
                            }
                        }
                        numeric(inner, m);
                    }
                    Re::Look(inner, ..) | Re::Atomic(inner) | Re::Rep(inner, ..) => {
                        numeric(inner, m)
                    }
                    Re::Cat(items) | Re::Alt(items) => items.iter().for_each(|r| numeric(r, m)),
                    _ => {}
                }
            }
            numeric(&re, &mut m);
            m
        };
        let named = p.named.clone();
        let base = explicit_max;
        renumber(&mut re, &|n| {
            if n >= NAMED {
                base + 1 + (n - NAMED)
            } else {
                n
            }
        });
        let groups = max_group(&re).max(base + named.len());
        let mut names: Vec<String> = (0..=groups).map(|n| n.to_string()).collect();
        for (k, n) in named.iter().enumerate() {
            names[base + 1 + k] = n.clone();
        }
        // Référence arrière vers un groupe absent : erreur en .NET.
        if dialect == Dialect::Net {
            fn refs(re: &Re, max: usize) -> Result<(), String> {
                match re {
                    Re::BackRef(n, _) if *n > max => {
                        Err(format!("référence au groupe {n} inexistant"))
                    }
                    Re::Group(inner, _)
                    | Re::Look(inner, ..)
                    | Re::Atomic(inner)
                    | Re::Rep(inner, ..) => refs(inner, max),
                    Re::Cat(items) | Re::Alt(items) => items.iter().try_for_each(|r| refs(r, max)),
                    _ => Ok(()),
                }
            }
            refs(&re, groups)?;
        }
        Ok(Regex {
            re,
            groups,
            names,
            start: std::cell::Cell::new(0),
            net: dialect == Dialect::Net,
            guard: Guard::default(),
        })
    }

    fn same(a: char, b: char, icase: bool) -> bool {
        a == b || icase && a.to_lowercase().eq(b.to_lowercase())
    }

    fn in_class(c: char, ranges: &[(char, char)], preds: &[(Pred, bool)], icase: bool) -> bool {
        let test = |c: char| {
            ranges.iter().any(|&(a, b)| a <= c && c <= b)
                || preds.iter().any(|(p, neg)| p.test(c) != *neg)
        };
        test(c) || icase && (c.to_lowercase().any(test) || c.to_uppercase().any(test))
    }

    /// Un pas de la recherche, sous la garde : au-delà de la profondeur
    /// permise ou du délai, la recherche s'arrête sans correspondance et
    /// `aborted` dit pourquoi.
    fn m(
        &self,
        re: &Re,
        s: &[char],
        i: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        let g = &self.guard;
        if g.aborted.get().is_some() {
            return false;
        }
        let depth = g.depth.get() + 1;
        if depth > g.limit.get() {
            g.aborted.set(Some(Abort::Depth));
            return false;
        }
        let steps = g.steps.get().wrapping_add(1);
        g.steps.set(steps);
        if steps & 0xFFF == 0
            && g.deadline
                .get()
                .is_some_and(|d| std::time::Instant::now() >= d)
        {
            g.aborted.set(Some(Abort::Timeout));
            return false;
        }
        g.depth.set(depth);
        let r = self.step(re, s, i, caps, k);
        g.depth.set(depth - 1);
        r
    }

    fn step(
        &self,
        re: &Re,
        s: &[char],
        i: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        match re {
            Re::Char(c, ic) => s.get(i).is_some_and(|&x| Self::same(x, *c, *ic)) && k(i + 1, caps),
            Re::Any(kind) => {
                s.get(i).is_some_and(|&x| match kind {
                    0 => x != '\n' && x != '\r',
                    1 => x != '\n',
                    _ => true,
                }) && k(i + 1, caps)
            }
            Re::Class(r, p, neg, ic) => {
                s.get(i)
                    .is_some_and(|&x| Self::in_class(x, r, p, *ic) != *neg)
                    && k(i + 1, caps)
            }
            Re::Start(d, multi) => {
                let at = i == 0
                    || *multi
                        && match d {
                            Dialect::Ecma => matches!(s[i - 1], '\n' | '\r'),
                            Dialect::Net => s[i - 1] == '\n',
                        };
                at && k(i, caps)
            }
            Re::End(d, multi) => {
                let at = i == s.len()
                    || match d {
                        Dialect::Ecma => *multi && matches!(s[i], '\n' | '\r'),
                        Dialect::Net => s[i] == '\n' && (*multi || i + 1 == s.len()),
                    };
                at && k(i, caps)
            }
            Re::StartAbs => i == 0 && k(i, caps),
            Re::EndAbs => i == s.len() && k(i, caps),
            Re::EndZ => (i == s.len() || i + 1 == s.len() && s[i] == '\n') && k(i, caps),
            Re::Contiguous => i == self.start.get() && k(i, caps),
            Re::WordB(want) => {
                let at = is_word(i.checked_sub(1).and_then(|p| s.get(p))) != is_word(s.get(i));
                at == *want && k(i, caps)
            }
            Re::Group(inner, idx) => {
                let start = i;
                self.m(inner, s, i, caps, &mut |j, caps: &mut Caps| {
                    let Some(n) = idx else { return k(j, caps) };
                    let old = caps[*n];
                    caps[*n] = Some((start, j));
                    if k(j, caps) {
                        return true;
                    }
                    caps[*n] = old;
                    false
                })
            }
            Re::Look(inner, positive, behind) => {
                let mut probe = caps.clone();
                let found = if *behind {
                    // L'assertion arrière réussit si le motif finit
                    // exactement en `i` depuis un début quelconque.
                    (0..=i).rev().any(|j| {
                        let mut p = caps.clone();
                        let ok = self.m(inner, s, j, &mut p, &mut |e, _| e == i);
                        if ok {
                            probe = p;
                        }
                        ok
                    })
                } else {
                    self.m(inner, s, i, &mut probe, &mut |_, _| true)
                };
                if found == *positive {
                    if found {
                        *caps = probe;
                    }
                    k(i, caps)
                } else {
                    false
                }
            }
            Re::Atomic(inner) => {
                // Première façon de reconnaître le groupe, sans retour dedans.
                let mut probe = caps.clone();
                let mut end = None;
                if !self.m(inner, s, i, &mut probe, &mut |j, _| {
                    end = Some(j);
                    true
                }) {
                    return false;
                }
                let saved = std::mem::replace(caps, probe);
                if k(end.unwrap_or(i), caps) {
                    return true;
                }
                *caps = saved;
                false
            }
            Re::Cat(items) => self.seq(items, s, i, caps, k),
            Re::Alt(branches) => branches.iter().any(|b| self.m(b, s, i, caps, k)),
            Re::Rep(inner, min, max, greedy) => {
                self.rep(inner, *min, *max, *greedy, 0, s, i, caps, k)
            }
            Re::BackRef(n, ic) => {
                let Some(Some((a, b))) = caps.get(*n) else {
                    // ECMAScript : groupe non capturé, vide ; .NET : échec.
                    return !self.net && k(i, caps);
                };
                let len = b - a;
                if i + len > s.len() {
                    return false;
                }
                (0..len).all(|d| Self::same(s[a + d], s[i + d], *ic)) && k(i + len, caps)
            }
        }
    }

    fn seq(
        &self,
        items: &[Re],
        s: &[char],
        i: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        match items.split_first() {
            None => k(i, caps),
            Some((first, rest)) => self.m(first, s, i, caps, &mut |j, caps: &mut Caps| {
                self.seq(rest, s, j, caps, k)
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rep(
        &self,
        r: &Re,
        min: u32,
        max: u32,
        greedy: bool,
        count: u32,
        s: &[char],
        i: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        if count < min {
            return self.m(r, s, i, caps, &mut |j, caps: &mut Caps| {
                self.rep(r, min, max, greedy, count + 1, s, j, caps, k)
            });
        }
        if greedy {
            if count < max
                && self.m(r, s, i, caps, &mut |j, caps: &mut Caps| {
                    j != i && self.rep(r, min, max, greedy, count + 1, s, j, caps, k)
                })
            {
                return true;
            }
            k(i, caps)
        } else {
            k(i, caps)
                || count < max
                    && self.m(r, s, i, caps, &mut |j, caps: &mut Caps| {
                        j != i && self.rep(r, min, max, greedy, count + 1, s, j, caps, k)
                    })
        }
    }

    /// Première correspondance à partir de `from` (indices en caractères) :
    /// groupe 0 = toute la correspondance.
    pub fn find_at(&self, s: &[char], from: usize) -> Option<Caps> {
        self.find_guarded(s, from, DEFAULT_DEPTH, None)
            .unwrap_or(None)
    }

    /// Comme `find_at`, avec une profondeur de récursion et un délai :
    /// `Err` quand la recherche a dû s'arrêter.
    pub fn find_guarded(
        &self,
        s: &[char],
        from: usize,
        depth: usize,
        deadline: Option<std::time::Instant>,
    ) -> Result<Option<Caps>, Abort> {
        let g = &self.guard;
        g.depth.set(0);
        g.limit.set(depth);
        g.steps.set(0);
        g.deadline.set(deadline);
        g.aborted.set(None);
        let found = self.search(s, from);
        match g.aborted.get() {
            Some(a) => Err(a),
            None => Ok(found),
        }
    }

    fn search(&self, s: &[char], from: usize) -> Option<Caps> {
        self.start.set(from);
        for start in from..=s.len() {
            if self.guard.aborted.get().is_some() {
                return None;
            }
            let mut caps: Caps = vec![None; self.groups + 1];
            let mut end = None;
            if self.m(&self.re, s, start, &mut caps, &mut |j, _| {
                end = Some(j);
                true
            }) {
                caps[0] = Some((start, end.unwrap_or(start)));
                return Some(caps);
            }
        }
        None
    }

    pub fn is_match(&self, text: &str) -> bool {
        let s: Vec<char> = text.chars().collect();
        self.find_at(&s, 0).is_some()
    }

    /// Toutes les correspondances (ou la première).
    pub fn find_all(&self, s: &[char], global: bool) -> Vec<Caps> {
        let mut out = Vec::new();
        let mut at = 0;
        while at <= s.len() {
            let Some(caps) = self.find_at(s, at) else {
                break;
            };
            let (a, b) = caps[0].unwrap();
            at = if b == a { b + 1 } else { b };
            out.push(caps);
            if !global {
                break;
            }
        }
        out
    }

    /// Remplacement avec `$1`…`$99`, `$&`, `` $` ``, `$'` et `$$`.
    pub fn replace(&self, text: &str, with: &str, global: bool) -> String {
        let s: Vec<char> = text.chars().collect();
        let w: Vec<char> = with.chars().collect();
        let mut out = String::new();
        let mut last = 0;
        for caps in self.find_all(&s, global) {
            let (a, b) = caps[0].unwrap();
            out.extend(&s[last..a]);
            let mut i = 0;
            while i < w.len() {
                if w[i] == '$' && i + 1 < w.len() {
                    let n = w[i + 1];
                    match n {
                        '$' => {
                            out.push('$');
                            i += 2;
                            continue;
                        }
                        '&' => {
                            out.extend(&s[a..b]);
                            i += 2;
                            continue;
                        }
                        '`' => {
                            out.extend(&s[..a]);
                            i += 2;
                            continue;
                        }
                        '\'' => {
                            out.extend(&s[b..]);
                            i += 2;
                            continue;
                        }
                        d if d.is_ascii_digit() => {
                            let mut num = d.to_digit(10).unwrap() as usize;
                            let mut used = 2;
                            if let Some(d2) = w.get(i + 2).and_then(|c| c.to_digit(10)) {
                                if num * 10 + (d2 as usize) <= self.groups {
                                    num = num * 10 + d2 as usize;
                                    used = 3;
                                }
                            }
                            if num >= 1 && num <= self.groups {
                                if let Some((x, y)) = caps[num] {
                                    out.extend(&s[x..y]);
                                }
                                i += used;
                                continue;
                            }
                        }
                        _ => {}
                    }
                }
                out.push(w[i]);
                i += 1;
            }
            last = b;
        }
        out.extend(&s[last..]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{Abort, Regex, DEFAULT_DEPTH};

    #[test]
    fn regex_basics() {
        let r = Regex::new(r"^(\w+)-(\d{2,3})$", "").unwrap();
        assert!(r.is_match("abc-12"));
        assert!(!r.is_match("abc-1"));
        assert_eq!(r.replace("abc-123", "$2:$1", false), "123:abc");
        let r = Regex::new(r"\\", "g").unwrap();
        assert_eq!(r.replace(r"C:\a\b", "/", true), "C:/a/b");
        let r = Regex::new("a.*?b", "i").unwrap();
        assert_eq!(r.replace("xAzzbzzb", "-", false), "x-zzb");
        let r = Regex::new("[^0-9.]", "").unwrap();
        assert_eq!(
            r.replace("v1.2b", "", true),
            "v1.2b".replacen('v', "", 1).replacen('b', "", 1)
        );
        let r = Regex::new("(a|bc)+(?=d)", "").unwrap();
        assert!(r.is_match("abcad"));
        let r = Regex::new(r"(\w)\1", "").unwrap();
        assert!(r.is_match("hello"));
    }

    fn net(p: &str, o: u32) -> Regex {
        Regex::new_dotnet(&p.chars().collect::<Vec<_>>(), o).unwrap()
    }

    fn find(r: &Regex, s: &str) -> Option<String> {
        let c: Vec<char> = s.chars().collect();
        r.find_at(&c, 0).map(|caps| {
            let (a, b) = caps[0].unwrap();
            c[a..b].iter().collect()
        })
    }

    #[test]
    fn regex_dotnet() {
        // Groupes nommés numérotés après les anonymes.
        let r = net(r"(?<an>\d{4})-(\d\d)", 0);
        assert_eq!(r.names, vec!["0", "1", "an"]);
        let c: Vec<char> = "le 2026-12".chars().collect();
        let caps = r.find_at(&c, 0).unwrap();
        assert_eq!(caps[2], Some((3, 7)));
        assert_eq!(caps[1], Some((8, 10)));
        // Référence nommée, options en ligne, assertions arrière.
        assert!(net(r"(?<x>a)b\k<x>", 0)
            .find_at(&"aba".chars().collect::<Vec<_>>(), 0)
            .is_some());
        assert_eq!(find(&net(r"(?i)abc", 0), "xABCx").as_deref(), Some("ABC"));
        assert_eq!(
            find(&net(r"(?<=\$)\d+", 0), "prix $42").as_deref(),
            Some("42")
        );
        assert_eq!(find(&net(r"(?<!a)b", 0), "abcb").as_deref(), Some("b"));
        assert!(find(&net(r"(?<!a)b", 0), "ab").is_none());
        // Groupe atomique : pas de retour arrière dedans.
        assert!(find(&net(r"(?>a+)ab", 0), "aaab").is_none());
        assert!(find(&net(r"a+ab", 0), "aaab").is_some());
        // `.` et Singleline, `$` avant un \n final, \A et \z.
        assert!(find(&net(r"a.b", 0), "a\nb").is_none());
        assert!(find(&net(r"a.b", 16), "a\nb").is_some());
        assert!(find(&net(r"a.b", 0), "a\rb").is_some());
        assert!(find(&net(r"x$", 0), "x\n").is_some());
        assert!(find(&net(r"x\z", 0), "x\n").is_none());
        assert!(find(&net(r"\Ax", 0), "yx").is_none());
        // IgnorePatternWhitespace et commentaires.
        assert_eq!(
            find(&net("a b # commentaire\n c", 32), "abc").as_deref(),
            Some("abc")
        );
        assert_eq!(find(&net("a(?#note)b", 0), "ab").as_deref(), Some("ab"));
        // ExplicitCapture : les groupes anonymes ne capturent pas.
        assert_eq!(net("(a)(?<n>b)", 4).names, vec!["0", "n"]);
        // Classes Unicode.
        assert!(find(&net(r"^\w+$", 0), "été").is_some());
        assert!(find(&net(r"\p{Lu}", 0), "abcD").is_some());
        // Erreurs.
        assert!(Regex::new_dotnet(&"(a".chars().collect::<Vec<_>>(), 0).is_err());
        assert!(Regex::new_dotnet(&"*a".chars().collect::<Vec<_>>(), 0).is_err());
        assert!(Regex::new_dotnet(&r"\k<rien>".chars().collect::<Vec<_>>(), 0).is_err());
    }

    #[test]
    fn regex_garde() {
        // Numéro de groupe démesuré : refusé, sans allocation géante.
        assert!(Regex::new_dotnet(&"(?<99999999999>x)".chars().collect::<Vec<_>>(), 0).is_err());
        assert!(Regex::new_dotnet(&r"(x)\k<99999999999>".chars().collect::<Vec<_>>(), 0).is_err());
        assert!(Regex::new_dotnet(&"(?<12>x)".chars().collect::<Vec<_>>(), 0).is_ok());
        // Texte très long sous une répétition : arrêt propre, pas de
        // débordement de pile (fil à 256 Mo comme pour .NET et les scripts).
        let r = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(|| {
                let re = net("a*b?", 0);
                let long: Vec<char> = std::iter::repeat('a').take(1_000_000).collect();
                let court: Vec<char> = std::iter::repeat('a').take(20_000).collect();
                (
                    re.find_guarded(&long, 0, DEFAULT_DEPTH, None)
                        .map(|c| c.map(|c| c[0])),
                    re.find_guarded(&court, 0, DEFAULT_DEPTH, None)
                        .map(|c| c.map(|c| c[0])),
                )
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(r.0, Err(Abort::Depth));
        assert_eq!(r.1, Ok(Some(Some((0, 20_000)))));
        // Retours arrière exponentiels : le délai les arrête.
        let re = net("(a+)+$", 0);
        let s: Vec<char> = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaab".chars().collect();
        let t = std::time::Instant::now();
        let deadline = Some(t + std::time::Duration::from_millis(50));
        assert_eq!(
            re.find_guarded(&s, 0, DEFAULT_DEPTH, deadline).map(|_| ()),
            Err(Abort::Timeout)
        );
        assert!(t.elapsed() < std::time::Duration::from_secs(5));
    }
}
