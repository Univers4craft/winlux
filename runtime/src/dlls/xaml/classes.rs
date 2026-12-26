//! Méthodes propres de la couche XAML : fabriques, et ce que le moteur
//! générique ne peut pas deviner (démarrage, objets globaux…).

use super::{generic, new_instance, new_object, table, Call, Obj, Val};
use crate::dlls::comobj::{Guid, E_NOTIMPL, S_OK};
use std::collections::HashMap;
use std::sync::Mutex;

/// Interface IActivationFactory (hors métadonnées : ajoutée à la table
/// par `table.rs`).
pub const ACTIVATION_FACTORY: &str = "Windows.Foundation.IActivationFactory";

/// Fabrique (une par classe, gardée) : rend un pointeur sans référence
/// donnée.
static FACTORIES: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

/// Fabrique déjà créée de `class`, sans en créer.
pub(super) fn existing_factory(class: &str) -> Option<usize> {
    FACTORIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(class)
        .copied()
}

pub fn factory(class: &str, ifaces: Vec<usize>) -> usize {
    let mut f = FACTORIES.lock().unwrap_or_else(|e| e.into_inner());
    let f = f.get_or_insert_with(HashMap::new);
    *f.entry(class.to_string())
        .or_insert_with(|| new_object(&format!("factory:{class}"), ifaces, 0).default_ptr())
}

/// Interfaces COM d'interopérabilité (en-têtes publics du SDK), dérivées
/// d'IUnknown seul : servies par [`native_call`].
/// IDesktopWindowXamlSourceNative (windows.ui.xaml.hosting
/// .desktopwindowxamlsource.h) : AttachToWindow(HWND), get_WindowHandle.
const IID_XAML_SOURCE_NATIVE: Guid = crate::dlls::comobj::guid(
    0x3CBC_F1BF,
    0x2F76,
    0x4E9C,
    [0x96, 0xAB, 0xE8, 0x4B, 0x37, 0x97, 0x25, 0x54],
);
/// IDesktopWindowXamlSourceNative2 : en plus, PreTranslateMessage(MSG*,
/// BOOL*).
const IID_XAML_SOURCE_NATIVE2: Guid = crate::dlls::comobj::guid(
    0xE3DC_D8C7,
    0x3057,
    0x4692,
    [0x99, 0xC3, 0x7B, 0x77, 0x20, 0xAF, 0xDA, 0x31],
);

/// ICoreWindowInterop (corewindow.h) : get_WindowHandle(HWND*),
/// put_MessageHandled(boolean).
const IID_CORE_WINDOW_INTEROP: Guid = crate::dlls::comobj::guid(
    0x45D6_4A29,
    0xA63E,
    0x4CB6,
    [0xB4, 0x98, 0x57, 0x81, 0xD2, 0x98, 0xCB, 0x4F],
);

/// Note sur {EB24C20B-9816-4AC7-8CFF-36F67A118F4E}, que la bibliothèque
/// WinUI 2 demande à ResourceDictionary : servie par un morceau
/// « inconnu », le tas était aussitôt abîmé sans aucun appel par la
/// vtable. Elle sert donc à atteindre les données internes de l'objet, que
/// Winlux ne peut pas imiter (Forgejo #109) : elle reste refusée.
//
/// Interfaces hors table qu'un objet accepte.
pub fn extra_iface(obj: &Obj, iid: &Guid) -> Option<usize> {
    let source = obj.class == "Windows.UI.Xaml.Hosting.DesktopWindowXamlSource"
        && (*iid == IID_XAML_SOURCE_NATIVE || *iid == IID_XAML_SOURCE_NATIVE2);
    let core = obj.class == "Windows.UI.Core.CoreWindow" && *iid == IID_CORE_WINDOW_INTEROP;
    let weak = *iid == crate::dlls::weak_ref::IID_IWEAK_REFERENCE_SOURCE;
    let bytes = obj.class == "Windows.Storage.Streams.Buffer"
        && *iid == super::storage::IID_BUFFER_BYTE_ACCESS;
    (source || core || weak || bytes).then(|| obj.opaque_ptr(iid))
}

/// QueryInterface par la vtable, pour la résolution des références
/// faibles.
unsafe extern "win64" fn vtable_qi(this: usize, iid: *const u8, out: *mut usize) -> i32 {
    let f: unsafe extern "win64" fn(usize, *const u8, *mut usize) -> i32 =
        std::mem::transmute(super::vfn(this, 0));
    f(this, iid, out)
}

/// Classe de la fenêtre enfant qui porte un îlot XAML.
const ISLAND_CLASS: &str = "WinluxXamlIsland";

unsafe extern "win64" fn island_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> isize {
    if let Some(r) = super::render::island_message(hwnd, msg, wp, lp) {
        return r;
    }
    crate::dlls::gui::def_window_proc(hwnd, msg, wp, lp)
}

/// Fenêtre enfant de `parent` qui occupe toute sa zone cliente ; sans
/// parent, fenêtre cachée (celle de la CoreWindow d'un thread XAML).
unsafe fn island_window(parent: usize) -> usize {
    crate::dlls::gui::register_class(
        ISLAND_CLASS,
        crate::dlls::gui::ClassInfo {
            wnd_proc: island_proc as *const () as usize,
            background: 0,
            instance: 0,
        },
    );
    let r = crate::dlls::gui::window_client_rect(parent).unwrap_or_default();
    let class: Vec<u16> = ISLAND_CLASS.encode_utf16().chain([0]).collect();
    crate::dlls::user32::create_window_ex_w(
        0,
        class.as_ptr(),
        class.as_ptr(),
        if parent != 0 {
            0x4000_0000 | 0x1000_0000 | 0x0200_0000 // WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN
        } else {
            0x8000_0000 // WS_POPUP, jamais affichée
        },
        0,
        0,
        r.right - r.left,
        r.bottom - r.top,
        parent,
        0,
        0,
        std::ptr::null_mut(),
    )
}

/// Méthodes des interfaces d'interopérabilité (entrées à partir de 3).
pub fn native_call(obj: &Obj, iid: &Guid, slot: usize, f: &super::Frame) -> Option<i32> {
    if *iid == super::storage::IID_BUFFER_BYTE_ACCESS {
        return super::storage::byte_access(obj, slot, f);
    }
    // IWeakReferenceSource::GetWeakReference(IWeakReference**).
    if *iid == crate::dlls::weak_ref::IID_IWEAK_REFERENCE_SOURCE {
        if slot != 3 {
            return None;
        }
        let control = obj.weak.get_or_init(|| {
            crate::dlls::weak_ref::WeakControl::new(obj.default_ptr(), vtable_qi, obj.refs())
        });
        return Some(unsafe {
            crate::dlls::weak_ref::get_weak_reference(control, f.int(1) as *mut usize)
        });
    }
    let hwnd_of = || obj.prop("@hwnd").and_then(|v| v.as_raw_u64()).unwrap_or(0) as usize;
    if *iid == IID_CORE_WINDOW_INTEROP {
        return Some(match slot {
            3 => {
                let out = f.int(1) as *mut usize;
                if out.is_null() {
                    return Some(crate::dlls::comobj::E_POINTER);
                }
                let mut h = hwnd_of();
                if h == 0 {
                    h = unsafe { island_window(0) };
                    obj.set_prop("@hwnd", Val::Raw((h as u64).to_le_bytes().to_vec()));
                }
                unsafe { *out = h };
                S_OK
            }
            4 => S_OK,
            _ => return None,
        });
    }
    if *iid != IID_XAML_SOURCE_NATIVE && *iid != IID_XAML_SOURCE_NATIVE2 {
        return None;
    }
    Some(match slot {
        // AttachToWindow(HWND parent)
        3 => {
            let parent = f.int(1) as usize;
            if parent == 0 {
                return Some(crate::dlls::comobj::E_INVALIDARG);
            }
            if hwnd_of() != 0 {
                // Déjà attachée : E_UNEXPECTED, comme le décrit Learn.
                return Some(0x8000_FFFFu32 as i32);
            }
            let h = unsafe { island_window(parent) };
            if h == 0 {
                return Some(0x8000_4005u32 as i32); // E_FAIL
            }
            obj.set_prop("@hwnd", Val::Raw((h as u64).to_le_bytes().to_vec()));
            super::render::attach(h, obj.default_ptr());
            crate::log_info!(
                "xaml",
                "îlot XAML attaché : fenêtre {h:#x} dans {parent:#x}"
            );
            S_OK
        }
        // get_WindowHandle(HWND*)
        4 => {
            let out = f.int(1) as *mut usize;
            if out.is_null() {
                return Some(crate::dlls::comobj::E_POINTER);
            }
            unsafe { *out = hwnd_of() };
            S_OK
        }
        // PreTranslateMessage(const MSG*, BOOL* result) : rien de traité.
        5 if *iid == IID_XAML_SOURCE_NATIVE2 => {
            let out = f.int(2) as *mut i32;
            if !out.is_null() {
                unsafe { *out = 0 };
            }
            S_OK
        }
        _ => return None,
    })
}

