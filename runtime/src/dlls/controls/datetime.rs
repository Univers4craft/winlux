//! Contrôle de date et d'heure (SysDateTimePick32 de comctl32) : un champ
//! où chaque partie de la date (jour, mois, année, heure…) se choisit au
//! clavier ou aux flèches, avec une case à cocher (DTS_SHOWNONE), des
//! flèches haut/bas (DTS_UPDOWN) ou un calendrier déroulant.
//!
//! Le calendrier s'ouvre comme la liste d'une COMBOBOX de Winlux : la
//! fenêtre s'agrandit vers le bas et capture la souris. Les dates sont
//! écrites avec les formats de la langue de Winlux (`intl::locale`).
//!
//! Références : documentation publique Win32 « Date and Time Picker »
//! (messages DTM_*, notifications DTN_*, styles DTS_*, structures
//! NMDATETIMECHANGE et DATETIMEPICKERINFO) et « Date and Time Format
//! Strings » pour les images de format. Les valeurs numériques sont celles
//! de commctrl.h.

use super::*;
use crate::dlls::kernel32::SystemTime;
use crate::intl::locale::{self, DateTime};

pub(super) fn is_dtp_class(lower: &str) -> bool {
    lower == "sysdatetimepick32"
}

const DTM_GETSYSTEMTIME: u32 = 0x1001;
const DTM_SETSYSTEMTIME: u32 = 0x1002;
const DTM_GETRANGE: u32 = 0x1003;
const DTM_SETRANGE: u32 = 0x1004;
const DTM_SETFORMATA: u32 = 0x1005;
const DTM_SETMCCOLOR: u32 = 0x1006;
const DTM_GETMCCOLOR: u32 = 0x1007;
const DTM_GETMONTHCAL: u32 = 0x1008;
const DTM_SETMCFONT: u32 = 0x1009;
const DTM_GETMCFONT: u32 = 0x100A;
const DTM_SETMCSTYLE: u32 = 0x100B;
const DTM_GETMCSTYLE: u32 = 0x100C;
const DTM_CLOSEMONTHCAL: u32 = 0x100D;
const DTM_GETDATETIMEPICKERINFO: u32 = 0x100E;
const DTM_GETIDEALSIZE: u32 = 0x100F;
const DTM_SETFORMATW: u32 = 0x1032;

const DTS_UPDOWN: u32 = 0x0001;
const DTS_SHOWNONE: u32 = 0x0002;
const DTS_LONGDATEFORMAT: u32 = 0x0004;
const DTS_TIMEFORMAT_BIT: u32 = 0x0008;
const DTS_RIGHTALIGN: u32 = 0x0020;

const GDT_VALID: usize = 0;
const GDT_NONE: usize = 1;
const GDTR_MIN: usize = 1;
const GDTR_MAX: usize = 2;

const DTN_CLOSEUP: i32 = -753;
const DTN_DROPDOWN: i32 = -754;
const DTN_DATETIMECHANGE: i32 = -759;
const WM_NOTIFY: u32 = 0x004E;
const WM_PRINTCLIENT: u32 = 0x0318;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_MOUSEWHEEL: u32 = 0x020A;

const VK_RETURN: usize = 0x0D;
const VK_ESCAPE: usize = 0x1B;
const VK_SPACE: usize = 0x20;
const VK_PRIOR: usize = 0x21;
const VK_NEXT: usize = 0x22;
const VK_END: usize = 0x23;
const VK_HOME: usize = 0x24;
const VK_LEFT: usize = 0x25;
const VK_UP: usize = 0x26;
const VK_RIGHT: usize = 0x27;
const VK_DOWN: usize = 0x28;
const VK_F4: usize = 0x73;

const BUTTON_W: i32 = 22;
const CHECK_W: i32 = 20;

/// Date et heure (champs de SYSTEMTIME, sans le jour de la semaine).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Moment {
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

impl Moment {
    fn from_system(st: &SystemTime) -> Option<Moment> {
        let m = Moment {
            year: st.year,
            month: st.month,
            day: st.day,
            hour: st.hour,
            minute: st.minute,
            second: st.second,
            millis: st.milliseconds,
        };
        m.valid().then_some(m)
    }

    fn valid(&self) -> bool {
        (1601..=9999).contains(&self.year)
            && (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
            && self.hour < 24
            && self.minute < 60
            && self.second < 60
            && self.millis < 1000
    }

    fn to_system(self) -> SystemTime {
        SystemTime {
            year: self.year,
            month: self.month,
            day_of_week: day_of_week(self.year, self.month, self.day),
            day: self.day,
            hour: self.hour,
            minute: self.minute,
            second: self.second,
            milliseconds: self.millis,
        }
    }

    fn to_locale(self) -> DateTime {
        DateTime {
            year: self.year,
            month: self.month,
            day_of_week: day_of_week(self.year, self.month, self.day),
            day: self.day,
            hour: self.hour,
            minute: self.minute,
            second: self.second,
            millis: self.millis,
        }
    }

    fn now() -> Moment {
        let mut st: SystemTime = unsafe { std::mem::zeroed() };
        unsafe { crate::dlls::kernel32::get_local_time(&mut st) };
        Moment::from_system(&st).unwrap_or(Moment {
            year: 2000,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
        })
    }
}

fn leap(y: u16) -> bool {
    y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400))
}

fn days_in_month(y: u16, m: u16) -> u16 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Jour de la semaine, 0 = dimanche (comme SYSTEMTIME), calendrier
/// grégorien.
fn day_of_week(y: u16, m: u16, d: u16) -> u16 {
    const T: [u16; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y } as u32;
    let m = m.clamp(1, 12);
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] as u32 + d as u32) % 7) as u16
}

/// Un morceau d'une image de format : texte fixe, ou champ (lettre et
/// nombre de répétitions).
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text(String),
    Field(char, usize),
}

