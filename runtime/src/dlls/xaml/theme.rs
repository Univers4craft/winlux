//! Ressources de thème de Winlux : ce que le dictionnaire de l'application
//! rend quand le programme cherche une ressource système qu'il n'a pas
//! définie lui-même (pinceaux de fond, de texte, d'accent…). Couleurs
//! choisies par Winlux (thème clair), sans rien reprendre d'un thème
//! existant (Forgejo #46).

use super::{new_instance, Val};

/// Couleur ARGB pour un nom de ressource, d'après les mots qu'il contient.
pub(crate) fn color_for(name: &str) -> [u8; 4] {
    let n = name.to_ascii_lowercase();
    let has = |w: &str| n.contains(w);
    if has("transparent") {
        [0, 0, 0, 0]
    } else if has("accent") {
        [0xFF, 0x1F, 0x6F, 0xB5]
    } else if has("disabled") {
        [0xFF, 0xA0, 0xA0, 0xA0]
    } else if has("border") || has("stroke") || has("divider") {
        [0xFF, 0xD0, 0xD0, 0xD4]
    } else if has("background") || has("fill") || has("chrome") || has("althigh") {
        [0xFF, 0xF6, 0xF6, 0xF7]
    } else {
        // Texte et premier plan.
        [0xFF, 0x20, 0x20, 0x24]
    }
}

/// Ressource système de nom `name`, ou `None` si Winlux n'en sert pas de ce
/// genre. Le `Val` rendu porte la référence de création.
pub fn system_resource(name: &str) -> Option<Val> {
    if name.ends_with("Brush") {
        let b = new_instance("Windows.UI.Xaml.Media.SolidColorBrush", 0);
        let [a, r, g, bl] = color_for(name);
        b.set_prop("Color", Val::Raw(vec![a, r, g, bl]));
        b.set_prop("Opacity", Val::Raw(1.0f64.to_le_bytes().to_vec()));
        if super::trace_on() {
            eprintln!("winlux[xaml] ressource de thème « {name} » servie par Winlux");
        }
        return Some(Val::Obj(b.default_ptr()));
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn palette_par_mot() {
        assert_eq!(super::color_for("SystemControlTransparentBrush")[0], 0);
        assert_eq!(super::color_for("SystemAccentColorBrush")[3], 0xB5);
        assert_eq!(
            super::color_for("TextControlForeground"),
            [0xFF, 0x20, 0x20, 0x24]
        );
    }
}
