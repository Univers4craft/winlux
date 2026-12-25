//! Lecture maison des contours TrueType (`glyf`), pour DirectWrite.
//!
//! Tables lues : `head`, `hhea`, `maxp`, `hmtx`, `cmap` (formats 4 et 12),
//! `loca`, `glyf` (glyphes simples et composites), `OS/2` et `post`. Les
//! collections `.ttc` sont acceptées. Les polices à contours CFF (`.otf`
//! PostScript, table `CFF `) sont lues par `sfnt_cff` (#491).
//!
//! Les coordonnées rendues sont en unités de police, axe y vers le haut.

#[path = "sfnt_cff.rs"]
mod cff;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub type Pt = (f32, f32);

/// Reçoit un contour de glyphe.
pub trait OutlineSink {
    fn move_to(&mut self, p: Pt);
    fn line_to(&mut self, p: Pt);
    fn quad_to(&mut self, c: Pt, p: Pt);
    fn close(&mut self);
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub units_per_em: u16,
    /// Hauteur au-dessus de la ligne de base (positive).
    pub ascent: u16,
    /// Profondeur sous la ligne de base (positive).
    pub descent: u16,
    pub line_gap: i16,
    pub cap_height: u16,
    pub x_height: u16,
    pub underline_position: i16,
    pub underline_thickness: u16,
    pub strikeout_position: i16,
    pub strikeout_thickness: u16,
}

pub struct Font {
    data: Vec<u8>,
    /// Début de la face dans le fichier (collection .ttc).
    base: usize,
    glyf: (usize, usize),
    loca: usize,
    /// Contours CFF, à la place de `glyf`/`loca`.
    cff: Option<cff::Cff>,
    long_loca: bool,
    hmtx: usize,
    n_hmetrics: u16,
    num_glyphs: u16,
    cmap: Option<(usize, u16)>,
    symbol: bool,
    pub metrics: Metrics,
    /// Table inverse glyphe → caractère, construite au premier besoin.
    reverse: OnceLock<std::collections::HashMap<u16, u32>>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Table `tag` de la face commençant à `base` : (début, longueur).
fn table(b: &[u8], base: usize, tag: &[u8; 4]) -> Option<(usize, usize)> {
    let n = u16_at(b, base + 4)? as usize;
    for i in 0..n {
        let rec = base + 12 + i * 16;
        if b.get(rec..rec + 4)? == tag {
            let off = u32_at(b, rec + 8)? as usize;
            let len = u32_at(b, rec + 12)? as usize;
            if off.checked_add(len)? <= b.len() {
                return Some((off, len));
            }
            return None;
        }
    }
    None
}

impl Font {
    /// Lit la face `index` (0 hors collection). `None` pour un fichier
    /// illisible.
    pub fn parse(data: Vec<u8>, index: u32) -> Option<Font> {
        let base = if data.get(0..4)? == b"ttcf" {
            let n = u32_at(&data, 8)?;
            if index >= n {
                return None;
            }
            u32_at(&data, 12 + index as usize * 4)? as usize
        } else {
            0
        };
        let t = |tag: &[u8; 4]| table(&data, base, tag);
        let (head, _) = t(b"head")?;
        let (hhea, _) = t(b"hhea")?;
        let (maxp, _) = t(b"maxp")?;
        let (hmtx, _) = t(b"hmtx")?;
        let (loca, glyf, cff) = match (t(b"loca"), t(b"glyf")) {
            (Some((loca, _)), Some(glyf)) => (loca, glyf, None),
            _ => {
                let (at, _) = t(b"CFF ")?;
                (0, (0, 0), Some(cff::Cff::parse(&data, at)?))
            }
        };
        let units_per_em = u16_at(&data, head + 18)?.max(16);
        let long_loca = i16_at(&data, head + 50)? != 0;
        let mut num_glyphs = u16_at(&data, maxp + 4)?;
        if let Some(c) = &cff {
            num_glyphs = num_glyphs.min(c.glyph_count().min(0xFFFF) as u16);
        }
        let n_hmetrics = u16_at(&data, hhea + 34)?.clamp(1, num_glyphs.max(1));
        let (mut ascent, mut descent) = (
            i16_at(&data, hhea + 4)?.max(0) as u16,
            i16_at(&data, hhea + 6)?.unsigned_abs(),
        );
        let line_gap = i16_at(&data, hhea + 8)?;
        let mut m = Metrics {
            units_per_em,
            line_gap,
            // En u32 : `units_per_em * 7` déborde u16 dès 9363 unités.
            cap_height: (u32::from(units_per_em) * 7 / 10) as u16,
            x_height: units_per_em / 2,
            underline_position: -(units_per_em as i16 / 10),
            underline_thickness: units_per_em / 20,
            strikeout_position: units_per_em as i16 / 4,
            strikeout_thickness: units_per_em / 20,
            ..Metrics::default()
        };
        if let Some((os2, len)) = t(b"OS/2") {
            if len >= 78 {
                ascent = u16_at(&data, os2 + 74)?;
                descent = u16_at(&data, os2 + 76)?;
            }
            if len >= 30 {
                m.strikeout_thickness = i16_at(&data, os2 + 26)?.max(1) as u16;
                m.strikeout_position = i16_at(&data, os2 + 28)?;
            }
            if len >= 90 && u16_at(&data, os2)? >= 2 {
                let xh = i16_at(&data, os2 + 86)?;
                let ch = i16_at(&data, os2 + 88)?;
                if xh > 0 {
                    m.x_height = xh as u16;
                }
                if ch > 0 {
                    m.cap_height = ch as u16;
                }
            }
        }
        if let Some((post, len)) = t(b"post") {
            if len >= 12 {
                m.underline_position = i16_at(&data, post + 8)?;
                m.underline_thickness = i16_at(&data, post + 10)?.max(1) as u16;
            }
        }
        m.ascent = ascent;
        m.descent = descent;
        let (cmap, symbol) = match t(b"cmap") {
            Some((c, _)) => pick_cmap(&data, c),
            None => (None, false),
        };
        Some(Font {
            data,
            base,
            glyf,
            loca,
            cff,
            long_loca,
            hmtx,
            n_hmetrics,
            num_glyphs,
            cmap,
            symbol,
            metrics: m,
            reverse: OnceLock::new(),
        })
    }

