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
    let node = p.seq()?;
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

    fn skip_blank(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn seq(&mut self) -> Result<Node, SyntaxError> {
        let mut left = self.and_or()?;
        loop {
            self.skip_blank();
            if self.peek() == Some('&') && self.peek_at(1) != Some('&') {
                self.pos += 1;
                self.skip_blank();
                // `a &` en fin de ligne ou de bloc : rien à droite.
                if self.at_end_of_seq() {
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
        if self.peek() == Some('(') {
            self.pos += 1;
            self.depth += 1;
            self.skip_blank();
            let body = if self.peek() == Some(')') {
                Node::Simple {
                    text: String::new(),
                    redirs: Vec::new(),
                }
            } else {
                self.seq()?
            };
            self.skip_blank();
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
                '&' | '|' => break,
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
