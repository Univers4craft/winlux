//! WebView2 maison (#236) : `WebView2Loader.dll` et les interfaces
//! `ICoreWebView2*`, sur le moteur web WebKitGTK de l'hôte.
//!
//! Le vrai WebView2 repose sur Edge, exclu par la règle du projet. Une
//! application qui charge `WebView2Loader.dll` (la sienne, posée à côté de
//! son .exe, ou un `Microsoft.Web.WebView2.Core` .NET qui la charge) reçoit
//! donc celle de Winlux, qui passe avant le fichier. Les tables virtuelles
//! suivent l'IDL public du SDK (`webview2_iids.rs`) ; les méthodes des
//! versions récentes que Winlux ne rend pas encore répondent E_NOTIMPL.
//!
//! Chaque contrôleur lance `winlux-webview` (scripts/winlux-webview.py) :
//! une vue WebKitGTK placée dans la fenêtre X11 de l'application, pilotée
//! par des lignes JSON. Les événements reviennent sur un fil de lecture et
//! sont rejoués sur le fil de l'application (celui qui a créé
//! l'environnement), par une fenêtre cachée et son WndProc, comme les
//! rappels de WebView2 arrivent dans la boucle de messages.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use super::comobj::{
    read_guid, Guid, E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_POINTER, IID_IUNKNOWN, S_OK,
};
use super::webview2_iids::*;
use super::Exports;

const E_FAIL: i32 = 0x8000_4005u32 as i32;
/// HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND) : moteur absent ou refusé.
const E_ENGINE_MISSING: i32 = 0x8007_0002u32 as i32;
/// HRESULT_FROM_WIN32(ERROR_INVALID_STATE) : contrôleur fermé.
const E_CLOSED: i32 = 0x8007_139Fu32 as i32;
/// Version annoncée du moteur : les applications comparent la leur à une
/// version minimale de WebView2 (format a.b.c.d).
const ENGINE_VERSION: &str = "130.0.2849.56";
const WM_WEBVIEW: u32 = 0x8000 + 0x2E5;

// ============================================================
//  Outils : chaînes, JSON, appels COM
// ============================================================

fn wstr(p: *const u16) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { super::wstr(p) }
    }
}

/// Chaîne allouée par CoTaskMemAlloc (l'application la libère).
unsafe fn co_string(s: &str, out: *mut *mut u16) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    let w: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let Some(alloc) = super::lookup("ole32", "CoTaskMemAlloc") else {
        return E_FAIL;
    };
    let alloc: unsafe extern "win64" fn(usize) -> *mut u16 = std::mem::transmute(alloc);
    let p = alloc(w.len() * 2);
    if p.is_null() {
        *out = std::ptr::null_mut();
        return 0x8007_000Eu32 as i32;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
    *out = p;
    S_OK
}

pub(crate) fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Valeur d'un objet JSON plat (les messages de winlux-webview).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
}

pub(crate) fn parse_flat(text: &str) -> Option<HashMap<String, Val>> {
    let mut chars = text.trim().chars().peekable();
    let mut map = HashMap::new();
    fn ws(c: &mut std::iter::Peekable<std::str::Chars>) {
        while c.peek().is_some_and(|x| x.is_whitespace()) {
            c.next();
        }
    }
    fn string(c: &mut std::iter::Peekable<std::str::Chars>) -> Option<String> {
        if c.next()? != '"' {
            return None;
        }
        let mut s = String::new();
        loop {
            match c.next()? {
                '"' => return Some(s),
                '\\' => match c.next()? {
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'u' => {
                        let hex: String = (0..4).filter_map(|_| c.next()).collect();
                        let mut code = u32::from_str_radix(&hex, 16).ok()?;
                        if (0xD800..0xDC00).contains(&code) {
                            // Paire de substitution 😀.
                            if c.next()? != '\\' || c.next()? != 'u' {
                                return None;
                            }
                            let low: String = (0..4).filter_map(|_| c.next()).collect();
                            let low = u32::from_str_radix(&low, 16).ok()?;
                            code = 0x10000
                                + ((code - 0xD800) << 10)
                                + (low.wrapping_sub(0xDC00) & 0x3FF);
                        }
                        s.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                    other => s.push(other),
                },
                ch => s.push(ch),
            }
        }
    }
    ws(&mut chars);
    if chars.next()? != '{' {
        return None;
    }
    loop {
        ws(&mut chars);
        if chars.peek() == Some(&'}') {
            break;
        }
        let key = string(&mut chars)?;
        ws(&mut chars);
        if chars.next()? != ':' {
            return None;
        }
        ws(&mut chars);
        let v = match chars.peek()? {
            '"' => Val::Str(string(&mut chars)?),
            't' | 'f' | 'n' => {
                let word: String =
                    std::iter::from_fn(|| chars.next_if(|c| c.is_ascii_alphabetic())).collect();
                match word.as_str() {
                    "true" => Val::Bool(true),
                    "false" => Val::Bool(false),
                    _ => Val::Null,
                }
            }
            _ => {
                let num: String = std::iter::from_fn(|| {
                    chars.next_if(|c| c.is_ascii_digit() || "+-.eE".contains(*c))
                })
                .collect();
                Val::Num(num.parse().ok()?)
            }
        };
        map.insert(key, v);
        ws(&mut chars);
        match chars.next()? {
            ',' => continue,
            '}' => break,
            _ => return None,
        }
    }
    Some(map)
}

fn get_str(m: &HashMap<String, Val>, k: &str) -> Option<String> {
    match m.get(k)? {
        Val::Str(s) => Some(s.clone()),
        _ => None,
    }
}
fn get_num(m: &HashMap<String, Val>, k: &str) -> f64 {
    match m.get(k) {
        Some(Val::Num(n)) => *n,
        _ => 0.0,
    }
}
fn get_bool(m: &HashMap<String, Val>, k: &str) -> bool {
    matches!(m.get(k), Some(Val::Bool(true)))
}

/// IUnknown::AddRef / Release d'un objet de l'application.
unsafe fn add_ref(obj: usize) {
    if obj != 0 {
        let vt = *(obj as *const *const usize);
        let f: extern "win64" fn(usize) -> u32 = std::mem::transmute(*vt.add(1));
        f(obj);
    }
}
unsafe fn release(obj: usize) {
    if obj != 0 {
        let vt = *(obj as *const *const usize);
        let f: extern "win64" fn(usize) -> u32 = std::mem::transmute(*vt.add(2));
        f(obj);
    }
}
/// Invoke(handler, a, b) : tous les gestionnaires WebView2 ont Invoke en 4e place.
unsafe fn invoke(handler: usize, a: usize, b: usize) -> i32 {
    if handler == 0 {
        return E_POINTER;
    }
    let vt = *(handler as *const *const usize);
    let f: extern "win64" fn(usize, usize, usize) -> i32 = std::mem::transmute(*vt.add(3));
    f(handler, a, b)
}

// ============================================================
//  Objets COM
// ============================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Family {
    Environment,
    Controller,
    WebView,
    Settings,
    NavStarting,
    NavCompleted,
    Message,
    ContentLoading,
    SourceChanged,
    ControllerOptions,
    ProcessCollection,
    Profile,
    CookieManager,
    Cookie,
    CookieList,
    DevToolsReceiver,
}

impl Family {
    fn iids(self) -> &'static [Guid] {
        match self {
            Family::Environment => &ENVIRONMENT_IIDS,
            Family::Controller => &CONTROLLER_IIDS,
            Family::WebView => &WEBVIEW_IIDS,
            Family::Settings => &SETTINGS_IIDS,
            Family::NavStarting => &NAV_STARTING_ARGS_IIDS,
            Family::NavCompleted => &NAV_COMPLETED_ARGS_IIDS,
            Family::Message => &MESSAGE_ARGS_IIDS,
            Family::ContentLoading => &CONTENT_LOADING_ARGS_IIDS,
            Family::SourceChanged => &SOURCE_CHANGED_ARGS_IIDS,
            Family::ControllerOptions => &CONTROLLER_OPTIONS_IIDS,
            Family::ProcessCollection => &PROCESS_COLLECTION_IIDS,
            // Seule l'interface de base est servie (#2614) : Profile2 à 8
            // sont refusées plutôt que rendues vides.
            Family::Profile => &PROFILE_IIDS[..1],
            Family::CookieManager => &COOKIE_MANAGER_IIDS,
            Family::Cookie => &COOKIE_IIDS,
            Family::CookieList => &COOKIE_LIST_IIDS,
            Family::DevToolsReceiver => &DEVTOOLS_RECEIVER_IIDS,
        }
    }
}

/// Données d'un objet « arguments d'événement ».
#[derive(Default, Clone)]
struct Args {
    uri: String,
    nav: u64,
    /// Code HTTP de la navigation (NavigationCompleted, #2966), 0 sans
    /// requête HTTP ni réponse.
    http_status: i32,
    /// En-têtes de la requête (NavigationStarting, #2964).
    headers: Vec<(String, String)>,
    /// COREWEBVIEW2_NAVIGATION_KIND (NavigationStarting, #2975).
    nav_kind: i32,
    ok: bool,
    status: i32,
    json: String,
    string: Option<String>,
}

/// Réglages d'un ICoreWebView2ControllerOptions (#2570).
#[derive(Default, Clone)]
struct ControllerOpts {
    profile: String,
    private: bool,
    locale: String,
    background: Option<u32>,
}

#[repr(C)]
struct Com {
    vtbl: *const usize,
    refs: AtomicU32,
    family: Family,
    env: Option<Arc<Env>>,
    view: Option<Arc<View>>,
    args: Args,
    opts: Mutex<ControllerOpts>,
    /// Objets hôtes de la vue (AddHostObjectToScript, #2596).
    hosts: Mutex<Vec<HostObject>>,
    /// Réglages de vue Settings3 à 9, lus tels qu'écrits (#2601).
    more_settings: Mutex<[u32; 8]>,
    /// MemoryUsageTargetLevel de la vue (#2613) : 0 normal, 1 bas.
    memory_level: AtomicU32,
    /// Cookie (un élément) ou liste de cookies (#2637).
    cookies: Mutex<Vec<CookieData>>,
    /// Filtres WebResourceRequested avec types de source (#2635) :
    /// (URI, contexte, types restants), dans l'ordre d'ajout.
    filters: Mutex<Vec<(String, i32, u32)>>,
    /// FrameId du cadre principal (#2641), donné à la première lecture.
    frame_id: AtomicU32,
}

fn new_com(family: Family, env: Option<Arc<Env>>, view: Option<Arc<View>>, args: Args) -> usize {
    let b = Box::new(Com {
        vtbl: vtable(family).as_ptr(),
        refs: AtomicU32::new(1),
        family,
        env,
        view,
        args,
        opts: Mutex::new(ControllerOpts::default()),
        hosts: Mutex::new(Vec::new()),
        more_settings: Mutex::new(MORE_SETTINGS_DEFAULTS),
        memory_level: AtomicU32::new(0),
        cookies: Mutex::new(Vec::new()),
        filters: Mutex::new(Vec::new()),
        frame_id: AtomicU32::new(0),
    });
    Box::into_raw(b) as usize
}

unsafe fn com<'a>(this: usize) -> &'a Com {
    &*(this as *const Com)
}

extern "win64" fn query_interface(this: usize, iid: *const u8, out: *mut usize) -> i32 {
    unsafe {
        if out.is_null() {
            return E_POINTER;
        }
        *out = 0;
        let Some(g) = read_guid(iid) else {
            return E_POINTER;
        };
        let c = com(this);
        if g == IID_IUNKNOWN || c.family.iids().contains(&g) {
            c.refs.fetch_add(1, Ordering::Relaxed);
            *out = this;
            return S_OK;
        }
        super::comobj::log_no_interface(&format!("WebView2 {:?}", c.family), iid);
        E_NOINTERFACE
    }
}
extern "win64" fn com_add_ref(this: usize) -> u32 {
    unsafe { com(this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
extern "win64" fn com_release(this: usize) -> u32 {
    unsafe {
        let left = com(this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let c = Box::from_raw(this as *mut Com);
            super::lock(&c.hosts).clear();
            // Le contrôleur libéré par l'application ferme sa vue.
            if c.family == Family::Controller {
                if let Some(v) = c.view.as_ref() {
                    v.close();
                }
            }
        }
        left
    }
}
/// Entrée non servie : rend E_NOTIMPL et le dit une fois par famille et
/// par rang, pour qu'un relevé nomme l'entrée qu'un programme appelle
/// (#3395). Une instance par rang : le premier argument de toute méthode
/// est l'objet, qui porte sa famille.
extern "win64" fn not_implemented<const SLOT: usize>(this: usize) -> i32 {
    let family = if this == 0 {
        None
    } else {
        // SAFETY : ces tables ne servent que des objets `Com` de ce module.
        Some(unsafe { (*(this as *const Com)).family })
    };
    static SEEN: OnceLock<Mutex<HashSet<(Option<u8>, usize)>>> = OnceLock::new();
    let first = super::lock(SEEN.get_or_init(|| Mutex::new(HashSet::new())))
        .insert((family.map(|f| f as u8), SLOT));
    if first {
        crate::log_warn!(
            "webview2",
            "{:?} : entrée {} (rang après IUnknown) non servie, E_NOTIMPL ({}:{})",
            family,
            SLOT - 3,
            file!(),
            line!()
        );
    }
    #[cfg(test)]
    super::lock(&NOT_IMPLEMENTED_CALLS).push((family, SLOT - 3));
    E_NOTIMPL
}

#[cfg(test)]
static NOT_IMPLEMENTED_CALLS: Mutex<Vec<(Option<Family>, usize)>> = Mutex::new(Vec::new());

macro_rules! not_implemented_table {
    ($($slot:literal)*) => {
        [$(not_implemented::<$slot> as NotImplemented),*]
    };
}

/// Une entrée E_NOTIMPL distincte par rang de table virtuelle.
type NotImplemented = extern "win64" fn(usize) -> i32;
static NOT_IMPLEMENTED: [NotImplemented; WEBVIEW_SLOTS] = not_implemented_table!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39 40 41 42 43 44 45 46 47 48 49 50 51 52 53 54 55 56 57 58 59 60 61 62 63 64 65 66 67 68 69 70 71 72 73 74 75 76 77 78 79 80 81 82 83 84 85 86 87 88 89 90 91 92 93 94 95 96 97 98 99 100 101 102 103 104 105 106 107 108 109 110 111 112 113 114 115 116 117 118 119 120 121 122 123 124 125 126 127 128 129 130 131 132 133 134);

/// Vrai si l'adresse est une entrée non servie.
#[cfg(test)]
fn is_not_implemented(addr: usize) -> bool {
    NOT_IMPLEMENTED.iter().any(|&f| f as usize == addr)
}

/// Méthodes `add_X` de chaque famille (rang après IUnknown ; `remove_X`
/// suit toujours au rang suivant), dans l'ordre de l'IDL public WebView2
/// (SDK 1.0.2849.39, chaînes de `webview2_iids.rs`) (#2547).
fn event_slots(family: Family) -> &'static [usize] {
    match family {
        // ICoreWebView2 … ICoreWebView2_27 : NavigationStarting (4),
        // ContentLoading, SourceChanged, HistoryChanged, NavigationCompleted,
        // FrameNavigationStarting, FrameNavigationCompleted,
        // ScriptDialogOpening, PermissionRequested, ProcessFailed (22),
        // WebMessageReceived (31), NewWindowRequested (41),
        // DocumentTitleChanged (43), ContainsFullScreenElementChanged (49),
        // WebResourceRequested (52), WindowCloseRequested (56),
        // WebResourceResponseReceived (58), DOMContentLoaded (61),
        // FrameCreated (70), DownloadStarting (72),
        // ClientCertificateRequested (74), IsMutedChanged (78),
        // IsDocumentPlayingAudioChanged (82),
        // IsDefaultDownloadDialogOpenChanged (85),
        // BasicAuthenticationRequested (94), ContextMenuRequested (97),
        // StatusBarTextChanged (99), ServerCertificateErrorDetected (103),
        // FaviconChanged (106), LaunchingExternalUriScheme (114),
        // NotificationReceived (123), SaveAsUIShowing (125),
        // SaveFileSecurityCheckStarting (128), ScreenCaptureStarting (130).
        Family::WebView => &[
            4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 31, 41, 43, 49, 52, 56, 58, 61, 70, 72, 74, 78,
            82, 85, 94, 97, 99, 103, 106, 114, 123, 125, 128, 130,
        ],
        // ICoreWebView2Controller … Controller4 : ZoomFactorChanged (6),
        // MoveFocusRequested (10), GotFocus (12), LostFocus (14),
        // AcceleratorKeyPressed (16), RasterizationScaleChanged (29).
        Family::Controller => &[6, 10, 12, 14, 16, 29],
        // ICoreWebView2Environment … Environment14 :
        // NewBrowserVersionAvailable (3), BrowserProcessExited (9),
        // ProcessInfosChanged (13).
        Family::Environment => &[3, 9, 13],
        // ICoreWebView2DevToolsProtocolEventReceiver :
        // DevToolsProtocolEventReceived (0) (#2643).
        Family::DevToolsReceiver => &[0],
        _ => &[],
    }
}

/// Table virtuelle d'une famille : IUnknown, les méthodes écrites, et
/// E_NOTIMPL pour le reste de la chaîne de versions.
fn vtable(family: Family) -> &'static [usize] {
    static TABLES: OnceLock<Mutex<HashMap<u8, &'static [usize]>>> = OnceLock::new();
    let mut t = super::lock(TABLES.get_or_init(|| Mutex::new(HashMap::new())));
    let key = family as u8;
    if let Some(v) = t.get(&key) {
        return v;
    }
    let (slots, methods): (usize, Vec<(usize, usize)>) = match family {
        Family::Environment => (ENVIRONMENT_SLOTS, environment_methods()),
        Family::Controller => (CONTROLLER_SLOTS, controller_methods()),
        Family::WebView => (WEBVIEW_SLOTS, webview_methods()),
        Family::Settings => (SETTINGS_SLOTS, settings_methods()),
        Family::NavStarting => (NAV_STARTING_ARGS_SLOTS, nav_starting_methods()),
        Family::NavCompleted => (NAV_COMPLETED_ARGS_SLOTS, nav_completed_methods()),
        Family::Message => (MESSAGE_ARGS_SLOTS, message_methods()),
        Family::ContentLoading => (CONTENT_LOADING_ARGS_SLOTS, content_loading_methods()),
        Family::SourceChanged => (SOURCE_CHANGED_ARGS_SLOTS, source_changed_methods()),
        Family::ControllerOptions => (CONTROLLER_OPTIONS_SLOTS, controller_options_methods()),
        Family::ProcessCollection => (PROCESS_COLLECTION_SLOTS, process_collection_methods()),
        Family::Profile => (PROFILE_SLOTS, profile_methods()),
        Family::CookieManager => (COOKIE_MANAGER_SLOTS, cookie_manager_methods()),
        Family::Cookie => (COOKIE_SLOTS, cookie_methods()),
        Family::CookieList => (COOKIE_LIST_SLOTS, cookie_list_methods()),
        Family::DevToolsReceiver => (DEVTOOLS_RECEIVER_SLOTS, Vec::new()),
    };
    assert!(slots <= NOT_IMPLEMENTED.len());
    let mut v: Vec<usize> = NOT_IMPLEMENTED[..slots]
        .iter()
        .map(|&f| f as usize)
        .collect();
    v[0] = query_interface as *const () as usize;
    v[1] = com_add_ref as *const () as usize;
    v[2] = com_release as *const () as usize;
    // Toute inscription à un événement est acceptée, même pour un
    // événement que Winlux ne déclenche jamais (#2547) : add_X rend un jeton,
    // remove_X l'accepte. Un E_NOTIMPL ici fait lever une exception à
    // l'application qui s'abonne (Teams, #2511).
    for &add in event_slots(family) {
        v[3 + add] = add_ignored as *const () as usize;
        v[3 + add + 1] = remove_ignored as *const () as usize;
    }
    for (i, f) in methods {
        v[3 + i] = f;
    }
    let leaked: &'static [usize] = Box::leak(v.into_boxed_slice());
    t.insert(key, leaked);
    leaked
}