/// Propriété de dépendance `Classe.NomProperty` : un objet par nom, gardé.
pub(super) fn dependency_property(class: &str, name: &str) -> usize {
    static DP: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);
    let mut dp = DP.lock().unwrap_or_else(|e| e.into_inner());
    let dp = dp.get_or_insert_with(HashMap::new);
    let key = format!("{class}.{name}");
    *dp.entry(key).or_insert_with(|| {
        let o = new_instance("Windows.UI.Xaml.DependencyProperty", 0);
        o.set_prop("Name", Val::Str(unsafe { super::new_hstring(name) }));
        o.set_prop("OwnerType", Val::Str(unsafe { super::new_hstring(class) }));
        o.default_ptr()
    })
}

/// Enfants visuels d'un objet du moteur : sa collection `Children`, ou son
/// `Content`.
pub(super) fn visual_children(p: usize) -> Vec<Val> {
    let Some(o) = (unsafe { super::engine_obj(p) }) else {
        return Vec::new();
    };
    if let Some(Val::Obj(ch)) = o.prop("Children") {
        if let Some(co) = unsafe { super::obj_of(ch) } {
            let st = co.state.lock().unwrap_or_else(|e| e.into_inner());
            return st.items.iter().map(|v| v.clone_val()).collect();
        }
    }
    match o.prop("Content") {
        Some(v @ Val::Obj(_)) => vec![v],
        _ => Vec::new(),
    }
}

/// Texte tapé dans un champ : la valeur simple, lue avant celle de la
/// propriété de dépendance (Forgejo #505).
pub(super) fn set_text_value(o: &Obj, _owner: &str, prop: &str, text: &str) {
    o.set_prop(prop, Val::Str(unsafe { super::new_hstring(text) }));
}

/// Lance l'événement `name` de `o` : chaque gestionnaire reçoit
/// Invoke(sender, args), l'expéditeur par l'interface `iface` et des
/// arguments neufs de classe `args_class` (Forgejo #505).
pub(super) fn fire(o: &Obj, name: &str, iface: &str, args_class: &str) {
    let handlers = o.handlers(name);
    if handlers.is_empty() {
        return;
    }
    let sender = outward(o, iface);
    let args = new_instance(args_class, 0);
    if sender != 0 {
        unsafe { super::add_ref(sender) };
        args.set_prop("OriginalSource", Val::Obj(sender));
    }
    if super::trace_on() {
        eprintln!(
            "winlux[xaml] {name} → {} ({} gestionnaire(s))",
            o.class,
            handlers.len()
        );
    }
    for h in handlers {
        unsafe {
            let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
                std::mem::transmute(super::vfn(h, 3));
            f(h, sender, args.default_ptr());
            super::release(h);
        }
    }
    args.release_self();
    if sender != 0 {
        unsafe { super::release(sender) };
    }
}

/// Lance `Loaded` (RoutedEventHandler.Invoke(sender, RoutedEventArgs))
/// sur un élément et ses enfants qui ne l'ont pas encore reçu.
fn fire_loaded(p: usize, depth: u32) {
    let Some(o) = (unsafe { super::engine_obj(p) }) else {
        return;
    };
    if depth > 64 || o.prop("@loaded").is_some() {
        return;
    }
    o.set_prop("@loaded", Val::Raw(vec![1]));
    let handlers = o.handlers("Loaded");
    if !handlers.is_empty() {
        let sender = outward(o, "Windows.UI.Xaml.IFrameworkElement");
        let args = new_instance("Windows.UI.Xaml.RoutedEventArgs", 0);
        if sender != 0 {
            unsafe { super::add_ref(sender) };
            args.set_prop("OriginalSource", Val::Obj(sender));
        }
        if super::trace_on() {
            eprintln!(
                "winlux[xaml] Loaded → {} ({} gestionnaire(s))",
                o.class,
                handlers.len()
            );
        }
        for h in handlers {
            unsafe {
                let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
                    std::mem::transmute(super::vfn(h, 3));
                f(h, sender, args.default_ptr());
                super::release(h);
            }
        }
        args.release_self();
        if sender != 0 {
            unsafe { super::release(sender) };
        }
    }
    for child in visual_children(p) {
        fire_loaded(child.as_obj(), depth + 1);
    }
}

/// Dernier XamlRoot créé (un îlot par fenêtre de OneDrive) : rendu aux
/// éléments qui n'en ont pas encore reçu.
static LAST_ROOT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// XamlRoot d'une source d'îlot, créé à la première demande : taille de la
/// fenêtre de l'îlot (800 × 600 tant qu'elle n'est pas attachée), échelle
/// 1, hôte visible.
fn xaml_root(source: &Obj) -> usize {
    if let Some(Val::Obj(r)) = source.prop("@root") {
        unsafe { super::release(r) };
        return r;
    }
    let r = new_instance("Windows.UI.Xaml.XamlRoot", 0);
    let hwnd = source
        .prop("@hwnd")
        .and_then(|v| v.as_raw_u64())
        .unwrap_or(0) as usize;
    let (w, h) = crate::dlls::gui::window_client_rect(hwnd)
        .filter(|r| r.right > r.left)
        .map(|r| ((r.right - r.left) as f32, (r.bottom - r.top) as f32))
        .unwrap_or((800.0, 600.0));
    let mut size = w.to_le_bytes().to_vec();
    size.extend_from_slice(&h.to_le_bytes());
    r.set_prop("Size", Val::Raw(size));
    r.set_prop(
        "RasterizationScale",
        Val::Raw(1.0f64.to_le_bytes().to_vec()),
    );
    r.set_prop("IsHostVisible", Val::Raw(vec![1]));
    let p = r.default_ptr();
    source.set_prop("@root", Val::Obj(p));
    LAST_ROOT.store(p, std::sync::atomic::Ordering::Release);
    p
}