/// Découpe une image de format (« dd/MM/yyyy HH:mm », « 'le' d MMMM »).
fn parse_format(f: &str) -> Vec<Piece> {
    let chars: Vec<char> = f.chars().collect();
    let mut out: Vec<Piece> = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    let flush = |text: &mut String, out: &mut Vec<Piece>| {
        if !text.is_empty() {
            out.push(Piece::Text(std::mem::take(text)));
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            // Texte entre apostrophes ; « '' » donne une apostrophe.
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' {
                    if chars.get(i + 1) == Some(&'\'') {
                        text.push('\'');
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                text.push(chars[i]);
                i += 1;
            }
        } else if "dMyhHmstg".contains(c) {
            let mut n = 1;
            while chars.get(i + n) == Some(&c) {
                n += 1;
            }
            flush(&mut text, &mut out);
            out.push(Piece::Field(c, n));
            i += n;
        } else {
            text.push(c);
            i += 1;
        }
    }
    flush(&mut text, &mut out);
    out
}

/// Un champ se choisit et se change (l'ère « g » ne se change pas).
fn editable(c: char) -> bool {
    c != 'g'
}

/// Texte d'un champ pour la date `m`.
fn field_text(c: char, n: usize, m: Moment) -> String {
    let picture: String = std::iter::repeat_n(c, n).collect();
    locale::format_picture(locale::current(), &picture, &m.to_locale())
}

/// Nouvelle date après un cran `delta` sur le champ `c` (les champs se
/// parcourent en boucle, sans toucher aux autres ; le jour suit la longueur
/// du mois).
fn step(m: Moment, c: char, delta: i32) -> Moment {
    let wrap = |v: i32, lo: i32, hi: i32| lo + (v - lo).rem_euclid(hi - lo + 1);
    let mut r = m;
    match c {
        'd' => {
            let dim = days_in_month(m.year, m.month) as i32;
            r.day = wrap(m.day as i32 + delta, 1, dim) as u16;
        }
        'M' => r.month = wrap(m.month as i32 + delta, 1, 12) as u16,
        'y' => r.year = (m.year as i32 + delta).clamp(1601, 9999) as u16,
        'h' | 'H' => r.hour = wrap(m.hour as i32 + delta, 0, 23) as u16,
        'm' => r.minute = wrap(m.minute as i32 + delta, 0, 59) as u16,
        's' => r.second = wrap(m.second as i32 + delta, 0, 59) as u16,
        't' => r.hour = (m.hour + 12) % 24,
        _ => {}
    }
    r.day = r.day.min(days_in_month(r.year, r.month));
    r
}

/// Valeur saisie au clavier pour le champ `c` (`None` : hors limites).
fn typed(m: Moment, c: char, value: u32) -> Option<Moment> {
    let mut r = m;
    match c {
        'd' if (1..=31).contains(&value) => r.day = value as u16,
        'M' if (1..=12).contains(&value) => r.month = value as u16,
        'y' => {
            // Année sur deux chiffres : dans le siècle de l'année affichée.
            r.year = if value < 100 {
                m.year / 100 * 100 + value as u16
            } else {
                value.min(9999) as u16
            };
            if r.year < 1601 {
                return None;
            }
        }
        'H' if value < 24 => r.hour = value as u16,
        'h' if (1..=12).contains(&value) => {
            let pm = m.hour >= 12;
            r.hour = (value % 12) as u16 + if pm { 12 } else { 0 };
        }
        'm' if value < 60 => r.minute = value as u16,
        's' if value < 60 => r.second = value as u16,
        _ => return None,
    }
    r.day = r.day.min(days_in_month(r.year, r.month));
    Some(r)
}

/// Nombre de chiffres qui termine la saisie d'un champ.
fn digits_of(c: char) -> usize {
    if c == 'y' {
        4
    } else {
        2
    }
}

#[derive(Clone)]
struct Dtp {
    value: Moment,
    /// Case décochée (DTS_SHOWNONE) : pas de date.
    none: bool,
    min: Option<Moment>,
    max: Option<Moment>,
    /// Image de format posée par DTM_SETFORMAT (`None` : selon le style).
    format: Option<String>,
    /// Champ choisi (indice dans les morceaux de l'image).
    field: usize,
    /// Chiffres en cours de saisie dans le champ choisi.
    digits: String,
    focused: bool,
    dropped: bool,
    closed_h: i32,
    closed_w: i32,
    /// Mois affiché par le calendrier.
    cal: (u16, u16),
    mc_colors: [u32; 6],
    mc_font: usize,
    mc_style: usize,
}

fn states() -> &'static Mutex<HashMap<usize, Dtp>> {
    static S: OnceLock<Mutex<HashMap<usize, Dtp>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get(hwnd: usize) -> Option<Dtp> {
    lock(states()).get(&hwnd).cloned()
}

fn update<R>(hwnd: usize, f: impl FnOnce(&mut Dtp) -> R) -> Option<R> {
    lock(states()).get_mut(&hwnd).map(f)
}

fn font(hwnd: usize) -> usize {
    font_of(&snapshot(hwnd).unwrap_or(Ctl::new(Kind::Static, true)))
}

/// Image de format en vigueur : celle de DTM_SETFORMAT ou celle du style.
fn format_of(hwnd: usize, d: &Dtp) -> String {
    if let Some(f) = &d.format {
        return f.clone();
    }
    let l = locale::current();
    let s = style(hwnd);
    if s & (DTS_TIMEFORMAT_BIT | DTS_LONGDATEFORMAT) == DTS_TIMEFORMAT_BIT {
        l.time_format.to_string()
    } else if s & DTS_LONGDATEFORMAT != 0 && s & DTS_TIMEFORMAT_BIT == 0 {
        l.long_date.to_string()
    } else if s & (DTS_TIMEFORMAT_BIT | DTS_LONGDATEFORMAT)
        == (DTS_TIMEFORMAT_BIT | DTS_LONGDATEFORMAT)
    {
        // DTS_SHORTDATECENTURYFORMAT : l'année sur quatre chiffres.
        let f = l.short_date.to_string();
        if f.contains("yyyy") {
            f
        } else {
            f.replace("yy", "yyyy")
        }
    } else {
        l.short_date.to_string()
    }
}

