//! Éditeur de texte avancé avec coloration syntaxique, onglets multiples,
//! numéros de ligne et rechercher/remplacer. Style Notepad++ simplifié.

use crate::gfx::*;
use crate::wm;
use crate::wm::{Frame, Gfx, Mouse};
use winlux_testexe::*;

/// Taille maximale d'un document : 8 Mo par onglet (#209 : 32 Ko avant, un
/// fichier plus gros était tronqué et l'enregistrer perdait la fin).
const MAX_TEXT: usize = 8 << 20;
/// Limite de chargement ; les tests l'abaissent pour vérifier la troncature
/// sans générer 8 Mo (trop lent dans l'ISO live sous QEMU TCG).
static mut LOAD_LIMIT: usize = MAX_TEXT - 1;
const MAX_LINES: usize = 1 << 18;
const MAX_TABS: usize = 8;
const MAX_NAME: usize = 48;
const MAX_PATH: usize = 260;
const GUTTER_W: i32 = 52;
const TAB_H: i32 = 28;
const MENU_H: i32 = 24;
const FIND_H: i32 = 32;
const STATUS_H: i32 = 22;
const CHAR_H: i32 = 15;

// Syntax highlighting colors (editor-specific, not theme chrome)
const TEXT_KEYWORD: u32 = 0x00C586C0; // purple-pink
const TEXT_TYPE: u32 = 0x004EC9B0; // teal
const TEXT_STRING: u32 = 0x006AC3CE; // light teal (escaped repr)
const TEXT_COMMENT: u32 = 0x006A9955; // green
const TEXT_NUMBER: u32 = 0x00B5CEA8; // light green
const TEXT_PREPROC: u32 = 0x009CDCFE; // light blue

static mut HOVER_TAB: i32 = -1;

static mut MONO_FONT: Handle = core::ptr::null_mut();

unsafe fn mono() -> Handle {
    if MONO_FONT.is_null() {
        MONO_FONT = CreateFontA(
            CHAR_H,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            0,
            1, // FIXED_PITCH
            c"DejaVu Sans Mono".as_ptr(),
        );
    }
    MONO_FONT
}

/// Avance d'un caractère de la police à chasse fixe de l'éditeur, mesurée une
/// fois. text_width mesure la police proportionnelle : son « M », bien plus
/// large, écartait chaque lettre du texte (#1493).
fn char_w() -> i32 {
    static mut CW: i32 = 0;
    unsafe {
        if CW == 0 {
            let dc = CreateCompatibleDC(core::ptr::null_mut());
            SelectObject(dc, mono());
            let mut size = [0i32; 2];
            let ok = GetTextExtentPoint32A(dc, c"M".as_ptr(), 1, &mut size) != 0;
            DeleteDC(dc);
            CW = if ok && size[0] > 0 {
                size[0]
            } else {
                (CHAR_H * 60) / 100
            };
        }
        CW
    }
}

/// Largeur d'un texte écrit avec la police à chasse fixe de l'éditeur.
fn mono_w(s: &[u8]) -> i32 {
    s.len() as i32 * char_w()
}

// ── Texte UTF-8 (#837) ─────────────────────────────────────────────────────
// Le document garde les octets du fichier. Une séquence UTF-8 valide est un
// caractère ; un octet qui n'en commence pas une est lu en Windows-1252
// (ancien fichier), sans être modifié à l'enregistrement.

const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

fn cp1252_char(b: u8) -> u32 {
    if (0x80..0xA0).contains(&b) {
        CP1252_HIGH[(b - 0x80) as usize] as u32
    } else {
        b as u32
    }
}

/// Caractère qui commence à `i` (avant `end`) : (point de code, octets).
fn char_at(t: &[u8], i: usize, end: usize) -> (u32, usize) {
    let b = t[i];
    if b < 0x80 {
        return (b as u32, 1);
    }
    let (n, mut cp) = if b & 0xE0 == 0xC0 && b >= 0xC2 {
        (2, (b & 0x1F) as u32)
    } else if b & 0xF0 == 0xE0 {
        (3, (b & 0x0F) as u32)
    } else if b & 0xF8 == 0xF0 && b <= 0xF4 {
        (4, (b & 0x07) as u32)
    } else {
        return (cp1252_char(b), 1);
    };
    if i + n > end.min(t.len()) {
        return (cp1252_char(b), 1);
    }
    for k in 1..n {
        let c = t[i + k];
        if c & 0xC0 != 0x80 {
            return (cp1252_char(b), 1);
        }
        cp = (cp << 6) | (c & 0x3F) as u32;
    }
    let least = [0, 0, 0x80, 0x800, 0x10000][n];
    if cp < least || cp > 0x10FFFF || (0xD800..0xE000).contains(&cp) {
        return (cp1252_char(b), 1);
    }
    (cp, n)
}

/// Début du caractère qui finit à `pos` (> 0).
fn char_before(t: &[u8], pos: usize) -> usize {
    for k in 2..=4usize {
        if pos >= k && char_at(t, pos - k, pos).1 == k {
            return pos - k;
        }
    }
    pos - 1
}

/// Écrit `cp` en UTF-8 ; renvoie le nombre d'octets.
fn encode_utf8(cp: u32, out: &mut [u8; 4]) -> usize {
    match cp {
        0..=0x7F => {
            out[0] = cp as u8;
            1
        }
        0x80..=0x7FF => {
            out[0] = 0xC0 | (cp >> 6) as u8;
            out[1] = 0x80 | (cp & 0x3F) as u8;
            2
        }
        0x800..=0xFFFF => {
            out[0] = 0xE0 | (cp >> 12) as u8;
            out[1] = 0x80 | ((cp >> 6) & 0x3F) as u8;
            out[2] = 0x80 | (cp & 0x3F) as u8;
            3
        }
        _ => {
            out[0] = 0xF0 | (cp >> 18) as u8;
            out[1] = 0x80 | ((cp >> 12) & 0x3F) as u8;
            out[2] = 0x80 | ((cp >> 6) & 0x3F) as u8;
            out[3] = 0x80 | (cp & 0x3F) as u8;
            4
        }
    }
}

/// Colonnes affichées entre deux positions d'une ligne (tabulation = 4).
fn cols(d: &Doc, from: usize, to: usize) -> usize {
    let (mut i, mut c) = (from, 0);
    while i < to {
        if d.text[i] == b'\t' {
            c += 4;
            i += 1;
        } else {
            c += 1;
            i += char_at(&d.text, i, to).1;
        }
    }
    c
}

/// Position dans la ligne `l` à la colonne affichée `col` (ou sa fin).
fn pos_at_col(d: &Doc, l: usize, col: usize) -> usize {
    let (mut i, mut c) = (d.lines[l], 0);
    let end = line_end(d, l);
    while i < end {
        let w = if d.text[i] == b'\t' { 4 } else { 1 };
        if c + w > col {
            break;
        }
        c += w;
        i += char_at(&d.text, i, end).1;
    }
    i
}

/// Un caractère hors ASCII, par TextOutW (la police mono garde sa largeur de case).
unsafe fn text_char(hdc: Handle, font: Handle, color: u32, x: i32, y: i32, cp: u32) {
    let mut w = [0u16; 2];
    let n = if cp >= 0x10000 {
        let v = cp - 0x10000;
        w[0] = 0xD800 + (v >> 10) as u16;
        w[1] = 0xDC00 + (v & 0x3FF) as u16;
        2
    } else {
        w[0] = cp as u16;
        1
    };
    SelectObject(hdc, font);
    SetTextColor(hdc, chrome(color));
    TextOutW(hdc, x, y, w.as_ptr(), n);
}

/// Texte UTF-8 (ou Windows-1252 isolé) en UTF-16 ; renvoie le nombre d'unités.
fn to_utf16(s: &[u8], out: &mut [u16]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < s.len() && n + 2 <= out.len() {
        let (cp, len) = char_at(s, i, s.len());
        if cp >= 0x10000 {
            let v = cp - 0x10000;
            out[n] = 0xD800 + (v >> 10) as u16;
            out[n + 1] = 0xDC00 + (v & 0x3FF) as u16;
            n += 2;
        } else {
            out[n] = cp as u16;
            n += 1;
        }
        i += len;
    }
    n
}

/// UTF-16 → UTF-8 ; renvoie le nombre d'octets.
pub fn from_utf16(w: &[u16], out: &mut [u8]) -> usize {
    let (mut i, mut n) = (0, 0);
    while i < w.len() && w[i] != 0 {
        let mut cp = w[i] as u32;
        if (0xD800..0xDC00).contains(&cp)
            && i + 1 < w.len()
            && (0xDC00..0xE000).contains(&(w[i + 1] as u32))
        {
            cp = 0x10000 + ((cp - 0xD800) << 10) + (w[i + 1] as u32 - 0xDC00);
            i += 1;
        } else if (0xD800..0xE000).contains(&cp) {
            cp = 0xFFFD;
        }
        i += 1;
        let mut b = [0u8; 4];
        let len = encode_utf8(cp, &mut b);
        if n + len > out.len() {
            break;
        }
        out[n..n + len].copy_from_slice(&b[..len]);
        n += len;
    }
    n
}

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Plain,
    Rust,
    C,
    Python,
    Js,
    Shell,
}

/// Textes et index de lignes des onglets, à part du reste de l'état : des
/// tableaux entièrement nuls vont dans .bss (mémoire réservée à la demande,
/// rien dans le .exe) au lieu de 64 Mo de zéros dans .data.
static mut TEXTS: [[u8; MAX_TEXT]; MAX_TABS] = [[0; MAX_TEXT]; MAX_TABS];
static mut LINES: [[usize; MAX_LINES]; MAX_TABS] = [[0; MAX_LINES]; MAX_TABS];

/// Tampon de texte d'un onglet (numéro de case dans `TEXTS`).
#[derive(Clone, Copy)]
struct TextBuf(usize);
impl core::ops::Deref for TextBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { &(*core::ptr::addr_of!(TEXTS))[self.0] }
    }
}
impl core::ops::DerefMut for TextBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        unsafe { &mut (*core::ptr::addr_of_mut!(TEXTS))[self.0] }
    }
}

/// Débuts de ligne d'un onglet (case dans `LINES`).
#[derive(Clone, Copy)]
struct LineBuf(usize);
impl core::ops::Deref for LineBuf {
    type Target = [usize];
    fn deref(&self) -> &[usize] {
        unsafe { &(*core::ptr::addr_of!(LINES))[self.0] }
    }
}
impl core::ops::DerefMut for LineBuf {
    fn deref_mut(&mut self) -> &mut [usize] {
        unsafe { &mut (*core::ptr::addr_of_mut!(LINES))[self.0] }
    }
}

struct Doc {
    text: TextBuf,
    len: usize,
    lines: LineBuf,
    line_count: usize,
    cursor: usize,
    anchor: usize, // selection anchor (== cursor when no selection)
    scroll_y: i32,
    scroll_x: i32,
    modified: bool,
    name: [u8; MAX_NAME],
    name_len: usize,
    // Chemin complet du fichier (vide pour un document jamais enregistré).
    path: [u8; MAX_PATH],
    path_len: usize,
    lang: Lang,
    /// Fichier ouvert avec des fins de ligne Windows (CRLF) : elles sont
    /// rétablies à l'enregistrement.
    crlf: bool,
    /// Fichier plus gros que `MAX_TEXT` : seul le début est chargé, et
    /// l'enregistrer à son chemin perdrait la fin, donc c'est refusé.
    truncated: bool,
}