    /// Octets bruts de la table OpenType `tag` de cette face.
    pub fn raw_table(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        let (off, len) = table(&self.data, self.base, tag)?;
        self.data.get(off..off + len)
    }

    /// Vrai pour une face à contours CFF (table `CFF `).
    pub fn is_cff(&self) -> bool {
        self.cff.is_some()
    }

    pub fn glyph_count(&self) -> u16 {
        self.num_glyphs
    }

    /// Indice du glyphe du caractère `ch` (0 = glyphe manquant).
    pub fn glyph_index(&self, ch: u32) -> u16 {
        let g = self.lookup(ch);
        if g == 0 && self.symbol && ch < 0x100 {
            return self.lookup(ch | 0xF000);
        }
        g
    }

    /// Caractère dessiné par le glyphe `gid` (le plus petit point de code
    /// du plan multilingue de base qui y mène), pour ExtTextOut avec
    /// ETO_GLYPH_INDEX.
    pub fn char_of_glyph(&self, gid: u16) -> Option<u32> {
        let map = self.reverse.get_or_init(|| {
            let mut m = std::collections::HashMap::new();
            for ch in (0x20u32..0xD800).chain(0xE000..0x1_0000) {
                let g = self.glyph_index(ch);
                if g != 0 {
                    m.entry(g).or_insert(ch);
                }
            }
            m
        });
        map.get(&gid).copied()
    }

    fn lookup(&self, ch: u32) -> u16 {
        let Some((at, format)) = self.cmap else {
            return 0;
        };
        let b = &self.data;
        let r = match format {
            4 => cmap4(b, at, ch),
            12 => cmap12(b, at, ch),
            _ => None,
        };
        r.filter(|&g| g < self.num_glyphs).unwrap_or(0)
    }

    /// Avance horizontale en unités de police.
    pub fn advance(&self, gid: u16) -> u16 {
        let i = gid.min(self.n_hmetrics - 1) as usize;
        u16_at(&self.data, self.hmtx + i * 4).unwrap_or(0)
    }

    /// Approche gauche en unités de police.
    pub fn left_bearing(&self, gid: u16) -> i16 {
        let n = self.n_hmetrics as usize;
        let g = gid as usize;
        let at = if g < n {
            self.hmtx + g * 4 + 2
        } else {
            self.hmtx + n * 4 + (g - n) * 2
        };
        i16_at(&self.data, at).unwrap_or(0)
    }

    fn glyph_range(&self, gid: u16) -> Option<(usize, usize)> {
        if gid >= self.num_glyphs {
            return None;
        }
        let g = gid as usize;
        let (a, b) = if self.long_loca {
            (
                u32_at(&self.data, self.loca + g * 4)? as usize,
                u32_at(&self.data, self.loca + g * 4 + 4)? as usize,
            )
        } else {
            (
                u16_at(&self.data, self.loca + g * 2)? as usize * 2,
                u16_at(&self.data, self.loca + g * 2 + 2)? as usize * 2,
            )
        };
        if b <= a || b > self.glyf.1 {
            return None;
        }
        Some((self.glyf.0 + a, b - a))
    }

