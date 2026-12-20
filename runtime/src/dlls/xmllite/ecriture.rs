//! Rédacteur de XmlLite (#3483) : ce que composent les méthodes
//! `IXmlWriter::Write…`, en texte, avant encodage vers le flux.
//!
//! Écrit d'après la documentation publique de XmlLite (propriétés Indent,
//! OmitXmlDeclaration, CompactEmptyElement, ConformanceLevel ; erreurs
//! WR_E_* de xmllite.h) et la recommandation XML 1.0 du W3C.

use super::lecture::{qualified, NS_XML, NS_XMLNS};

pub const WR_E_INVALIDACTION: i32 = -1072894197;
pub const WR_E_NAMESPACEUNDECLARED: i32 = -1072894199;
pub const WR_E_INVALIDSURROGATEPAIR: i32 = -1072894196;
pub const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;

struct Open {
    qname: String,
    /// Borne des déclarations de `scope` ouvertes par cet élément.
    mark: usize,
    /// L'élément contient un élément, un commentaire ou une instruction
    /// (sa balise de fin passe à la ligne quand Indent est demandé).
    nested: bool,
    /// L'élément contient du texte : plus de mise en retrait dedans.
    mixed: bool,
}

pub struct Writer {
    pub out: String,
    pub indent: bool,
    pub omit_declaration: bool,
    pub compact_empty: bool,
    /// Nom d'encodage écrit dans la déclaration.
    pub encoding: &'static str,
    open: Vec<Open>,
    /// Balise ouvrante pas encore fermée (attributs encore permis).
    in_start: bool,
    /// Rien encore écrit (la déclaration n'est permise qu'au début).
    started: bool,
    scope: Vec<(String, String)>,
    /// Déclarations à écrire à la fermeture de la balise ouvrante.
    pending_ns: Vec<(String, String)>,
}

impl Default for Writer {
    fn default() -> Self {
        Writer {
            out: String::new(),
            indent: false,
            omit_declaration: false,
            compact_empty: true,
            encoding: "UTF-8",
            open: Vec::new(),
            in_start: false,
            started: false,
            scope: Vec::new(),
            pending_ns: Vec::new(),
        }
    }
}

pub type W = Result<(), i32>;

pub const WC_E_NAMECHARACTER: i32 = -1072894420;

/// Nom XML (avec `:` si `qualified`), sinon WC_E_NAMECHARACTER : un nom
/// fourni par le programme ne doit pas pouvoir casser le balisage.
fn check_name(name: &str) -> W {
    let mut chars = name.chars();
    let start_ok = chars
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == ':');
    let rest_ok =
        chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '-' | '.' | '\u{B7}'));
    if start_ok && rest_ok {
        Ok(())
    } else {
        Err(WC_E_NAMECHARACTER)
    }
}

/// Préfixe vide ou nom valide.
fn check_prefix(prefix: &str) -> W {
    if prefix.is_empty() {
        Ok(())
    } else {
        check_name(prefix)
    }
}

pub fn escape(s: &str, attribute: bool, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '"' if attribute => out.push_str("&quot;"),
            '\n' if attribute => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            '\t' if attribute => out.push_str("&#x9;"),
            _ => out.push(c),
        }
    }
}