/// Champs qu'on peut choisir : indices des morceaux.
fn fields(pieces: &[Piece]) -> Vec<usize> {
    pieces
        .iter()
        .enumerate()
        .filter(|(_, p)| matches!(p, Piece::Field(c, _) if editable(*c)))
        .map(|(i, _)| i)
        .collect()
}

fn piece_text(p: &Piece, m: Moment) -> String {
    match p {
        Piece::Text(t) => t.clone(),
        Piece::Field(c, n) => field_text(*c, *n, m),
    }
}

fn display(hwnd: usize, d: &Dtp) -> String {
    parse_format(&format_of(hwnd, d))
        .iter()
        .map(|p| piece_text(p, d.value))
        .collect()
}

/// Zones du champ fermé : case, texte, bouton.
fn zones(hwnd: usize, d: &Dtp) -> (Option<Rect>, Rect, Rect) {
    let r = client(hwnd);
    let h = if d.dropped { d.closed_h } else { r.height() };
    let w = if d.dropped { d.closed_w } else { r.width() };
    let body = Rect::from_size(0, 0, w, h);
    let check = (style(hwnd) & DTS_SHOWNONE != 0).then(|| Rect::from_size(0, 0, CHECK_W, h));
    let bw = if style(hwnd) & DTS_UPDOWN != 0 {
        18
    } else {
        BUTTON_W
    };
    let button = Rect {
        left: body.right - bw,
        ..body
    };
    let text = Rect {
        left: check.map_or(6, |c| c.right + 2),
        right: button.left - 2,
        ..body
    };
    (check, text, button)
}

/// Rectangle de chaque morceau dans la zone de texte.
fn piece_rects(hwnd: usize, d: &Dtp, area: Rect) -> Vec<(Rect, Piece)> {
    let f = font(hwnd);
    let pieces = parse_format(&format_of(hwnd, d));
    let widths: Vec<i32> = pieces
        .iter()
        .map(|p| measure(f, &piece_text(p, d.value)).0)
        .collect();
    let total: i32 = widths.iter().sum();
    let mut x = if style(hwnd) & DTS_RIGHTALIGN != 0 {
        (area.right - total).max(area.left)
    } else {
        area.left
    };
    let mut out = Vec::new();
    for (p, w) in pieces.into_iter().zip(widths) {
        out.push((
            Rect {
                left: x,
                right: x + w,
                ..area
            },
            p,
        ));
        x += w;
    }
    out
}

fn set_text(hwnd: usize) {
    if let Some(d) = get(hwnd) {
        set_title(hwnd, &display(hwnd, &d));
    }
}

/// NMDATETIMECHANGE : NMHDR (24 octets avec son remplissage), dwFlags à
/// +24, SYSTEMTIME à +28.
#[repr(C)]
struct NmDateTimeChange {
    hwnd_from: usize,
    id_from: usize,
    code: i32,
    _pad: u32,
    flags: u32,
    st: SystemTime,
}

fn notify_code(hwnd: usize, code: i32) {
    let id = user32::control_id(hwnd) as usize;
    let mut hdr: [usize; 3] = [hwnd, id, code as u32 as usize];
    send(parent(hwnd), WM_NOTIFY, id, hdr.as_mut_ptr() as isize);
}

fn notify_change(hwnd: usize) {
    let Some(d) = get(hwnd) else {
        return;
    };
    let id = user32::control_id(hwnd) as usize;
    let mut n = NmDateTimeChange {
        hwnd_from: hwnd,
        id_from: id,
        code: DTN_DATETIMECHANGE,
        _pad: 0,
        flags: if d.none {
            GDT_NONE as u32
        } else {
            GDT_VALID as u32
        },
        st: d.value.to_system(),
    };
    send(
        parent(hwnd),
        WM_NOTIFY,
        id,
        &mut n as *mut NmDateTimeChange as isize,
    );
}

fn clamp_range(d: &Dtp, m: Moment) -> Moment {
    let m = match d.min {
        Some(min) if m < min => min,
        _ => m,
    };
    match d.max {
        Some(max) if m > max => max,
        _ => m,
    }
}

/// Change la date (bornée), met le texte à jour et prévient le parent.
fn change(hwnd: usize, m: Moment) {
    let changed = update(hwnd, |d| {
        let m = clamp_range(d, m);
        let changed = d.value != m || d.none;
        d.value = m;
        d.none = false;
        d.cal = (m.year, m.month);
        changed
    })
    .unwrap_or(false);
    set_text(hwnd);
    invalidate(hwnd);
    if changed {
        notify_change(hwnd);
    }
}

fn selected_field(hwnd: usize, d: &Dtp) -> Option<char> {
    match parse_format(&format_of(hwnd, d)).get(d.field) {
        Some(Piece::Field(c, _)) if editable(*c) => Some(*c),
        _ => None,
    }
}

/// Choisit le champ suivant (+1) ou précédent (-1).
fn move_field(hwnd: usize, dir: i32) {
    let Some(d) = get(hwnd) else {
        return;
    };
    let list = fields(&parse_format(&format_of(hwnd, &d)));
    if list.is_empty() {
        return;
    }
    let pos = list.iter().position(|&i| i == d.field).unwrap_or(0) as i32;
    let next = list[(pos + dir).clamp(0, list.len() as i32 - 1) as usize];
    update(hwnd, |d| {
        d.field = next;
        d.digits.clear();
    });
    invalidate(hwnd);
}

