//! Essais du moteur d'objets XAML : appels par les vtables, comme le
//! ferait un programme.

use super::*;

type Qi = unsafe extern "win64" fn(usize, *const Guid, *mut usize) -> i32;
type Rel = unsafe extern "win64" fn(usize) -> u32;

unsafe fn slot(p: usize, k: usize) -> usize {
    *((*(p as *const usize)) as *const usize).add(k)
}

unsafe fn qi(p: usize, iface: &str) -> usize {
    let iid = table::get().iface(iface).unwrap().iid;
    let f: Qi = std::mem::transmute(slot(p, 0));
    let mut out = 0;
    assert_eq!(f(p, &iid, &mut out), 0, "{iface}");
    out
}

unsafe fn rel(p: usize) -> u32 {
    let f: Rel = std::mem::transmute(slot(p, 2));
    f(p)
}

fn method_slot(iface: &str, name: &str) -> usize {
    let i = table::get().iface(iface).unwrap();
    6 + i.methods.iter().position(|m| m.name == name).unwrap()
}

#[test]
fn objet_xaml_par_les_vtables() {
    unsafe {
        let iid = table::get().iface(classes::ACTIVATION_FACTORY).unwrap().iid;
        let mut fac = 0usize;
        let hr = activation_factory(
            "Windows.UI.Xaml.Media.SolidColorBrush",
            &iid as *const Guid as *const u8,
            &mut fac,
        );
        assert_eq!(hr, Some(0));
        // ActivateInstance
        let f: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(slot(fac, 6));
        let mut brush = 0usize;
        assert_eq!(f(fac, &mut brush), 0);
        assert_ne!(brush, 0);
        let scb = qi(brush, "Windows.UI.Xaml.Media.ISolidColorBrush");
        // put_Color / get_Color : struct de 4 octets passée par valeur.
        let put: unsafe extern "win64" fn(usize, u32) -> i32 = std::mem::transmute(slot(
            scb,
            method_slot("Windows.UI.Xaml.Media.ISolidColorBrush", "put_Color"),
        ));
        let get: unsafe extern "win64" fn(usize, *mut u32) -> i32 = std::mem::transmute(slot(
            scb,
            method_slot("Windows.UI.Xaml.Media.ISolidColorBrush", "get_Color"),
        ));
        assert_eq!(put(scb, 0xFF11_2233), 0);
        let mut c = 0u32;
        assert_eq!(get(scb, &mut c), 0);
        assert_eq!(c, 0xFF11_2233);
        // Propriété flottante héritée (IBrush.Opacity, f64 en xmm1).
        let br = qi(brush, "Windows.UI.Xaml.Media.IBrush");
        let put_o: unsafe extern "win64" fn(usize, f64) -> i32 = std::mem::transmute(slot(
            br,
            method_slot("Windows.UI.Xaml.Media.IBrush", "put_Opacity"),
        ));
        let get_o: unsafe extern "win64" fn(usize, *mut f64) -> i32 = std::mem::transmute(slot(
            br,
            method_slot("Windows.UI.Xaml.Media.IBrush", "get_Opacity"),
        ));
        assert_eq!(put_o(br, 0.25), 0);
        let mut o = 0.0f64;
        assert_eq!(get_o(br, &mut o), 0);
        assert_eq!(o, 0.25);
        // Nom de classe.
        let name: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(slot(br, 4));
        let mut h = 0usize;
        assert_eq!(name(br, &mut h), 0);
        assert_eq!(
            String::from_utf16_lossy(crate::dlls::electron_win32::hstring_slice(h)),
            "Windows.UI.Xaml.Media.SolidColorBrush"
        );
        rel(br);
        rel(scb);
        rel(brush);
    }
}

/// Objet extérieur minimal : renvoie tout à l'intérieur.
#[repr(C)]
struct Outer {
    vtbl: *const usize,
    inner: usize,
    refs: u32,
}

