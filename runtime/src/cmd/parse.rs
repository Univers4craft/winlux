//! Découpage d'une ligne de `cmd.exe` (partie 2, #672) : enchaînements
//! `&`, `&&`, `||`, tubes `|`, blocs `( … )`, échappement `^`, guillemets
//! et redirections, d'après la documentation publique de cmd.
//!
//! Priorités, de la plus faible à la plus forte : `&`, puis `&&` et `||`
//! (de gauche à droite), puis `|`.

/// Ce qu'une redirection fait d'un descripteur (0, 1 ou 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedirKind {
    /// `< fichier`
    Read(String),
    /// `> fichier`
    Write(String),
    /// `>> fichier`
    Append(String),
    /// `>&n` / `<&n` : copie du descripteur n.
    Dup(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Redir {
    pub fd: u8,
    pub kind: RedirKind,
}

/// Arbre d'une ligne.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// Commande simple : son texte sans les redirections.
    Simple { text: String, redirs: Vec<Redir> },
    /// `( … )` suivi de ses redirections.
    Group { body: Box<Node>, redirs: Vec<Redir> },
    /// `a & b`
    Seq(Box<Node>, Box<Node>),
    /// `a && b`
    And(Box<Node>, Box<Node>),
    /// `a || b`
    Or(Box<Node>, Box<Node>),
    /// `a | b`
    Pipe(Box<Node>, Box<Node>),
    /// `if [/i] [not] condition commande [else commande]` (partie 5).
    If {
        cond: Cond,
        not: bool,
        then: Box<Node>,
        otherwise: Option<Box<Node>>,
    },
    /// `for … %x in (ensemble) do corps` : le corps reste du texte, où la
    /// variable est remplacée à chaque tour avant analyse.
    For(Box<ForLoop>),
}

/// Condition d'un `if`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cond {
    ErrorLevel(i32),
    Exist(String),
    Defined(String),
    CmdExtVersion(i32),
    /// Comparaison : opérateur `==`, `equ`, `neq`, `lss`, `leq`, `gtr`,
    /// `geq` ; `ignore_case` pour `/i`.
    Compare {
        left: String,
        op: String,
        right: String,
        ignore_case: bool,
    },
}

/// Boucle `for`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForLoop {
    /// `""`, `"d"`, `"r"`, `"l"` ou `"f"`.
    pub kind: String,
    /// Racine de `for /r`.
    pub root: Option<String>,
    /// Options de `for /f` (entre guillemets).
    pub options: Option<String>,
    pub var: char,
    /// Texte entre les parenthèses de `in ( … )`.
    pub set: String,
    /// Commande après `do`, en texte.
    pub body: String,
}

/// Erreur de syntaxe (parenthèse ou redirection incomplète).
#[derive(Debug, PartialEq, Eq)]
pub struct SyntaxError(pub String);

