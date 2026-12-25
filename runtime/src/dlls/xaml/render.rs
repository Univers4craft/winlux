//! Dessin d'un îlot XAML : l'arbre posé dans `DesktopWindowXamlSource.Content`
//! est peint avec GDI dans la fenêtre de l'îlot à chaque WM_PAINT.
//!
//! Ce qui est dessiné aujourd'hui (Forgejo #46) : le fond des panneaux et
//! des bordures (pinceau uni), le texte des TextBlock (premier plan, taille
//! de police) et un anneau simple pour ProgressRing. Les positions sont
//! celles que le programme donne : Canvas.Left/Top et Width/Height (React
//! Native fait sa mise en page lui-même et les pose ainsi). Un élément sans
//! taille prend celle de son parent.

use super::classes::{dependency_property, dp_key, visual_children};
use super::{engine_obj, Obj, Val};
use crate::dlls::gui::Rect;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_TIMER: u32 = 0x0113;
const TIMER_ID: usize = 0x5741;

/// (fenêtre de l'îlot, source XAML).
static ISLANDS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
/// Un appel a changé l'arbre ou une propriété depuis le dernier dessin.
/// Champs de saisie dessinés : (îlot, élément, zone), pour les clics.
static FIELDS: Mutex<Vec<(usize, usize, Area)>> = Mutex::new(Vec::new());

/// Éléments dessinés, dans l'ordre du dessin : (îlot, élément, zone),
/// pour trouver celui sous le pointeur.
static HITS: Mutex<Vec<(usize, usize, Area)>> = Mutex::new(Vec::new());

thread_local! {
    static CURRENT_ISLAND: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

static DIRTY: AtomicBool = AtomicBool::new(true);

/// Méthodes qui changent ce qui est dessiné.
pub fn changes_tree(method: &str) -> bool {
    method.starts_with("put_")
        || matches!(
            method,
            "SetValue"
                | "ClearValue"
                | "Append"
                | "Insert"
                | "InsertAt"
                | "RemoveAt"
                | "RemoveAtEnd"
                | "Clear"
                | "SetAt"
                | "ReplaceAll"
        )
}

pub fn mark_dirty() {
    DIRTY.store(true, Ordering::Release);
}

/// Note la fenêtre d'un îlot et lance la minuterie qui le redessine quand
/// l'arbre change.
pub fn attach(hwnd: usize, source: usize) {
    ISLANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((hwnd, source));
    mark_dirty();
    crate::dlls::gui::set_timer(hwnd, TIMER_ID, 33, 0);
}

fn source_of(hwnd: usize) -> Option<usize> {
    ISLANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(h, _)| *h == hwnd)
        .map(|&(_, s)| s)
}