unsafe extern "win64" fn outer_qi(this: usize, iid: *const Guid, out: *mut usize) -> i32 {
    let o = &mut *(this as *mut Outer);
    if *iid == IID_IUNKNOWN {
        o.refs += 1;
        *out = this;
        return 0;
    }
    let f: Qi = std::mem::transmute(slot(o.inner, 0));
    f(o.inner, iid, out)
}
unsafe extern "win64" fn outer_add(this: usize) -> u32 {
    let o = &mut *(this as *mut Outer);
    o.refs += 1;
    o.refs
}
unsafe extern "win64" fn outer_rel(this: usize) -> u32 {
    let o = &mut *(this as *mut Outer);
    o.refs -= 1;
    o.refs
}

#[test]
fn application_composee_et_courante() {
    unsafe {
        let t = table::get();
        let fiid = t.iface("Windows.UI.Xaml.IApplicationFactory").unwrap().iid;
        let mut fac = 0usize;
        let hr = activation_factory(
            "Windows.UI.Xaml.Application",
            &fiid as *const Guid as *const u8,
            &mut fac,
        );
        assert_eq!(hr, Some(0));
        let vt: &'static [usize; 3] = Box::leak(Box::new([
            outer_qi as usize,
            outer_add as usize,
            outer_rel as usize,
        ]));
        let outer = Box::leak(Box::new(Outer {
            vtbl: vt.as_ptr(),
            inner: 0,
            refs: 1,
        }));
        let op = outer as *mut Outer as usize;
        let create: unsafe extern "win64" fn(usize, usize, *mut usize, *mut usize) -> i32 =
            std::mem::transmute(slot(fac, 6));
        let (mut inner, mut app) = (0usize, 0usize);
        assert_eq!(create(fac, op, &mut inner, &mut app), 0);
        assert_ne!(inner, 0);
        assert_ne!(app, 0);
        outer.inner = inner;
        // AddRef sur l'application passe par l'extérieur.
        let before = outer.refs;
        let add: Rel = std::mem::transmute(slot(app, 1));
        add(app);
        assert_eq!(outer.refs, before + 1);
        rel(app);
        // QueryInterface par l'intérieur (ce que fait l'extérieur pour une
        // interface qu'il n'a pas) : la référence rendue est à l'extérieur,
        // puisque son Release lui sera délégué.
        let before = outer.refs;
        let qi_inner: Qi = std::mem::transmute(slot(inner, 0));
        let aiid = t.iface("Windows.UI.Xaml.IApplication").unwrap().iid;
        let mut ia = 0usize;
        assert_eq!(qi_inner(inner, &aiid, &mut ia), 0);
        assert_eq!(outer.refs, before + 1);
        rel(ia);
        assert_eq!(outer.refs, before);
        // Application.Current rend l'IApplication de l'extérieur (son
        // QueryInterface), pas son pointeur brut (Forgejo #349).
        let siid = t.iface("Windows.UI.Xaml.IApplicationStatics").unwrap().iid;
        let mut st = 0usize;
        let f: Qi = std::mem::transmute(slot(fac, 0));
        assert_eq!(f(fac, &siid, &mut st), 0);
        let cur: unsafe extern "win64" fn(usize, *mut usize) -> i32 = std::mem::transmute(slot(
            st,
            method_slot("Windows.UI.Xaml.IApplicationStatics", "get_Current"),
        ));
        let mut c = 0usize;
        assert_eq!(cur(st, &mut c), 0);
        assert_ne!(c, op);
        assert_eq!(c, ia);
        rel(c);
    }
}

