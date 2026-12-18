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
pub fn factory(class: &str, ifaces: Vec<usize>) -> usize {
    static F: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);
    let mut f = F.lock().unwrap_or_else(|e| e.into_inner());
    let f = f.get_or_insert_with(HashMap::new);
    *f.entry(class.to_string())
        .or_insert_with(|| new_object(&format!("factory:{class}"), ifaces, 0).default_ptr())
}

/// Interfaces privées, absentes des métadonnées publiques, à servir par
/// un morceau « inconnu » (chaque appel noté, E_NOTIMPL). Vide : essayé
/// avec {EB24C20B-9816-4AC7-8CFF-36F67A118F4E}, que la bibliothèque WinUI 2
/// demande à ResourceDictionary, le tas était aussitôt abîmé sans aucun
/// appel par la vtable ; cette interface sert donc à atteindre les données
/// internes de l'objet, que Winlux ne peut pas imiter (Forgejo #46).
const OPAQUE: [Guid; 0] = [];

/// Interfaces hors table qu'un objet accepte.
pub fn extra_iface(obj: &Obj, iid: &Guid) -> Option<usize> {
    OPAQUE.contains(iid).then(|| obj.opaque_ptr(iid))
}

/// Propriété de dépendance `Classe.NomProperty` : un objet par nom, gardé.
fn dependency_property(class: &str, name: &str) -> usize {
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
    // Statiques.
    if let Some(dp) = name.strip_prefix("get_").and_then(|p| p.strip_suffix("Property")) {
        if params.len() == 1 {
            let p = dependency_property(class, dp);
            unsafe { super::add_ref(p) };
            return c.out_obj(0, p);
        }
    }
    statics(c, class).unwrap_or_else(|| generic(c))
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
    match (class, c.method.name) {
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
        ("Windows.UI.Xaml.Application", "get_Current") => {
            let cur = *CURRENT_APP.lock().unwrap_or_else(|e| e.into_inner());
            if cur != 0 {
                // L'application vue par l'extérieur s'il y en a un.
                let o = unsafe { super::obj_of(cur) }?;
                let p = if o.outer != 0 { o.outer } else { cur };
                unsafe { super::add_ref(p) };
                return Some(c.out_obj(0, p));
            }
            Some(c.out_obj(0, 0))
        }
        _ => None,
    }
}

/// Clé du sac de propriétés pour une propriété de dépendance.
fn dp_key(dp: usize) -> String {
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
    match zero_of(&ty) {
        Some(p) => Val::Obj(p),
        None => v,
    }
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
fn outward(o: &Obj, iface: &str) -> usize {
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
    let o = c.obj;
    match (o.class.as_str(), c.method.name) {
        ("Windows.UI.Core.CoreDispatcher", "get_HasThreadAccess") => {
            let mine = crate::dlls::coremessaging::current_thread();
            let owner = o.prop("@thread").and_then(|v| match v {
                Val::Raw(ref b) if b.len() == 4 => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                _ => None,
            });
            Some(c.out_raw(0, &[(owner == Some(mine)) as u8]))
        }
        ("Windows.UI.Core.CoreDispatcher", "RunAsync" | "TryRunAsync") => {
            let owner = match o.prop("@thread") {
                Some(Val::Raw(ref b)) if b.len() == 4 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                _ => return Some(E_NOTIMPL),
            };
            let handler = c.raw(1) as usize;
            let posted = unsafe { crate::dlls::coremessaging::post_to_thread(owner, handler) };
            if !posted {
                crate::log_warn!("xaml", "CoreDispatcher.RunAsync : file du thread {owner} introuvable");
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