impl Doc {
    const fn new(slot: usize) -> Self {
        Doc {
            text: TextBuf(slot),
            len: 0,
            lines: LineBuf(slot),
            line_count: 1,
            cursor: 0,
            anchor: 0,
            scroll_y: 0,
            scroll_x: 0,
            modified: false,
            name: [0; MAX_NAME],
            name_len: 0,
            path: [0; MAX_PATH],
            path_len: 0,
            lang: Lang::Plain,
            crlf: false,
            truncated: false,
        }
    }
    /// Document vide qui garde ses tampons (un nouveau `Doc` sur la pile
    /// ne pèse que quelques centaines d'octets).
    fn reset(&mut self) {
        *self = Doc::new(self.text.0);
    }
}

struct State {
    tabs: [Doc; MAX_TABS],
    tab_count: usize,
    active: usize,
    // find/replace bar
    find_open: bool,
    replace_open: bool,
    find_buf: [u8; 128],
    find_len: usize,
    replace_buf: [u8; 128],
    replace_len: usize,
    find_focused: bool, // true = find field, false = replace field
    find_matches: usize,
    // barre « Enregistrer sous »
    save_open: bool,
    save_buf: [u8; MAX_PATH],
    save_len: usize,
    // onglet modifié dont la fermeture a été demandée une première fois
    close_pending: i32,
    // new tab counter
    counter: usize,
    // cursor blink
    blink_on: bool,
    blink_tick: u32,
}

static mut ST: State = State {
    tabs: [
        Doc::new(0),
        Doc::new(1),
        Doc::new(2),
        Doc::new(3),
        Doc::new(4),
        Doc::new(5),
        Doc::new(6),
        Doc::new(7),
    ],
    tab_count: 0,
    active: 0,
    find_open: false,
    replace_open: false,
    find_buf: [0; 128],
    find_len: 0,
    replace_buf: [0; 128],
    replace_len: 0,
    find_focused: true,
    find_matches: 0,
    save_open: false,
    save_buf: [0; MAX_PATH],
    save_len: 0,
    close_pending: -1,
    counter: 0,
    blink_on: true,
    blink_tick: 0,
};

pub const CUSTOM_TITLE: bool = true;

fn doc() -> &'static mut Doc {
    unsafe { &mut ST.tabs[ST.active] }
}

fn rebuild_lines(d: &mut Doc) {
    d.lines[0] = 0;
    d.line_count = 1;
    let mut i = 0;
    while i < d.len && d.line_count < MAX_LINES {
        if d.text[i] == b'\n' {
            d.lines[d.line_count] = i + 1;
            d.line_count += 1;
        }
        i += 1;
    }
}

fn line_of(d: &Doc, pos: usize) -> usize {
    // Recherche dichotomique : un fichier de plusieurs Mo a des centaines de
    // milliers de lignes.
    let lines = &d.lines[..d.line_count.max(1)];
    lines.partition_point(|&start| start <= pos).saturating_sub(1)
}

fn col_of(d: &Doc, pos: usize) -> usize {
    let l = line_of(d, pos);
    cols(d, d.lines[l], pos)
}

fn line_end(d: &Doc, l: usize) -> usize {
    if l + 1 < d.line_count {
        let e = d.lines[l + 1];
        if e > 0 && d.text[e - 1] == b'\n' {
            e - 1
        } else {
            e
        }
    } else {
        d.len
    }
}

fn sel_range(d: &Doc) -> (usize, usize) {
    if d.cursor <= d.anchor {
        (d.cursor, d.anchor)
    } else {
        (d.anchor, d.cursor)
    }
}

fn has_sel(d: &Doc) -> bool {
    d.cursor != d.anchor
}

fn delete_sel(d: &mut Doc) {
    if !has_sel(d) {
        return;
    }
    let (a, b) = sel_range(d);
    let gap = b - a;
    let mut i = a;
    while i + gap < d.len {
        d.text[i] = d.text[i + gap];
        i += 1;
    }
    d.len -= gap;
    d.cursor = a;
    d.anchor = a;
    d.modified = true;
    rebuild_lines(d);
}

/// Insère un bloc de texte en une fois (collage).
fn insert_bytes(d: &mut Doc, bytes: &[u8]) {
    delete_sel(d);
    let room = (MAX_TEXT - 1).saturating_sub(d.len);
    let mut clean = [0u8; 4096];
    let mut n = 0;
    for &c in bytes {
        if n == clean.len() || n == room {
            break;
        }
        if c == b'\r' {
            continue;
        }
        clean[n] = c;
        n += 1;
    }
    if n == 0 {
        return;
    }
    d.text.copy_within(d.cursor..d.len, d.cursor + n);
    d.text[d.cursor..d.cursor + n].copy_from_slice(&clean[..n]);
    d.len += n;
    d.cursor += n;
    d.anchor = d.cursor;
    d.modified = true;
    rebuild_lines(d);
}

unsafe fn copy_selection(cut: bool) {
    let d = doc();
    if !has_sel(d) {
        return;
    }
    let (a, b) = sel_range(d);
    // Texte Unicode (CF_UNICODETEXT), fins de ligne Windows.
    let mut wide = [0u16; 8192];
    let mut n = 0;
    let mut i = a;
    while i < b && n + 3 <= wide.len() {
        if d.text[i] == b'\n' {
            wide[n] = 13;
            wide[n + 1] = 10;
            n += 2;
            i += 1;
            continue;
        }
        let (cp, len) = char_at(&d.text, i, b);
        n += to_utf16_char(cp, &mut wide[n..]);
        i += len;
    }
    set_clipboard_wide(&wide[..n]);
    if cut {
        delete_sel(d);
    }
}

fn to_utf16_char(cp: u32, out: &mut [u16]) -> usize {
    if cp >= 0x10000 {
        let v = cp - 0x10000;
        out[0] = 0xD800 + (v >> 10) as u16;
        out[1] = 0xDC00 + (v & 0x3FF) as u16;
        2
    } else {
        out[0] = cp as u16;
        1
    }
}

unsafe fn set_clipboard_wide(w: &[u16]) -> bool {
    let h = GlobalAlloc(0x0002, (w.len() + 1) * 2);
    if h.is_null() {
        return false;
    }
    let p = GlobalLock(h) as *mut u16;
    if p.is_null() {
        return false;
    }
    core::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
    *p.add(w.len()) = 0;
    GlobalUnlock(h);
    if OpenClipboard(core::ptr::null_mut()) == 0 {
        return false;
    }
    EmptyClipboard();
    let ok = SetClipboardData(crate::cliphist::CF_UNICODETEXT, h as usize) != 0;
    CloseClipboard();
    ok
}

/// Texte Unicode du presse-papiers en UTF-8 ; 0 s'il n'y en a pas.
unsafe fn clipboard_utf8(out: &mut [u8]) -> usize {
    if OpenClipboard(core::ptr::null_mut()) == 0 {
        return 0;
    }
    let mut n = 0;
    let h = GetClipboardData(crate::cliphist::CF_UNICODETEXT) as Handle;
    if !h.is_null() {
        let units = GlobalSize(h) / 2;
        let p = GlobalLock(h) as *const u16;
        if !p.is_null() {
            n = from_utf16(core::slice::from_raw_parts(p, units), out);
            GlobalUnlock(h);
        }
    }
    CloseClipboard();
    n
}

/// Colle le texte du presse-papiers au curseur (Ctrl+V et historique Win+V).
pub unsafe fn paste_from_clipboard() {
    let mut buf = [0u8; 4096];
    let mut n = clipboard_utf8(&mut buf);
    if n == 0 {
        // Texte ANSI seul : Windows-1252 → UTF-8.
        let mut ansi = [0u8; 1365];
        let k = crate::cliphist::get_text(&mut ansi);
        for &c in &ansi[..k] {
            let mut b = [0u8; 4];
            let len = encode_utf8(cp1252_char(c), &mut b);
            buf[n..n + len].copy_from_slice(&b[..len]);
            n += len;
        }
    }
    if n > 0 {
        insert_bytes(doc(), &buf[..n]);
    }
}

fn insert_char(d: &mut Doc, c: u8) {
    delete_sel(d);
    if d.len >= MAX_TEXT - 1 {
        return;
    }
    let mut i = d.len;
    while i > d.cursor {
        d.text[i] = d.text[i - 1];
        i -= 1;
    }
    d.text[d.cursor] = c;
    d.len += 1;
    d.cursor += 1;
    d.anchor = d.cursor;
    d.modified = true;
    rebuild_lines(d);
}

fn detect_lang(name: &[u8], len: usize) -> Lang {
    if len < 2 {
        return Lang::Plain;
    }
    let mut dot = len;
    let mut i = len;
    while i > 0 {
        i -= 1;
        if name[i] == b'.' {
            dot = i;
            break;
        }
    }
    if dot >= len {
        return Lang::Plain;
    }
    let ext = &name[dot + 1..len];
    if ext == b"rs" {
        return Lang::Rust;
    }
    if ext == b"c" || ext == b"h" || ext == b"cpp" || ext == b"hpp" || ext == b"cc" {
        return Lang::C;
    }
    if ext == b"py" {
        return Lang::Python;
    }
    if ext == b"js" || ext == b"ts" || ext == b"jsx" || ext == b"tsx" || ext == b"json" {
        return Lang::Js;
    }
    if ext == b"sh" || ext == b"bash" {
        return Lang::Shell;
    }
    Lang::Plain
}

/// Nom de fichier : ce qui suit le dernier séparateur.
fn basename(path: &[u8]) -> &[u8] {
    let mut start = 0;
    for (i, &c) in path.iter().enumerate() {
        if c == b'\\' || c == b'/' {
            start = i + 1;
        }
    }
    &path[start..]
}

/// Mémorise le chemin complet du document, son nom d'onglet et son langage.
fn set_path(d: &mut Doc, path: &[u8]) {
    let pn = path.len().min(MAX_PATH);
    d.path[..pn].copy_from_slice(&path[..pn]);
    d.path_len = pn;
    // Nom d'onglet affiché par TextOutA : UTF-8 → Windows-1252 (#838).
    let name = basename(&path[..pn]);
    let mut shown = [0u8; MAX_PATH];
    let k = name.len().min(MAX_PATH);
    shown[..k].copy_from_slice(&name[..k]);
    let k = crate::store::utf8_to_cp1252(&mut shown, k);
    let n = k.min(MAX_NAME);
    d.name[..n].copy_from_slice(&shown[..n]);
    d.name_len = n;
    d.lang = detect_lang(&d.name, d.name_len);
}

/// Chemin en UTF-16 : UTF-8, ou Windows-1252 pour un octet isolé (chemin
/// tapé ou venu d'un programme ANSI) ; nul si trop long ou vide (#838).
fn wpath(buf: &mut [u16; MAX_PATH + 1], s: &[u8]) -> *const u16 {
    if s.is_empty() || s.len() >= MAX_PATH || s.contains(&0) {
        return core::ptr::null();
    }
    let n = to_utf16(s, &mut buf[..MAX_PATH]);
    buf[n] = 0;
    buf.as_ptr()
}