fn step_field(hwnd: usize, delta: i32) {
    let Some(d) = get(hwnd) else {
        return;
    };
    if d.none {
        return;
    }
    if let Some(c) = selected_field(hwnd, &d) {
        update(hwnd, |d| d.digits.clear());
        change(hwnd, step(d.value, c, delta));
    }
}

fn type_digit(hwnd: usize, ch: char) {
    let Some(d) = get(hwnd) else {
        return;
    };
    let Some(c) = selected_field(hwnd, &d) else {
        return;
    };
    if d.none {
        return;
    }
    let mut digits = d.digits.clone();
    digits.push(ch);
    let value: u32 = digits.parse().unwrap_or(0);
    let done = digits.len() >= digits_of(c);
    match typed(d.value, c, value) {
        Some(m) => {
            update(hwnd, |d| {
                d.digits = if done { String::new() } else { digits }
            });
            change(hwnd, m);
            if done {
                move_field(hwnd, 1);
            }
        }
        None if !done => {
            // Saisie incomplète (« 0 » avant « 3 », « 202 » avant « 2027 ») :
            // gardée en attente.
            update(hwnd, |d| d.digits = digits);
        }
        None => {
            // Chiffre refusé : la saisie du champ recommence avec lui seul.
            let fresh = ch.to_digit(10).unwrap_or(0);
            if let Some(m) = typed(d.value, c, fresh) {
                update(hwnd, |d| d.digits = ch.to_string());
                change(hwnd, m);
            }
        }
    }
}

fn toggle_none(hwnd: usize) {
    if style(hwnd) & DTS_SHOWNONE == 0 {
        return;
    }
    update(hwnd, |d| d.none = !d.none);
    set_text(hwnd);
    invalidate(hwnd);
    notify_change(hwnd);
}

// ---------- Calendrier déroulant ----------

fn cal_row_h(hwnd: usize) -> i32 {
    line_height(font(hwnd)) + 6
}

fn cal_cell_w(hwnd: usize) -> i32 {
    (measure(font(hwnd), "00").0 + 12).max(28)
}

/// Taille du calendrier : en-tête, jours de la semaine, six semaines,
/// ligne « aujourd'hui ».
fn cal_size(hwnd: usize) -> (i32, i32) {
    (cal_cell_w(hwnd) * 7 + 8, cal_row_h(hwnd) * 9 + 8)
}

fn cal_rect(hwnd: usize, d: &Dtp) -> Rect {
    let (w, h) = cal_size(hwnd);
    Rect::from_size(0, d.closed_h + 1, w, h)
}

/// Premier jour affiché : le premier jour de la semaine (selon la langue)
/// qui précède ou commence le mois.
fn cal_first(year: u16, month: u16) -> (u16, u16, u16) {
    let first_day = locale::current().first_day; // 0 = lundi
    let dow = (day_of_week(year, month, 1) + 6) % 7; // 0 = lundi
    let back = (dow + 7 - first_day as u16) % 7;
    if back == 0 {
        return (year, month, 1);
    }
    let (py, pm) = if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    (py, pm, days_in_month(py, pm) - back + 1)
}

fn add_days(y: u16, m: u16, d: u16, n: u16) -> (u16, u16, u16) {
    let (mut y, mut m, mut d) = (y, m, d);
    for _ in 0..n {
        if d < days_in_month(y, m) {
            d += 1;
        } else {
            d = 1;
            if m == 12 {
                m = 1;
                y += 1;
            } else {
                m += 1;
            }
        }
    }
    (y, m, d)
}

fn shift_month(y: u16, m: u16, delta: i32) -> (u16, u16) {
    let total = (y as i32 * 12 + m as i32 - 1 + delta).clamp(1601 * 12, 9999 * 12 + 11);
    ((total / 12) as u16, (total % 12 + 1) as u16)
}

fn drop_calendar(hwnd: usize, open: bool) {
    let Some(d) = get(hwnd) else {
        return;
    };
    if d.dropped == open || (open && style(hwnd) & DTS_UPDOWN != 0) {
        return;
    }
    let rect = gui::window_rect(hwnd).unwrap_or_default();
    if open {
        notify_code(hwnd, DTN_DROPDOWN);
        let r = client(hwnd);
        update(hwnd, |d| {
            d.dropped = true;
            d.closed_h = r.height();
            d.closed_w = r.width();
            d.cal = (d.value.year, d.value.month);
        });
        let (cw, ch) = cal_size(hwnd);
        unsafe {
            user32::set_window_pos(
                hwnd,
                0,
                rect.left,
                rect.top,
                rect.width().max(cw),
                d.closed_h.max(client(hwnd).height()) + ch + 1,
                0x0004 | 0x0010,
            );
        }
        gui::with_backend_public(|b| b.raise_window(hwnd));
        gui::set_capture(hwnd);
    } else {
        let (w, h) = (d.closed_w, d.closed_h);
        update(hwnd, |d| d.dropped = false);
        unsafe {
            user32::set_window_pos(hwnd, 0, rect.left, rect.top, w, h, 0x0004 | 0x0010);
        }
        gui::release_capture();
        notify_code(hwnd, DTN_CLOSEUP);
    }
    invalidate(hwnd);
}