#[test]
fn ressources_de_l_application_jamais_nulles() {
    unsafe {
        let app = new_instance("Windows.UI.Xaml.Application", 0);
        let ia = app.iface_ptr("Windows.UI.Xaml.IApplication").unwrap();
        let get: unsafe extern "win64" fn(usize, *mut usize) -> i32 = std::mem::transmute(slot(
            ia,
            method_slot("Windows.UI.Xaml.IApplication", "get_Resources"),
        ));
        let mut rd = 0usize;
        assert_eq!(get(ia, &mut rd), 0);
        assert_ne!(rd, 0);
        let mut rd2 = 0usize;
        assert_eq!(get(ia, &mut rd2), 0);
        assert_eq!(rd, rd2, "la même collection à chaque lecture");
        // IMap<object, object> : Insert puis Lookup avec une clé chaîne
        // emballée différente mais de même texte.
        let m = qi(rd, "Windows.Foundation.Collections.IMap`2<object, object>");
        let im = "Windows.Foundation.Collections.IMap`2<object, object>";
        let insert: unsafe extern "win64" fn(usize, usize, usize, *mut u8) -> i32 =
            std::mem::transmute(slot(m, method_slot(im, "Insert")));
        let lookup: unsafe extern "win64" fn(usize, usize, *mut usize) -> i32 =
            std::mem::transmute(slot(m, method_slot(im, "Lookup")));
        let size: unsafe extern "win64" fn(usize, *mut u32) -> i32 =
            std::mem::transmute(slot(m, method_slot(im, "get_Size")));
        let k1 = crate::dlls::property_value::decode("12 0061").unwrap();
        let k2 = crate::dlls::property_value::decode("12 0061").unwrap();
        let mut replaced = 9u8;
        assert_eq!(insert(m, k1, rd, &mut replaced), 0);
        assert_eq!(replaced, 0);
        let mut n = 0u32;
        size(m, &mut n);
        assert_eq!(n, 1);
        let mut got = 0usize;
        assert_eq!(lookup(m, k2, &mut got), 0);
        assert_eq!(identity(got), identity(rd));
        rel(got);
        rel(m);
    }
}

static CALLS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

unsafe extern "win64" fn cb_qi(this: usize, _iid: *const Guid, out: *mut usize) -> i32 {
    *out = this;
    0
}
unsafe extern "win64" fn cb_ref(_this: usize) -> u32 {
    1
}
unsafe extern "win64" fn cb_invoke(_this: usize, d: usize, e: usize) -> i32 {
    assert_ne!(d, 0);
    assert_ne!(e, 0);
    CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    0
}

#[test]
fn propriete_de_dependance_enregistree() {
    unsafe {
        let t = table::get();
        let fac_of = |class: &str, iface: &str| {
            let iid = t.iface(iface).unwrap().iid;
            let mut f = 0usize;
            assert_eq!(
                activation_factory(class, &iid as *const Guid as *const u8, &mut f),
                Some(0)
            );
            f
        };
        // Métadonnées : valeur par défaut (chaîne emballée) et rappel.
        let pmf = fac_of(
            "Windows.UI.Xaml.PropertyMetadata",
            "Windows.UI.Xaml.IPropertyMetadataFactory",
        );
        let vt: &'static [usize; 4] = Box::leak(Box::new([
            cb_qi as usize,
            cb_ref as usize,
            cb_ref as usize,
            cb_invoke as usize,
        ]));
        let cb = Box::leak(Box::new(vt.as_ptr())) as *mut *const usize as usize;
        let def = crate::dlls::property_value::decode("12 0064").unwrap();
        let create: unsafe extern "win64" fn(
            usize,
            usize,
            usize,
            usize,
            *mut usize,
            *mut usize,
        ) -> i32 = std::mem::transmute(slot(
            pmf,
            method_slot(
                "Windows.UI.Xaml.IPropertyMetadataFactory",
                "CreateInstanceWithDefaultValueAndCallback",
            ),
        ));
        let (mut inner, mut meta) = (0usize, 0usize);
        assert_eq!(create(pmf, def, cb, 0, &mut inner, &mut meta), 0);
        assert_ne!(meta, 0);
        // Register(nom, type, propriétaire, métadonnées).
        let dps = fac_of(
            "Windows.UI.Xaml.DependencyProperty",
            "Windows.UI.Xaml.IDependencyPropertyStatics",
        );
        let name = new_hstring("Titre");
        let tn = [new_hstring("String"), 0usize];
        let register: unsafe extern "win64" fn(
            usize,
            usize,
            *const usize,
            *const usize,
            usize,
            *mut usize,
        ) -> i32 = std::mem::transmute(slot(
            dps,
            method_slot("Windows.UI.Xaml.IDependencyPropertyStatics", "Register"),
        ));
        let mut dp = 0usize;
        assert_eq!(
            register(dps, name, tn.as_ptr(), tn.as_ptr(), meta, &mut dp),
            0
        );
        assert_ne!(dp, 0);
        // Un objet XAML : valeur par défaut, puis SetValue qui prévient.
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let d = grid.iface_ptr("Windows.UI.Xaml.IDependencyObject").unwrap();
        let ido = "Windows.UI.Xaml.IDependencyObject";
        let get: unsafe extern "win64" fn(usize, usize, *mut usize) -> i32 =
            std::mem::transmute(slot(d, method_slot(ido, "GetValue")));
        let set: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
            std::mem::transmute(slot(d, method_slot(ido, "SetValue")));
        let mut v = 0usize;
        assert_eq!(get(d, dp, &mut v), 0);
        assert_eq!(boxed_text(v).as_deref(), Some("d"));
        let before = CALLS.load(std::sync::atomic::Ordering::SeqCst);
        let nv = crate::dlls::property_value::decode("12 0065").unwrap();
        assert_eq!(set(d, dp, nv), 0);
        assert_eq!(CALLS.load(std::sync::atomic::Ordering::SeqCst), before + 1);
        assert_eq!(get(d, dp, &mut v), 0);
        assert_eq!(boxed_text(v).as_deref(), Some("e"));
    }
}

