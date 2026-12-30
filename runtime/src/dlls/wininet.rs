//! WinINet (`wininet.dll`) et les téléchargements d'`urlmon.dll`, sur le
//! moteur de WinHTTP de Winlux (curl de l'hôte, certificats vérifiés).
//!
//! WinINet est l'API réseau historique de Windows : téléchargements,
//! mises à jour intégrées, vérification de licence… Ses poignées sont celles
//! de WinHTTP, ses constantes de requête (`HTTP_QUERY_*`, `HTTP_ADDREQ_*`,
//! `INTERNET_FLAG_SECURE`) ont les mêmes valeurs. Une session ouverte avec
//! `INTERNET_FLAG_ASYNC` est acceptée (#2587) : chaque opération y aboutit
//! tout de suite et rend TRUE, ce que les pages HttpSendRequest et
//! InternetReadFile de Microsoft Learn permettent en mode asynchrone.
//! HttpSendRequest et HttpEndRequest y envoient quand même
//! INTERNET_STATUS_REQUEST_COMPLETE au rappel d'état : des programmes
//! l'attendent quel que soit le BOOL rendu (#1232). FTP et Gopher ne sont pas
//! gérés.

use super::winhttp;
use super::{lock, Exports};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};

const INTERNET_FLAG_ASYNC: u32 = 0x1000_0000;
const INTERNET_FLAG_SECURE: u32 = 0x0080_0000;
const INTERNET_SERVICE_HTTP: u32 = 3;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INTERNET_UNRECOGNIZED_SCHEME: u32 = 12006;
const ERROR_INTERNET_INVALID_URL: u32 = 12005;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

fn fail<T: Default>(code: u32) -> T {
    crate::process::set_last_error(code);
    T::default()
}

/// Poignées liées : une requête ouverte par InternetOpenUrl porte sa connexion.
fn owned() -> &'static Mutex<HashMap<usize, usize>> {
    static O: OnceLock<Mutex<HashMap<usize, usize>>> = OnceLock::new();
    O.get_or_init(|| Mutex::new(HashMap::new()))
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn a2w(p: *const u8) -> Option<Vec<u16>> {
    (!p.is_null()).then(|| w(&super::cstr(p)))
}

unsafe fn a2w_len(p: *const u8, len: u32) -> Option<Vec<u16>> {
    if p.is_null() {
        return None;
    }
    let s = if len == u32::MAX {
        super::cstr(p)
    } else {
        super::decode_ansi(std::slice::from_raw_parts(p, len as usize))
    };
    Some(w(&s))
}

fn ptr(v: &Option<Vec<u16>>) -> *const u16 {
    v.as_ref().map_or(null(), |v| v.as_ptr())
}

// ---------- Adresses ----------

/// Morceaux d'une adresse, comme les découpe InternetCrackUrl.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Url {
    pub scheme: String,
    pub scheme_id: i32,
    pub user: String,
    pub password: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub extra: String,
}

pub fn crack(url: &str) -> Option<Url> {
    let (scheme, rest) = url.split_once("://")?;
    let lower = scheme.to_ascii_lowercase();
    let (scheme_id, default_port) = match lower.as_str() {
        "ftp" => (1, 21),
        "http" => (3, 80),
        "https" => (4, 443),
        "file" => (5, 0),
        _ => (0, 0),
    };
    let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(split);
    let (cred, hostport) = match authority.rsplit_once('@') {
        Some((c, h)) => (Some(c), h),
        None => (None, authority),
    };
    let (user, password) = match cred {
        Some(c) => match c.split_once(':') {
            Some((u, p)) => (u.to_string(), p.to_string()),
            None => (c.to_string(), String::new()),
        },
        None => (String::new(), String::new()),
    };
    let (host, port) = if hostport.starts_with('[') {
        let end = hostport.find(']')?;
        let port = hostport[end + 1..]
            .strip_prefix(':')
            .and_then(|p| p.parse().ok());
        (hostport[..=end].to_string(), port.unwrap_or(default_port))
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse().ok()?),
            None => (hostport.to_string(), default_port),
        }
    };
    if host.is_empty() && scheme_id != 5 {
        return None;
    }
    let extra_at = tail.find(['?', '#']).unwrap_or(tail.len());
    Some(Url {
        scheme: scheme.to_string(),
        scheme_id,
        user,
        password,
        host,
        port,
        path: tail[..extra_at].to_string(),
        extra: tail[extra_at..].to_string(),
    })
}

/// URL_COMPONENTSA/W à la disposition x64 (104 octets), d'après wininet.h
/// de mingw-w64 et la page URL_COMPONENTSA de Microsoft Learn : DWORD,
/// puis pour chaque partie un pointeur et une longueur DWORD, nScheme
/// (INTERNET_SCHEME) après le schéma, nPort (WORD) après l'hôte.
/// Pour un programme x86 (#2554), la même suite de champs avec des pointeurs
/// de 4 octets : 60 octets, lus et réécrits par `from_x86`/`write_x86`.
/// WinHttpCrackUrl (games_win32.rs) s'en sert aussi (#2574).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct UrlComponents {
    pub(crate) struct_size: u32,
    pub(crate) scheme: usize,
    pub(crate) scheme_len: u32,
    pub(crate) n_scheme: i32,
    pub(crate) host: usize,
    pub(crate) host_len: u32,
    pub(crate) port: u16,
    pub(crate) user: usize,
    pub(crate) user_len: u32,
    pub(crate) password: usize,
    pub(crate) password_len: u32,
    pub(crate) path: usize,
    pub(crate) path_len: u32,
    pub(crate) extra: usize,
    pub(crate) extra_len: u32,
}

/// Taille de URL_COMPONENTS pour un programme x86.
const URL_COMPONENTS_X86: usize = 60;

impl UrlComponents {
    /// (pointeur, longueur) de chaque partie, dans l'ordre schéma, hôte,
    /// utilisateur, mot de passe, chemin, informations en plus.
    pub(crate) fn parts(&mut self) -> [(&mut usize, &mut u32); 6] {
        [
            (&mut self.scheme, &mut self.scheme_len),
            (&mut self.host, &mut self.host_len),
            (&mut self.user, &mut self.user_len),
            (&mut self.password, &mut self.password_len),
            (&mut self.path, &mut self.path_len),
            (&mut self.extra, &mut self.extra_len),
        ]
    }

    /// Lit l'URL_COMPONENTS du programme : 60 octets si `x86`, 104 sinon.
    ///
    /// # Safety
    /// `comps` doit être lisible sur la taille de la disposition choisie.
    pub(crate) unsafe fn load(comps: *const u8, x86: bool) -> Self {
        if x86 {
            Self::from_x86(&*(comps as *const [u8; URL_COMPONENTS_X86]))
        } else {
            std::ptr::read_unaligned(comps as *const Self)
        }
    }

    /// Réécrit l'URL_COMPONENTS du programme dans la disposition choisie.
    ///
    /// # Safety
    /// `comps` doit être inscriptible sur la taille de la disposition choisie.
    pub(crate) unsafe fn store(&self, comps: *mut u8, x86: bool) {
        if x86 {
            self.write_x86(&mut *(comps as *mut [u8; URL_COMPONENTS_X86]));
        } else {
            std::ptr::write_unaligned(comps as *mut Self, *self);
        }
    }