    /// Boîte englobante (xmin, ymin, xmax, ymax) ; `None` pour un glyphe vide.
    pub fn bbox(&self, gid: u16) -> Option<[i16; 4]> {
        if self.cff.is_some() {
            if gid >= self.num_glyphs {
                return None;
            }
            let mut b = Bounds::default();
            self.outline(gid, &mut b);
            return b.0.map(|[x0, y0, x1, y1]| {
                [
                    x0.floor() as i16,
                    y0.floor() as i16,
                    x1.ceil() as i16,
                    y1.ceil() as i16,
                ]
            });
        }
        let (at, _) = self.glyph_range(gid)?;
        let b = &self.data;
        Some([
            i16_at(b, at + 2)?,
            i16_at(b, at + 4)?,
            i16_at(b, at + 6)?,
            i16_at(b, at + 8)?,
        ])
    }

    /// Envoie le contour du glyphe à `sink`. Faux si le glyphe est illisible.
    pub fn outline(&self, gid: u16, sink: &mut dyn OutlineSink) -> bool {
        self.outline_with(gid, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0], sink, 0)
            .is_some()
    }

    fn outline_with(
        &self,
        gid: u16,
        m: &[f32; 6],
        sink: &mut dyn OutlineSink,
        depth: u32,
    ) -> Option<()> {
        if depth > 8 {
            return None;
        }
        if let Some(c) = &self.cff {
            if gid >= self.num_glyphs {
                return Some(());
            }
            return c.outline(&self.data, gid, m, sink);
        }
        let Some((at, len)) = self.glyph_range(gid) else {
            return Some(()); // glyphe vide (espace)
        };
        let b = &self.data[..at + len];
        let contours = i16_at(b, at)?;
        if contours >= 0 {
            return simple_glyph(b, at, contours as usize, m, sink);
        }
        // Glyphe composite.
        let mut p = at + 10;
        loop {
            let flags = u16_at(b, p)?;
            let child = u16_at(b, p + 2)?;
            p += 4;
            let (dx, dy) = if flags & 1 != 0 {
                let v = (i16_at(b, p)?, i16_at(b, p + 2)?);
                p += 4;
                v
            } else {
                let v = (*b.get(p)? as i8 as i16, *b.get(p + 1)? as i8 as i16);
                p += 2;
                v
            };
            let (dx, dy) = if flags & 2 != 0 {
                (dx as f32, dy as f32)
            } else {
                (0.0, 0.0)
            };
            let f2 = |at: usize| i16_at(b, at).map(|v| v as f32 / 16384.0);
            let (mut a, mut bb, mut c, mut d) = (1.0, 0.0, 0.0, 1.0);
            if flags & 0x8 != 0 {
                a = f2(p)?;
                d = a;
                p += 2;
            } else if flags & 0x40 != 0 {
                a = f2(p)?;
                d = f2(p + 2)?;
                p += 4;
            } else if flags & 0x80 != 0 {
                a = f2(p)?;
                bb = f2(p + 2)?;
                c = f2(p + 4)?;
                d = f2(p + 6)?;
                p += 8;
            }
            // Composition : enfant (a b c d dx dy) puis parent `m`.
            let child_m = [
                a * m[0] + bb * m[2],
                a * m[1] + bb * m[3],
                c * m[0] + d * m[2],
                c * m[1] + d * m[3],
                dx * m[0] + dy * m[2] + m[4],
                dx * m[1] + dy * m[3] + m[5],
            ];
            self.outline_with(child, &child_m, sink, depth + 1)?;
            if flags & 0x20 == 0 {
                return Some(());
            }
        }
    }
}

/// Boîte englobante exacte du contour reçu (extremums des courbes compris).
#[derive(Default)]
struct Bounds(Option<[f32; 4]>, Pt);
impl Bounds {
    fn add(&mut self, p: Pt) {
        let b = self.0.get_or_insert([p.0, p.1, p.0, p.1]);
        b[0] = b[0].min(p.0);
        b[1] = b[1].min(p.1);
        b[2] = b[2].max(p.0);
        b[3] = b[3].max(p.1);
    }
}
impl OutlineSink for Bounds {
    fn move_to(&mut self, p: Pt) {
        self.add(p);
        self.1 = p;
    }
    fn line_to(&mut self, p: Pt) {
        self.add(p);
        self.1 = p;
    }
    fn quad_to(&mut self, c: Pt, p: Pt) {
        let a = self.1;
        // Extremum on each axis where the derivative vanishes.
        let ext = |a: f32, c: f32, p: f32| {
            let den = a - 2.0 * c + p;
            if den.abs() > f32::EPSILON {
                let t = (a - c) / den;
                if t > 0.0 && t < 1.0 {
                    let u = 1.0 - t;
                    return Some((t, u * u * a + 2.0 * u * t * c + t * t * p));
                }
            }
            None
        };
        let q = |t: f32, a: f32, c: f32, p: f32| {
            let u = 1.0 - t;
            u * u * a + 2.0 * u * t * c + t * t * p
        };
        if let Some((t, x)) = ext(a.0, c.0, p.0) {
            self.add((x, q(t, a.1, c.1, p.1)));
        }
        if let Some((t, y)) = ext(a.1, c.1, p.1) {
            self.add((q(t, a.0, c.0, p.0), y));
        }
        self.add(p);
        self.1 = p;
    }
    fn close(&mut self) {}
}