#[test]
fn zero_emballe_pour_un_booleen_sans_defaut() {
    let dp = new_instance("Windows.UI.Xaml.DependencyProperty", 0);
    dp.set_prop("PropertyType", Val::Str(unsafe { new_hstring("Boolean") }));
    let v = classes::dp_default_for_tests(dp.default_ptr());
    assert_ne!(v.as_obj(), 0);
    assert_eq!(
        unsafe { crate::dlls::property_value::encode(v.as_obj()) }.as_deref(),
        Some("11 0")
    );
}

#[test]
fn source_d_ilot_et_interface_native() {
    unsafe {
        let src = new_instance("Windows.UI.Xaml.Hosting.DesktopWindowXamlSource", 0);
        let p = src.default_ptr();
        let native = crate::dlls::comobj::guid(
            0x3CBC_F1BF,
            0x2F76,
            0x4E9C,
            [0x96, 0xAB, 0xE8, 0x4B, 0x37, 0x97, 0x25, 0x54],
        );
        let f: Qi = std::mem::transmute(slot(p, 0));
        let mut n = 0usize;
        assert_eq!(f(p, &native, &mut n), 0);
        // get_WindowHandle avant AttachToWindow : nul.
        let get: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(slot(n, 4));
        let mut h = 7usize;
        assert_eq!(get(n, &mut h), 0);
        assert_eq!(h, 0);
        // AttachToWindow(0) refusé.
        let attach: unsafe extern "win64" fn(usize, usize) -> i32 = std::mem::transmute(slot(n, 3));
        assert_eq!(attach(n, 0), crate::dlls::comobj::E_INVALIDARG);
        // put_Content / get_Content par la table.
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let ui = grid.iface_ptr("Windows.UI.Xaml.IUIElement").unwrap();
        let ids = "Windows.UI.Xaml.Hosting.IDesktopWindowXamlSource";
        let put: unsafe extern "win64" fn(usize, usize) -> i32 =
            std::mem::transmute(slot(p, method_slot(ids, "put_Content")));
        let getc: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(slot(p, method_slot(ids, "get_Content")));
        assert_eq!(put(p, ui), 0);
        let mut c = 0usize;
        assert_eq!(getc(p, &mut c), 0);
        assert_eq!(c, ui);
    }
}

#[test]
fn reference_faible_d_un_objet_xaml() {
    unsafe {
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let p = grid.default_ptr();
        let f: Qi = std::mem::transmute(slot(p, 0));
        let mut src = 0usize;
        assert_eq!(
            f(
                p,
                &crate::dlls::weak_ref::IID_IWEAK_REFERENCE_SOURCE,
                &mut src
            ),
            0
        );
        let get: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(slot(src, 3));
        let mut w = 0usize;
        assert_eq!(get(src, &mut w), 0);
        assert_ne!(w, 0);
        // IWeakReference::Resolve(riid, out) à l'entrée 3.
        let resolve: unsafe extern "win64" fn(usize, *const Guid, *mut usize) -> i32 =
            std::mem::transmute(slot(w, 3));
        let iid = table::get()
            .iface("Windows.UI.Xaml.IUIElement")
            .unwrap()
            .iid;
        let mut back = 0usize;
        assert_eq!(resolve(w, &iid, &mut back), 0);
        assert_eq!(back, grid.iface_ptr("Windows.UI.Xaml.IUIElement").unwrap());
    }
}