// ============================================================
//  Fil de l'application : file des rappels
// ============================================================

type Job = Box<dyn FnOnce() + Send>;

fn queue() -> &'static Mutex<VecDeque<(usize, Job)>> {
    static Q: OnceLock<Mutex<VecDeque<(usize, Job)>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(VecDeque::new()))
}

extern "win64" fn dispatcher_proc(hwnd: usize, msg: u32, wp: usize, lp: usize) -> isize {
    if msg == WM_WEBVIEW {
        run_jobs(hwnd);
        return 0;
    }
    unsafe { super::user32::def_window_proc_w(hwnd, msg, wp, lp as isize) }
}

fn run_jobs(hwnd: usize) {
    loop {
        let job = {
            let mut q = super::lock(queue());
            let i = q.iter().position(|(h, _)| *h == hwnd);
            i.and_then(|i| q.remove(i))
        };
        match job {
            Some((_, f)) => f(),
            None => break,
        }
    }
}

/// Fenêtre cachée du fil courant, qui reçoit les rappels.
fn dispatcher_window() -> usize {
    thread_local!(static WIN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
    WIN.with(|w| {
        if w.get() != 0 {
            return w.get();
        }
        unsafe {
            static REGISTERED: AtomicBool = AtomicBool::new(false);
            let class: Vec<u16> = "WinluxWebView2Dispatch\0".encode_utf16().collect();
            if !REGISTERED.swap(true, Ordering::SeqCst) {
                let wc = super::gui::WndClassExA {
                    size: std::mem::size_of::<super::gui::WndClassExA>() as u32,
                    style: 0,
                    wnd_proc: dispatcher_proc as *const () as usize,
                    cls_extra: 0,
                    wnd_extra: 0,
                    instance: 0,
                    icon: 0,
                    cursor: 0,
                    background: 0,
                    menu_name: std::ptr::null(),
                    class_name: class.as_ptr() as *const u8,
                    icon_sm: 0,
                };
                super::user32::register_class_ex_w(&wc);
            }
            let h = super::user32::create_window_ex_w(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
            );
            w.set(h);
            h
        }
    })
}

/// Rejoue `job` sur le fil de l'application (fenêtre `hwnd`).
fn post(hwnd: usize, job: Job) {
    super::lock(queue()).push_back((hwnd, job));
    unsafe {
        super::user32::post_message_w(hwnd, WM_WEBVIEW, 0, 0);
    }
}

// ============================================================
//  Environnement
// ============================================================

struct Env {
    dispatcher: usize,
    user_data: String,
    language: String,
    /// Dossier de données tel que l'application l'a donné (chemin Windows).
    user_data_win: String,
    /// Profil par défaut de l'environnement (#2614).
    profile: Mutex<ProfileState>,
    /// Cookies posés par l'application (#2637), gardés en mémoire : ils
    /// ne sont pas encore partagés avec le moteur WebKitGTK.
    cookies: Mutex<Vec<CookieData>>,
}

/// Réglages modifiables du profil (#2614).
#[derive(Default)]
struct ProfileState {
    /// None : dossier de téléchargement par défaut de l'utilisateur.
    download_folder: Option<String>,
    /// COREWEBVIEW2_PREFERRED_COLOR_SCHEME : 0 AUTO (défaut), 1 LIGHT, 2 DARK.
    color_scheme: u32,
}

/// Commande du moteur web : `WINLUX_WEBVIEW_HELPER` (« python3.12 x.py »
/// dans les tests), sinon /usr/bin/winlux-webview.
pub(crate) fn helper_command() -> Vec<String> {
    std::env::var("WINLUX_WEBVIEW_HELPER")
        .ok()
        .map(|s| s.split_whitespace().map(str::to_string).collect::<Vec<_>>())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec!["/usr/bin/winlux-webview".to_string()])
}

pub(crate) fn helper_available() -> bool {
    let cmd = helper_command();
    std::path::Path::new(&cmd[0]).is_file()
        || std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(&cmd[0]).is_file()))
}

/// HRESULT_FROM_WIN32(ERROR_ACCESS_DENIED).
const E_ACCESSDENIED: i32 = 0x8007_0005u32 as i32;

unsafe extern "win64" fn create_environment_with_options(
    _browser_folder: *const u16,
    user_data_folder: *const u16,
    options: usize,
    handler: usize,
) -> i32 {
    if handler == 0 {
        return E_INVALIDARG;
    }
    let mut language = String::new();
    if options != 0 {
        // ICoreWebView2EnvironmentOptions::get_Language (place 5).
        let vt = *(options as *const *const usize);
        let get: extern "win64" fn(usize, *mut *mut u16) -> i32 = std::mem::transmute(*vt.add(5));
        let mut p: *mut u16 = std::ptr::null_mut();
        if get(options, &mut p) == S_OK && !p.is_null() {
            language = wstr(p);
        }
    }
    // Dossier de données réellement utilisé (#3276) : celui de
    // l'application, ou le dossier par défaut de WebView2, créé ici. Le
    // moteur y range ses données et UserDataFolder le rend.
    let exe = crate::loader::main_module().map(|m| crate::paths::to_windows(&m.path));
    let package = super::kernel32_misc::current_package()
        .and(super::storage_appdata::current_family())
        .map(|f| super::storage_appdata::folder_path(&f, super::storage_appdata::Kind::Local));
    let resolved = resolve_user_data_folder(&wstr(user_data_folder), exe.as_deref(), package);
    let linux = resolved.as_deref().map(crate::paths::to_linux);
    if let Err(e) = linux
        .as_ref()
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
        .and_then(std::fs::create_dir_all)
    {
        // « WebView2 creation fails if the compiled code is running in a
        // directory in which the process does not have permission to create a
        // new directory » (WebView2.idl) : le rappel reçoit l'échec.
        crate::log_warn!(
            "webview2",
            "dossier de données {:?} impossible à créer ({e}) : E_ACCESSDENIED",
            resolved
        );
        add_ref(handler);
        post(
            dispatcher_window(),
            Box::new(move || unsafe {
                invoke(handler, E_ACCESSDENIED as u32 as usize, 0);
                release(handler);
            }),
        );
        return S_OK;
    }
    let env = Arc::new(Env {
        dispatcher: dispatcher_window(),
        user_data: linux
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        language,
        user_data_win: resolved.unwrap_or_default(),
        profile: Mutex::new(ProfileState::default()),
        cookies: Mutex::new(Vec::new()),
    });
    crate::trace!("WebView2 : environnement (données {:?})", env.user_data);
    add_ref(handler);
    let obj = new_com(
        Family::Environment,
        Some(env.clone()),
        None,
        Args::default(),
    );
    // Comme WebView2 : le rappel arrive par la boucle de messages.
    post(
        env.dispatcher,
        Box::new(move || unsafe {
            invoke(handler, S_OK as usize, obj);
            release(obj);
            release(handler);
        }),
    );
    S_OK
}

unsafe extern "win64" fn create_environment(handler: usize) -> i32 {
    create_environment_with_options(std::ptr::null(), std::ptr::null(), 0, handler)
}

unsafe extern "win64" fn get_available_version(_folder: *const u16, out: *mut *mut u16) -> i32 {
    co_string(ENGINE_VERSION, out)
}

unsafe extern "win64" fn get_available_version_with_options(
    _folder: *const u16,
    _options: usize,
    out: *mut *mut u16,
) -> i32 {
    co_string(ENGINE_VERSION, out)
}

fn version_parts(v: &str) -> Vec<u64> {
    v.split(|c: char| c == '.' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .take(4)
        .map(|p| {
            p.trim_start_matches(|c: char| !c.is_ascii_digit())
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

unsafe extern "win64" fn compare_browser_versions(
    a: *const u16,
    b: *const u16,
    result: *mut i32,
) -> i32 {
    if result.is_null() {
        return E_POINTER;
    }
    let (x, y) = (version_parts(&wstr(a)), version_parts(&wstr(b)));
    *result = match x.cmp(&y) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    };
    S_OK
}

/// Dossier de données de WebView2 (#3276), d'après WebView2.idl
/// (CreateCoreWebView2EnvironmentWithOptions) :
/// - donné absolu : tel quel ;
/// - donné relatif : « relative to the compiled code for the current
///   process », donc au dossier du programme ;
/// - absent, programme empaqueté : « the app data folder for the package »,
///   ici son LocalState (inférence nommée : le dossier local du paquet) ;
/// - absent, programme classique : `{Executable File Name}.WebView2` à côté
///   du programme.
fn resolve_user_data_folder(
    given: &str,
    exe: Option<&str>,
    package_local: Option<String>,
) -> Option<String> {
    let given = given.trim();
    let dir_of = |e: &str| e.rsplit_once('\\').map(|(d, _)| d.to_string());
    if !given.is_empty() {
        let b = given.as_bytes();
        let absolute = given.starts_with("\\\\")
            || (b.len() >= 3 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'));
        if absolute {
            return Some(given.to_string());
        }
        let rel = given.trim_start_matches(['.', '\\', '/']);
        return exe.and_then(dir_of).map(|d| format!("{d}\\{rel}"));
    }
    package_local.or_else(|| exe.map(|e| format!("{e}.WebView2")))
}

/// ICoreWebView2Environment7::get_UserDataFolder : « the value passed in by
/// the developer … or the calculated one for default handling. It will
/// always be an absolute path. »
unsafe extern "win64" fn env_user_data_folder(this: usize, out: *mut *mut u16) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    let folder = com(this)
        .env
        .as_ref()
        .map(|e| e.user_data_win.clone())
        .unwrap_or_default();
    co_string(&folder, out)
}

fn environment_methods() -> Vec<(usize, usize)> {
    vec![
        (0, env_create_controller as *const () as usize),
        (2, env_browser_version as *const () as usize),
        (3, add_ignored as *const () as usize),
        (4, remove_ignored as *const () as usize),
        // ICoreWebView2Environment10 (#2570).
        (17, env_create_controller_options as *const () as usize),
        (18, env_create_controller_with_options as *const () as usize),
        // ICoreWebView2Environment8 / 13 : processus du moteur (#2581).
        (15, env_get_process_infos as *const () as usize),
        (22, env_get_process_extended_infos as *const () as usize),
        // ICoreWebView2Environment7 (#3276).
        (12, env_user_data_folder as *const () as usize),
    ]
}

/// ICoreWebView2Environment8::GetProcessInfos : collection des processus
/// du navigateur. Le moteur de Winlux (WebKitGTK) n'expose pas de
/// processus au sens de WebView2 : la collection est vide (#2581).
unsafe extern "win64" fn env_get_process_infos(_this: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = new_com(Family::ProcessCollection, None, None, Args::default());
    S_OK
}

/// ICoreWebView2Environment13::GetProcessExtendedInfos(handler) : rappel
/// asynchrone (boucle de messages, comme les autres rappels) avec S_OK et
/// une collection vide (#2581).
unsafe extern "win64" fn env_get_process_extended_infos(this: usize, handler: usize) -> i32 {
    if handler == 0 {
        return E_INVALIDARG;
    }
    let Some(env) = com(this).env.clone() else {
        return E_FAIL;
    };
    add_ref(handler);
    let obj = new_com(Family::ProcessCollection, None, None, Args::default());
    post(
        env.dispatcher,
        Box::new(move || unsafe {
            invoke(handler, S_OK as usize, obj);
            release(obj);
            release(handler);
        }),
    );
    S_OK
}

// --- ICoreWebView2Profile (#2614) ---

fn profile_methods() -> Vec<(usize, usize)> {
    vec![
        (0, profile_name as *const () as usize),
        (1, get_false as *const () as usize),
        (2, profile_path as *const () as usize),
        (3, profile_get_download as *const () as usize),
        (4, profile_put_download as *const () as usize),
        (5, profile_get_color as *const () as usize),
        (6, profile_put_color as *const () as usize),
    ]
}
/// Nom du profil par défaut : la documentation publique ne le donne pas ;
/// Winlux répond « Default ».
const DEFAULT_PROFILE: &str = "Default";
unsafe extern "win64" fn profile_name(_this: usize, out: *mut *mut u16) -> i32 {
    co_string(DEFAULT_PROFILE, out)
}
/// Chemin du profil : `<dossier de données>\Default` (forme non donnée
/// par la documentation publique, choix de Winlux).
unsafe extern "win64" fn profile_path(this: usize, out: *mut *mut u16) -> i32 {
    let base = com(this)
        .env
        .as_ref()
        .map(|e| e.user_data_win.trim_end_matches('\\').to_string())
        .unwrap_or_default();
    let path = if base.is_empty() {
        String::new()
    } else {
        format!("{base}\\{DEFAULT_PROFILE}")
    };
    co_string(&path, out)
}
unsafe extern "win64" fn profile_get_download(this: usize, out: *mut *mut u16) -> i32 {
    let chosen = com(this)
        .env
        .as_ref()
        .and_then(|e| super::lock(&e.profile).download_folder.clone());
    // Défaut documenté : le dossier de téléchargement de l'utilisateur.
    let path = chosen.unwrap_or_else(|| {
        super::knownfolders::known_folder_path("374DE290-123F-4565-9164-39C4925E467B", 0)
            .unwrap_or_default()
    });
    co_string(&path, out)
}
/// Valeur invalide : E_INVALIDARG, comme le dit la documentation publique.
unsafe extern "win64" fn profile_put_download(this: usize, path: *const u16) -> i32 {
    if path.is_null() {
        return E_INVALIDARG;
    }
    let path = wstr(path);
    if path.trim().is_empty() {
        return E_INVALIDARG;
    }
    if let Some(e) = com(this).env.as_ref() {
        super::lock(&e.profile).download_folder = Some(path);
    }
    S_OK
}
unsafe extern "win64" fn profile_get_color(this: usize, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = com(this)
        .env
        .as_ref()
        .map_or(0, |e| super::lock(&e.profile).color_scheme);
    S_OK
}
unsafe extern "win64" fn profile_put_color(this: usize, scheme: u32) -> i32 {
    if scheme > 2 {
        return E_INVALIDARG;
    }
    if let Some(e) = com(this).env.as_ref() {
        super::lock(&e.profile).color_scheme = scheme;
    }
    S_OK
}
/// ICoreWebView2_13::get_Profile : le profil par défaut de l'environnement
/// (les réglages d'un ControllerOptions ne sont pas encore reportés).
unsafe extern "win64" fn web_get_profile(this: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = new_com(
        Family::Profile,
        com(this).env.clone(),
        None,
        Args::default(),
    );
    S_OK
}

// --- ICoreWebView2CookieManager, Cookie, CookieList (#2637) ---

/// Un cookie, avec les défauts de la documentation publique de
/// ICoreWebView2Cookie : chemin « / », session (-1), LAX, ni HttpOnly ni
/// Secure.
#[derive(Clone, Debug, PartialEq)]
struct CookieData {
    name: String,
    value: String,
    domain: String,
    path: String,
    expires: f64,
    http_only: bool,
    /// COREWEBVIEW2_COOKIE_SAME_SITE_KIND : 0 NONE, 1 LAX, 2 STRICT.
    same_site: i32,
    secure: bool,
}

impl CookieData {
    fn same_key(&self, o: &CookieData) -> bool {
        self.name == o.name && self.domain.eq_ignore_ascii_case(&o.domain) && self.path == o.path
    }
}

/// Nom de cookie : un « token » de la RFC 6265 (non vide, sans contrôle,
/// espace ni séparateur).
fn cookie_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_graphic() && !"()<>@,;:\\\"/[]?={}".contains(c))
}

/// Découpe une URI en (https, hôte, chemin). None si ce n'est pas une URI.
fn cookie_uri(uri: &str) -> Option<(bool, String, String)> {
    let (scheme, rest) = uri.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("").to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    let path = if path.is_empty() { "/" } else { path };
    Some((scheme.eq_ignore_ascii_case("https"), host, path.to_string()))
}

/// Correspondance d'un cookie et d'une URI (RFC 6265, §5.1.3 et §5.1.4).
fn cookie_matches(c: &CookieData, https: bool, host: &str, path: &str) -> bool {
    let d = c.domain.trim_start_matches('.').to_ascii_lowercase();
    let domain = !d.is_empty() && (host == d || host.ends_with(&format!(".{d}")));
    let p = c.path.as_str();
    let path_ok = path == p
        || (path.starts_with(p) && (p.ends_with('/') || path[p.len()..].starts_with('/')));
    domain && path_ok && (https || !c.secure)
}

fn cookie_manager_methods() -> Vec<(usize, usize)> {
    vec![
        (0, cookies_create as *const () as usize),
        (1, cookies_copy as *const () as usize),
        (2, cookies_get as *const () as usize),
        (3, cookies_add_or_update as *const () as usize),
        (4, cookies_delete_one as *const () as usize),
        (5, cookies_delete_by_uri as *const () as usize),
        (6, cookies_delete_domain_path as *const () as usize),
        (7, cookies_delete_all as *const () as usize),
    ]
}
fn cookie_methods() -> Vec<(usize, usize)> {
    vec![
        (0, cookie_name as *const () as usize),
        (1, cookie_value as *const () as usize),
        (2, cookie_set_value as *const () as usize),
        (3, cookie_domain as *const () as usize),
        (4, cookie_path as *const () as usize),
        (5, cookie_expires as *const () as usize),
        (6, cookie_set_expires as *const () as usize),
        (7, cookie_http_only as *const () as usize),
        (8, cookie_set_http_only as *const () as usize),
        (9, cookie_same_site as *const () as usize),
        (10, cookie_set_same_site as *const () as usize),
        (11, cookie_secure as *const () as usize),
        (12, cookie_set_secure as *const () as usize),
        (13, cookie_is_session as *const () as usize),
    ]
}
fn cookie_list_methods() -> Vec<(usize, usize)> {
    vec![
        (0, cookie_list_count as *const () as usize),
        (1, cookie_list_at as *const () as usize),
    ]
}

/// ICoreWebView2_2::get_CookieManager : le gestionnaire du profil, c'est-à-
/// dire de l'environnement de la vue (#2637).
unsafe extern "win64" fn web_get_cookie_manager(this: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = new_com(
        Family::CookieManager,
        com(this).env.clone(),
        None,
        Args::default(),
    );
    S_OK
}

fn new_cookie(c: CookieData) -> usize {
    let obj = new_com(Family::Cookie, None, None, Args::default());
    unsafe { super::lock(&com(obj).cookies).push(c) };
    obj
}

/// Données d'un cookie créé par Winlux. Un objet d'une autre origine est
/// refusé : la documentation fait passer par CreateCookie ou CopyCookie.
unsafe fn cookie_of(obj: usize) -> Option<CookieData> {
    if obj == 0 || *(obj as *const *const usize) != vtable(Family::Cookie).as_ptr() {
        return None;
    }
    super::lock(&com(obj).cookies).first().cloned()
}

unsafe fn with_cookie<R>(this: usize, f: impl FnOnce(&mut CookieData) -> R) -> Option<R> {
    super::lock(&com(this).cookies).first_mut().map(f)
}

/// Applique `f` aux cookies de l'environnement du gestionnaire.
unsafe fn with_store(this: usize, f: impl FnOnce(&mut Vec<CookieData>)) -> i32 {
    match com(this).env.as_ref() {
        Some(e) => {
            f(&mut super::lock(&e.cookies));
            S_OK
        }
        None => E_FAIL,
    }
}

fn opt_wstr(p: *const u16) -> String {
    if p.is_null() {
        String::new()
    } else {
        wstr(p)
    }
}

unsafe extern "win64" fn cookies_create(
    _this: usize,
    name: *const u16,
    value: *const u16,
    domain: *const u16,
    path: *const u16,
    out: *mut usize,
) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    let name = opt_wstr(name);
    if !cookie_name_ok(&name) {
        return E_INVALIDARG;
    }
    let path = opt_wstr(path);
    *out = new_cookie(CookieData {
        name,
        value: opt_wstr(value),
        domain: opt_wstr(domain),
        path: if path.is_empty() {
            "/".to_string()
        } else {
            path
        },
        expires: -1.0,
        http_only: false,
        same_site: 1,
        secure: false,
    });
    S_OK
}
unsafe extern "win64" fn cookies_copy(_this: usize, cookie: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(c) = cookie_of(cookie) else {
        return E_INVALIDARG;
    };
    *out = new_cookie(c);
    S_OK
}
/// Cookies de l'environnement qui correspondent à `uri` ; vide : tous.
fn cookies_for(env: &Env, uri: &str) -> Option<Vec<CookieData>> {
    let all = super::lock(&env.cookies).clone();
    if uri.is_empty() {
        return Some(all);
    }
    let (https, host, path) = cookie_uri(uri)?;
    Some(
        all.into_iter()
            .filter(|c| cookie_matches(c, https, &host, &path))
            .collect(),
    )
}
/// GetCookies : rappel asynchrone (boucle de messages, comme les autres
/// rappels) avec S_OK et la liste.
unsafe extern "win64" fn cookies_get(this: usize, uri: *const u16, handler: usize) -> i32 {
    if handler == 0 {
        return E_INVALIDARG;
    }
    let Some(env) = com(this).env.clone() else {
        return E_FAIL;
    };
    let Some(found) = cookies_for(&env, &opt_wstr(uri)) else {
        return E_INVALIDARG;
    };
    let list = new_com(Family::CookieList, None, None, Args::default());
    *super::lock(&com(list).cookies) = found;
    add_ref(handler);
    post(
        env.dispatcher,
        Box::new(move || unsafe {
            invoke(handler, S_OK as usize, list);
            release(list);
            release(handler);
        }),
    );
    S_OK
}
/// AddOrUpdateCookie : un cookie sans domaine est refusé (documentation
/// publique). Même nom, domaine et chemin : le cookie est remplacé.
unsafe extern "win64" fn cookies_add_or_update(this: usize, cookie: usize) -> i32 {
    let Some(c) = cookie_of(cookie) else {
        return E_INVALIDARG;
    };
    if c.domain.trim_start_matches('.').is_empty() {
        return E_INVALIDARG;
    }
    with_store(this, |store| {
        match store.iter_mut().find(|o| o.same_key(&c)) {
            Some(o) => *o = c,
            None => store.push(c),
        }
    })
}
unsafe extern "win64" fn cookies_delete_one(this: usize, cookie: usize) -> i32 {
    let Some(c) = cookie_of(cookie) else {
        return E_INVALIDARG;
    };
    with_store(this, |store| store.retain(|o| !o.same_key(&c)))
}
/// DeleteCookies(name, uri) : les cookies de ce nom qui correspondent à
/// l'URI.
unsafe extern "win64" fn cookies_delete_by_uri(
    this: usize,
    name: *const u16,
    uri: *const u16,
) -> i32 {
    if name.is_null() || uri.is_null() {
        return E_INVALIDARG;
    }
    let name = wstr(name);
    let Some((https, host, path)) = cookie_uri(&wstr(uri)) else {
        return E_INVALIDARG;
    };
    with_store(this, |store| {
        store.retain(|c| !(c.name == name && cookie_matches(c, https, &host, &path)))
    })
}
/// DeleteCookiesWithDomainAndPath : la documentation ne dit pas ce que
/// vaut un domaine ou un chemin vide ; Winlux le lit comme « tous ».
unsafe extern "win64" fn cookies_delete_domain_path(
    this: usize,
    name: *const u16,
    domain: *const u16,
    path: *const u16,
) -> i32 {
    if name.is_null() {
        return E_INVALIDARG;
    }
    let name = wstr(name);
    let (domain, path) = (opt_wstr(domain), opt_wstr(path));
    with_store(this, |store| {
        store.retain(|c| {
            !(c.name == name
                && (domain.is_empty() || c.domain.eq_ignore_ascii_case(&domain))
                && (path.is_empty() || c.path == path))
        })
    })
}
unsafe extern "win64" fn cookies_delete_all(this: usize) -> i32 {
    with_store(this, |store| store.clear())
}