fn pick_cmap(b: &[u8], cmap: usize) -> (Option<(usize, u16)>, bool) {
    let Some(n) = u16_at(b, cmap + 2) else {
        return (None, false);
    };
    let mut best: Option<(u32, usize, u16, bool)> = None;
    for i in 0..n as usize {
        let rec = cmap + 4 + i * 8;
        let (Some(pid), Some(eid), Some(off)) =
            (u16_at(b, rec), u16_at(b, rec + 2), u32_at(b, rec + 4))
        else {
            break;
        };
        let at = cmap + off as usize;
        let Some(format) = u16_at(b, at) else {
            continue;
        };
        let rank = match (pid, eid, format) {
            (3, 10, 12) | (0, 4, 12) | (0, 6, 12) => 4,
            (3, 1, 4) | (0, 3, 4) => 3,
            (0, _, 4) => 2,
            (3, 0, 4) => 1,
            _ => 0,
        };
        if rank > 0 && best.is_none_or(|b| rank > b.0) {
            best = Some((rank, at, format, pid == 3 && eid == 0));
        }
    }
    match best {
        Some((_, at, f, sym)) => (Some((at, f)), sym),
        None => (None, false),
    }
}

fn cmap4(b: &[u8], at: usize, ch: u32) -> Option<u16> {
    if ch > 0xFFFF {
        return None;
    }
    let ch = ch as u16;
    let segs = u16_at(b, at + 6)? as usize / 2;
    let ends = at + 14;
    let starts = ends + segs * 2 + 2;
    let deltas = starts + segs * 2;
    let ranges = deltas + segs * 2;
    // Recherche dichotomique du premier segment dont la fin >= ch.
    let (mut lo, mut hi) = (0, segs);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if u16_at(b, ends + mid * 2)? < ch {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= segs {
        return None;
    }
    let i = lo;
    let start = u16_at(b, starts + i * 2)?;
    if ch < start {
        return None;
    }
    let delta = u16_at(b, deltas + i * 2)?;
    let ro = u16_at(b, ranges + i * 2)? as usize;
    if ro == 0 {
        return Some(ch.wrapping_add(delta));
    }
    let gi = u16_at(b, ranges + i * 2 + ro + (ch - start) as usize * 2)?;
    if gi == 0 {
        return Some(0);
    }
    Some(gi.wrapping_add(delta))
}

fn cmap12(b: &[u8], at: usize, ch: u32) -> Option<u16> {
    let n = u32_at(b, at + 12)? as usize;
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let g = at + 16 + mid * 12;
        let (s, e) = (u32_at(b, g)?, u32_at(b, g + 4)?);
        if ch < s {
            hi = mid;
        } else if ch > e {
            lo = mid + 1;
        } else {
            return u16::try_from(u32_at(b, g + 8)? + (ch - s)).ok();
        }
    }
    None
}

