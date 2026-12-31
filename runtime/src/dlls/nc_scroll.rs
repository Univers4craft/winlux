//! Barres de défilement d'une fenêtre (#1660) : celles que demandent les
//! styles `WS_VSCROLL` et `WS_HSCROLL` d'une fenêtre de premier niveau
//! d'un programme (PuTTY, formulaires qui défilent).
//!
//! Comme sous Windows (Learn, « About Scroll Bars », « Scroll Bar
//! Messages »), elles sont hors de la zone client : la barre verticale à
//! droite, l'horizontale en bas, un coin entre les deux. La zone client
//! rétrécit d'autant. Winlux les dessine dans la fenêtre X, à côté de la
//! zone client, comme il dessine déjà la barre de menus.
//!
//! La souris dans une barre n'arrive pas au programme : un clic sur une
//! flèche envoie SB_LINEUP / SB_LINEDOWN, un clic dans la piste
//! SB_PAGEUP / SB_PAGEDOWN, et le pouce tiré SB_THUMBTRACK puis
//! SB_THUMBPOSITION, chaque geste fini par SB_ENDSCROLL. Comme sous
//! Windows, c'est le programme qui déplace ensuite la barre par
//! SetScrollInfo.
//!
//! Pas encore fait : les barres des fenêtres enfants (les contrôles de
//! Winlux dessinent les leurs), l'affichage et le masquage automatiques
//! par SetScrollInfo, la répétition d'une flèche tenue enfoncée.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::gui::{self, Msg, Rect};

const WS_CHILD: u32 = 0x4000_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;

const WM_HSCROLL: u32 = 0x0114;
const WM_VSCROLL: u32 = 0x0115;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;

const SB_LINEUP: usize = 0;
const SB_LINEDOWN: usize = 1;
const SB_PAGEUP: usize = 2;
const SB_PAGEDOWN: usize = 3;
const SB_THUMBPOSITION: usize = 4;
const SB_THUMBTRACK: usize = 5;
const SB_ENDSCROLL: usize = 8;

/// SB_HORZ et SB_VERT.
pub const SB_HORZ: i32 = 0;
pub const SB_VERT: i32 = 1;

/// Épaisseur d'une barre en pixels logiques. GetSystemMetrics donne la
/// même valeur pour SM_CXVSCROLL, SM_CYHSCROLL, SM_CYVSCROLL et
/// SM_CXHSCROLL : les programmes en tirent la taille de leur fenêtre.
pub const BAR: i32 = 17;

/// Couleurs (COLORREF) : piste claire, pouce et flèches gris.
const TRACK: u32 = 0x00F0_F0F0;
const THUMB: u32 = 0x00A6_A6A6;
const THUMB_HOT: u32 = 0x0078_7878;
const ARROW: u32 = 0x0060_6060;

/// Largeur de la barre verticale et hauteur de l'horizontale d'une fenêtre
/// de ce style, de ce parent et de cette classe : 0 sans barre. Les
/// fenêtres enfants et les contrôles de Winlux n'en ont pas ici.
pub fn insets(style: u32, class: &str) -> (i32, i32) {
    if style & WS_CHILD != 0 || style & (WS_VSCROLL | WS_HSCROLL) == 0 {
        return (0, 0);
    }
    if super::controls::builtin_class(class).is_some() {
        return (0, 0);
    }
    (
        if style & WS_VSCROLL != 0 { BAR } else { 0 },
        if style & WS_HSCROLL != 0 { BAR } else { 0 },
    )
}

/// Valeurs d'une barre : min, max, page, position.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Values {
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub pos: i32,
}

/// Une barre posée dans la fenêtre : sa direction et son rectangle, en
/// coordonnées clientes (il est hors de la zone client).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bar {
    vertical: bool,
    rect: Rect,
}

impl Bar {
    fn len(&self) -> i32 {
        if self.vertical {
            self.rect.height()
        } else {
            self.rect.width()
        }
    }

    /// Longueur d'une flèche : la barre est carrée à ses bouts, sauf si
    /// elle est trop courte pour deux flèches et un pouce.
    fn arrow(&self) -> i32 {
        BAR.min(self.len() / 3).max(0)
    }

