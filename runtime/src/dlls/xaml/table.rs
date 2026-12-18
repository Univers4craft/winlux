//! Lecture de `table.txt`, la table des types Windows.UI.Xaml générée par
//! `scripts/xaml-table.py` depuis les métadonnées publiques du SDK (voir
//! l'en-tête du script pour le format).

use crate::dlls::comobj::Guid;
use std::collections::HashMap;
use std::sync::OnceLock;

const TEXT: &str = include_str!("table.txt");

/// Paramètre réduit à l'ABI.
#[derive(Debug, Clone, Copy)]
pub struct Param {
    /// `>` entrée, `<` sortie, `[` tableau en entrée, `{` tableau à
    /// remplir, `}` tableau rendu.
    pub dir: u8,
    /// Code du type (voir le script) : b y h H c i I l L f d s g o e t.
    pub code: u8,
    /// Taille de la valeur en octets (structures : leur taille).
    pub size: usize,
    /// Nom du type pour `o`, `e` et `t`.
    pub ty: &'static str,
}

impl Param {
    /// Nombre de positions d'ABI occupées (registres ou cases de pile).
    pub fn slots(&self) -> usize {
        match self.dir {
            b'[' | b'{' | b'}' => 2,
            _ => 1,
        }
    }
    /// Passée par pointeur en entrée (structure de plus de 8 octets, ou
    /// dont la taille n'est pas une puissance de deux, et GUID).
    pub fn by_pointer(&self) -> bool {
        matches!(self.code, b't' | b'g') && !matches!(self.size, 1 | 2 | 4 | 8)
    }
    pub fn is_float(&self) -> bool {
        self.dir == b'>' && matches!(self.code, b'f' | b'd')
    }
}

#[derive(Debug)]
pub struct Method {
    pub name: &'static str,
    pub params: Vec<Param>,
}

#[derive(Debug)]
pub struct Iface {
    pub name: &'static str,
    pub iid: Guid,
    pub methods: Vec<Method>,
}

#[derive(Debug)]
pub struct Class {
    pub name: &'static str,
    pub base: &'static str,
    pub default: &'static str,
    pub ifaces: Vec<&'static str>,
    /// Fabriques d'activation (chaîne vide : constructeur sans argument,
    /// « * » dans la table).
    pub activatable: Vec<&'static str>,
    pub statics: Vec<&'static str>,
    pub composable: Vec<&'static str>,
}

#[derive(Debug, Default)]
pub struct Table {
    pub ifaces: Vec<Iface>,
    pub iface_by_name: HashMap<&'static str, usize>,
    pub iface_by_iid: HashMap<Guid, usize>,
    pub classes: HashMap<&'static str, Class>,
    /// Délégués : IID et paramètres d'Invoke.
    pub delegates: HashMap<&'static str, (Guid, Vec<Param>)>,
    pub structs: HashMap<&'static str, usize>,
}