fn simple_glyph(
    b: &[u8],
    at: usize,
    contours: usize,
    m: &[f32; 6],
    sink: &mut dyn OutlineSink,
) -> Option<()> {
    let mut ends = Vec::with_capacity(contours);
    for i in 0..contours {
        ends.push(u16_at(b, at + 10 + i * 2)? as usize);
    }
    let n = ends.last().map_or(0, |e| e + 1);
    let ins = u16_at(b, at + 10 + contours * 2)? as usize;
    let mut p = at + 12 + contours * 2 + ins;
    let mut flags = Vec::with_capacity(n);
    while flags.len() < n {
        let f = *b.get(p)?;
        p += 1;
        flags.push(f);
        if f & 8 != 0 {
            let r = *b.get(p)?;
            p += 1;
            for _ in 0..r {
                flags.push(f);
            }
        }
    }
    flags.truncate(n);
    let mut coords = |short: u8, same: u8| -> Option<Vec<i32>> {
        let mut v = 0i32;
        let mut out = Vec::with_capacity(n);
        for &f in &flags {
            if f & short != 0 {
                let d = *b.get(p)? as i32;
                p += 1;
                v += if f & same != 0 { d } else { -d };
            } else if f & same == 0 {
                v += i16_at(b, p)? as i32;
                p += 2;
            }
            out.push(v);
        }
        Some(out)
    };
    let xs = coords(2, 0x10)?;
    let ys = coords(4, 0x20)?;
    let tr = |i: usize| -> Pt {
        let (x, y) = (xs[i] as f32, ys[i] as f32);
        (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
    };
    let mid = |a: Pt, c: Pt| ((a.0 + c.0) / 2.0, (a.1 + c.1) / 2.0);
    let mut first = 0;
    for &end in &ends {
        if end < first || end >= n {
            return None;
        }
        let pts: Vec<(Pt, bool)> = (first..=end).map(|i| (tr(i), flags[i] & 1 != 0)).collect();
        first = end + 1;
        if pts.len() < 2 {
            continue;
        }
        // Point de départ : un point sur la courbe, ou le milieu de deux hors courbe.
        let k = pts.len();
        let (start, from) = match pts.iter().position(|p| p.1) {
            Some(i) => (pts[i].0, i),
            None => (mid(pts[0].0, pts[k - 1].0), k - 1),
        };
        sink.move_to(start);
        let mut ctrl: Option<Pt> = None;
        for j in 1..=k {
            let (pt, on) = pts[(from + j) % k];
            match (on, ctrl) {
                (true, None) => sink.line_to(pt),
                (true, Some(c)) => {
                    sink.quad_to(c, pt);
                    ctrl = None;
                }
                (false, None) => ctrl = Some(pt),
                (false, Some(c)) => {
                    sink.quad_to(c, mid(c, pt));
                    ctrl = Some(pt);
                }
            }
        }
        if let Some(c) = ctrl {
            sink.quad_to(c, start);
        }
        sink.close();
    }
    Some(())
}

/// Face analysée, ou fichier illisible tel qu'il était (taille, date) :
/// un échec n'est gardé que tant que le fichier ne change pas (#3241).
enum Entry {
    Font(Arc<Font>),
    Bad(u64, Option<std::time::SystemTime>),
}

type Cache = Mutex<Vec<(PathBuf, u32, Entry)>>;

fn cache() -> &'static Cache {
    static C: OnceLock<Cache> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Vec::new()))
}

/// Taille et date de modification d'un fichier.
fn stamp(path: &Path) -> Option<(u64, Option<std::time::SystemTime>)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()))
}

/// Charge (une seule fois par processus) la face `index` du fichier `path`.
/// Une lecture impossible n'est pas gardée ; un fichier que l'analyse
/// refuse l'est, jusqu'à ce que sa taille ou sa date change. Une police
/// lue pendant qu'on la copie redevient ainsi lisible (#3241).
pub fn load(path: &Path, index: u32) -> Option<Arc<Font>> {
    let mut c = super::lock(cache());
    let now = stamp(path);
    if let Some(pos) = c.iter().position(|(p, i, _)| p == path && *i == index) {
        match &c[pos].2 {
            Entry::Font(f) => return Some(f.clone()),
            Entry::Bad(len, date) if now == Some((*len, *date)) => return None,
            Entry::Bad(..) => {
                c.remove(pos);
            }
        }
    }
    let data = std::fs::read(path).ok()?;
    match Font::parse(data, index).map(Arc::new) {
        Some(f) => {
            c.push((path.to_path_buf(), index, Entry::Font(f.clone())));
            Some(f)
        }
        None => {
            // La taille et la date d'avant la lecture : si le fichier a
            // bougé entre-temps, le prochain appel le relit.
            if let Some((len, date)) = now {
                c.push((path.to_path_buf(), index, Entry::Bad(len, date)));
            }
            None
        }
    }
}