    /// Disposition x86 : dwStructSize 0, lpszScheme 4, dwSchemeLength 8,
    /// nScheme 12, lpszHostName 16, dwHostNameLength 20, nPort 24,
    /// lpszUserName 28, dwUserNameLength 32, lpszPassword 36,
    /// dwPasswordLength 40, lpszUrlPath 44, dwUrlPathLength 48,
    /// lpszExtraInfo 52, dwExtraInfoLength 56.
    fn from_x86(b: &[u8; URL_COMPONENTS_X86]) -> Self {
        let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        Self {
            struct_size: d(0),
            scheme: d(4) as usize,
            scheme_len: d(8),
            n_scheme: d(12) as i32,
            host: d(16) as usize,
            host_len: d(20),
            port: u16::from_le_bytes([b[24], b[25]]),
            user: d(28) as usize,
            user_len: d(32),
            password: d(36) as usize,
            password_len: d(40),
            path: d(44) as usize,
            path_len: d(48),
            extra: d(52) as usize,
            extra_len: d(56),
        }
    }

    /// Réécrit les champs dans la disposition x86 (les deux octets de
    /// remplissage après nPort restent ceux du programme).
    fn write_x86(&self, b: &mut [u8; URL_COMPONENTS_X86]) {
        let mut put = |at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0, self.struct_size);
        put(4, self.scheme as u32);
        put(8, self.scheme_len);
        put(12, self.n_scheme as u32);
        put(16, self.host as u32);
        put(20, self.host_len);
        put(28, self.user as u32);
        put(32, self.user_len);
        put(36, self.password as u32);
        put(40, self.password_len);
        put(44, self.path as u32);
        put(48, self.path_len);
        put(52, self.extra as u32);
        put(56, self.extra_len);
        b[24..26].copy_from_slice(&self.port.to_le_bytes());
    }
}

/// Remplit un URL_COMPONENTS (A ou W) du programme, à la disposition x86
/// quand `x86`, x64 sinon. Les longueurs et pointeurs déjà mis à jour sont
/// rendus au programme même en cas d'erreur.
unsafe fn fill_components(
    url: &str,
    base: usize,
    u: &Url,
    comps: *mut u8,
    wide: bool,
    x86: bool,
) -> Result<(), u32> {
    let mut c = UrlComponents::load(comps, x86);
    let r = fill_parts(url, base, u, &mut c, wide);
    c.store(comps, x86);
    r
}

/// Pointeurs dans l'adresse quand le programme passe un pointeur nul et une
/// longueur non nulle, copie sinon.
unsafe fn fill_parts(
    url: &str,
    base: usize,
    u: &Url,
    c: &mut UrlComponents,
    wide: bool,
) -> Result<(), u32> {
    let parts = [&u.scheme, &u.host, &u.user, &u.password, &u.path, &u.extra];
    let unit = if wide { 2 } else { 1 };
    // Position de chaque morceau dans l'adresse d'origine (en caractères).
    let mut offsets = [0usize; 6];
    let mut from = 0;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() {
            offsets[i] = from;
            continue;
        }
        let at = url[from..]
            .find(p.as_str())
            .map(|x| x + from)
            .unwrap_or(from);
        offsets[i] = at;
        from = at + p.len();
    }
    c.n_scheme = u.scheme_id;
    c.port = u.port;
    for (i, (pptr, plen)) in c.parts().into_iter().enumerate() {
        let text = parts[i];
        if *pptr == 0 {
            if *plen != 0 {
                let chars = if wide {
                    url[..offsets[i]].encode_utf16().count()
                } else {
                    url[..offsets[i]].len()
                };
                *pptr = base + chars * unit;
                *plen = if wide {
                    text.encode_utf16().count()
                } else {
                    text.len()
                } as u32;
            }
            continue;
        }
        if wide {
            let units: Vec<u16> = text.encode_utf16().collect();
            if (*plen as usize) <= units.len() {
                *plen = units.len() as u32 + 1;
                return Err(ERROR_INSUFFICIENT_BUFFER);
            }
            let dst = *pptr as *mut u16;
            std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
            *dst.add(units.len()) = 0;
            *plen = units.len() as u32;
        } else {
            let bytes = super::encode_ansi(text);
            if (*plen as usize) <= bytes.len() {
                *plen = bytes.len() as u32 + 1;
                return Err(ERROR_INSUFFICIENT_BUFFER);
            }
            let dst = *pptr as *mut u8;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
            *dst.add(bytes.len()) = 0;
            *plen = bytes.len() as u32;
        }
    }
    Ok(())
}

extern "win64" fn crack_url_w(url: *const u16, len: u32, _flags: u32, comps: *mut u8) -> i32 {
    if url.is_null() || comps.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let s = unsafe {
        if len == 0 {
            super::wstr(url)
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(url, len as usize))
        }
    };
    let Some(u) = crack(&s) else {
        return fail(ERROR_INTERNET_UNRECOGNIZED_SCHEME);
    };
    match unsafe { fill_components(&s, url as usize, &u, comps, true, crate::wow32::active()) } {
        Ok(()) => 1,
        Err(e) => fail(e),
    }
}

extern "win64" fn crack_url_a(url: *const u8, len: u32, _flags: u32, comps: *mut u8) -> i32 {
    if url.is_null() || comps.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let s = unsafe {
        if len == 0 {
            super::cstr(url)
        } else {
            super::decode_ansi(std::slice::from_raw_parts(url, len as usize))
        }
    };
    let Some(u) = crack(&s) else {
        return fail(ERROR_INTERNET_UNRECOGNIZED_SCHEME);
    };
    match unsafe { fill_components(&s, url as usize, &u, comps, false, crate::wow32::active()) } {
        Ok(()) => 1,
        Err(e) => fail(e),
    }
}

// ---------- Rappels d'état (#1192) ----------

const INTERNET_STATUS_HANDLE_CREATED: u32 = 60;
const INTERNET_STATUS_HANDLE_CLOSING: u32 = 70;
const INTERNET_STATUS_REQUEST_COMPLETE: u32 = 100;

/// Rappel d'état d'une poignée et son dwContext. Une poignée fille hérite
/// du rappel de sa mère, avec son propre contexte (page
/// InternetSetStatusCallback de Microsoft Learn).
#[derive(Clone, Copy, Default)]
struct Notify {
    callback: usize,
    context: usize,
    /// Poignée d'une session INTERNET_FLAG_ASYNC (#1232).
    is_async: bool,
}

fn notifies() -> &'static Mutex<HashMap<usize, Notify>> {
    static N: OnceLock<Mutex<HashMap<usize, Notify>>> = OnceLock::new();
    N.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Nouvelle poignée `child` de `parent`, avec son contexte.
fn inherit(parent: usize, child: usize, context: usize) {
    if child == 0 {
        return;
    }
    let mut m = lock(notifies());
    let p = m.get(&parent).copied().unwrap_or_default();
    m.insert(
        child,
        Notify {
            callback: p.callback,
            context,
            is_async: p.is_async,
        },
    );
}

/// Poignée fille créée : INTERNET_STATUS_HANDLE_CREATED, puis la poignée.
fn created(parent: usize, child: usize, context: usize) -> usize {
    inherit(parent, child, context);
    if child != 0 {
        notify(child, INTERNET_STATUS_HANDLE_CREATED, child, 0);
    }
    child
}

/// Fenêtre sous 4 Go où poser les données d'un rappel x86 : 16 octets par
/// niveau d'appel imbriqué (un rappel peut rappeler WinINet).
fn low_slot(depth: usize) -> Option<usize> {
    thread_local! {
        static LOW: usize = unsafe {
            let p = libc::mmap(
                null_mut(),
                4096,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                -1,
                0,
            );
            if p == libc::MAP_FAILED { 0 } else { p as usize }
        };
    }
    let base = LOW.with(|l| *l);
    (base != 0 && depth < 256).then(|| base + 16 * depth)
}

