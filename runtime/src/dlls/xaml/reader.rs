//! XamlReader.Load : lecture d'un petit balisage XAML en objets du moteur.
//!
//! Ce que Winlux sait lire pour l'instant : des éléments imbriqués, leurs
//! attributs, `x:Key` dans un ResourceDictionary, les couleurs (#RGB,
//! #ARGB, #RRGGBB, #AARRGGBB, nommées) et `{ThemeResource Nom}` /
//! `{StaticResource Nom}` résolus par les ressources de thème de Winlux.
//! React Native for Windows s'en sert pour ses pinceaux de couleur de
//! plateforme (Forgejo #472). Écrit pour Winlux d'après la description
//! publique du langage XAML.

use super::{new_hstring, new_instance, table, Val};

#[derive(Debug, PartialEq)]
pub(crate) struct Element {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Element>,
}

/// Analyse le texte en arbre d'éléments ; `None` si le balisage est mal
/// formé. Le texte entre les balises est ignoré.
pub(crate) fn parse(text: &str) -> Option<Element> {
    let mut stack: Vec<Element> = Vec::new();
    let mut rest = text;
    let mut root = None;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(r) = rest.strip_prefix("!--") {
            rest = &r[r.find("-->")? + 3..];
            continue;
        }
        if rest.starts_with('?') || rest.starts_with('!') {
            rest = &rest[rest.find('>')? + 1..];
            continue;
        }
        if let Some(r) = rest.strip_prefix('/') {
            let end = r.find('>')?;
            let name = r[..end].trim();
            rest = &r[end + 1..];
            let done = stack.pop()?;
            if done.name != name {
                return None;
            }
            match stack.last_mut() {
                Some(parent) => parent.children.push(done),
                None => root = Some(done),
            }
            continue;
        }
        // Balise ouvrante : nom, attributs (valeurs entre ' ou "), puis
        // « > » ou « /> ».
        let name_end = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/')?;
        let mut el = Element {
            name: rest[..name_end].to_string(),
            attrs: Vec::new(),
            children: Vec::new(),
        };
        rest = &rest[name_end..];
        let closed;
        loop {
            rest = rest.trim_start();
            if let Some(r) = rest.strip_prefix("/>") {
                rest = r;
                closed = true;
                break;
            }
            if let Some(r) = rest.strip_prefix('>') {
                rest = r;
                closed = false;
                break;
            }
            let eq = rest.find('=')?;
            let key = rest[..eq].trim().to_string();
            let r = rest[eq + 1..].trim_start();
            let quote = r.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let r = &r[1..];
            let end = r.find(quote)?;
            el.attrs.push((key, unescape(&r[..end])));
            rest = &r[end + 1..];
        }
        if closed {
            match stack.last_mut() {
                Some(parent) => parent.children.push(el),
                None => root = Some(el),
            }
        } else {
            stack.push(el);
        }
    }
    if stack.is_empty() {
        root
    } else {
        None
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Couleur { A, R, G, B } d'une valeur d'attribut.
pub(crate) fn color(v: &str) -> Option<[u8; 4]> {
    let v = v.trim();
    if let Some(inner) = v.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        let mut it = inner.split_whitespace();
        let kind = it.next()?;
        let name = it.next()?;
        return matches!(kind, "ThemeResource" | "StaticResource")
            .then(|| super::theme::color_for(name));
    }
    if let Some(hex) = v.strip_prefix('#') {
        let n = u32::from_str_radix(hex, 16).ok()?;
        let d = |x: u32| (x * 17) as u8;
        return match hex.len() {
            3 => Some([0xFF, d(n >> 8 & 15), d(n >> 4 & 15), d(n & 15)]),
            4 => Some([d(n >> 12 & 15), d(n >> 8 & 15), d(n >> 4 & 15), d(n & 15)]),
            6 => Some([0xFF, (n >> 16) as u8, (n >> 8) as u8, n as u8]),
            8 => Some([(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8]),
            _ => None,
        };
    }
    super::colors::named(v)
}

/// Nom complet d'une classe XAML d'après le nom d'élément.
fn class_of(name: &str) -> Option<String> {
    let t = table::get();
    let short = name.rsplit(':').next()?;
    [
        "Windows.UI.Xaml.Controls.",
        "Windows.UI.Xaml.Media.",
        "Windows.UI.Xaml.",
        "Windows.UI.Xaml.Documents.",
        "Windows.UI.Xaml.Shapes.",
    ]
    .iter()
    .map(|ns| format!("{ns}{short}"))
    .find(|c| t.classes.contains_key(c.as_str()))
}

fn number(v: &str) -> Option<Val> {
    v.trim()
        .parse::<f64>()
        .ok()
        .map(|n| Val::Raw(n.to_le_bytes().to_vec()))
}

/// Construit l'objet d'un élément ; rend son pointeur par défaut, avec la
/// référence de création.
fn build(el: &Element) -> Option<usize> {
    let class = class_of(&el.name)?;
    let o = new_instance(&class, 0);
    for (k, v) in &el.attrs {
        if k.starts_with("xmlns") || k.contains(':') {
            continue;
        }
        let val = match k.as_str() {
            "Color" => color(v).map(|c| Val::Raw(c.to_vec())),
            "Width" | "Height" | "Opacity" | "FontSize" => number(v),
            "Background" | "Foreground" | "Fill" | "Stroke" | "BorderBrush" => color(v).map(|c| {
                let b = new_instance("Windows.UI.Xaml.Media.SolidColorBrush", 0);
                b.set_prop("Color", Val::Raw(c.to_vec()));
                Val::Obj(b.default_ptr())
            }),
            _ => Some(Val::Str(unsafe { new_hstring(v) })),
        };
        match val {
            Some(val) => o.set_prop(k, val),
            None => super::not_served("XamlReader", &format!("attribut {k}=« {v} »"), &class),
        }
    }
    if class == "Windows.UI.Xaml.ResourceDictionary" {
        for child in &el.children {
            let key = child
                .attrs
                .iter()
                .find(|(k, _)| k == "x:Key")
                .map(|(_, v)| v.clone());
            match (key, build(child)) {
                (Some(key), Some(p)) => {
                    let k = Val::Str(unsafe { new_hstring(&key) });
                    o.state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .map
                        .push((k, Val::Obj(p)));
                }
                (_, p) => {
                    if let Some(p) = p {
                        unsafe { super::release(p) };
                    }
                    super::not_served(
                        "XamlReader",
                        &format!("ressource {} sans clé", child.name),
                        &class,
                    );
                }
            }
        }
    } else if !el.children.is_empty() {
        super::not_served("XamlReader", &format!("enfants de {}", el.name), &class);
    }
    Some(o.default_ptr())
}

/// XamlReader.Load(xaml) : l'objet racine, ou `None` (balisage mal formé
/// ou élément inconnu).
pub fn load(text: &str) -> Option<usize> {
    let root = parse(text)?;
    build(&root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balisage_et_couleurs() {
        let x = "<ResourceDictionary xmlns='a' xmlns:x='b'>  <SolidColorBrush x:Key='K' Color='{ThemeResource SystemAccentColor}' /></ResourceDictionary>";
        let e = parse(x).unwrap();
        assert_eq!(e.name, "ResourceDictionary");
        assert_eq!(e.children.len(), 1);
        assert_eq!(
            e.children[0].attrs[0],
            ("x:Key".to_string(), "K".to_string())
        );
        assert!(parse("<A><B></A>").is_none());
        assert_eq!(color("#80FF0000"), Some([0x80, 0xFF, 0, 0]));
        assert_eq!(color("#F00"), Some([0xFF, 0xFF, 0, 0]));
        assert_eq!(color("Red"), Some([0xFF, 0xFF, 0, 0]));
        assert_eq!(
            color("{ThemeResource SystemAccentColor}"),
            Some([0xFF, 0x1F, 0x6F, 0xB5])
        );
    }

    #[test]
    fn dictionnaire_de_pinceaux() {
        let x = "<ResourceDictionary xmlns='a' xmlns:x='b'><SolidColorBrush x:Key='SystemAccentColor' Color='{ThemeResource SystemAccentColor}' /></ResourceDictionary>";
        let p = load(x).unwrap();
        let o = unsafe { super::super::obj_of(p) }.unwrap();
        assert_eq!(o.class, "Windows.UI.Xaml.ResourceDictionary");
        let st = o.state.lock().unwrap();
        assert_eq!(st.map.len(), 1);
        assert_eq!(st.map[0].0.text(), "SystemAccentColor");
        let b = unsafe { super::super::obj_of(st.map[0].1.as_obj()) }.unwrap();
        assert_eq!(b.class, "Windows.UI.Xaml.Media.SolidColorBrush");
        assert_eq!(
            b.prop("Color").and_then(|v| v.as_raw_u64()),
            Some(u32::from_le_bytes([0xFF, 0x1F, 0x6F, 0xB5]) as u64)
        );
    }
}
