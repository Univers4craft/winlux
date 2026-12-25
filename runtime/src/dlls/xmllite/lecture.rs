//! Analyseur de XmlLite (#3483) : découpe un document en la suite de nœuds
//! que rend `IXmlReader::Read`.
//!
//! Écrit d'après la recommandation XML 1.0 et « Namespaces in XML » du W3C,
//! et la documentation publique de XmlLite (types de nœuds, nœuds
//! d'espaces, éléments vides sans nœud de fin, attributs `xmlns`). Les codes
//! d'erreur sont ceux de xmllite.h (MX_E_*, WC_E_*, NC_E_*).
//!
//! Le document entier est analysé d'un coup ; une erreur coupe la suite
//! et n'est rendue qu'au `Read` qui l'atteint, comme une lecture au fil.

pub const NONE: u32 = 0;
pub const ELEMENT: u32 = 1;
pub const ATTRIBUTE: u32 = 2;
pub const TEXT: u32 = 3;
pub const CDATA: u32 = 4;
pub const PROCESSING_INSTRUCTION: u32 = 7;
pub const COMMENT: u32 = 8;
pub const DOCUMENT_TYPE: u32 = 10;
pub const WHITESPACE: u32 = 13;
pub const END_ELEMENT: u32 = 15;
pub const XML_DECLARATION: u32 = 17;

pub const MX_E_INPUTEND: i32 = -1072894463;
pub const WC_E_SYNTAX: i32 = -1072894419;
pub const WC_E_NAMECHARACTER: i32 = -1072894420;
pub const WC_E_GREATERTHAN: i32 = -1072894429;
pub const WC_E_QUOTE: i32 = -1072894428;
pub const WC_E_EQUAL: i32 = -1072894427;
pub const WC_E_LESSTHAN: i32 = -1072894426;
pub const WC_E_SEMICOLON: i32 = -1072894430;
pub const WC_E_DIGIT: i32 = -1072894424;
pub const WC_E_HEXDIGIT: i32 = -1072894425;
pub const WC_E_XMLCHARACTER: i32 = -1072894421;
pub const WC_E_ELEMENTMATCH: i32 = -1072894405;
pub const WC_E_ROOTELEMENT: i32 = -1072894406;
pub const WC_E_UNIQUEATTRIBUTE: i32 = -1072894404;
pub const WC_E_UNDECLAREDENTITY: i32 = -1072894393;
pub const WC_E_DTDPROHIBITED: i32 = -1072894385;
pub const NC_E_UNDECLAREDPREFIX: i32 = -1072894363;

pub const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";
pub const NS_XMLNS: &str = "http://www.w3.org/2000/xmlns/";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attr {
    pub prefix: String,
    pub local: String,
    pub ns: String,
    pub value: String,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub kind: u32,
    pub prefix: String,
    pub local: String,
    pub ns: String,
    pub value: String,
    pub attrs: Vec<Attr>,
    pub empty: bool,
    pub depth: u32,
    pub line: u32,
    pub col: u32,
}

pub fn qualified(prefix: &str, local: &str) -> String {
    if prefix.is_empty() {
        local.to_string()
    } else {
        format!("{prefix}:{local}")
    }
}

/// Erreur d'analyse : HRESULT, ligne et colonne (à partir de 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    pub hr: i32,
    pub line: u32,
    pub col: u32,
}

/// Réglages de lecture.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// XmlReaderProperty_DtdProcessing : DtdProcessing_Parse (1) accepte
    /// une déclaration de type, Prohibit (0, par défaut) la refuse.
    pub dtd: bool,
    /// XmlConformanceLevel_Fragment : plusieurs racines, texte au premier
    /// niveau, document vide.
    pub fragment: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            dtd: false,
            fragment: false,
        }
    }
}