/// Messages de la fenêtre de l'îlot que le dessin traite.
pub unsafe fn island_message(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    match msg {
        // WM_LBUTTONUP : PointerReleased sur l'élément sous le pointeur.
        0x0202 => {
            let (x, y) = (
                (lp & 0xFFFF) as i16 as f64,
                ((lp >> 16) & 0xFFFF) as i16 as f64,
            );
            pointer_event(hwnd, x, y, false);
            crate::dlls::user32::release_capture();
            None
        }
        // WM_LBUTTONDOWN : un clic sur un champ de saisie lui donne le
        // focus, et le clavier à l'îlot (Forgejo #505) ; PointerPressed
        // part de l'élément sous le pointeur (Forgejo #509).
        0x0201 => {
            let (x, y) = (
                (lp & 0xFFFF) as i16 as f64,
                ((lp >> 16) & 0xFFFF) as i16 as f64,
            );
            pointer_event(hwnd, x, y, true);
            crate::dlls::user32::set_focus(hwnd);
            crate::dlls::user32::set_capture(hwnd);
            let hit = FIELDS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .rev()
                .find(|(h, _, a)| {
                    *h == hwnd && x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h.max(32.0)
                })
                .map(|f| f.1);
            if let Some(p) = hit {
                if !super::storage::is_focused(p) {
                    let old = super::storage::focused();
                    super::storage::set_focused(p);
                    if let Some(o) = old.and_then(|q| engine_obj(q)) {
                        super::classes::fire(
                            o,
                            "LostFocus",
                            "Windows.UI.Xaml.IUIElement",
                            "Windows.UI.Xaml.RoutedEventArgs",
                        );
                    }
                    if let Some(o) = engine_obj(p) {
                        super::classes::fire(
                            o,
                            "GotFocus",
                            "Windows.UI.Xaml.IUIElement",
                            "Windows.UI.Xaml.RoutedEventArgs",
                        );
                    }
                    mark_dirty();
                }
            }
            None
        }
        // WM_CHAR : le caractère va au champ de saisie qui a le focus ;
        // Retour arrière efface le dernier (Forgejo #505).
        0x0102 => {
            let Some(p) = super::storage::focused() else {
                return None;
            };
            let Some(o) = engine_obj(p) else { return None };
            let password = o.class.ends_with("PasswordBox");
            if !password && !o.class.ends_with("TextBox") {
                return None;
            }
            let (owner, prop) = if password {
                ("Windows.UI.Xaml.Controls.PasswordBox", "Password")
            } else {
                ("Windows.UI.Xaml.Controls.TextBox", "Text")
            };
            let mut text = value(o, owner, prop).map(|v| v.text()).unwrap_or_default();
            match wp as u32 {
                0x08 => {
                    text.pop();
                }
                c if c >= 0x20 && c != 0x7F => text.extend(char::from_u32(c)),
                _ => return Some(0),
            }
            super::classes::set_text_value(o, owner, prop, &text);
            if password {
                super::classes::fire(
                    o,
                    "PasswordChanging",
                    "Windows.UI.Xaml.Controls.IPasswordBox",
                    "Windows.UI.Xaml.Controls.PasswordBoxPasswordChangingEventArgs",
                );
                super::classes::fire(
                    o,
                    "PasswordChanged",
                    "Windows.UI.Xaml.IUIElement",
                    "Windows.UI.Xaml.RoutedEventArgs",
                );
            } else {
                super::classes::fire(
                    o,
                    "TextChanging",
                    "Windows.UI.Xaml.Controls.ITextBox",
                    "Windows.UI.Xaml.Controls.TextBoxTextChangingEventArgs",
                );
                super::classes::fire(
                    o,
                    "TextChanged",
                    "Windows.UI.Xaml.Controls.ITextBox",
                    "Windows.UI.Xaml.Controls.TextChangedEventArgs",
                );
            }
            mark_dirty();
            Some(0)
        }
        WM_TIMER if wp == TIMER_ID => {
            fire_rendering();
            // Le drapeau vaut pour tous les îlots : le premier dont la
            // minuterie le voit les remet tous en page et les redessine.
            if DIRTY.swap(false, Ordering::AcqRel) {
                let islands: Vec<usize> = ISLANDS
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .iter()
                    .map(|&(h, _)| h)
                    .collect();
                for h in islands {
                    layout_island(h);
                    crate::dlls::user32::invalidate_rect(h, std::ptr::null(), 1);
                }
            }
            Some(0)
        }
        WM_ERASEBKGND => Some(1),
        // WM_SIZE : nouvelle mise en page au prochain tour de minuterie.
        0x0005 => {
            mark_dirty();
            None
        }
        WM_PAINT => {
            let Some((hdc, _)) = crate::dlls::gui::begin_paint(hwnd) else {
                return Some(0);
            };
            let client = crate::dlls::gui::window_client_rect(hwnd).unwrap_or_default();
            let content = source_of(hwnd)
                .and_then(|s| super::obj_of(s))
                .and_then(|o| o.prop("Content"))
                .map(|v| v.as_obj())
                .unwrap_or(0);
            let area = Area {
                x: 0.0,
                y: 0.0,
                w: (client.right - client.left) as f64,
                h: (client.bottom - client.top) as f64,
            };
            // Pas de fond propre à l'îlot : là où l'arbre ne dessine rien,
            // ce qui est dessous reste visible (deux îlots se superposent
            // dans la fenêtre de OneDrive).
            if tree_trace() {
                eprintln!(
                    "winlux[xaml/dessin] îlot {hwnd:#x} {}×{} contenu {content:#x}",
                    area.w, area.h
                );
            }
            FIELDS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|f| f.0 != hwnd);
            HITS.lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|f| f.0 != hwnd);
            if content != 0 {
                CURRENT_ISLAND.with(|c| c.set(hwnd));
                paint(hdc, content, area, 0, 0xFFFF_FFFF);
            }
            crate::dlls::gui::end_paint(hwnd, hdc);
            Some(0)
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Nombre d'une valeur : octets bruts (f64 ou f32) ou valeur emballée.
fn number(v: &Val) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return Some(n);
    }
    let p = v.as_obj();
    if p == 0 {
        return None;
    }
    let text = unsafe { crate::dlls::property_value::encode(p) }?;
    let (ty, body) = text.split_once(' ')?;
    match ty {
        "9" => Some(f64::from_bits(u64::from_str_radix(body, 16).ok()?)),
        "8" => Some(f32::from_bits(u32::from_str_radix(body, 16).ok()?) as f64),
        "4" | "5" | "6" | "7" => body.parse().ok(),
        _ => None,
    }
}