/// Écrit le texte du document à son chemin. Vrai si tout est écrit.
unsafe fn write_doc(d: &mut Doc) -> bool {
    let mut w = [0u16; MAX_PATH + 1];
    let p = wpath(&mut w, &d.path[..d.path_len]);
    if p.is_null() {
        return false;
    }
    let h = CreateFileW(
        p,
        0x4000_0000, // GENERIC_WRITE
        0,
        core::ptr::null_mut(),
        2,    // CREATE_ALWAYS
        0x80, // FILE_ATTRIBUTE_NORMAL
        core::ptr::null_mut(),
    );
    if h.is_null() || h as isize == -1 {
        return false;
    }
    let ok = if d.crlf {
        // Fins de ligne Windows d'origine rétablies, par morceaux.
        let mut out = [0u8; 65536];
        let mut n = 0;
        let mut ok = true;
        for i in 0..=d.len {
            if i == d.len || n + 2 > out.len() {
                let mut written = 0u32;
                ok &= WriteFile(h, out.as_ptr(), n as u32, &mut written, core::ptr::null_mut()) != 0
                    && written as usize == n;
                n = 0;
                if i == d.len {
                    break;
                }
            }
            if d.text[i] == b'\n' {
                out[n] = b'\r';
                n += 1;
            }
            out[n] = d.text[i];
            n += 1;
        }
        ok
    } else {
        let mut written = 0u32;
        WriteFile(h, d.text.as_ptr(), d.len as u32, &mut written, core::ptr::null_mut()) != 0
            && written as usize == d.len
    };
    CloseHandle(h);
    if ok {
        d.modified = false;
    }
    ok
}

/// Message « <préfixe><nom> » dans la zone de notification.
unsafe fn toast_named(prefix: &[u8], name: &[u8]) {
    let mut buf = [0u8; 200];
    let pn = prefix.len().min(buf.len());
    buf[..pn].copy_from_slice(&prefix[..pn]);
    let nn = name.len().min(buf.len() - pn);
    buf[pn..pn + nn].copy_from_slice(&name[..nn]);
    crate::desktop::toast(&buf[..pn + nn]);
}

unsafe fn report_save(ok: bool, name: &[u8]) {
    if ok {
        toast_named(
            tr4(&[b"Enregistr\xE9 : ", b"Saved: ", b"Guardado: ", b"Gespeichert: "]),
            name,
        );
    } else {
        toast_named(
            tr4(&[
                b"Impossible d'enregistrer ",
                b"Couldn't save ",
                b"No se pudo guardar ",
                b"Speichern fehlgeschlagen: ",
            ]),
            name,
        );
    }
}

/// Ctrl+S : écrit le document à son chemin ; sans chemin (ou Ctrl+Maj+S),
/// ouvre la barre « Enregistrer sous ».
pub unsafe fn save_active(save_as: bool) {
    let d = doc();
    if save_as || d.path_len == 0 {
        ST.find_open = false;
        ST.replace_open = false;
        ST.save_open = true;
        // Pré-remplir avec le chemin connu, sinon le nom de l'onglet.
        let src: &[u8] = if d.path_len > 0 {
            &d.path[..d.path_len]
        } else {
            &d.name[..d.name_len]
        };
        let n = src.len().min(MAX_PATH - 1);
        ST.save_buf[..n].copy_from_slice(&src[..n]);
        ST.save_len = n;
        return;
    }
    if d.truncated {
        // Écrire le début seul perdrait la fin du fichier d'origine.
        crate::desktop::toast(tr4(&[
            b"Fichier trop volumineux, charg\xE9 en partie : utilisez Enregistrer sous pour ne pas perdre la fin.",
            b"File too large, partly loaded: use Save as so the end isn't lost.",
            b"Archivo demasiado grande, cargado en parte: use Guardar como para no perder el final.",
            b"Datei zu gro\xDF, nur teilweise geladen: Speichern unter verwenden, damit das Ende nicht verloren geht.",
        ]));
        return;
    }
    let ok = write_doc(d);
    ST.close_pending = -1;
    report_save(ok, &d.name[..d.name_len]);
}

/// Entrée dans la barre « Enregistrer sous » : un chemin absolu (lecteur ou
/// « \ ») est pris tel quel, un simple nom va dans C:\Documents.
unsafe fn save_as_confirm() {
    let mut typed = &ST.save_buf[..ST.save_len];
    while let [b' ', rest @ ..] = typed {
        typed = rest;
    }
    while let [rest @ .., b' '] = typed {
        typed = rest;
    }
    if typed.is_empty() {
        return;
    }
    let mut full = [0u8; MAX_PATH];
    let absolute = typed.contains(&b':') || typed.starts_with(b"\\") || typed.starts_with(b"/");
    let n = if absolute {
        if typed.len() >= MAX_PATH {
            0
        } else {
            full[..typed.len()].copy_from_slice(typed);
            typed.len()
        }
    } else {
        let dir: &[u8] = b"C:\\Documents";
        let mut w = [0u16; MAX_PATH + 1];
        CreateDirectoryW(wpath(&mut w, dir), core::ptr::null_mut());
        let n = dir.len() + 1 + typed.len();
        if n >= MAX_PATH {
            0
        } else {
            full[..dir.len()].copy_from_slice(dir);
            full[dir.len()] = b'\\';
            full[dir.len() + 1..n].copy_from_slice(typed);
            n
        }
    };
    if n == 0 {
        crate::desktop::toast(tr4(&[
            b"Chemin trop long",
            b"Path too long",
            b"Ruta demasiado larga",
            b"Pfad zu lang",
        ]));
        return;
    }
    let d = doc();
    set_path(d, &full[..n]);
    // Chemin choisi explicitement : le document tronqué devient un nouveau
    // fichier, Ctrl+S y écrira ensuite normalement.
    d.truncated = false;
    ST.save_open = false;
    ST.close_pending = -1;
    let ok = write_doc(d);
    report_save(ok, &d.name[..d.name_len]);
}

/// Fermeture d'un onglet : un onglet modifié demande une seconde fermeture
/// (ou Ctrl+S) avant d'abandonner le texte.
unsafe fn request_close(idx: usize) {
    if ST.tabs[idx].modified && ST.close_pending != idx as i32 {
        ST.close_pending = idx as i32;
        crate::desktop::toast(tr4(&[
            b"Modifications non enregistr\xE9es : Ctrl+S pour enregistrer, fermez \xE0 nouveau pour abandonner",
            b"Unsaved changes: Ctrl+S to save, close again to discard",
            b"Cambios sin guardar: Ctrl+S para guardar, cierre de nuevo para descartar",
            b"Nicht gespeichert: Strg+S zum Speichern, erneut schlie\xDFen zum Verwerfen",
        ]));
        return;
    }
    ST.close_pending = -1;
    close_tab(idx);
}

/// Hauteur de la barre affichée sous les menus (recherche, remplacement ou
/// enregistrement).
fn bar_h() -> i32 {
    unsafe {
        if ST.save_open {
            FIND_H
        } else if ST.find_open && ST.replace_open {
            FIND_H * 2
        } else if ST.find_open {
            FIND_H
        } else {
            0
        }
    }
}

/// Ajoute un morceau de fichier au document (les CR sont retirés et notés).
fn append_raw(d: &mut Doc, data: &[u8]) {
    for &c in data {
        if c == b'\r' {
            d.crlf = true;
            continue;
        }
        if d.len >= unsafe { LOAD_LIMIT } {
            d.truncated = true;
            return;
        }
        d.text[d.len] = c;
        d.len += 1;
    }
}

fn begin_load(d: &mut Doc) {
    d.len = 0;
    d.cursor = 0;
    d.anchor = 0;
    d.scroll_y = 0;
    d.scroll_x = 0;
    d.modified = false;
    d.crlf = false;
    d.truncated = false;
}

/// Ouvre un fichier entier dans l'onglet actif (jusqu'à 8 Mo ; au-delà, le
/// début est chargé et le document est protégé contre l'enregistrement).
pub unsafe fn load_file_into_active(path: &[u8]) -> bool {
    let mut w = [0u16; MAX_PATH + 1];
    let p = wpath(&mut w, path);
    if p.is_null() {
        return false;
    }
    let h = CreateFileW(p, 0x8000_0000, 1, core::ptr::null_mut(), 3, 0, core::ptr::null_mut());
    if h.is_null() || h as isize == -1 {
        return false;
    }
    let d = doc();
    begin_load(d);
    let mut chunk = [0u8; 65536];
    loop {
        let mut got = 0u32;
        if ReadFile(h, chunk.as_mut_ptr(), chunk.len() as u32, &mut got, core::ptr::null_mut()) == 0
            || got == 0
        {
            break;
        }
        append_raw(d, &chunk[..got as usize]);
        if d.truncated {
            break;
        }
    }
    CloseHandle(h);
    finish_load(d, path);
    if d.truncated {
        crate::desktop::toast(tr4(&[
            b"Fichier de plus de 8 Mo : seul le d\xE9but est affich\xE9, utilisez Enregistrer sous.",
            b"File larger than 8 MB: only the beginning is shown, use Save as.",
            b"Archivo de m\xE1s de 8 MB: solo se muestra el principio, use Guardar como.",
            b"Datei gr\xF6\xDFer als 8 MB: nur der Anfang wird angezeigt, nutzen Sie Speichern unter.",
        ]));
    }
    true
}

pub unsafe fn load_into_active(data: &[u8], path: &[u8]) {
    let d = doc();
    begin_load(d);
    append_raw(d, data);
    finish_load(d, path);
}

fn finish_load(d: &mut Doc, path: &[u8]) {
    d.cursor = d.len;
    // L'ancre doit suivre le curseur : sinon tout le fichier est sélectionné
    // à l'ouverture et la première touche le remplace.
    d.anchor = d.cursor;
    set_path(d, path);
    rebuild_lines(d);
}

pub unsafe fn open_new() {
    if ST.tab_count >= MAX_TABS {
        return;
    }
    let idx = ST.tab_count;
    ST.tabs[idx].reset();
    ST.counter += 1;
    let prefix = tr4(&[
        b"Sans titre ",
        b"Untitled ",
        b"Sin t\xEDtulo ",
        b"Unbenannt ",
    ]);
    let mut n = 0;
    while n < prefix.len() && n < MAX_NAME {
        ST.tabs[idx].name[n] = prefix[n];
        n += 1;
    }
    let mut v = ST.counter;
    let mut digits = [0u8; 6];
    let mut dc = 0;
    if v == 0 {
        digits[0] = b'0';
        dc = 1;
    } else {
        while v > 0 && dc < 6 {
            digits[dc] = b'0' + (v % 10) as u8;
            v /= 10;
            dc += 1;
        }
    }
    let mut j = 0;
    while j < dc && n < MAX_NAME {
        ST.tabs[idx].name[n] = digits[dc - 1 - j];
        n += 1;
        j += 1;
    }
    ST.tabs[idx].name_len = n;
    ST.tab_count += 1;
    ST.active = idx;
}