/// Analyse une ligne dont les variables `%…%` sont déjà remplacées.
pub fn parse(line: &str) -> Result<Node, SyntaxError> {
    let mut p = Parser {
        chars: line.trim_end_matches(['\r', '\n']).chars().collect(),
        pos: 0,
        depth: 0,
    };
    let node = p.seq(false)?;
    p.skip_blank();
    if p.pos < p.chars.len() {
        // `)` sans `(` : le reste est ignoré par cmd ; on le signale.
        return Err(SyntaxError(format!(
            "{} inattendu",
            p.chars[p.pos..].iter().collect::<String>()
        )));
    }
    Ok(node)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).copied()
    }

    /// Blancs, sauf les sauts de ligne (séparateurs dans un bloc).
    fn skip_blank(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace() && c != '\n') {
            self.pos += 1;
        }
    }

    fn skip_blank_lines(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    /// Suite de commandes séparées par `&` et, si `line_only` est faux, par
    /// des sauts de ligne (lignes d'un bloc).
    fn seq(&mut self, line_only: bool) -> Result<Node, SyntaxError> {
        if !line_only {
            self.skip_blank_lines();
        }
        let mut left = self.and_or()?;
        loop {
            self.skip_blank();
            let newline = self.peek() == Some('\n');
            if newline && line_only {
                return Ok(left);
            }
            if newline || (self.peek() == Some('&') && self.peek_at(1) != Some('&')) {
                self.pos += 1;
                if newline {
                    self.skip_blank_lines();
                } else {
                    self.skip_blank();
                }
                // `a &` en fin de ligne ou de bloc : rien à droite.
                if self.at_end_of_seq() || (line_only && self.peek() == Some('\n')) {
                    return Ok(left);
                }
                let right = self.and_or()?;
                left = Node::Seq(Box::new(left), Box::new(right));
            } else {
                return Ok(left);
            }
        }
    }

    fn at_end_of_seq(&self) -> bool {
        match self.peek() {
            None => true,
            Some(')') => self.depth > 0,
            _ => false,
        }
    }

    /// Le mot-clé `kw` (sans casse) suivi d'un blanc est-il à `pos` ?
    fn keyword(&self, kw: &str) -> bool {
        let n = kw.chars().count();
        let word: String = self.chars.iter().skip(self.pos).take(n).collect();
        word.eq_ignore_ascii_case(kw)
            && self
                .peek_at(n)
                .is_some_and(|c| c.is_whitespace() || (kw != "rem" && c == '('))
    }

    /// Mot suivant (guillemets gardés), jusqu'à un blanc.
    fn word(&mut self) -> String {
        self.skip_blank();
        let mut w = String::new();
        let mut quoted = false;
        while let Some(c) = self.peek() {
            if c == '"' {
                quoted = !quoted;
            } else if !quoted && c.is_whitespace() {
                break;
            }
            w.push(c);
            self.pos += 1;
        }
        w
    }

    /// Opérande gauche d'une comparaison : jusqu'à un blanc ou `==`.
    fn operand(&mut self) -> String {
        self.skip_blank();
        let mut w = String::new();
        let mut quoted = false;
        while let Some(c) = self.peek() {
            if c == '"' {
                quoted = !quoted;
            } else if !quoted && (c.is_whitespace() || (c == '=' && self.peek_at(1) == Some('='))) {
                break;
            }
            w.push(c);
            self.pos += 1;
        }
        w
    }

    fn parse_if(&mut self) -> Result<Node, SyntaxError> {
        self.pos += 2;
        let mut ignore_case = false;
        let mut not = false;
        let cond = loop {
            let save = self.pos;
            let w = self.word();
            let lower = w.to_ascii_lowercase();
            match lower.as_str() {
                "/i" => ignore_case = true,
                "not" if !not => not = true,
                "errorlevel" | "exist" | "defined" | "cmdextversion" => {
                    let arg = self.word();
                    if arg.is_empty() {
                        return Err(SyntaxError("if : argument attendu".into()));
                    }
                    break match lower.as_str() {
                        "errorlevel" => Cond::ErrorLevel(
                            super::parse_number(&arg)
                                .ok_or_else(|| SyntaxError(format!("{arg} : nombre attendu")))?,
                        ),
                        "cmdextversion" => {
                            Cond::CmdExtVersion(super::parse_number(&arg).unwrap_or(0))
                        }
                        "exist" => Cond::Exist(arg),
                        _ => Cond::Defined(arg),
                    };
                }
                _ => {
                    self.pos = save;
                    let left = self.operand();
                    self.skip_blank();
                    let op = if self.peek() == Some('=') && self.peek_at(1) == Some('=') {
                        self.pos += 2;
                        "==".to_string()
                    } else {
                        let op = self.word().to_ascii_lowercase();
                        if !matches!(op.as_str(), "equ" | "neq" | "lss" | "leq" | "gtr" | "geq") {
                            return Err(SyntaxError(format!("{op} : comparaison inattendue")));
                        }
                        op
                    };
                    let right = self.word();
                    if left.is_empty() || right.is_empty() {
                        return Err(SyntaxError("if : comparaison incomplète".into()));
                    }
                    break Cond::Compare {
                        left,
                        op,
                        right,
                        ignore_case,
                    };
                }
            }
        };
        self.skip_blank();
        if self.peek().is_none() || self.peek() == Some('\n') {
            return Err(SyntaxError("if : commande attendue".into()));
        }
        let then;
        let mut otherwise = None;
        if self.peek() == Some('(') {
            then = self.primary()?;
            self.skip_blank();
            if self.keyword("else") {
                self.pos += 4;
                self.skip_blank();
                otherwise = Some(Box::new(if self.peek() == Some('(') {
                    self.primary()?
                } else {
                    self.seq(true)?
                }));
            }
        } else {
            then = self.seq(true)?;
        }
        Ok(Node::If {
            cond,
            not,
            then: Box::new(then),
            otherwise,
        })
    }

    /// Texte jusqu'à la parenthèse fermante qui équilibre (guillemets et
    /// `^` respectés) ; `pos` est après la parenthèse ouvrante.
    fn raw_until_close(&mut self) -> Result<String, SyntaxError> {
        let mut out = String::new();
        let mut depth = 0;
        let mut quoted = false;
        while let Some(c) = self.peek() {
            self.pos += 1;
            match c {
                '"' => quoted = !quoted,
                '^' if !quoted => {
                    out.push(c);
                    if let Some(n) = self.peek() {
                        out.push(n);
                        self.pos += 1;
                    }
                    continue;
                }
                '(' if !quoted => depth += 1,
                ')' if !quoted => {
                    if depth == 0 {
                        return Ok(out);
                    }
                    depth -= 1;
                }
                _ => {}
            }
            out.push(c);
        }
        Err(SyntaxError("parenthèse fermante attendue".into()))
    }

    fn parse_for(&mut self) -> Result<Node, SyntaxError> {
        self.pos += 3;
        let mut kind = String::new();
        let mut root = None;
        let mut options = None;
        let var = loop {
            let w = self.word();
            let lower = w.to_ascii_lowercase();
            if let Some(v) = w.strip_prefix('%') {
                let mut chars = v.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => break c,
                    _ => return Err(SyntaxError(format!("{w} : variable de boucle attendue"))),
                }
            }
            match lower.as_str() {
                "/d" | "/r" | "/l" | "/f" if kind.is_empty() => kind = lower[1..].to_string(),
                "" => return Err(SyntaxError("for : variable attendue".into())),
                _ if kind == "f" && w.starts_with('"') && options.is_none() => {
                    options = Some(w.trim_matches('"').to_string())
                }
                _ if kind == "r" && root.is_none() => root = Some(w.trim_matches('"').to_string()),
                _ => return Err(SyntaxError(format!("{w} : inattendu dans for"))),
            }
        };
        if !self.word().eq_ignore_ascii_case("in") {
            return Err(SyntaxError("for : « in » attendu".into()));
        }
        self.skip_blank();
        if self.peek() != Some('(') {
            return Err(SyntaxError("for : « ( » attendu".into()));
        }
        self.pos += 1;
        let set = self.raw_until_close()?;
        if !self.word().eq_ignore_ascii_case("do") {
            return Err(SyntaxError("for : « do » attendu".into()));
        }
        self.skip_blank();
        let body = if self.peek() == Some('(') {
            let start = self.pos;
            self.pos += 1;
            self.raw_until_close()?;
            self.chars[start..self.pos].iter().collect()
        } else {
            // Le reste de la ligne (ou du bloc qui l'entoure).
            let mut out = String::new();
            let mut quoted = false;
            let mut depth = 0;
            while let Some(c) = self.peek() {
                match c {
                    '"' => quoted = !quoted,
                    '\n' if !quoted => break,
                    '(' if !quoted => depth += 1,
                    ')' if !quoted => {
                        if depth == 0 && self.depth > 0 {
                            break;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
                out.push(c);
                self.pos += 1;
            }
            out
        };
        if body.trim().is_empty() {
            return Err(SyntaxError("for : commande attendue après do".into()));
        }
        Ok(Node::For(Box::new(ForLoop {
            kind,
            root,
            options,
            var,
            set,
            body,
        })))
    }

    fn and_or(&mut self) -> Result<Node, SyntaxError> {
        let mut left = self.pipe()?;
        loop {
            self.skip_blank();
            match (self.peek(), self.peek_at(1)) {
                (Some('&'), Some('&')) => {
                    self.pos += 2;
                    let right = self.pipe()?;
                    left = Node::And(Box::new(left), Box::new(right));
                }
                (Some('|'), Some('|')) => {
                    self.pos += 2;
                    let right = self.pipe()?;
                    left = Node::Or(Box::new(left), Box::new(right));
                }
                _ => return Ok(left),
            }
        }
    }

    fn pipe(&mut self) -> Result<Node, SyntaxError> {
        let mut left = self.primary()?;
        loop {
            self.skip_blank();
            if self.peek() == Some('|') && self.peek_at(1) != Some('|') {
                self.pos += 1;
                let right = self.primary()?;
                left = Node::Pipe(Box::new(left), Box::new(right));
            } else {
                return Ok(left);
            }
        }
    }

    fn primary(&mut self) -> Result<Node, SyntaxError> {
        self.skip_blank();
        while self.peek() == Some('@') {
            self.pos += 1;
            self.skip_blank();
        }
        if self.keyword("if") {
            return self.parse_if();
        }
        if self.keyword("for") {
            return self.parse_for();
        }
        if self.keyword("rem")
            || self.chars[self.pos..]
                .iter()
                .collect::<String>()
                .eq_ignore_ascii_case("rem")
        {
            // Commentaire : jusqu'à la fin de la ligne, opérateurs compris.
            while self.peek().is_some_and(|c| c != '\n') {
                self.pos += 1;
            }
            return Ok(Node::Simple {
                text: String::new(),
                redirs: Vec::new(),
            });
        }
        if self.peek() == Some('(') {
            self.pos += 1;
            self.depth += 1;
            self.skip_blank();
            self.skip_blank_lines();
            let body = if self.peek() == Some(')') {
                Node::Simple {
                    text: String::new(),
                    redirs: Vec::new(),
                }
            } else {
                self.seq(false)?
            };
            self.skip_blank_lines();
            if self.peek() != Some(')') {
                return Err(SyntaxError("parenthèse fermante attendue".into()));
            }
            self.pos += 1;
            self.depth -= 1;
            let mut redirs = Vec::new();
            loop {
                self.skip_blank();
                match self.peek() {
                    Some('<' | '>') => redirs.push(self.redirection(1)?),
                    Some(d @ '0'..='9') if matches!(self.peek_at(1), Some('<' | '>')) => {
                        self.pos += 1;
                        redirs.push(self.redirection(d as u8 - b'0')?);
                    }
                    _ => break,
                }
            }
            return Ok(Node::Group {
                body: Box::new(body),
                redirs,
            });
        }
        self.simple()
    }

    /// Commande simple jusqu'au prochain opérateur hors guillemets.
    fn simple(&mut self) -> Result<Node, SyntaxError> {
        let mut text = String::new();
        let mut redirs = Vec::new();
        let mut quoted = false;
        while let Some(c) = self.peek() {
            if quoted {
                text.push(c);
                self.pos += 1;
                if c == '"' {
                    quoted = false;
                }
                continue;
            }
            match c {
                '"' => {
                    quoted = true;
                    text.push(c);
                    self.pos += 1;
                }
                '^' => {
                    self.pos += 1;
                    if let Some(next) = self.peek() {
                        text.push(next);
                        self.pos += 1;
                    }
                }
                '&' | '|' | '\n' => break,
                ')' if self.depth > 0 => break,
                '<' | '>' => {
                    // `2>` : le chiffre collé, précédé d'un blanc ou en
                    // tête, désigne le descripteur.
                    let mut fd = if c == '<' { 0 } else { 1 };
                    let digit = text.chars().last().filter(|d| d.is_ascii_digit());
                    if let Some(d) = digit {
                        let before = text.chars().rev().nth(1);
                        if before.is_none_or(char::is_whitespace) {
                            fd = d as u8 - b'0';
                            text.pop();
                        }
                    }
                    redirs.push(self.redirection(fd)?);
                }
                _ => {
                    text.push(c);
                    self.pos += 1;
                }
            }
        }
        Ok(Node::Simple { text, redirs })
    }

    /// Lit `>`, `>>`, `<`, `>&n` et leur cible ; `pos` est sur le signe.
    fn redirection(&mut self, fd: u8) -> Result<Redir, SyntaxError> {
        let sign = self.peek().unwrap_or('>');
        self.pos += 1;
        let append = sign == '>' && self.peek() == Some('>');
        if append {
            self.pos += 1;
        }
        if self.peek() == Some('&') {
            if let Some(d @ '0'..='9') = self.peek_at(1) {
                self.pos += 2;
                return Ok(Redir {
                    fd,
                    kind: RedirKind::Dup(d as u8 - b'0'),
                });
            }
        }
        self.skip_blank();
        let mut target = String::new();
        let mut quoted = false;
        while let Some(c) = self.peek() {
            if quoted {
                self.pos += 1;
                if c == '"' {
                    quoted = false;
                } else {
                    target.push(c);
                }
                continue;
            }
            match c {
                '"' => {
                    quoted = true;
                    self.pos += 1;
                }
                '^' => {
                    self.pos += 1;
                    if let Some(next) = self.peek() {
                        target.push(next);
                        self.pos += 1;
                    }
                }
                c if c.is_whitespace() => break,
                '&' | '|' | '<' | '>' => break,
                ')' if self.depth > 0 => break,
                c => {
                    target.push(c);
                    self.pos += 1;
                }
            }
        }
        if target.is_empty() {
            return Err(SyntaxError(format!("fichier attendu après {sign}")));
        }
        let kind = match (sign, append) {
            ('<', _) => RedirKind::Read(target),
            (_, true) => RedirKind::Append(target),
            _ => RedirKind::Write(target),
        };
        Ok(Redir { fd, kind })
    }
}
