//! Fenêtre de connexion au compte Microsoft du gestionnaire de comptes web
//! (`RequestTokenForWindowAsync`, Forgejo #556, étape 2 de #2511).
//!
//! Une fenêtre de Winlux, rattachée à celle de l'application, montre la
//! page d'autorisation OAuth 2.0 publique du compte Microsoft
//! (`https://login.live.com/oauth20_authorize.srf`, adresse de retour des
//! applications de bureau `https://login.live.com/oauth20_desktop.srf`)
//! dans le moteur web maison (winlux-webview, WebKitGTK). La personne s'y
//! connecte elle-même : Winlux ne lit ni ne tape aucun mot de passe.
//!
//! - Retour sur l'adresse de bureau avec `code` : la connexion a abouti.
//!   Le code est échangé contre un jeton au point d'accès public
//!   `https://login.live.com/oauth20_token.srf` (`grant_type` =
//!   `authorization_code`, Forgejo #616) ; la demande se termine en
//!   `Success` avec une `WebTokenResponse` qui porte le jeton d'accès et un
//!   `WebAccount` connecté (Id : `user_id` de la réponse). Si l'échange
//!   échoue : `ProviderError` avec le message du serveur.
//! - Retour avec `error`, ou fenêtre fermée : `UserCancel`.
//!
//! Le code, le jeton et le jeton de rafraîchissement ne sont jamais écrits
//! au journal ni sur le disque (le compte n'est pas encore retenu d'un
//! lancement à l'autre).
//!
//! Sources : documentation publique de Microsoft sur OAuth 2.0 pour les
//! comptes Microsoft (points d'accès `oauth20_authorize.srf`,
//! `oauth20_desktop.srf`, paramètres `client_id`, `scope`,
//! `response_type`, `redirect_uri`) et `WebTokenRequestStatus`.

use super::webbrowser::moteur;
use std::sync::Mutex;

const AUTHORIZE: &str = "https://login.live.com/oauth20_authorize.srf";
const DESKTOP: &str = "https://login.live.com/oauth20_desktop.srf";
const TOKEN: &str = "https://login.live.com/oauth20_token.srf";
const CLASS: &str = "WinluxConnexionCompte";

const WM_SIZE: u32 = 0x0005;
const WM_CLOSE: u32 = 0x0010;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;

struct Pending {
    hwnd: usize,
    client_id: String,
    /// Fournisseur de la requête (une référence).
    provider: usize,
    /// Opération en attente (une référence).
    op: usize,
    engine: Option<moteur::Engine>,
}

static PENDING: Mutex<Vec<Pending>> = Mutex::new(Vec::new());

fn lock() -> std::sync::MutexGuard<'static, Vec<Pending>> {
    PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Encodage d'un paramètre d'adresse (RFC 3986, caractères non réservés).
fn encode(s: &str) -> String {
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

/// Adresse de la page d'autorisation.
fn authorize_url(client_id: &str, scope: &str) -> String {
    let mut url = format!(
        "{AUTHORIZE}?client_id={}&response_type=code&redirect_uri={}",
        encode(client_id),
        encode(DESKTOP)
    );
    if !scope.is_empty() {
        url.push_str(&format!("&scope={}", encode(scope)));
    }
    url
}

/// Issue d'une adresse de retour : Some(true) code reçu, Some(false)
/// erreur ou refus, None si ce n'est pas l'adresse de retour.
fn outcome(uri: &str) -> Option<Result<String, ()>> {
    let rest = uri.strip_prefix(DESKTOP)?;
    let query = rest.trim_start_matches(['?', '#']);
    let get = |k: &str| {
        query.split(['&', '#', '?']).find_map(|p| {
            let (n, v) = p.split_once('=').unwrap_or((p, ""));
            (n == k).then(|| decode(v))
        })
    };
    if let Some(code) = get("code") {
        Some(Ok(code))
    } else if get("error").is_some() {
        Some(Err(()))
    } else {
        None
    }
}

/// Décodage d'un paramètre d'adresse (%XX et +).
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
                continue;
            }
            (b'+', _) => out.push(b' '),
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Corps de la demande de jeton (application/x-www-form-urlencoded).
fn token_body(client_id: &str, code: &str) -> String {
    format!(
        "client_id={}&code={}&grant_type=authorization_code&redirect_uri={}",
        encode(client_id),
        encode(code),
        encode(DESKTOP)
    )
}