pub unsafe fn draw(g: &mut Gfx, f: &Frame) {
    let cw = char_w();
    let d = &ST.tabs[ST.active];
    let r = f.client;
    let tr = f.title;
    let p = pal();

    // === Tab bar (in title area) ===
    fill(g.hdc, g.b, tr.left, tr.top, tr.right, tr.bottom, p.surface);
    let mut tx = tr.left + 4;
    for i in 0..ST.tab_count {
        let t = &ST.tabs[i];
        let name = &t.name[..t.name_len];
        let tw = text_width(name, 11) + 24;
        let bg = if i == ST.active {
            p.window
        } else if HOVER_TAB == i as i32 {
            p.hover
        } else {
            p.surface
        };
        let fg = if i == ST.active { p.text } else { p.text3 };
        fill(g.hdc, g.b, tx, tr.top, tx + tw, tr.bottom, bg);
        if i == ST.active {
            fill(g.hdc, g.b, tx, tr.bottom - 2, tx + tw, tr.bottom, p.accent);
        }
        let label_y = tr.top + (tr.bottom - tr.top - 11) / 2;
        if t.modified {
            text(g.hdc, g.f.small, fg, tx + 6, label_y, b"\xB7 ");
            text(g.hdc, g.f.small, fg, tx + 16, label_y, name);
        } else {
            text(g.hdc, g.f.small, fg, tx + 8, label_y, name);
        }
        // Close button
        let cx = tx + tw - 16;
        let cy = tr.top + (tr.bottom - tr.top) / 2;
        text(g.hdc, g.f.small, p.text3, cx - 2, cy - 6, b"x");
        tx += tw + 2;
    }
    // "+" button
    if ST.tab_count < MAX_TABS {
        round_rect(
            g.hdc,
            g.b,
            tx + 2,
            tr.top + 6,
            tx + 22,
            tr.bottom - 6,
            4,
            p.surface2,
        );
        text(g.hdc, g.f.small, p.text3, tx + 7, tr.top + 8, b"+");
    }

    // === Menu bar ===
    let my = r.top;
    fill(g.hdc, g.b, r.left, my, r.right, my + MENU_H, p.surface);
    let menus: [&[u8]; 4] = [
        tr4(&[b"Fichier", b"File", b"Archivo", b"Datei"]),
        tr4(&[b"\xC9dition", b"Edit", b"Edici\xF3n", b"Bearbeiten"]),
        tr4(&[b"Affichage", b"View", b"Ver", b"Ansicht"]),
        tr4(&[b"Aide", b"Help", b"Ayuda", b"Hilfe"]),
    ];
    let mut mx = r.left + 8;
    for item in &menus {
        text(g.hdc, g.f.small, p.text2, mx, my + 6, *item);
        mx += text_width(*item, 11) + 16;
    }

    // === Save-as bar ===
    let find_y = my + MENU_H;
    let ey = if ST.save_open {
        fill(g.hdc, g.b, r.left, find_y, r.right, find_y + FIND_H, p.surface2);
        let label = tr4(&[
            b"Enregistrer sous :",
            b"Save as:",
            b"Guardar como:",
            b"Speichern unter:",
        ]);
        let field_x = r.left + 12 + text_width(label, 11) + 8;
        let field_w = (r.right - 40 - field_x).max(120);
        text(g.hdc, g.f.small, p.text2, r.left + 8, find_y + 9, label);
        round_rect(
            g.hdc,
            g.b,
            field_x,
            find_y + 4,
            field_x + field_w,
            find_y + FIND_H - 4,
            4,
            p.surface,
        );
        // Afficher la fin du chemin quand il déborde du champ.
        let cw_field = ((field_w - 8) / cw.max(1)).max(1) as usize;
        let shown = &ST.save_buf[ST.save_len.saturating_sub(cw_field)..ST.save_len];
        text(g.hdc, mono(), p.text, field_x + 4, find_y + 8, shown);
        let scx = field_x + 4 + mono_w(shown);
        fill(g.hdc, g.b, scx, find_y + 7, scx + 1, find_y + FIND_H - 7, p.text);
        text(g.hdc, g.f.small, p.text3, r.right - 24, find_y + 9, b"x");
        find_y + FIND_H
    } else if ST.find_open {
        let fh = if ST.replace_open { FIND_H * 2 } else { FIND_H };
        fill(g.hdc, g.b, r.left, find_y, r.right, find_y + fh, p.surface2);
        // Find field
        let field_x = r.left + 80;
        let field_w = (r.right - r.left - 160).min(400).max(120);
        round_rect(
            g.hdc,
            g.b,
            field_x,
            find_y + 4,
            field_x + field_w,
            find_y + FIND_H - 4,
            4,
            p.surface,
        );
        text(
            g.hdc,
            g.f.small,
            p.text2,
            r.left + 8,
            find_y + 9,
            tr4(&[b"Chercher:", b"Find:", b"Buscar:", b"Suchen:"]),
        );
        text(
            g.hdc,
            mono(),
            p.text,
            field_x + 4,
            find_y + 8,
            &ST.find_buf[..ST.find_len],
        );
        // Cursor in find field
        if ST.find_focused {
            let fcx = field_x + 4 + mono_w(&ST.find_buf[..ST.find_len]);
            fill(
                g.hdc,
                g.b,
                fcx,
                find_y + 7,
                fcx + 1,
                find_y + FIND_H - 7,
                p.text,
            );
        }
        // Match count
        let mut mbuf = [0u8; 32];
        let mc = format_usize(ST.find_matches, &mut mbuf);
        text(
            g.hdc,
            g.f.small,
            p.text3,
            field_x + field_w + 8,
            find_y + 9,
            &mbuf[..mc],
        );
        // Close button
        text(g.hdc, g.f.small, p.text3, r.right - 24, find_y + 9, b"x");

        if ST.replace_open {
            let ry = find_y + FIND_H;
            round_rect(
                g.hdc,
                g.b,
                field_x,
                ry + 4,
                field_x + field_w,
                ry + FIND_H - 4,
                4,
                p.surface,
            );
            text(
                g.hdc,
                g.f.small,
                p.text2,
                r.left + 8,
                ry + 9,
                tr4(&[b"Remplacer:", b"Replace:", b"Reemplazar:", b"Ersetzen:"]),
            );
            text(
                g.hdc,
                mono(),
                p.text,
                field_x + 4,
                ry + 8,
                &ST.replace_buf[..ST.replace_len],
            );
            if !ST.find_focused {
                let rcx = field_x + 4 + mono_w(&ST.replace_buf[..ST.replace_len]);
                fill(g.hdc, g.b, rcx, ry + 7, rcx + 1, ry + FIND_H - 7, p.text);
            }
            // "Remplacer" button
            let bx = field_x + field_w + 8;
            round_rect(
                g.hdc,
                g.b,
                bx,
                ry + 4,
                bx + 72,
                ry + FIND_H - 4,
                4,
                p.surface,
            );
            text(
                g.hdc,
                g.f.small,
                p.text2,
                bx + 6,
                ry + 9,
                tr4(&[b"Rempl.", b"Repl.", b"Reempl.", b"Ersetz."]),
            );
            // "Tout remplacer" button
            round_rect(
                g.hdc,
                g.b,
                bx + 78,
                ry + 4,
                bx + 150,
                ry + FIND_H - 4,
                4,
                p.surface,
            );
            text(
                g.hdc,
                g.f.small,
                p.text2,
                bx + 84,
                ry + 9,
                tr4(&[b"Tout", b"All", b"Todo", b"Alle"]),
            );
        }

        find_y + fh
    } else {
        find_y
    };

    // === Editor background ===
    fill(
        g.hdc,
        g.b,
        r.left,
        ey,
        r.right,
        r.bottom - STATUS_H,
        p.window,
    );

    // === Line number gutter ===
    fill(
        g.hdc,
        g.b,
        r.left,
        ey,
        r.left + GUTTER_W,
        r.bottom - STATUS_H,
        p.surface,
    );
    line(
        g.hdc,
        g.b,
        r.left + GUTTER_W,
        ey,
        r.left + GUTTER_W,
        r.bottom - STATUS_H,
        1,
        p.border,
    );

    let editor_x = r.left + GUTTER_W + 4;
    let editor_y = ey;
    let editor_h = r.bottom - STATUS_H - ey;
    let visible_lines = (editor_h / CHAR_H).max(1) as usize;

    // Count find matches
    if ST.find_open && ST.find_len > 0 {
        ST.find_matches = count_matches(d);
    } else {
        ST.find_matches = 0;
    }

    // === Draw lines with syntax highlighting ===
    let first_line = (d.scroll_y / CHAR_H).max(0) as usize;
    let (sel_a, sel_b) = sel_range(d);
    let mut y = editor_y - (d.scroll_y % CHAR_H);
    let mut li = first_line;

    while li < d.line_count && y < r.bottom - STATUS_H {
        // Line number
        let mut nbuf = [0u8; 32];
        let nc = format_usize(li + 1, &mut nbuf);
        let nw = mono_w(&nbuf[..nc]);
        text(
            g.hdc,
            mono(),
            p.text3,
            r.left + GUTTER_W - 4 - nw,
            y,
            &nbuf[..nc],
        );

        let ls = d.lines[li];
        let le = line_end(d, li);

        // Selection highlight for this line
        if sel_a != sel_b {
            let line_sa = if sel_a < ls {
                0
            } else if sel_a > le {
                le - ls
            } else {
                sel_a - ls
            };
            let line_sb = if sel_b < ls {
                0
            } else if sel_b > le {
                le - ls
            } else {
                sel_b - ls
            };
            if line_sa < line_sb {
                let sx = editor_x + (cols(d, ls, ls + line_sa) as i32) * cw - d.scroll_x;
                let ex = editor_x + (cols(d, ls, ls + line_sb) as i32) * cw - d.scroll_x;
                fill(g.hdc, g.b, sx, y, ex, y + CHAR_H, p.selected);
            }
            // If selection spans past this line end, highlight to edge
            if sel_a <= le && sel_b > le && li + 1 < d.line_count {
                let sx = editor_x + (cols(d, ls, le) as i32) * cw - d.scroll_x;
                fill(g.hdc, g.b, sx, y, sx + cw, y + CHAR_H, p.selected);
            }
        }

        // Draw characters with syntax coloring
        if ls < le {
            draw_line_highlighted(g, d, ls, le, editor_x - d.scroll_x, y);
        }

        // Find match highlight
        if ST.find_open && ST.find_len > 0 && ls < le {
            highlight_find_matches(g, d, ls, le, editor_x - d.scroll_x, y, cw);
        }

        li += 1;
        y += CHAR_H;
    }

    // === Cursor ===
    if ST.blink_on {
        let cl = line_of(d, d.cursor);
        let cc = col_of(d, d.cursor) as i32;
        let cy = editor_y + (cl as i32) * CHAR_H - d.scroll_y;
        if cy >= editor_y && cy < r.bottom - STATUS_H {
            let cx = editor_x + cc * cw - d.scroll_x;
            fill(
                g.hdc,
                g.b,
                cx,
                cy,
                cx + crate::gfx::caret_w(2),
                cy + CHAR_H,
                p.text2,
            );
        }
    }

    // === Status bar ===
    fill(
        g.hdc,
        g.b,
        r.left,
        r.bottom - STATUS_H,
        r.right,
        r.bottom,
        p.accent,
    );
    let cl = line_of(d, d.cursor) + 1;
    let cc = col_of(d, d.cursor) + 1;
    let mut sbuf = [0u8; 80];
    let sn = format_status(&mut sbuf, cl, cc, d.lang);
    text(
        g.hdc,
        g.f.small,
        p.on_accent,
        r.right - 280,
        r.bottom - STATUS_H + 5,
        &sbuf[..sn],
    );
    // Left side: tab name
    text(
        g.hdc,
        g.f.small,
        p.on_accent,
        r.left + 8,
        r.bottom - STATUS_H + 5,
        &d.name[..d.name_len],
    );
}