pub fn parse_guid(s: &str) -> Option<Guid> {
    let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if h.len() != 32 {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok();
    let mut raw = [0u8; 16];
    for (i, r) in raw.iter_mut().enumerate() {
        *r = b(i)?;
    }
    // Data1, Data2 et Data3 sont en petit-boutiste en mémoire.
    let mut g = raw;
    g[0..4].copy_from_slice(&[raw[3], raw[2], raw[1], raw[0]]);
    g[4..6].copy_from_slice(&[raw[5], raw[4]]);
    g[6..8].copy_from_slice(&[raw[7], raw[6]]);
    Some(g)
}

fn code_size(code: u8, rest: &str) -> usize {
    match code {
        b'b' | b'y' => 1,
        b'h' | b'H' | b'c' => 2,
        b'i' | b'I' | b'f' => 4,
        b'e' => rest.parse().unwrap_or(4),
        b'g' => 16,
        b't' => rest.parse().unwrap_or(8),
        _ => 8,
    }
}

fn parse_params(s: &'static str) -> Vec<Param> {
    if s.is_empty() {
        return Vec::new();
    }
    // Les noms de types génériques contiennent « , » entre chevrons.
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let bytes = s.as_bytes();
    for (i, &c) in bytes.iter().enumerate() {
        match c {
            b'<' if i > start => depth += 1,
            b'>' if i > start && depth > 0 => depth -= 1,
            b',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out.into_iter()
        .filter(|p| p.len() >= 2)
        .map(|p| {
            let dir = p.as_bytes()[0];
            let code = p.as_bytes()[1];
            let body = &p[2..];
            let (num, ty) = match body.split_once(':') {
                Some((n, t)) => (n, t),
                None => (body, ""),
            };
            Param {
                dir,
                code,
                size: code_size(code, num.trim_start()),
                ty,
            }
        })
        .collect()
}

pub fn get() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Table::default();
        enum Cur {
            None,
            Iface(usize),
            Delegate(&'static str),
        }
        let mut cur = Cur::None;
        for line in TEXT.lines() {
            let f: Vec<&'static str> = line.split('\t').collect();
            match f[0] {
                "I" if f.len() >= 3 => {
                    let iid = parse_guid(f[2]).unwrap_or([0; 16]);
                    let idx = t.ifaces.len();
                    t.ifaces.push(Iface {
                        name: f[1],
                        iid,
                        methods: Vec::new(),
                    });
                    t.iface_by_name.insert(f[1], idx);
                    t.iface_by_iid.entry(iid).or_insert(idx);
                    cur = Cur::Iface(idx);
                }
                "M" if f.len() >= 2 => {
                    let params = parse_params(f.get(2).copied().unwrap_or(""));
                    match cur {
                        Cur::Iface(i) => t.ifaces[i].methods.push(Method {
                            name: f[1],
                            params,
                        }),
                        Cur::Delegate(d) => {
                            if let Some(e) = t.delegates.get_mut(d) {
                                e.1 = params;
                            }
                        }
                        Cur::None => {}
                    }
                }
                "D" if f.len() >= 3 => {
                    t.delegates
                        .insert(f[1], (parse_guid(f[2]).unwrap_or([0; 16]), Vec::new()));
                    cur = Cur::Delegate(f[1]);
                }
                "S" if f.len() >= 3 => {
                    t.structs.insert(f[1], f[2].parse().unwrap_or(0));
                    cur = Cur::None;
                }
                "C" if f.len() >= 8 => {
                    let list = |s: &'static str| -> Vec<&'static str> {
                        if s.is_empty() {
                            Vec::new()
                        } else {
                            s.split(';').collect()
                        }
                    };
                    // « * » : constructeur sans argument (IActivationFactory).
                    let act = list(f[5])
                        .into_iter()
                        .map(|x| if x == "*" { "" } else { x })
                        .collect();
                    t.classes.insert(
                        f[1],
                        Class {
                            name: f[1],
                            base: f[2],
                            default: f[3],
                            ifaces: list(f[4]),
                            activatable: act,
                            statics: list(f[6]),
                            composable: list(f[7]),
                        },
                    );
                    cur = Cur::None;
                }
                _ => {}
            }
        }
        // IActivationFactory n'est pas dans les métadonnées (en-tête
        // public activation.h) : ActivateInstance(&IInspectable).
        let idx = t.ifaces.len();
        let iid = parse_guid("{00000035-0000-0000-C000-000000000046}").unwrap_or([0; 16]);
        t.ifaces.push(Iface {
            name: super::classes::ACTIVATION_FACTORY,
            iid,
            methods: vec![Method {
                name: "ActivateInstance",
                params: parse_params("<o:Object"),
            }],
        });
        t.iface_by_name.insert(super::classes::ACTIVATION_FACTORY, idx);
        t.iface_by_iid.insert(iid, idx);
        t
    })
}

impl Table {
    pub fn iface(&self, name: &str) -> Option<&Iface> {
        self.iface_by_name.get(name).map(|&i| &self.ifaces[i])
    }
    /// Interfaces d'une classe et de ses classes de base, la défaut en tête.
    pub fn class_ifaces(&self, class: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut c = self.classes.get(class);
        let mut first = true;
        while let Some(cl) = c {
            if first {
                if let Some(&i) = self.iface_by_name.get(cl.default) {
                    out.push(i);
                }
                first = false;
            }
            for name in &cl.ifaces {
                if let Some(&i) = self.iface_by_name.get(name) {
                    if !out.contains(&i) {
                        out.push(i);
                    }
                }
            }
            c = self.classes.get(cl.base);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_xaml_lisible() {
        let t = get();
        let app = t.iface("Windows.UI.Xaml.IApplicationFactory").unwrap();
        assert_eq!(app.iid, parse_guid("{93BBE361-BE5A-4EE3-B4A3-95118DC97A89}").unwrap());
        let m = &app.methods[0];
        assert_eq!(m.name, "CreateInstance");
        assert_eq!(m.params.len(), 3);
        assert_eq!((m.params[0].dir, m.params[0].code), (b'>', b'o'));
        assert_eq!((m.params[1].dir, m.params[2].dir), (b'<', b'<'));
        // Instanciation paramétrée avec un nom à virgule.
        let ifs = t.class_ifaces("Windows.UI.Xaml.Controls.Button");
        assert!(ifs.len() > 8, "{}", ifs.len());
        let names: Vec<&str> = ifs.iter().map(|&i| t.ifaces[i].name).collect();
        assert!(names.contains(&"Windows.UI.Xaml.IUIElement"));
        assert!(names.contains(&"Windows.UI.Xaml.IDependencyObject"));
        let fe = t.iface("Windows.UI.Xaml.IFrameworkElement").unwrap();
        let w = fe.methods.iter().find(|m| m.name == "put_Width").unwrap();
        assert!(w.params[0].is_float());
        let margin = fe.methods.iter().find(|m| m.name == "put_Margin").unwrap();
        assert_eq!(margin.params[0].size, 32);
        assert!(margin.params[0].by_pointer());
    }
}