/// Réponse du point d'accès de jeton : Ok((access_token, user_id)) ou
/// Err(message).
fn read_token_reply(json: &str) -> Result<(String, String), String> {
    use super::webview2::{parse_flat, Val};
    let Some(m) = parse_flat(json) else {
        return Err("réponse illisible du serveur de comptes".into());
    };
    let text = |k: &str| match m.get(k) {
        Some(Val::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let token = text("access_token");
    if token.is_empty() {
        let e = text("error");
        let d = text("error_description");
        return Err(if e.is_empty() {
            "le serveur de comptes n'a rendu aucun jeton".into()
        } else {
            format!("{e} : {d}")
        });
    }
    Ok((token, text("user_id")))
}

/// Échange le code contre un jeton (curl, corps passé par l'entrée
/// standard : le code n'apparaît pas dans la ligne de commande).
fn exchange(client_id: &str, code: &str) -> Result<(String, String), String> {
    use std::io::Write;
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
        let _ = i.write_all(token_body(client_id, code).as_bytes());
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("curl : {e}"))?;
    read_token_reply(&String::from_utf8_lossy(&out.stdout))
}

/// Adresse sans ses valeurs (noms de paramètres seuls), pour le journal :
/// un code d'autorisation n'y est jamais écrit.
fn shape(uri: &str) -> String {
    let (base, rest) = uri.split_at(uri.find(['?', '#']).unwrap_or(uri.len()));
    let names: Vec<&str> = rest
        .split(['?', '#', '&'])
        .filter(|p| !p.is_empty())
        .map(|p| p.split('=').next().unwrap_or(""))
        .collect();
    format!("{base} [{}]", names.join(","))
}

unsafe fn ensure_class() {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let name: Vec<u16> = CLASS.encode_utf16().chain(std::iter::once(0)).collect();
    let wc = super::gui::WndClassExA {
        size: std::mem::size_of::<super::gui::WndClassExA>() as u32,
        style: 0,
        wnd_proc: wnd_proc as *const () as usize,
        cls_extra: 0,
        wnd_extra: 0,
        instance: 0,
        icon: 0,
        cursor: 0,
        background: 6,
        menu_name: std::ptr::null(),
        class_name: name.as_ptr() as *const u8,
        icon_sm: 0,
    };
    super::user32::register_class_ex_w(&wc);
    std::mem::forget(name);
}

/// Demande passée au fil de la fenêtre.
struct Start {
    owner: usize,
    client_id: String,
    /// Fournisseur de la requête (une référence, rendue au fil).
    provider: usize,
    url: String,
    op: usize,
    /// 0 en cours, 1 fenêtre ouverte, -1 échec.
    state: std::sync::atomic::AtomicI32,
}

/// Ouvre la fenêtre de connexion pour l'opération `op` (une référence est
/// prise). Elle vit sur un fil à elle, avec sa boucle de messages : le fil
/// qui demande le jeton peut attendre l'opération sans en faire tourner.
/// Faux si le moteur web manque ou si la fenêtre n'a pu être créée.
pub unsafe fn open(owner: usize, provider: usize, client_id: &str, scope: &str, op: usize) -> bool {
    use std::sync::atomic::Ordering;
    if client_id.is_empty() || !super::webview2::helper_available() {
        return false;
    }
    let start: &'static Start = Box::leak(Box::new(Start {
        owner,
        client_id: client_id.to_string(),
        provider,
        url: authorize_url(client_id, scope),
        op,
        state: std::sync::atomic::AtomicI32::new(0),
    }));
    let h = super::kernel32::create_thread(
        0,
        0,
        window_thread as *const () as usize,
        start as *const Start as usize,
        0,
        std::ptr::null_mut(),
    );
    if h == 0 {
        return false;
    }
    super::kernel32::close_handle(h);
    let mut waited = 0;
    while start.state.load(Ordering::Acquire) == 0 && waited < 10_000 {
        std::thread::sleep(std::time::Duration::from_millis(1));
        waited += 1;
    }
    start.state.load(Ordering::Acquire) == 1
}

unsafe extern "win64" fn window_thread(param: usize) -> u32 {
    use std::sync::atomic::Ordering;
    let start = &*(param as *const Start);
    ensure_class();
    let class: Vec<u16> = CLASS.encode_utf16().chain(std::iter::once(0)).collect();
    let title: Vec<u16> = "Connexion au compte Microsoft"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let hwnd = super::user32::create_window_ex_w(
        0,
        class.as_ptr(),
        title.as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        480,
        640,
        start.owner,
        0,
        0,
        std::ptr::null_mut(),
    );
    if hwnd == 0 {
        start.state.store(-1, Ordering::Release);
        return 1;
    }
    let Some(engine) = moteur::Engine::start(hwnd) else {
        super::user32::destroy_window(hwnd);
        start.state.store(-1, Ordering::Release);
        return 1;
    };
    engine.navigate(&start.url);
    super::winrt_wam_objets::add_ref(start.op);
    lock().push(Pending {
        hwnd,
        op: start.op,
        client_id: start.client_id.clone(),
        provider: {
            super::winrt_wam_objets::add_ref(start.provider);
            start.provider
        },
        engine: Some(engine),
    });
    crate::log_warn!(
        "com",
        "WebAuthenticationCoreManager : fenêtre de connexion ouverte sur {AUTHORIZE} (#556)"
    );
    start.state.store(1, Ordering::Release);
    let mut msg: super::gui::Msg = std::mem::zeroed();
    while super::user32::get_message_w(&mut msg, 0, 0, 0) > 0 {
        super::user32::translate_message(&msg);
        super::user32::dispatch_message_w(&msg);
    }
    0
}