unsafe fn draw_line_highlighted(g: &mut Gfx, d: &Doc, start: usize, end: usize, x0: i32, y: i32) {
    let cw = char_w();
    let lang = d.lang;
    let mut i = start;
    let mut cx = x0;

    while i < end {
        // Determine token color
        let (color, skip) = token_color(d, i, end, lang);

        // Draw characters in this token
        let tok_end = i + skip;
        while i < tok_end && i < end {
            let (cp, len) = char_at(&d.text, i, end);
            if cp == 9 {
                cx += cw * 4;
            } else if (0x20..0x7F).contains(&cp) {
                let buf = [cp as u8];
                text(g.hdc, mono(), color, cx, y, &buf);
                cx += cw;
            } else if cp >= 0xA0 {
                text_char(g.hdc, mono(), color, cx, y, cp);
                cx += cw;
            } else {
                cx += cw;
            }
            i += len;
        }
    }
}

fn token_color(d: &Doc, pos: usize, line_end: usize, lang: Lang) -> (u32, usize) {
    let text_default = unsafe { pal().text };
    if lang == Lang::Plain {
        return (text_default, 1);
    }

    let c = d.text[pos];

    // Line comment
    if pos + 1 < line_end && d.text[pos] == b'/' && d.text[pos + 1] == b'/' {
        return (TEXT_COMMENT, line_end - pos);
    }
    // Python/shell comment
    if (lang == Lang::Python || lang == Lang::Shell) && c == b'#' {
        return (TEXT_COMMENT, line_end - pos);
    }

    // String literals
    if c == b'"' || c == b'\'' {
        let q = c;
        let mut i = pos + 1;
        while i < line_end {
            if d.text[i] == b'\\' && i + 1 < line_end {
                i += 2;
                continue;
            }
            if d.text[i] == q {
                return (TEXT_STRING, i - pos + 1);
            }
            i += 1;
        }
        return (TEXT_STRING, line_end - pos);
    }

    // Numbers
    if c >= b'0' && c <= b'9' {
        let mut i = pos + 1;
        while i < line_end
            && (d.text[i].is_ascii_alphanumeric() || d.text[i] == b'.' || d.text[i] == b'_')
        {
            i += 1;
        }
        return (TEXT_NUMBER, i - pos);
    }

    // Preprocessor (C)
    if lang == Lang::C && c == b'#' {
        return (TEXT_PREPROC, line_end - pos);
    }

    // Keywords / identifiers
    if c.is_ascii_alphabetic() || c == b'_' {
        let mut i = pos + 1;
        while i < line_end && (d.text[i].is_ascii_alphanumeric() || d.text[i] == b'_') {
            i += 1;
        }
        let word = &d.text[pos..i];
        let color = classify_word(word, lang);
        return (color, i - pos);
    }

    (text_default, 1)
}

fn classify_word(w: &[u8], lang: Lang) -> u32 {
    let text_default = unsafe { pal().text };
    match lang {
        Lang::Rust => {
            if matches!(
                w,
                b"fn"
                    | b"let"
                    | b"mut"
                    | b"if"
                    | b"else"
                    | b"match"
                    | b"for"
                    | b"while"
                    | b"loop"
                    | b"return"
                    | b"break"
                    | b"continue"
                    | b"pub"
                    | b"use"
                    | b"mod"
                    | b"struct"
                    | b"enum"
                    | b"impl"
                    | b"trait"
                    | b"const"
                    | b"static"
                    | b"unsafe"
                    | b"where"
                    | b"as"
                    | b"in"
                    | b"ref"
                    | b"self"
                    | b"Self"
                    | b"super"
                    | b"crate"
                    | b"type"
                    | b"async"
                    | b"await"
                    | b"move"
                    | b"dyn"
                    | b"extern"
            ) {
                TEXT_KEYWORD
            } else if matches!(
                w,
                b"u8"
                    | b"u16"
                    | b"u32"
                    | b"u64"
                    | b"u128"
                    | b"usize"
                    | b"i8"
                    | b"i16"
                    | b"i32"
                    | b"i64"
                    | b"i128"
                    | b"isize"
                    | b"f32"
                    | b"f64"
                    | b"bool"
                    | b"char"
                    | b"str"
                    | b"String"
                    | b"Vec"
                    | b"Option"
                    | b"Result"
                    | b"Box"
                    | b"true"
                    | b"false"
                    | b"None"
                    | b"Some"
                    | b"Ok"
                    | b"Err"
            ) {
                TEXT_TYPE
            } else {
                text_default
            }
        }
        Lang::C => {
            if matches!(
                w,
                b"if"
                    | b"else"
                    | b"for"
                    | b"while"
                    | b"do"
                    | b"switch"
                    | b"case"
                    | b"break"
                    | b"continue"
                    | b"return"
                    | b"goto"
                    | b"typedef"
                    | b"struct"
                    | b"union"
                    | b"enum"
                    | b"extern"
                    | b"static"
                    | b"const"
                    | b"volatile"
                    | b"register"
                    | b"sizeof"
                    | b"inline"
                    | b"restrict"
                    | b"define"
                    | b"include"
                    | b"ifdef"
                    | b"ifndef"
                    | b"endif"
                    | b"pragma"
            ) {
                TEXT_KEYWORD
            } else if matches!(
                w,
                b"int"
                    | b"char"
                    | b"short"
                    | b"long"
                    | b"float"
                    | b"double"
                    | b"void"
                    | b"unsigned"
                    | b"signed"
                    | b"size_t"
                    | b"bool"
                    | b"uint8_t"
                    | b"uint16_t"
                    | b"uint32_t"
                    | b"uint64_t"
                    | b"int8_t"
                    | b"int16_t"
                    | b"int32_t"
                    | b"int64_t"
                    | b"NULL"
                    | b"true"
                    | b"false"
            ) {
                TEXT_TYPE
            } else {
                text_default
            }
        }
        Lang::Python => {
            if matches!(
                w,
                b"def"
                    | b"class"
                    | b"if"
                    | b"elif"
                    | b"else"
                    | b"for"
                    | b"while"
                    | b"return"
                    | b"break"
                    | b"continue"
                    | b"pass"
                    | b"import"
                    | b"from"
                    | b"as"
                    | b"with"
                    | b"try"
                    | b"except"
                    | b"finally"
                    | b"raise"
                    | b"yield"
                    | b"lambda"
                    | b"global"
                    | b"nonlocal"
                    | b"assert"
                    | b"del"
                    | b"in"
                    | b"not"
                    | b"and"
                    | b"or"
                    | b"is"
                    | b"async"
                    | b"await"
            ) {
                TEXT_KEYWORD
            } else if matches!(
                w,
                b"True"
                    | b"False"
                    | b"None"
                    | b"int"
                    | b"float"
                    | b"str"
                    | b"bool"
                    | b"list"
                    | b"dict"
                    | b"tuple"
                    | b"set"
                    | b"type"
                    | b"self"
                    | b"cls"
            ) {
                TEXT_TYPE
            } else {
                text_default
            }
        }
        Lang::Js => {
            if matches!(
                w,
                b"function"
                    | b"var"
                    | b"let"
                    | b"const"
                    | b"if"
                    | b"else"
                    | b"for"
                    | b"while"
                    | b"do"
                    | b"switch"
                    | b"case"
                    | b"break"
                    | b"continue"
                    | b"return"
                    | b"throw"
                    | b"try"
                    | b"catch"
                    | b"finally"
                    | b"new"
                    | b"delete"
                    | b"typeof"
                    | b"instanceof"
                    | b"in"
                    | b"of"
                    | b"class"
                    | b"extends"
                    | b"import"
                    | b"export"
                    | b"default"
                    | b"async"
                    | b"await"
                    | b"yield"
                    | b"from"
            ) {
                TEXT_KEYWORD
            } else if matches!(
                w,
                b"true"
                    | b"false"
                    | b"null"
                    | b"undefined"
                    | b"NaN"
                    | b"this"
                    | b"super"
                    | b"console"
                    | b"window"
                    | b"document"
            ) {
                TEXT_TYPE
            } else {
                text_default
            }
        }
        Lang::Shell => {
            if matches!(
                w,
                b"if"
                    | b"then"
                    | b"else"
                    | b"elif"
                    | b"fi"
                    | b"for"
                    | b"while"
                    | b"do"
                    | b"done"
                    | b"case"
                    | b"esac"
                    | b"in"
                    | b"function"
                    | b"return"
                    | b"exit"
                    | b"export"
                    | b"local"
                    | b"readonly"
                    | b"declare"
                    | b"set"
                    | b"unset"
                    | b"source"
            ) {
                TEXT_KEYWORD
            } else {
                text_default
            }
        }
        Lang::Plain => text_default,
    }
}

unsafe fn highlight_find_matches(
    g: &mut Gfx,
    d: &Doc,
    ls: usize,
    le: usize,
    x0: i32,
    y: i32,
    cw: i32,
) {
    if ST.find_len == 0 {
        return;
    }
    let p = pal();
    let mut i = ls;
    while i + ST.find_len <= le {
        if bytes_eq(&d.text[i..i + ST.find_len], &ST.find_buf[..ST.find_len]) {
            let cx = x0 + (cols(d, ls, i) as i32) * cw;
            let ex = cx + (ST.find_len as i32) * cw;
            fill(g.hdc, g.b, cx, y, ex, y + CHAR_H, p.hover);
            for j in 0..ST.find_len {
                let ch = d.text[i + j];
                if ch >= 0x20 {
                    let buf = [ch];
                    text(g.hdc, mono(), p.accent, cx + (j as i32) * cw, y, &buf);
                }
            }
            i += ST.find_len;
        } else {
            i += 1;
        }
    }
}

fn count_matches(d: &Doc) -> usize {
    unsafe {
        if ST.find_len == 0 {
            return 0;
        }
        let mut count = 0;
        let mut i = 0;
        while i + ST.find_len <= d.len {
            if bytes_eq(&d.text[i..i + ST.find_len], &ST.find_buf[..ST.find_len]) {
                count += 1;
                i += ST.find_len;
            } else {
                i += 1;
            }
        }
        count
    }
}

fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

fn format_usize(v: usize, buf: &mut [u8; 32]) -> usize {
    if v == 0 {
        buf[0] = b'0';
        return 1;
    }
    let mut tmp = [0u8; 12];
    let mut n = 0;
    let mut val = v;
    while val > 0 && n < 12 {
        tmp[n] = b'0' + (val % 10) as u8;
        val /= 10;
        n += 1;
    }
    for i in 0..n {
        buf[i] = tmp[n - 1 - i];
    }
    n
}