/// Propriété `name` : celle posée par SetValue sur `Classe.NameProperty`
/// sinon celle posée par put_Name.
fn value(o: &Obj, class: &str, name: &str) -> Option<Val> {
    // La propriété simple suit SetValue et ClearValue (Forgejo #492) : elle
    // porte la dernière valeur, d'où qu'elle vienne.
    o.prop(name)
        .filter(|v| !matches!(v, Val::Obj(0)))
        .or_else(|| {
            let dp = dependency_property(class, name);
            o.prop(&dp_key(dp)).filter(|v| !matches!(v, Val::Obj(0)))
        })
}

fn num(o: &Obj, class: &str, name: &str) -> Option<f64> {
    value(o, class, name)
        .as_ref()
        .and_then(number)
        .filter(|n| n.is_finite())
}

/// Couleur ARGB d'un pinceau uni.
fn brush_color(v: Option<Val>) -> Option<u32> {
    let b = unsafe { engine_obj(v?.as_obj()) }?;
    match b.prop("Color")? {
        Val::Raw(ref c) if c.len() == 4 => {
            let alpha = b
                .prop("Opacity")
                .and_then(|o| o.as_f64())
                .unwrap_or(1.0)
                .clamp(0.0, 1.0);
            let a = (c[0] as f64 * alpha) as u32;
            Some(a << 24 | (c[1] as u32) << 16 | (c[2] as u32) << 8 | c[3] as u32)
        }
        _ => None,
    }
}

/// COLORREF (0x00BBGGRR) d'une couleur ARGB.
fn colorref(argb: u32) -> u32 {
    let (r, g, b) = ((argb >> 16) & 0xFF, (argb >> 8) & 0xFF, argb & 0xFF);
    b << 16 | g << 8 | r
}

fn rect(a: &Area) -> Rect {
    Rect {
        left: a.x.round() as i32,
        top: a.y.round() as i32,
        right: (a.x + a.w).round() as i32,
        bottom: (a.y + a.h).round() as i32,
    }
}

unsafe fn fill(hdc: usize, a: &Area, argb: u32) {
    if argb >> 24 == 0 || a.w <= 0.0 || a.h <= 0.0 {
        return;
    }
    let br = crate::dlls::gui::create_solid_brush(colorref(argb));
    let r = rect(a);
    crate::dlls::user32::fill_rect(hdc, &r, br);
    crate::dlls::gui::delete_object(br);
}

/// Texte d'un TextBlock : Text, sinon le texte de ses Run.
fn text_of(o: &Obj) -> String {
    let t = value(o, "Windows.UI.Xaml.Controls.TextBlock", "Text")
        .map(|v| v.text())
        .unwrap_or_default();
    if !t.is_empty() {
        return t;
    }
    let Some(Val::Obj(inl)) = o.prop("Inlines") else {
        return t;
    };
    let Some(list) = (unsafe { super::obj_of(inl) }) else {
        return t;
    };
    let items: Vec<usize> = list
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .items
        .iter()
        .map(|v| v.as_obj())
        .collect();
    items
        .into_iter()
        .filter_map(|p| unsafe { engine_obj(p) })
        .map(|r| r.prop("Text").map(|v| v.text()).unwrap_or_default())
        .collect()
}

unsafe fn draw_text(hdc: usize, o: &Obj, a: &Area) {
    let text = text_of(o);
    if text.is_empty() {
        return;
    }
    let size = font_size(o);
    let color = brush_color(value(o, "Windows.UI.Xaml.Controls.TextBlock", "Foreground"))
        .unwrap_or(0xFF20_2024);
    let font = text_font(o);
    let old = crate::dlls::gui::select_object(hdc, font);
    crate::dlls::gdi32::set_text_color(hdc, colorref(color));
    crate::dlls::gdi32::set_bk_mode(hdc, 1); // TRANSPARENT
    let w: Vec<u16> = text.encode_utf16().collect();
    let mut r = rect(a);
    if r.right <= r.left {
        r.right = r.left + 4096;
    }
    if r.bottom <= r.top {
        r.bottom = r.top + (size * 2.0) as i32;
    }
    // DT_WORDBREAK | DT_NOPREFIX
    crate::dlls::user32::draw_text_w(hdc, w.as_ptr(), w.len() as i32, &mut r, 0x10 | 0x800);
    crate::dlls::gui::select_object(hdc, old);
    crate::dlls::gui::delete_object(font);
}

fn font_size(o: &Obj) -> f64 {
    num(o, "Windows.UI.Xaml.Controls.TextBlock", "FontSize")
        .unwrap_or(14.0)
        .max(1.0)
}