/// DisplayInformation de la vue : un objet gardé, aux mesures de l'écran
/// (96 ppp, échelle 100 %). React Native y lit les dimensions qu'il donne
/// aux scripts (DeviceInfo).
fn display_information() -> usize {
    static DI: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let cur = DI.load(std::sync::atomic::Ordering::Acquire);
    if cur != 0 {
        return cur;
    }
    let o = new_instance("Windows.Graphics.Display.DisplayInformation", 0);
    let w = crate::dlls::user32::get_system_metrics(0).max(1) as u32;
    let h = crate::dlls::user32::get_system_metrics(1).max(1) as u32;
    o.set_prop("ScreenWidthInRawPixels", Val::Raw(w.to_le_bytes().to_vec()));
    o.set_prop(
        "ScreenHeightInRawPixels",
        Val::Raw(h.to_le_bytes().to_vec()),
    );
    o.set_prop("LogicalDpi", Val::Raw(96.0f32.to_le_bytes().to_vec()));
    o.set_prop("RawDpiX", Val::Raw(96.0f32.to_le_bytes().to_vec()));
    o.set_prop("RawDpiY", Val::Raw(96.0f32.to_le_bytes().to_vec()));
    o.set_prop("ResolutionScale", Val::Raw(100u32.to_le_bytes().to_vec()));
    o.set_prop(
        "RawPixelsPerViewPixel",
        Val::Raw(1.0f64.to_le_bytes().to_vec()),
    );
    // DisplayOrientations.Landscape = 1.
    o.set_prop("CurrentOrientation", Val::Raw(1u32.to_le_bytes().to_vec()));
    o.set_prop("NativeOrientation", Val::Raw(1u32.to_le_bytes().to_vec()));
    let p = o.default_ptr();
    match DI.compare_exchange(
        0,
        p,
        std::sync::atomic::Ordering::AcqRel,
        std::sync::atomic::Ordering::Acquire,
    ) {
        Ok(_) => p,
        Err(other) => {
            unsafe { super::release(p) };
            other
        }
    }
}

/// Événement routé `Classe.NomEvent` : un objet par nom, gardé.
fn routed_event(class: &str, name: &str) -> usize {
    static RE: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);
    let mut re = RE.lock().unwrap_or_else(|e| e.into_inner());
    let re = re.get_or_insert_with(HashMap::new);
    *re.entry(format!("{class}.{name}")).or_insert_with(|| {
        let o = new_instance("Windows.UI.Xaml.RoutedEvent", 0);
        o.set_prop("Name", Val::Str(unsafe { super::new_hstring(name) }));
        o.default_ptr()
    })
}

/// Pointeur (sans référence donnée) de l'événement routé `Classe.Nom`.
pub(super) fn routed_event_ptr(class: &str, name: &str) -> usize {
    routed_event(class, name)
}

/// Instance courante de `Windows.UI.Xaml.Application` (pointeur par
/// défaut, sans référence donnée).
static CURRENT_APP: Mutex<usize> = Mutex::new(0);

fn factory_call(c: &Call, class: &str) -> i32 {
    let t = table::get();
    let Some(cl) = t.classes.get(class) else {
        return E_NOTIMPL;
    };
    let name = c.method.name;
    let iface = c.iface.name;
    let params = &c.method.params;
    // Constructeur sans argument.
    if iface == ACTIVATION_FACTORY {
        let o = new_instance(class, 0);
        return c.out_obj(0, o.default_ptr());
    }
    // Fabrique composable : (…, outer, &inner, &résultat).
    if cl.composable.contains(&iface) && params.len() >= 3 {
        let n = params.len();
        let outer = c.raw(n - 3) as usize;
        let o = new_instance(class, outer);
        if super::trace_on() {
            eprintln!(
                "winlux[xaml] {class} composée : extérieur {outer:#x}, intérieur {:#x}",
                o.inner_ptr()
            );
        }
        created(class, o, c, n - 3);
        if outer != 0 {
            // Le résultat est vu à travers l'extérieur ; l'intérieur reste
            // à l'extérieur, qui le libère à sa destruction.
            c.out_obj(n - 2, o.inner_ptr());
            // `out_obj` a pris une référence pour l'intérieur ; le
            // résultat en prend une sur l'extérieur.
            unsafe { super::add_ref(outer) };
            let res = c.raw(n - 1) as *mut usize;
            if !res.is_null() {
                unsafe { *res = o.default_ptr() };
            }
            // La référence de création reste celle de l'intérieur.
            o.release_self();
            return S_OK;
        }
        c.out_obj(n - 2, 0);
        return c.out_obj(n - 1, o.default_ptr());
    }
    // Autre fabrique d'activation : objet neuf, arguments gardés comme
    // propriétés d'après leur nom de méthode inconnu.
    if cl.activatable.contains(&iface) {
        let n = params.len();
        let o = new_instance(class, 0);
        created(class, o, c, n - 1);
        return c.out_obj(n - 1, o.default_ptr());
    }
    // Statiques : événements routés (UIElement.PointerPressedEvent…), un
    // objet par nom, comme les propriétés de dépendance.
    if let Some(ev) = name
        .strip_prefix("get_")
        .and_then(|p| p.strip_suffix("Event"))
    {
        if params.len() == 1 && params[0].ty == "Windows.UI.Xaml.RoutedEvent" {
            let p = routed_event(class, ev);
            unsafe { super::add_ref(p) };
            return c.out_obj(0, p);
        }
    }
    if let Some(dp) = name
        .strip_prefix("get_")
        .and_then(|p| p.strip_suffix("Property"))
    {
        if params.len() == 1 {
            let p = dependency_property(class, dp);
            unsafe { super::add_ref(p) };
            return c.out_obj(0, p);
        }
    }
    statics(c, class)
        .or_else(|| attached(c, class))
        .unwrap_or_else(|| generic(c))
}

/// Valeur emballée (IPropertyValue, une référence) d'un paramètre de type
/// valeur de la table.
fn box_raw(code: u8, b: &[u8]) -> Option<usize> {
    let u = |n: usize| -> Option<u64> {
        let mut a = [0u8; 8];
        a[..n].copy_from_slice(b.get(..n)?);
        Some(u64::from_le_bytes(a))
    };
    let text = match code {
        b'd' => format!("9 {:x}", u(8)?),
        b'f' => format!("8 {:x}", u(4)?),
        b'i' | b'e' => format!("4 {}", u(4)? as u32 as i32),
        b'I' => format!("5 {}", u(4)? as u32),
        b'l' => format!("6 {}", u(8)? as i64),
        b'b' => format!("11 {}", (u(1)? != 0) as u8),
        _ => return None,
    };
    crate::dlls::property_value::decode(&text)
}

/// Octets (petit-boutiste) d'une valeur emballée numérique ou booléenne.
fn unbox_raw(p: usize) -> Option<Vec<u8>> {
    let text = unsafe { crate::dlls::property_value::encode(p) }?;
    let (ty, body) = text.split_once(' ')?;
    Some(match ty {
        "9" => u64::from_str_radix(body, 16).ok()?.to_le_bytes().to_vec(),
        "8" => u32::from_str_radix(body, 16).ok()?.to_le_bytes().to_vec(),
        "4" => body.parse::<i32>().ok()?.to_le_bytes().to_vec(),
        "5" => body.parse::<u32>().ok()?.to_le_bytes().to_vec(),
        "6" => body.parse::<i64>().ok()?.to_le_bytes().to_vec(),
        "11" => vec![(body == "1") as u8],
        _ => return None,
    })
}

