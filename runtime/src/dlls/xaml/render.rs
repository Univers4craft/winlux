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
static DIRTY: AtomicBool = AtomicBool::new(true);

/// Méthodes qui changent ce qui est dessiné.
pub fn changes_tree(method: &str) -> bool {
    method.starts_with("put_")
        || matches!(
            method,
            "SetValue" | "ClearValue" | "Append" | "Insert" | "InsertAt" | "RemoveAt" | "RemoveAtEnd" | "Clear" | "SetAt" | "ReplaceAll"
        )
}

pub fn mark_dirty() {
    DIRTY.store(true, Ordering::Release);
}

/// Note la fenêtre d'un îlot et lance la minuterie qui le redessine quand
/// l'arbre change.
pub fn attach(hwnd: usize, source: usize) {
    ISLANDS.lock().unwrap_or_else(|e| e.into_inner()).push((hwnd, source));
    mark_dirty();
    crate::dlls::gui::set_timer(hwnd, TIMER_ID, 100, 0);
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
pub unsafe fn island_message(hwnd: usize, msg: u32, wp: usize) -> Option<isize> {
    match msg {
        WM_TIMER if wp == TIMER_ID => {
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
            let Some((hdc, _)) = crate::dlls::gui::begin_paint(hwnd) else { return Some(0) };
            let client = crate::dlls::gui::window_client_rect(hwnd).unwrap_or_default();
            let content = source_of(hwnd)
                .and_then(|s| super::obj_of(s))
                .and_then(|o| o.prop("Content"))
                .map(|v| v.as_obj())
                .unwrap_or(0);
            let area = Area { x: 0.0, y: 0.0, w: (client.right - client.left) as f64, h: (client.bottom - client.top) as f64 };
            // Pas de fond propre à l'îlot : là où l'arbre ne dessine rien,
            // ce qui est dessous reste visible (deux îlots se superposent
            // dans la fenêtre de OneDrive).
            if tree_trace() {
                eprintln!("winlux[xaml/dessin] îlot {hwnd:#x} {}×{} contenu {content:#x}", area.w, area.h);
            }
            if content != 0 {
                paint(hdc, content, area, 0);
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
    o.prop(name).filter(|v| !matches!(v, Val::Obj(0))).or_else(|| {
        let dp = dependency_property(class, name);
        o.prop(&dp_key(dp)).filter(|v| !matches!(v, Val::Obj(0)))
    })
}

fn num(o: &Obj, class: &str, name: &str) -> Option<f64> {
    value(o, class, name).as_ref().and_then(number).filter(|n| n.is_finite())
}

/// Couleur ARGB d'un pinceau uni.
fn brush_color(v: Option<Val>) -> Option<u32> {
    let b = unsafe { engine_obj(v?.as_obj()) }?;
    match b.prop("Color")? {
        Val::Raw(ref c) if c.len() == 4 => {
            let alpha = b.prop("Opacity").and_then(|o| o.as_f64()).unwrap_or(1.0).clamp(0.0, 1.0);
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
    Rect { left: a.x.round() as i32, top: a.y.round() as i32, right: (a.x + a.w).round() as i32, bottom: (a.y + a.h).round() as i32 }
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
    let t = value(o, "Windows.UI.Xaml.Controls.TextBlock", "Text").map(|v| v.text()).unwrap_or_default();
    if !t.is_empty() {
        return t;
    }
    let Some(Val::Obj(inl)) = o.prop("Inlines") else { return t };
    let Some(list) = (unsafe { super::obj_of(inl) }) else { return t };
    let items: Vec<usize> = list.state.lock().unwrap_or_else(|e| e.into_inner()).items.iter().map(|v| v.as_obj()).collect();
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
    let size = num(o, "Windows.UI.Xaml.Controls.TextBlock", "FontSize").unwrap_or(14.0).max(1.0);
    let color = brush_color(value(o, "Windows.UI.Xaml.Controls.TextBlock", "Foreground")).unwrap_or(0xFF20_2024);
    let weight = value(o, "Windows.UI.Xaml.Controls.TextBlock", "FontWeight")
        .and_then(|v| v.as_raw_u64())
        .map(|w| w as i32)
        .filter(|w| *w > 0)
        .unwrap_or(400);
    let face: Vec<u16> = "Sans".encode_utf16().chain([0]).collect();
    let font = crate::dlls::gdi32::create_font_w(-(size.round() as i32), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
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
        let dot = Area { x: cx + rad * t.cos() - 1.5, y: cy + rad * t.sin() - 1.5, w: 3.0, h: 3.0 };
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
    measure(content, (client.right - client.left) as f64, (client.bottom - client.top) as f64, 0, &mut changed);
    for (p, old, new) in changed {
        fire_size_changed(p, old, new);
    }
}

fn measure(p: usize, pw: f64, ph: f64, depth: u32, changed: &mut Vec<(usize, (f64, f64), (f64, f64))>) {
    let Some(o) = (unsafe { engine_obj(p) }) else { return };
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
    let Some(o) = (unsafe { engine_obj(p) }) else { return };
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
        eprintln!("winlux[xaml] SizeChanged → {} {:.0}×{:.0}", o.class, new.0, new.1);
    }
    for h in handlers {
        unsafe {
            let f: unsafe extern "win64" fn(usize, usize, usize) -> i32 = std::mem::transmute(super::vfn(h, 3));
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
unsafe fn paint(hdc: usize, p: usize, parent: Area, depth: u32) {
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
    let a = Area { x: parent.x + left, y: parent.y + top, w, h };
    let class = o.class.as_str();
    let bg = brush_color(value(o, "Windows.UI.Xaml.Controls.Panel", "Background"))
        .or_else(|| brush_color(value(o, "Windows.UI.Xaml.Controls.Border", "Background")))
        .or_else(|| brush_color(value(o, "Windows.UI.Xaml.Controls.Control", "Background")));
    if let Some(c) = bg {
        fill(hdc, &a, c);
    }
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
        "Windows.UI.Xaml.Controls.ProgressRing" | "Microsoft.UI.Xaml.Controls.ProgressRing" => draw_ring(hdc, &a),
        _ => {}
    }
    for child in visual_children(p) {
        paint(hdc, child.as_obj(), a, depth + 1);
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
