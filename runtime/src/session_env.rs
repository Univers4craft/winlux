//! Variables de la session Linux que les programmes Windows ne voient pas
//! (#1773).
//!
//! La session exporte `QT_QPA_PLATFORMTHEME=gtk3` pour que les programmes Qt
//! Linux suivent le thème GTK. Un programme Windows qui embarque son propre
//! Qt 6 (Audacity, qView, nomacs) lit la même variable, cherche un thème
//! « gtk3 » parmi ses greffons Windows et s'arrête avant sa première fenêtre.
//!
//! Ces variables sont donc retirées de l'environnement du processus dès le
//! démarrage du runtime : le bloc de `GetEnvironmentStrings`,
//! `GetEnvironmentVariable`, la CRT (`getenv`, `_environ`), wow32 et
//! `System.Environment` lisent tous cet environnement, et aucun ne les voit.
//! Leur valeur est notée dans [`RECORD`] et rendue aux programmes Linux que
//! Winlux lance (`xdg-open`, appli Linux ouverte par `ShellExecute` ou
//! `CreateProcess`), qui gardent ainsi le thème de la session.
//!
//! Un programme Windows reste libre de poser lui-même `QT_PLUGIN_PATH` pour
//! un enfant : au démarrage d'un runtime enfant, seule une valeur égale à
//! celle de la session est retirée.

use std::ffi::{OsStr, OsString};
use std::process::Command;

/// Variables de la session propres aux programmes Qt Linux.
pub const HIDDEN: &[&str] = &[
    "QT_QPA_PLATFORMTHEME",
    "QT_QPA_PLATFORM",
    "QT_QPA_PLATFORM_PLUGIN_PATH",
    "QT_PLUGIN_PATH",
    "QT_STYLE_OVERRIDE",
];

/// Valeurs de la session retirées, pour les runtimes enfants et les
/// programmes Linux : `NOM=valeur` séparés par [`SEP`].
pub const RECORD: &str = "WINLUX_LINUX_ENV";
const SEP: char = '\u{1e}';

fn decode(record: &OsStr) -> Vec<(String, String)> {
    record
        .to_string_lossy()
        .split(SEP)
        .filter_map(|pair| pair.split_once('='))
        .filter(|(k, _)| HIDDEN.contains(k))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn encode(pairs: &[(String, String)]) -> String {
    let list: Vec<String> = pairs.iter().map(|(k, v)| format!("{k}={v}")).collect();
    list.join(&SEP.to_string())
}

/// Ce que le démarrage fait de l'environnement `get` : les variables à
/// retirer et la valeur de [`RECORD`] à poser.
fn plan(get: impl Fn(&str) -> Option<OsString>) -> (Vec<&'static str>, String) {
    if let Some(record) = get(RECORD) {
        // Runtime enfant : la session a déjà été notée par le premier.
        let session = decode(&record);
        let remove = HIDDEN
            .iter()
            .copied()
            .filter(|name| {
                get(name).is_some_and(|v| {
                    session
                        .iter()
                        .any(|(k, s)| k.as_str() == *name && v.as_os_str() == OsStr::new(s))
                })
            })
            .collect();
        return (remove, record.to_string_lossy().into_owned());
    }
    let mut pairs = Vec::new();
    let mut remove = Vec::new();
    for name in HIDDEN {
        if let Some(v) = get(name) {
            pairs.push((name.to_string(), v.to_string_lossy().into_owned()));
            remove.push(*name);
        }
    }
    (remove, encode(&pairs))
}

/// Au tout début de `main`, avant le premier fil : retire les variables Qt
/// de la session de l'environnement vu par le programme Windows.
pub fn hide_session_vars() {
    let (remove, record) = plan(|name| std::env::var_os(name));
    for name in remove {
        std::env::remove_var(name);
    }
    std::env::set_var(RECORD, record);
}

/// Rend les variables de la session à un programme Linux lancé par Winlux,
/// sauf celles que l'environnement courant ou la commande fixent déjà.
pub fn restore_for_linux(cmd: &mut Command) {
    let Some(record) = std::env::var_os(RECORD) else {
        return;
    };
    for (key, value) in decode(&record) {
        let set_by_cmd = cmd.get_envs().any(|(k, _)| k == OsStr::new(&key));
        if !set_by_cmd && std::env::var_os(&key).is_none() {
            cmd.env(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, OsString> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), OsString::from(v)))
            .collect()
    }

    #[test]
    fn variables_qt_de_la_session_retirees_1773() {
        let e = env(&[
            ("QT_QPA_PLATFORMTHEME", "gtk3"),
            ("QT_STYLE_OVERRIDE", "Fusion"),
            ("PATH", "/usr/bin"),
        ]);
        let (remove, record) = plan(|n| e.get(n).cloned());
        assert_eq!(remove, ["QT_QPA_PLATFORMTHEME", "QT_STYLE_OVERRIDE"]);
        assert_eq!(
            decode(OsStr::new(&record)),
            [
                ("QT_QPA_PLATFORMTHEME".to_string(), "gtk3".to_string()),
                ("QT_STYLE_OVERRIDE".to_string(), "Fusion".to_string()),
            ]
        );
        // Session sans Qt : rien à retirer, mais le premier runtime est noté.
        let vide = env(&[("PATH", "/usr/bin")]);
        let (remove, record) = plan(|n| vide.get(n).cloned());
        assert!(remove.is_empty());
        assert_eq!(record, "");
    }

    #[test]
    fn enfant_garde_la_valeur_posee_par_le_programme_1773() {
        let record = encode(&[
            ("QT_QPA_PLATFORMTHEME".into(), "gtk3".into()),
            ("QT_PLUGIN_PATH".into(), "/usr/lib/qt6/plugins".into()),
        ]);
        let e = env(&[
            (RECORD, record.as_str()),
            // Rendue par erreur par un lanceur Linux : retirée à nouveau.
            ("QT_QPA_PLATFORMTHEME", "gtk3"),
            // Posée par le programme Windows pour son enfant : gardée.
            ("QT_PLUGIN_PATH", "C:\\Appli\\plugins"),
        ]);
        let (remove, kept) = plan(|n| e.get(n).cloned());
        assert_eq!(remove, ["QT_QPA_PLATFORMTHEME"]);
        assert_eq!(kept, record);
    }

    #[test]
    fn enregistrement_ne_rend_que_les_variables_qt_1773() {
        let record = format!("QT_QPA_PLATFORM=xcb{SEP}LD_PRELOAD=/tmp/x.so{SEP}sans-egal");
        assert_eq!(
            decode(OsStr::new(&record)),
            [("QT_QPA_PLATFORM".to_string(), "xcb".to_string())]
        );
    }
}