/// Propriété attachée par ses accesseurs statiques : GetX(élément) et
/// SetX(élément, valeur) lisent et écrivent la propriété de dépendance X de
/// la classe sur l'élément, comme GetValue/SetValue (AutomationProperties,
/// Canvas, Grid…) (Forgejo #478).
fn attached(c: &Call, class: &str) -> Option<i32> {
    let params = &c.method.params;
    let name = c.method.name;
    if params.len() != 2 || params[0].code != b'o' || params[0].dir != b'>' {
        return None;
    }
    let (get, prop) = match (name.strip_prefix("Get"), name.strip_prefix("Set")) {
        (Some(p), _) if params[1].dir == b'<' => (true, p),
        (_, Some(p)) if params[1].dir == b'>' => (false, p),
        _ => return None,
    };
    let t = table::get();
    let cl = t.classes.get(class)?;
    let getter = format!("get_{prop}Property");
    let known = cl.statics.iter().any(|i| {
        t.iface(i)
            .is_some_and(|i| i.methods.iter().any(|m| m.name == getter))
    });
    if !known {
        return None;
    }
    let el = unsafe { super::engine_obj(c.raw(0) as usize) }?;
    let dp = dependency_property(class, prop);
    let key = dp_key(dp);
    if get {
        let v = el.prop(&key).unwrap_or_else(|| dp_default(dp));
        // Sortie d'un type valeur : la valeur gardée est emballée, comme
        // pour GetValue ; elle est déballée, ou vaut zéro.
        if params[1].code != b'o' {
            if let Val::Obj(p) = v {
                let raw = unbox_raw(p);
                return Some(c.out(1, raw.map(Val::Raw).as_ref()));
            }
        }
        Some(c.out(1, Some(&v)))
    } else {
        // Gardée emballée, comme SetValue : GetValue(XProperty) la rend
        // telle quelle au programme.
        let v = c.value(1);
        let v = match &v {
            Val::Raw(b) => box_raw(params[1].code, b).map(Val::Obj).unwrap_or(v),
            _ => v,
        };
        el.set_prop(&key, v);
        super::render::mark_dirty();
        Some(S_OK)
    }
}

/// Objet tout juste créé par une fabrique : `args` premiers paramètres de
/// la méthode (hors outer/inner/résultat).
fn created(class: &str, o: &'static Obj, c: &Call, args: usize) {
    if class == "Windows.UI.Xaml.Application" {
        let mut cur = CURRENT_APP.lock().unwrap_or_else(|e| e.into_inner());
        if *cur == 0 {
            *cur = o.default_ptr();
        }
    }
    if args == 0 {
        return;
    }
    // InputScopeName(nameValue) (Forgejo #477).
    if class == "Windows.UI.Xaml.Input.InputScopeName" {
        o.set_prop(
            "NameValue",
            Val::Raw((c.raw(0) as u32).to_le_bytes().to_vec()),
        );
        return;
    }
    // Deferral(handler) : IDeferralFactory est la fabrique d'activation de
    // la classe, l'appel arrive donc ici. Complete() appelle le délégué
    // gardé (Forgejo #464).
    if class == "Windows.Foundation.Deferral" {
        let h = c.raw(0) as usize;
        if h != 0 {
            unsafe { super::add_ref(h) };
            o.set_prop("@handler", Val::Obj(h));
        }
        return;
    }
    // CreateInstanceWithColor(color), CreateWithUriAndKind(…) : les
    // arguments deviennent les propriétés nommées dans le nom de méthode.
    let rest = ["CreateInstanceWith", "CreateWith"]
        .iter()
        .find_map(|p| c.method.name.strip_prefix(p));
    let names: Vec<&str> = rest.map(|r| r.split("And").collect()).unwrap_or_default();
    if names.len() == args {
        for (i, n) in names.iter().enumerate() {
            o.set_prop(n, c.value(i));
        }
    } else {
        super::not_served(c.iface.name, c.method.name, class);
    }
}

/// Objets propres à un thread XAML : gestionnaire, CoreWindow,
/// CoreDispatcher (pointeurs par défaut, gardés).
#[derive(Clone, Copy, Default)]
struct ThreadCore {
    manager: usize,
    window: usize,
    dispatcher: usize,
}

thread_local! {
    static CORE: std::cell::Cell<ThreadCore> = std::cell::Cell::new(ThreadCore::default());
}

/// Démarre XAML sur le thread courant (WindowsXamlManager
/// .InitializeForCurrentThread) : rend les objets du thread.
fn init_thread() -> ThreadCore {
    let mut core = CORE.with(|c| c.get());
    if core.manager == 0 {
        let thread = crate::dlls::coremessaging::current_thread();
        unsafe { crate::dlls::coremessaging::ensure_current_thread_queue() };
        let d = new_instance("Windows.UI.Core.CoreDispatcher", 0);
        d.set_prop("@thread", Val::Raw(thread.to_le_bytes().to_vec()));
        let w = new_instance("Windows.UI.Core.CoreWindow", 0);
        w.set_prop("Dispatcher", Val::Obj(d.default_ptr()));
        w.set_prop("Visible", Val::Raw(vec![0]));
        let m = new_instance("Windows.UI.Xaml.Hosting.WindowsXamlManager", 0);
        core = ThreadCore {
            manager: m.default_ptr(),
            window: w.default_ptr(),
            dispatcher: d.default_ptr(),
        };
        CORE.with(|c| c.set(core));
        crate::log_info!("xaml", "Windows.UI.Xaml : démarrée sur le thread {thread}");
    }
    core
}

/// DependencyProperty.UnsetValue : un objet unique.
fn unset_value() -> usize {
    static U: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *U.get_or_init(|| new_object("Windows.UI.Xaml.UnsetValue", Vec::new(), 0).default_ptr())
}

/// Propriété de dépendance enregistrée par le programme (Register,
/// RegisterAttached).
fn register_dp(c: &Call, attached: bool) -> i32 {
    let o = new_instance("Windows.UI.Xaml.DependencyProperty", 0);
    o.set_prop("Name", c.value(0));
    // TypeName : { HSTRING Name; TypeKind Kind } passé par pointeur.
    for (i, key) in [(1, "PropertyType"), (2, "OwnerType")] {
        let p = c.raw(i) as *const usize;
        if !p.is_null() {
            o.set_prop(key, Val::Str(unsafe { super::dup_hstring(*p) }));
        }
    }
    o.set_prop("Metadata", c.value(3));
    o.set_prop("@attached", Val::Raw(vec![attached as u8]));
    c.out_obj(4, o.default_ptr())
}