/// Décode les octets d'un document : marque d'ordre des octets, UTF-16
/// sans marque (`<` suivi d'un zéro), sinon UTF-8, sinon Latin-1.
/// `utf16` force l'UTF-16 petit-boutiste (code page 1200 demandée).
pub fn decode(bytes: &[u8], utf16: bool) -> String {
    let wide = |b: &[u8], le: bool| {
        let u: Vec<u16> = b
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&u)
    };
    if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return wide(b, true);
    }
    if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return wide(b, false);
    }
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    if utf16 || bytes.starts_with(&[b'<', 0]) {
        return wide(bytes, true);
    }
    if bytes.starts_with(&[0, b'<']) {
        return wide(bytes, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

fn is_name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == ':' || (c as u32) >= 0xC0 && !c.is_whitespace()
}

fn is_name_char(c: char) -> bool {
    is_name_start(c) || c.is_ascii_digit() || c == '-' || c == '.' || c == '\u{B7}'
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

struct Parser<'a> {
    s: &'a [char],
    i: usize,
    opts: Options,
    out: Vec<Node>,
    /// Éléments ouverts : nom qualifié, préfixe, local, espace, borne des
    /// déclarations de `scope`.
    open: Vec<(String, String, String, String, usize)>,
    /// Préfixes déclarés (préfixe, URI), du plus ancien au plus récent.
    scope: Vec<(String, String)>,
    roots: usize,
    /// Ligne et colonne de chaque position, calculées une fois.
    line_starts: Vec<usize>,
}

type R<T> = Result<T, (i32, usize)>;

/// Analyse `text` (fins de ligne déjà quelconques) en nœuds. Rend les
/// nœuds lus avant une éventuelle erreur, et l'erreur.
pub fn parse(text: &str, opts: Options) -> (Vec<Node>, Option<Fault>) {
    // Fins de ligne normalisées (XML 1.0, § 2.11).
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let s: Vec<char> = text.chars().collect();
    let mut line_starts = vec![0];
    for (k, &c) in s.iter().enumerate() {
        if c == '\n' {
            line_starts.push(k + 1);
        }
    }
    let mut p = Parser {
        s: &s,
        i: 0,
        opts,
        out: Vec::new(),
        open: Vec::new(),
        scope: Vec::new(),
        roots: 0,
        line_starts,
    };
    let r = p.document();
    let fault = r.err().map(|(hr, at)| {
        let (line, col) = p.pos(at);
        Fault { hr, line, col }
    });
    (p.out, fault)
}

impl Parser<'_> {
    fn pos(&self, at: usize) -> (u32, u32) {
        let l = match self.line_starts.binary_search(&at) {
            Ok(k) => k,
            Err(k) => k - 1,
        };
        ((l + 1) as u32, (at - self.line_starts[l] + 1) as u32)
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn starts(&self, lit: &str) -> bool {
        let mut k = self.i;
        for c in lit.chars() {
            if self.s.get(k) != Some(&c) {
                return false;
            }
            k += 1;
        }
        true
    }

    fn eat(&mut self, lit: &str) -> bool {
        if self.starts(lit) {
            self.i += lit.chars().count();
            true
        } else {
            false
        }
    }

    fn skip_space(&mut self) -> bool {
        let start = self.i;
        while self.peek().is_some_and(is_space) {
            self.i += 1;
        }
        self.i > start
    }

    fn end_err(&self) -> (i32, usize) {
        (MX_E_INPUTEND, self.i)
    }

    fn name(&mut self) -> R<String> {
        match self.peek() {
            None => return Err(self.end_err()),
            Some(c) if is_name_start(c) => {}
            Some(_) => return Err((WC_E_NAMECHARACTER, self.i)),
        }
        let start = self.i;
        while self.peek().is_some_and(is_name_char) {
            self.i += 1;
        }
        Ok(self.s[start..self.i].iter().collect())
    }

    /// Lit jusqu'à `end` (exclu), puis le saute.
    fn until(&mut self, end: &str) -> R<String> {
        let start = self.i;
        while !self.starts(end) {
            if self.i >= self.s.len() {
                return Err(self.end_err());
            }
            self.i += 1;
        }
        let out = self.s[start..self.i].iter().collect();
        self.i += end.chars().count();
        Ok(out)
    }

    fn node(&self, kind: u32, at: usize) -> Node {
        let (line, col) = self.pos(at);
        Node {
            kind,
            depth: self.open.len() as u32,
            line,
            col,
            ..Node::default()
        }
    }

    fn document(&mut self) -> R<()> {
        if self.starts("<?xml") && self.s.get(5).is_some_and(|&c| is_space(c)) {
            self.declaration()?;
        }
        loop {
            if self.i >= self.s.len() {
                if !self.open.is_empty() {
                    return Err(self.end_err());
                }
                if self.roots == 0 && !self.opts.fragment {
                    return Err((MX_E_INPUTEND, self.i));
                }
                return Ok(());
            }
            let at = self.i;
            if self.eat("<!--") {
                let mut n = self.node(COMMENT, at);
                n.value = self.until("-->")?;
                self.out.push(n);
            } else if self.eat("<![CDATA[") {
                if self.open.is_empty() && !self.opts.fragment {
                    return Err((WC_E_SYNTAX, at));
                }
                let mut n = self.node(CDATA, at);
                n.value = self.until("]]>")?;
                self.out.push(n);
            } else if self.eat("<!DOCTYPE") {
                if !self.opts.dtd {
                    return Err((WC_E_DTDPROHIBITED, at));
                }
                self.doctype(at)?;
            } else if self.eat("<?") {
                let mut n = self.node(PROCESSING_INSTRUCTION, at);
                n.local = self.name()?;
                if n.local.eq_ignore_ascii_case("xml") {
                    return Err((WC_E_SYNTAX, at));
                }
                self.skip_space();
                n.value = self.until("?>")?;
                self.out.push(n);
            } else if self.eat("</") {
                self.end_tag(at)?;
            } else if self.peek() == Some('<') {
                self.i += 1;
                self.start_tag(at)?;
            } else {
                self.text(at)?;
            }
        }
    }

    fn declaration(&mut self) -> R<()> {
        let at = self.i;
        self.i += 5;
        let mut n = self.node(XML_DECLARATION, at);
        n.local = "xml".into();
        loop {
            let had_space = self.skip_space();
            if self.eat("?>") {
                break;
            }
            if !had_space {
                return Err((WC_E_SYNTAX, self.i));
            }
            let a_at = self.i;
            let name = self.name()?;
            let value = self.attr_value()?;
            let (line, col) = self.pos(a_at);
            n.attrs.push(Attr {
                local: name,
                value,
                line,
                col,
                ..Attr::default()
            });
        }
        self.out.push(n);
        Ok(())
    }

    fn doctype(&mut self, at: usize) -> R<()> {
        let mut n = self.node(DOCUMENT_TYPE, at);
        if !self.skip_space() {
            return Err((WC_E_SYNTAX, self.i));
        }
        n.local = self.name()?;
        self.skip_space();
        for kw in ["PUBLIC", "SYSTEM"] {
            if self.eat(kw) {
                let count = if kw == "PUBLIC" { 2 } else { 1 };
                let mut names = ["PUBLIC", "SYSTEM"]
                    .iter()
                    .skip(if count == 2 { 0 } else { 1 });
                for _ in 0..count {
                    self.skip_space();
                    let q = self.peek().ok_or_else(|| self.end_err())?;
                    if q != '"' && q != '\'' {
                        return Err((WC_E_QUOTE, self.i));
                    }
                    self.i += 1;
                    let v = self.until(&q.to_string())?;
                    let (line, col) = self.pos(self.i);
                    n.attrs.push(Attr {
                        local: names.next().unwrap_or(&"SYSTEM").to_string(),
                        value: v,
                        line,
                        col,
                        ..Attr::default()
                    });
                }
                self.skip_space();
            }
        }
        if self.eat("[") {
            n.value = self.until("]")?;
            self.skip_space();
        }
        if !self.eat(">") {
            return Err((WC_E_GREATERTHAN, self.i));
        }
        self.out.push(n);
        Ok(())
    }

    fn lookup(&self, prefix: &str) -> Option<String> {
        if prefix == "xml" {
            return Some(NS_XML.into());
        }
        if prefix == "xmlns" {
            return Some(NS_XMLNS.into());
        }
        self.scope
            .iter()
            .rev()
            .find(|(p, _)| p == prefix)
            .map(|(_, u)| u.clone())
    }

    fn start_tag(&mut self, at: usize) -> R<()> {
        if self.open.is_empty() {
            if self.roots > 0 && !self.opts.fragment {
                return Err((WC_E_ROOTELEMENT, at));
            }
            self.roots += 1;
        }
        let name_at = self.i;
        let qname = self.name()?;
        let mut raw: Vec<(String, String, usize)> = Vec::new();
        let empty;
        loop {
            let had_space = self.skip_space();
            if self.eat("/>") {
                empty = true;
                break;
            }
            if self.eat(">") {
                empty = false;
                break;
            }
            if self.i >= self.s.len() {
                return Err(self.end_err());
            }
            if !had_space {
                return Err((WC_E_SYNTAX, self.i));
            }
            let a_at = self.i;
            let name = self.name()?;
            if raw.iter().any(|(n, _, _)| *n == name) {
                return Err((WC_E_UNIQUEATTRIBUTE, a_at));
            }
            let value = self.attr_value()?;
            raw.push((name, value, a_at));
        }
        let mark = self.scope.len();
        for (name, value, _) in &raw {
            if name == "xmlns" {
                self.scope.push((String::new(), value.clone()));
            } else if let Some(p) = name.strip_prefix("xmlns:") {
                self.scope.push((p.to_string(), value.clone()));
            }
        }
        let (prefix, local) = split(&qname);
        let ns = match self.lookup(&prefix) {
            Some(u) => u,
            None if prefix.is_empty() => String::new(),
            None => return Err((NC_E_UNDECLAREDPREFIX, name_at)),
        };
        let mut n = self.node(ELEMENT, name_at);
        for (name, value, a_at) in raw {
            let (ap, al) = split(&name);
            let ans = if name == "xmlns" {
                NS_XMLNS.to_string()
            } else if ap.is_empty() {
                String::new()
            } else {
                self.lookup(&ap).ok_or((NC_E_UNDECLAREDPREFIX, a_at))?
            };
            let (line, col) = self.pos(a_at);
            n.attrs.push(Attr {
                prefix: ap,
                local: al,
                ns: ans,
                value,
                line,
                col,
            });
        }
        n.prefix = prefix.clone();
        n.local = local.clone();
        n.ns = ns.clone();
        n.empty = empty;
        self.out.push(n);
        if empty {
            self.scope.truncate(mark);
        } else {
            self.open.push((qname, prefix, local, ns, mark));
        }
        Ok(())
    }

    fn end_tag(&mut self, at: usize) -> R<()> {
        let name_at = self.i;
        let qname = self.name()?;
        self.skip_space();
        if !self.eat(">") {
            return Err((WC_E_GREATERTHAN, self.i));
        }
        let Some((open, prefix, local, ns, mark)) = self.open.pop() else {
            return Err((WC_E_SYNTAX, at));
        };
        if open != qname {
            return Err((WC_E_ELEMENTMATCH, name_at));
        }
        self.scope.truncate(mark);
        let mut n = self.node(END_ELEMENT, name_at);
        n.prefix = prefix;
        n.local = local;
        n.ns = ns;
        self.out.push(n);
        Ok(())
    }

    fn attr_value(&mut self) -> R<String> {
        self.skip_space();
        if !self.eat("=") {
            return Err((WC_E_EQUAL, self.i));
        }
        self.skip_space();
        let q = self.peek().ok_or_else(|| self.end_err())?;
        if q != '"' && q != '\'' {
            return Err((WC_E_QUOTE, self.i));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err(self.end_err()),
                Some(c) if c == q => {
                    self.i += 1;
                    return Ok(out);
                }
                Some('<') => return Err((WC_E_LESSTHAN, self.i)),
                Some('&') => out.push_str(&self.reference()?),
                Some(c) => {
                    out.push(if is_space(c) { ' ' } else { c });
                    self.i += 1;
                }
            }
        }
    }

    /// Référence `&…;` (le `&` courant), décodée.
    fn reference(&mut self) -> R<String> {
        let at = self.i;
        self.i += 1;
        if self.eat("#") {
            let hex = self.eat("x");
            let start = self.i;
            while self.peek().is_some_and(|c| c.is_ascii_alphanumeric()) {
                self.i += 1;
            }
            let digits: String = self.s[start..self.i].iter().collect();
            if !self.eat(";") {
                return Err((WC_E_SEMICOLON, self.i));
            }
            let v = if hex {
                u32::from_str_radix(&digits, 16).map_err(|_| (WC_E_HEXDIGIT, start))?
            } else {
                digits.parse::<u32>().map_err(|_| (WC_E_DIGIT, start))?
            };
            return char::from_u32(v)
                .filter(|&c| c != '\0')
                .map(|c| c.to_string())
                .ok_or((WC_E_XMLCHARACTER, at));
        }
        let name = self.name()?;
        if !self.eat(";") {
            return Err((WC_E_SEMICOLON, self.i));
        }
        Ok(match name.as_str() {
            "lt" => "<",
            "gt" => ">",
            "amp" => "&",
            "apos" => "'",
            "quot" => "\"",
            _ => return Err((WC_E_UNDECLAREDENTITY, at)),
        }
        .to_string())
    }

    fn text(&mut self, at: usize) -> R<()> {
        let mut out = String::new();
        while let Some(c) = self.peek() {
            match c {
                '<' => break,
                '&' => out.push_str(&self.reference()?),
                _ => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
        let blank = out.chars().all(is_space);
        if !blank && self.open.is_empty() && !self.opts.fragment {
            return Err((WC_E_SYNTAX, at));
        }
        let mut n = self.node(if blank { WHITESPACE } else { TEXT }, at);
        n.value = out;
        self.out.push(n);
        Ok(())
    }
}

fn split(qname: &str) -> (String, String) {
    match qname.split_once(':') {
        Some((p, l)) => (p.to_string(), l.to_string()),
        None => (String::new(), qname.to_string()),
    }
}