/// Termine la demande de `hwnd` et ferme sa fenêtre.
unsafe fn finish(hwnd: usize, signed_in: Option<String>) {
    let pending = {
        let mut all = lock();
        let Some(i) = all.iter().position(|p| p.hwnd == hwnd) else {
            return;
        };
        all.remove(i)
    };
    drop(pending.engine);
    use super::winrt_wam_objets as o;
    let result = if let Some(code) = signed_in {
        match exchange(&pending.client_id, &code) {
            Ok((token, user_id)) => {
                crate::log_warn!(
                    "com",
                    "WebAuthenticationCoreManager : connexion faite, jeton reçu (#616)"
                );
                o::token_success(&token, o::new_account(pending.provider, &user_id, &user_id))
            }
            Err(why) => {
                crate::log_warn!(
                    "com",
                    "WebAuthenticationCoreManager : échange du code refusé : {why} (#616)"
                );
                o::token_result(o::STATUS_PROVIDER_ERROR, &why)
            }
        }
    } else {
        crate::log_warn!("com", "WebAuthenticationCoreManager : connexion annulée (#556)");
        o::token_result(o::STATUS_USER_CANCEL, "")
    };
    super::winrt_wam::complete_pending(pending.op, result);
    super::winrt_wam::release_op(pending.op);
    o::release(pending.provider);
    super::user32::destroy_window(hwnd);
    super::user32::post_quit_message(0);
}

unsafe extern "win64" fn wnd_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        moteur::WM_ENGINE => {
            for ev in moteur::take_events(hwnd) {
                let kind = moteur::text(&ev, "ev");
                if kind == "nav_starting" || kind == "source" {
                    let uri = moteur::text(&ev, "uri");
                    crate::trace!("connexion au compte : {kind} {}", shape(&uri));
                    if let Some(r) = outcome(&uri) {
                        finish(hwnd, r.ok());
                        break;
                    }
                }
            }
            0
        }
        WM_SIZE => {
            let (w, h) = ((lp & 0xffff) as i32, ((lp >> 16) & 0xffff) as i32);
            if let Some(e) = lock()
                .iter()
                .find(|p| p.hwnd == hwnd)
                .and_then(|p| p.engine.as_ref())
            {
                e.resize(w, h);
            }
            0
        }
        WM_CLOSE => {
            if lock().iter().any(|p| p.hwnd == hwnd) {
                finish(hwnd, None);
            } else {
                super::user32::destroy_window(hwnd);
            }
            0
        }
        _ => super::user32::def_window_proc_w(hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresse_et_retour_556() {
        let url = authorize_url("0000000040170455", "service::ssl.live.com::MBI_SSL");
        assert!(url.starts_with(
            "https://login.live.com/oauth20_authorize.srf?client_id=0000000040170455&response_type=code&redirect_uri=https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf"
        ));
        assert!(url.ends_with("&scope=service%3A%3Assl.live.com%3A%3AMBI_SSL"));
        assert_eq!(
            outcome("https://login.live.com/oauth20_desktop.srf?code=M.C5_a%2Db&lc=1036"),
            Some(Ok("M.C5_a-b".to_string()))
        );
        assert_eq!(outcome("https://login.live.com/oauth20_desktop.srf?error=access_denied"), Some(Err(())));
        assert_eq!(
            token_body("abc", "M.x/y"),
            "client_id=abc&code=M.x%2Fy&grant_type=authorization_code&redirect_uri=https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf"
        );
        assert_eq!(
            read_token_reply(r#"{"token_type":"bearer","expires_in":3600,"access_token":"EwA","user_id":"u1"}"#),
            Ok(("EwA".to_string(), "u1".to_string()))
        );
        assert!(read_token_reply(r#"{"error":"invalid_grant","error_description":"bad"}"#)
            .unwrap_err()
            .contains("invalid_grant"));
        assert_eq!(outcome("https://login.live.com/oauth20_desktop.srf?lc=1036"), None);
        assert_eq!(outcome("https://login.live.com/oauth20_authorize.srf?code=x"), None);
    }
}