/// Police GDI d'un texte : taille et graisse de l'élément, famille sans
/// empattement du système.
unsafe fn text_font(o: &Obj) -> usize {
    let weight = value(o, "Windows.UI.Xaml.Controls.TextBlock", "FontWeight")
        .and_then(|v| v.as_raw_u64())
        .map(|w| w as i32)
        .filter(|w| *w > 0)
        .unwrap_or(400);
    let face: Vec<u16> = "Sans".encode_utf16().chain([0]).collect();
    crate::dlls::gdi32::create_font_w(
        -(font_size(o).round() as i32),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        face.as_ptr(),
    )
}

/// Taille voulue d'un texte (UIElement.Measure) : son étendue avec sa
/// police, coupée en lignes à `max_w` si TextWrapping le demande ;
/// au moins une ligne de haut (Forgejo #46).
pub fn measure_text(o: &Obj, max_w: f64) -> (f64, f64) {
    let text = text_of(o);
    let line = (font_size(o) * 1.33).ceil();
    if text.is_empty() {
        return (0.0, line);
    }
    // TextWrapping : NoWrap = 1, Wrap = 2, WrapWholeWords = 3.
    let wrap = value(o, "Windows.UI.Xaml.Controls.TextBlock", "TextWrapping")
        .and_then(|v| v.as_raw_u64())
        .is_some_and(|w| w != 1);
    unsafe {
        let dc = crate::dlls::gdi32::create_compatible_dc(0);
        let font = text_font(o);
        let old = crate::dlls::gui::select_object(dc, font);
        let w: Vec<u16> = text.encode_utf16().collect();
        let limit = if wrap && max_w.is_finite() && max_w > 0.0 {
            max_w as i32
        } else {
            1 << 20
        };
        let mut r = Rect {
            left: 0,
            top: 0,
            right: limit,
            bottom: 0,
        };
        // DT_CALCRECT | DT_NOPREFIX, et DT_WORDBREAK si le texte se coupe.
        let flags = 0x400 | 0x800 | if wrap { 0x10 } else { 0x20 };
        crate::dlls::user32::draw_text_w(dc, w.as_ptr(), w.len() as i32, &mut r, flags);
        crate::dlls::gui::select_object(dc, old);
        crate::dlls::gui::delete_object(font);
        crate::dlls::gdi32::delete_dc(dc);
        (
            (r.right - r.left).max(0) as f64 + 1.0,
            ((r.bottom - r.top) as f64).max(line),
        )
    }
}

/// CompositionTarget.Rendering : une image par tour de minuterie, au plus
/// une toutes les 25 ms quel que soit le nombre d'îlots. React Native y
/// envoie ses événements groupés (toucher, défilement) au script
/// (Forgejo #515).
fn fire_rendering() {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let now = std::time::Instant::now();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|l| now.duration_since(l) < std::time::Duration::from_millis(25)) {
            return;
        }
        *last = Some(now);
    }
    let Some(f) = super::classes::existing_factory("Windows.UI.Xaml.Media.CompositionTarget")
    else {
        return;
    };
    let Some(o) = (unsafe { engine_obj(f) }) else {
        return;
    };
    let handlers = o.handlers("Rendering");
    if handlers.is_empty() {
        return;
    }
    let args = super::new_instance("Windows.UI.Xaml.Media.RenderingEventArgs", 0);
    // RenderingTime : TimeSpan, en centaines de nanosecondes.
    let ticks = (now.duration_since(*START.get_or_init(|| now)).as_nanos() / 100) as i64;
    args.set_prop("RenderingTime", Val::Raw(ticks.to_le_bytes().to_vec()));
    if super::trace_on() {
        eprintln!(
            "winlux[xaml] Rendering → {} gestionnaire(s)",
            handlers.len()
        );
    }
    for h in handlers {
        unsafe {
            let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
                std::mem::transmute(super::vfn(h, 3));
            f(h, 0, args.default_ptr());
            super::release(h);
        }
    }
    args.release_self();
}

/// Élément dessiné le plus haut sous (x, y) dans l'îlot `hwnd`.
fn hit_test(hwnd: usize, x: f64, y: f64) -> Option<usize> {
    HITS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .rev()
        .find(|(h, _, a)| *h == hwnd && x >= a.x && x < a.x + a.w && y >= a.y && y < a.y + a.h)
        .map(|f| f.1)
}

/// Parent visuel d'un élément, tel que le dernier dessin l'a vu.
pub(super) fn visual_parent(p: usize) -> Option<usize> {
    let o = unsafe { engine_obj(p) }?;
    match o.prop("@vparent") {
        Some(Val::Raw(ref b)) if b.len() == 8 => {
            Some(usize::from_le_bytes(b[..8].try_into().ok()?)).filter(|q| *q != 0)
        }
        _ => None,
    }
}