unsafe fn cookie_string(this: usize, out: *mut *mut u16, f: fn(&CookieData) -> &str) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    match with_cookie(this, |c| f(c).to_string()) {
        Some(s) => co_string(&s, out),
        None => E_FAIL,
    }
}
unsafe fn cookie_read<T: Copy>(this: usize, out: *mut T, f: fn(&CookieData) -> T) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    match with_cookie(this, |c| f(c)) {
        Some(v) => {
            *out = v;
            S_OK
        }
        None => E_FAIL,
    }
}
unsafe fn cookie_write(this: usize, f: impl FnOnce(&mut CookieData)) -> i32 {
    with_cookie(this, f).map_or(E_FAIL, |_| S_OK)
}
unsafe extern "win64" fn cookie_name(this: usize, out: *mut *mut u16) -> i32 {
    cookie_string(this, out, |c| &c.name)
}
unsafe extern "win64" fn cookie_value(this: usize, out: *mut *mut u16) -> i32 {
    cookie_string(this, out, |c| &c.value)
}
unsafe extern "win64" fn cookie_domain(this: usize, out: *mut *mut u16) -> i32 {
    cookie_string(this, out, |c| &c.domain)
}
unsafe extern "win64" fn cookie_path(this: usize, out: *mut *mut u16) -> i32 {
    cookie_string(this, out, |c| &c.path)
}
unsafe extern "win64" fn cookie_set_value(this: usize, value: *const u16) -> i32 {
    let v = opt_wstr(value);
    cookie_write(this, |c| c.value = v)
}
unsafe extern "win64" fn cookie_expires(this: usize, out: *mut f64) -> i32 {
    cookie_read(this, out, |c| c.expires)
}
/// put_Expires : NaN, l'infini et les négatifs autres que -1 sont refusés
/// (documentation publique).
unsafe extern "win64" fn cookie_set_expires(this: usize, expires: f64) -> i32 {
    if !expires.is_finite() || (expires < 0.0 && expires != -1.0) {
        return E_INVALIDARG;
    }
    cookie_write(this, |c| c.expires = expires)
}
unsafe extern "win64" fn cookie_http_only(this: usize, out: *mut i32) -> i32 {
    cookie_read(this, out, |c| c.http_only as i32)
}
unsafe extern "win64" fn cookie_set_http_only(this: usize, v: i32) -> i32 {
    cookie_write(this, |c| c.http_only = v != 0)
}
unsafe extern "win64" fn cookie_same_site(this: usize, out: *mut i32) -> i32 {
    cookie_read(this, out, |c| c.same_site)
}
unsafe extern "win64" fn cookie_set_same_site(this: usize, v: i32) -> i32 {
    if !(0..=2).contains(&v) {
        return E_INVALIDARG;
    }
    cookie_write(this, |c| c.same_site = v)
}
unsafe extern "win64" fn cookie_secure(this: usize, out: *mut i32) -> i32 {
    cookie_read(this, out, |c| c.secure as i32)
}
unsafe extern "win64" fn cookie_set_secure(this: usize, v: i32) -> i32 {
    cookie_write(this, |c| c.secure = v != 0)
}
unsafe extern "win64" fn cookie_is_session(this: usize, out: *mut i32) -> i32 {
    cookie_read(this, out, |c| (c.expires == -1.0) as i32)
}
unsafe extern "win64" fn cookie_list_count(this: usize, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&com(this).cookies).len() as u32;
    S_OK
}
unsafe extern "win64" fn cookie_list_at(this: usize, index: u32, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    let c = super::lock(&com(this).cookies).get(index as usize).cloned();
    match c {
        Some(c) => {
            *out = new_cookie(c);
            S_OK
        }
        None => {
            *out = 0;
            E_INVALIDARG
        }
    }
}

// --- ICoreWebView2ProcessInfoCollection / …ExtendedInfoCollection ---

fn process_collection_methods() -> Vec<(usize, usize)> {
    vec![
        (0, collection_count as *const () as usize),
        (1, collection_value_at as *const () as usize),
    ]
}
unsafe extern "win64" fn collection_count(_this: usize, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    S_OK
}
unsafe extern "win64" fn collection_value_at(_this: usize, _index: u32, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    E_INVALIDARG
}

/// ICoreWebView2Environment10::CreateCoreWebView2ControllerOptions : un
/// objet de réglages neuf (profil vide, navigation privée désactivée).
unsafe extern "win64" fn env_create_controller_options(this: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = new_com(
        Family::ControllerOptions,
        com(this).env.clone(),
        None,
        Args::default(),
    );
    S_OK
}

/// ICoreWebView2Environment10::CreateCoreWebView2ControllerWithOptions :
/// comme CreateCoreWebView2Controller. Les réglages (profil, navigation
/// privée, langue des scripts, couleur de fond) restent dans leur objet :
/// le moteur WebKitGTK de Winlux n'a qu'un profil par dossier de données,
/// et la couleur se règle ensuite par put_DefaultBackgroundColor.
unsafe extern "win64" fn env_create_controller_with_options(
    this: usize,
    parent: usize,
    _options: usize,
    handler: usize,
) -> i32 {
    env_create_controller(this, parent, handler)
}

// --- ICoreWebView2ControllerOptions (…3) ---

fn controller_options_methods() -> Vec<(usize, usize)> {
    vec![
        (0, opt_get_profile as *const () as usize),
        (1, opt_put_profile as *const () as usize),
        (2, opt_get_private as *const () as usize),
        (3, opt_put_private as *const () as usize),
        (4, opt_get_locale as *const () as usize),
        (5, opt_put_locale as *const () as usize),
        (6, opt_get_background as *const () as usize),
        (7, opt_put_background as *const () as usize),
    ]
}
unsafe extern "win64" fn opt_get_profile(this: usize, out: *mut *mut u16) -> i32 {
    let v = super::lock(&com(this).opts).profile.clone();
    co_string(&v, out)
}
unsafe extern "win64" fn opt_put_profile(this: usize, v: *const u16) -> i32 {
    super::lock(&com(this).opts).profile = wstr(v);
    S_OK
}
unsafe extern "win64" fn opt_get_private(this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(super::lock(&com(this).opts).private);
    S_OK
}
unsafe extern "win64" fn opt_put_private(this: usize, on: i32) -> i32 {
    super::lock(&com(this).opts).private = on != 0;
    S_OK
}
unsafe extern "win64" fn opt_get_locale(this: usize, out: *mut *mut u16) -> i32 {
    let v = super::lock(&com(this).opts).locale.clone();
    co_string(&v, out)
}
unsafe extern "win64" fn opt_put_locale(this: usize, v: *const u16) -> i32 {
    super::lock(&com(this).opts).locale = wstr(v);
    S_OK
}
unsafe extern "win64" fn opt_get_background(this: usize, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    // COREWEBVIEW2_COLOR : blanc opaque par défaut (documentation de
    // DefaultBackgroundColor).
    *out = super::lock(&com(this).opts)
        .background
        .unwrap_or(0xFFFF_FFFF);
    S_OK
}
unsafe extern "win64" fn opt_put_background(this: usize, color: u32) -> i32 {
    super::lock(&com(this).opts).background = Some(color);
    S_OK
}

unsafe extern "win64" fn env_browser_version(_this: usize, out: *mut *mut u16) -> i32 {
    co_string(ENGINE_VERSION, out)
}

unsafe extern "win64" fn env_create_controller(this: usize, parent: usize, handler: usize) -> i32 {
    let c = com(this);
    let Some(env) = c.env.clone() else {
        return E_FAIL;
    };
    if handler == 0 {
        return E_INVALIDARG;
    }
    add_ref(handler);
    match View::start(env.clone(), parent, handler) {
        Ok(()) => S_OK,
        Err(code) => {
            post(
                env.dispatcher,
                Box::new(move || unsafe {
                    invoke(handler, code as u32 as usize, 0);
                    release(handler);
                }),
            );
            S_OK
        }
    }
}

// ============================================================
//  Vue : un moteur winlux-webview par contrôleur
// ============================================================

#[derive(Default)]
struct ViewState {
    bounds: [i32; 4],
    visible: bool,
    zoom: f64,
    source: String,
    title: String,
    can_back: bool,
    can_forward: bool,
    script_enabled: bool,
    messages_enabled: bool,
    devtools: bool,
    context_menus: bool,
    user_agent: String,
    background: u32,
    /// Hôtes virtuels → dossiers (SetVirtualHostNameToFolderMapping).
    hosts: Vec<(String, String)>,
    /// ICoreWebView2Controller3 (#3231) : échelle de rendu, suivi de
    /// l'échelle de l'écran, et unité de Bounds (0 pixels bruts,
    /// 1 pixels logiques multipliés par l'échelle).
    raster: f64,
    detect_scale: bool,
    bounds_mode: u32,
    /// ICoreWebView2Controller4 (#3237) : dépôt venu d'une autre
    /// application, permis par défaut.
    external_drop: bool,
}

struct View {
    env: Arc<Env>,
    parent: AtomicUsize,
    input: Mutex<Option<std::process::ChildStdin>>,
    child: Mutex<Option<std::process::Child>>,
    state: Mutex<ViewState>,
    /// Gestionnaires : (événement, jeton, gestionnaire de l'appli).
    handlers: Mutex<Vec<(&'static str, i64, usize)>>,
    pending_exec: Mutex<HashMap<u64, usize>>,
    next_exec: AtomicU64,
    /// Rappel « contrôleur créé », en attente de `ready`.
    pending_create: AtomicUsize,
    controller: AtomicUsize,
    webview: AtomicUsize,
    settings: AtomicUsize,
    closed: AtomicBool,
    pid: AtomicU32,
    /// Lignes envoyées au moteur, gardées pour les tests.
    #[cfg(test)]
    sent: Mutex<Vec<String>>,
}

static TOKENS: AtomicI64 = AtomicI64::new(1);

impl View {
    fn start(env: Arc<Env>, parent: usize, handler: usize) -> Result<(), i32> {
        if !helper_available() {
            crate::log_warn!("webview2", "moteur web absent (winlux-webview introuvable)");
            return Err(E_ENGINE_MISSING);
        }
        let mut rect = super::gui::Rect::default();
        unsafe { super::user32::get_client_rect(parent, &mut rect) };
        let bounds = [rect.left, rect.top, rect.right, rect.bottom];
        let cmd = helper_command();
        let mut command = std::process::Command::new(&cmd[0]);
        command
            .args(&cmd[1..])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .env_remove(crate::dlls::inherit::ENV)
            .env_remove(crate::dlls::handle_broker::ENV);
        if !env.language.is_empty() {
            command.env("WINLUX_WEBVIEW_LANG", &env.language);
        }
        if !env.user_data.is_empty() {
            command.env("WINLUX_WEBVIEW_DATA", &env.user_data);
        }
        let mut child = command.spawn().map_err(|e| {
            crate::log_warn!("webview2", "lancement du moteur web impossible : {e}");
            E_ENGINE_MISSING
        })?;
        let input = child.stdin.take();
        let output = child.stdout.take().ok_or(E_FAIL)?;
        let view = Arc::new(View {
            env: env.clone(),
            parent: AtomicUsize::new(parent),
            input: Mutex::new(input),
            pid: AtomicU32::new(child.id()),
            child: Mutex::new(Some(child)),
            state: Mutex::new(ViewState {
                bounds,
                visible: true,
                zoom: 1.0,
                script_enabled: true,
                messages_enabled: true,
                devtools: true,
                context_menus: true,
                background: 0xFFFF_FFFF,
                raster: monitor_scale(),
                detect_scale: true,
                external_drop: true,
                ..Default::default()
            }),
            handlers: Mutex::new(Vec::new()),
            pending_exec: Mutex::new(HashMap::new()),
            next_exec: AtomicU64::new(1),
            pending_create: AtomicUsize::new(handler),
            controller: AtomicUsize::new(0),
            webview: AtomicUsize::new(0),
            settings: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            #[cfg(test)]
            sent: Mutex::new(Vec::new()),
        });
        let xid = super::gui::native_window(parent).unwrap_or(0);
        view.send(&format!(
            "{{\"op\":\"create\",\"parent\":{xid},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"visible\":true}}",
            bounds[0],
            bounds[1],
            bounds[2] - bounds[0],
            bounds[3] - bounds[1]
        ));
        let reader = view.clone();
        std::thread::Builder::new()
            .name("winlux-webview".into())
            .spawn(move || reader.read_events(output))
            .map_err(|_| E_FAIL)?;
        Ok(())
    }

    fn send(&self, line: &str) {
        #[cfg(test)]
        super::lock(&self.sent).push(line.to_string());
        if let Some(i) = super::lock(&self.input).as_mut() {
            let _ = i.write_all(line.as_bytes());
            let _ = i.write_all(b"\n");
            let _ = i.flush();
        }
    }

    fn send_bounds(&self) {
        self.follow_monitor_scale();
        let s = super::lock(&self.state);
        let b = physical_bounds(s.bounds, s.bounds_mode, s.raster);
        drop(s);
        self.send(&format!(
            "{{\"op\":\"bounds\",\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}",
            b[0],
            b[1],
            (b[2] - b[0]).max(0),
            (b[3] - b[1]).max(0)
        ));
    }

    /// Zoom donné au moteur : ZoomFactor de l'application multiplié par
    /// l'échelle de rendu (#3231).
    fn send_zoom(&self) {
        let s = super::lock(&self.state);
        let zoom = s.zoom * s.raster;
        drop(s);
        self.send(&format!("{{\"op\":\"settings\",\"zoom\":{zoom}}}"));
    }

    /// ShouldDetectMonitorScaleChanges (#3231) : quand il est vrai et que
    /// l'échelle de l'écran a changé, RasterizationScale la suit et
    /// RasterizationScaleChanged est levé. L'échelle de l'écran est relue à
    /// chaque changement de taille ou de place de la vue, puisque c'est ce
    /// que fait l'hôte quand sa fenêtre change d'écran (inférence nommée :
    /// Winlux ne signale pas encore de changement d'écran).
    fn follow_monitor_scale(&self) {
        let scale = monitor_scale();
        let mut s = super::lock(&self.state);
        if !s.detect_scale || s.raster == scale {
            return;
        }
        s.raster = scale;
        drop(s);
        self.send_zoom();
        self.fire_controller("raster");
    }

    /// Lève un événement du contrôleur : l'expéditeur est le contrôleur,
    /// l'argument est nul (gestionnaire « (sender, IUnknown* args) »).
    fn fire_controller(&self, event: &str) {
        let list: Vec<usize> = super::lock(&self.handlers)
            .iter()
            .filter(|(e, _, _)| *e == event)
            .map(|(_, _, h)| *h)
            .collect();
        let sender = self.controller.load(Ordering::SeqCst);
        for h in list {
            unsafe { invoke(h, sender, 0) };
        }
    }

    fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }
        self.send("{\"op\":\"close\"}");
        *super::lock(&self.input) = None;
        if let Some(mut c) = super::lock(&self.child).take() {
            std::thread::spawn(move || {
                for _ in 0..30 {
                    if matches!(c.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = c.kill();
                let _ = c.wait();
            });
        }
    }

    fn read_events(self: Arc<Self>, output: std::process::ChildStdout) {
        for line in std::io::BufReader::new(output).lines() {
            let Ok(line) = line else { break };
            let Some(ev) = parse_flat(&line) else {
                continue;
            };
            let view = self.clone();
            post(self.env.dispatcher, Box::new(move || view.on_event(ev)));
        }
        // Moteur parti : un contrôleur jamais prêt échoue.
        let view = self.clone();
        post(
            self.env.dispatcher,
            Box::new(move || {
                let h = view.pending_create.swap(0, Ordering::SeqCst);
                if h != 0 {
                    unsafe {
                        invoke(h, E_ENGINE_MISSING as u32 as usize, 0);
                        release(h);
                    }
                }
            }),
        );
    }

    /// Déclenche les gestionnaires de `event` (sur le fil de l'appli).
    fn fire(&self, event: &str, args: usize) {
        let list: Vec<usize> = super::lock(&self.handlers)
            .iter()
            .filter(|(e, _, _)| *e == event)
            .map(|(_, _, h)| *h)
            .collect();
        let sender = self.webview.load(Ordering::SeqCst);
        for h in list {
            unsafe { invoke(h, sender, args) };
        }
    }

    fn fire_args(self: &Arc<Self>, event: &str, family: Family, args: Args) {
        let obj = new_com(family, None, Some(self.clone()), args);
        self.fire(event, obj);
        unsafe { release(obj) };
    }

    fn on_event(self: Arc<Self>, ev: HashMap<String, Val>) {
        let kind = get_str(&ev, "ev").unwrap_or_default();
        let nav = get_num(&ev, "nav") as u64;
        match kind.as_str() {
            "ready" => {
                let ctrl = new_com(
                    Family::Controller,
                    Some(self.env.clone()),
                    Some(self.clone()),
                    Args::default(),
                );
                let web = new_com(
                    Family::WebView,
                    Some(self.env.clone()),
                    Some(self.clone()),
                    Args::default(),
                );
                let settings = new_com(Family::Settings, None, Some(self.clone()), Args::default());
                self.controller.store(ctrl, Ordering::SeqCst);
                self.webview.store(web, Ordering::SeqCst);
                self.settings.store(settings, Ordering::SeqCst);
                engine_user_agent(
                    &mut super::lock(&self.state),
                    get_str(&ev, "user_agent").unwrap_or_default(),
                );
                let h = self.pending_create.swap(0, Ordering::SeqCst);
                crate::trace!("WebView2 : moteur prêt (fenêtre X {})", get_num(&ev, "xid"));
                if h != 0 {
                    unsafe {
                        invoke(h, S_OK as usize, ctrl);
                        release(h);
                        // Le contrôleur reste à l'application (sa référence).
                    }
                } else {
                    unsafe { release(ctrl) };
                }
            }
            "error" => {
                crate::log_warn!(
                    "webview2",
                    "moteur web : {}",
                    get_str(&ev, "code").unwrap_or_default()
                );
            }
            "nav_starting" => {
                let uri = self.public_uri(&get_str(&ev, "uri").unwrap_or_default());
                let headers =
                    super::webview2_entetes::parse(&get_str(&ev, "headers").unwrap_or_default());
                // Sans « kind » (moteur ancien) : nouveau document (2).
                let nav_kind = if ev.contains_key("kind") {
                    get_num(&ev, "kind") as i32
                } else {
                    2
                };
                self.fire_args(
                    "NavigationStarting",
                    Family::NavStarting,
                    Args {
                        uri,
                        nav,
                        headers,
                        nav_kind,
                        ..Default::default()
                    },
                );
            }
            "content_loading" => self.fire_args(
                "ContentLoading",
                Family::ContentLoading,
                Args {
                    nav,
                    ..Default::default()
                },
            ),
            "source" => {
                let uri = self.public_uri(&get_str(&ev, "uri").unwrap_or_default());
                let changed = {
                    let mut s = super::lock(&self.state);
                    let changed = s.source != uri;
                    s.source = uri;
                    changed
                };
                if changed {
                    self.fire_args(
                        "SourceChanged",
                        Family::SourceChanged,
                        Args {
                            ok: true,
                            ..Default::default()
                        },
                    );
                }
            }
            "history" => {
                {
                    let mut s = super::lock(&self.state);
                    s.can_back = get_bool(&ev, "back");
                    s.can_forward = get_bool(&ev, "forward");
                }
                self.fire("HistoryChanged", 0);
            }
            "nav_completed" => self.fire_args(
                "NavigationCompleted",
                Family::NavCompleted,
                Args {
                    nav,
                    ok: get_bool(&ev, "ok"),
                    status: web_error_status(&ev),
                    http_status: get_num(&ev, "status") as i32,
                    ..Default::default()
                },
            ),
            "title" => {
                super::lock(&self.state).title = get_str(&ev, "title").unwrap_or_default();
                self.fire("DocumentTitleChanged", 0);
            }
            "message" => {
                if !super::lock(&self.state).messages_enabled {
                    return;
                }
                let source = self.public_uri(&get_str(&ev, "source").unwrap_or_default());
                self.fire_args(
                    "WebMessageReceived",
                    Family::Message,
                    Args {
                        uri: source,
                        json: get_str(&ev, "json").unwrap_or_else(|| "null".into()),
                        string: get_str(&ev, "string"),
                        ..Default::default()
                    },
                );
            }
            "exec_result" => {
                let id = get_num(&ev, "id") as u64;
                if let Some(h) = super::lock(&self.pending_exec).remove(&id) {
                    let json = get_str(&ev, "json").unwrap_or_else(|| "null".into());
                    let w: Vec<u16> = json.encode_utf16().chain(std::iter::once(0)).collect();
                    unsafe {
                        invoke(h, S_OK as usize, w.as_ptr() as usize);
                        release(h);
                    }
                }
            }
            _ => {}
        }
    }

    /// Adresse vue par l'application : l'hôte virtuel reprend sa forme
    /// https:// (le moteur le sert sous winlux-local://).
    fn public_uri(&self, uri: &str) -> String {
        match uri.strip_prefix("winlux-local://") {
            Some(rest) => format!("https://{rest}"),
            None => uri.to_string(),
        }
    }

    fn add_handler(&self, event: &'static str, handler: usize, token: *mut i64) -> i32 {
        if handler == 0 {
            return E_INVALIDARG;
        }
        unsafe { add_ref(handler) };
        let t = TOKENS.fetch_add(1, Ordering::Relaxed);
        super::lock(&self.handlers).push((event, t, handler));
        if !token.is_null() {
            unsafe { *token = t };
        }
        S_OK
    }

    fn remove_handler(&self, token: i64) -> i32 {
        let mut list = super::lock(&self.handlers);
        if let Some(i) = list.iter().position(|(_, t, _)| *t == token) {
            let (_, _, h) = list.remove(i);
            drop(list);
            unsafe { release(h) };
        }
        S_OK
    }
}

unsafe fn view_of<'a>(this: usize) -> Option<&'a Arc<View>> {
    com(this).view.as_ref()
}

unsafe extern "win64" fn add_ignored(_this: usize, _handler: usize, token: *mut i64) -> i32 {
    if !token.is_null() {
        *token = TOKENS.fetch_add(1, Ordering::Relaxed);
    }
    S_OK
}
unsafe extern "win64" fn remove_ignored(_this: usize, _token: i64) -> i32 {
    S_OK
}
unsafe extern "win64" fn ok0(_this: usize) -> i32 {
    S_OK
}
unsafe extern "win64" fn ok1(_this: usize, _a: usize) -> i32 {
    S_OK
}
unsafe extern "win64" fn ok2(_this: usize, _a: usize, _b: usize) -> i32 {
    S_OK
}
unsafe extern "win64" fn get_false(_this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    S_OK
}

// ============================================================
//  ICoreWebView2Controller
// ============================================================

fn controller_methods() -> Vec<(usize, usize)> {
    vec![
        (0, ctrl_get_visible as *const () as usize),
        (1, ctrl_put_visible as *const () as usize),
        (2, ctrl_get_bounds as *const () as usize),
        (3, ctrl_put_bounds as *const () as usize),
        (4, ctrl_get_zoom as *const () as usize),
        (5, ctrl_put_zoom as *const () as usize),
        (6, add_ignored as *const () as usize),
        (7, remove_ignored as *const () as usize),
        (8, ctrl_set_bounds_zoom as *const () as usize),
        (9, ok1 as *const () as usize),
        (10, add_ignored as *const () as usize),
        (11, remove_ignored as *const () as usize),
        (12, add_ignored as *const () as usize),
        (13, remove_ignored as *const () as usize),
        (14, add_ignored as *const () as usize),
        (15, remove_ignored as *const () as usize),
        (16, add_ignored as *const () as usize),
        (17, remove_ignored as *const () as usize),
        (18, ctrl_get_parent as *const () as usize),
        (19, ctrl_put_parent as *const () as usize),
        (20, ok0 as *const () as usize),
        (21, ctrl_close as *const () as usize),
        (22, ctrl_core_webview as *const () as usize),
        // ICoreWebView2Controller2 : couleur de fond.
        (23, ctrl_get_background as *const () as usize),
        (24, ctrl_put_background as *const () as usize),
        // ICoreWebView2Controller3 (#3231).
        (25, ctrl_get_raster as *const () as usize),
        (26, ctrl_put_raster as *const () as usize),
        (27, ctrl_get_detect as *const () as usize),
        (28, ctrl_put_detect as *const () as usize),
        (29, ctrl_add_raster_changed as *const () as usize),
        (30, ctrl_remove_handler as *const () as usize),
        (31, ctrl_get_bounds_mode as *const () as usize),
        (32, ctrl_put_bounds_mode as *const () as usize),
        // ICoreWebView2Controller4 (#3237).
        (33, ctrl_get_external_drop as *const () as usize),
        (34, ctrl_put_external_drop as *const () as usize),
    ]
}

unsafe extern "win64" fn ctrl_get_external_drop(this: usize, out: *mut i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(super::lock(&v.state).external_drop);
    S_OK
}
/// put_AllowExternalDrop : le moteur refuse ou accepte le dépôt d'un objet
/// glissé depuis une autre application.
unsafe extern "win64" fn ctrl_put_external_drop(this: usize, on: i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    super::lock(&v.state).external_drop = on != 0;
    v.send(&format!(
        "{{\"op\":\"settings\",\"external_drop\":{}}}",
        on != 0
    ));
    S_OK
}

/// Échelle de l'écran : PPP du système rapportés à 96.
fn monitor_scale() -> f64 {
    f64::from(unsafe { super::win32_basics::get_dpi_for_system() }) / 96.0
}

/// Bounds donnés au moteur, en pixels de l'écran (#3231) : tels quels en
/// COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS (0) ; en
/// USE_RASTERIZATION_SCALE (1), « Logical size * rasterization scale = Raw
/// Pixel size » (WebView2.idl), la place comprise.
fn physical_bounds(b: [i32; 4], mode: u32, scale: f64) -> [i32; 4] {
    if mode != 1 {
        return b;
    }
    b.map(|x| (f64::from(x) * scale).round() as i32)
}

unsafe extern "win64" fn ctrl_get_raster(this: usize, out: *mut f64) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&v.state).raster;
    S_OK
}
/// put_RasterizationScale : une échelle nulle, négative ou non finie est
/// refusée (E_INVALIDARG, inférence nommée : l'IDL ne dit rien de ces
/// valeurs). Le contenu est rendu à cette échelle par le zoom du moteur ; en
/// USE_RASTERIZATION_SCALE, la taille en pixels suit (taille logique
/// gardée).
unsafe extern "win64" fn ctrl_put_raster(this: usize, scale: f64) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if !scale.is_finite() || scale <= 0.0 {
        return E_INVALIDARG;
    }
    let mode = {
        let mut s = super::lock(&v.state);
        s.raster = scale;
        s.bounds_mode
    };
    v.send_zoom();
    if mode == 1 {
        v.send_bounds();
    }
    S_OK
}
unsafe extern "win64" fn ctrl_get_detect(this: usize, out: *mut i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(super::lock(&v.state).detect_scale);
    S_OK
}
unsafe extern "win64" fn ctrl_put_detect(this: usize, on: i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    super::lock(&v.state).detect_scale = on != 0;
    if on != 0 {
        v.follow_monitor_scale();
    }
    S_OK
}
unsafe extern "win64" fn ctrl_add_raster_changed(
    this: usize,
    handler: usize,
    token: *mut i64,
) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.add_handler("raster", handler, token)
}
unsafe extern "win64" fn ctrl_remove_handler(this: usize, token: i64) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.remove_handler(token)
}
unsafe extern "win64" fn ctrl_get_bounds_mode(this: usize, out: *mut u32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&v.state).bounds_mode;
    S_OK
}
/// put_BoundsMode : hors de l'énumération COREWEBVIEW2_BOUNDS_MODE (0, 1),
/// E_INVALIDARG. Les Bounds déjà posés sont redonnés au moteur dans la
/// nouvelle unité.
unsafe extern "win64" fn ctrl_put_bounds_mode(this: usize, mode: u32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if mode > 1 {
        return E_INVALIDARG;
    }
    super::lock(&v.state).bounds_mode = mode;
    v.send_bounds();
    S_OK
}

unsafe extern "win64" fn ctrl_get_visible(this: usize, out: *mut i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(super::lock(&v.state).visible);
    S_OK
}
unsafe extern "win64" fn ctrl_put_visible(this: usize, on: i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    super::lock(&v.state).visible = on != 0;
    v.send(&format!("{{\"op\":\"visible\",\"on\":{}}}", on != 0));
    S_OK
}
unsafe extern "win64" fn ctrl_get_bounds(this: usize, out: *mut [i32; 4]) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&v.state).bounds;
    S_OK
}
/// put_Bounds(RECT) : un RECT de 16 octets passe par adresse en x64.
unsafe extern "win64" fn ctrl_put_bounds(this: usize, rect: *const [i32; 4]) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if rect.is_null() {
        return E_INVALIDARG;
    }
    super::lock(&v.state).bounds = std::ptr::read_unaligned(rect);
    v.send_bounds();
    S_OK
}
unsafe extern "win64" fn ctrl_get_zoom(this: usize, out: *mut f64) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&v.state).zoom;
    S_OK
}
unsafe extern "win64" fn ctrl_put_zoom(this: usize, zoom: f64) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    super::lock(&v.state).zoom = zoom;
    v.send_zoom();
    S_OK
}
unsafe extern "win64" fn ctrl_set_bounds_zoom(
    this: usize,
    rect: *const [i32; 4],
    zoom: f64,
) -> i32 {
    ctrl_put_bounds(this, rect);
    ctrl_put_zoom(this, zoom)
}
unsafe extern "win64" fn ctrl_get_parent(this: usize, out: *mut usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = v.parent.load(Ordering::SeqCst);
    S_OK
}
unsafe extern "win64" fn ctrl_put_parent(this: usize, parent: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.parent.store(parent, Ordering::SeqCst);
    let xid = super::gui::native_window(parent).unwrap_or(0);
    v.send(&format!("{{\"op\":\"reparent\",\"parent\":{xid}}}"));
    v.send_bounds();
    S_OK
}
unsafe extern "win64" fn ctrl_close(this: usize) -> i32 {
    if let Some(v) = view_of(this) {
        v.close();
    }
    S_OK
}
unsafe extern "win64" fn ctrl_core_webview(this: usize, out: *mut usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    if v.closed.load(Ordering::SeqCst) {
        *out = 0;
        return E_CLOSED;
    }
    let w = v.webview.load(Ordering::SeqCst);
    add_ref(w);
    *out = w;
    S_OK
}
unsafe extern "win64" fn ctrl_get_background(this: usize, out: *mut u32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&v.state).background;
    S_OK
}
/// put_DefaultBackgroundColor(COREWEBVIEW2_COLOR {A,R,G,B}) : 4 octets, par valeur.
unsafe extern "win64" fn ctrl_put_background(this: usize, color: u32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    super::lock(&v.state).background = color;
    let [a, r, g, b] = color.to_le_bytes();
    v.send(&format!(
        "{{\"op\":\"background\",\"a\":{a},\"r\":{r},\"g\":{g},\"b\":{b}}}"
    ));
    S_OK
}

// ============================================================
//  ICoreWebView2 (…_27)
// ============================================================

fn webview_methods() -> Vec<(usize, usize)> {
    let mut m = vec![
        (0, web_settings as *const () as usize),
        (1, web_source as *const () as usize),
        (2, web_navigate as *const () as usize),
        (3, web_navigate_to_string as *const () as usize),
        (4, add_navigation_starting as *const () as usize),
        (5, web_remove as *const () as usize),
        (6, add_content_loading as *const () as usize),
        (7, web_remove as *const () as usize),
        (8, add_source_changed as *const () as usize),
        (9, web_remove as *const () as usize),
        (10, add_history_changed as *const () as usize),
        (11, web_remove as *const () as usize),
        (12, add_navigation_completed as *const () as usize),
        (13, web_remove as *const () as usize),
        (24, web_add_script as *const () as usize),
        (25, ok1 as *const () as usize),
        (26, web_execute_script as *const () as usize),
        (28, web_reload as *const () as usize),
        (29, web_post_json as *const () as usize),
        (30, web_post_string as *const () as usize),
        (31, add_web_message as *const () as usize),
        (32, web_remove as *const () as usize),
        (34, web_process_id as *const () as usize),
        (35, web_can_go_back as *const () as usize),
        (36, web_can_go_forward as *const () as usize),
        (37, web_go_back as *const () as usize),
        (38, web_go_forward as *const () as usize),
        (40, web_stop as *const () as usize),
        (43, add_title_changed as *const () as usize),
        (44, web_remove as *const () as usize),
        (45, web_title as *const () as usize),
        (46, web_add_host_object as *const () as usize),
        (47, web_remove_host_object as *const () as usize),
        (48, ok0 as *const () as usize),
        (51, get_false as *const () as usize),
        (54, ok2 as *const () as usize),
        (55, ok2 as *const () as usize),
    ];
    // ICoreWebView2_13 : Profile (#2614).
    m.push((102, web_get_profile as *const () as usize));
    // ICoreWebView2_2 : CookieManager (#2637).
    m.push((63, web_get_cookie_manager as *const () as usize));
    // ICoreWebView2 : canal DevTools (#2643).
    m.push((33, web_call_cdp as *const () as usize));
    m.push((39, web_cdp_receiver as *const () as usize));
    // ICoreWebView2_19 : MemoryUsageTargetLevel (#2613).
    m.push((116, web_get_memory_level as *const () as usize));
    m.push((117, web_put_memory_level as *const () as usize));
    // ICoreWebView2_20 : FrameId (#2641).
    m.push((118, web_frame_id as *const () as usize));
    // ICoreWebView2_22 : filtres avec types de source (#2635).
    m.push((120, web_add_filter_kinds as *const () as usize));
    m.push((121, web_remove_filter_kinds as *const () as usize));
    // Événements acceptés mais jamais déclenchés (cadres, dialogues,
    // autorisations, nouvelles fenêtres, requêtes, fermeture…).
    for (add, remove) in [
        (14, 15),
        (16, 17),
        (18, 19),
        (20, 21),
        (22, 23),
        (41, 42),
        (49, 50),
        (52, 53),
        (56, 57),
    ] {
        m.push((add, add_ignored as *const () as usize));
        m.push((remove, remove_ignored as *const () as usize));
    }
    // ICoreWebView2_2 : DOMContentLoaded (accepté), Environment.
    let base2 = 58;
    m.push((base2, add_ignored as *const () as usize));
    m.push((base2 + 1, remove_ignored as *const () as usize));
    m.push((base2 + 3, add_ignored as *const () as usize));
    m.push((base2 + 4, remove_ignored as *const () as usize));
    m.push((base2 + 6, web_environment as *const () as usize));
    // ICoreWebView2_3 : hôtes virtuels.
    let base3 = base2 + 7;
    m.push((base3 + 2, get_false as *const () as usize));
    m.push((base3 + 3, web_map_host as *const () as usize));
    m.push((base3 + 4, web_unmap_host as *const () as usize));
    m
}