/// Clic dans le calendrier ouvert.
fn calendar_click(hwnd: usize, x: i32, y: i32) {
    let Some(d) = get(hwnd) else {
        return;
    };
    let cr = cal_rect(hwnd, &d);
    let rh = cal_row_h(hwnd);
    let cw = cal_cell_w(hwnd);
    let row = (y - cr.top - 4) / rh;
    let (cy, cm) = d.cal;
    match row {
        0 => {
            // En-tête : flèches du mois précédent et suivant.
            let delta = if x < cr.left + 30 {
                -1
            } else if x > cr.right - 30 {
                1
            } else {
                0
            };
            if delta != 0 {
                update(hwnd, |d| d.cal = shift_month(cy, cm, delta));
                invalidate(hwnd);
            }
        }
        2..=7 => {
            let col = ((x - cr.left - 4) / cw).clamp(0, 6) as u16;
            let (fy, fm, fd) = cal_first(cy, cm);
            let (y2, m2, d2) = add_days(fy, fm, fd, (row as u16 - 2) * 7 + col);
            let m = Moment {
                year: y2,
                month: m2,
                day: d2,
                ..d.value
            };
            change(hwnd, m);
            drop_calendar(hwnd, false);
        }
        8 => {
            let now = Moment::now();
            change(
                hwnd,
                Moment {
                    year: now.year,
                    month: now.month,
                    day: now.day,
                    ..d.value
                },
            );
            drop_calendar(hwnd, false);
        }
        _ => {}
    }
}

fn paint_calendar(hwnd: usize, d: &Dtp, p: &Painter) {
    let cr = cal_rect(hwnd, d);
    p.shape(
        Rect {
            right: cr.right - 1,
            bottom: cr.bottom - 1,
            ..cr
        },
        FIELD,
        CONTROL_BORDER,
        4,
        false,
    );
    let rh = cal_row_h(hwnd);
    let cw = cal_cell_w(hwnd);
    let l = locale::current();
    let (cy, cm) = d.cal;
    let row = |i: i32| Rect {
        left: cr.left + 4,
        right: cr.right - 4,
        top: cr.top + 4 + i * rh,
        bottom: cr.top + 4 + (i + 1) * rh,
    };
    // En-tête : mois et année, flèches.
    let head = row(0);
    let title_m = Moment {
        year: cy,
        month: cm,
        day: 1,
        ..d.value
    };
    let title = locale::format_picture(l, l.year_month, &title_m.to_locale());
    p.text(head, &title, TEXT, 1);
    let mid = head.top + rh / 2;
    let col = 0x005D_5D5D;
    p.line(head.left + 14, mid - 4, head.left + 10, mid, col, 1);
    p.line(head.left + 10, mid, head.left + 14, mid + 4, col, 1);
    p.line(head.right - 14, mid - 4, head.right - 10, mid, col, 1);
    p.line(head.right - 10, mid, head.right - 14, mid + 4, col, 1);
    // Jours de la semaine (« ddd » d'une semaine connue, du lundi 2 janvier
    // 2006 au dimanche 8).
    let names = row(1);
    for k in 0..7u16 {
        let wd = (l.first_day as u16 + k) % 7; // 0 = lundi
        let day = Moment {
            year: 2006,
            month: 1,
            day: 2 + wd,
            ..d.value
        };
        let label: String = locale::format_picture(l, "ddd", &day.to_locale())
            .chars()
            .take(2)
            .collect();
        let cell = Rect {
            left: names.left + k as i32 * cw,
            right: names.left + (k as i32 + 1) * cw,
            ..names
        };
        p.text(cell, &label, STRONG_BORDER, 1);
    }
    p.line(
        names.left,
        names.bottom - 1,
        names.right,
        names.bottom - 1,
        CONTROL_BORDER,
        1,
    );
    // Six semaines.
    let today = Moment::now();
    let (fy, fm, fd) = cal_first(cy, cm);
    for w in 0..6u16 {
        let r = row(2 + w as i32);
        for k in 0..7u16 {
            let (y, m, dd) = add_days(fy, fm, fd, w * 7 + k);
            let cell = Rect {
                left: r.left + k as i32 * cw,
                right: r.left + (k as i32 + 1) * cw,
                ..r
            };
            let chosen = !d.none && (y, m, dd) == (d.value.year, d.value.month, d.value.day);
            let color = if chosen {
                p.solid(
                    Rect {
                        left: cell.left + 1,
                        right: cell.right - 1,
                        top: cell.top + 1,
                        bottom: cell.bottom - 1,
                    },
                    ACCENT,
                    4,
                    false,
                );
                FIELD
            } else if m != cm {
                TEXT_DISABLED
            } else {
                TEXT
            };
            if !chosen && (y, m, dd) == (today.year, today.month, today.day) {
                p.shape(
                    Rect {
                        left: cell.left + 1,
                        right: cell.right - 2,
                        top: cell.top + 1,
                        bottom: cell.bottom - 2,
                    },
                    FIELD,
                    ACCENT,
                    4,
                    false,
                );
            }
            p.text(cell, &dd.to_string(), color, 1);
        }
    }
    // Aujourd'hui.
    let foot = row(8);
    let label = locale::format_picture(l, l.short_date, &today.to_locale());
    p.text(foot, &label, ACCENT, 1);
}