#[test]
fn setvalue_sur_une_propriete_integree_sans_valeur() {
    // Propriété de dépendance d'une classe (sans métadonnées) : l'ancienne
    // valeur est un objet nul, que la comparaison doit accepter.
    let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
    let dp = new_instance("Windows.UI.Xaml.DependencyProperty", 0);
    classes::dp_set_for_tests(grid, dp.default_ptr(), Val::Obj(0));
    classes::dp_set_for_tests(grid, dp.default_ptr(), Val::Raw(vec![1, 0, 0, 0]));
}

static DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

unsafe extern "win64" fn done_invoke(_this: usize) -> i32 {
    DONE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    0
}

/// Forgejo #464 : Deferral(handler) par sa fabrique d'activation, puis
/// Complete() appelle le délégué une seule fois.
#[test]
fn report_appelle_son_delegue() {
    unsafe {
        let iface = "Windows.Foundation.IDeferralFactory";
        let iid = table::get().iface(iface).unwrap().iid;
        let mut f = 0usize;
        assert_eq!(
            activation_factory(
                "Windows.Foundation.Deferral",
                &iid as *const Guid as *const u8,
                &mut f
            ),
            Some(0)
        );
        let vt: &'static [usize; 4] = Box::leak(Box::new([
            cb_qi as usize,
            cb_ref as usize,
            cb_ref as usize,
            done_invoke as usize,
        ]));
        let handler = Box::leak(Box::new(vt.as_ptr())) as *mut *const usize as usize;
        let create: unsafe extern "win64" fn(usize, usize, *mut usize) -> i32 =
            std::mem::transmute(slot(f, method_slot(iface, "Create")));
        let mut d = 0usize;
        assert_eq!(create(f, handler, &mut d), 0);
        assert_ne!(d, 0);
        let complete: unsafe extern "win64" fn(usize) -> i32 = std::mem::transmute(slot(
            d,
            method_slot("Windows.Foundation.IDeferral", "Complete"),
        ));
        assert_eq!(complete(d), 0);
        assert_eq!(complete(d), 0);
        assert_eq!(DONE.load(std::sync::atomic::Ordering::SeqCst), 1);
        rel(d);
    }
}

/// Forgejo #478 : Canvas.SetLeft puis Canvas.GetLeft rendent la valeur,
/// la même que la propriété de dépendance LeftProperty.
#[test]
fn propriete_attachee_par_ses_accesseurs() {
    unsafe {
        let iface = "Windows.UI.Xaml.Controls.ICanvasStatics";
        let iid = table::get().iface(iface).unwrap().iid;
        let mut f = 0usize;
        assert_eq!(
            activation_factory(
                "Windows.UI.Xaml.Controls.Canvas",
                &iid as *const Guid as *const u8,
                &mut f
            ),
            Some(0)
        );
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let el = grid.iface_ptr("Windows.UI.Xaml.IUIElement").unwrap();
        let set: unsafe extern "win64" fn(usize, usize, f64) -> i32 =
            std::mem::transmute(slot(f, method_slot(iface, "SetLeft")));
        let get: unsafe extern "win64" fn(usize, usize, *mut f64) -> i32 =
            std::mem::transmute(slot(f, method_slot(iface, "GetLeft")));
        let mut v = -1.0f64;
        assert_eq!(get(f, el, &mut v), 0);
        assert_eq!(v, 0.0);
        assert_eq!(set(f, el, 12.5), 0);
        assert_eq!(get(f, el, &mut v), 0);
        assert_eq!(v, 12.5);
        let dp = classes::dependency_property("Windows.UI.Xaml.Controls.Canvas", "Left");
        // Gardée emballée, comme SetValue : GetValue rend un double emballé.
        let kept = grid.prop(&classes::dp_key(dp)).unwrap();
        assert_eq!(
            crate::dlls::property_value::encode(kept.as_obj()).as_deref(),
            Some(format!("9 {:016x}", 12.5f64.to_bits()).as_str())
        );
    }
}