fn format_status(buf: &mut [u8; 80], line: usize, col: usize, lang: Lang) -> usize {
    let mut n = 0;
    let prefix = b"Ln ";
    for &b in prefix {
        buf[n] = b;
        n += 1;
    }
    let mut tmp = [0u8; 32];
    let c = format_usize(line, &mut tmp);
    for i in 0..c {
        buf[n] = tmp[i];
        n += 1;
    }
    let sep = b", Col ";
    for &b in sep {
        buf[n] = b;
        n += 1;
    }
    let c = format_usize(col, &mut tmp);
    for i in 0..c {
        buf[n] = tmp[i];
        n += 1;
    }
    let sp = b"   UTF-8   ";
    for &b in sp {
        buf[n] = b;
        n += 1;
    }
    let lang_name: &[u8] = match lang {
        Lang::Plain => tr4(&[
            b"Texte brut",
            b"Plain text",
            b"Texto sin formato",
            b"Nur-Text",
        ]),
        Lang::Rust => b"Rust",
        Lang::C => b"C/C++",
        Lang::Python => b"Python",
        Lang::Js => b"JavaScript",
        Lang::Shell => b"Shell",
    };
    for &b in lang_name.iter() {
        if n < 80 {
            buf[n] = b;
            n += 1;
        }
    }
    n
}

fn ensure_cursor_visible(d: &mut Doc, editor_h: i32) {
    let cl = line_of(d, d.cursor) as i32;
    let cy = cl * CHAR_H;
    if cy < d.scroll_y {
        d.scroll_y = cy;
    }
    let visible = (editor_h / CHAR_H).max(1);
    if cy >= d.scroll_y + (visible - 1) * CHAR_H {
        d.scroll_y = cy - (visible - 2) * CHAR_H;
    }
    if d.scroll_y < 0 {
        d.scroll_y = 0;
    }
}

pub unsafe fn mouse(ev: Mouse, x: i32, y: i32, f: &Frame) -> bool {
    let cw = char_w();
    let r = f.client;
    let tr = f.title;

    // === Tab hover tracking ===
    if ev == Mouse::Move {
        let old = HOVER_TAB;
        HOVER_TAB = -1;
        if y >= tr.top && y < tr.bottom {
            let mut tx = tr.left + 4;
            for i in 0..ST.tab_count {
                let t = &ST.tabs[i];
                let tw = text_width(&t.name[..t.name_len], 11) + 24;
                if x >= tx && x < tx + tw && i != ST.active {
                    HOVER_TAB = i as i32;
                    break;
                }
                tx += tw + 2;
            }
        }
        if HOVER_TAB != old {
            return true;
        }
        // Un simple déplacement du pointeur ne change rien d'autre à l'écran :
        // ne pas repeindre tout le bureau à chaque mouvement de souris.
        return false;
    }

    // === Tab bar clicks ===
    if y >= tr.top && y < tr.bottom {
        match ev {
            Mouse::Down => {
                let mut tx = tr.left + 4;
                for i in 0..ST.tab_count {
                    let t = &ST.tabs[i];
                    let tw = text_width(&t.name[..t.name_len], 11) + 24;
                    if x >= tx && x < tx + tw {
                        // Close button area (last 16px)
                        if x >= tx + tw - 16 {
                            request_close(i);
                            return true;
                        }
                        ST.active = i;
                        return true;
                    }
                    tx += tw + 2;
                }
                // "+" button
                if ST.tab_count < MAX_TABS && x >= tx + 2 && x < tx + 22 {
                    open_new();
                    return true;
                }
                return false; // let wm handle title drag
            }
            _ => return false,
        }
    }

    // === Find bar clicks ===
    let find_bar_bottom = r.top + MENU_H + bar_h();

    if ST.save_open && y >= r.top + MENU_H && y < find_bar_bottom {
        if ev == Mouse::Down && x >= r.right - 24 {
            ST.save_open = false;
        }
        return true;
    }

    if ST.find_open && y >= r.top + MENU_H && y < find_bar_bottom {
        match ev {
            Mouse::Down => {
                let my = r.top + MENU_H;
                // Close button
                if x >= r.right - 24 && y < my + FIND_H {
                    ST.find_open = false;
                    ST.replace_open = false;
                    return true;
                }
                if ST.replace_open {
                    // Replace buttons
                    let field_x = r.left + 80;
                    let field_w = (r.right - r.left - 160).min(400).max(120);
                    let ry = my + FIND_H;
                    let bx = field_x + field_w + 8;
                    if y >= ry && y < ry + FIND_H {
                        if x >= bx && x < bx + 72 {
                            replace_next();
                            return true;
                        }
                        if x >= bx + 78 && x < bx + 150 {
                            replace_all();
                            return true;
                        }
                        ST.find_focused = false;
                        return true;
                    }
                }
                ST.find_focused = y < r.top + MENU_H + FIND_H;
                return true;
            }
            _ => return true,
        }
    }

    // === Editor area clicks ===
    let ey = find_bar_bottom;
    let editor_x = r.left + GUTTER_W + 4;

    match ev {
        Mouse::Down => {
            if y >= ey && y < r.bottom - STATUS_H && x >= editor_x {
                let d = doc();
                let shift = (crate::gfx::key_state(0x10) as u16 & 0x8000) != 0;
                let line_idx = ((y - ey + d.scroll_y) / CHAR_H).max(0) as usize;
                let col_idx = ((x - editor_x + d.scroll_x + cw / 2) / cw).max(0) as usize;
                let li = line_idx.min(d.line_count.saturating_sub(1));
                let pos = pos_at_col(d, li, col_idx);
                d.cursor = pos;
                if !shift {
                    d.anchor = pos;
                }
                ST.blink_on = true;
                return true;
            }
        }
        Mouse::Wheel(delta) => {
            let d = doc();
            d.scroll_y -= delta * CHAR_H * 3;
            let max_scroll = ((d.line_count as i32) * CHAR_H).saturating_sub(CHAR_H);
            if d.scroll_y > max_scroll {
                d.scroll_y = max_scroll;
            }
            if d.scroll_y < 0 {
                d.scroll_y = 0;
            }
            return true;
        }
        _ => {}
    }
    true
}

unsafe fn close_tab(idx: usize) {
    if ST.tab_count <= 1 {
        // Don't close last tab, just clear it
        ST.tabs[0].reset();
        let name = tr4(&[
            b"Sans titre 1",
            b"Untitled 1",
            b"Sin t\xEDtulo 1",
            b"Unbenannt 1",
        ]);
        for i in 0..name.len() {
            ST.tabs[0].name[i] = name[i];
        }
        ST.tabs[0].name_len = name.len();
        ST.active = 0;
        return;
    }
    // Décaler les onglets : les tampons changent de main (aucune copie de
    // plusieurs Mo), celui de l'onglet fermé passe en dernière position.
    let freed = (ST.tabs[idx].text, ST.tabs[idx].lines);
    let mut i = idx;
    while i + 1 < ST.tab_count {
        // Can't move Doc (no Copy), so copy field by field
        let src = i + 1;
        ST.tabs[i].text = ST.tabs[src].text;
        ST.tabs[i].len = ST.tabs[src].len;
        ST.tabs[i].lines = ST.tabs[src].lines;
        ST.tabs[i].line_count = ST.tabs[src].line_count;
        ST.tabs[i].cursor = ST.tabs[src].cursor;
        ST.tabs[i].anchor = ST.tabs[src].anchor;
        ST.tabs[i].scroll_y = ST.tabs[src].scroll_y;
        ST.tabs[i].scroll_x = ST.tabs[src].scroll_x;
        ST.tabs[i].modified = ST.tabs[src].modified;
        ST.tabs[i].name = ST.tabs[src].name;
        ST.tabs[i].name_len = ST.tabs[src].name_len;
        ST.tabs[i].path = ST.tabs[src].path;
        ST.tabs[i].path_len = ST.tabs[src].path_len;
        ST.tabs[i].lang = ST.tabs[src].lang;
        ST.tabs[i].crlf = ST.tabs[src].crlf;
        ST.tabs[i].truncated = ST.tabs[src].truncated;
        i += 1;
    }
    ST.tabs[i].text = freed.0;
    ST.tabs[i].lines = freed.1;
    ST.tab_count -= 1;
    if ST.active >= ST.tab_count {
        ST.active = ST.tab_count - 1;
    }
}

unsafe fn find_next() {
    if ST.find_len == 0 {
        return;
    }
    let d = doc();
    if d.len < ST.find_len {
        return;
    }
    // Positions de départ possibles : 0..=last. On repart du curseur et on
    // fait au plus un tour complet (le curseur peut être en fin de document,
    // au-delà de la dernière position valide : une boucle « jusqu'au retour
    // au point de départ » ne se terminait alors jamais).
    let last = d.len - ST.find_len;
    let mut i = d.cursor.min(last);
    for _ in 0..=last {
        i = if i >= last { 0 } else { i + 1 };
        if bytes_eq(&d.text[i..i + ST.find_len], &ST.find_buf[..ST.find_len]) {
            d.cursor = i;
            d.anchor = i + ST.find_len;
            ensure_cursor_visible(d, 400);
            return;
        }
    }
}

unsafe fn find_prev() {
    if ST.find_len == 0 {
        return;
    }
    let d = doc();
    if d.len < ST.find_len {
        return;
    }
    let last = d.len - ST.find_len;
    let mut i = d.cursor.min(last + 1);
    for _ in 0..=last {
        i = if i == 0 { last } else { i - 1 };
        if bytes_eq(&d.text[i..i + ST.find_len], &ST.find_buf[..ST.find_len]) {
            d.cursor = i;
            d.anchor = i + ST.find_len;
            ensure_cursor_visible(d, 400);
            return;
        }
    }
}

unsafe fn replace_next() {
    if ST.find_len == 0 {
        return;
    }
    let d = doc();
    // If current selection matches find text, replace it
    let (a, b) = sel_range(d);
    if b - a == ST.find_len && bytes_eq(&d.text[a..b], &ST.find_buf[..ST.find_len]) {
        // Delete selection
        d.cursor = a;
        d.anchor = b;
        delete_sel(d);
        // Insert replacement
        for j in 0..ST.replace_len {
            if d.len >= MAX_TEXT - 1 {
                break;
            }
            let mut k = d.len;
            while k > d.cursor {
                d.text[k] = d.text[k - 1];
                k -= 1;
            }
            d.text[d.cursor] = ST.replace_buf[j];
            d.len += 1;
            d.cursor += 1;
        }
        d.anchor = d.cursor;
        d.modified = true;
        rebuild_lines(d);
    }
    find_next();
}

unsafe fn replace_all() {
    if ST.find_len == 0 {
        return;
    }
    let d = doc();
    let mut i = 0;
    let mut changed = false;
    while i + ST.find_len <= d.len {
        if bytes_eq(&d.text[i..i + ST.find_len], &ST.find_buf[..ST.find_len]) {
            // Delete match
            let gap = ST.find_len;
            let mut k = i;
            while k + gap < d.len {
                d.text[k] = d.text[k + gap];
                k += 1;
            }
            d.len -= gap;
            // Insert replacement
            for j in 0..ST.replace_len {
                if d.len >= MAX_TEXT - 1 {
                    break;
                }
                let mut k = d.len;
                while k > i + j {
                    d.text[k] = d.text[k - 1];
                    k -= 1;
                }
                d.text[i + j] = ST.replace_buf[j];
                d.len += 1;
            }
            i += ST.replace_len;
            changed = true;
        } else {
            i += 1;
        }
    }
    if changed {
        d.modified = true;
        rebuild_lines(d);
    }
}

