//! Comptes Microsoft retenus par le gestionnaire de comptes web
//! (Forgejo #620) et point d'accès de jeton du compte Microsoft.
//!
//! Après une connexion réussie dans la fenêtre de connexion (#556, #616),
//! Winlux retient le compte : identifiant d'application (`client_id`),
//! identifiant du compte (`user_id`), portée et jeton de rafraîchissement.
//! Au lancement suivant, `FindAllAccountsAsync` rend ce compte et
//! `GetTokenSilentlyAsync` obtient un nouveau jeton d'accès sans fenêtre
//! (`grant_type=refresh_token`).
//!
//! Rangement : `~/.local/share/winlux/identifiants/wam-microsoft`, lisible
//! par le seul compte (fichier 0600, dossier 0700), comme le coffre
//! d'identifiants de Winlux (`credentials.rs`). Les jetons n'apparaissent
//! jamais au journal.
//!
//! Sources : documentation publique de Microsoft sur OAuth 2.0 pour les
//! comptes Microsoft (point d'accès `oauth20_token.srf`, `grant_type`
//! `authorization_code` et `refresh_token`, réponse JSON `access_token`,
//! `refresh_token`, `user_id`, `error`, `error_description`).

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::sync::Mutex;

pub(crate) const DESKTOP: &str = "https://login.live.com/oauth20_desktop.srf";
const TOKEN: &str = "https://login.live.com/oauth20_token.srf";

/// Un compte retenu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved {
    pub client_id: String,
    pub user_id: String,
    pub scope: String,
    pub refresh: String,
}

/// Réponse réussie du point d'accès de jeton.
#[derive(Debug, PartialEq)]
pub(crate) struct Reply {
    pub access: String,
    pub refresh: String,
    pub user_id: String,
}

/// Encodage d'un paramètre de formulaire (RFC 3986, non réservés).
pub(crate) fn encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

pub(crate) fn code_body(client_id: &str, code: &str) -> String {
    format!(
        "client_id={}&code={}&grant_type=authorization_code&redirect_uri={}",
        encode(client_id),
        encode(code),
        encode(DESKTOP)
    )
}

pub(crate) fn refresh_body(client_id: &str, refresh: &str, scope: &str) -> String {
    let mut b = format!(
        "client_id={}&refresh_token={}&grant_type=refresh_token&redirect_uri={}",
        encode(client_id),
        encode(refresh),
        encode(DESKTOP)
    );
    if !scope.is_empty() {
        b.push_str(&format!("&scope={}", encode(scope)));
    }
    b
}

/// Lit la réponse JSON du point d'accès de jeton.
pub(crate) fn read_reply(json: &str) -> Result<Reply, String> {
    use super::webview2::{parse_flat, Val};
    let Some(m) = parse_flat(json) else {
        return Err("réponse illisible du serveur de comptes".into());
    };
    let text = |k: &str| match m.get(k) {
        Some(Val::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let access = text("access_token");
    if access.is_empty() {
        let e = text("error");
        let d = text("error_description");
        return Err(if e.is_empty() {
            "le serveur de comptes n'a rendu aucun jeton".into()
        } else {
            format!("{e} : {d}")
        });
    }
    Ok(Reply {
        access,
        refresh: text("refresh_token"),
        user_id: text("user_id"),
    })
}

/// Envoie `body` au point d'accès de jeton (curl ; le corps passe par
/// l'entrée standard, pas par la ligne de commande).
pub(crate) fn post(body: &str) -> Result<Reply, String> {
    let mut child = std::process::Command::new("/usr/bin/curl")
        .args([
            "-sS",
            "--max-time",
            "30",
            "--proto",
            "=https",
            "-H",
            "Content-Type: application/x-www-form-urlencoded",
            "--data-binary",
            "@-",
            TOKEN,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("curl introuvable : {e}"))?;
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(body.as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("curl : {e}"))?;
    read_reply(&String::from_utf8_lossy(&out.stdout))
}

static LOCK: Mutex<()> = Mutex::new(());

fn store_file() -> Option<std::path::PathBuf> {
    let d = crate::paths::data_dir()?.join("identifiants");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&d)
        .ok()?;
    Some(d.join("wam-microsoft"))
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}
fn unhex(s: &str) -> Option<String> {
    let b: Option<Vec<u8>> = (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect();
    String::from_utf8(b?).ok()
}

pub(crate) fn parse(text: &str) -> Vec<Saved> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            if f.len() != 4 {
                return None;
            }
            Some(Saved {
                client_id: unhex(f[0])?,
                user_id: unhex(f[1])?,
                scope: unhex(f[2])?,
                refresh: unhex(f[3])?,
            })
        })
        .collect()
}

pub(crate) fn render(all: &[Saved]) -> String {
    all.iter()
        .map(|s| {
            format!(
                "{}\t{}\t{}\t{}\n",
                hex(&s.client_id),
                hex(&s.user_id),
                hex(&s.scope),
                hex(&s.refresh)
            )
        })
        .collect()
}

/// Comptes retenus (tous, ou ceux de `client_id`).
pub(crate) fn list(client_id: Option<&str>) -> Vec<Saved> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = store_file() else {
        return Vec::new();
    };
    let all = parse(&std::fs::read_to_string(f).unwrap_or_default());
    all.into_iter()
        .filter(|s| client_id.is_none_or(|c| c == s.client_id))
        .collect()
}

/// Retient (ou remplace) le compte `s` : même application, même compte.
pub(crate) fn save(s: &Saved) {
    if s.refresh.is_empty() || s.user_id.is_empty() {
        return;
    }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = store_file() else {
        return;
    };
    let mut all = parse(&std::fs::read_to_string(&f).unwrap_or_default());
    all.retain(|x| !(x.client_id == s.client_id && x.user_id == s.user_id));
    all.push(s.clone());
    let tmp = f.with_extension("tmp");
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut o| o.write_all(render(&all).as_bytes()));
    if written.is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}

/// Oublie le compte `user_id` de `client_id` (jeton de rafraîchissement
/// refusé par le serveur).
pub(crate) fn forget(client_id: &str, user_id: &str) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = store_file() else {
        return;
    };
    let mut all = parse(&std::fs::read_to_string(&f).unwrap_or_default());
    let n = all.len();
    all.retain(|x| !(x.client_id == client_id && x.user_id == user_id));
    if all.len() != n {
        let _ = std::fs::write(&f, render(&all));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comptes_retenus_620() {
        let a = Saved {
            client_id: "abc".into(),
            user_id: "u1".into(),
            scope: "service::ssl.live.com::MBI_SSL".into(),
            refresh: "M.R/x\ty".into(),
        };
        let text = render(std::slice::from_ref(&a));
        assert!(!text.contains("M.R"));
        assert_eq!(parse(&text), vec![a]);
        assert_eq!(parse("abc\tdef\n"), vec![]);
        assert_eq!(
            refresh_body("abc", "M.R", "s::x"),
            "client_id=abc&refresh_token=M.R&grant_type=refresh_token&redirect_uri=https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf&scope=s%3A%3Ax"
        );
        assert_eq!(
            read_reply(
                r#"{"access_token":"EwA","refresh_token":"M.R","user_id":"u1","expires_in":3600}"#
            ),
            Ok(Reply {
                access: "EwA".into(),
                refresh: "M.R".into(),
                user_id: "u1".into()
            })
        );
        assert!(
            read_reply(r#"{"error":"invalid_grant","error_description":"bad"}"#)
                .unwrap_err()
                .contains("invalid_grant")
        );
    }
}