fn paint(hwnd: usize, target: usize) {
    let mut ps: PaintStruct = unsafe { std::mem::zeroed() };
    let hdc = if target != 0 {
        target
    } else {
        unsafe { user32::begin_paint(hwnd, &mut ps) }
    };
    if hdc == 0 {
        return;
    }
    if let Some(d) = get(hwnd) {
        let p = Painter {
            hdc,
            font: font(hwnd),
        };
        let on = enabled(hwnd);
        let full = client(hwnd);
        let (check, area, button) = zones(hwnd, &d);
        let body = Rect {
            left: 0,
            top: 0,
            right: area.right.max(button.right),
            bottom: button.bottom,
        };
        let text_color = background(
            hwnd,
            hdc,
            if on {
                WM_CTLCOLOREDIT
            } else {
                WM_CTLCOLORSTATIC
            },
            if on { FIELD } else { face_color() },
            &p,
            if d.dropped { body } else { full },
        );
        paint_field_frame(hwnd, &p, body, d.focused && !d.dropped);
        if let Some(c) = check {
            let b = Rect::from_size(c.left + 5, c.top + (c.height() - 13) / 2, 13, 13);
            p.shape(b, FIELD, STRONG_BORDER, 2, false);
            if !d.none {
                let col = if on { ACCENT } else { TEXT_DISABLED };
                p.line(b.left + 3, b.top + 6, b.left + 5, b.top + 9, col, 2);
                p.line(b.left + 5, b.top + 9, b.left + 10, b.top + 3, col, 2);
            }
        }
        let color = if on && !d.none {
            text_color
        } else {
            TEXT_DISABLED
        };
        let fh = line_height(p.font);
        let ty = area.top + (area.height() - fh) / 2;
        for (i, (r, piece)) in piece_rects(hwnd, &d, area).into_iter().enumerate() {
            let s = piece_text(&piece, d.value);
            if d.focused && !d.none && i == d.field && matches!(piece, Piece::Field(..)) {
                p.fill(
                    Rect {
                        top: ty - 1,
                        bottom: ty + fh + 1,
                        ..r
                    },
                    ACCENT,
                );
                p.raw_text(r.left, ty, fh, &s, FIELD);
            } else {
                p.raw_text(r.left, ty, fh, &s, color);
            }
        }
        let col = if on { 0x005D_5D5D } else { TEXT_DISABLED };
        let cx = button.left + button.width() / 2;
        let cy = button.top + button.height() / 2;
        if style(hwnd) & DTS_UPDOWN != 0 {
            p.line(cx - 3, cy - 3, cx, cy - 6, col, 1);
            p.line(cx, cy - 6, cx + 3, cy - 3, col, 1);
            p.line(cx - 3, cy + 3, cx, cy + 6, col, 1);
            p.line(cx, cy + 6, cx + 3, cy + 3, col, 1);
        } else {
            p.line(cx - 4, cy - 2, cx, cy + 2, col, 1);
            p.line(cx, cy + 2, cx + 4, cy - 2, col, 1);
        }
        if d.dropped {
            paint_calendar(hwnd, &d, &p);
        }
    }
    if target == 0 {
        unsafe {
            user32::end_paint(hwnd, &ps);
        }
    }
}

fn click(hwnd: usize, x: i32, y: i32) {
    let Some(d) = get(hwnd) else {
        return;
    };
    let (check, area, button) = zones(hwnd, &d);
    let inside = |r: Rect| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    if d.dropped {
        if inside(cal_rect(hwnd, &d)) {
            calendar_click(hwnd, x, y);
        } else {
            drop_calendar(hwnd, false);
        }
        return;
    }
    unsafe {
        user32::set_focus(hwnd);
    }
    if check.is_some_and(inside) {
        toggle_none(hwnd);
        return;
    }
    if inside(button) {
        if style(hwnd) & DTS_UPDOWN != 0 {
            step_field(
                hwnd,
                if y < button.top + button.height() / 2 {
                    1
                } else {
                    -1
                },
            );
        } else if !d.none {
            drop_calendar(hwnd, true);
        }
        return;
    }
    if d.none {
        return;
    }
    // Champ sous la souris (le plus proche dans la zone de texte).
    let rects = piece_rects(hwnd, &d, area);
    let pick = rects
        .iter()
        .enumerate()
        .filter(|(_, (_, p))| matches!(p, Piece::Field(c, _) if editable(*c)))
        .min_by_key(|(_, (r, _))| {
            if x < r.left {
                r.left - x
            } else if x >= r.right {
                x - r.right + 1
            } else {
                0
            }
        })
        .map(|(i, _)| i);
    if let Some(i) = pick {
        update(hwnd, |d| {
            d.field = i;
            d.digits.clear();
        });
        invalidate(hwnd);
    }
}

fn key(hwnd: usize, vk: usize, alt: bool) -> bool {
    let Some(d) = get(hwnd) else {
        return false;
    };
    if d.dropped {
        match vk {
            VK_ESCAPE | VK_RETURN | VK_F4 => drop_calendar(hwnd, false),
            VK_UP if alt => drop_calendar(hwnd, false),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let n: i32 = match vk {
                    VK_LEFT => -1,
                    VK_RIGHT => 1,
                    VK_UP => -7,
                    _ => 7,
                };
                let mut m = d.value;
                for _ in 0..n.unsigned_abs() {
                    m = if n > 0 {
                        let (y, mo, da) = add_days(m.year, m.month, m.day, 1);
                        Moment {
                            year: y,
                            month: mo,
                            day: da,
                            ..m
                        }
                    } else if m.day > 1 {
                        Moment {
                            day: m.day - 1,
                            ..m
                        }
                    } else {
                        let (y, mo) = shift_month(m.year, m.month, -1);
                        Moment {
                            year: y,
                            month: mo,
                            day: days_in_month(y, mo),
                            ..m
                        }
                    };
                }
                change(hwnd, m);
            }
            VK_PRIOR | VK_NEXT => {
                let (y, m) = shift_month(d.cal.0, d.cal.1, if vk == VK_PRIOR { -1 } else { 1 });
                update(hwnd, |d| d.cal = (y, m));
                invalidate(hwnd);
            }
            _ => return false,
        }
        return true;
    }
    match vk {
        VK_DOWN if alt => drop_calendar(hwnd, true),
        VK_F4 => drop_calendar(hwnd, true),
        VK_LEFT => move_field(hwnd, -1),
        VK_RIGHT => move_field(hwnd, 1),
        VK_HOME | VK_END => {
            let list = fields(&parse_format(&format_of(hwnd, &d)));
            let target = if vk == VK_HOME {
                list.first()
            } else {
                list.last()
            };
            if let Some(&t) = target {
                update(hwnd, |d| {
                    d.field = t;
                    d.digits.clear();
                });
                invalidate(hwnd);
            }
        }
        VK_UP => step_field(hwnd, 1),
        VK_DOWN => step_field(hwnd, -1),
        VK_PRIOR => step_field(hwnd, 1),
        VK_NEXT => step_field(hwnd, -1),
        VK_SPACE if style(hwnd) & DTS_SHOWNONE != 0 => toggle_none(hwnd),
        _ => return false,
    }
    true
}