fn statics(c: &Call, class: &str) -> Option<i32> {
    if let Some(r) = super::storage::statics(c, class) {
        return Some(r);
    }
    match (class, c.method.name) {
        // XamlReader.Load(xaml) : petit balisage lu par Winlux (Forgejo #472).
        ("Windows.UI.Xaml.Markup.XamlReader", "Load" | "LoadWithInitialTemplateValidation") => {
            let text = c.value(0).text();
            match super::reader::load(&text) {
                Some(p) => {
                    let r = c.out_obj(1, p);
                    unsafe { super::release(p) };
                    Some(r)
                }
                None => {
                    crate::log_warn!(
                        "xaml",
                        "XamlReader.Load : balisage non lu « {} »",
                        text.chars().take(300).collect::<String>()
                    );
                    Some(0x8000_4005u32 as i32) // E_FAIL
                }
            }
        }
        // Pair d'automatisation d'un élément : un objet par élément, gardé
        // sur lui (Forgejo #477).
        (
            "Windows.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer",
            "FromElement" | "CreatePeerForElement",
        ) => {
            let el = c.raw(0) as usize;
            let Some(o) = (unsafe { super::engine_obj(el) }) else {
                return Some(c.out(1, None));
            };
            if let Some(v) = o.prop("@peer").filter(|v| v.as_obj() != 0) {
                return Some(c.out_obj(1, v.as_obj()));
            }
            let peer = new_instance(
                "Windows.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer",
                0,
            );
            // Pas de référence du pair vers son élément : pas de cycle.
            o.set_prop("@peer", Val::Obj(peer.default_ptr()));
            Some(c.out_obj(1, peer.default_ptr()))
        }
        // FontWeights.Xxx : FontWeight { UInt16 Weight }, valeurs de la
        // documentation publique de Windows.UI.Text.FontWeights (Forgejo #474).
        ("Windows.UI.Text.FontWeights", n) if n.starts_with("get_") => {
            let w: u16 = match &n[4..] {
                "Thin" => 100,
                "ExtraLight" => 200,
                "Light" => 300,
                "SemiLight" => 350,
                "Normal" => 400,
                "Medium" => 500,
                "SemiBold" => 600,
                "Bold" => 700,
                "ExtraBold" => 800,
                "Black" => 900,
                "ExtraBlack" => 950,
                _ => return None,
            };
            Some(c.out_raw(0, &w.to_le_bytes()))
        }
        // Windows.UI.Colors.Xxx : Color { A, R, G, B } (Forgejo #466).
        ("Windows.UI.Colors", n) if n.starts_with("get_") => {
            super::colors::named(&n[4..]).map(|argb| c.out_raw(0, &argb))
        }
        ("Windows.UI.ColorHelper", "FromArgb") => {
            let argb = [
                c.raw(0) as u8,
                c.raw(1) as u8,
                c.raw(2) as u8,
                c.raw(3) as u8,
            ];
            Some(c.out_raw(4, &argb))
        }
        // Rect vide : X et Y à +∞, largeur et hauteur à −∞ (Learn,
        // RectHelper.Empty).
        // Arbre visuel : pas encore de parents tenus (l'îlot n'a pas de
        // rendu) ; les enfants sont ceux de la collection Children.
        ("Windows.UI.Xaml.Media.VisualTreeHelper", "GetParent") => {
            // Le parent est rendu par out(), qui lui ajoute la référence
            // de l'appelant ; la valeur prêtée n'en retire aucune.
            let parent = super::render::visual_parent(c.raw(0) as usize).map(Val::Obj);
            let r = c.out(1, parent.as_ref());
            std::mem::forget(parent);
            Some(r)
        }
        ("Windows.UI.Xaml.Media.VisualTreeHelper", "GetChildrenCount") => {
            let n = visual_children(c.raw(0) as usize).len() as u32;
            Some(c.out_raw(1, &n.to_le_bytes()))
        }
        ("Windows.UI.Xaml.Media.VisualTreeHelper", "GetChild") => {
            let i = c.raw(1) as u32 as usize;
            match visual_children(c.raw(0) as usize).get(i) {
                Some(v) => Some(c.out(2, Some(v))),
                None => Some(c.out(2, None)),
            }
        }
        ("Windows.UI.Xaml.Media.VisualTreeHelper", "DisconnectChildrenRecursive") => Some(S_OK),
        ("Windows.UI.Xaml.RectHelper", "get_Empty") => {
            let mut b = Vec::with_capacity(16);
            for v in [
                f32::INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::NEG_INFINITY,
            ] {
                b.extend_from_slice(&v.to_le_bytes());
            }
            Some(c.out_raw(0, &b))
        }
        ("Windows.UI.Xaml.DependencyProperty", "Register") => Some(register_dp(c, false)),
        ("Windows.UI.Xaml.DependencyProperty", "RegisterAttached") => Some(register_dp(c, true)),
        ("Windows.UI.Xaml.DependencyProperty", "get_UnsetValue") => {
            let u = unset_value();
            unsafe { super::add_ref(u) };
            Some(c.out_obj(0, u))
        }
        ("Windows.UI.Xaml.Hosting.WindowsXamlManager", "InitializeForCurrentThread") => {
            let m = init_thread().manager;
            unsafe { super::add_ref(m) };
            Some(c.out_obj(0, m))
        }
        ("Windows.UI.Core.CoreWindow", "GetForCurrentThread") => {
            let w = CORE.with(|c| c.get()).window;
            if w != 0 {
                unsafe { super::add_ref(w) };
            }
            Some(c.out_obj(0, w))
        }
        (
            "Windows.Globalization.ApplicationLanguages",
            "get_Languages" | "get_ManifestLanguages" | "GetLanguagesForUser",
        ) => {
            // Une seule langue : celle de la session (GetUserDefaultLocaleName).
            let t = table::get();
            let ifaces = [
                "Windows.Foundation.Collections.IVectorView`1<HSTRING>",
                "Windows.Foundation.Collections.IIterable`1<HSTRING>",
            ]
            .iter()
            .filter_map(|n| t.iface_by_name.get(*n).copied())
            .collect();
            let v = super::new_object(
                "Windows.Foundation.Collections.IVectorView`1<HSTRING>",
                ifaces,
                0,
            );
            let tag = crate::intl::locale::current().name;
            v.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .items
                .push(Val::Str(unsafe { super::new_hstring(tag) }));
            let out = c.method.params.len() - 1;
            let r = c.out_obj(out, v.default_ptr());
            unsafe { super::release(v.default_ptr()) };
            Some(r)
        }
        ("Windows.Graphics.Display.DisplayInformation", "GetForCurrentView") => {
            Some(c.out_obj(0, display_information()))
        }
        ("Windows.UI.Xaml.Application", "get_Current") => {
            let cur = *CURRENT_APP.lock().unwrap_or_else(|e| e.into_inner());
            if cur != 0 {
                // L'application vue par l'extérieur s'il y en a un.
                // Le résultat est un IApplication : celui de l'extérieur
                // (QueryInterface), pas son pointeur brut, sinon l'appelant
                // prend la table d'une autre interface (Forgejo #349).
                let o = unsafe { super::obj_of(cur) }?;
                let p = outward(o, "Windows.UI.Xaml.IApplication");
                let r = c.out_obj(0, p);
                if p != 0 {
                    unsafe { super::release(p) };
                }
                return Some(r);
            }
            Some(c.out_obj(0, 0))
        }
        _ => None,
    }
}

/// Clé du sac de propriétés pour une propriété de dépendance.
pub(super) fn dp_key(dp: usize) -> String {
    format!("@dp:{:x}", unsafe { super::identity(dp) })
}

/// Valeur par défaut d'une propriété de dépendance (métadonnées), ou
/// objet nul.
fn dp_default(dp: usize) -> Val {
    let Some(d) = (unsafe { super::obj_of(dp) }) else {
        return Val::Obj(0);
    };
    let meta = d.prop("Metadata").map(|v| v.as_obj()).unwrap_or(0);
    let v = match unsafe { super::obj_of(meta) } {
        Some(m) => m.prop("DefaultValue").unwrap_or(Val::Obj(0)),
        None => Val::Obj(0),
    };
    if v.as_obj() != 0 {
        return v;
    }
    // Sans valeur par défaut, un type valeur vaut zéro (false, 0, 0.0…),
    // emballé ; le programme peut le déballer sans vérifier.
    let ty = d.prop("PropertyType").map(|v| v.text()).unwrap_or_default();
    if let Some(p) = zero_of(&ty) {
        return Val::Obj(p);
    }
    // Propriété intégrée (Canvas.Left, FrameworkElement.Width…) : son type
    // vient de l'accesseur de la table (Forgejo #485).
    let owner = d.prop("OwnerType").map(|v| v.text()).unwrap_or_default();
    let name = d.prop("Name").map(|v| v.text()).unwrap_or_default();
    match builtin_default(&owner, &name) {
        Some(p) => Val::Obj(p),
        None => v,
    }
}