/// Nombre de faces d'un fichier (1 hors collection).
pub fn face_count(data: &[u8]) -> u32 {
    if data.get(0..4) == Some(b"ttcf") {
        u32_at(data, 8).unwrap_or(1)
    } else {
        1
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Police TrueType minimale construite en mémoire : glyphe 0 vide,
    /// glyphe 1 = carré plein (100..600) pour « A », glyphe 2 = losange en
    /// courbes (tous les points hors courbe) pour « B », glyphe 3 composite
    /// (le carré décalé de 1000) pour « C ».
    pub fn tiny_font() -> Vec<u8> {
        let be16 = |v: i32| (v as u16).to_be_bytes();
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&be16(1000));
        head[50..52].copy_from_slice(&be16(0)); // loca courte
        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&be16(800));
        hhea[6..8].copy_from_slice(&be16(-200));
        hhea[8..10].copy_from_slice(&be16(90));
        hhea[34..36].copy_from_slice(&be16(4));
        let mut maxp = vec![0u8; 6];
        maxp[0..4].copy_from_slice(&0x0000_5000u32.to_be_bytes());
        maxp[4..6].copy_from_slice(&be16(4));
        let mut hmtx = Vec::new();
        for (adv, lsb) in [(500, 0), (700, 100), (700, 100), (1700, 1100)] {
            hmtx.extend_from_slice(&be16(adv));
            hmtx.extend_from_slice(&be16(lsb));
        }
        // Glyphe simple : un contour, points en coordonnées absolues (deltas i16).
        let simple = |pts: &[(i32, i32, bool)], bbox: [i32; 4]| {
            let mut g = Vec::new();
            g.extend_from_slice(&be16(1));
            for v in bbox {
                g.extend_from_slice(&be16(v));
            }
            g.extend_from_slice(&be16(pts.len() as i32 - 1));
            g.extend_from_slice(&be16(0));
            for p in pts {
                g.push(p.2 as u8);
            }
            let mut last = 0;
            for p in pts {
                g.extend_from_slice(&be16(p.0 - last));
                last = p.0;
            }
            last = 0;
            for p in pts {
                g.extend_from_slice(&be16(p.1 - last));
                last = p.1;
            }
            if g.len() % 2 == 1 {
                g.push(0);
            }
            g
        };
        let square = simple(
            &[
                (100, 0, true),
                (100, 600, true),
                (600, 600, true),
                (600, 0, true),
            ],
            [100, 0, 600, 600],
        );
        let diamond = simple(
            &[
                (100, 300, false),
                (350, 600, false),
                (600, 300, false),
                (350, 0, false),
            ],
            [100, 0, 600, 600],
        );
        let mut comp = Vec::new();
        comp.extend_from_slice(&be16(-1));
        for v in [1100, 0, 1600, 600] {
            comp.extend_from_slice(&be16(v));
        }
        comp.extend_from_slice(&be16(0x0003)); // mots + valeurs xy
        comp.extend_from_slice(&be16(1));
        comp.extend_from_slice(&be16(1000));
        comp.extend_from_slice(&be16(0));
        let mut glyf = Vec::new();
        let mut loca = vec![be16(0)];
        for g in [&square, &diamond, &comp] {
            glyf.extend_from_slice(g);
            loca.push(be16(glyf.len() as i32 / 2));
        }
        let loca: Vec<u8> = std::iter::once(be16(0)).chain(loca).flatten().collect();
        // cmap format 4 : un segment 'A'..'C' -> 1..3, plus le segment final.
        let mut sub = Vec::new();
        for v in [
            4,
            32,
            0,
            4,
            4,
            1,
            0,
            b'C' as i32,
            0xFFFF,
            0,
            b'A' as i32,
            0xFFFF,
            1 - b'A' as i32,
            1,
            0,
            0,
        ] {
            sub.extend_from_slice(&be16(v));
        }
        let mut cmap = Vec::new();
        for v in [0, 1, 3, 1] {
            cmap.extend_from_slice(&be16(v));
        }
        cmap.extend_from_slice(&12u32.to_be_bytes());
        cmap.extend_from_slice(&sub);
        let tables: [(&[u8; 4], Vec<u8>); 7] = [
            (b"cmap", cmap),
            (b"glyf", glyf),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
        ];
        let mut out = vec![0, 1, 0, 0];
        out.extend_from_slice(&be16(tables.len() as i32));
        out.extend_from_slice(&[0; 6]);
        let mut off = 12 + tables.len() * 16;
        let mut body = Vec::new();
        for (tag, data) in &tables {
            out.extend_from_slice(*tag);
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&(off as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(data);
            while body.len() % 4 != 0 {
                body.push(0);
            }
            off = 12 + tables.len() * 16 + body.len();
        }
        out.extend_from_slice(&body);
        out
    }

    /// #3241 : un fichier lu pendant qu'on l'écrit (vide ou tronqué) ne
    /// reste pas illisible pour tout le processus une fois complet.
    #[test]
    fn police_relue_apres_un_echec_quand_le_fichier_change_3241() {
        let dir = std::env::temp_dir().join(format!("winlux-3241-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Partielle.ttf");
        let full = tiny_font();
        std::fs::write(&path, &full[..full.len() / 3]).unwrap();
        assert!(load(&path, 0).is_none(), "fichier tronqué");
        assert!(
            load(&path, 0).is_none(),
            "échec gardé tant que rien ne change"
        );
        std::fs::write(&path, &full).unwrap();
        assert!(load(&path, 0).is_some(), "fichier complet relu");
        // Lecture impossible (fichier absent) : rien n'est gardé.
        let absent = dir.join("Absente.ttf");
        let _ = std::fs::remove_file(&absent);
        assert!(load(&absent, 0).is_none());
        std::fs::write(&absent, &full).unwrap();
        assert!(load(&absent, 0).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Default)]
    struct Rec(Vec<String>);
    impl OutlineSink for Rec {
        fn move_to(&mut self, p: Pt) {
            self.0.push(format!("M{} {}", p.0, p.1));
        }
        fn line_to(&mut self, p: Pt) {
            self.0.push(format!("L{} {}", p.0, p.1));
        }
        fn quad_to(&mut self, c: Pt, p: Pt) {
            self.0.push(format!("Q{} {} {} {}", c.0, c.1, p.0, p.1));
        }
        fn close(&mut self) {
            self.0.push("Z".into());
        }
    }

    #[test]
    fn lit_metriques_cmap_et_avances() {
        let f = Font::parse(tiny_font(), 0).expect("police");
        assert_eq!(f.metrics.units_per_em, 1000);
        assert_eq!(
            (f.metrics.ascent, f.metrics.descent, f.metrics.line_gap),
            (800, 200, 90)
        );
        assert_eq!(f.glyph_count(), 4);
        assert_eq!(f.glyph_index('A' as u32), 1);
        assert_eq!(f.glyph_index('C' as u32), 3);
        assert_eq!(f.glyph_index('Z' as u32), 0);
        assert_eq!(f.glyph_index(0x1F600), 0);
        assert_eq!(f.advance(1), 700);
        assert_eq!(f.left_bearing(1), 100);
        assert_eq!(f.bbox(1), Some([100, 0, 600, 600]));
        assert_eq!(f.bbox(0), None);
    }

    #[test]
    fn contours_simples_courbes_et_composites() {
        let f = Font::parse(tiny_font(), 0).unwrap();
        let mut r = Rec::default();
        assert!(f.outline(1, &mut r));
        assert_eq!(
            r.0,
            ["M100 0", "L100 600", "L600 600", "L600 0", "L100 0", "Z"]
        );
        let mut r = Rec::default();
        assert!(f.outline(2, &mut r));
        // Tous hors courbe : départ au milieu du dernier et du premier point.
        assert_eq!(r.0[0], "M225 150");
        assert_eq!(r.0.iter().filter(|s| s.starts_with('Q')).count(), 4);
        assert_eq!(r.0.last().unwrap(), "Z");
        let mut r = Rec::default();
        assert!(f.outline(3, &mut r));
        assert_eq!(r.0[0], "M1100 0");
        assert_eq!(r.0[1], "L1100 600");
        let mut r = Rec::default();
        assert!(f.outline(0, &mut r));
        assert!(r.0.is_empty());
    }

    /// Décalage d'une table dans l'en-tête de `tiny_font`.
    fn table_record(data: &[u8], tag: &[u8; 4]) -> usize {
        let n = u16::from_be_bytes([data[4], data[5]]) as usize;
        (0..n)
            .map(|i| 12 + i * 16)
            .find(|&rec| &data[rec..rec + 4] == tag)
            .expect("table présente")
    }

    #[test]
    fn units_per_em_maximal_ne_deborde_pas() {
        let mut data = tiny_font();
        let rec = table_record(&data, b"head");
        let head = u32::from_be_bytes(data[rec + 8..rec + 12].try_into().unwrap()) as usize;
        data[head + 18..head + 20].copy_from_slice(&0xFFFFu16.to_be_bytes());
        let f = Font::parse(data, 0).expect("police lisible");
        assert_eq!(f.metrics.units_per_em, 65535);
        assert_eq!(f.metrics.cap_height, 45874); // 65535 × 7 / 10 sans débordement u16
    }

    #[test]
    fn une_table_hors_fichier_est_rejetee() {
        let mut data = tiny_font();
        let rec = table_record(&data, b"hhea");
        // Longueur énorme : offset + longueur déborderait, la table est refusée.
        data[rec + 12..rec + 16].copy_from_slice(&0xFFFF_FFF0u32.to_be_bytes());
        assert!(Font::parse(data.clone(), 0).is_none());
        // Décalage au-delà de la fin du fichier.
        let fin = data.len() as u32;
        data[rec + 8..rec + 12].copy_from_slice(&fin.to_be_bytes());
        data[rec + 12..rec + 16].copy_from_slice(&36u32.to_be_bytes());
        assert!(Font::parse(data, 0).is_none());
    }

    /// `tiny_font` with its `glyf`/`loca` replaced by the `CFF ` table of
    /// `sfnt_cff::tests::tiny_cff` (sfnt version `OTTO`).
    pub fn tiny_otf() -> Vec<u8> {
        let ttf = tiny_font();
        let n = u16::from_be_bytes([ttf[4], ttf[5]]) as usize;
        let mut tables: Vec<([u8; 4], Vec<u8>)> = (0..n)
            .map(|i| {
                let rec = 12 + i * 16;
                let tag: [u8; 4] = ttf[rec..rec + 4].try_into().unwrap();
                let off = u32::from_be_bytes(ttf[rec + 8..rec + 12].try_into().unwrap()) as usize;
                let len = u32::from_be_bytes(ttf[rec + 12..rec + 16].try_into().unwrap()) as usize;
                (tag, ttf[off..off + len].to_vec())
            })
            .filter(|(t, _)| t != b"glyf" && t != b"loca")
            .collect();
        tables.push((*b"CFF ", super::cff::tests::tiny_cff()));
        tables.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out = b"OTTO".to_vec();
        out.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        out.extend_from_slice(&[0; 6]);
        let dir = 12 + tables.len() * 16;
        let mut body = Vec::new();
        for (tag, data) in &tables {
            out.extend_from_slice(tag);
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&((dir + body.len()) as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(data);
            while body.len() % 4 != 0 {
                body.push(0);
            }
        }
        out.extend_from_slice(&body);
        out
    }

    /// #491 : une police à contours CFF est lue et dessinée.
    #[test]
    fn contours_cff_491() {
        let f = Font::parse(tiny_otf(), 0).expect("police CFF lue");
        assert_eq!(f.glyph_count(), 3);
        assert_eq!(f.glyph_index('A' as u32), 1);
        assert_eq!(f.advance(1), 700);
        let mut r = Rec::default();
        assert!(f.outline(1, &mut r));
        // Lines, a local subroutine and a global one, hints skipped.
        assert_eq!(
            r.0,
            ["M100 0", "L100 600", "L600 600", "L600 0", "L100 0", "Z"]
        );
        assert_eq!(f.bbox(1), Some([100, 0, 600, 600]));
        let mut r = Rec::default();
        assert!(f.outline(2, &mut r));
        assert_eq!(r.0[0], "M50 300");
        assert!(r.0.iter().any(|s| s.starts_with('Q')));
        let last_q = r.0.iter().rev().find(|s| s.starts_with('Q')).unwrap();
        assert!(last_q.ends_with(" 250 500"), "{last_q}");
        assert_eq!(r.0.last().unwrap(), "Z");
        let mut r = Rec::default();
        assert!(f.outline(0, &mut r)); // .notdef: endchar only
        assert!(r.0.is_empty());
        assert_eq!(f.bbox(0), None);
    }

    /// The quadratic pieces stay close to the cubic they replace.
    #[test]
    fn cubique_en_quadratiques() {
        struct Quads(Vec<(Pt, Pt)>);
        impl OutlineSink for Quads {
            fn move_to(&mut self, _: Pt) {}
            fn line_to(&mut self, _: Pt) {}
            fn quad_to(&mut self, c: Pt, p: Pt) {
                self.0.push((c, p));
            }
            fn close(&mut self) {}
        }
        let (p0, c1, c2, p3) = ((0.0, 0.0), (0.0, 552.0), (448.0, 1000.0), (1000.0, 1000.0));
        let mut q = Quads(Vec::new());
        cff::cubic_as_quads(p0, c1, c2, p3, &mut q);
        assert!(q.0.len() > 1 && q.0.len() <= 16);
        assert_eq!(q.0.last().unwrap().1, p3);
        let cubic: Vec<Pt> = (0..=2000)
            .map(|i| {
                let t = i as f32 / 2000.0;
                let u = 1.0 - t;
                let f = |a: f32, b: f32, c: f32, d: f32| {
                    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                };
                (f(p0.0, c1.0, c2.0, p3.0), f(p0.1, c1.1, c2.1, p3.1))
            })
            .collect();
        let mut start = p0;
        for &(c, e) in &q.0 {
            for k in 0..=10 {
                let t = k as f32 / 10.0;
                let u = 1.0 - t;
                let pt = (
                    u * u * start.0 + 2.0 * u * t * c.0 + t * t * e.0,
                    u * u * start.1 + 2.0 * u * t * c.1 + t * t * e.1,
                );
                let d = cubic
                    .iter()
                    .map(|q| ((q.0 - pt.0).powi(2) + (q.1 - pt.1).powi(2)).sqrt())
                    .fold(f32::MAX, f32::min);
                assert!(d < 0.6, "écart {d}");
            }
            start = e;
        }
    }

    /// Dumps every glyph's box of the fonts in WINLUX_CFF_DUMP (lines
    /// "path index") to stdout, to compare with another reader.
    #[test]
    #[ignore]
    fn cff_dump_bbox() {
        let Ok(list) = std::env::var("WINLUX_CFF_DUMP") else {
            return;
        };
        for line in list.lines() {
            let (path, index) = line.rsplit_once(' ').unwrap();
            let f = load(Path::new(path), index.parse().unwrap()).expect(path);
            let mut fails = 0;
            for g in 0..f.glyph_count() {
                let mut r = Rec::default();
                if !f.outline(g, &mut r) {
                    fails += 1;
                }
                if let Some(b) = f.bbox(g) {
                    println!("BB {path} {index} {g} {} {} {} {}", b[0], b[1], b[2], b[3]);
                }
            }
            println!("FAILS {path} {index} {fails} of {}", f.glyph_count());
        }
    }

    #[test]
    fn police_systeme_si_presente() {
        let path = Path::new("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf");
        let Some(f) = load(path, 0) else { return };
        let g = f.glyph_index('é' as u32);
        assert_ne!(g, 0);
        let mut r = Rec::default();
        assert!(f.outline(g, &mut r)); // « é » est composite dans DejaVu
        assert!(r.0.len() > 10);
    }
}
