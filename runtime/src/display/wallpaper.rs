//! Fond d'écran d'un écran branché en cours de session (#476).
//!
//! xfdesktop range le fond par nom de connecteur
//! (`/backdrop/screen0/monitor<NOM>/workspace0/last-image`) et la session ne
//! le pose qu'à l'ouverture, pour les écrans déjà branchés : un téléviseur
//! ou un projecteur branché ensuite restait noir. Un écran allumé sans fond
//! reprend celui de l'écran principal (image et style), sinon celui du
//! premier écran qui en a un. Un fond déjà choisi n'est jamais remplacé.

use super::Output;

const CHANNEL: &str = "xfce4-desktop";
/// Style « agrandi » d'xfdesktop, celui que la session pose par défaut.
const DEFAULT_STYLE: &str = "5";

fn image_property(name: &str) -> String {
    format!("/backdrop/screen0/monitor{name}/workspace0/last-image")
}

fn style_property(name: &str) -> String {
    format!("/backdrop/screen0/monitor{name}/workspace0/image-style")
}

/// Ce qu'il faut poser : (écran, image, style) pour chaque écran allumé
/// sans fond. `read` rend la valeur d'une propriété du canal, si elle existe.
pub fn plan(
    outputs: &[Output],
    read: &dyn Fn(&str) -> Option<String>,
) -> Vec<(String, String, String)> {
    let on: Vec<&Output> = outputs
        .iter()
        .filter(|o| o.connected && o.geometry.is_some())
        .collect();
    let image = |o: &Output| read(&image_property(&o.name)).filter(|v| !v.is_empty());
    let source = on
        .iter()
        .filter(|o| o.primary)
        .chain(on.iter().filter(|o| !o.primary))
        .find_map(|o| image(o).map(|img| (o.name.clone(), img)));
    let Some((from, picture)) = source else {
        return Vec::new();
    };
    let style = read(&style_property(&from))
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or_else(|| DEFAULT_STYLE.into());
    on.iter()
        .filter(|o| image(o).is_none())
        .map(|o| (o.name.clone(), picture.clone(), style.clone()))
        .collect()
}

fn xfconf(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("xfconf-query")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Pose le fond des écrans qui n'en ont pas ; renvoie leur nombre. Sans
/// xfconf-query (autre bureau), rien n'est fait.
pub fn apply(outputs: &[Output]) -> usize {
    let read = |property: &str| xfconf(&["-c", CHANNEL, "-p", property]);
    let mut done = 0;
    for (name, picture, style) in plan(outputs, &read) {
        let image_ok = xfconf(&[
            "-c",
            CHANNEL,
            "-p",
            &image_property(&name),
            "-n",
            "-t",
            "string",
            "-s",
            &picture,
        ])
        .is_some();
        let style_ok = xfconf(&[
            "-c",
            CHANNEL,
            "-p",
            &style_property(&name),
            "-n",
            "-t",
            "int",
            "-s",
            &style,
        ])
        .is_some();
        if image_ok && style_ok {
            done += 1;
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn output(name: &str, primary: bool, on: bool) -> Output {
        Output {
            name: name.into(),
            connected: true,
            primary,
            geometry: on.then_some((1920, 1080, 0, 0)),
            mm: None,
            modes: Vec::new(),
        }
    }

    fn store(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn ecran_branche_reprend_le_fond_du_principal() {
        let outputs = [output("eDP-1", true, true), output("HDMI-1", false, true)];
        let s = store(&[
            (
                "/backdrop/screen0/monitoreDP-1/workspace0/last-image",
                "/home/a/Images/lac.jpg",
            ),
            ("/backdrop/screen0/monitoreDP-1/workspace0/image-style", "3"),
        ]);
        let p = plan(&outputs, &|k| s.get(k).cloned());
        assert_eq!(
            p,
            vec![("HDMI-1".into(), "/home/a/Images/lac.jpg".into(), "3".into())]
        );
    }

    #[test]
    fn fond_deja_choisi_garde_et_ecran_eteint_ignore() {
        let outputs = [
            output("eDP-1", true, true),
            output("HDMI-1", false, true),
            output("DP-1", false, false),
        ];
        let s = store(&[
            (
                "/backdrop/screen0/monitoreDP-1/workspace0/last-image",
                "/a.png",
            ),
            (
                "/backdrop/screen0/monitorHDMI-1/workspace0/last-image",
                "/b.png",
            ),
        ]);
        assert!(plan(&outputs, &|k| s.get(k).cloned()).is_empty());
    }

    #[test]
    fn principal_sans_fond_un_autre_ecran_sert_de_modele() {
        let outputs = [
            output("Virtual-1", true, true),
            output("Virtual-2", false, true),
        ];
        let s = store(&[(
            "/backdrop/screen0/monitorVirtual-2/workspace0/last-image",
            "/c.png",
        )]);
        let p = plan(&outputs, &|k| s.get(k).cloned());
        assert_eq!(
            p,
            vec![("Virtual-1".into(), "/c.png".into(), DEFAULT_STYLE.into())]
        );
    }

    #[test]
    fn aucun_fond_connu_rien_a_poser_et_style_douteux_remplace() {
        let outputs = [output("eDP-1", true, true), output("HDMI-1", false, true)];
        assert!(plan(&outputs, &|_| None).is_empty());
        let s = store(&[
            (
                "/backdrop/screen0/monitoreDP-1/workspace0/last-image",
                "/a.png",
            ),
            (
                "/backdrop/screen0/monitoreDP-1/workspace0/image-style",
                "5; rm",
            ),
        ]);
        assert_eq!(plan(&outputs, &|k| s.get(k).cloned())[0].2, DEFAULT_STYLE);
    }
}