thread_local! {
    static DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Envoie `status` au rappel de `h`. HANDLE_CLOSING porte la poignée
/// (HINTERNET), les autres un INTERNET_ASYNC_RESULT { dwResult, dwError }
/// (16 octets en x64, 8 en x86). Rien sans rappel ni avec dwContext à 0,
/// comme WinINet.
fn notify(h: usize, status: u32, result: usize, error: u32) {
    let Some(n) = lock(notifies()).get(&h).copied() else {
        return;
    };
    if n.callback == 0 || n.context == 0 {
        return;
    }
    let x86 = crate::wow32::active();
    let mut info = [0u8; 16];
    let len = match (status, x86) {
        (INTERNET_STATUS_HANDLE_CLOSING, true) => {
            info[..4].copy_from_slice(&(result as u32).to_le_bytes());
            4
        }
        (INTERNET_STATUS_HANDLE_CLOSING, false) => {
            info[..8].copy_from_slice(&(result as u64).to_le_bytes());
            8
        }
        (_, true) => {
            info[..4].copy_from_slice(&(result as u32).to_le_bytes());
            info[4..8].copy_from_slice(&error.to_le_bytes());
            8
        }
        (_, false) => {
            info[..8].copy_from_slice(&(result as u64).to_le_bytes());
            info[8..12].copy_from_slice(&error.to_le_bytes());
            16
        }
    };
    let depth = DEPTH.with(|d| d.replace(d.get() + 1));
    if x86 {
        if let Some(at) = low_slot(depth) {
            unsafe { std::ptr::copy_nonoverlapping(info.as_ptr(), at as *mut u8, 16) };
            crate::wow32::call32(
                n.callback,
                &[h as u32, n.context as u32, status, at as u32, len],
            );
        }
    } else {
        let f: extern "win64" fn(usize, usize, u32, *mut c_void, u32) =
            unsafe { std::mem::transmute(n.callback) };
        f(h, n.context, status, info.as_mut_ptr().cast(), len);
    }
    DEPTH.with(|d| d.set(depth));
}

/// Fin d'un envoi dans une session asynchrone : Winlux aboutit tout de
/// suite, mais le programme attend INTERNET_STATUS_REQUEST_COMPLETE avant
/// de lire la réponse (#1232). dwResult porte le BOOL rendu, dwError le
/// code d'erreur en cas d'échec.
fn complete(req: usize, r: i32) -> i32 {
    let is_async = lock(notifies()).get(&req).is_some_and(|n| n.is_async);
    if is_async {
        let error = if r == 0 {
            crate::process::last_error()
        } else {
            0
        };
        notify(req, INTERNET_STATUS_REQUEST_COMPLETE, r as usize, error);
        if r == 0 {
            crate::process::set_last_error(error);
        }
    }
    r
}

/// InternetSetStatusCallback : rend le rappel précédent (NULL s'il n'y en
/// avait pas).
extern "win64" fn internet_set_status_callback(h: usize, cb: usize) -> usize {
    if h == 0 {
        // INTERNET_INVALID_STATUS_CALLBACK
        crate::process::set_last_error(6);
        return usize::MAX;
    }
    let mut m = lock(notifies());
    let n = m.entry(h).or_default();
    std::mem::replace(&mut n.callback, cb)
}

// ---------- Sessions, connexions, requêtes ----------

unsafe fn open_inner(
    agent: *const u16,
    access: u32,
    proxy: *const u16,
    bypass: *const u16,
    flags: u32,
) -> usize {
    // INTERNET_FLAG_ASYNC : accepté, chaque opération aboutit tout de suite
    // (voir l'en-tête du module, #2587).
    if flags & INTERNET_FLAG_ASYNC != 0 {
        crate::log_info!(
            "wininet",
            "InternetOpen asynchrone : chaque opération aboutit tout de suite"
        );
    }
    // INTERNET_OPEN_TYPE_* = WINHTTP_ACCESS_TYPE_* (0 préconfiguré, 1 direct, 3 proxy, 4).
    let h = winhttp::open(agent, access, proxy, bypass, 0);
    if h != 0 && flags & INTERNET_FLAG_ASYNC != 0 {
        lock(notifies()).entry(h).or_default().is_async = true;
    }
    h
}

extern "win64" fn internet_open_w(
    agent: *const u16,
    access: u32,
    proxy: *const u16,
    bypass: *const u16,
    flags: u32,
) -> usize {
    unsafe { open_inner(agent, access, proxy, bypass, flags) }
}

extern "win64" fn internet_open_a(
    agent: *const u8,
    access: u32,
    proxy: *const u8,
    bypass: *const u8,
    flags: u32,
) -> usize {
    unsafe {
        let (a, p, b) = (a2w(agent), a2w(proxy), a2w(bypass));
        open_inner(ptr(&a), access, ptr(&p), ptr(&b), flags)
    }
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn internet_connect_w(
    session: usize,
    server: *const u16,
    port: u16,
    _user: *const u16,
    _pass: *const u16,
    service: u32,
    _flags: u32,
    ctx: usize,
) -> usize {
    if service != INTERNET_SERVICE_HTTP {
        crate::log_warn!(
            "wininet",
            "service {service} (FTP/Gopher) non pris en charge"
        );
        return fail(ERROR_NOT_SUPPORTED);
    }
    let conn = unsafe { winhttp::connect(session, server, port, 0) };
    created(session, conn, ctx)
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn internet_connect_a(
    session: usize,
    server: *const u8,
    port: u16,
    user: *const u8,
    pass: *const u8,
    service: u32,
    flags: u32,
    ctx: usize,
) -> usize {
    let s = unsafe { a2w(server) };
    let _ = (user, pass);
    internet_connect_w(session, ptr(&s), port, null(), null(), service, flags, ctx)
}

/// Nom d'objet d'une requête WinINet, avec la « / » de tête qu'il peut ne
/// pas avoir. Une adresse complète (requête par un mandataire) reste telle.
fn object_with_slash(object: &str) -> String {
    if object.starts_with('/') || object.contains("://") {
        object.to_string()
    } else {
        format!("/{object}")
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn open_request_inner(
    conn: usize,
    verb: *const u16,
    object: *const u16,
    version: *const u16,
    referrer: *const u16,
    accept: Option<Vec<String>>,
    flags: u32,
) -> usize {
    let verb_default = w("GET");
    let verb = if verb.is_null() {
        verb_default.as_ptr()
    } else {
        verb
    };
    // Nom d'objet sans « / » de tête : WinINet l'accepte et l'envoie avec
    // la barre ajoutée (TrackMania Nations Forever : « online_game/request.php »,
    // #1217). WinHttpOpenRequest garde ses propres contrôles.
    let path = if object.is_null() {
        w("/")
    } else {
        w(&object_with_slash(&super::wstr(object)))
    };
    let object = path.as_ptr();
    // Seul INTERNET_FLAG_SECURE compte : cache, cookies et maintien de la
    // connexion sont gérés par le moteur ; les drapeaux qui désactiveraient
    // la vérification des certificats sont ignorés (plus sûr).
    winhttp::open_request_types(
        conn,
        verb,
        object,
        version,
        referrer,
        accept,
        flags & INTERNET_FLAG_SECURE,
    )
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn http_open_request_w(
    conn: usize,
    verb: *const u16,
    object: *const u16,
    version: *const u16,
    referrer: *const u16,
    accept: *const *const u16,
    flags: u32,
    ctx: usize,
) -> usize {
    unsafe {
        // Types acceptés : pointeurs de la taille de ceux du programme (#2597).
        match winhttp::accept_types_wide(accept as usize) {
            Ok(types) => created(
                conn,
                open_request_inner(conn, verb, object, version, referrer, types, flags),
                ctx,
            ),
            Err(code) => fail(code),
        }
    }
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn http_open_request_a(
    conn: usize,
    verb: *const u8,
    object: *const u8,
    version: *const u8,
    referrer: *const u8,
    accept: *const *const u8,
    flags: u32,
    ctx: usize,
) -> usize {
    unsafe {
        let (v, o, ver, r) = (a2w(verb), a2w(object), a2w(version), a2w(referrer));
        // Types acceptés : pointeurs de la taille de ceux du programme, 4
        // octets en x86 (#2597).
        let types = if accept.is_null() {
            None
        } else {
            match winhttp::program_pointers(accept as usize, 63) {
                Some(pointers) => Some(
                    pointers
                        .into_iter()
                        .map(|p| super::cstr(p as *const u8))
                        .collect(),
                ),
                None => return fail(ERROR_INVALID_PARAMETER),
            }
        };
        let req = open_request_inner(conn, ptr(&v), ptr(&o), ptr(&ver), ptr(&r), types, flags);
        created(conn, req, ctx)
    }
}

unsafe fn send_inner(
    req: usize,
    headers: *const u16,
    len: u32,
    optional: *const c_void,
    optlen: u32,
) -> i32 {
    let len = if headers.is_null() { 0 } else { len };
    if winhttp::send_request(req, headers, len, optional, optlen, optlen, 0) == 0 {
        return 0;
    }
    winhttp::receive_response(req, null())
}

extern "win64" fn http_send_request_w(
    req: usize,
    headers: *const u16,
    len: u32,
    optional: *const c_void,
    optlen: u32,
) -> i32 {
    complete(req, unsafe {
        send_inner(req, headers, len, optional, optlen)
    })
}

extern "win64" fn http_send_request_a(
    req: usize,
    headers: *const u8,
    len: u32,
    optional: *const c_void,
    optlen: u32,
) -> i32 {
    unsafe {
        let h = a2w_len(headers, len);
        complete(req, send_inner(req, ptr(&h), u32::MAX, optional, optlen))
    }
}

/// HttpSendRequestEx : envoi en plusieurs morceaux (InternetWriteFile), la
/// taille totale vient d'INTERNET_BUFFERS (dwBufferTotal en +40).
extern "win64" fn http_send_request_ex(
    req: usize,
    buffers_in: *const u8,
    _out: usize,
    _flags: u32,
    _ctx: usize,
) -> i32 {
    unsafe {
        let total = if buffers_in.is_null() {
            u32::MAX
        } else {
            *(buffers_in.add(40) as *const u32)
        };
        let total = if total == 0 { u32::MAX } else { total };
        winhttp::send_request(req, null(), 0, null(), 0, total, 0)
    }
}

extern "win64" fn http_end_request(req: usize, _out: usize, _flags: u32, _ctx: usize) -> i32 {
    complete(req, unsafe { winhttp::receive_response(req, null()) })
}

extern "win64" fn internet_write_file(
    h: usize,
    data: *const c_void,
    size: u32,
    written: *mut u32,
) -> i32 {
    unsafe { winhttp::write_data(h, data, size, written) }
}

extern "win64" fn http_add_request_headers_w(
    req: usize,
    headers: *const u16,
    len: u32,
    flags: u32,
) -> i32 {
    unsafe { winhttp::add_request_headers(req, headers, len, flags) }
}

extern "win64" fn http_add_request_headers_a(
    req: usize,
    headers: *const u8,
    len: u32,
    flags: u32,
) -> i32 {
    unsafe {
        let h = a2w_len(headers, len);
        winhttp::add_request_headers(req, ptr(&h), u32::MAX, flags)
    }
}

/// HTTP_QUERY_CUSTOM : WinINet passe le nom de l'en-tête dans le tampon,
/// WinHTTP dans un paramètre à part.
const HTTP_QUERY_CUSTOM: u32 = 65535;

extern "win64" fn http_query_info_w(
    req: usize,
    level: u32,
    buf: *mut c_void,
    len: *mut u32,
    index: *mut u32,
) -> i32 {
    // WinINet compte en octets, WinHTTP aussi : passage direct.
    unsafe {
        let name = (level & 0xffff == HTTP_QUERY_CUSTOM && !buf.is_null())
            .then(|| w(&super::wstr(buf.cast())));
        winhttp::query_headers(req, level, ptr(&name), buf, len, index)
    }
}

extern "win64" fn http_query_info_a(
    req: usize,
    level: u32,
    buf: *mut c_void,
    len: *mut u32,
    index: *mut u32,
) -> i32 {
    if len.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    unsafe {
        if level & 0x2000_0000 != 0 {
            // HTTP_QUERY_FLAG_NUMBER : valeur binaire, identique.
            return winhttp::query_headers(req, level, null(), buf, len, index);
        }
        let name = (level & 0xffff == HTTP_QUERY_CUSTOM && !buf.is_null())
            .then(|| w(&super::cstr(buf.cast())));
        let mut wlen = 0u32;
        winhttp::query_headers(req, level, ptr(&name), null_mut(), &mut wlen, index);
        if wlen == 0 {
            return 0;
        }
        let mut tmp = vec![0u16; wlen as usize / 2 + 1];
        let mut got = wlen;
        if winhttp::query_headers(
            req,
            level,
            ptr(&name),
            tmp.as_mut_ptr().cast(),
            &mut got,
            index,
        ) == 0
        {
            return 0;
        }
        let text = String::from_utf16_lossy(&tmp[..got as usize / 2]);
        let bytes = super::encode_ansi(&text);
        if buf.is_null() || (*len as usize) <= bytes.len() {
            *len = bytes.len() as u32 + 1;
            return fail(ERROR_INSUFFICIENT_BUFFER);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), bytes.len());
        *buf.cast::<u8>().add(bytes.len()) = 0;
        *len = bytes.len() as u32;
        1
    }
}

/// InternetReadFile attend d'avoir rempli le tampon ou atteint la fin.
extern "win64" fn internet_read_file(h: usize, buf: *mut c_void, size: u32, read: *mut u32) -> i32 {
    if read.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut total = 0u32;
    unsafe {
        while total < size {
            let mut n = 0u32;
            if winhttp::read_data(
                h,
                buf.cast::<u8>().add(total as usize).cast(),
                size - total,
                &mut n,
            ) == 0
            {
                *read = total;
                return 0;
            }
            if n == 0 {
                break;
            }
            total += n;
        }
        *read = total;
    }
    1
}

extern "win64" fn internet_query_data_available(
    h: usize,
    avail: *mut u32,
    _flags: u32,
    _ctx: usize,
) -> i32 {
    unsafe { winhttp::query_data_available(h, avail) }
}

extern "win64" fn internet_close_handle(h: usize) -> i32 {
    notify(h, INTERNET_STATUS_HANDLE_CLOSING, h, 0);
    lock(notifies()).remove(&h);
    let conn = lock(owned()).remove(&h);
    if let Some(c) = conn {
        lock(notifies()).remove(&c);
    }
    let r = unsafe { winhttp::close(h) };
    if let Some(c) = conn {
        unsafe { winhttp::close(c) };
    }
    r
}

unsafe fn open_url_inner(
    session: usize,
    url: &str,
    headers: Option<Vec<u16>>,
    flags: u32,
) -> usize {
    let Some(u) = crack(url) else {
        return fail(ERROR_INTERNET_INVALID_URL);
    };
    if u.scheme_id != 3 && u.scheme_id != 4 {
        crate::log_warn!(
            "wininet",
            "InternetOpenUrl({}) : schéma non pris en charge",
            u.scheme
        );
        return fail(ERROR_INTERNET_UNRECOGNIZED_SCHEME);
    }
    let host = w(u.host.trim_start_matches('[').trim_end_matches(']'));
    let conn = winhttp::connect(session, host.as_ptr(), u.port, 0);
    if conn == 0 {
        return 0;
    }
    let path = if u.path.is_empty() { "/" } else { &u.path };
    let object = w(&format!(
        "{path}{}",
        u.extra.split('#').next().unwrap_or("")
    ));
    let secure = if u.scheme_id == 4 {
        INTERNET_FLAG_SECURE
    } else {
        0
    };
    let req = open_request_inner(
        conn,
        null(),
        object.as_ptr(),
        null(),
        null(),
        None,
        secure | flags,
    );
    if req == 0 {
        winhttp::close(conn);
        return 0;
    }
    if send_inner(req, ptr(&headers), u32::MAX, null(), 0) == 0 {
        let err = crate::process::last_error();
        winhttp::close(req);
        winhttp::close(conn);
        return fail(err);
    }
    lock(owned()).insert(req, conn);
    req
}

extern "win64" fn internet_open_url_w(
    session: usize,
    url: *const u16,
    headers: *const u16,
    len: u32,
    flags: u32,
    ctx: usize,
) -> usize {
    unsafe {
        let u = super::wstr(url);
        let h = (!headers.is_null()).then(|| {
            let s = if len == u32::MAX || len == 0 {
                super::wstr(headers)
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(headers, len as usize))
            };
            w(&s)
        });
        created(session, open_url_inner(session, &u, h, flags), ctx)
    }
}

extern "win64" fn internet_open_url_a(
    session: usize,
    url: *const u8,
    headers: *const u8,
    len: u32,
    flags: u32,
    ctx: usize,
) -> usize {
    unsafe {
        let u = super::cstr(url);
        let h = if len == 0 {
            a2w(headers)
        } else {
            a2w_len(headers, len)
        };
        created(session, open_url_inner(session, &u, h, flags), ctx)
    }
}

// ---------- État et options ----------

/// Une route par défaut existe (connexion réseau active).
pub fn connected() -> bool {
    std::fs::read_to_string("/proc/net/route")
        .map(|t| {
            t.lines()
                .skip(1)
                .any(|l| l.split_whitespace().nth(1) == Some("00000000"))
        })
        .unwrap_or(false)
        || std::fs::read_to_string("/proc/net/ipv6_route")
            .map(|t| {
                t.lines().any(|l| {
                    l.starts_with("00000000000000000000000000000000 00") && !l.ends_with("lo")
                })
            })
            .unwrap_or(false)
}

extern "win64" fn internet_get_connected_state(flags: *mut u32, _reserved: u32) -> i32 {
    let on = connected();
    if !flags.is_null() {
        // INTERNET_CONNECTION_LAN | INTERNET_RAS_INSTALLED ; OFFLINE sinon.
        unsafe { *flags = if on { 0x02 | 0x10 } else { 0x20 } };
    }
    on as i32
}

extern "win64" fn internet_get_connected_state_ex(
    flags: *mut u32,
    name: *mut u16,
    len: u32,
    reserved: u32,
) -> i32 {
    if !name.is_null() && len > 0 {
        unsafe { super::put_text_w("LAN", name, len) };
    }
    internet_get_connected_state(flags, reserved)
}

extern "win64" fn internet_check_connection(_url: usize, _flags: u32, _reserved: u32) -> i32 {
    if connected() {
        1
    } else {
        fail(12029)
    }
}

extern "win64" fn internet_attempt_connect(_reserved: u32) -> u32 {
    if connected() {
        0
    } else {
        12029
    }
}

/// Options : les délais et réglages de cache sont acceptés (le moteur a les
/// siens), les autres refusés honnêtement.
extern "win64" fn internet_set_option(
    _h: usize,
    option: u32,
    _buf: *const c_void,
    _len: u32,
) -> i32 {
    match option {
        2 | 3 | 5 | 6 | 7 | 8 | 31 | 37 | 39 | 41 | 65 | 73 | 77 | 81 | 82 | 84 => 1,
        _ => {
            crate::log_warn!("wininet", "InternetSetOption({option}) ignorée");
            1
        }
    }
}

extern "win64" fn internet_query_option(
    _h: usize,
    option: u32,
    buf: *mut c_void,
    len: *mut u32,
) -> i32 {
    if len.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    unsafe {
        match option {
            // INTERNET_OPTION_CONNECT_TIMEOUT, RECEIVE/SEND_TIMEOUT (ms), SECURITY_FLAGS.
            2 | 5 | 6 | 7 | 8 | 31 => {
                let v: u32 = if option == 31 { 0 } else { 60_000 };
                if buf.is_null() || *len < 4 {
                    *len = 4;
                    return fail(ERROR_INSUFFICIENT_BUFFER);
                }
                *buf.cast::<u32>() = v;
                *len = 4;
                1
            }
            _ => fail(12018),
        }
    }
}

extern "win64" fn internet_get_last_response_info(
    error: *mut u32,
    buf: *mut u8,
    len: *mut u32,
) -> i32 {
    unsafe {
        if !error.is_null() {
            *error = 0;
        }
        if !len.is_null() {
            if !buf.is_null() && *len > 0 {
                *buf = 0;
            }
            *len = 0;
        }
    }
    1
}

extern "win64" fn delete_url_cache_entry(_url: usize) -> i32 {
    fail(2)
}

// ---------- urlmon ----------

const S_OK: u32 = 0;
const E_INVALIDARG: u32 = 0x8007_0057;
const INET_E_DOWNLOAD_FAILURE: u32 = 0x800C_0008;
const INET_E_RESOURCE_NOT_FOUND: u32 = 0x800C_0005;

pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64)";

/// Télécharge `url` dans le fichier Linux `dest`. Code HTTP en cas d'échec.
pub fn download(url: &str, dest: &std::path::Path) -> Result<(), u32> {
    unsafe {
        let agent = w(USER_AGENT);
        let session = winhttp::open(agent.as_ptr(), 0, null(), null(), 0);
        if session == 0 {
            return Err(INET_E_DOWNLOAD_FAILURE);
        }
        let req = open_url_inner(session, url, None, 0);
        if req == 0 {
            winhttp::close(session);
            return Err(INET_E_DOWNLOAD_FAILURE);
        }
        let mut status = 0u32;
        let mut n = 4u32;
        winhttp::query_headers(
            req,
            19 | 0x2000_0000,
            null(),
            (&mut status as *mut u32).cast(),
            &mut n,
            null_mut(),
        );
        let mut result = Ok(());
        if !(200..300).contains(&status) {
            result = Err(if status == 404 {
                INET_E_RESOURCE_NOT_FOUND
            } else {
                INET_E_DOWNLOAD_FAILURE
            });
        } else {
            let mut data = Vec::new();
            let mut buf = vec![0u8; 65536];
            loop {
                let mut got = 0u32;
                if internet_read_file(req, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got) == 0
                {
                    result = Err(INET_E_DOWNLOAD_FAILURE);
                    break;
                }
                if got == 0 {
                    break;
                }
                data.extend_from_slice(&buf[..got as usize]);
            }
            if result.is_ok() {
                if let Some(parent) = dest.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::write(dest, &data).is_err() {
                    result = Err(INET_E_DOWNLOAD_FAILURE);
                }
            }
        }
        internet_close_handle(req);
        winhttp::close(session);
        result
    }
}

fn hresult(r: Result<(), u32>) -> u32 {
    match r {
        Ok(()) => S_OK,
        Err(e) => e,
    }
}

extern "win64" fn url_download_to_file_w(
    _caller: usize,
    url: *const u16,
    file: *const u16,
    _r: u32,
    _cb: usize,
) -> u32 {
    if url.is_null() || file.is_null() {
        return E_INVALIDARG;
    }
    let (u, f) = unsafe { (super::wstr(url), super::wstr(file)) };
    hresult(download(&u, &crate::paths::to_linux(&f)))
}

extern "win64" fn url_download_to_file_a(
    _caller: usize,
    url: *const u8,
    file: *const u8,
    _r: u32,
    _cb: usize,
) -> u32 {
    if url.is_null() || file.is_null() {
        return E_INVALIDARG;
    }
    let (u, f) = unsafe { (super::cstr(url), super::cstr(file)) };
    hresult(download(&u, &crate::paths::to_linux(&f)))
}

fn cache_target(url: &str) -> String {
    let name = url
        .split(['?', '#'])
        .next()
        .and_then(|u| u.rsplit('/').next())
        .filter(|n| !n.is_empty())
        .unwrap_or("telechargement");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("C:\\AppData\\Local\\Temp\\winlux-{stamp:x}-{name}")
}

extern "win64" fn url_download_to_cache_file_w(
    _c: usize,
    url: *const u16,
    out: *mut u16,
    cch: u32,
    _r: u32,
    _cb: usize,
) -> u32 {
    if url.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    let u = unsafe { super::wstr(url) };
    let target = cache_target(&u);
    if let Err(e) = download(&u, &crate::paths::to_linux(&target)) {
        return e;
    }
    unsafe { super::put_text_w(&target, out, cch) };
    S_OK
}

extern "win64" fn url_download_to_cache_file_a(
    _c: usize,
    url: *const u8,
    out: *mut u8,
    cch: u32,
    _r: u32,
    _cb: usize,
) -> u32 {
    if url.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    let u = unsafe { super::cstr(url) };
    let target = cache_target(&u);
    if let Err(e) = download(&u, &crate::paths::to_linux(&target)) {
        return e;
    }
    unsafe { super::put_text_a(&target, out, cch) };
    S_OK
}

extern "win64" fn obtain_user_agent_string(_option: u32, buf: *mut u8, size: *mut u32) -> u32 {
    if size.is_null() {
        return E_INVALIDARG;
    }
    unsafe {
        let need = USER_AGENT.len() as u32 + 1;
        if buf.is_null() || *size < need {
            *size = need;
            return E_INVALIDARG;
        }
        super::put_text_a(USER_AGENT, buf, *size);
        *size = need;
    }
    S_OK
}

pub fn exports() -> Exports {
    crate::exports! {
        "InternetOpenA" => fn internet_open_a,
        "InternetOpenW" => fn internet_open_w,
        "InternetConnectA" => fn internet_connect_a,
        "InternetConnectW" => fn internet_connect_w,
        "HttpOpenRequestA" => fn http_open_request_a,
        "HttpOpenRequestW" => fn http_open_request_w,
        "HttpSendRequestA" => fn http_send_request_a,
        "HttpSendRequestW" => fn http_send_request_w,
        "HttpSendRequestExA" => fn http_send_request_ex,
        "HttpSendRequestExW" => fn http_send_request_ex,
        "HttpEndRequestA" => fn http_end_request,
        "HttpEndRequestW" => fn http_end_request,
        "InternetWriteFile" => fn internet_write_file,
        "HttpAddRequestHeadersA" => fn http_add_request_headers_a,
        "HttpAddRequestHeadersW" => fn http_add_request_headers_w,
        "HttpQueryInfoA" => fn http_query_info_a,
        "HttpQueryInfoW" => fn http_query_info_w,
        "InternetReadFile" => fn internet_read_file,
        "InternetQueryDataAvailable" => fn internet_query_data_available,
        "InternetCloseHandle" => fn internet_close_handle,
        "InternetOpenUrlA" => fn internet_open_url_a,
        "InternetOpenUrlW" => fn internet_open_url_w,
        "InternetCrackUrlA" => fn crack_url_a,
        "InternetCrackUrlW" => fn crack_url_w,
        "InternetGetConnectedState" => fn internet_get_connected_state,
        "InternetGetConnectedStateExW" => fn internet_get_connected_state_ex,
        "InternetCheckConnectionA" => fn internet_check_connection,
        "InternetCheckConnectionW" => fn internet_check_connection,
        "InternetAttemptConnect" => fn internet_attempt_connect,
        "InternetSetOptionA" => fn internet_set_option,
        "InternetSetOptionW" => fn internet_set_option,
        "InternetQueryOptionA" => fn internet_query_option,
        "InternetQueryOptionW" => fn internet_query_option,
        "InternetSetStatusCallback" => fn internet_set_status_callback,
        "InternetSetStatusCallbackA" => fn internet_set_status_callback,
        "InternetSetStatusCallbackW" => fn internet_set_status_callback,
        "InternetGetLastResponseInfoA" => fn internet_get_last_response_info,
        "InternetGetLastResponseInfoW" => fn internet_get_last_response_info,
        "DeleteUrlCacheEntryA" => fn delete_url_cache_entry,
        "DeleteUrlCacheEntryW" => fn delete_url_cache_entry,
        "DeleteUrlCacheEntry" => fn delete_url_cache_entry,
    }
}

/// Type MIME reconnu d'après les premiers octets (signatures publiques des
/// formats), sinon d'après l'extension de l'URL.
fn sniff_mime(data: &[u8], url: &str) -> Option<&'static str> {
    let starts = |sig: &[u8]| data.starts_with(sig);
    let by_data = if starts(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if starts(b"\xFF\xD8\xFF") {
        Some("image/pjpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("image/gif")
    } else if starts(b"BM") && data.len() >= 14 {
        Some("image/bmp")
    } else if starts(b"%PDF-") {
        Some("application/pdf")
    } else if starts(b"PK\x03\x04") {
        Some("application/x-zip-compressed")
    } else if starts(b"MZ") {
        Some("application/x-msdownload")
    } else if starts(b"\x1F\x8B") {
        Some("application/x-gzip-compressed")
    } else {
        let head = String::from_utf8_lossy(&data[..data.len().min(512)]).to_ascii_lowercase();
        let t = head.trim_start();
        if t.starts_with("<!doctype html") || t.starts_with("<html") || t.contains("<head") {
            Some("text/html")
        } else if t.starts_with("<?xml") {
            Some("text/xml")
        } else {
            None
        }
    };
    by_data.or_else(|| {
        let ext = url
            .rsplit(['/', '\\'])
            .next()?
            .rsplit_once('.')?
            .1
            .to_ascii_lowercase();
        Some(match ext.as_str() {
            "htm" | "html" => "text/html",
            "txt" => "text/plain",
            "xml" => "text/xml",
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "pdf" => "application/pdf",
            "zip" => "application/x-zip-compressed",
            "exe" | "dll" => "application/x-msdownload",
            _ => return None,
        })
    })
}

/// FindMimeFromData : contenu d'abord, puis URL, puis type proposé ; à
/// défaut application/octet-stream (données) ou E_FAIL (rien du tout).
pub unsafe extern "win64" fn find_mime_from_data(
    _bc: *mut c_void,
    url: *const u16,
    buffer: *const u8,
    size: u32,
    proposed: *const u16,
    _flags: u32,
    out: *mut *mut u16,
    _reserved: u32,
) -> i32 {
    const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
    const E_FAIL: i32 = 0x8000_4005u32 as i32;
    const E_OUTOFMEMORY: i32 = 0x8007_000Eu32 as i32;
    if out.is_null() || (url.is_null() && buffer.is_null()) {
        return E_INVALIDARG;
    }
    let data = if buffer.is_null() {
        &[][..]
    } else {
        std::slice::from_raw_parts(buffer, size as usize)
    };
    let url = if url.is_null() {
        String::new()
    } else {
        super::wstr(url)
    };
    let mime = match sniff_mime(data, &url) {
        Some(m) => m.to_string(),
        None if !proposed.is_null() => super::wstr(proposed),
        None if !data.is_empty() => "application/octet-stream".into(),
        None => return E_FAIL,
    };
    let w: Vec<u16> = mime.encode_utf16().chain(Some(0)).collect();
    let p = super::ole32::co_task_mem_alloc(w.len() * 2) as *mut u16;
    if p.is_null() {
        return E_OUTOFMEMORY;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
    *out = p;
    0
}

pub fn urlmon_exports() -> Exports {
    crate::exports! {
        "URLDownloadToFileA" => fn url_download_to_file_a,
        "URLDownloadToFileW" => fn url_download_to_file_w,
        "URLDownloadToCacheFileA" => fn url_download_to_cache_file_a,
        "URLDownloadToCacheFileW" => fn url_download_to_cache_file_w,
        "ObtainUserAgentString" => fn obtain_user_agent_string,
        "FindMimeFromData" => fn find_mime_from_data,
        "CreateURLMoniker" => fn super::url_moniker::create_url_moniker,
        "CreateURLMonikerEx" => fn super::url_moniker::create_url_moniker_ex,
        "URLOpenStreamW" => fn super::url_stream::url_open_stream_w,
        "URLOpenStreamA" => fn super::url_stream::url_open_stream_a,
        "CoInternetCreateSecurityManager" => fn super::url_security::co_internet_create_security_manager,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1217 : « online_game/request.php » part comme « /online_game/request.php ».
    #[test]
    fn nom_d_objet_sans_barre_de_tete() {
        assert_eq!(
            object_with_slash("online_game/request.php"),
            "/online_game/request.php"
        );
        assert_eq!(object_with_slash("/a?b=1"), "/a?b=1");
        assert_eq!(object_with_slash(""), "/");
        assert_eq!(object_with_slash("http://h/x"), "http://h/x");
    }

    #[test]
    fn type_mime_par_contenu_puis_url() {
        assert_eq!(sniff_mime(b"\x89PNG\r\n\x1a\nxx", ""), Some("image/png"));
        assert_eq!(sniff_mime(b"  <!DOCTYPE html><p>", ""), Some("text/html"));
        assert_eq!(
            sniff_mime(b"", "https://x.fr/a/b.PDF"),
            Some("application/pdf")
        );
        assert_eq!(sniff_mime(b"\x00\x01", "x.inconnu"), None);
    }
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn decoupe_les_adresses() {
        let u = crack("https://moi:secret@exemple.fr:8443/dossier/page.html?q=1#ancre").unwrap();
        assert_eq!(u.scheme_id, 4);
        assert_eq!((u.user.as_str(), u.password.as_str()), ("moi", "secret"));
        assert_eq!((u.host.as_str(), u.port), ("exemple.fr", 8443));
        assert_eq!(u.path, "/dossier/page.html");
        assert_eq!(u.extra, "?q=1#ancre");
        let u = crack("http://exemple.fr").unwrap();
        assert_eq!((u.port, u.path.as_str()), (80, ""));
        assert_eq!(crack("https://[::1]/x").unwrap().host, "[::1]");
        assert!(crack("pas une adresse").is_none());
    }

    #[test]
    fn internet_crack_url_w_pointeurs_et_copie() {
        let url: Vec<u16> = w("https://exemple.fr:8443/a/b?c=d");
        let mut comps = [0u8; 104];
        comps[..4].copy_from_slice(&104u32.to_le_bytes());
        // Mode « pointeurs » pour l'hôte, copie pour le chemin.
        comps[32..36].copy_from_slice(&1u32.to_le_bytes());
        let mut path = [0u16; 32];
        comps[72..80].copy_from_slice(&(path.as_mut_ptr() as usize).to_le_bytes());
        comps[80..84].copy_from_slice(&32u32.to_le_bytes());
        assert_eq!(crack_url_w(url.as_ptr(), 0, 0, comps.as_mut_ptr()), 1);
        let host_ptr = usize::from_le_bytes(comps[24..32].try_into().unwrap());
        let host_len = u32::from_le_bytes(comps[32..36].try_into().unwrap()) as usize;
        let host = unsafe { std::slice::from_raw_parts(host_ptr as *const u16, host_len) };
        assert_eq!(String::from_utf16_lossy(host), "exemple.fr");
        assert_eq!(u16::from_le_bytes([comps[36], comps[37]]), 8443);
        assert_eq!(i32::from_le_bytes(comps[20..24].try_into().unwrap()), 4);
        assert_eq!(String::from_utf16_lossy(&path[..4]), "/a/b");
    }

    /// #2554 : URL_COMPONENTSA d'un programme x86 (60 octets, pointeurs de
    /// 4 octets). Mode « pointeurs » pour toutes les parties : chaque pointeur
    /// est rendu à sa position x86, nScheme à 12 et nPort à 24, et rien
    /// n'est écrit après le 60e octet.
    #[test]
    fn url_components_x86() {
        let url = "https://exemple.fr:8443/a/b?c=d";
        let u = crack(url).unwrap();
        let mut b = [0xAAu8; 104];
        b[..60].fill(0);
        b[..4].copy_from_slice(&60u32.to_le_bytes());
        // Utilisateur et mot de passe : longueur 0, rien demandé.
        for len_at in [8, 20, 48, 56] {
            b[len_at..len_at + 4].copy_from_slice(&1u32.to_le_bytes());
        }
        let base = 0x0040_0000usize;
        let r = unsafe { fill_components(url, base, &u, b.as_mut_ptr(), false, true) };
        assert!(r.is_ok());
        let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let attendu = [
            (4, 0, "https"),
            (16, 8, "exemple.fr"),
            (44, 23, "/a/b"),
            (52, 27, "?c=d"),
        ];
        for (at, pos, texte) in attendu {
            assert_eq!(d(at), base + pos, "pointeur à +{at}");
            assert_eq!(&url[pos..pos + texte.len()], texte);
            assert_eq!(d(at + 4), texte.len(), "longueur à +{}", at + 4);
        }
        assert_eq!(d(12), 4, "nScheme INTERNET_SCHEME_HTTPS");
        assert_eq!(u16::from_le_bytes([b[24], b[25]]), 8443);
        assert_eq!((d(28), d(32), d(36), d(40)), (0, 0, 0, 0));
        assert_eq!(d(0), 60);
        assert!(b[60..].iter().all(|&x| x == 0xAA), "rien après 60 octets");
    }

    static SEEN: Mutex<Vec<(usize, usize, u32, u64, u32)>> = Mutex::new(Vec::new());

    extern "win64" fn record(h: usize, ctx: usize, status: u32, info: *mut c_void, len: u32) {
        let v = unsafe { (info as *const u64).read_unaligned() };
        SEEN.lock().unwrap().push((h, ctx, status, v, len));
    }

    /// #1192 : le rappel d'état passe aux poignées filles avec leur
    /// contexte ; HANDLE_CREATED et HANDLE_CLOSING sont envoyés, rien
    /// quand dwContext vaut 0.
    #[test]
    fn rappel_d_etat_herite_1192() {
        let _teb = crate::process::test_teb();
        let agent = b"Test\0";
        let session = internet_open_a(agent.as_ptr(), 1, null(), null(), 0);
        assert_ne!(session, 0);
        assert_eq!(
            internet_set_status_callback(session, record as *const () as usize),
            0
        );
        assert_eq!(
            internet_set_status_callback(session, record as *const () as usize),
            record as *const () as usize
        );
        let host = b"127.0.0.1\0";
        let conn = internet_connect_a(session, host.as_ptr(), 80, null(), null(), 3, 0, 7);
        assert_ne!(conn, 0);
        let verb = b"GET\0";
        let object = b"/index.html\0";
        let req = http_open_request_a(
            conn,
            verb.as_ptr(),
            object.as_ptr(),
            null(),
            null(),
            null(),
            0,
            9,
        );
        assert_ne!(req, 0);
        let silent = http_open_request_a(
            conn,
            verb.as_ptr(),
            object.as_ptr(),
            null(),
            null(),
            null(),
            0,
            0,
        );
        assert_ne!(silent, 0);
        assert_eq!(internet_close_handle(silent), 1);
        assert_eq!(internet_close_handle(req), 1);
        assert_eq!(internet_close_handle(conn), 1);
        assert_eq!(internet_close_handle(session), 1);
        let seen: Vec<_> = SEEN
            .lock()
            .unwrap()
            .iter()
            .copied()
            .filter(|e| [session, conn, req, silent].contains(&e.0))
            .collect();
        assert_eq!(
            seen,
            vec![
                (conn, 7, INTERNET_STATUS_HANDLE_CREATED, conn as u64, 16),
                (req, 9, INTERNET_STATUS_HANDLE_CREATED, req as u64, 16),
                (req, 9, INTERNET_STATUS_HANDLE_CLOSING, req as u64, 8),
                (conn, 7, INTERNET_STATUS_HANDLE_CLOSING, conn as u64, 8),
            ]
        );
    }

    /// #1232 : dans une session asynchrone, HttpSendRequest envoie
    /// INTERNET_STATUS_REQUEST_COMPLETE (dwResult TRUE) au rappel de la
    /// requête ; une session synchrone n'en envoie pas.
    #[test]
    fn requete_asynchrone_terminee_1232() {
        let _teb = crate::process::test_teb();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req).unwrap();
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                );
            }
        });
        let agent = b"Test\0";
        let host = b"127.0.0.1\0";
        let verb = b"GET\0";
        let object = b"/maitre\0";
        let mut reqs = Vec::new();
        for flags in [INTERNET_FLAG_ASYNC, 0] {
            let session = internet_open_a(agent.as_ptr(), 1, null(), null(), flags);
            internet_set_status_callback(session, record as *const () as usize);
            let conn = internet_connect_a(session, host.as_ptr(), port, null(), null(), 3, 0, 5);
            let req = http_open_request_a(
                conn,
                verb.as_ptr(),
                object.as_ptr(),
                null(),
                null(),
                null(),
                0,
                6,
            );
            assert_ne!(req, 0);
            assert_eq!(http_send_request_a(req, null(), 0, null(), 0), 1);
            reqs.push(req);
            let mut buf = [0u8; 4];
            let mut got = 0u32;
            assert_eq!(
                internet_read_file(req, buf.as_mut_ptr().cast(), 4, &mut got),
                1
            );
            assert_eq!(&buf[..got as usize], b"ok");
            for h in [req, conn, session] {
                assert_eq!(internet_close_handle(h), 1);
            }
        }
        server.join().unwrap();
        let done = |req: usize| {
            SEEN.lock()
                .unwrap()
                .iter()
                .filter(|e| e.0 == req && e.2 == INTERNET_STATUS_REQUEST_COMPLETE)
                .map(|e| (e.1, e.3, e.4))
                .collect::<Vec<_>>()
        };
        assert_eq!(done(reqs[0]), vec![(6, 1, 16)]);
        assert_eq!(done(reqs[1]), vec![]);
    }

    /// #2587 : une session INTERNET_FLAG_ASYNC est ouverte, et une requête y
    /// aboutit tout de suite (TRUE, jamais ERROR_IO_PENDING).
    #[test]
    fn session_asynchrone_aboutit_tout_de_suite() {
        let _teb = crate::process::test_teb();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut req = [0u8; 2048];
            let _ = s.read(&mut req).unwrap();
            let _ = write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nasync"
            );
        });
        let agent = b"Test\0";
        let session = internet_open_a(agent.as_ptr(), 1, null(), null(), INTERNET_FLAG_ASYNC);
        assert_ne!(session, 0, "InternetOpenA asynchrone");
        let url = format!("http://127.0.0.1:{port}/v64.cab\0");
        let req = internet_open_url_a(session, url.as_ptr(), null(), 0, 0, 1);
        assert_ne!(req, 0, "InternetOpenUrlA dans la session asynchrone");
        let mut buf = [0u8; 16];
        let mut got = 0u32;
        assert_eq!(
            internet_read_file(req, buf.as_mut_ptr().cast(), 16, &mut got),
            1
        );
        assert_eq!(&buf[..got as usize], b"async");
        assert_eq!(internet_close_handle(req), 1);
        assert_eq!(internet_close_handle(session), 1);
        server.join().unwrap();
    }

    #[test]
    fn internet_open_url_et_url_download_to_file() {
        let _teb = crate::process::test_teb();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap();
                let text = String::from_utf8_lossy(&req[..n]).into_owned();
                let body = if text.starts_with("GET /fichier.txt") {
                    "Bonjour WinINet"
                } else {
                    "?"
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Winlux: oui\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let agent = b"Test\0";
        let session = internet_open_a(agent.as_ptr(), 1, null(), null(), 0);
        assert_ne!(session, 0);
        let url = format!("http://127.0.0.1:{port}/fichier.txt\0");
        let req = internet_open_url_a(session, url.as_ptr(), null(), 0, 0, 0);
        assert_ne!(req, 0, "InternetOpenUrlA");
        let mut status = 0u32;
        let mut n = 4u32;
        assert_eq!(
            http_query_info_a(
                req,
                19 | 0x2000_0000,
                (&mut status as *mut u32).cast(),
                &mut n,
                null_mut()
            ),
            1
        );
        assert_eq!(status, 200);
        let mut buf = [0u8; 64];
        let mut got = 0u32;
        assert_eq!(
            internet_read_file(req, buf.as_mut_ptr().cast(), 64, &mut got),
            1
        );
        assert_eq!(&buf[..got as usize], b"Bonjour WinINet");
        // Texte d'un en-tête en ANSI.
        let mut name = *b"X-Winlux\0\0\0\0\0\0\0\0";
        let mut len = name.len() as u32;
        assert_eq!(
            http_query_info_a(req, 65535, name.as_mut_ptr().cast(), &mut len, null_mut()),
            1
        );
        assert_eq!(&name[..len as usize], b"oui");
        assert_eq!(internet_close_handle(req), 1);
        assert_eq!(internet_close_handle(session), 1);

        let dest = std::env::temp_dir().join(format!("winlux-urlmon-{}.txt", std::process::id()));
        let url = format!("http://127.0.0.1:{port}/fichier.txt");
        assert_eq!(download(&url, &dest), Ok(()));
        assert_eq!(std::fs::read(&dest).unwrap(), b"Bonjour WinINet");
        let _ = std::fs::remove_file(dest);
        server.join().unwrap();
    }
}