unsafe extern "win64" fn web_settings(this: usize, out: *mut usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    let s = v.settings.load(Ordering::SeqCst);
    add_ref(s);
    *out = s;
    S_OK
}
unsafe extern "win64" fn web_source(this: usize, out: *mut *mut u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let s = super::lock(&v.state).source.clone();
    co_string(if s.is_empty() { "about:blank" } else { &s }, out)
}
unsafe extern "win64" fn web_navigate(this: usize, uri: *const u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let uri = wstr(uri);
    if uri.is_empty() {
        return E_INVALIDARG;
    }
    v.send(&format!(
        "{{\"op\":\"navigate\",\"uri\":{}}}",
        json_escape(&uri)
    ));
    S_OK
}
unsafe extern "win64" fn web_navigate_to_string(this: usize, html: *const u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.send(&format!(
        "{{\"op\":\"html\",\"html\":{}}}",
        json_escape(&wstr(html))
    ));
    S_OK
}
unsafe extern "win64" fn web_remove(this: usize, token: i64) -> i32 {
    match view_of(this) {
        Some(v) => v.remove_handler(token),
        None => S_OK,
    }
}
macro_rules! adder {
    ($name:ident, $event:literal) => {
        unsafe extern "win64" fn $name(this: usize, handler: usize, token: *mut i64) -> i32 {
            match view_of(this) {
                Some(v) => v.add_handler($event, handler, token),
                None => E_FAIL,
            }
        }
    };
}
adder!(add_navigation_starting, "NavigationStarting");
adder!(add_content_loading, "ContentLoading");
adder!(add_source_changed, "SourceChanged");
adder!(add_history_changed, "HistoryChanged");
adder!(add_navigation_completed, "NavigationCompleted");
adder!(add_web_message, "WebMessageReceived");
adder!(add_title_changed, "DocumentTitleChanged");

unsafe extern "win64" fn web_add_script(this: usize, js: *const u16, handler: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.send(&format!(
        "{{\"op\":\"script_doc\",\"js\":{}}}",
        json_escape(&wstr(js))
    ));
    if handler != 0 {
        add_ref(handler);
        let id = format!("winlux-script-{}", TOKENS.fetch_add(1, Ordering::Relaxed));
        post(
            v.env.dispatcher,
            Box::new(move || unsafe {
                let w: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                invoke(handler, S_OK as usize, w.as_ptr() as usize);
                release(handler);
            }),
        );
    }
    S_OK
}
unsafe extern "win64" fn web_execute_script(this: usize, js: *const u16, handler: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let id = v.next_exec.fetch_add(1, Ordering::Relaxed);
    if handler != 0 {
        add_ref(handler);
        super::lock(&v.pending_exec).insert(id, handler);
    }
    v.send(&format!(
        "{{\"op\":\"exec\",\"id\":{id},\"js\":{}}}",
        json_escape(&wstr(js))
    ));
    S_OK
}
unsafe extern "win64" fn web_reload(this: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.send("{\"op\":\"reload\"}");
    S_OK
}
unsafe extern "win64" fn web_stop(this: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.send("{\"op\":\"stop\"}");
    S_OK
}
unsafe extern "win64" fn web_go_back(this: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.send("{\"op\":\"back\"}");
    S_OK
}
unsafe extern "win64" fn web_go_forward(this: usize) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    v.send("{\"op\":\"forward\"}");
    S_OK
}
unsafe extern "win64" fn web_post_json(this: usize, json: *const u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let text = wstr(json);
    if text.trim().is_empty() {
        return E_INVALIDARG;
    }
    v.send(&format!(
        "{{\"op\":\"post\",\"json\":{}}}",
        json_escape(&text)
    ));
    S_OK
}
unsafe extern "win64" fn web_post_string(this: usize, s: *const u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let as_json = json_escape(&wstr(s));
    v.send(&format!(
        "{{\"op\":\"post\",\"json\":{}}}",
        json_escape(&as_json)
    ));
    S_OK
}
unsafe extern "win64" fn web_process_id(this: usize, out: *mut u32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = v.pid.load(Ordering::SeqCst);
    S_OK
}
unsafe extern "win64" fn web_can_go_back(this: usize, out: *mut i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(super::lock(&v.state).can_back);
    S_OK
}
unsafe extern "win64" fn web_can_go_forward(this: usize, out: *mut i32) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(super::lock(&v.state).can_forward);
    S_OK
}
/// Objet hôte retenu par une vue (#2596) : le VARIANT de l'application,
/// copié avec sa propre référence (interface AddRef, BSTR et tableau
/// dupliqués), libéré au remplacement, au retrait ou avec la vue.
struct HostObject {
    name: String,
    vt: u16,
    data: usize,
}

const VT_DECIMAL: u16 = 14;
const VT_DISPATCH: u16 = 9;
const VT_UNKNOWN: u16 = 13;
const VT_BSTR: u16 = 8;
const VT_RECORD: u16 = 36;
const VT_ARRAY: u16 = 0x2000;
const VT_BYREF: u16 = 0x4000;
/// {00020400-0000-0000-C000-000000000046}
const IID_IDISPATCH_BYTES: [u8; 16] = [
    0x00, 0x04, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

impl Drop for HostObject {
    fn drop(&mut self) {
        unsafe {
            if self.vt & VT_ARRAY != 0 {
                super::oleaut32::safe_array_destroy(self.data);
            } else if self.vt == VT_DISPATCH {
                release(self.data);
            } else if self.vt == VT_BSTR {
                super::oleaut32::sys_free_string(self.data as *mut u16);
            }
        }
    }
}

/// Copie le VARIANT `v` avec sa propre référence. Types refusés par la
/// documentation publique (IUnknown générique, VT_DECIMAL, VT_RECORD,
/// tableaux par référence) : None.
unsafe fn host_object(name: String, v: *const u8) -> Option<HostObject> {
    let vt = *(v as *const u16);
    let data = *(v.add(8) as *const usize);
    if vt & VT_BYREF != 0 || vt == VT_DECIMAL || vt & !VT_ARRAY == VT_RECORD {
        return None;
    }
    if vt & VT_ARRAY != 0 {
        let mut copy = 0usize;
        if data == 0 || super::oleaut32::safe_array_copy(data, &mut copy) != S_OK {
            return None;
        }
        return Some(HostObject {
            name,
            vt,
            data: copy,
        });
    }
    match vt {
        VT_DISPATCH => {
            add_ref(data);
            Some(HostObject { name, vt, data })
        }
        // Un IUnknown qui implémente IDispatch est traité comme IDispatch.
        VT_UNKNOWN => {
            if data == 0 {
                return None;
            }
            let qi: extern "win64" fn(usize, *const u8, *mut usize) -> i32 =
                std::mem::transmute(**(data as *const *const usize));
            let mut disp = 0usize;
            (qi(data, IID_IDISPATCH_BYTES.as_ptr(), &mut disp) == S_OK && disp != 0).then_some(
                HostObject {
                    name,
                    vt: VT_DISPATCH,
                    data: disp,
                },
            )
        }
        VT_BSTR => {
            let copy = if data == 0 {
                0
            } else {
                super::oleaut32::sys_alloc_string(data as *const u16) as usize
            };
            Some(HostObject {
                name,
                vt,
                data: copy,
            })
        }
        _ => Some(HostObject { name, vt, data }),
    }
}

/// ICoreWebView2::AddHostObjectToScript (#2596). Un même nom remplace
/// l'objet précédent. Le pont vers `chrome.webview.hostObjects` (appels
/// IDispatch depuis le script) n'est pas encore là.
unsafe extern "win64" fn web_add_host_object(
    this: usize,
    name: *const u16,
    object: *const u8,
) -> i32 {
    if name.is_null() || object.is_null() {
        return E_INVALIDARG;
    }
    let name = wstr(name);
    if name.is_empty() {
        return E_INVALIDARG;
    }
    let Some(obj) = host_object(name, object) else {
        return E_INVALIDARG;
    };
    let mut hosts = super::lock(&com(this).hosts);
    // L'ancien objet est libéré hors du verrou.
    let old = hosts
        .iter()
        .position(|h| h.name == obj.name)
        .map(|i| hosts.remove(i));
    hosts.push(obj);
    drop(hosts);
    drop(old);
    S_OK
}

/// ICoreWebView2::RemoveHostObjectFromScript (#2596). Un nom inconnu ne
/// change rien (la documentation publique ne dit pas ce qu'il rend).
unsafe extern "win64" fn web_remove_host_object(this: usize, name: *const u16) -> i32 {
    if name.is_null() {
        return E_INVALIDARG;
    }
    let name = wstr(name);
    let mut hosts = super::lock(&com(this).hosts);
    let old = hosts
        .iter()
        .position(|h| h.name == name)
        .map(|i| hosts.remove(i));
    drop(hosts);
    drop(old);
    S_OK
}

/// Résultat JSON d'une commande du protocole Chrome DevTools que Winlux
/// sait servir sans canal DevTools vers WebKitGTK (#2643), ou None.
/// `target` : (identifiant, titre, URL) de la page de la vue.
fn cdp_result(method: &str, target: (&str, &str, &str)) -> Option<String> {
    match method {
        // Domain.enable et Domain.disable rendent un objet vide (protocole
        // Chrome DevTools) ; .disable (#2647).
        "Log.enable" | "Runtime.enable" | "Network.enable" | "Page.enable" | "Log.disable"
        | "Runtime.disable" | "Network.disable" | "Page.disable" => Some("{}".into()),
        // HeapProfiler.collectGarbage rend un objet vide ; WebKitGTK n'a pas
        // de ramasse-miettes déclenché par l'hôte : accepté sans effet (#2653).
        "HeapProfiler.collectGarbage" => Some("{}".into()),
        // Target.getTargets : une seule cible, la page de la vue.
        "Target.getTargets" => {
            let (id, title, url) = target;
            Some(format!(
                "{{\"targetInfos\":[{{\"targetId\":{},\"type\":\"page\",\"title\":{},\"url\":{},\"attached\":true,\"canAccessOpener\":false}}]}}",
                json_escape(id),
                json_escape(title),
                json_escape(url)
            ))
        }
        _ => None,
    }
}

/// Commandes DevTools refusées par CallDevToolsProtocolMethod, notées une
/// fois chacune dans le journal pour qu'une trace dise laquelle manque
/// (#2643). Seul le nom de la commande est noté, jamais ses paramètres, qui
/// peuvent porter des données de la page ; un nom qui n'a pas la forme
/// `Domaine.méthode` du protocole est remplacé.
fn cdp_refusals() -> &'static Mutex<BTreeSet<String>> {
    static R: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(BTreeSet::new()))
}

fn cdp_refused(method: &str) {
    let lisible = !method.is_empty()
        && method.len() <= 80
        && method
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    let nom = if lisible { method } else { "(nom illisible)" };
    if super::lock(cdp_refusals()).insert(nom.to_string()) {
        crate::log_warn!(
            "webview2",
            "CallDevToolsProtocolMethod : commande {nom} refusée (E_NOTIMPL, #2643)"
        );
    }
}

/// ICoreWebView2::CallDevToolsProtocolMethod (#2643) : les commandes de
/// `cdp_result` répondent par le rappel asynchrone Invoke(HRESULT, LPCWSTR),
/// sur la boucle de messages comme les autres rappels. Les autres restent
/// refusées (E_NOTIMPL) : Winlux n'a pas de canal DevTools ; leur nom est
/// noté une fois dans le journal (`cdp_refused`).
unsafe extern "win64" fn web_call_cdp(
    this: usize,
    method: *const u16,
    _params: *const u16,
    handler: usize,
) -> i32 {
    if method.is_null() {
        return E_INVALIDARG;
    }
    let (title, url) = view_of(this).map_or((String::new(), String::new()), |v| {
        let st = super::lock(&v.state);
        (st.title.clone(), st.source.clone())
    });
    let id = format!("{this:016X}");
    let method = wstr(method);
    let Some(json) = cdp_result(&method, (&id, &title, &url)) else {
        cdp_refused(&method);
        return E_NOTIMPL;
    };
    if handler == 0 {
        return S_OK;
    }
    let Some(env) = com(this).env.clone() else {
        return E_FAIL;
    };
    add_ref(handler);
    post(
        env.dispatcher,
        Box::new(move || unsafe {
            let w: Vec<u16> = json.encode_utf16().chain([0]).collect();
            invoke(handler, S_OK as usize, w.as_ptr() as usize);
            release(handler);
        }),
    );
    S_OK
}

/// ICoreWebView2::GetDevToolsProtocolEventReceiver (#2643) : un récepteur
/// qui accepte les abonnements ; aucun événement DevTools n'est levé.
unsafe extern "win64" fn web_cdp_receiver(this: usize, name: *const u16, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    if name.is_null() || wstr(name).is_empty() {
        *out = 0;
        return E_INVALIDARG;
    }
    *out = new_com(
        Family::DevToolsReceiver,
        com(this).env.clone(),
        None,
        Args::default(),
    );
    S_OK
}

/// ICoreWebView2_19::get_MemoryUsageTargetLevel (#2613).
unsafe extern "win64" fn web_get_memory_level(this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = com(this).memory_level.load(Ordering::Relaxed) as i32;
    S_OK
}
/// ICoreWebView2_19::put_MemoryUsageTargetLevel (#2613) : NORMAL (0) ou
/// LOW (1), d'après l'IDL public. L'écriture est « best effort » selon la
/// documentation : le moteur WebKitGTK n'en tient pas compte, la valeur se
/// relit. Une autre valeur est refusée (E_INVALIDARG, non documenté).
unsafe extern "win64" fn web_put_memory_level(this: usize, level: i32) -> i32 {
    if !(0..=1).contains(&level) {
        return E_INVALIDARG;
    }
    com(this)
        .memory_level
        .store(level as u32, Ordering::Relaxed);
    S_OK
}
/// ICoreWebView2_20::get_FrameId (#2641) : identifiant du cadre principal.
/// La documentation publique ne fixe pas sa valeur : Winlux donne à chaque
/// vue un entier non nul, unique dans le processus, stable pour sa vie.
unsafe extern "win64" fn web_frame_id(this: usize, out: *mut u32) -> i32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    if out.is_null() {
        return E_POINTER;
    }
    let slot = &com(this).frame_id;
    let mut id = slot.load(Ordering::Acquire);
    if id == 0 {
        let fresh = NEXT.fetch_add(1, Ordering::Relaxed).max(1);
        id = match slot.compare_exchange(0, fresh, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => fresh,
            Err(cur) => cur,
        };
    }
    *out = id;
    S_OK
}
/// ICoreWebView2_22::AddWebResourceRequestedFilterWithRequestSourceKinds
/// (#2635). D'après la documentation publique, `requestSourceKinds` à NONE
/// (0) est refusé ; un filtre ajouté plusieurs fois se retire autant de
/// fois. Le filtre est retenu ; WebResourceRequested n'est pas encore levé.
unsafe extern "win64" fn web_add_filter_kinds(
    this: usize,
    uri: *const u16,
    ctx: i32,
    kinds: i32,
) -> i32 {
    if uri.is_null() || kinds == 0 {
        return E_INVALIDARG;
    }
    super::lock(&com(this).filters).push((wstr(uri), ctx, kinds as u32));
    S_OK
}
/// ICoreWebView2_22::RemoveWebResourceRequestedFilterWithRequestSourceKinds
/// (#2635) : retire les types demandés du dernier filtre identique qui les
/// porte ; un filtre jamais ajouté rend E_INVALIDARG (documentation
/// publique). Les types non retirés restent filtrés.
unsafe extern "win64" fn web_remove_filter_kinds(
    this: usize,
    uri: *const u16,
    ctx: i32,
    kinds: i32,
) -> i32 {
    if uri.is_null() || kinds == 0 {
        return E_INVALIDARG;
    }
    let uri = wstr(uri);
    let mut filters = super::lock(&com(this).filters);
    let Some(i) = filters
        .iter()
        .rposition(|(u, c, k)| *u == uri && *c == ctx && *k & kinds as u32 != 0)
    else {
        return E_INVALIDARG;
    };
    filters[i].2 &= !(kinds as u32);
    if filters[i].2 == 0 {
        filters.remove(i);
    }
    S_OK
}
unsafe extern "win64" fn web_title(this: usize, out: *mut *mut u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let t = super::lock(&v.state).title.clone();
    co_string(&t, out)
}
unsafe extern "win64" fn web_environment(this: usize, out: *mut usize) -> i32 {
    let c = com(this);
    if out.is_null() {
        return E_POINTER;
    }
    *out = new_com(Family::Environment, c.env.clone(), None, Args::default());
    S_OK
}
unsafe extern "win64" fn web_map_host(
    this: usize,
    host: *const u16,
    folder: *const u16,
    _kind: i32,
) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let host = wstr(host).to_ascii_lowercase();
    let folder = crate::paths::to_linux(&wstr(folder))
        .to_string_lossy()
        .into_owned();
    if host.is_empty() {
        return E_INVALIDARG;
    }
    super::lock(&v.state)
        .hosts
        .push((host.clone(), folder.clone()));
    v.send(&format!(
        "{{\"op\":\"map\",\"host\":{},\"folder\":{}}}",
        json_escape(&host),
        json_escape(&folder)
    ));
    S_OK
}
unsafe extern "win64" fn web_unmap_host(this: usize, host: *const u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let host = wstr(host).to_ascii_lowercase();
    super::lock(&v.state).hosts.retain(|(h, _)| *h != host);
    v.send(&format!(
        "{{\"op\":\"unmap\",\"host\":{}}}",
        json_escape(&host)
    ));
    S_OK
}

// ============================================================
//  ICoreWebView2Settings (…9)
// ============================================================

fn settings_methods() -> Vec<(usize, usize)> {
    let mut m = vec![
        (0, set_get_script as *const () as usize),
        (1, set_put_script as *const () as usize),
        (2, set_get_messages as *const () as usize),
        (3, set_put_messages as *const () as usize),
        (8, set_get_devtools as *const () as usize),
        (9, set_put_devtools as *const () as usize),
        (10, set_get_menus as *const () as usize),
        (11, set_put_menus as *const () as usize),
        // ICoreWebView2Settings2 : agent utilisateur.
        (18, set_get_user_agent as *const () as usize),
        (19, set_put_user_agent as *const () as usize),
    ];
    // Les autres réglages booléens : lus vrais, écrits sans effet.
    for (get, put) in [(4, 5), (6, 7), (12, 13), (14, 15), (16, 17)] {
        m.push((get, get_true as *const () as usize));
        m.push((put, ok1 as *const () as usize));
    }
    // ICoreWebView2Settings3 à 9 (#2601) : un get/put par propriété, aux
    // méthodes 20 à 35, valeurs par défaut de la documentation publique.
    let more: [(usize, usize); 8] = [
        (
            more_get::<0> as *const () as usize,
            more_put::<0> as *const () as usize,
        ),
        (
            more_get::<1> as *const () as usize,
            more_put::<1> as *const () as usize,
        ),
        (
            more_get::<2> as *const () as usize,
            more_put::<2> as *const () as usize,
        ),
        (
            more_get::<3> as *const () as usize,
            more_put::<3> as *const () as usize,
        ),
        (
            more_get::<4> as *const () as usize,
            more_put::<4> as *const () as usize,
        ),
        (
            more_get::<5> as *const () as usize,
            more_put::<5> as *const () as usize,
        ),
        (
            more_get::<6> as *const () as usize,
            more_put::<6> as *const () as usize,
        ),
        (
            more_get::<7> as *const () as usize,
            more_put::<7> as *const () as usize,
        ),
    ];
    for (k, (get, put)) in more.into_iter().enumerate() {
        m.push((20 + 2 * k, get));
        m.push((21 + 2 * k, put));
    }
    m
}

/// Défauts documentés (learn.microsoft.com, ICoreWebView2Settings3 à 9) :
/// AreBrowserAcceleratorKeysEnabled TRUE, IsPasswordAutosaveEnabled FALSE,
/// IsGeneralAutofillEnabled TRUE, IsPinchZoomEnabled TRUE,
/// IsSwipeNavigationEnabled TRUE, HiddenPdfToolbarItems
/// COREWEBVIEW2_PDF_TOOLBAR_ITEMS_NONE (0), IsReputationCheckingRequired
/// TRUE, IsNonClientRegionSupportEnabled FALSE. Le moteur WebKitGTK n'en
/// applique encore aucun : ils se relisent tels qu'écrits.
const MORE_SETTINGS_DEFAULTS: [u32; 8] = [1, 0, 1, 1, 1, 0, 1, 0];