    /// Piste entre les deux flèches : (début, longueur), le long de la barre.
    fn track(&self) -> (i32, i32) {
        let a = self.arrow();
        (a, (self.len() - 2 * a).max(0))
    }

    /// Pouce (début, longueur) dans la barre, ou rien si la piste est vide.
    fn thumb(&self, v: &Values) -> Option<(i32, i32)> {
        let (start, len) = self.track();
        if len <= 0 {
            return None;
        }
        let range = (v.max as i64 - v.min as i64 + 1).max(1);
        let page = (v.page as i64).clamp(0, range);
        let size = if page > 0 {
            (len as i64 * page / range) as i32
        } else {
            BAR
        }
        .max(8.min(len))
        .min(len);
        let span = (range - page.max(1)).max(1);
        let off = (v.pos as i64 - v.min as i64).clamp(0, span);
        let at = ((len - size) as i64 * off / span) as i32;
        Some((start + at, size))
    }

    /// Position que donne le pouce placé à `at` (début du pouce, le long de
    /// la barre), bornée à ce que la barre permet.
    fn pos_at(&self, v: &Values, at: i32) -> i32 {
        let Some((_, size)) = self.thumb(v) else {
            return v.pos;
        };
        let (start, len) = self.track();
        let free = (len - size).max(1) as i64;
        let range = (v.max as i64 - v.min as i64 + 1).max(1);
        let page = (v.page as i64).clamp(0, range);
        let span = (range - page.max(1)).max(0);
        // Arrondi vers le haut : le pouce posé par `thumb` (arrondi vers le
        // bas) redonne sa position exacte.
        let off = ((at - start).clamp(0, len - size) as i64 * span + free - 1) / free;
        (v.min as i64 + off) as i32
    }

