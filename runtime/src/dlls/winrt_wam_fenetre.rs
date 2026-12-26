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
//! Une valeur `state` aléatoire accompagne la demande : un retour qui ne
//! la rend pas est refusé. Le code et les jetons ne sont jamais écrits au
//! journal ; le compte retenu est rangé par `winrt_wam_comptes` (#620).
//!
//! Sources : documentation publique de Microsoft sur OAuth 2.0 pour les
//! comptes Microsoft (points d'accès `oauth20_authorize.srf`,
//! `oauth20_desktop.srf`, paramètres `client_id`, `scope`,
//! `response_type`, `redirect_uri`) et `WebTokenRequestStatus`.

use super::webbrowser::moteur;
use std::sync::Mutex;

const AUTHORIZE: &str = "https://login.live.com/oauth20_authorize.srf";
use super::winrt_wam_comptes::{self as comptes, encode, DESKTOP};
const CLASS: &str = "WinluxConnexionCompte";

const WM_SIZE: u32 = 0x0005;
const WM_CLOSE: u32 = 0x0010;
const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const CW_USEDEFAULT: i32 = 0x8000_0000u32 as i32;

struct Pending {
    hwnd: usize,
    client_id: String,
    scope: String,
    /// Valeur `state` attendue au retour.
    csrf: String,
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

/// Adresse de la page d'autorisation.
fn authorize_url(client_id: &str, scope: &str, state: &str) -> String {
    let mut url = format!(
        "{AUTHORIZE}?client_id={}&response_type=code&redirect_uri={}&state={}",
        encode(client_id),
        encode(DESKTOP),
        encode(state)
    );
    if !scope.is_empty() {
        url.push_str(&format!("&scope={}", encode(scope)));
    }
    url
}

/// Valeur aléatoire `state` (RFC 6749 § 10.12) : le retour qui ne la
/// rend pas est refusé.
fn new_state() -> String {
    use std::io::Read;
    let mut b = [0u8; 16];
    let ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_ok();
    if !ok {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        b = (t ^ (std::process::id() as u128) << 64).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Issue d'une adresse de retour : Some(Ok(code)) code reçu avec le bon
/// `state`, Some(Err) erreur, refus ou `state` faux, None si ce n'est pas
/// l'adresse de retour (exactement https://login.live.com/oauth20_desktop.srf,
/// suivie de rien, de « ? » ou de « # »).
fn outcome(uri: &str, state: &str) -> Option<Result<String, ()>> {
    let rest = uri.strip_prefix(DESKTOP)?;
    if !(rest.is_empty() || rest.starts_with(['?', '#'])) {
        return None;
    }
    let query = rest.trim_start_matches(['?', '#']);
    let get = |k: &str| {
        query.split(['&', '#', '?']).find_map(|p| {
            let (n, v) = p.split_once('=').unwrap_or((p, ""));
            (n == k).then(|| decode(v))
        })
    };
    if let Some(code) = get("code") {
        if get("state").as_deref() == Some(state) && !code.is_empty() {
            Some(Ok(code))
        } else {
            Some(Err(()))
        }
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
    scope: String,
    /// Valeur `state` attendue au retour.
    csrf: String,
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
    let state = new_state();
    let start: &'static Start = Box::leak(Box::new(Start {
        owner,
        client_id: client_id.to_string(),
        scope: scope.to_string(),
        csrf: state.clone(),
        provider,
        url: authorize_url(client_id, scope, &state),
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
        scope: start.scope.clone(),
        csrf: start.csrf.clone(),
        provider: {
            super::winrt_wam_objets::add_ref(start.provider);
            start.provider
        },
        engine: Some(engine),
    });
    crate::log_warn!(
        "com",
        "WebAuthenticationCoreManager : fenêtre de connexion ouverte sur {AUTHORIZE} pour l'application {} (#556)",
        start.client_id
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
        match comptes::post(&comptes::code_body(&pending.client_id, &code)) {
            Ok(reply) => {
                crate::log_warn!(
                    "com",
                    "WebAuthenticationCoreManager : connexion faite, jeton reçu (#616)"
                );
                comptes::save(&comptes::Saved {
                    client_id: pending.client_id.clone(),
                    user_id: reply.user_id.clone(),
                    scope: pending.scope.clone(),
                    refresh: reply.refresh.clone(),
                });
                o::token_success(
                    &reply.access,
                    o::new_account(pending.provider, &reply.user_id, &reply.user_id),
                )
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
        crate::log_warn!(
            "com",
            "WebAuthenticationCoreManager : connexion annulée (#556)"
        );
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
                    let state = lock()
                        .iter()
                        .find(|p| p.hwnd == hwnd)
                        .map(|p| p.csrf.clone())
                        .unwrap_or_default();
                    if let Some(r) = outcome(&uri, &state) {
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
        let url = authorize_url("0000000040170455", "service::ssl.live.com::MBI_SSL", "s1");
        assert!(url.starts_with(
            "https://login.live.com/oauth20_authorize.srf?client_id=0000000040170455&response_type=code&redirect_uri=https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf&state=s1"
        ));
        assert_eq!(new_state().len(), 32);
        assert_ne!(new_state(), new_state());
        // state absent ou faux : refusé ; adresse qui ne fait que commencer
        // comme l'adresse de retour : ignorée.
        assert_eq!(
            outcome("https://login.live.com/oauth20_desktop.srf?code=M.1", "s1"),
            Some(Err(()))
        );
        assert_eq!(
            outcome(
                "https://login.live.com/oauth20_desktop.srf?code=M.1&state=s2",
                "s1"
            ),
            Some(Err(()))
        );
        assert_eq!(
            outcome(
                "https://login.live.com/oauth20_desktop.srfx?code=M.1&state=s1",
                "s1"
            ),
            None
        );
        assert!(url.ends_with("&scope=service%3A%3Assl.live.com%3A%3AMBI_SSL"));
        assert_eq!(
            outcome(
                "https://login.live.com/oauth20_desktop.srf?code=M.C5_a%2Db&lc=1036&state=s1",
                "s1"
            ),
            Some(Ok("M.C5_a-b".to_string()))
        );
        assert_eq!(
            outcome(
                "https://login.live.com/oauth20_desktop.srf?error=access_denied",
                "s1"
            ),
            Some(Err(()))
        );
        assert_eq!(
            comptes::code_body("abc", "M.x/y"),
            "client_id=abc&code=M.x%2Fy&grant_type=authorization_code&redirect_uri=https%3A%2F%2Flogin.live.com%2Foauth20_desktop.srf"
        );

        assert_eq!(
            outcome("https://login.live.com/oauth20_desktop.srf?lc=1036", "s1"),
            None
        );
        assert_eq!(
            outcome("https://login.live.com/oauth20_authorize.srf?code=x", "s1"),
            None
        );
    }
}