unsafe extern "win64" fn more_get<const K: usize>(this: usize, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::lock(&com(this).more_settings)[K];
    S_OK
}
unsafe extern "win64" fn more_put<const K: usize>(this: usize, value: u32) -> i32 {
    // Les BOOL sont rendus 0 ou 1 ; HiddenPdfToolbarItems (5) est un
    // masque, gardé tel quel.
    let value = if K == 5 { value } else { u32::from(value != 0) };
    super::lock(&com(this).more_settings)[K] = value;
    S_OK
}
unsafe extern "win64" fn get_true(_this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 1;
    S_OK
}
macro_rules! bool_setting {
    ($get:ident, $put:ident, $field:ident, $key:literal) => {
        unsafe extern "win64" fn $get(this: usize, out: *mut i32) -> i32 {
            let Some(v) = view_of(this) else {
                return E_FAIL;
            };
            if out.is_null() {
                return E_POINTER;
            }
            *out = i32::from(super::lock(&v.state).$field);
            S_OK
        }
        unsafe extern "win64" fn $put(this: usize, on: i32) -> i32 {
            let Some(v) = view_of(this) else {
                return E_FAIL;
            };
            super::lock(&v.state).$field = on != 0;
            if !$key.is_empty() {
                v.send(&format!("{{\"op\":\"settings\",\"{}\":{}}}", $key, on != 0));
            }
            S_OK
        }
    };
}
bool_setting!(set_get_script, set_put_script, script_enabled, "script");
bool_setting!(set_get_messages, set_put_messages, messages_enabled, "");
bool_setting!(set_get_devtools, set_put_devtools, devtools, "devtools");
bool_setting!(set_get_menus, set_put_menus, context_menus, "menus");

/// Agent par défaut : celui que le moteur annonce dans `ready`, tant que
/// l'application n'en a pas posé un (#2617). Avant, get_UserAgent rendait
/// "" et une application qui y ajoute son suffixe envoyait « ␣Appli/… ».
fn engine_user_agent(state: &mut ViewState, engine: String) {
    if state.user_agent.is_empty() {
        state.user_agent = engine;
    }
}
/// put_UserAgent : « If the parameter is empty the User Agent will not be
/// updated and the current User Agent will remain » (documentation
/// publique, #2617). Rend vrai si l'agent change.
fn put_user_agent(state: &mut ViewState, ua: &str) -> bool {
    if ua.is_empty() {
        return false;
    }
    state.user_agent = ua.to_string();
    true
}
unsafe extern "win64" fn set_get_user_agent(this: usize, out: *mut *mut u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let ua = super::lock(&v.state).user_agent.clone();
    co_string(&ua, out)
}
unsafe extern "win64" fn set_put_user_agent(this: usize, ua: *const u16) -> i32 {
    let Some(v) = view_of(this) else {
        return E_FAIL;
    };
    let ua = wstr(ua);
    if !put_user_agent(&mut super::lock(&v.state), &ua) {
        return S_OK;
    }
    v.send(&format!(
        "{{\"op\":\"settings\",\"user_agent\":{}}}",
        json_escape(&ua)
    ));
    S_OK
}

// ============================================================
//  Arguments d'événements
// ============================================================

unsafe fn args<'a>(this: usize) -> &'a Args {
    &com(this).args
}
unsafe extern "win64" fn args_uri(this: usize, out: *mut *mut u16) -> i32 {
    co_string(&args(this).uri, out)
}
unsafe extern "win64" fn args_nav_id(this: usize, out: *mut u64) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = args(this).nav;
    S_OK
}
unsafe extern "win64" fn args_ok(this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = i32::from(args(this).ok);
    S_OK
}
unsafe extern "win64" fn args_status(this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = args(this).status;
    S_OK
}
/// WebErrorStatus d'une fin de navigation : 0 si elle a réussi, sinon
/// celui que le moteur donne (`error`, #2974, #2980), sinon UNKNOWN (0) :
/// jamais CERTIFICATE_EXPIRED (2) sans raison (#2980).
fn web_error_status(ev: &HashMap<String, Val>) -> i32 {
    if get_bool(ev, "ok") {
        0
    } else if ev.contains_key("error") {
        get_num(ev, "error") as i32
    } else {
        0
    }
}
/// NavigationStartingEventArgs3::NavigationKind (#2975).
unsafe extern "win64" fn args_nav_kind(this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = args(this).nav_kind;
    S_OK
}
/// NavigationCompletedEventArgs2::HttpStatusCode (#2966).
unsafe extern "win64" fn args_http_status(this: usize, out: *mut i32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = args(this).http_status;
    S_OK
}
unsafe extern "win64" fn args_json(this: usize, out: *mut *mut u16) -> i32 {
    co_string(&args(this).json, out)
}
unsafe extern "win64" fn args_try_string(this: usize, out: *mut *mut u16) -> i32 {
    match args(this).string.clone() {
        Some(s) => co_string(&s, out),
        None => {
            if !out.is_null() {
                *out = std::ptr::null_mut();
            }
            E_INVALIDARG
        }
    }
}
/// RequestHeaders de NavigationStarting (#2964) : une copie des en-têtes.
unsafe extern "win64" fn args_request_headers(this: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = super::webview2_entetes::new_request_headers(args(this).headers.clone());
    S_OK
}

fn nav_starting_methods() -> Vec<(usize, usize)> {
    vec![
        (0, args_uri as *const () as usize),
        (1, get_false as *const () as usize),
        (2, get_false as *const () as usize),
        (3, args_request_headers as *const () as usize),
        (4, get_false as *const () as usize),
        (5, ok1 as *const () as usize),
        (6, args_nav_id as *const () as usize),
        // 7 et 8 : AdditionalAllowedFrameAncestors (Args2), pas servis :
        // WebKit ne laisse pas appliquer frame-ancestors (E_NOTIMPL).
        (9, args_nav_kind as *const () as usize),
    ]
}
fn nav_completed_methods() -> Vec<(usize, usize)> {
    vec![
        (0, args_ok as *const () as usize),
        (1, args_status as *const () as usize),
        (2, args_nav_id as *const () as usize),
        (3, args_http_status as *const () as usize),
    ]
}
fn message_methods() -> Vec<(usize, usize)> {
    vec![
        (0, args_uri as *const () as usize),
        (1, args_json as *const () as usize),
        (2, args_try_string as *const () as usize),
        (3, args_additional_objects as *const () as usize),
    ]
}

// ============================================================
//  AdditionalObjects : ICoreWebView2ObjectCollectionView vide (#2979)
// ============================================================

/// ICoreWebView2ObjectCollectionView (WebView2.idl).
const IID_OBJECT_COLLECTION_VIEW: Guid = super::comobj::guid(
    0x0f36fd87,
    0x4f69,
    0x4415,
    [0x98, 0xda, 0x88, 0x8f, 0x89, 0xfb, 0x9a, 0x33],
);

/// Notre pont `window.chrome.webview` ne fournit que `postMessage`, pas
/// `postMessageWithAdditionalObjects` : la collection est toujours vide.
/// Un seul objet statique, sans compte de références.
#[repr(C)]
struct EmptyObjects {
    vt: &'static super::comobj::VTable<5>,
}
static EMPTY_OBJECTS: EmptyObjects = EmptyObjects {
    vt: &EMPTY_OBJECTS_VTBL,
};
static EMPTY_OBJECTS_VTBL: super::comobj::VTable<5> = super::comobj::VTable([
    eo_qi as *const (),
    eo_add_ref as *const (),
    eo_release as *const (),
    eo_count as *const (),
    eo_get_value as *const (),
]);
unsafe extern "win64" fn eo_qi(this: usize, iid: *const u8, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    match read_guid(iid) {
        Some(g) if g == IID_OBJECT_COLLECTION_VIEW || g == IID_IUNKNOWN => {
            *out = this;
            S_OK
        }
        Some(g) => {
            super::comobj::log_no_interface("ICoreWebView2ObjectCollectionView", &g as *const Guid);
            *out = 0;
            E_NOINTERFACE
        }
        None => {
            *out = 0;
            E_INVALIDARG
        }
    }
}
extern "win64" fn eo_add_ref(_this: usize) -> u32 {
    1
}
extern "win64" fn eo_release(_this: usize) -> u32 {
    1
}
unsafe extern "win64" fn eo_count(_this: usize, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    S_OK
}
/// GetValueAtIndex : tout indice est hors de la collection vide
/// (E_INVALIDARG, inférence nommée : l'IDL ne dit pas quelle erreur).
unsafe extern "win64" fn eo_get_value(_this: usize, _index: u32, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    E_INVALIDARG
}
/// WebMessageReceivedEventArgs2::AdditionalObjects (#2979).
unsafe extern "win64" fn args_additional_objects(_this: usize, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = &EMPTY_OBJECTS as *const EmptyObjects as usize;
    S_OK
}
fn content_loading_methods() -> Vec<(usize, usize)> {
    vec![
        (0, get_false as *const () as usize),
        (1, args_nav_id as *const () as usize),
    ]
}
fn source_changed_methods() -> Vec<(usize, usize)> {
    vec![(0, args_ok as *const () as usize)]
}

// ============================================================
//  WebView2Loader.dll
// ============================================================

pub fn exports() -> Exports {
    crate::exports! {
        "CreateCoreWebView2EnvironmentWithOptions" => fn create_environment_with_options,
        "CreateCoreWebView2Environment" => fn create_environment,
        "GetAvailableCoreWebView2BrowserVersionString" => fn get_available_version,
        "GetAvailableCoreWebView2BrowserVersionStringWithOptions" => fn get_available_version_with_options,
        "CompareBrowserVersions" => fn compare_browser_versions,
    }
}