/// Valeur par défaut emballée d'une propriété de dépendance intégrée de
/// type valeur, d'après le code de type de son accesseur (get_X d'une
/// interface de la classe ou de ses bases, ou GetX statique). Width et
/// Height valent NaN, MaxWidth et MaxHeight +∞, Opacity 1, comme le dit
/// la documentation publique de FrameworkElement et UIElement ; le reste
/// vaut zéro.
fn builtin_default(class: &str, name: &str) -> Option<usize> {
    let t = table::get();
    let getter = format!("get_{name}");
    let static_getter = format!("Get{name}");
    let mut cl = t.classes.get(class);
    let mut code = None;
    while let (Some(c), None) = (cl, code) {
        let instance = c
            .ifaces
            .iter()
            .filter_map(|i| t.iface(i))
            .flat_map(|i| i.methods.iter())
            .find(|m| m.name == getter);
        let stat = c
            .statics
            .iter()
            .filter_map(|i| t.iface(i))
            .flat_map(|i| i.methods.iter())
            .find(|m| m.name == static_getter);
        code = instance
            .or(stat)
            .and_then(|m| m.params.last())
            .filter(|p| p.dir == b'<')
            .map(|p| p.code);
        cl = t.classes.get(c.base);
    }
    let text = match (code?, name) {
        (b'd', "Width" | "Height") => format!("9 {:x}", f64::NAN.to_bits()),
        (b'd', "MaxWidth" | "MaxHeight") => format!("9 {:x}", f64::INFINITY.to_bits()),
        (b'd', "Opacity") => format!("9 {:x}", 1.0f64.to_bits()),
        (b'd', _) => "9 0".to_string(),
        (b'f', _) => "8 0".to_string(),
        (b'i' | b'e', _) => "4 0".to_string(),
        (b'I', _) => "5 0".to_string(),
        (b'l', _) => "6 0".to_string(),
        (b'b', _) => "11 0".to_string(),
        _ => return None,
    };
    crate::dlls::property_value::decode(&text)
}

/// Zéro emballé (IPropertyValue, une référence) d'un type primitif nommé
/// comme dans un TypeName.
fn zero_of(ty: &str) -> Option<usize> {
    let text = match ty.trim_start_matches("System.") {
        "Boolean" => "11 0",
        "UInt8" | "Byte" => "1 0",
        "Int16" => "2 0",
        "UInt16" => "3 0",
        "Int32" => "4 0",
        "UInt32" => "5 0",
        "Int64" => "6 0",
        "UInt64" => "7 0",
        "Single" => "8 00000000",
        "Double" => "9 0000000000000000",
        "Char16" | "Char" => "10 0",
        "TimeSpan" | "Windows.Foundation.TimeSpan" => "15 0",
        "DateTime" | "Windows.Foundation.DateTime" => "14 0",
        "Guid" => "16 00000000000000000000000000000000",
        "Windows.Foundation.Point" => "17 00000000,00000000",
        "Windows.Foundation.Size" => "18 00000000,00000000",
        "Windows.Foundation.Rect" => "19 00000000,00000000,00000000,00000000",
        _ => return None,
    };
    crate::dlls::property_value::decode(text)
}

/// Le DependencyObject tel que le voit le programme (l'extérieur s'il est
/// composé), avec une référence.
pub(super) fn outward(o: &Obj, iface: &str) -> usize {
    let t = table::get();
    let Some(info) = t.iface(iface) else { return 0 };
    if o.outer != 0 {
        return unsafe { super::query(o.outer, &info.iid) }.unwrap_or(0);
    }
    match o.iface_ptr(iface) {
        Some(p) => {
            o.add_ref_self();
            p
        }
        None => 0,
    }
}

/// SetValue / ClearValue : change la valeur, puis prévient le rappel des
/// métadonnées et les rappels inscrits, hors de tout verrou.
fn dp_set(o: &'static Obj, dp: usize, new: Option<Val>) {
    let key = dp_key(dp);
    let old = o.prop(&key).unwrap_or_else(|| dp_default(dp));
    let new_eff = match &new {
        Some(v) => v.clone_val(),
        None => dp_default(dp),
    };
    // La propriété simple du même nom (put_X, get_X) suit : SetValue et
    // put_X, ClearValue et get_X parlent de la même valeur ; un type valeur
    // emballé y est gardé déballé (Forgejo #492).
    let name = unsafe { super::obj_of(dp) }
        .and_then(|d| d.prop("Name"))
        .map(|v| v.text())
        .unwrap_or_default();
    let plain = new.as_ref().map(|v| match v {
        Val::Obj(p) if *p != 0 => unbox_raw(*p).map(Val::Raw).unwrap_or_else(|| v.clone_val()),
        _ => v.clone_val(),
    });
    {
        let mut s = o.state.lock().unwrap_or_else(|e| e.into_inner());
        match new {
            Some(v) => {
                s.props.insert(key.clone(), v);
            }
            None => {
                s.props.remove(&key);
            }
        }
        if !name.is_empty() {
            match plain {
                Some(v) => {
                    s.props.insert(name, v);
                }
                None => {
                    s.props.remove(&name);
                }
            }
        }
    }
    if super::map_key(&old) == super::map_key(&new_eff) {
        return;
    }
    let mut callbacks = Vec::new();
    if let Some(d) = unsafe { super::obj_of(dp) } {
        let meta = d.prop("Metadata").map(|v| v.as_obj()).unwrap_or(0);
        if let Some(m) = unsafe { super::obj_of(meta) } {
            if let Some(cb) = m.prop("Callback") {
                if cb.as_obj() != 0 {
                    callbacks.push((cb, true));
                }
            }
        }
    }
    for h in o.handlers(&format!("@dpcb:{key}")) {
        callbacks.push((Val::Obj(h), false));
        unsafe { super::release(h) };
    }
    if callbacks.is_empty() {
        return;
    }
    let args = new_instance("Windows.UI.Xaml.DependencyPropertyChangedEventArgs", 0);
    unsafe { super::add_ref(dp) };
    args.set_prop("Property", Val::Obj(dp));
    args.set_prop("OldValue", old);
    args.set_prop("NewValue", new_eff);
    let me = outward(o, "Windows.UI.Xaml.IDependencyObject");
    let a = args.default_ptr();
    for (cb, with_args) in &callbacks {
        let h = cb.as_obj();
        unsafe {
            if *with_args {
                // PropertyChangedCallback.Invoke(d, e)
                let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
                    std::mem::transmute(super::vfn(h, 3));
                f(h, me, a);
            } else {
                // DependencyPropertyChangedCallback.Invoke(sender, dp)
                let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
                    std::mem::transmute(super::vfn(h, 3));
                f(h, me, dp);
            }
        }
    }
    unsafe {
        if me != 0 {
            super::release(me);
        }
        super::release(a);
    }
}