impl Writer {
    fn lookup(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some(NS_XML);
        }
        if prefix == "xmlns" {
            return Some(NS_XMLNS);
        }
        self.pending_ns
            .iter()
            .rev()
            .chain(self.scope.iter().rev())
            .find(|(p, _)| p == prefix)
            .map(|(_, u)| u.as_str())
    }

    fn prefix_for(&self, ns: &str) -> Option<String> {
        self.pending_ns
            .iter()
            .rev()
            .chain(self.scope.iter().rev())
            .find(|(p, u)| u == ns && self.lookup(p) == Some(ns))
            .map(|(p, _)| p.clone())
    }

    /// Ferme la balise ouvrante en cours, déclarations comprises.
    fn close_start(&mut self) {
        if !self.in_start {
            return;
        }
        self.flush_ns();
        self.out.push('>');
        self.in_start = false;
    }

    fn flush_ns(&mut self) {
        for (p, u) in std::mem::take(&mut self.pending_ns) {
            self.out.push(' ');
            self.out.push_str(&qualified(
                if p.is_empty() { "" } else { "xmlns" },
                if p.is_empty() { "xmlns" } else { &p },
            ));
            self.out.push_str("=\"");
            escape(&u, true, &mut self.out);
            self.out.push('"');
            self.scope.push((p, u));
        }
    }

    /// Passe à la ligne avant un nœud de structure (Indent).
    fn newline(&mut self, depth: usize) {
        if self.indent && self.started && !self.open.last().is_some_and(|o| o.mixed) {
            self.out.push_str("\r\n");
            for _ in 0..depth {
                self.out.push_str("  ");
            }
        }
    }

    /// Avant un élément, un commentaire ou une instruction.
    fn before_node(&mut self) {
        self.close_start();
        if let Some(o) = self.open.last_mut() {
            o.nested = true;
        }
        let depth = self.open.len();
        self.newline(depth);
        self.started = true;
    }

    /// Avant du texte.
    fn before_text(&mut self) {
        self.close_start();
        if let Some(o) = self.open.last_mut() {
            o.mixed = true;
        }
        self.started = true;
    }

    pub fn start_document(&mut self, standalone: u32) -> W {
        if self.started {
            return Err(WR_E_INVALIDACTION);
        }
        if !self.omit_declaration {
            self.out.push_str("<?xml version=\"1.0\" encoding=\"");
            self.out.push_str(self.encoding);
            self.out.push('"');
            match standalone {
                1 => self.out.push_str(" standalone=\"yes\""),
                2 => self.out.push_str(" standalone=\"no\""),
                _ => {}
            }
            self.out.push_str("?>");
            self.started = true;
        }
        Ok(())
    }

    pub fn start_element(&mut self, prefix: Option<&str>, local: &str, ns: Option<&str>) -> W {
        if local.is_empty() {
            return Err(E_INVALIDARG);
        }
        check_name(local)?;
        check_prefix(prefix.unwrap_or(""))?;
        self.before_node();
        let ns = ns.unwrap_or("");
        let prefix = match prefix {
            Some(p) => p.to_string(),
            None if ns.is_empty() => String::new(),
            None => self.prefix_for(ns).unwrap_or_default(),
        };
        let mark = self.scope.len();
        let bound = self.lookup(&prefix).map(str::to_string);
        let mut decl = None;
        if !ns.is_empty() && bound.as_deref() != Some(ns) {
            decl = Some((prefix.clone(), ns.to_string()));
        } else if ns.is_empty() && !prefix.is_empty() && bound.is_none() {
            return Err(WR_E_NAMESPACEUNDECLARED);
        }
        let qname = qualified(&prefix, local);
        self.out.push('<');
        self.out.push_str(&qname);
        self.in_start = true;
        self.pending_ns.extend(decl);
        self.open.push(Open {
            qname,
            mark,
            nested: false,
            mixed: false,
        });
        Ok(())
    }

    pub fn attribute(
        &mut self,
        prefix: Option<&str>,
        local: &str,
        ns: Option<&str>,
        value: &str,
    ) -> W {
        if !self.in_start {
            return Err(WR_E_INVALIDACTION);
        }
        let ns = ns.unwrap_or("");
        let prefix = prefix.unwrap_or("");
        check_name(local)?;
        check_prefix(prefix)?;
        // Déclarations explicites d'espaces de noms.
        if prefix == "xmlns" || (prefix.is_empty() && local == "xmlns") {
            let p = if prefix.is_empty() { "" } else { local };
            self.pending_ns.retain(|(q, _)| q != p);
            self.pending_ns.push((p.to_string(), value.to_string()));
            return Ok(());
        }
        let mut prefix = prefix.to_string();
        if !ns.is_empty() {
            if prefix.is_empty() {
                prefix = self
                    .prefix_for(ns)
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| {
                        format!("p{}", self.scope.len() + self.pending_ns.len() + 1)
                    });
            }
            if self.lookup(&prefix) != Some(ns) {
                self.pending_ns.push((prefix.clone(), ns.to_string()));
            }
        } else if !prefix.is_empty() && self.lookup(&prefix).is_none() {
            return Err(WR_E_NAMESPACEUNDECLARED);
        }
        self.out.push(' ');
        self.out.push_str(&qualified(&prefix, local));
        self.out.push_str("=\"");
        escape(value, true, &mut self.out);
        self.out.push('"');
        Ok(())
    }

    fn end(&mut self, full: bool) -> W {
        let Some(o) = self.open.pop() else {
            return Err(WR_E_INVALIDACTION);
        };
        if self.in_start && !full {
            self.flush_ns();
            self.out
                .push_str(if self.compact_empty { " />" } else { "></" });
            if !self.compact_empty {
                self.out.push_str(&o.qname);
                self.out.push('>');
            }
            self.in_start = false;
        } else {
            self.close_start();
            if o.nested && !o.mixed {
                let depth = self.open.len();
                self.newline(depth);
            }
            self.out.push_str("</");
            self.out.push_str(&o.qname);
            self.out.push('>');
        }
        self.scope.truncate(o.mark);
        Ok(())
    }

    pub fn end_element(&mut self) -> W {
        self.end(false)
    }

    pub fn full_end_element(&mut self) -> W {
        self.end(true)
    }

    pub fn end_document(&mut self) -> W {
        while !self.open.is_empty() {
            self.end(false)?;
        }
        Ok(())
    }

    pub fn element_string(
        &mut self,
        prefix: Option<&str>,
        local: &str,
        ns: Option<&str>,
        value: Option<&str>,
    ) -> W {
        self.start_element(prefix, local, ns)?;
        if let Some(v) = value {
            self.string(v)?;
        }
        self.end(false)
    }

    pub fn string(&mut self, text: &str) -> W {
        if text.is_empty() {
            // Ferme quand même la balise ouvrante : l'élément n'est plus vide.
            self.close_start();
            return Ok(());
        }
        self.before_text();
        escape(text, false, &mut self.out);
        Ok(())
    }

    /// WriteName et WriteNmToken : un nom, vérifié.
    pub fn name(&mut self, name: &str) -> W {
        check_name(name)?;
        self.raw(name)
    }

    pub fn raw(&mut self, text: &str) -> W {
        self.before_text();
        self.out.push_str(text);
        Ok(())
    }

    pub fn whitespace(&mut self, text: &str) -> W {
        if !text.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')) {
            return Err(E_INVALIDARG);
        }
        self.close_start();
        self.started = true;
        self.out.push_str(text);
        Ok(())
    }

    pub fn cdata(&mut self, text: &str) -> W {
        self.before_text();
        // « ]]> » ne peut pas figurer dans une section : coupée en deux.
        self.out.push_str("<![CDATA[");
        self.out.push_str(&text.replace("]]>", "]]]]><![CDATA[>"));
        self.out.push_str("]]>");
        Ok(())
    }

    pub fn comment(&mut self, text: &str) -> W {
        // « -- » et un « - » final fermeraient le commentaire : refusés.
        if text.contains("--") || text.ends_with('-') {
            return Err(E_INVALIDARG);
        }
        self.before_node();
        self.out.push_str("<!--");
        self.out.push_str(text);
        self.out.push_str("-->");
        Ok(())
    }

    pub fn processing_instruction(&mut self, name: &str, text: &str) -> W {
        if name.is_empty() || name.eq_ignore_ascii_case("xml") || text.contains("?>") {
            return Err(E_INVALIDARG);
        }
        check_name(name)?;
        self.before_node();
        self.out.push_str("<?");
        self.out.push_str(name);
        if !text.is_empty() {
            self.out.push(' ');
            self.out.push_str(text);
        }
        self.out.push_str("?>");
        Ok(())
    }

    pub fn doc_type(
        &mut self,
        name: &str,
        pubid: Option<&str>,
        sysid: Option<&str>,
        subset: Option<&str>,
    ) -> W {
        if name.is_empty() || !self.open.is_empty() {
            return Err(WR_E_INVALIDACTION);
        }
        check_name(name)?;
        if pubid.is_some_and(|p| p.contains('"')) || sysid.is_some_and(|s| s.contains('"')) {
            return Err(E_INVALIDARG);
        }
        if subset.is_some_and(|s| s.contains(']')) {
            return Err(E_INVALIDARG);
        }
        self.before_node();
        self.out.push_str("<!DOCTYPE ");
        self.out.push_str(name);
        match (pubid, sysid) {
            (Some(p), Some(s)) => self.out.push_str(&format!(" PUBLIC \"{p}\" \"{s}\"")),
            (None, Some(s)) => self.out.push_str(&format!(" SYSTEM \"{s}\"")),
            (Some(_), None) => return Err(E_INVALIDARG),
            (None, None) => {}
        }
        if let Some(sub) = subset {
            self.out.push_str(" [");
            self.out.push_str(sub);
            self.out.push(']');
        }
        self.out.push('>');
        Ok(())
    }

    pub fn entity_ref(&mut self, name: &str) -> W {
        check_name(name)?;
        self.before_text();
        self.out.push('&');
        self.out.push_str(name);
        self.out.push(';');
        Ok(())
    }

    pub fn char_entity(&mut self, c: u32) -> W {
        self.before_text();
        self.out.push_str(&format!("&#x{c:X};"));
        Ok(())
    }

    pub fn surrogate_char_entity(&mut self, low: u16, high: u16) -> W {
        if !(0xD800..0xDC00).contains(&high) || !(0xDC00..0xE000).contains(&low) {
            return Err(WR_E_INVALIDSURROGATEPAIR);
        }
        let c = 0x10000 + (((high as u32) - 0xD800) << 10) + ((low as u32) - 0xDC00);
        self.char_entity(c)
    }

    pub fn qualified_name(&mut self, local: &str, ns: Option<&str>) -> W {
        let ns = ns.unwrap_or("");
        let prefix = if ns.is_empty() {
            String::new()
        } else {
            self.prefix_for(ns).ok_or(WR_E_NAMESPACEUNDECLARED)?
        };
        check_name(local)?;
        self.before_text();
        self.out.push_str(&qualified(&prefix, local));
        Ok(())
    }
}