/// Zone d'un élément (x, y, largeur, hauteur) au dernier dessin.
pub(super) fn area_of(o: &Obj) -> Option<[f64; 4]> {
    match o.prop("@area") {
        Some(Val::Raw(ref b)) if b.len() == 32 => {
            let f = |i: usize| f64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
            Some([f(0), f(1), f(2), f(3)])
        }
        _ => None,
    }
}

/// PointerPressed ou PointerReleased : arguments neufs (source, pointeur,
/// position dans l'îlot), routés de l'élément touché jusqu'à la racine
/// vers les gestionnaires posés par AddHandler (Forgejo #509).
unsafe fn pointer_event(hwnd: usize, x: f64, y: f64, pressed: bool) {
    let Some(hit) = hit_test(hwnd, x, y) else {
        return;
    };
    let name = if pressed {
        "PointerPressed"
    } else {
        "PointerReleased"
    };
    let key = format!(
        "@re:{:x}",
        super::identity(super::classes::routed_event_ptr(
            "Windows.UI.Xaml.UIElement",
            name
        ))
    );
    let args = super::new_instance("Windows.UI.Xaml.Input.PointerRoutedEventArgs", 0);
    let src = engine_obj(hit)
        .map(|o| super::classes::outward(o, "Windows.UI.Xaml.IUIElement"))
        .unwrap_or(0);
    if src != 0 {
        super::add_ref(src);
        args.set_prop("OriginalSource", Val::Obj(src));
    }
    let ptr = super::new_instance("Windows.UI.Xaml.Input.Pointer", 0);
    ptr.set_prop("PointerId", Val::Raw(1u32.to_le_bytes().to_vec()));
    ptr.set_prop("PointerDeviceType", Val::Raw(2u32.to_le_bytes().to_vec())); // Mouse
    ptr.set_prop("IsInContact", Val::Raw(vec![pressed as u8]));
    args.set_prop("Pointer", Val::Obj(ptr.default_ptr()));
    args.set_prop("KeyModifiers", Val::Raw(0u32.to_le_bytes().to_vec()));
    args.set_prop("Handled", Val::Raw(vec![0]));
    args.set_prop(
        "@pos",
        Val::Raw([x, y].iter().flat_map(|v| v.to_le_bytes()).collect()),
    );
    args.set_prop("@pressed", Val::Raw(vec![pressed as u8]));
    if super::trace_on() {
        eprintln!(
            "winlux[xaml] {name} {x:.0},{y:.0} → {}",
            engine_obj(hit).map(|o| o.class.as_str()).unwrap_or("?")
        );
    }
    let Some(iid) = super::table::get()
        .delegates
        .get("Windows.UI.Xaml.Input.PointerEventHandler")
        .map(|d| d.0)
    else {
        args.release_self();
        return;
    };
    let boxed = crate::dlls::comobj::pinterface_iid(&format!(
        "pinterface({{61c17706-2d65-11e0-9ae8-d48564015472}};delegate({}))",
        crate::dlls::comobj::guid_str(&iid).to_lowercase()
    ));
    let mut cur = Some(hit);
    let mut guard = 0;
    while let Some(p) = cur {
        guard += 1;
        if guard > 256 {
            break;
        }
        let Some(o) = engine_obj(p) else { break };
        for h in o.handlers(&key) {
            // AddHandler reçoit le délégué comme IInspectable : son Invoke
            // est sur l'interface PointerEventHandler, pas au rang 3 de
            // IInspectable (GetIids).
            // C++/WinRT l'emballe dans un IReference<PointerEventHandler> :
            // get_Value (rang 6) rend le délégué.
            let d = super::query(h, &iid).or_else(|| {
                let r = super::query(h, &boxed)?;
                let get: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
                    std::mem::transmute(super::vfn(r, 6));
                let mut d = 0usize;
                let hr = get(r, &mut d);
                super::release(r);
                (hr >= 0 && d != 0).then_some(d)
            });
            if let Some(d) = d {
                let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 =
                    std::mem::transmute(super::vfn(d, 3));
                let sender = super::classes::outward(o, "Windows.UI.Xaml.IUIElement");
                f(d, sender, args.default_ptr());
                super::release(d);
            }
            super::release(h);
        }
        cur = visual_parent(p);
    }
    args.release_self();
}

/// Couleur ARGB `c` posée sur la couleur opaque `under` : couleur opaque.
fn blend(c: u32, under: u32) -> u32 {
    let a = c >> 24;
    let mix = |sh: u32| (((c >> sh) & 0xFF) * a + ((under >> sh) & 0xFF) * (255 - a)) / 255;
    0xFF00_0000 | mix(16) << 16 | mix(8) << 8 | mix(0)
}