pub unsafe fn key(vk: u32, ch: u16) -> bool {
    let ctrl = (crate::gfx::key_state(0x11) as u16 & 0x8000) != 0;
    let shift = (crate::gfx::key_state(0x10) as u16 & 0x8000) != 0;

    // Save-as bar: it owns the keyboard while open.
    if ST.save_open {
        if vk == 0x1B {
            ST.save_open = false;
            return true;
        }
        // Entrée arrive deux fois : WM_KEYDOWN (VK_RETURN) puis le WM_CHAR 13
        // de TranslateMessage. On n'agit que sur la touche.
        if ch == 13 && vk != 0x0D {
            return true;
        }
        if vk == 0x0D {
            save_as_confirm();
            return true;
        }
        if ch == 8 {
            ST.save_len = ST.save_len.saturating_sub(1);
            return true;
        }
        if ch >= 0x20 && ch < 0x100 && ch != 0x7F && ST.save_len < MAX_PATH - 1 {
            ST.save_buf[ST.save_len] = ch as u8;
            ST.save_len += 1;
        }
        return true;
    }

    // Find bar keyboard handling
    if ST.find_open {
        // Escape closes find bar
        if vk == 0x1B {
            ST.find_open = false;
            ST.replace_open = false;
            return true;
        }
        // Tab switches focus between find and replace fields
        if vk == 0x09 && ST.replace_open {
            ST.find_focused = !ST.find_focused;
            return true;
        }
        // Enter in find field = find next
        // Entrée arrive deux fois : WM_KEYDOWN (VK_RETURN) puis le WM_CHAR 13
        // de TranslateMessage. On n'agit que sur la touche.
        if ch == 13 && vk != 0x0D && ST.find_focused {
            return true;
        }
        if vk == 0x0D && ST.find_focused {
            if shift {
                find_prev();
            } else {
                find_next();
            }
            return true;
        }
        // Enter in replace field = replace next
        // Entrée arrive deux fois : WM_KEYDOWN (VK_RETURN) puis le WM_CHAR 13
        // de TranslateMessage. On n'agit que sur la touche.
        if ch == 13 && vk != 0x0D && !ST.find_focused {
            return true;
        }
        if vk == 0x0D && !ST.find_focused {
            replace_next();
            return true;
        }
        // Typing into find/replace fields
        let (buf, len) = if ST.find_focused {
            (&mut ST.find_buf as &mut [u8], &mut ST.find_len)
        } else {
            (&mut ST.replace_buf as &mut [u8], &mut ST.replace_len)
        };
        if ch >= 0x20 && ch < 0x7F && *len < 127 {
            buf[*len] = ch as u8;
            *len += 1;
            return true;
        }
        if ch == 8 && *len > 0 {
            *len -= 1;
            return true;
        }
        // Let other keys fall through to editor
    }

    // Ctrl shortcuts
    if ctrl {
        match vk {
            0x46 => {
                // Ctrl+F
                ST.find_open = true;
                ST.replace_open = false;
                ST.find_focused = true;
                return true;
            }
            0x48 => {
                // Ctrl+H
                ST.find_open = true;
                ST.replace_open = true;
                ST.find_focused = true;
                return true;
            }
            0x4E => {
                // Ctrl+N
                open_new();
                wm::open(wm::APP_NOTEPAD);
                return true;
            }
            0x57 => {
                // Ctrl+W
                request_close(ST.active);
                return true;
            }
            0x53 => {
                // Ctrl+S / Ctrl+Maj+S
                save_active(shift);
                return true;
            }
            0x41 => {
                // Ctrl+A
                let d = doc();
                d.anchor = 0;
                d.cursor = d.len;
                return true;
            }
            0x43 | 0x58 => {
                // Ctrl+C / Ctrl+X : presse-papiers système (et historique Win+V)
                copy_selection(vk == 0x58);
                return true;
            }
            0x56 => {
                // Ctrl+V
                paste_from_clipboard();
                return true;
            }
            0x47 => {
                // Ctrl+G - go to line (toggle)
                // Find next match (F3-like)
                find_next();
                return true;
            }
            _ => {}
        }
    }

    // F3 = find next, Shift+F3 = find prev
    if vk == 0x72 {
        if shift {
            find_prev();
        } else {
            find_next();
        }
        return true;
    }

    let d = doc();
    ST.blink_on = true;

    // Caractères imprimables : la fenêtre est ANSI, WM_CHAR donne du
    // Windows-1252 (é, €, ’…), écrit en UTF-8 dans le document (#837).
    // Une valeur au-delà de 0xFF est déjà un caractère Unicode (€ en U+20AC).
    if ch >= 0x20 && ch != 0x7F && !(0xD800..0xE000).contains(&ch) {
        if ch < 0x7F {
            insert_char(d, ch as u8);
        } else {
            let cp = if ch < 0x100 {
                cp1252_char(ch as u8)
            } else {
                ch as u32
            };
            let mut b = [0u8; 4];
            let n = encode_utf8(cp, &mut b);
            insert_bytes(d, &b[..n]);
        }
        ensure_cursor_visible(d, 400);
        return true;
    }

    // Backspace
    if ch == 8 {
        if has_sel(d) {
            delete_sel(d);
        } else if d.cursor > 0 {
            let start = char_before(&d.text, d.cursor);
            let gap = d.cursor - start;
            d.text.copy_within(d.cursor..d.len, start);
            d.len -= gap;
            d.cursor = start;
            d.anchor = d.cursor;
            d.modified = true;
            rebuild_lines(d);
        }
        ensure_cursor_visible(d, 400);
        return true;
    }

    // Delete
    if vk == 0x2E {
        if has_sel(d) {
            delete_sel(d);
        } else if d.cursor < d.len {
            let gap = char_at(&d.text, d.cursor, d.len).1;
            d.text.copy_within(d.cursor + gap..d.len, d.cursor);
            d.len -= gap;
            d.modified = true;
            rebuild_lines(d);
        }
        return true;
    }

    // Enter
    // Entrée arrive deux fois : WM_KEYDOWN (VK_RETURN) puis le WM_CHAR 13
    // de TranslateMessage. On n'agit que sur la touche.
    if ch == 13 && vk != 0x0D {
        return true;
    }
    if vk == 0x0D {
        insert_char(d, b'\n');
        ensure_cursor_visible(d, 400);
        return true;
    }

    // Tab
    if vk == 0x09 {
        for _ in 0..4 {
            insert_char(d, b' ');
        }
        ensure_cursor_visible(d, 400);
        return true;
    }

    // Arrow keys with shift for selection
    if vk == 0x25 {
        // Left
        if d.cursor > 0 {
            d.cursor = char_before(&d.text, d.cursor);
        }
        if !shift {
            d.anchor = d.cursor;
        }
        ensure_cursor_visible(d, 400);
        return true;
    }
    if vk == 0x27 {
        // Right
        if d.cursor < d.len {
            d.cursor += char_at(&d.text, d.cursor, d.len).1;
        }
        if !shift {
            d.anchor = d.cursor;
        }
        ensure_cursor_visible(d, 400);
        return true;
    }
    if vk == 0x26 {
        // Up
        let l = line_of(d, d.cursor);
        if l > 0 {
            let c = col_of(d, d.cursor);
            d.cursor = pos_at_col(d, l - 1, c);
        }
        if !shift {
            d.anchor = d.cursor;
        }
        ensure_cursor_visible(d, 400);
        return true;
    }
    if vk == 0x28 {
        // Down
        let l = line_of(d, d.cursor);
        if l + 1 < d.line_count {
            let c = col_of(d, d.cursor);
            d.cursor = pos_at_col(d, l + 1, c);
        }
        if !shift {
            d.anchor = d.cursor;
        }
        ensure_cursor_visible(d, 400);
        return true;
    }

    // Home
    if vk == 0x24 {
        let l = line_of(d, d.cursor);
        d.cursor = d.lines[l];
        if !shift {
            d.anchor = d.cursor;
        }
        ensure_cursor_visible(d, 400);
        return true;
    }
    // End
    if vk == 0x23 {
        let l = line_of(d, d.cursor);
        d.cursor = line_end(d, l);
        if !shift {
            d.anchor = d.cursor;
        }
        ensure_cursor_visible(d, 400);
        return true;
    }

    // Page Up / Page Down
    if vk == 0x21 {
        // Page Up
        let lines = 20;
        let l = line_of(d, d.cursor);
        let c = col_of(d, d.cursor);
        let new_l = if l >= lines { l - lines } else { 0 };
        d.cursor = pos_at_col(d, new_l, c);
        if !shift {
            d.anchor = d.cursor;
        }
        d.scroll_y = (d.scroll_y - lines as i32 * CHAR_H).max(0);
        return true;
    }
    if vk == 0x22 {
        // Page Down
        let lines = 20;
        let l = line_of(d, d.cursor);
        let c = col_of(d, d.cursor);
        let new_l = (l + lines).min(d.line_count.saturating_sub(1));
        d.cursor = pos_at_col(d, new_l, c);
        if !shift {
            d.anchor = d.cursor;
        }
        d.scroll_y += lines as i32 * CHAR_H;
        let max_scroll = ((d.line_count as i32) * CHAR_H).saturating_sub(CHAR_H);
        if d.scroll_y > max_scroll {
            d.scroll_y = max_scroll;
        }
        return true;
    }

    // Escape
    if vk == 0x1B {
        if has_sel(d) {
            d.anchor = d.cursor;
            return true;
        }
    }

    false
}

pub unsafe fn tick(_f: &Frame) -> bool {
    ST.blink_tick += 1;
    if ST.blink_tick >= 2 {
        ST.blink_tick = 0;
        ST.blink_on = !ST.blink_on;
        return true;
    }
    false
}