unsafe fn read_moment(p: isize) -> Option<Moment> {
    if p == 0 {
        return None;
    }
    Moment::from_system(&std::ptr::read_unaligned(p as *const SystemTime))
}

unsafe fn write_moment(p: isize, m: Moment) {
    if p != 0 {
        std::ptr::write_unaligned(p as *mut SystemTime, m.to_system());
    }
}

fn init(hwnd: usize) {
    let now = Moment::now();
    lock(states()).insert(
        hwnd,
        Dtp {
            value: now,
            none: false,
            min: None,
            max: None,
            format: None,
            field: 0,
            digits: String::new(),
            focused: false,
            dropped: false,
            closed_h: 0,
            closed_w: 0,
            cal: (now.year, now.month),
            mc_colors: [FIELD, TEXT, FIELD, ACCENT, TEXT, TEXT_DISABLED],
            mc_font: 0,
            mc_style: 0,
        },
    );
    // Premier champ modifiable choisi.
    if let Some(d) = get(hwnd) {
        let first = fields(&parse_format(&format_of(hwnd, &d)))
            .first()
            .copied()
            .unwrap_or(0);
        update(hwnd, |d| d.field = first);
    }
    set_text(hwnd);
}

pub(super) unsafe extern "win64" fn dtp_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_CREATE => {
            let r = control_proc_impl(Kind::Static, hwnd, msg, wp, lp);
            init(hwnd);
            r
        }
        WM_NCDESTROY => {
            lock(states()).remove(&hwnd);
            control_proc_impl(Kind::Static, hwnd, msg, wp, lp)
        }
        WM_PAINT | WM_PRINTCLIENT => {
            paint(hwnd, if msg == WM_PRINTCLIENT { wp } else { 0 });
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETFOCUS | WM_KILLFOCUS => {
            update(hwnd, |d| {
                d.focused = msg == WM_SETFOCUS;
                d.digits.clear();
            });
            if msg == WM_KILLFOCUS {
                drop_calendar(hwnd, false);
            }
            invalidate(hwnd);
            control_proc_impl(Kind::Static, hwnd, msg, wp, lp)
        }
        WM_GETDLGCODE => 0x0001 | 0x0080, // DLGC_WANTARROWS | DLGC_WANTCHARS
        WM_KEYDOWN => {
            if key(hwnd, wp, false) {
                0
            } else {
                control_proc_impl(Kind::Static, hwnd, msg, wp, lp)
            }
        }
        WM_SYSKEYDOWN if wp == VK_DOWN || wp == VK_UP => {
            key(hwnd, wp, true);
            0
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wp as u32).filter(|c| c.is_ascii_digit()) {
                type_digit(hwnd, c);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lp);
            click(hwnd, x, y);
            0
        }
        WM_LBUTTONUP | WM_MOUSEMOVE => 0,
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as u16 as i16;
            step_field(hwnd, if delta > 0 { 1 } else { -1 });
            0
        }
        WM_CAPTURECHANGED => {
            if lp as usize != hwnd && get(hwnd).is_some_and(|d| d.dropped) {
                drop_calendar(hwnd, false);
            }
            0
        }
        WM_ENABLE => {
            invalidate(hwnd);
            control_proc_impl(Kind::Static, hwnd, msg, wp, lp)
        }
        DTM_GETSYSTEMTIME => match get(hwnd) {
            Some(d) if d.none => GDT_NONE as isize,
            Some(d) => {
                write_moment(lp, d.value);
                GDT_VALID as isize
            }
            None => -1, // GDT_ERROR
        },
        DTM_SETSYSTEMTIME => {
            if wp == GDT_NONE {
                if style(hwnd) & DTS_SHOWNONE == 0 {
                    return 0;
                }
                update(hwnd, |d| d.none = true);
            } else {
                let Some(m) = read_moment(lp) else {
                    return 0;
                };
                update(hwnd, |d| {
                    d.value = clamp_range(d, m);
                    d.none = false;
                    d.cal = (d.value.year, d.value.month);
                });
            }
            set_text(hwnd);
            invalidate(hwnd);
            1
        }
        DTM_GETRANGE => {
            let Some(d) = get(hwnd) else {
                return 0;
            };
            let mut flags = 0;
            if lp != 0 {
                let base = lp as *mut SystemTime;
                std::ptr::write_bytes(base, 0, 2);
                if let Some(m) = d.min {
                    write_moment(base as isize, m);
                    flags |= GDTR_MIN;
                }
                if let Some(m) = d.max {
                    write_moment(base.add(1) as isize, m);
                    flags |= GDTR_MAX;
                }
            }
            flags as isize
        }
        DTM_SETRANGE => {
            let base = lp as *const SystemTime;
            let min = if wp & GDTR_MIN != 0 && lp != 0 {
                read_moment(base as isize)
            } else {
                None
            };
            let max = if wp & GDTR_MAX != 0 && lp != 0 {
                read_moment(base.add(1) as isize)
            } else {
                None
            };
            update(hwnd, |d| {
                d.min = min;
                d.max = max;
                d.value = clamp_range(d, d.value);
            });
            set_text(hwnd);
            invalidate(hwnd);
            1
        }
        DTM_SETFORMATW | DTM_SETFORMATA => {
            let f = if lp == 0 {
                None
            } else if msg == DTM_SETFORMATW {
                Some(crate::dlls::wstr(lp as *const u16))
            } else {
                Some(crate::dlls::cstr(lp as *const u8))
            };
            update(hwnd, |d| {
                d.format = f;
                d.digits.clear();
            });
            if let Some(d) = get(hwnd) {
                let list = fields(&parse_format(&format_of(hwnd, &d)));
                if !list.contains(&d.field) {
                    let first = list.first().copied().unwrap_or(0);
                    update(hwnd, |d| d.field = first);
                }
            }
            set_text(hwnd);
            invalidate(hwnd);
            1
        }
        DTM_SETMCCOLOR => {
            if wp < 6 {
                update(hwnd, |d| {
                    std::mem::replace(&mut d.mc_colors[wp], lp as u32) as isize
                })
                .unwrap_or(-1)
            } else {
                -1
            }
        }
        DTM_GETMCCOLOR => {
            if wp < 6 {
                get(hwnd).map_or(-1, |d| d.mc_colors[wp] as isize)
            } else {
                -1
            }
        }
        // Le calendrier fait partie du contrôle : pas de fenêtre à part.
        DTM_GETMONTHCAL => 0,
        DTM_SETMCFONT => {
            update(hwnd, |d| d.mc_font = wp);
            0
        }
        DTM_GETMCFONT => get(hwnd).map_or(0, |d| d.mc_font as isize),
        DTM_SETMCSTYLE => update(hwnd, |d| {
            std::mem::replace(&mut d.mc_style, lp as usize) as isize
        })
        .unwrap_or(0),
        DTM_GETMCSTYLE => get(hwnd).map_or(0, |d| d.mc_style as isize),
        DTM_CLOSEMONTHCAL => {
            drop_calendar(hwnd, false);
            0
        }
        DTM_GETIDEALSIZE => {
            let Some(d) = get(hwnd) else {
                return 0;
            };
            let f = font(hwnd);
            let text_w = measure(f, &display(hwnd, &d)).0;
            let check = if style(hwnd) & DTS_SHOWNONE != 0 {
                CHECK_W + 2
            } else {
                6
            };
            let w = check + text_w + 8 + BUTTON_W;
            let h = (line_height(f) + 10).max(22);
            if lp != 0 {
                std::ptr::write_unaligned(lp as *mut [i32; 2], [w, h]);
            }
            1
        }
        DTM_GETDATETIMEPICKERINFO => {
            // DATETIMEPICKERINFO : cbSize, rcCheck, stateCheck, rcButton,
            // stateButton, hwndEdit, hwndUD, hwndDropDown.
            let Some(d) = get(hwnd) else {
                return 0;
            };
            if lp != 0 {
                let (check, _, button) = zones(hwnd, &d);
                let base = lp as *mut u8;
                let put_rect = |at: usize, r: Rect| {
                    std::ptr::write_unaligned(
                        base.add(at) as *mut [i32; 4],
                        [r.left, r.top, r.right, r.bottom],
                    );
                };
                put_rect(4, check.unwrap_or_default());
                std::ptr::write_unaligned(base.add(20) as *mut u32, if d.none { 0 } else { 0x10 }); // STATE_SYSTEM_CHECKED
                put_rect(24, button);
                std::ptr::write_unaligned(
                    base.add(40) as *mut u32,
                    if d.dropped { 0x8 } else { 0 },
                ); // STATE_SYSTEM_PRESSED
                for at in [48usize, 56, 64] {
                    std::ptr::write_unaligned(base.add(at) as *mut usize, 0);
                }
            }
            0
        }
        // Le texte affiché suit la date : WM_SETTEXT ne le change pas.
        WM_SETTEXT => 1,
        _ => control_proc_impl(Kind::Static, hwnd, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(y: u16, mo: u16, d: u16, h: u16, mi: u16) -> Moment {
        Moment {
            year: y,
            month: mo,
            day: d,
            hour: h,
            minute: mi,
            second: 0,
            millis: 0,
        }
    }

    #[test]
    fn disposition_nmdatetimechange() {
        assert_eq!(std::mem::offset_of!(NmDateTimeChange, flags), 24);
        assert_eq!(std::mem::offset_of!(NmDateTimeChange, st), 28);
    }

    #[test]
    fn image_de_format() {
        assert_eq!(
            parse_format("dd/MM/yyyy HH:mm"),
            vec![
                Piece::Field('d', 2),
                Piece::Text("/".into()),
                Piece::Field('M', 2),
                Piece::Text("/".into()),
                Piece::Field('y', 4),
                Piece::Text(" ".into()),
                Piece::Field('H', 2),
                Piece::Text(":".into()),
                Piece::Field('m', 2),
            ]
        );
        assert_eq!(
            parse_format("'le' d MMMM 'l''an' yyyy"),
            vec![
                Piece::Text("le ".into()),
                Piece::Field('d', 1),
                Piece::Text(" ".into()),
                Piece::Field('M', 4),
                Piece::Text(" l'an ".into()),
                Piece::Field('y', 4),
            ]
        );
    }

    #[test]
    fn calendrier() {
        assert_eq!(day_of_week(2026, 12, 21), 1); // lundi
        assert_eq!(day_of_week(2000, 1, 1), 6); // samedi
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(add_days(2026, 12, 30, 3), (2027, 1, 2));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
    }

    #[test]
    fn crans_et_saisie() {
        let x = m(2024, 1, 31, 23, 59);
        assert_eq!(step(x, 'M', 1), m(2024, 2, 29, 23, 59));
        assert_eq!(step(x, 'd', 1), m(2024, 1, 1, 23, 59));
        assert_eq!(step(x, 'H', 1), m(2024, 1, 31, 0, 59));
        assert_eq!(step(x, 'm', 1), m(2024, 1, 31, 23, 0));
        assert_eq!(step(x, 'y', -1), m(2023, 1, 31, 23, 59));
        assert_eq!(step(x, 't', 1), m(2024, 1, 31, 11, 59));
        assert_eq!(typed(x, 'M', 2), Some(m(2024, 2, 29, 23, 59)));
        assert_eq!(typed(x, 'M', 13), None);
        assert_eq!(typed(x, 'y', 27), Some(m(2027, 1, 31, 23, 59)));
        assert_eq!(typed(x, 'h', 1), Some(m(2024, 1, 31, 13, 59)));
    }
}