/// Forgejo #485 : GetValue d'une propriété intégrée jamais écrite rend un
/// zéro emballé de son type (Canvas.Left : double), pas un objet nul.
#[test]
fn defaut_emballe_d_une_propriete_integree() {
    unsafe {
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let d = grid.iface_ptr("Windows.UI.Xaml.IDependencyObject").unwrap();
        let ido = "Windows.UI.Xaml.IDependencyObject";
        let get: unsafe extern "win64" fn(usize, usize, *mut usize) -> i32 =
            std::mem::transmute(slot(d, method_slot(ido, "GetValue")));
        let mut v = 0usize;
        let left = classes::dependency_property("Windows.UI.Xaml.Controls.Canvas", "Left");
        assert_eq!(get(d, left, &mut v), 0);
        assert_eq!(
            crate::dlls::property_value::encode(v).as_deref(),
            Some("9 0000000000000000")
        );
        rel(v);
        let width = classes::dependency_property("Windows.UI.Xaml.FrameworkElement", "Width");
        assert_eq!(get(d, width, &mut v), 0);
        assert_eq!(
            crate::dlls::property_value::encode(v),
            Some(format!("9 {:x}", f64::NAN.to_bits()))
        );
        rel(v);
    }
}

/// Forgejo #486 : FromElement rend un pointeur IAutomationPeer (interface
/// par défaut d'AutomationPeer, type déclaré), le même à chaque appel.
#[test]
fn pair_d_automatisation_par_son_interface_declaree() {
    unsafe {
        let iface = "Windows.UI.Xaml.Automation.Peers.IFrameworkElementAutomationPeerStatics";
        let iid = table::get().iface(iface).unwrap().iid;
        let mut f = 0usize;
        assert_eq!(
            activation_factory(
                "Windows.UI.Xaml.Automation.Peers.FrameworkElementAutomationPeer",
                &iid as *const Guid as *const u8,
                &mut f
            ),
            Some(0)
        );
        let from: unsafe extern "win64" fn(usize, usize, *mut usize) -> i32 =
            std::mem::transmute(slot(f, method_slot(iface, "FromElement")));
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let el = grid.iface_ptr("Windows.UI.Xaml.IUIElement").unwrap();
        let (mut a, mut b) = (0usize, 0usize);
        assert_eq!(from(f, el, &mut a), 0);
        assert_eq!(from(f, el, &mut b), 0);
        assert_eq!(a, b);
        let ap = qi(a, "Windows.UI.Xaml.Automation.Peers.IAutomationPeer");
        assert_eq!(ap, a);
        rel(ap);
        rel(a);
        rel(b);
    }
}

/// Forgejo #492 : put_Visibility puis ClearValue(VisibilityProperty) rend
/// l'élément visible ; SetValue se lit par get_X.
#[test]
fn propriete_simple_et_de_dependance_meme_valeur() {
    unsafe {
        let grid = new_instance("Windows.UI.Xaml.Controls.Grid", 0);
        let ue = grid.iface_ptr("Windows.UI.Xaml.IUIElement").unwrap();
        let put: unsafe extern "win64" fn(usize, i32) -> i32 = std::mem::transmute(slot(
            ue,
            method_slot("Windows.UI.Xaml.IUIElement", "put_Visibility"),
        ));
        assert_eq!(put(ue, 1), 0);
        assert_eq!(
            grid.prop("Visibility").and_then(|v| v.as_raw_u64()),
            Some(1)
        );
        let d = grid.iface_ptr("Windows.UI.Xaml.IDependencyObject").unwrap();
        let ido = "Windows.UI.Xaml.IDependencyObject";
        let clear: unsafe extern "win64" fn(usize, usize) -> i32 =
            std::mem::transmute(slot(d, method_slot(ido, "ClearValue")));
        let dp = classes::dependency_property("Windows.UI.Xaml.UIElement", "Visibility");
        assert_eq!(clear(d, dp), 0);
        assert!(grid.prop("Visibility").is_none());
        let set: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
            std::mem::transmute(slot(d, method_slot(ido, "SetValue")));
        let w = classes::dependency_property("Windows.UI.Xaml.FrameworkElement", "Width");
        let v = crate::dlls::property_value::decode(&format!("9 {:x}", 40.0f64.to_bits())).unwrap();
        assert_eq!(set(d, w, v), 0);
        assert_eq!(grid.prop("Width").and_then(|v| v.as_f64()), Some(40.0));
        rel(v);
    }
}