/// Régressions : ouvrir un fichier garde son chemin, Ctrl+S l'écrit réellement,
/// « Enregistrer sous » range un simple nom dans C:\Documents, et un onglet
/// modifié n'est pas fermé à la première demande.
pub unsafe fn regression_checks() {
    // Entrée : WM_KEYDOWN VK_RETURN puis WM_CHAR 13 ne font qu'un saut de ligne.
    ST.tab_count = 0;
    open_new();
    key(0, b'a' as u16);
    key(0x0D, 0);
    key(0, 13);
    key(0, b'b' as u16);
    let d = doc();
    check!(
        &d.text[..d.len] == b"a\nb",
        "Bloc-notes : Entree n'insere qu'un seul saut de ligne"
    );
    let mut raw = [0i8; MAX_PATH];
    sprintf(
        raw.as_mut_ptr(),
        c"Z:\\tmp\\wlnotepad-%u.txt".as_ptr(),
        GetCurrentProcessId(),
    );
    let rn = strlen(raw.as_ptr());
    let path = core::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), rn);

    ST.tab_count = 0;
    open_new();
    load_into_active(b"bonjour\r\nmonde\r\n", path);
    let d = doc();
    check!(
        d.path_len == rn && &d.path[..rn] == path && &d.name[..d.name_len] == basename(path),
        "Bloc-notes : le fichier ouvert garde son chemin et son nom"
    );
    insert_bytes(d, b"!");
    check!(
        d.modified && d.len == 15,
        "Bloc-notes : la saisie apres ouverture ajoute au texte sans le remplacer"
    );
    save_active(false);
    check!(
        !ST.save_open && !doc().modified,
        "Bloc-notes : Ctrl+S ecrit le fichier a son chemin"
    );
    let mut w = [0u16; MAX_PATH + 1];
    let h = CreateFileW(
        wpath(&mut w, path),
        0x8000_0000,
        1,
        core::ptr::null_mut(),
        3,
        0,
        core::ptr::null_mut(),
    );
    let mut back = [0u8; 64];
    let mut got = 0u32;
    if !h.is_null() && h as isize != -1 {
        ReadFile(h, back.as_mut_ptr(), 64, &mut got, core::ptr::null_mut());
        CloseHandle(h);
    }
    check!(
        &back[..got as usize] == b"bonjour\r\nmonde\r\n!",
        "Bloc-notes : le fichier relu contient le texte enregistre (fins de ligne Windows gardees)"
    );
    DeleteFileW(wpath(&mut w, path));

    // Document sans chemin : Ctrl+S ouvre la barre, Entrée enregistre au
    // chemin saisi (absolu ici, pour ne pas toucher au vrai dossier Documents).
    open_new();
    insert_bytes(doc(), b"x");
    save_active(false);
    check!(
        ST.save_open,
        "Bloc-notes : Ctrl+S sans chemin ouvre Enregistrer sous"
    );
    ST.save_len = 0;
    for &c in path {
        key(0, c as u16);
    }
    key(0x0D, 13);
    let d = doc();
    check!(
        !ST.save_open && !d.modified && d.path_len == rn && &d.path[..rn] == path,
        "Bloc-notes : Enregistrer sous ecrit au chemin saisi"
    );
    check!(
        GetFileAttributesW(wpath(&mut w, path)) != u32::MAX,
        "Bloc-notes : le fichier Enregistrer sous existe"
    );
    DeleteFileW(wpath(&mut w, path));

    // Un simple nom va dans C:\Documents.
    ST.save_open = true;
    ST.save_len = 0;
    for &c in b"note.txt" {
        key(0, c as u16);
    }
    let d = doc();
    d.modified = true;
    let before = d.path_len;
    save_as_confirm();
    let d = doc();
    check!(
        d.path_len != before
            && d.path[..d.path_len].starts_with(b"C:\\Documents\\")
            && &d.name[..d.name_len] == b"note.txt",
        "Bloc-notes : un simple nom est range dans C:\\Documents"
    );
    DeleteFileW(wpath(&mut w, &d.path[..d.path_len]));

    // Fermeture d'un onglet modifié : refusée la première fois.
    let tabs = ST.tab_count;
    doc().modified = true;
    request_close(ST.active);
    check!(
        ST.tab_count == tabs,
        "Bloc-notes : un onglet modifie n'est pas ferme d'emblee"
    );
    request_close(ST.active);
    check!(
        ST.tab_count == tabs - 1,
        "Bloc-notes : la seconde fermeture abandonne le texte"
    );
    utf8_checks(path);
    big_file_checks(path);
}

/// Texte UTF-8 et noms accentués (#837, #838).
unsafe fn utf8_checks(path: &[u8]) {
    let mut w = [0u16; MAX_PATH + 1];
    check!(
        char_at("é".as_bytes(), 0, 2) == (0xE9, 2)
            && char_at(b"\xE9", 0, 1) == (0xE9, 1)
            && char_at(b"\x92", 0, 1) == (0x2019, 1)
            && char_at("日".as_bytes(), 0, 3) == (0x65E5, 3)
            && char_at("✓".as_bytes(), 0, 2).1 == 1,
        "Bloc-notes : caracteres UTF-8 lus, octet isole lu en Windows-1252"
    );
    let n = to_utf16("é’".as_bytes(), &mut w[..MAX_PATH]);
    let mut back = [0u8; 8];
    check!(
        n == 2
            && w[0] == 0xE9
            && w[1] == 0x2019
            && from_utf16(&w[..n], &mut back) == 5
            && &back[..5] == "é’".as_bytes(),
        "Bloc-notes : UTF-8 <-> UTF-16 sans perte"
    );

    open_new();
    load_into_active("Été à Noël\r\n日本\r\n".as_bytes(), path);
    let d = doc();
    d.cursor = line_end(d, 0);
    d.anchor = d.cursor;
    check!(
        col_of(d, d.cursor) == 10,
        "Bloc-notes : la colonne compte les caracteres, pas les octets"
    );
    key(0x26, 0); // Haut : rien. Bas : même colonne ou fin de ligne.
    key(0x28, 0);
    let d = doc();
    check!(
        d.cursor == line_end(d, 1) && col_of(d, d.cursor) == 2,
        "Bloc-notes : fleche bas sur une ligne apres caracteres multioctets"
    );
    d.cursor = d.lines[1] + 3;
    d.anchor = d.cursor;
    key(0x25, 0); // Gauche : un caractère entier (3 octets).
    let d = doc();
    check!(
        d.cursor == d.lines[1],
        "Bloc-notes : fleche gauche saute un caractere entier"
    );
    d.cursor = d.lines[1] + 6;
    d.anchor = d.cursor;
    key(0x08, 8);
    let d = doc();
    check!(
        &d.text[d.lines[1]..d.len] == "日\n".as_bytes(),
        "Bloc-notes : Retour arriere efface un caractere entier"
    );
    d.cursor = d.len;
    d.anchor = d.cursor;
    key(0, 0xE9); // « é » tapé (WM_CHAR d'une fenêtre ANSI)
    key(0, 0x80); // « € » en Windows-1252
    key(0, 0x20AC); // « € » en Unicode
    key(0, 0x08);
    key(0, 0x2019); // « ’ »
    key(0, 0x08);
    let d = doc();
    check!(
        d.text[..d.len].ends_with("é€".as_bytes()),
        "Bloc-notes : un caractere tape est ecrit en UTF-8"
    );
    save_active(false);
    let mut raw = [0u8; 64];
    let mut got = 0u32;
    let h = CreateFileW(
        wpath(&mut w, path),
        0x8000_0000,
        1,
        core::ptr::null_mut(),
        3,
        0,
        core::ptr::null_mut(),
    );
    if !h.is_null() && h as isize != -1 {
        ReadFile(h, raw.as_mut_ptr(), 64, &mut got, core::ptr::null_mut());
        CloseHandle(h);
    }
    check!(
        &raw[..got as usize] == "Été à Noël\r\n日\r\né€".as_bytes(),
        "Bloc-notes : le fichier enregistre reste en UTF-8"
    );
    DeleteFileW(wpath(&mut w, path));

    // Nom accentué : enregistré puis rouvert sous ce nom (#838).
    let mut named = [0u8; MAX_PATH];
    let base = path.len() - 4; // sans « .txt »
    named[..base].copy_from_slice(&path[..base]);
    let suffix = "-réunion d’équipe.txt".as_bytes();
    named[base..base + suffix.len()].copy_from_slice(suffix);
    let named = &named[..base + suffix.len()];
    let d = doc();
    set_path(d, named);
    save_active(false);
    open_new();
    let opened = load_file_into_active(named);
    let d = doc();
    check!(
        opened
            && d.text[..d.len].ends_with("é€".as_bytes())
            && d.name[..d.name_len].ends_with(b"-r\xE9union d'\xE9quipe.txt"),
        "Bloc-notes : un fichier au nom accentue s'enregistre et se rouvre"
    );
    DeleteFileW(wpath(&mut w, named));
}

/// Taille de fichier (0 si absent).
#[doc(hidden)]
unsafe fn file_size(path: &[u8]) -> u64 {
    let mut w = [0u16; MAX_PATH + 1];
    let mut data: Win32FindDataW = core::mem::zeroed();
    let h = FindFirstFileW(wpath(&mut w, path), &mut data);
    if h as isize == -1 {
        return 0;
    }
    FindClose(h);
    (data.size_high as u64) << 32 | data.size_low as u64
}

/// Écrit `lines` lignes « ligne NNNNN » terminées par CRLF ; renvoie la taille.
#[doc(hidden)]
unsafe fn write_lines(path: &[u8], lines: usize) -> u64 {
    let mut w = [0u16; MAX_PATH + 1];
    let h = CreateFileW(wpath(&mut w, path), 0x4000_0000, 0, core::ptr::null_mut(), 2, 0x80, core::ptr::null_mut());
    if h.is_null() || h as isize == -1 {
        return 0;
    }
    let mut total = 0u64;
    let mut buf = [0u8; 65536];
    let mut n = 0;
    for i in 0..lines {
        let mut line = *b"ligne 00000000\r\n";
        let mut v = i;
        for k in (6..14).rev() {
            line[k] = b'0' + (v % 10) as u8;
            v /= 10;
        }
        if n + line.len() > buf.len() {
            let mut wr = 0u32;
            WriteFile(h, buf.as_ptr(), n as u32, &mut wr, core::ptr::null_mut());
            total += wr as u64;
            n = 0;
        }
        buf[n..n + line.len()].copy_from_slice(&line);
        n += line.len();
    }
    let mut wr = 0u32;
    WriteFile(h, buf.as_ptr(), n as u32, &mut wr, core::ptr::null_mut());
    total += wr as u64;
    CloseHandle(h);
    total
}

/// #209 : un fichier de plus de 32 Ko s'ouvre en entier et se réenregistre
/// sans rien perdre ; au-delà de 8 Mo, Ctrl+S refuse d'écraser l'original.
#[doc(hidden)]
unsafe fn big_file_checks(path: &[u8]) {
    let size = write_lines(path, 20000);
    ST.tab_count = 0;
    open_new();
    let opened = load_file_into_active(path);
    let d = doc();
    check!(
        opened && size == 320000 && d.len == 300000 && d.crlf && !d.truncated && d.line_count == 20001,
        "Bloc-notes : un fichier de 312 Ko s'ouvre en entier (plus de troncature a 32 Ko)"
    );
    check!(
        &d.text[d.lines[19999]..line_end(d, 19999)] == b"ligne 00019999" && line_of(d, d.len - 3) == 19999,
        "Bloc-notes : la derniere ligne est la et le curseur s'y place"
    );
    d.cursor = d.len;
    d.anchor = d.len;
    insert_bytes(d, b"fin");
    save_active(false);
    check!(
        file_size(path) == 320003 && !doc().modified,
        "Bloc-notes : Ctrl+S reecrit le gros fichier en entier"
    );
    // Au-delà de la limite (8 Mo en vrai, abaissée ici pour rester rapide).
    let size = file_size(path);
    LOAD_LIMIT = 100_000;
    open_new();
    load_file_into_active(path);
    LOAD_LIMIT = MAX_TEXT - 1;
    let d = doc();
    check!(d.truncated && d.len == 100_000, "Bloc-notes : au-dela de 8 Mo le debut est charge et signale");
    d.modified = true;
    save_active(false);
    check!(
        file_size(path) == size && doc().modified,
        "Bloc-notes : Ctrl+S n'ecrase pas un fichier charge en partie"
    );
    let mut w = [0u16; MAX_PATH + 1];
    DeleteFileW(wpath(&mut w, path));
}