/// Épaisseurs (gauche, haut, droite, bas) d'une Thickness gardée brute.
fn thickness(v: Option<Val>) -> Option<[f64; 4]> {
    match v? {
        Val::Raw(ref b) if b.len() >= 32 => {
            let f = |i: usize| f64::from_le_bytes(b[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
            Some([f(0), f(1), f(2), f(3)])
        }
        _ => None,
    }
}

/// Bordure : BorderBrush sur BorderThickness, quatre bandes pleines.
unsafe fn draw_border(hdc: usize, o: &Obj, a: &Area, under: u32) {
    const OWNERS: [&str; 3] = [
        "Windows.UI.Xaml.Controls.Border",
        "Windows.UI.Xaml.Controls.Grid",
        "Windows.UI.Xaml.Controls.Control",
    ];
    let color = OWNERS
        .iter()
        .find_map(|c| brush_color(value(o, c, "BorderBrush")));
    let Some(color) = color.filter(|c| c >> 24 != 0) else {
        return;
    };
    let Some([l, t, r, b]) = OWNERS
        .iter()
        .find_map(|c| thickness(value(o, c, "BorderThickness")))
    else {
        return;
    };
    let c = blend(color, under);
    fill(
        hdc,
        &Area {
            x: a.x,
            y: a.y,
            w: l,
            h: a.h,
        },
        c,
    );
    fill(
        hdc,
        &Area {
            x: a.x,
            y: a.y,
            w: a.w,
            h: t,
        },
        c,
    );
    fill(
        hdc,
        &Area {
            x: a.x + a.w - r,
            y: a.y,
            w: r,
            h: a.h,
        },
        c,
    );
    fill(
        hdc,
        &Area {
            x: a.x,
            y: a.y + a.h - b,
            w: a.w,
            h: b,
        },
        c,
    );
}

/// Champ de saisie : cadre gris, trait d'accent en bas quand il a le
/// focus, son texte ou, vide, son texte d'invite en gris.
unsafe fn draw_text_box(hdc: usize, o: &Obj, p: usize, a: &Area) {
    FIELDS.lock().unwrap_or_else(|e| e.into_inner()).push((
        CURRENT_ISLAND.with(|c| c.get()),
        p,
        *a,
    ));
    let focused = super::storage::is_focused(p);
    let frame = Area {
        x: a.x,
        y: a.y,
        w: a.w,
        h: a.h.max(32.0),
    };
    fill(hdc, &frame, 0xFFFF_FFFF);
    let line = 0xFF8A_8A8A;
    fill(
        hdc,
        &Area {
            x: frame.x,
            y: frame.y,
            w: frame.w,
            h: 1.0,
        },
        line,
    );
    fill(
        hdc,
        &Area {
            x: frame.x,
            y: frame.y,
            w: 1.0,
            h: frame.h,
        },
        line,
    );
    fill(
        hdc,
        &Area {
            x: frame.x + frame.w - 1.0,
            y: frame.y,
            w: 1.0,
            h: frame.h,
        },
        line,
    );
    let (bh, bc) = if focused {
        (2.0, 0xFF1F_6FB5)
    } else {
        (1.0, line)
    };
    fill(
        hdc,
        &Area {
            x: frame.x,
            y: frame.y + frame.h - bh,
            w: frame.w,
            h: bh,
        },
        bc,
    );
    let text = if o.class.ends_with("PasswordBox") {
        "\u{25CF}".repeat(
            value(o, "Windows.UI.Xaml.Controls.PasswordBox", "Password")
                .map(|v| v.text().chars().count())
                .unwrap_or(0),
        )
    } else {
        value(o, "Windows.UI.Xaml.Controls.TextBox", "Text")
            .map(|v| v.text())
            .unwrap_or_default()
    };
    let (shown, color) = if text.is_empty() {
        (
            value(o, "Windows.UI.Xaml.Controls.TextBox", "PlaceholderText")
                .map(|v| v.text())
                .unwrap_or_default(),
            0xFF6E_6E73,
        )
    } else {
        (text, 0xFF20_2024)
    };
    let font = text_font(o);
    let old = crate::dlls::gui::select_object(hdc, font);
    crate::dlls::gdi32::set_text_color(hdc, colorref(color));
    crate::dlls::gdi32::set_bk_mode(hdc, 1);
    let w: Vec<u16> = shown.encode_utf16().collect();
    let mut r = rect(&Area {
        x: frame.x + 10.0,
        y: frame.y,
        w: (frame.w - 20.0).max(0.0),
        h: frame.h,
    });
    // DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS
    crate::dlls::user32::draw_text_w(
        hdc,
        w.as_ptr(),
        w.len() as i32,
        &mut r,
        0x4 | 0x20 | 0x800 | 0x8000,
    );
    if focused && !w.is_empty() {
        // Curseur après le texte.
        let mut m = Rect {
            left: 0,
            top: 0,
            right: 1 << 20,
            bottom: 0,
        };
        crate::dlls::user32::draw_text_w(
            hdc,
            w.as_ptr(),
            w.len() as i32,
            &mut m,
            0x400 | 0x20 | 0x800,
        );
        let x = (frame.x + 10.0 + (m.right - m.left) as f64).min(frame.x + frame.w - 4.0);
        fill(
            hdc,
            &Area {
                x,
                y: frame.y + 7.0,
                w: 1.0,
                h: frame.h - 14.0,
            },
            0xFF20_2024,
        );
    }
    crate::dlls::gui::select_object(hdc, old);
    crate::dlls::gui::delete_object(font);
}

/// Anneau de chargement : un cercle fin à l'accent.
unsafe fn draw_ring(hdc: usize, a: &Area) {
    let d = a.w.min(a.h).max(0.0);
    if d < 4.0 {
        return;
    }
    let (cx, cy, rad) = (a.x + a.w / 2.0, a.y + a.h / 2.0, d / 2.0);
    let steps = 48;
    for i in 0..steps {
        let t = i as f64 / steps as f64 * std::f64::consts::TAU;
        let dot = Area {
            x: cx + rad * t.cos() - 1.5,
            y: cy + rad * t.sin() - 1.5,
            w: 3.0,
            h: 3.0,
        };
        fill(hdc, &dot, 0xFF1F_6FB5);
    }
}

/// Mise en page de l'îlot : chaque élément reçoit sa taille réelle
/// (ActualWidth/ActualHeight) ; SizeChanged est lancé là où elle change.
/// React Native y lit la taille de sa vue racine pour faire sa propre mise
/// en page.
unsafe fn layout_island(hwnd: usize) {
    let client = crate::dlls::gui::window_client_rect(hwnd).unwrap_or_default();
    let content = source_of(hwnd)
        .and_then(|s| super::obj_of(s))
        .and_then(|o| o.prop("Content"))
        .map(|v| v.as_obj())
        .unwrap_or(0);
    if content == 0 {
        return;
    }
    let mut changed = Vec::new();
    measure(
        content,
        (client.right - client.left) as f64,
        (client.bottom - client.top) as f64,
        0,
        &mut changed,
    );
    for (p, old, new) in changed {
        fire_size_changed(p, old, new);
    }
}

fn measure(
    p: usize,
    pw: f64,
    ph: f64,
    depth: u32,
    changed: &mut Vec<(usize, (f64, f64), (f64, f64))>,
) {
    let Some(o) = (unsafe { engine_obj(p) }) else {
        return;
    };
    if depth > 128 {
        return;
    }
    const FE: &str = "Windows.UI.Xaml.FrameworkElement";
    let left = num(o, "Windows.UI.Xaml.Controls.Canvas", "Left").unwrap_or(0.0);
    let top = num(o, "Windows.UI.Xaml.Controls.Canvas", "Top").unwrap_or(0.0);
    let w = num(o, FE, "Width").unwrap_or(pw - left).max(0.0);
    let h = num(o, FE, "Height").unwrap_or(ph - top).max(0.0);
    let old = (
        o.prop("@aw").and_then(|v| v.as_f64()).unwrap_or(0.0),
        o.prop("@ah").and_then(|v| v.as_f64()).unwrap_or(0.0),
    );
    if old != (w, h) {
        o.set_prop("@aw", Val::Raw(w.to_le_bytes().to_vec()));
        o.set_prop("@ah", Val::Raw(h.to_le_bytes().to_vec()));
        changed.push((p, old, (w, h)));
    }
    for child in visual_children(p) {
        measure(child.as_obj(), w, h, depth + 1, changed);
    }
}

fn size_bytes((w, h): (f64, f64)) -> Vec<u8> {
    let mut b = (w as f32).to_le_bytes().to_vec();
    b.extend_from_slice(&(h as f32).to_le_bytes());
    b
}

/// SizeChangedEventHandler.Invoke(sender, SizeChangedEventArgs).
fn fire_size_changed(p: usize, old: (f64, f64), new: (f64, f64)) {
    let Some(o) = (unsafe { engine_obj(p) }) else {
        return;
    };
    let handlers = o.handlers("SizeChanged");
    if handlers.is_empty() {
        return;
    }
    let sender = super::classes::outward(o, "Windows.UI.Xaml.IFrameworkElement");
    let args = super::new_instance("Windows.UI.Xaml.SizeChangedEventArgs", 0);
    args.set_prop("NewSize", Val::Raw(size_bytes(new)));
    args.set_prop("PreviousSize", Val::Raw(size_bytes(old)));
    if sender != 0 {
        unsafe { super::add_ref(sender) };
        args.set_prop("OriginalSource", Val::Obj(sender));
    }
    if super::trace_on() {
        eprintln!(
            "winlux[xaml] SizeChanged → {} {:.0}×{:.0}",
            o.class, new.0, new.1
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

/// WINLUX_XAML_TREE=1 : l'arbre dessiné est écrit sur la sortie d'erreur.
fn tree_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WINLUX_XAML_TREE").is_some_and(|v| v != "0"))
}

/// Peint `p` dans `parent` (zone de son parent), puis ses enfants.
unsafe fn paint(hdc: usize, p: usize, parent: Area, depth: u32, under: u32) {
    let Some(o) = engine_obj(p) else { return };
    if depth > 128 {
        return;
    }
    const FE: &str = "Windows.UI.Xaml.FrameworkElement";
    const UE: &str = "Windows.UI.Xaml.UIElement";
    // Visibility.Collapsed = 1.
    if value(o, UE, "Visibility").and_then(|v| v.as_raw_u64()) == Some(1) {
        if tree_trace() {
            eprintln!(
                "winlux[xaml/dessin] {:indent$}{} replié, enfants {}",
                "",
                o.class,
                visual_children(p).len(),
                indent = depth as usize * 2
            );
        }
        return;
    }
    let left = num(o, "Windows.UI.Xaml.Controls.Canvas", "Left").unwrap_or(0.0);
    let top = num(o, "Windows.UI.Xaml.Controls.Canvas", "Top").unwrap_or(0.0);
    let w = num(o, FE, "Width").unwrap_or(parent.w - left).max(0.0);
    let h = num(o, FE, "Height").unwrap_or(parent.h - top).max(0.0);
    let a = Area {
        x: parent.x + left,
        y: parent.y + top,
        w,
        h,
    };
    o.set_prop(
        "@area",
        Val::Raw(
            [a.x, a.y, a.w, a.h]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
        ),
    );
    if a.w > 0.0 && a.h > 0.0 {
        HITS.lock().unwrap_or_else(|e| e.into_inner()).push((
            CURRENT_ISLAND.with(|c| c.get()),
            p,
            a,
        ));
    }
    let class = o.class.as_str();
    let bg = brush_color(value(o, "Windows.UI.Xaml.Controls.Panel", "Background"))
        .or_else(|| brush_color(value(o, "Windows.UI.Xaml.Controls.Border", "Background")))
        .or_else(|| brush_color(value(o, "Windows.UI.Xaml.Controls.Control", "Background")));
    // Fond translucide : mêlé à ce qui est dessous (GDI n'a pas d'alpha).
    let mut under = under;
    if let Some(c) = bg.filter(|c| c >> 24 != 0) {
        under = blend(c, under);
        fill(hdc, &a, under);
    }
    draw_border(hdc, o, &a, under);
    if tree_trace() {
        let kids = visual_children(p).len();
        eprintln!(
            "winlux[xaml/dessin] {:indent$}{class} {:.0},{:.0} {:.0}×{:.0} fond {bg:x?} enfants {kids} « {} »",
            "",
            a.x,
            a.y,
            a.w,
            a.h,
            if class.ends_with("TextBlock") { text_of(o) } else { String::new() },
            indent = depth as usize * 2
        );
    }
    match class {
        "Windows.UI.Xaml.Controls.TextBlock" => draw_text(hdc, o, &a),
        "Windows.UI.Xaml.Controls.ProgressRing" | "Microsoft.UI.Xaml.Controls.ProgressRing" => {
            draw_ring(hdc, &a)
        }
        "Windows.UI.Xaml.Controls.TextBox" | "Windows.UI.Xaml.Controls.PasswordBox" => {
            draw_text_box(hdc, o, p, &a)
        }
        _ => {}
    }
    for child in visual_children(p) {
        if let Some(co) = engine_obj(child.as_obj()) {
            co.set_prop("@vparent", Val::Raw(p.to_le_bytes().to_vec()));
        }
        paint(hdc, child.as_obj(), a, depth + 1, under);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn colorref_inverse_rouge_et_bleu() {
        assert_eq!(super::colorref(0xFF11_2233), 0x0033_2211);
    }

    #[test]
    fn methodes_qui_redessinent() {
        assert!(super::changes_tree("put_Width"));
        assert!(super::changes_tree("SetValue"));
        assert!(super::changes_tree("Insert"));
        assert!(!super::changes_tree("get_Width"));
    }
}