fn dependency_object(c: &Call) -> Option<i32> {
    let o = c.obj;
    match (c.iface.name, c.method.name) {
        // UIElement.Measure(available) : taille voulue gardée pour
        // get_DesiredSize. Un texte se mesure avec sa police ; les autres
        // éléments valent leur Width/Height explicites, sinon zéro, plus
        // leur Padding ; le tout borné par la place offerte (Forgejo #493).
        ("Windows.UI.Xaml.IUIElement", "Measure") => {
            let avail = c.raw(0);
            let aw = f32::from_bits(avail as u32) as f64;
            let ah = f32::from_bits((avail >> 32) as u32) as f64;
            let pad = match o.prop("Padding") {
                Some(Val::Raw(ref b)) if b.len() >= 32 => {
                    let f = |i: usize| {
                        f64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]))
                    };
                    (f(0) + f(2), f(1) + f(3))
                }
                _ => (0.0, 0.0),
            };
            let explicit = |n: &str| o.prop(n).and_then(|v| v.as_f64()).filter(|v| v.is_finite());
            let (mut w, mut h) = if o.class.ends_with("TextBlock") {
                super::render::measure_text(o, aw - pad.0)
            } else if o.class.ends_with("TextBox") || o.class.ends_with("PasswordBox") {
                // Champ d'une ligne : 32 de haut, comme le dessine Winlux.
                (64.0, 32.0)
            } else {
                (0.0, 0.0)
            };
            w = explicit("Width").unwrap_or(w + pad.0);
            h = explicit("Height").unwrap_or(h + pad.1);
            if aw.is_finite() {
                w = w.min(aw);
            }
            if ah.is_finite() {
                h = h.min(ah);
            }
            let mut b = (w.max(0.0) as f32).to_le_bytes().to_vec();
            b.extend_from_slice(&(h.max(0.0) as f32).to_le_bytes());
            o.set_prop("@desired", Val::Raw(b));
            Some(S_OK)
        }
        ("Windows.UI.Xaml.IUIElement", "get_DesiredSize") => {
            let b = match o.prop("@desired") {
                Some(Val::Raw(ref b)) => b.clone(),
                _ => vec![0; 8],
            };
            Some(c.out_raw(0, &b))
        }
        // Control.Focus / UIElement.Focus(state) : l'élément prend le
        // focus clavier (Forgejo #489).
        (_, "Focus") if c.method.params.len() == 2 => {
            super::storage::set_focused(c.this);
            Some(c.out_raw(1, &[1]))
        }
        ("Windows.UI.Xaml.IDependencyObject", "GetValue" | "GetAnimationBaseValue") => {
            let dp = c.raw(0) as usize;
            let v = o.prop(&dp_key(dp)).unwrap_or_else(|| dp_default(dp));
            Some(c.out(1, Some(&v)))
        }
        ("Windows.UI.Xaml.IDependencyObject", "ReadLocalValue") => {
            let dp = c.raw(0) as usize;
            let v = o.prop(&dp_key(dp)).unwrap_or_else(|| {
                let u = unset_value();
                unsafe { super::add_ref(u) };
                Val::Obj(u)
            });
            Some(c.out(1, Some(&v)))
        }
        ("Windows.UI.Xaml.IDependencyObject", "SetValue") => {
            dp_set(o, c.raw(0) as usize, Some(c.value(1)));
            Some(S_OK)
        }
        ("Windows.UI.Xaml.IDependencyObject", "ClearValue") => {
            dp_set(o, c.raw(0) as usize, None);
            Some(S_OK)
        }
        ("Windows.UI.Xaml.IDependencyObject", "get_Dispatcher") => {
            let d = CORE.with(|c| c.get()).dispatcher;
            if d != 0 {
                unsafe { super::add_ref(d) };
            }
            Some(c.out_obj(0, d))
        }
        ("Windows.UI.Xaml.IDependencyObject2", "RegisterPropertyChangedCallback") => {
            let key = format!("@dpcb:{}", dp_key(c.raw(0) as usize));
            let h = c.raw(1) as usize;
            static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
            let token = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if h != 0 {
                unsafe { super::add_ref(h) };
                let mut s = o.state.lock().unwrap_or_else(|e| e.into_inner());
                s.events.push((token, key, h));
            }
            Some(c.out_raw(2, &token.to_le_bytes()))
        }
        // TransformToVisual(visual) : translation de la zone de cet élément
        // vers celle de `visual` (l'îlot si null), d'après le dernier
        // dessin ; React Native mesure ainsi ses vues (UIManager.measure)
        // avant de lancer l'action d'un bouton (Forgejo #531).
        ("Windows.UI.Xaml.IUIElement", "TransformToVisual") => {
            let from = super::render::area_of(o)
                .map(|a| (a[0], a[1]))
                .unwrap_or((0.0, 0.0));
            let to = unsafe { super::engine_obj(c.raw(0) as usize) }
                .and_then(super::render::area_of)
                .map(|a| (a[0], a[1]))
                .unwrap_or((0.0, 0.0));
            let t = new_instance("Windows.UI.Xaml.Media.MatrixTransform", 0);
            t.set_prop(
                "@offset",
                Val::Raw(
                    [from.0 - to.0, from.1 - to.1]
                        .iter()
                        .flat_map(|v| v.to_le_bytes())
                        .collect(),
                ),
            );
            let r = c.out_obj(1, t.default_ptr());
            t.release_self();
            Some(r)
        }
        (
            "Windows.UI.Xaml.Media.IGeneralTransform",
            "TransformPoint" | "TryTransform" | "TransformBounds",
        ) => {
            let (dx, dy) = match o.prop("@offset") {
                Some(Val::Raw(ref b)) if b.len() == 16 => (
                    f64::from_le_bytes(b[0..8].try_into().unwrap_or([0; 8])),
                    f64::from_le_bytes(b[8..16].try_into().unwrap_or([0; 8])),
                ),
                _ => (0.0, 0.0),
            };
            let Val::Raw(ref b) = c.value(0) else {
                return Some(0x8000_4005u32 as i32);
            };
            let f = |i: usize| {
                f32::from_le_bytes(
                    b.get(i * 4..i * 4 + 4)
                        .and_then(|s| s.try_into().ok())
                        .unwrap_or([0; 4]),
                )
            };
            let mut out = Vec::with_capacity(b.len());
            out.extend_from_slice(&((f(0) as f64 + dx) as f32).to_le_bytes());
            out.extend_from_slice(&((f(1) as f64 + dy) as f32).to_le_bytes());
            out.extend_from_slice(&b[8.min(b.len())..]);
            let r = c.out_raw(1, &out);
            if c.method.name == "TryTransform" {
                c.out_raw(2, &[1]);
            }
            Some(r)
        }
        // Capture du pointeur : toujours accordée (Forgejo #509).
        ("Windows.UI.Xaml.IUIElement", "CapturePointer") => Some(c.out_raw(1, &[1])),
        ("Windows.UI.Xaml.IUIElement", "ReleasePointerCapture" | "ReleasePointerCaptures") => {
            Some(S_OK)
        }
        // Point courant du pointeur, relatif à `relativeTo` (sa zone au
        // dernier dessin), sinon à l'îlot.
        ("Windows.UI.Xaml.Input.IPointerRoutedEventArgs", "GetCurrentPoint") => {
            let pos = match o.prop("@pos") {
                Some(Val::Raw(ref b)) if b.len() == 16 => (
                    f64::from_le_bytes(b[0..8].try_into().unwrap_or([0; 8])),
                    f64::from_le_bytes(b[8..16].try_into().unwrap_or([0; 8])),
                ),
                _ => (0.0, 0.0),
            };
            let origin = unsafe { super::engine_obj(c.raw(0) as usize) }
                .and_then(super::render::area_of)
                .map(|a| (a[0], a[1]))
                .unwrap_or((0.0, 0.0));
            let pressed =
                matches!(o.prop("@pressed"), Some(Val::Raw(ref b)) if b.first() == Some(&1));
            let props = new_instance("Windows.UI.Input.PointerPointProperties", 0);
            props.set_prop("IsLeftButtonPressed", Val::Raw(vec![pressed as u8]));
            props.set_prop("IsPrimary", Val::Raw(vec![1]));
            // PointerUpdateKind : LeftButtonPressed = 1, LeftButtonReleased = 2.
            props.set_prop(
                "PointerUpdateKind",
                Val::Raw((if pressed { 1u32 } else { 2 }).to_le_bytes().to_vec()),
            );
            let device = new_instance("Windows.Devices.Input.PointerDevice", 0);
            device.set_prop("PointerDeviceType", Val::Raw(2u32.to_le_bytes().to_vec()));
            let pt = new_instance("Windows.UI.Input.PointerPoint", 0);
            let mut b = ((pos.0 - origin.0) as f32).to_le_bytes().to_vec();
            b.extend_from_slice(&((pos.1 - origin.1) as f32).to_le_bytes());
            pt.set_prop("Position", Val::Raw(b.clone()));
            pt.set_prop("RawPosition", Val::Raw(b));
            pt.set_prop("PointerId", Val::Raw(1u32.to_le_bytes().to_vec()));
            pt.set_prop("IsInContact", Val::Raw(vec![pressed as u8]));
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            let us = START
                .get_or_init(std::time::Instant::now)
                .elapsed()
                .as_micros() as u64;
            pt.set_prop("Timestamp", Val::Raw(us.to_le_bytes().to_vec()));
            pt.set_prop("Properties", Val::Obj(props.default_ptr()));
            pt.set_prop("PointerDevice", Val::Obj(device.default_ptr()));
            let r = c.out_obj(1, pt.default_ptr());
            pt.release_self();
            Some(r)
        }
        // Gestionnaires d'événements routés, gardés par événement.
        ("Windows.UI.Xaml.IUIElement", "AddHandler") => {
            let key = format!("@re:{:x}", unsafe { super::identity(c.raw(0) as usize) });
            let h = c.raw(1) as usize;
            if h != 0 {
                unsafe { super::add_ref(h) };
                let mut s = o.state.lock().unwrap_or_else(|e| e.into_inner());
                s.events.push((0, key, h));
            }
            Some(S_OK)
        }
        ("Windows.UI.Xaml.IUIElement", "RemoveHandler") => {
            let key = format!("@re:{:x}", unsafe { super::identity(c.raw(0) as usize) });
            let h = c.raw(1) as usize;
            let mut s = o.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = s
                .events
                .iter()
                .position(|e| e.1 == key && unsafe { super::identity(e.2) == super::identity(h) })
            {
                let (_, _, old) = s.events.remove(i);
                drop(s);
                unsafe { super::release(old) };
            }
            Some(S_OK)
        }
        ("Windows.UI.Xaml.IDependencyObject2", "UnregisterPropertyChangedCallback") => {
            let token = c.raw(1) as i64;
            let mut s = o.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = s.events.iter().position(|e| e.0 == token) {
                let (_, _, h) = s.events.remove(i);
                drop(s);
                unsafe { super::release(h) };
            }
            Some(S_OK)
        }
        _ => None,
    }
}