    /// Coordonnée le long de la barre d'un point client.
    fn along(&self, x: i32, y: i32) -> i32 {
        if self.vertical {
            y - self.rect.top
        } else {
            x - self.rect.left
        }
    }

    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.rect.left && x < self.rect.right && y >= self.rect.top && y < self.rect.bottom
    }

    /// Partie touchée en `at` (le long de la barre).
    fn part(&self, v: &Values, at: i32) -> Part {
        let a = self.arrow();
        if at < a {
            return Part::Line(SB_LINEUP);
        }
        if at >= self.len() - a {
            return Part::Line(SB_LINEDOWN);
        }
        match self.thumb(v) {
            Some((t, _)) if at < t => Part::Page(SB_PAGEUP),
            Some((t, size)) if at >= t + size => Part::Page(SB_PAGEDOWN),
            Some((t, _)) => Part::Thumb(at - t),
            None => Part::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    None,
    Line(usize),
    Page(usize),
    /// Pouce saisi, à cette distance de son début.
    Thumb(i32),
}

/// Barres d'une fenêtre dont la zone client fait `client` : verticale
/// d'abord, puis horizontale.
fn layout(client: Rect, (v, h): (i32, i32)) -> Vec<Bar> {
    let (cw, ch) = (client.width(), client.height());
    let mut bars = Vec::new();
    if v > 0 {
        bars.push(Bar {
            vertical: true,
            rect: Rect::from_size(cw, 0, v, ch),
        });
    }
    if h > 0 {
        bars.push(Bar {
            vertical: false,
            rect: Rect::from_size(0, ch, cw, h),
        });
    }
    bars
}

/// Geste en cours : le pouce tiré, ou un clic dans une flèche ou la piste.
#[derive(Clone, Copy, Debug)]
struct Gesture {
    bar: i32,
    /// Pouce tiré : distance du point saisi au début du pouce.
    grab: Option<i32>,
    track: i32,
}

/// WINLUX_SCROLL_DIAG=1 : chaque message souris vu par les barres au journal.
fn diag() -> bool {
    static D: OnceLock<bool> = OnceLock::new();
    *D.get_or_init(|| std::env::var_os("WINLUX_SCROLL_DIAG").is_some())
}

fn gestures() -> &'static Mutex<HashMap<usize, Gesture>> {
    static G: OnceLock<Mutex<HashMap<usize, Gesture>>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bars_of(hwnd: usize) -> Vec<(i32, Bar)> {
    let insets = gui::scroll_insets(hwnd);
    if insets == (0, 0) {
        return Vec::new();
    }
    let Some(client) = gui::window_client_rect(hwnd) else {
        return Vec::new();
    };
    layout(client, insets)
        .into_iter()
        .map(|b| (if b.vertical { SB_VERT } else { SB_HORZ }, b))
        .collect()
}

fn post_scroll(hwnd: usize, bar: i32, code: usize, pos: i32) {
    let msg = if bar == SB_VERT {
        WM_VSCROLL
    } else {
        WM_HSCROLL
    };
    let wparam = code | ((pos as u16 as usize) << 16);
    gui::post_to_window(hwnd, Msg::new(hwnd, msg, wparam, 0));
}

/// Message souris venu du backend pour `hwnd`, en coordonnées clientes.
/// Vrai s'il était pour une barre (ou un geste en cours) : il ne va pas
/// au programme.
pub fn mouse(hwnd: usize, message: u32, lparam: isize) -> bool {
    if !(WM_MOUSEMOVE..=0x020D).contains(&message) || message == 0x020A {
        return false;
    }
    let x = (lparam as u16 as i16) as i32;
    let y = ((lparam >> 16) as u16 as i16) as i32;
    let gesture = super::lock(gestures()).get(&hwnd).copied();
    if diag() && (message != WM_MOUSEMOVE || gesture.is_some()) {
        eprintln!(
            "winlux[barres] {hwnd:#x} message {message:#x} ({x},{y}) geste {gesture:?} barres {:?}",
            bars_of(hwnd)
        );
    }
    if let Some(g) = gesture {
        let Some((_, bar)) = bars_of(hwnd).into_iter().find(|(k, _)| *k == g.bar) else {
            super::lock(gestures()).remove(&hwnd);
            return false;
        };
        let values = super::user32::scroll_values(hwnd, g.bar);
        match message {
            WM_MOUSEMOVE => {
                if let Some(grab) = g.grab {
                    let pos = bar.pos_at(&values, bar.along(x, y) - grab);
                    if pos != g.track {
                        super::lock(gestures()).insert(hwnd, Gesture { track: pos, ..g });
                        super::user32::set_scroll_track(hwnd, g.bar, Some(pos));
                        post_scroll(hwnd, g.bar, SB_THUMBTRACK, pos);
                    }
                }
            }
            WM_LBUTTONUP => {
                super::lock(gestures()).remove(&hwnd);
                if g.grab.is_some() {
                    post_scroll(hwnd, g.bar, SB_THUMBPOSITION, g.track);
                    super::user32::set_scroll_track(hwnd, g.bar, None);
                }
                post_scroll(hwnd, g.bar, SB_ENDSCROLL, 0);
                paint(hwnd);
            }
            _ => {}
        }
        return true;
    }
    let Some((kind, bar)) = bars_of(hwnd).into_iter().find(|(_, b)| b.contains(x, y)) else {
        // Coin entre les deux barres : rien à faire, mais pas au programme.
        return in_corner(hwnd, x, y);
    };
    if matches!(message, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        let values = super::user32::scroll_values(hwnd, kind);
        let mut g = Gesture {
            bar: kind,
            grab: None,
            track: values.pos,
        };
        match bar.part(&values, bar.along(x, y)) {
            Part::Line(code) | Part::Page(code) => post_scroll(hwnd, kind, code, 0),
            Part::Thumb(grab) => {
                g.grab = Some(grab);
                super::user32::set_scroll_track(hwnd, kind, Some(values.pos));
            }
            Part::None => {}
        }
        super::lock(gestures()).insert(hwnd, g);
    }
    true
}

fn in_corner(hwnd: usize, x: i32, y: i32) -> bool {
    let (v, h) = gui::scroll_insets(hwnd);
    if v == 0 || h == 0 {
        return false;
    }
    let Some(c) = gui::window_client_rect(hwnd) else {
        return false;
    };
    x >= c.width() && y >= c.height() && x < c.width() + v && y < c.height() + h
}

/// Taille cliente à annoncer dans un WM_SIZE du backend, dont la taille
/// est celle de la fenêtre X (barres comprises).
pub fn client_size(hwnd: usize, width: i32, height: i32) -> (i32, i32) {
    let (v, h) = gui::scroll_insets(hwnd);
    ((width - v).max(0), (height - h).max(0))
}

/// Dessine les barres de la fenêtre, par-dessus son contenu.
pub fn paint(hwnd: usize) {
    let bars = bars_of(hwnd);
    if bars.is_empty() || !gui::is_window_visible(hwnd) {
        return;
    }
    let hdc = gui::create_dc(hwnd);
    if hdc == 0 {
        return;
    }
    let fill = |r: Rect, color: u32| {
        if r.width() <= 0 || r.height() <= 0 {
            return;
        }
        let brush = super::gdi32::create_solid_brush(color);
        unsafe {
            super::user32::fill_rect(hdc, &r, brush);
        }
        super::gdi32::delete_object(brush);
    };
    let dragging = super::lock(gestures()).get(&hwnd).copied();
    for (kind, bar) in &bars {
        let r = bar.rect;
        fill(r, TRACK);
        let mut values = super::user32::scroll_values(hwnd, *kind);
        if let Some(g) = dragging.filter(|g| g.bar == *kind && g.grab.is_some()) {
            values.pos = g.track;
        }
        let a = bar.arrow();
        if a > 0 {
            arrow(&fill, bar, true, a);
            arrow(&fill, bar, false, a);
        }
        if let Some((t, size)) = bar.thumb(&values) {
            let hot = dragging.is_some_and(|g| g.bar == *kind && g.grab.is_some());
            let tr = if bar.vertical {
                Rect::from_size(r.left + BAR / 2 - 3, r.top + t + 1, 6, (size - 2).max(1))
            } else {
                Rect::from_size(r.left + t + 1, r.top + BAR / 2 - 3, (size - 2).max(1), 6)
            };
            fill(tr, if hot { THUMB_HOT } else { THUMB });
        }
    }
    if let [(_, v), (_, h)] = bars[..] {
        fill(
            Rect::from_size(v.rect.left, h.rect.top, v.rect.width(), h.rect.height()),
            TRACK,
        );
    }
    gui::free_dc(hdc);
    gui::flush_paint_over(hwnd);
}

/// Petit triangle d'une flèche, au début (`first`) ou à la fin de la barre.
fn arrow(fill: &dyn Fn(Rect, u32), bar: &Bar, first: bool, a: i32) {
    let r = bar.rect;
    let along = if first { 0 } else { bar.len() - a };
    // Centre de la case de la flèche.
    let (cx, cy) = if bar.vertical {
        (r.left + BAR / 2, r.top + along + a / 2)
    } else {
        (r.left + along + a / 2, r.top + BAR / 2)
    };
    for i in 0..4 {
        // Rangée i : 1 + 2i pixels, la pointe vers le bout de la barre.
        let k = if first { i } else { 3 - i };
        let half = k;
        let rect = if bar.vertical {
            Rect::from_size(cx - half, cy - 2 + i, 2 * half + 1, 1)
        } else {
            Rect::from_size(cx - 2 + i, cy - half, 1, 2 * half + 1)
        };
        fill(rect, ARROW);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vbar(len: i32) -> Bar {
        Bar {
            vertical: true,
            rect: Rect::from_size(640, 0, BAR, len),
        }
    }

    #[test]
    fn seules_les_fenetres_de_premier_niveau_d_un_programme_ont_leurs_barres() {
        assert_eq!(insets(WS_VSCROLL, "PuTTY"), (BAR, 0));
        assert_eq!(insets(WS_VSCROLL | WS_HSCROLL, "PuTTY"), (BAR, BAR));
        assert_eq!(insets(WS_HSCROLL, "Formulaire"), (0, BAR));
        assert_eq!(insets(0, "PuTTY"), (0, 0));
        assert_eq!(insets(WS_CHILD | WS_VSCROLL, "Vue"), (0, 0));
        // Les contrôles de Winlux dessinent leurs propres barres.
        assert_eq!(insets(WS_VSCROLL, "ListBox"), (0, 0));
        assert_eq!(insets(WS_VSCROLL, "EDIT"), (0, 0));
    }

    #[test]
    fn barres_a_droite_et_en_bas_de_la_zone_client() {
        let client = Rect::from_size(0, 0, 640, 432);
        let bars = layout(client, (BAR, BAR));
        assert_eq!(bars[0].rect, Rect::from_size(640, 0, BAR, 432));
        assert_eq!(bars[1].rect, Rect::from_size(0, 432, 640, BAR));
        assert!(bars[0].vertical && !bars[1].vertical);
    }

    #[test]
    fn parties_de_la_barre() {
        let bar = vbar(432);
        // PuTTY : 24 lignes visibles sur 0..=223 (200 lignes d'historique),
        // en bas de l'historique.
        let v = Values {
            min: 0,
            max: 223,
            page: 24,
            pos: 200,
        };
        let (t, size) = bar.thumb(&v).unwrap();
        let (start, len) = bar.track();
        assert_eq!((start, len), (BAR, 432 - 2 * BAR));
        assert_eq!(t + size, start + len, "pouce au bout de la piste");
        assert_eq!(size, len * 24 / 224);
        assert_eq!(bar.part(&v, 3), Part::Line(SB_LINEUP));
        assert_eq!(bar.part(&v, 430), Part::Line(SB_LINEDOWN));
        assert_eq!(bar.part(&v, 100), Part::Page(SB_PAGEUP));
        assert_eq!(bar.part(&v, t + 2), Part::Thumb(2));
        // Pouce en haut de la piste : position minimale.
        let top = Values { pos: 0, ..v };
        assert_eq!(bar.thumb(&top).unwrap().0, start);
        assert_eq!(bar.part(&top, start + size + 5), Part::Page(SB_PAGEDOWN));
    }

    #[test]
    fn pouce_tire_donne_la_position() {
        let bar = vbar(432);
        let v = Values {
            min: 0,
            max: 223,
            page: 24,
            pos: 0,
        };
        let (start, len) = bar.track();
        let (_, size) = bar.thumb(&v).unwrap();
        assert_eq!(bar.pos_at(&v, start), 0);
        assert_eq!(bar.pos_at(&v, start + len - size), 200);
        assert_eq!(bar.pos_at(&v, start + len + 50), 200, "borné en bas");
        assert_eq!(bar.pos_at(&v, -30), 0, "borné en haut");
        let mid = bar.pos_at(&v, start + (len - size) / 2);
        assert!((99..=101).contains(&mid), "{mid}");
        // Aller-retour : la position donne un pouce qui redonne la position.
        for pos in [0, 37, 120, 200] {
            let at = bar.thumb(&Values { pos, ..v }).unwrap().0;
            assert_eq!(bar.pos_at(&v, at), pos);
        }
    }

    #[test]
    fn barre_trop_courte_ou_plage_vide() {
        let bar = vbar(20);
        assert!(bar.arrow() <= 20 / 3);
        let v = Values {
            min: 0,
            max: 0,
            page: 0,
            pos: 0,
        };
        // Plage d'un seul élément : le pouce remplit la piste ou presque.
        if let Some((t, size)) = vbar(200).thumb(&v) {
            assert!(t >= BAR && size > 0);
        }
        assert_eq!(vbar(200).pos_at(&v, 500), 0);
        // Longueur nulle : ni pouce ni flèche.
        assert!(vbar(0).thumb(&v).is_none());
        assert_eq!(vbar(0).arrow(), 0);
    }

    #[test]
    fn taille_cliente_d_un_wm_size_du_backend() {
        // Sans fenêtre connue : rien à retirer.
        assert_eq!(client_size(0xDEAD_0000, 657, 432), (657, 432));
    }
}