#[allow(dead_code)]
fn _unused(_: *mut c_void) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_plat() {
        let m =
            parse_flat(r#"{"ev":"message","json":"{\"a\":1}","string":null,"nav":3,"ok":true}"#)
                .unwrap();
        assert_eq!(get_str(&m, "ev").as_deref(), Some("message"));
        assert_eq!(get_str(&m, "json").as_deref(), Some("{\"a\":1}"));
        assert_eq!(m.get("string"), Some(&Val::Null));
        assert_eq!(get_num(&m, "nav"), 3.0);
        assert!(get_bool(&m, "ok"));
        let m = parse_flat(r#"{"title":"été 😀"}"#).unwrap();
        assert_eq!(get_str(&m, "title").as_deref(), Some("été 😀"));
    }

    #[test]
    fn echappement_json() {
        let s = "a\"b\\c\nd\u{1}";
        let e = json_escape(s);
        let m = parse_flat(&format!("{{\"v\":{e}}}")).unwrap();
        assert_eq!(get_str(&m, "v").as_deref(), Some(s));
    }

    #[test]
    fn versions_comparees() {
        let mut r = 9;
        let a: Vec<u16> = "86.0.616.0\0".encode_utf16().collect();
        let b: Vec<u16> = "130.0.2849.56\0".encode_utf16().collect();
        unsafe { compare_browser_versions(a.as_ptr(), b.as_ptr(), &mut r) };
        assert_eq!(r, -1);
        unsafe { compare_browser_versions(b.as_ptr(), b.as_ptr(), &mut r) };
        assert_eq!(r, 0);
    }

    #[test]
    fn tables_aux_bonnes_tailles() {
        assert_eq!(vtable(Family::WebView).len(), WEBVIEW_SLOTS);
        assert_eq!(vtable(Family::Controller).len(), CONTROLLER_SLOTS);
        // put_Bounds est la 7e méthode du contrôleur (3 + 3).
        assert_eq!(
            vtable(Family::Controller)[6],
            ctrl_put_bounds as *const () as usize
        );
        // ExecuteScript : 3 + 26.
        assert_eq!(
            vtable(Family::WebView)[29],
            web_execute_script as *const () as usize
        );
        // SetVirtualHostNameToFolderMapping : ICoreWebView2_3, 4e méthode.
        assert_eq!(
            vtable(Family::WebView)[3 + 58 + 7 + 3],
            web_map_host as *const () as usize
        );
    }

    /// #2547 : aucune inscription à un événement ne rend E_NOTIMPL, et
    /// l'inscription rend un jeton que la désinscription accepte.
    #[test]
    fn inscriptions_aux_evenements_acceptees_2547() {
        for (family, slots) in [
            (Family::WebView, WEBVIEW_SLOTS),
            (Family::Controller, CONTROLLER_SLOTS),
            (Family::Environment, ENVIRONMENT_SLOTS),
        ] {
            let v = vtable(family);
            for &add in event_slots(family) {
                assert!(3 + add + 1 < slots);
                assert!(!is_not_implemented(v[3 + add]), "add_ au rang {add}");
                assert!(
                    !is_not_implemented(v[3 + add + 1]),
                    "remove_ au rang {}",
                    add + 1
                );
            }
        }
        // ICoreWebView2Environment5 : add_BrowserProcessExited (rang 9).
        let add: unsafe extern "win64" fn(usize, usize, *mut i64) -> i32 =
            unsafe { std::mem::transmute(vtable(Family::Environment)[3 + 9]) };
        let remove: unsafe extern "win64" fn(usize, i64) -> i32 =
            unsafe { std::mem::transmute(vtable(Family::Environment)[3 + 10]) };
        let mut token = 0i64;
        assert_eq!(unsafe { add(0, 0, &mut token) }, S_OK);
        assert_ne!(token, 0);
        assert_eq!(unsafe { remove(0, token) }, S_OK);
        // ICoreWebView2Controller3 : add_RasterizationScaleChanged (rang 29),
        // gardé depuis #3231.
        assert_eq!(
            vtable(Family::Controller)[3 + 29],
            ctrl_add_raster_changed as *const () as usize
        );
    }

    /// #2570 : ICoreWebView2Environment10 rend un objet de réglages de
    /// contrôleur dont les propriétés se relisent.
    #[test]
    fn reglages_de_controleur_2570() {
        let env = vtable(Family::Environment);
        assert_eq!(
            env[3 + 17],
            env_create_controller_options as *const () as usize
        );
        assert_eq!(
            env[3 + 18],
            env_create_controller_with_options as *const () as usize
        );
        let envobj = new_com(Family::Environment, None, None, Args::default());
        let mut opts = 0usize;
        assert_eq!(
            unsafe { env_create_controller_options(envobj, &mut opts) },
            S_OK
        );
        assert_ne!(opts, 0);
        let vt = vtable(Family::ControllerOptions);
        assert_eq!(vt.len(), CONTROLLER_OPTIONS_SLOTS);
        let mut out = 0usize;
        let iid = CONTROLLER_OPTIONS_IIDS[2].as_ptr();
        assert_eq!(query_interface(opts, iid, &mut out), S_OK);
        unsafe {
            assert_eq!(opt_put_private(opts, 1), S_OK);
            let mut on = 0i32;
            assert_eq!(opt_get_private(opts, &mut on), S_OK);
            assert_eq!(on, 1);
            let mut color = 0u32;
            assert_eq!(opt_get_background(opts, &mut color), S_OK);
            assert_eq!(color, 0xFFFF_FFFF);
            assert_eq!(opt_put_background(opts, 0x00FF_0000), S_OK);
            assert_eq!(opt_get_background(opts, &mut color), S_OK);
            assert_eq!(color, 0x00FF_0000);
            com_release(out);
            com_release(opts);
            com_release(envobj);
        }
    }

    /// #2581 : GetProcessInfos et GetProcessExtendedInfos rendent une
    /// collection vide au lieu d'E_NOTIMPL.
    #[test]
    fn processus_du_moteur_2581() {
        let env = vtable(Family::Environment);
        assert_eq!(env[3 + 15], env_get_process_infos as *const () as usize);
        assert_eq!(
            env[3 + 22],
            env_get_process_extended_infos as *const () as usize
        );
        let mut list = 0usize;
        assert_eq!(unsafe { env_get_process_infos(0, &mut list) }, S_OK);
        let mut out = 0usize;
        for iid in PROCESS_COLLECTION_IIDS.iter() {
            assert_eq!(query_interface(list, iid.as_ptr(), &mut out), S_OK);
            com_release(out);
        }
        let mut n = 7u32;
        assert_eq!(unsafe { collection_count(list, &mut n) }, S_OK);
        assert_eq!(n, 0);
        assert_eq!(
            unsafe { collection_value_at(list, 0, &mut out) },
            E_INVALIDARG
        );
        assert_eq!(out, 0);
        com_release(list);
        // Sans gestionnaire : E_INVALIDARG, rien n'est posté.
        assert_eq!(
            unsafe { env_get_process_extended_infos(0, 0) },
            E_INVALIDARG
        );
    }

    /// #2596 : AddHostObjectToScript garde sa référence, remplace un même
    /// nom, refuse un IUnknown sans IDispatch ; RemoveHostObjectFromScript
    /// et la fin de la vue la rendent.
    #[test]
    fn objets_hotes_2596() {
        static REFS: AtomicU32 = AtomicU32::new(1);
        static DISPATCH: AtomicBool = AtomicBool::new(true);
        extern "win64" fn qi(this: usize, _iid: *const u8, out: *mut usize) -> i32 {
            if !DISPATCH.load(Ordering::SeqCst) {
                unsafe { *out = 0 };
                return E_NOINTERFACE;
            }
            REFS.fetch_add(1, Ordering::SeqCst);
            unsafe { *out = this };
            S_OK
        }
        extern "win64" fn add(_this: usize) -> u32 {
            REFS.fetch_add(1, Ordering::SeqCst) + 1
        }
        extern "win64" fn rel(_this: usize) -> u32 {
            REFS.fetch_sub(1, Ordering::SeqCst) - 1
        }
        let vt: &'static [usize; 3] = Box::leak(Box::new([
            qi as *const () as usize,
            add as *const () as usize,
            rel as *const () as usize,
        ]));
        let obj: &'static usize = Box::leak(Box::new(vt.as_ptr() as usize));
        let obj = obj as *const usize as usize;
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 46], web_add_host_object as *const () as usize);
        assert_eq!(web[3 + 47], web_remove_host_object as *const () as usize);
        let view = new_com(Family::WebView, None, None, Args::default());
        let name: Vec<u16> = "teams\0".encode_utf16().collect();
        let mut v = [0u8; 24];
        let variant = |v: &mut [u8; 24], vt: u16| {
            v[..2].copy_from_slice(&vt.to_le_bytes());
            v[8..16].copy_from_slice(&obj.to_le_bytes());
        };
        variant(&mut v, VT_DISPATCH);
        unsafe {
            assert_eq!(web_add_host_object(view, name.as_ptr(), v.as_ptr()), S_OK);
            assert_eq!(REFS.load(Ordering::SeqCst), 2);
            // Même nom : l'objet précédent est rendu.
            assert_eq!(web_add_host_object(view, name.as_ptr(), v.as_ptr()), S_OK);
            assert_eq!(REFS.load(Ordering::SeqCst), 2);
            assert_eq!(web_remove_host_object(view, name.as_ptr()), S_OK);
            assert_eq!(REFS.load(Ordering::SeqCst), 1);
            // IUnknown qui implémente IDispatch : accepté ; sinon refusé.
            variant(&mut v, VT_UNKNOWN);
            assert_eq!(web_add_host_object(view, name.as_ptr(), v.as_ptr()), S_OK);
            assert_eq!(REFS.load(Ordering::SeqCst), 2);
            DISPATCH.store(false, Ordering::SeqCst);
            let other: Vec<u16> = "autre\0".encode_utf16().collect();
            assert_eq!(
                web_add_host_object(view, other.as_ptr(), v.as_ptr()),
                E_INVALIDARG
            );
            variant(&mut v, VT_DECIMAL);
            assert_eq!(
                web_add_host_object(view, other.as_ptr(), v.as_ptr()),
                E_INVALIDARG
            );
            // Un nom inconnu ne change rien.
            assert_eq!(web_remove_host_object(view, other.as_ptr()), S_OK);
            assert_eq!(REFS.load(Ordering::SeqCst), 2);
        }
        // La vue libérée rend l'objet encore retenu.
        com_release(view);
        assert_eq!(REFS.load(Ordering::SeqCst), 1);
    }

    /// #2601 : les réglages de vue Settings3 à 9 se lisent avec leurs
    /// défauts documentés et se relisent tels qu'écrits.
    #[test]
    fn reglages_de_vue_3_a_9_2601() {
        let set = vtable(Family::Settings);
        for m in 20..36 {
            assert!(!is_not_implemented(set[3 + m]), "méthode {m}");
        }
        let obj = new_com(Family::Settings, None, None, Args::default());
        let get = |m: usize| -> u32 {
            let f: unsafe extern "win64" fn(usize, *mut u32) -> i32 =
                unsafe { std::mem::transmute(set[3 + m]) };
            let mut v = 7u32;
            assert_eq!(unsafe { f(obj, &mut v) }, S_OK);
            v
        };
        let put = |m: usize, v: u32| {
            let f: unsafe extern "win64" fn(usize, u32) -> i32 =
                unsafe { std::mem::transmute(set[3 + m]) };
            assert_eq!(unsafe { f(obj, v) }, S_OK);
        };
        let defaults: Vec<u32> = (0..8).map(|k| get(20 + 2 * k)).collect();
        assert_eq!(defaults, [1, 0, 1, 1, 1, 0, 1, 0]);
        // put_AreBrowserAcceleratorKeysEnabled(FALSE), vu chez Teams.
        put(21, 0);
        assert_eq!(get(20), 0);
        put(23, 5);
        assert_eq!(get(22), 1);
        put(31, 0x41);
        assert_eq!(get(30), 0x41);
        let f: unsafe extern "win64" fn(usize, *mut u32) -> i32 =
            unsafe { std::mem::transmute(set[3 + 20]) };
        assert_eq!(unsafe { f(obj, std::ptr::null_mut()) }, E_POINTER);
        com_release(obj);
    }

    /// #2614 : get_Profile rend un ICoreWebView2Profile dont les propriétés
    /// se lisent, et dont les réglages modifiables se relisent.
    #[test]
    fn profil_de_la_vue_2614() {
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 102], web_get_profile as *const () as usize);
        let env = Arc::new(Env {
            dispatcher: 0,
            user_data: String::new(),
            language: String::new(),
            user_data_win: "C:\\Données\\Teams\\".to_string(),
            profile: Mutex::new(ProfileState::default()),
            cookies: Mutex::new(Vec::new()),
        });
        let view = new_com(Family::WebView, Some(env), None, Args::default());
        let mut profile = 0usize;
        assert_eq!(unsafe { web_get_profile(view, &mut profile) }, S_OK);
        let mut out = 0usize;
        assert_eq!(
            query_interface(profile, PROFILE_IIDS[0].as_ptr(), &mut out),
            S_OK
        );
        com_release(out);
        assert_eq!(
            query_interface(profile, PROFILE_IIDS[1].as_ptr(), &mut out),
            E_NOINTERFACE
        );
        let read = |f: unsafe extern "win64" fn(usize, *mut *mut u16) -> i32| -> String {
            let mut p: *mut u16 = std::ptr::null_mut();
            assert_eq!(unsafe { f(profile, &mut p) }, S_OK);
            wstr(p)
        };
        assert_eq!(read(profile_name), "Default");
        assert_eq!(read(profile_path), "C:\\Données\\Teams\\Default");
        let mut private = 7i32;
        assert_eq!(unsafe { get_false(profile, &mut private) }, S_OK);
        assert_eq!(private, 0);
        // Dossier de téléchargement : écrit, relu ; vide refusé.
        let dir: Vec<u16> = "D:\\Reçus\0".encode_utf16().collect();
        assert_eq!(unsafe { profile_put_download(profile, dir.as_ptr()) }, S_OK);
        assert_eq!(read(profile_get_download), "D:\\Reçus");
        let empty: Vec<u16> = vec![0];
        assert_eq!(
            unsafe { profile_put_download(profile, empty.as_ptr()) },
            E_INVALIDARG
        );
        // Thème : AUTO par défaut, DARK relu, hors énumération refusé.
        let mut scheme = 9u32;
        assert_eq!(unsafe { profile_get_color(profile, &mut scheme) }, S_OK);
        assert_eq!(scheme, 0);
        assert_eq!(unsafe { profile_put_color(profile, 2) }, S_OK);
        assert_eq!(unsafe { profile_put_color(profile, 3) }, E_INVALIDARG);
        assert_eq!(unsafe { profile_get_color(profile, &mut scheme) }, S_OK);
        assert_eq!(scheme, 2);
        // Le même environnement garde ses réglages d'un appel à l'autre.
        let mut again = 0usize;
        assert_eq!(unsafe { web_get_profile(view, &mut again) }, S_OK);
        assert_eq!(unsafe { profile_get_color(again, &mut scheme) }, S_OK);
        assert_eq!(scheme, 2);
        com_release(again);
        com_release(profile);
        com_release(view);
    }

    /// #2613 : MemoryUsageTargetLevel se lit (normal par défaut) et se
    /// relit tel qu'écrit ; une valeur hors de l'énumération est refusée.
    #[test]
    fn niveau_memoire_2613() {
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 116], web_get_memory_level as *const () as usize);
        assert_eq!(web[3 + 117], web_put_memory_level as *const () as usize);
        let view = new_com(Family::WebView, None, None, Args::default());
        let mut level = 7i32;
        unsafe {
            assert_eq!(web_get_memory_level(view, &mut level), S_OK);
            assert_eq!(level, 0);
            assert_eq!(web_put_memory_level(view, 1), S_OK);
            assert_eq!(web_get_memory_level(view, &mut level), S_OK);
            assert_eq!(level, 1);
            assert_eq!(web_put_memory_level(view, 2), E_INVALIDARG);
            assert_eq!(web_get_memory_level(view, &mut level), S_OK);
            assert_eq!(level, 1);
            assert_eq!(web_get_memory_level(view, std::ptr::null_mut()), E_POINTER);
        }
        com_release(view);
    }

    /// #2641 : FrameId est non nul, stable pour une vue, distinct d'une
    /// vue à l'autre.
    #[test]
    fn identifiant_de_cadre_2641() {
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 118], web_frame_id as *const () as usize);
        let a = new_com(Family::WebView, None, None, Args::default());
        let b = new_com(Family::WebView, None, None, Args::default());
        let (mut x, mut y, mut z) = (0u32, 0u32, 0u32);
        unsafe {
            assert_eq!(web_frame_id(a, &mut x), S_OK);
            assert_eq!(web_frame_id(a, &mut y), S_OK);
            assert_eq!(web_frame_id(b, &mut z), S_OK);
            assert_eq!(web_frame_id(a, std::ptr::null_mut()), E_POINTER);
        }
        assert_ne!(x, 0);
        assert_eq!(x, y);
        assert_ne!(x, z);
        com_release(a);
        com_release(b);
    }

    /// #2974 : une page en 4xx finit sans succès, avec le WebErrorStatus
    /// que le moteur donne.
    #[test]
    fn echec_sur_reponse_4xx_2974() {
        let ev = |t: &str| parse_flat(t).unwrap();
        assert_eq!(
            web_error_status(&ev(r#"{"ok":true,"status":200,"error":0}"#)),
            0
        );
        assert_eq!(
            web_error_status(&ev(r#"{"ok":false,"status":404,"error":0}"#)),
            0
        );
        assert_eq!(
            web_error_status(&ev(r#"{"ok":false,"status":401,"error":17}"#)),
            17
        );
        assert_eq!(web_error_status(&ev(r#"{"ok":false,"status":0}"#)), 0);
        assert!(!get_bool(
            &ev(r#"{"ok":false,"status":404,"error":0}"#),
            "ok"
        ));
    }

    /// #2980 : un échec de navigation garde la cause que le moteur donne,
    /// et n'est jamais pris pour un certificat expiré sans raison.
    #[test]
    fn cause_d_echec_de_navigation_2980() {
        let ev = |t: &str| parse_flat(t).unwrap();
        assert_eq!(
            web_error_status(&ev(r#"{"ok":false,"status":0,"error":13}"#)),
            13
        );
        assert_eq!(
            web_error_status(&ev(r#"{"ok":false,"status":0,"error":14}"#)),
            14
        );
        assert_eq!(web_error_status(&ev(r#"{"ok":false,"status":0}"#)), 0);
    }

    /// #2979 : AdditionalObjects (WebMessageReceivedEventArgs2, entrée 3)
    /// rend une collection vide, servie entière.
    #[test]
    fn objets_joints_aux_messages_2979() {
        let v = vtable(Family::Message);
        assert_eq!(v[3 + 3], args_additional_objects as *const () as usize);
        assert!(MESSAGE_ARGS_SLOTS > 3 + 3);
        let a = new_com(Family::Message, None, None, Args::default());
        let mut col = 0usize;
        unsafe {
            assert_eq!(args_additional_objects(a, &mut col), S_OK);
            assert_ne!(col, 0);
            let mut same = 0usize;
            assert_eq!(
                eo_qi(col, IID_OBJECT_COLLECTION_VIEW.as_ptr(), &mut same),
                S_OK
            );
            assert_eq!(same, col);
            assert_eq!(eo_release(same), 1);
            let mut n = 9u32;
            assert_eq!(eo_count(col, &mut n), S_OK);
            assert_eq!(n, 0);
            let mut obj = 7usize;
            assert_eq!(eo_get_value(col, 0, &mut obj), E_INVALIDARG);
            assert_eq!(obj, 0);
            assert_eq!(args_additional_objects(a, std::ptr::null_mut()), E_POINTER);
        }
        com_release(a);
    }

    /// #2975 : NavigationKind (NavigationStartingEventArgs3, entrée 9)
    /// rend le type que le moteur a transmis.
    #[test]
    fn type_de_navigation_2975() {
        let v = vtable(Family::NavStarting);
        assert_eq!(v[3 + 9], args_nav_kind as *const () as usize);
        assert!(NAV_STARTING_ARGS_SLOTS > 3 + 9);
        for kind in [0, 1, 2] {
            let a = new_com(
                Family::NavStarting,
                None,
                None,
                Args {
                    nav_kind: kind,
                    ..Default::default()
                },
            );
            let mut got = -1i32;
            unsafe {
                assert_eq!(args_nav_kind(a, &mut got), S_OK);
                assert_eq!(args_nav_kind(a, std::ptr::null_mut()), E_POINTER);
            }
            assert_eq!(got, kind);
            com_release(a);
        }
    }

    /// #2966 : HttpStatusCode (NavigationCompletedEventArgs2, entrée 3)
    /// rend le code que le moteur a lu, 0 sans requête HTTP.
    #[test]
    fn code_http_de_navigation_2966() {
        let v = vtable(Family::NavCompleted);
        assert_eq!(v[3 + 3], args_http_status as *const () as usize);
        assert!(NAV_COMPLETED_ARGS_SLOTS > 3 + 3);
        let ev = parse_flat(r#"{"ev":"nav_completed","nav":2,"ok":true,"status":404}"#).unwrap();
        assert_eq!(get_num(&ev, "status") as i32, 404);
        for code in [404, 200, 0] {
            let a = new_com(
                Family::NavCompleted,
                None,
                None,
                Args {
                    ok: true,
                    http_status: code,
                    ..Default::default()
                },
            );
            let mut got = -1i32;
            unsafe {
                assert_eq!(args_http_status(a, &mut got), S_OK);
                assert_eq!(args_http_status(a, std::ptr::null_mut()), E_POINTER);
            }
            assert_eq!(got, code);
            com_release(a);
        }
    }

    /// #2637 : le gestionnaire de cookies crée, range, rend et retire les
    /// cookies comme le dit la documentation publique.
    #[test]
    fn gestionnaire_de_cookies_2637() {
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 63], web_get_cookie_manager as *const () as usize);
        // Une fenêtre qui n'existe pas : les rappels se rejouent à la main.
        let dispatcher = 0x2637_0000usize;
        let env = Arc::new(Env {
            dispatcher,
            user_data: String::new(),
            language: String::new(),
            user_data_win: String::new(),
            profile: Mutex::new(ProfileState::default()),
            cookies: Mutex::new(Vec::new()),
        });
        let view = new_com(Family::WebView, Some(env.clone()), None, Args::default());
        let mut mgr = 0usize;
        let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let read = |obj: usize, f: unsafe extern "win64" fn(usize, *mut *mut u16) -> i32| {
            let mut p: *mut u16 = std::ptr::null_mut();
            assert_eq!(unsafe { f(obj, &mut p) }, S_OK);
            wstr(p)
        };
        unsafe {
            assert_eq!(web_get_cookie_manager(view, &mut mgr), S_OK);
            let mut out = 0usize;
            assert_eq!(
                query_interface(mgr, COOKIE_MANAGER_IIDS[0].as_ptr(), &mut out),
                S_OK
            );
            com_release(out);

            // Création : défauts documentés.
            let (sid, val, dom, empty) = (w("sid"), w("v1"), w(".example.com"), w(""));
            let mut c = 0usize;
            assert_eq!(
                cookies_create(
                    mgr,
                    empty.as_ptr(),
                    val.as_ptr(),
                    dom.as_ptr(),
                    empty.as_ptr(),
                    &mut c
                ),
                E_INVALIDARG
            );
            let bad = w("a b");
            assert_eq!(
                cookies_create(
                    mgr,
                    bad.as_ptr(),
                    val.as_ptr(),
                    dom.as_ptr(),
                    empty.as_ptr(),
                    &mut c
                ),
                E_INVALIDARG
            );
            assert_eq!(
                cookies_create(
                    mgr,
                    sid.as_ptr(),
                    val.as_ptr(),
                    dom.as_ptr(),
                    empty.as_ptr(),
                    &mut c
                ),
                S_OK
            );
            assert_eq!(query_interface(c, COOKIE_IIDS[0].as_ptr(), &mut out), S_OK);
            com_release(out);
            assert_eq!(read(c, cookie_name), "sid");
            assert_eq!(read(c, cookie_path), "/");
            let (mut f, mut b, mut k) = (0f64, 7i32, 7i32);
            assert_eq!(cookie_expires(c, &mut f), S_OK);
            assert_eq!(f, -1.0);
            assert_eq!(cookie_is_session(c, &mut b), S_OK);
            assert_eq!(b, 1);
            assert_eq!(cookie_same_site(c, &mut k), S_OK);
            assert_eq!(k, 1);
            assert_eq!(cookie_set_expires(c, f64::NAN), E_INVALIDARG);
            assert_eq!(cookie_set_expires(c, -2.0), E_INVALIDARG);
            assert_eq!(cookie_set_same_site(c, 3), E_INVALIDARG);
            assert_eq!(cookie_set_secure(c, 1), S_OK);

            // Rangement, remplacement à clé égale.
            assert_eq!(cookies_add_or_update(mgr, c), S_OK);
            let v2 = w("v2");
            assert_eq!(cookie_set_value(c, v2.as_ptr()), S_OK);
            assert_eq!(cookies_add_or_update(mgr, c), S_OK);
            assert_eq!(super::super::lock(&env.cookies).len(), 1);
            assert_eq!(super::super::lock(&env.cookies)[0].value, "v2");
            // Sans domaine : refusé.
            let mut nd = 0usize;
            assert_eq!(
                cookies_create(
                    mgr,
                    sid.as_ptr(),
                    val.as_ptr(),
                    empty.as_ptr(),
                    empty.as_ptr(),
                    &mut nd
                ),
                S_OK
            );
            assert_eq!(cookies_add_or_update(mgr, nd), E_INVALIDARG);
            com_release(nd);

            // Correspondance : domaine, et Secure seulement en https.
            assert_eq!(
                cookies_for(&env, "https://teams.example.com/v2/")
                    .unwrap()
                    .len(),
                1
            );
            assert_eq!(
                cookies_for(&env, "http://teams.example.com/")
                    .unwrap()
                    .len(),
                0
            );
            assert_eq!(cookies_for(&env, "https://example.org/").unwrap().len(), 0);
            assert_eq!(cookies_for(&env, "").unwrap().len(), 1);
            assert!(cookies_for(&env, "pas une uri").is_none());

            // GetCookies : rappel asynchrone avec la liste.
            static SEEN: AtomicU32 = AtomicU32::new(u32::MAX);
            unsafe extern "win64" fn on_list(_h: usize, hr: usize, list: usize) -> i32 {
                let mut n = 0u32;
                assert_eq!(hr as i32, S_OK);
                assert_eq!(unsafe { cookie_list_count(list, &mut n) }, S_OK);
                let mut one = 0usize;
                assert_eq!(unsafe { cookie_list_at(list, 0, &mut one) }, S_OK);
                com_release(one);
                assert_eq!(unsafe { cookie_list_at(list, n, &mut one) }, E_INVALIDARG);
                SEEN.store(n, Ordering::SeqCst);
                S_OK
            }
            let handler_vt: &'static [usize] = Box::leak(
                vec![
                    0,
                    noop_ref as *const () as usize,
                    noop_ref as *const () as usize,
                    on_list as *const () as usize,
                ]
                .into_boxed_slice(),
            );
            extern "win64" fn noop_ref(_h: usize) -> u32 {
                1
            }
            let handler: &'static *const usize = Box::leak(Box::new(handler_vt.as_ptr()));
            let handler = handler as *const *const usize as usize;
            let uri = w("https://teams.example.com/");
            assert_eq!(cookies_get(mgr, uri.as_ptr(), handler), S_OK);
            assert_eq!(SEEN.load(Ordering::SeqCst), u32::MAX);
            run_jobs(dispatcher);
            assert_eq!(SEEN.load(Ordering::SeqCst), 1);

            // Retraits.
            let u = w("https://teams.example.com/");
            assert_eq!(cookies_delete_by_uri(mgr, sid.as_ptr(), u.as_ptr()), S_OK);
            assert!(super::super::lock(&env.cookies).is_empty());
            assert_eq!(cookies_add_or_update(mgr, c), S_OK);
            assert_eq!(cookies_delete_one(mgr, c), S_OK);
            assert!(super::super::lock(&env.cookies).is_empty());
            assert_eq!(cookies_add_or_update(mgr, c), S_OK);
            assert_eq!(
                cookies_delete_domain_path(mgr, sid.as_ptr(), dom.as_ptr(), empty.as_ptr()),
                S_OK
            );
            assert!(super::super::lock(&env.cookies).is_empty());
            assert_eq!(cookies_add_or_update(mgr, c), S_OK);
            assert_eq!(cookies_delete_all(mgr), S_OK);
            assert!(super::super::lock(&env.cookies).is_empty());
            com_release(c);
        }
        com_release(mgr);
        com_release(view);
    }

    /// #2643 : le canal DevTools sert Target.getTargets et les .enable par
    /// un rappel asynchrone, et rend un récepteur d'événements.
    #[test]
    fn canal_devtools_2643() {
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 33], web_call_cdp as *const () as usize);
        assert_eq!(web[3 + 39], web_cdp_receiver as *const () as usize);
        assert_eq!(
            cdp_result("Log.enable", ("a", "", "")).as_deref(),
            Some("{}")
        );
        assert!(cdp_result("Debugger.enable", ("a", "", "")).is_none());
        let t = cdp_result("Target.getTargets", ("ID", "Ti\"tre", "https://x/")).unwrap();
        assert_eq!(
            t,
            "{\"targetInfos\":[{\"targetId\":\"ID\",\"type\":\"page\",\"title\":\"Ti\\\"tre\",\"url\":\"https://x/\",\"attached\":true,\"canAccessOpener\":false}]}"
        );
        let dispatcher = 0x2643_0000usize;
        let env = Arc::new(Env {
            dispatcher,
            user_data: String::new(),
            language: String::new(),
            user_data_win: String::new(),
            profile: Mutex::new(ProfileState::default()),
            cookies: Mutex::new(Vec::new()),
        });
        let view = new_com(Family::WebView, Some(env), None, Args::default());
        static GOT: Mutex<Option<(i32, String)>> = Mutex::new(None);
        unsafe extern "win64" fn on_result(_h: usize, hr: usize, json: usize) -> i32 {
            *super::super::lock(&GOT) = Some((hr as i32, wstr(json as *const u16)));
            S_OK
        }
        extern "win64" fn noop_ref(_h: usize) -> u32 {
            1
        }
        let vt: &'static [usize] = Box::leak(
            vec![
                0,
                noop_ref as *const () as usize,
                noop_ref as *const () as usize,
                on_result as *const () as usize,
            ]
            .into_boxed_slice(),
        );
        let handler = Box::leak(Box::new(vt.as_ptr())) as *const *const usize as usize;
        let w = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let (enable, other, empty) = (w("Network.enable"), w("Debugger.enable"), w("{}"));
        unsafe {
            assert_eq!(
                web_call_cdp(view, other.as_ptr(), empty.as_ptr(), handler),
                E_NOTIMPL
            );
            // La commande refusée est notée par son nom, et un nom qui n'a
            // pas la forme du protocole est remplacé.
            assert!(super::super::lock(cdp_refusals()).contains("Debugger.enable"));
            let bizarre = w("Debugger.enable\n{\"x\":1}");
            assert_eq!(
                web_call_cdp(view, bizarre.as_ptr(), empty.as_ptr(), handler),
                E_NOTIMPL
            );
            assert!(super::super::lock(cdp_refusals()).contains("(nom illisible)"));
            assert!(!super::super::lock(cdp_refusals()).contains("Network.enable"));
            assert_eq!(
                web_call_cdp(view, enable.as_ptr(), empty.as_ptr(), handler),
                S_OK
            );
            assert!(!super::super::lock(cdp_refusals()).contains("Network.enable"));
            assert!(super::super::lock(&GOT).is_none());
            run_jobs(dispatcher);
            assert_eq!(*super::super::lock(&GOT), Some((S_OK, "{}".to_string())));
            let mut rx = 0usize;
            let ev = w("Runtime.consoleAPICalled");
            assert_eq!(web_cdp_receiver(view, ev.as_ptr(), &mut rx), S_OK);
            let mut out = 0usize;
            assert_eq!(
                query_interface(rx, DEVTOOLS_RECEIVER_IIDS[0].as_ptr(), &mut out),
                S_OK
            );
            com_release(out);
            let rvt = vtable(Family::DevToolsReceiver);
            assert_eq!(rvt[3], add_ignored as *const () as usize);
            assert_eq!(rvt[4], remove_ignored as *const () as usize);
            com_release(rx);
        }
        com_release(view);
    }

    /// #2647 : les commandes .disable répondent comme les .enable.
    #[test]
    fn devtools_disable_2647() {
        for m in ["Network.disable", "Log.disable", "Runtime.disable"] {
            assert_eq!(cdp_result(m, ("a", "", "")).as_deref(), Some("{}"), "{m}");
        }
    }

    /// #2653 : HeapProfiler.collectGarbage répond par un objet vide.
    #[test]
    fn devtools_ramasse_miettes_2653() {
        assert_eq!(
            cdp_result("HeapProfiler.collectGarbage", ("a", "", "")).as_deref(),
            Some("{}")
        );
    }

    /// #2635 : les filtres avec types de source se retiennent et se
    /// retirent comme le dit la documentation publique.
    #[test]
    fn filtres_de_requetes_2635() {
        let web = vtable(Family::WebView);
        assert_eq!(web[3 + 120], web_add_filter_kinds as *const () as usize);
        assert_eq!(web[3 + 121], web_remove_filter_kinds as *const () as usize);
        let view = new_com(Family::WebView, None, None, Args::default());
        let uri: Vec<u16> = "https://*.example.com/*\0".encode_utf16().collect();
        let autre: Vec<u16> = "https://autre/*\0".encode_utf16().collect();
        let tous = -1i32;
        unsafe {
            // NONE est refusé.
            assert_eq!(web_add_filter_kinds(view, uri.as_ptr(), 0, 0), E_INVALIDARG);
            // Un filtre jamais ajouté ne se retire pas.
            assert_eq!(
                web_remove_filter_kinds(view, uri.as_ptr(), 0, tous),
                E_INVALIDARG
            );
            // Deux ajouts, deux retraits.
            assert_eq!(web_add_filter_kinds(view, uri.as_ptr(), 0, tous), S_OK);
            assert_eq!(web_add_filter_kinds(view, uri.as_ptr(), 0, tous), S_OK);
            assert_eq!(web_remove_filter_kinds(view, uri.as_ptr(), 0, tous), S_OK);
            assert_eq!(web_remove_filter_kinds(view, uri.as_ptr(), 0, tous), S_OK);
            assert_eq!(
                web_remove_filter_kinds(view, uri.as_ptr(), 0, tous),
                E_INVALIDARG
            );
            // Retrait partiel : DOCUMENT (1) part, SHARED_WORKER (2) reste.
            assert_eq!(web_add_filter_kinds(view, uri.as_ptr(), 3, 1 | 2), S_OK);
            assert_eq!(web_remove_filter_kinds(view, uri.as_ptr(), 3, 1), S_OK);
            assert_eq!(
                web_remove_filter_kinds(view, uri.as_ptr(), 3, 1),
                E_INVALIDARG
            );
            // Un autre contexte ou une autre URI ne correspond pas.
            assert_eq!(
                web_remove_filter_kinds(view, uri.as_ptr(), 4, 2),
                E_INVALIDARG
            );
            assert_eq!(
                web_remove_filter_kinds(view, autre.as_ptr(), 3, 2),
                E_INVALIDARG
            );
            assert_eq!(web_remove_filter_kinds(view, uri.as_ptr(), 3, 2), S_OK);
            assert!(super::super::lock(&com(view).filters).is_empty());
        }
        com_release(view);
    }

    /// #2617 : l'agent du moteur sert de défaut tant que l'application n'en
    /// a pas posé un ; put_UserAgent("") ne change rien.
    #[test]
    fn agent_utilisateur_par_defaut_2617() {
        let mut state = ViewState::default();
        engine_user_agent(&mut state, "Mozilla/5.0 (X11) AppleWebKit/605.1.15".into());
        assert_eq!(state.user_agent, "Mozilla/5.0 (X11) AppleWebKit/605.1.15");
        // L'appli ajoute son suffixe à ce qu'elle a lu : aucune espace en tête.
        let teams = format!("{} Teams/2.0", state.user_agent);
        assert!(put_user_agent(&mut state, &teams));
        assert!(!state.user_agent.starts_with(' '));
        // Vide : l'agent courant reste (documentation publique).
        assert!(!put_user_agent(&mut state, ""));
        assert_eq!(state.user_agent, teams);
        // Un `ready` tardif n'écrase pas l'agent choisi par l'application.
        engine_user_agent(&mut state, "autre".into());
        assert_eq!(state.user_agent, teams);
    }

    /// Vue sans moteur pour les tests : les lignes envoyées sont gardées.
    fn vue_de_test() -> Arc<View> {
        Arc::new(View {
            env: Arc::new(Env {
                dispatcher: 0,
                user_data: String::new(),
                language: String::new(),
                user_data_win: String::new(),
                profile: Mutex::new(ProfileState::default()),
                cookies: Mutex::new(Vec::new()),
            }),
            parent: AtomicUsize::new(0),
            input: Mutex::new(None),
            child: Mutex::new(None),
            state: Mutex::new(ViewState {
                bounds: [10, 20, 410, 320],
                zoom: 1.0,
                raster: monitor_scale(),
                detect_scale: true,
                external_drop: true,
                ..Default::default()
            }),
            handlers: Mutex::new(Vec::new()),
            pending_exec: Mutex::new(HashMap::new()),
            next_exec: AtomicU64::new(1),
            pending_create: AtomicUsize::new(0),
            controller: AtomicUsize::new(0),
            webview: AtomicUsize::new(0),
            settings: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            pid: AtomicU32::new(0),
            sent: Mutex::new(Vec::new()),
        })
    }

    /// Gestionnaire RasterizationScaleChanged de test : compte ses appels.
    static RASTER_CALLS: AtomicU32 = AtomicU32::new(0);
    static RASTER_SENDER: AtomicUsize = AtomicUsize::new(0);
    extern "win64" fn raster_qi(_t: usize, _i: *const u8, _o: *mut usize) -> i32 {
        E_NOINTERFACE
    }
    extern "win64" fn raster_ref(_t: usize) -> u32 {
        1
    }
    extern "win64" fn raster_invoke(_t: usize, sender: usize, args: usize) -> i32 {
        assert_eq!(args, 0);
        RASTER_SENDER.store(sender, Ordering::SeqCst);
        RASTER_CALLS.fetch_add(1, Ordering::SeqCst);
        S_OK
    }

    /// #3231 : RasterizationScale, ShouldDetectMonitorScaleChanges et
    /// BoundsMode de ICoreWebView2Controller3 sont servis et agissent.
    #[test]
    fn echelle_de_rendu_du_controleur_3231() {
        let vt = vtable(Family::Controller);
        for (i, f) in [
            (25, ctrl_get_raster as *const () as usize),
            (26, ctrl_put_raster as *const () as usize),
            (27, ctrl_get_detect as *const () as usize),
            (28, ctrl_put_detect as *const () as usize),
            (29, ctrl_add_raster_changed as *const () as usize),
            (30, ctrl_remove_handler as *const () as usize),
            (31, ctrl_get_bounds_mode as *const () as usize),
            (32, ctrl_put_bounds_mode as *const () as usize),
        ] {
            assert_eq!(vt[3 + i], f, "entrée {i}");
        }
        // Calcul des pixels de l'écran.
        assert_eq!(
            physical_bounds([10, 20, 410, 320], 0, 2.0),
            [10, 20, 410, 320]
        );
        assert_eq!(
            physical_bounds([10, 20, 410, 320], 1, 1.5),
            [15, 30, 615, 480]
        );

        let view = vue_de_test();
        let ctrl = new_com(
            Family::Controller,
            None,
            Some(view.clone()),
            Args::default(),
        );
        view.controller.store(ctrl, Ordering::SeqCst);
        let start = monitor_scale();
        // Valeurs de départ : échelle de l'écran, suivi actif, pixels bruts.
        let mut scale = 0.0f64;
        assert_eq!(unsafe { ctrl_get_raster(ctrl, &mut scale) }, S_OK);
        assert_eq!(scale, start);
        let mut detect = 0i32;
        assert_eq!(unsafe { ctrl_get_detect(ctrl, &mut detect) }, S_OK);
        assert_eq!(detect, 1);
        let mut mode = 9u32;
        assert_eq!(unsafe { ctrl_get_bounds_mode(ctrl, &mut mode) }, S_OK);
        assert_eq!(mode, 0);

        // L'hôte prend la main sur l'échelle : le zoom du moteur suit.
        assert_eq!(unsafe { ctrl_put_detect(ctrl, 0) }, S_OK);
        assert_eq!(unsafe { ctrl_put_raster(ctrl, 2.0) }, S_OK);
        assert_eq!(unsafe { ctrl_get_raster(ctrl, &mut scale) }, S_OK);
        assert_eq!(scale, 2.0);
        assert_eq!(unsafe { ctrl_put_zoom(ctrl, 1.25) }, S_OK);
        let last = |prefix: &str| -> String {
            super::super::lock(&view.sent)
                .iter()
                .rev()
                .find(|l| l.starts_with(prefix))
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(
            last("{\"op\":\"settings\""),
            "{\"op\":\"settings\",\"zoom\":2.5}"
        );
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(unsafe { ctrl_put_raster(ctrl, bad) }, E_INVALIDARG);
        }

        // Bounds en pixels logiques : le moteur reçoit la taille multipliée,
        // get_Bounds rend la taille logique.
        assert_eq!(unsafe { ctrl_put_bounds_mode(ctrl, 1) }, S_OK);
        assert_eq!(
            last("{\"op\":\"bounds\""),
            "{\"op\":\"bounds\",\"x\":20,\"y\":40,\"w\":800,\"h\":600}"
        );
        let mut b = [0i32; 4];
        assert_eq!(unsafe { ctrl_get_bounds(ctrl, &mut b) }, S_OK);
        assert_eq!(b, [10, 20, 410, 320]);
        assert_eq!(unsafe { ctrl_put_bounds_mode(ctrl, 2) }, E_INVALIDARG);
        assert_eq!(unsafe { ctrl_put_bounds_mode(ctrl, 0) }, S_OK);
        assert_eq!(
            last("{\"op\":\"bounds\""),
            "{\"op\":\"bounds\",\"x\":10,\"y\":20,\"w\":400,\"h\":300}"
        );

        // Suivi rétabli : l'échelle revient à celle de l'écran et
        // RasterizationScaleChanged est levé, avec le contrôleur pour
        // expéditeur ; un gestionnaire retiré n'est plus appelé.
        let vtbl: &'static [usize; 4] = Box::leak(Box::new([
            raster_qi as *const () as usize,
            raster_ref as *const () as usize,
            raster_ref as *const () as usize,
            raster_invoke as *const () as usize,
        ]));
        let handler: &'static usize = Box::leak(Box::new(vtbl.as_ptr() as usize));
        let h = handler as *const usize as usize;
        let mut token = 0i64;
        assert_eq!(
            unsafe { ctrl_add_raster_changed(ctrl, h, &mut token) },
            S_OK
        );
        assert_eq!(unsafe { ctrl_put_detect(ctrl, 1) }, S_OK);
        assert_eq!(RASTER_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(RASTER_SENDER.load(Ordering::SeqCst), ctrl);
        assert_eq!(unsafe { ctrl_get_raster(ctrl, &mut scale) }, S_OK);
        assert_eq!(scale, start);
        // Échelle inchangée : pas de nouvel événement.
        assert_eq!(unsafe { ctrl_put_bounds(ctrl, &[0, 0, 100, 100]) }, S_OK);
        assert_eq!(RASTER_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(unsafe { ctrl_remove_handler(ctrl, token) }, S_OK);
        assert_eq!(unsafe { ctrl_put_detect(ctrl, 0) }, S_OK);
        assert_eq!(unsafe { ctrl_put_raster(ctrl, 3.0) }, S_OK);
        assert_eq!(unsafe { ctrl_put_detect(ctrl, 1) }, S_OK);
        assert_eq!(RASTER_CALLS.load(Ordering::SeqCst), 1);
        view.controller.store(0, Ordering::SeqCst);
        com_release(ctrl);
    }

    /// #3237 : AllowExternalDrop de ICoreWebView2Controller4, vrai par
    /// défaut, se relit et part au moteur.
    #[test]
    fn depot_externe_du_controleur_3237() {
        let vt = vtable(Family::Controller);
        assert_eq!(vt[3 + 33], ctrl_get_external_drop as *const () as usize);
        assert_eq!(vt[3 + 34], ctrl_put_external_drop as *const () as usize);
        let view = vue_de_test();
        let ctrl = new_com(
            Family::Controller,
            None,
            Some(view.clone()),
            Args::default(),
        );
        let mut on = 0i32;
        assert_eq!(unsafe { ctrl_get_external_drop(ctrl, &mut on) }, S_OK);
        assert_eq!(on, 1);
        assert_eq!(unsafe { ctrl_put_external_drop(ctrl, 0) }, S_OK);
        assert_eq!(unsafe { ctrl_get_external_drop(ctrl, &mut on) }, S_OK);
        assert_eq!(on, 0);
        assert_eq!(
            super::super::lock(&view.sent).last().map(String::as_str),
            Some("{\"op\":\"settings\",\"external_drop\":false}")
        );
        assert_eq!(
            unsafe { ctrl_get_external_drop(ctrl, std::ptr::null_mut()) },
            E_POINTER
        );
        com_release(ctrl);
    }

    /// #3276 : dossier de données de WebView2 calculé comme le dit l'IDL,
    /// et rendu par ICoreWebView2Environment7::get_UserDataFolder.
    #[test]
    fn dossier_de_donnees_3276() {
        let exe = Some("C:\\Program Files\\Demo\\demo.exe");
        assert_eq!(
            resolve_user_data_folder("D:\\Données\\Vue", exe, None).as_deref(),
            Some("D:\\Données\\Vue")
        );
        assert_eq!(
            resolve_user_data_folder("\\\\serveur\\part", exe, None).as_deref(),
            Some("\\\\serveur\\part")
        );
        assert_eq!(
            resolve_user_data_folder(".\\cache", exe, None).as_deref(),
            Some("C:\\Program Files\\Demo\\cache")
        );
        assert_eq!(
            resolve_user_data_folder("", exe, None).as_deref(),
            Some("C:\\Program Files\\Demo\\demo.exe.WebView2")
        );
        let local = "C:\\Users\\a\\AppData\\Local\\Packages\\F_x\\LocalState".to_string();
        assert_eq!(
            resolve_user_data_folder("", exe, Some(local.clone())),
            Some(local)
        );
        assert_eq!(resolve_user_data_folder("", None, None), None);

        assert_eq!(
            vtable(Family::Environment)[3 + 12],
            env_user_data_folder as *const () as usize
        );
        let env = Arc::new(Env {
            dispatcher: 0,
            user_data: String::new(),
            language: String::new(),
            user_data_win: "C:\\Program Files\\Demo\\demo.exe.WebView2".to_string(),
            profile: Mutex::new(ProfileState::default()),
            cookies: Mutex::new(Vec::new()),
        });
        let obj = new_com(Family::Environment, Some(env), None, Args::default());
        let mut p: *mut u16 = std::ptr::null_mut();
        assert_eq!(unsafe { env_user_data_folder(obj, &mut p) }, S_OK);
        assert_eq!(wstr(p), "C:\\Program Files\\Demo\\demo.exe.WebView2");
        assert_eq!(
            unsafe { env_user_data_folder(obj, std::ptr::null_mut()) },
            E_POINTER
        );
        com_release(obj);
    }

    /// #3395 : une entrée non servie rend E_NOTIMPL et nomme sa famille et
    /// son rang ; chaque rang a sa propre entrée.
    #[test]
    fn entree_non_servie_nommee_3395() {
        let env_vt = vtable(Family::Environment);
        // ICoreWebView2Environment11::get_FailureReportFolderPath (rang 20).
        assert!(is_not_implemented(env_vt[3 + 20]));
        assert_ne!(env_vt[3 + 20], env_vt[3 + 21]);
        let env = Arc::new(Env {
            dispatcher: 0,
            user_data: String::new(),
            language: String::new(),
            user_data_win: String::new(),
            profile: Mutex::new(ProfileState::default()),
            cookies: Mutex::new(Vec::new()),
        });
        let obj = new_com(Family::Environment, Some(env), None, Args::default());
        let f: unsafe extern "win64" fn(usize, *mut *mut u16) -> i32 =
            unsafe { std::mem::transmute(env_vt[3 + 20]) };
        let mut p: *mut u16 = std::ptr::null_mut();
        assert_eq!(unsafe { f(obj, &mut p) }, E_NOTIMPL);
        assert!(p.is_null());
        assert!(
            super::super::lock(&NOT_IMPLEMENTED_CALLS).contains(&(Some(Family::Environment), 20))
        );
        com_release(obj);
        // Aucune famille ne dépasse la table des entrées non servies.
        for slots in [
            WEBVIEW_SLOTS,
            CONTROLLER_SLOTS,
            ENVIRONMENT_SLOTS,
            SETTINGS_SLOTS,
            PROFILE_SLOTS,
        ] {
            assert!(slots <= NOT_IMPLEMENTED.len());
        }
    }
}