/// Méthodes d'instance écrites à la main.
fn instance(c: &Call) -> Option<i32> {
    if let Some(r) = dependency_object(c) {
        return Some(r);
    }
    if let Some(r) = super::storage::instance(c) {
        return Some(r);
    }
    let o = c.obj;
    // XamlRoot : un élément placé dans un îlot en a un (Learn,
    // UIElement.XamlRoot) ; React Native lit sa taille et son échelle.
    if c.method.name == "get_XamlRoot" && c.method.params.len() == 1 {
        let v = o.prop("XamlRoot").or_else(|| {
            let r = LAST_ROOT.load(std::sync::atomic::Ordering::Acquire);
            (r != 0).then(|| {
                unsafe { super::add_ref(r) };
                Val::Obj(r)
            })
        });
        return Some(c.out(0, v.as_ref()));
    }
    // Taille calculée par la mise en page de l'îlot (render::layout).
    if matches!(c.method.name, "get_ActualWidth" | "get_ActualHeight") && c.method.params.len() == 1
    {
        let key = if c.method.name == "get_ActualWidth" {
            "@aw"
        } else {
            "@ah"
        };
        let v = o.prop(key).and_then(|v| v.as_f64()).unwrap_or(0.0);
        return Some(c.out_raw(0, &v.to_le_bytes()));
    }
    match (o.class.as_str(), c.method.name) {
        ("Windows.UI.Xaml.Hosting.DesktopWindowXamlSource", "put_Content") => {
            let content = c.raw(0) as usize;
            let root = xaml_root(o);
            if let Some(r) = unsafe { super::obj_of(root) } {
                r.set_prop("Content", c.value(0));
            }
            if let Some(e) = unsafe { super::obj_of(content) } {
                unsafe { super::add_ref(root) };
                e.set_prop("XamlRoot", Val::Obj(root));
            }
            o.set_prop("Content", c.value(0));
            // Le contenu entre dans l'arbre vivant : Loaded part pour lui et
            // ses descendants (Learn, FrameworkElement.Loaded), une fois.
            fire_loaded(content, 0);
            Some(S_OK)
        }
        ("Windows.UI.Core.CoreDispatcher", "get_HasThreadAccess") => {
            let mine = crate::dlls::coremessaging::current_thread();
            let owner = o.prop("@thread").and_then(|v| match v {
                Val::Raw(ref b) if b.len() == 4 => {
                    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                }
                _ => None,
            });
            Some(c.out_raw(0, &[(owner == Some(mine)) as u8]))
        }
        ("Windows.UI.Core.CoreDispatcher", "RunAsync" | "TryRunAsync") => {
            let owner = match o.prop("@thread") {
                Some(Val::Raw(ref b)) if b.len() == 4 => {
                    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                }
                _ => return Some(E_NOTIMPL),
            };
            let handler = c.raw(1) as usize;
            let posted = unsafe { crate::dlls::coremessaging::post_to_thread(owner, handler) };
            if !posted {
                crate::log_warn!(
                    "xaml",
                    "CoreDispatcher.RunAsync : file du thread {owner} introuvable"
                );
            }
            if c.method.name == "TryRunAsync" {
                // IAsyncOperation<bool> : pas encore d'objet ; le délégué
                // part quand même.
                return Some(generic_out_null(c, 2));
            }
            // L'action est rendue terminée : le délégué, lui, part par la
            // file du thread (limite connue, Forgejo #46).
            let out = c.raw(2) as *mut *mut std::ffi::c_void;
            Some(unsafe { crate::dlls::composition::completed_action(out) })
        }
        _ => None,
    }
}

fn generic_out_null(c: &Call, i: usize) -> i32 {
    c.out(i, None)
}

/// Appel d'une méthode de la table sur un objet du moteur.
pub fn call(c: &Call) -> i32 {
    if let Some(class) = c.obj.class.strip_prefix("factory:") {
        let class = class.to_string();
        return factory_call(c, &class);
    }
    instance(c).unwrap_or_else(|| generic(c))
}

#[cfg(test)]
pub fn dp_default_for_tests(dp: usize) -> Val {
    dp_default(dp)
}

#[cfg(test)]
pub fn dp_set_for_tests(o: &'static Obj, dp: usize, v: Val) {
    dp_set(o, dp, Some(v))
}
