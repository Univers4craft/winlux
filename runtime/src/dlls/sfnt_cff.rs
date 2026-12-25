//! CFF outlines (`CFF ` table, Type 2 charstrings) for `sfnt`.
//!
//! Written from the public Adobe specifications: Technical Note #5176
//! (The Compact Font Format Specification) and #5177 (The Type 2
//! Charstring Format), and the OpenType `CFF ` table description.
//!
//! What is read: the header, the Name, Top DICT, String and Global Subr
//! INDEXes, CharStrings, the Private DICT with its local Subrs, and for
//! CID-keyed fonts the FDArray and FDSelect (formats 0 and 3). Hints are
//! skipped. Cubic curves are split into quadratic pieces, close enough
//! (under a tenth of a font unit) for the rasterizer and the outline sinks.
//! The `seac`-style accented `endchar` of old Type 1 conversions is not
//! drawn (its glyph comes out empty).

use super::{OutlineSink, Pt};

/// An INDEX: object `i` is `data[start + off[i] .. start + off[i + 1]]`.
#[derive(Clone, Copy, Default)]
struct Index {
    count: usize,
    off_size: usize,
    /// Position of the offset array.
    offsets: usize,
    /// Position of the byte before the object data (offsets are 1-based).
    base: usize,
}

fn u8_at(b: &[u8], at: usize) -> Option<usize> {
    b.get(at).map(|&v| v as usize)
}
fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn offset(b: &[u8], at: usize, size: usize) -> Option<usize> {
    let mut v = 0usize;
    for i in 0..size {
        v = (v << 8) | u8_at(b, at + i)?;
    }
    Some(v)
}

impl Index {
    /// Reads the INDEX at `at`; returns it and the position just after it.
    fn read(b: &[u8], at: usize) -> Option<(Index, usize)> {
        let count = u16_at(b, at)?;
        if count == 0 {
            return Some((Index::default(), at + 2));
        }
        let off_size = u8_at(b, at + 2)?;
        if !(1..=4).contains(&off_size) {
            return None;
        }
        let offsets = at + 3;
        let base = offsets + (count + 1) * off_size - 1;
        let idx = Index {
            count,
            off_size,
            offsets,
            base,
        };
        let last = offset(b, offsets + count * off_size, off_size)?;
        let end = base.checked_add(last)?;
        if end > b.len() {
            return None;
        }
        Some((idx, end))
    }

    fn get<'a>(&self, b: &'a [u8], i: usize) -> Option<&'a [u8]> {
        if i >= self.count {
            return None;
        }
        let s = offset(b, self.offsets + i * self.off_size, self.off_size)?;
        let e = offset(b, self.offsets + (i + 1) * self.off_size, self.off_size)?;
        if s == 0 || e < s {
            return None;
        }
        b.get(self.base + s..self.base + e)
    }

    /// Bias added to a subroutine number (Type 2 charstrings).
    fn bias(&self) -> i32 {
        match self.count {
            0..1240 => 107,
            1240..33900 => 1131,
            _ => 32768,
        }
    }
}

/// DICT entries: operator (12 x is 1200 + x) and its operands.
fn dict(d: &[u8]) -> Option<Vec<(u16, Vec<f64>)>> {
    let mut out = Vec::new();
    let mut ops = Vec::new();
    let mut p = 0;
    while p < d.len() {
        let b0 = d[p];
        p += 1;
        match b0 {
            0..=21 => {
                let op = if b0 == 12 {
                    let b1 = *d.get(p)?;
                    p += 1;
                    1200 + b1 as u16
                } else {
                    b0 as u16
                };
                out.push((op, std::mem::take(&mut ops)));
            }
            28 => {
                ops.push(i16::from_be_bytes(d.get(p..p + 2)?.try_into().ok()?) as f64);
                p += 2;
            }
            29 => {
                ops.push(i32::from_be_bytes(d.get(p..p + 4)?.try_into().ok()?) as f64);
                p += 4;
            }
            30 => {
                // Real number: nibbles until 0xf.
                let mut s = String::new();
                'real: loop {
                    let byte = *d.get(p)?;
                    p += 1;
                    for n in [byte >> 4, byte & 0xf] {
                        match n {
                            0..=9 => s.push((b'0' + n) as char),
                            0xa => s.push('.'),
                            0xb => s.push('E'),
                            0xc => s.push_str("E-"),
                            0xe => s.push('-'),
                            0xf => break 'real,
                            _ => {}
                        }
                    }
                }
                ops.push(s.parse().unwrap_or(0.0));
            }
            32..=246 => ops.push(b0 as f64 - 139.0),
            247..=250 => {
                ops.push((b0 as f64 - 247.0) * 256.0 + *d.get(p)? as f64 + 108.0);
                p += 1;
            }
            251..=254 => {
                ops.push(-(b0 as f64 - 251.0) * 256.0 - *d.get(p)? as f64 - 108.0);
                p += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn entry(d: &[(u16, Vec<f64>)], op: u16) -> Option<&[f64]> {
    d.iter().find(|e| e.0 == op).map(|e| e.1.as_slice())
}

/// Local Subrs of a Private DICT given by its (size, offset) operands.
fn private_subrs(b: &[u8], cff: usize, ops: &[f64]) -> Option<Index> {
    let [size, off] = ops else { return None };
    let (size, off) = (*size as usize, *off as usize);
    let start = cff.checked_add(off)?;
    let p = dict(b.get(start..start.checked_add(size)?)?)?;
    match entry(&p, 19) {
        Some([subrs]) => Some(Index::read(b, start + *subrs as usize)?.0),
        _ => Some(Index::default()),
    }
}

enum FdSelect {
    None,
    /// Format 0: one byte per glyph, at this position.
    Bytes(usize),
    /// Format 3: (range count, position of the first range).
    Ranges(usize, usize),
}

/// The parts of a `CFF ` table needed to draw glyphs. Positions are in the
/// whole font file.
pub(super) struct Cff {
    charstrings: Index,
    gsubrs: Index,
    /// Local Subrs, one per Font DICT (a single one outside CID fonts).
    subrs: Vec<Index>,
    fd_select: FdSelect,
}

impl Cff {
    /// Reads the `CFF ` table starting at `at` in `b`.
    pub(super) fn parse(b: &[u8], at: usize) -> Option<Cff> {
        if u8_at(b, at)? != 1 {
            return None; // CFF2 and later majors are not handled
        }
        let hdr = u8_at(b, at + 2)?;
        let (_names, p) = Index::read(b, at + hdr)?;
        let (tops, p) = Index::read(b, p)?;
        let (_strings, p) = Index::read(b, p)?;
        let (gsubrs, _) = Index::read(b, p)?;
        let top = dict(tops.get(b, 0)?)?;
        if entry(&top, 1206).is_some_and(|t| t != [2.0]) {
            return None; // Type 1 charstrings in CFF: not handled
        }
        let cs = *entry(&top, 17)?.first()? as usize;
        let (charstrings, _) = Index::read(b, at.checked_add(cs)?)?;
        let mut subrs = Vec::new();
        let mut fd_select = FdSelect::None;
        if let Some([fda]) = entry(&top, 1236) {
            let (fds, _) = Index::read(b, at.checked_add(*fda as usize)?)?;
            for i in 0..fds.count.min(256) {
                let fd = dict(fds.get(b, i)?)?;
                subrs.push(match entry(&fd, 18) {
                    Some(ops) => private_subrs(b, at, ops)?,
                    None => Index::default(),
                });
            }
            let sel = at.checked_add(*entry(&top, 1237)?.first()? as usize)?;
            fd_select = match u8_at(b, sel)? {
                0 => FdSelect::Bytes(sel + 1),
                3 => FdSelect::Ranges(u16_at(b, sel + 1)?, sel + 3),
                _ => return None,
            };
        } else {
            subrs.push(match entry(&top, 18) {
                Some(ops) => private_subrs(b, at, ops)?,
                None => Index::default(),
            });
        }
        Some(Cff {
            charstrings,
            gsubrs,
            subrs,
            fd_select,
        })
    }

    pub(super) fn glyph_count(&self) -> usize {
        self.charstrings.count
    }

    fn font_dict(&self, b: &[u8], gid: usize) -> Option<usize> {
        match self.fd_select {
            FdSelect::None => Some(0),
            FdSelect::Bytes(at) => u8_at(b, at + gid),
            FdSelect::Ranges(n, at) => {
                for i in 0..n {
                    let first = u16_at(b, at + i * 3)?;
                    let next = u16_at(b, at + (i + 1) * 3)?;
                    if (first..next).contains(&gid) {
                        return u8_at(b, at + i * 3 + 2);
                    }
                }
                None
            }
        }
    }

    /// Sends glyph `gid` to `sink`, transformed by `m`. `None` if the
    /// charstring cannot be read.
    pub(super) fn outline(
        &self,
        b: &[u8],
        gid: u16,
        m: &[f32; 6],
        sink: &mut dyn OutlineSink,
    ) -> Option<()> {
        let cs = self.charstrings.get(b, gid as usize)?;
        let fd = self.font_dict(b, gid as usize)?;
        let local = *self.subrs.get(fd)?;
        let mut run = Run {
            b,
            gsubrs: self.gsubrs,
            subrs: local,
            stack: Vec::with_capacity(48),
            stems: 0,
            width_done: false,
            pos: (0.0, 0.0),
            start: (0.0, 0.0),
            open: false,
            m,
            sink,
            ended: false,
            budget: MAX_OPS,
        };
        run.exec(cs, 0)?;
        run.close();
        Some(())
    }
}

/// A charstring interpreter for one glyph.
struct Run<'a> {
    b: &'a [u8],
    gsubrs: Index,
    subrs: Index,
    stack: Vec<f32>,
    stems: usize,
    width_done: bool,
    pos: Pt,
    start: Pt,
    open: bool,
    m: &'a [f32; 6],
    sink: &'a mut dyn OutlineSink,
    ended: bool,
    /// Bytes still allowed for this glyph: subroutine calls can otherwise
    /// make a tiny charstring run (and draw) almost without end.
    budget: u32,
}

/// Operand stack limit (Type 2 allows 48; some fonts go a little over).
const MAX_STACK: usize = 513;
/// Charstring bytes run per glyph, subroutines included. Real glyphs use a
/// few hundred to a few thousand.
const MAX_OPS: u32 = 200_000;

impl Run<'_> {
    fn tr(&self, p: Pt) -> Pt {
        let m = self.m;
        (
            p.0 * m[0] + p.1 * m[2] + m[4],
            p.0 * m[1] + p.1 * m[3] + m[5],
        )
    }

    fn close(&mut self) {
        if self.open {
            if self.pos != self.start {
                let s = self.tr(self.start);
                self.sink.line_to(s);
            }
            self.sink.close();
            self.open = false;
        }
    }

    fn move_to(&mut self, dx: f32, dy: f32) {
        self.close();
        self.pos = (self.pos.0 + dx, self.pos.1 + dy);
        self.start = self.pos;
        let p = self.tr(self.pos);
        self.sink.move_to(p);
        self.open = true;
    }

    fn line_to(&mut self, dx: f32, dy: f32) {
        if !self.open {
            self.move_to(0.0, 0.0);
        }
        self.pos = (self.pos.0 + dx, self.pos.1 + dy);
        let p = self.tr(self.pos);
        self.sink.line_to(p);
    }

    /// Relative cubic curve, sent as quadratic pieces.
    fn curve_to(&mut self, d: [f32; 6]) {
        if !self.open {
            self.move_to(0.0, 0.0);
        }
        let p0 = self.pos;
        let c1 = (p0.0 + d[0], p0.1 + d[1]);
        let c2 = (c1.0 + d[2], c1.1 + d[3]);
        let p3 = (c2.0 + d[4], c2.1 + d[5]);
        self.pos = p3;
        let (p0, c1, c2, p3) = (self.tr(p0), self.tr(c1), self.tr(c2), self.tr(p3));
        cubic_as_quads(p0, c1, c2, p3, self.sink);
    }

    /// Drops the width (the extra first operand) on the first
    /// stack-clearing operator.
    fn width(&mut self, odd_has_width: bool) {
        if !self.width_done {
            self.width_done = true;
            if odd_has_width && !self.stack.is_empty() {
                self.stack.remove(0);
            }
        }
    }

    fn exec(&mut self, cs: &[u8], depth: u32) -> Option<()> {
        if depth > 10 {
            return None;
        }
        let mut p = 0;
        while p < cs.len() && !self.ended {
            self.budget = self.budget.checked_sub(1)?;
            let b0 = cs[p];
            p += 1;
            match b0 {
                32..=246 => self.push(b0 as f32 - 139.0)?,
                247..=250 => {
                    let v = (b0 as f32 - 247.0) * 256.0 + *cs.get(p)? as f32 + 108.0;
                    p += 1;
                    self.push(v)?;
                }
                251..=254 => {
                    let v = -(b0 as f32 - 251.0) * 256.0 - *cs.get(p)? as f32 - 108.0;
                    p += 1;
                    self.push(v)?;
                }
                28 => {
                    let v = i16::from_be_bytes(cs.get(p..p + 2)?.try_into().ok()?);
                    p += 2;
                    self.push(v as f32)?;
                }
                255 => {
                    let v = i32::from_be_bytes(cs.get(p..p + 4)?.try_into().ok()?);
                    p += 4;
                    self.push(v as f32 / 65536.0)?;
                }
                // hstem, vstem, hstemhm, vstemhm
                1 | 3 | 18 | 23 => {
                    let odd = self.stack.len() % 2 == 1;
                    self.width(odd);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                }
                // hintmask, cntrmask: implicit vstems, then the mask bytes.
                19 | 20 => {
                    let odd = self.stack.len() % 2 == 1;
                    self.width(odd);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                    p += self.stems.div_ceil(8);
                }
                21 => {
                    let has = self.stack.len() > 2;
                    self.width(has);
                    let (dx, dy) = (self.arg(0)?, self.arg(1)?);
                    self.move_to(dx, dy);
                    self.stack.clear();
                }
                22 | 4 => {
                    let has = self.stack.len() > 1;
                    self.width(has);
                    let v = self.arg(0)?;
                    if b0 == 22 {
                        self.move_to(v, 0.0);
                    } else {
                        self.move_to(0.0, v);
                    }
                    self.stack.clear();
                }
                5 => {
                    let s = std::mem::take(&mut self.stack);
                    for c in s.as_chunks::<2>().0 {
                        self.line_to(c[0], c[1]);
                    }
                }
                6 | 7 => {
                    // hlineto / vlineto: alternating directions.
                    let s = std::mem::take(&mut self.stack);
                    let mut horiz = b0 == 6;
                    for &v in &s {
                        if horiz {
                            self.line_to(v, 0.0);
                        } else {
                            self.line_to(0.0, v);
                        }
                        horiz = !horiz;
                    }
                }
                8 => {
                    let s = std::mem::take(&mut self.stack);
                    for c in s.as_chunks::<6>().0 {
                        self.curve_to([c[0], c[1], c[2], c[3], c[4], c[5]]);
                    }
                }
                24 => {
                    // rcurveline
                    let s = std::mem::take(&mut self.stack);
                    if s.len() < 8 {
                        return None;
                    }
                    let n = (s.len() - 2) / 6;
                    for c in s[..n * 6].as_chunks::<6>().0 {
                        self.curve_to([c[0], c[1], c[2], c[3], c[4], c[5]]);
                    }
                    self.line_to(s[n * 6], s[n * 6 + 1]);
                }
                25 => {
                    // rlinecurve
                    let s = std::mem::take(&mut self.stack);
                    if s.len() < 8 {
                        return None;
                    }
                    let n = (s.len() - 6) / 2;
                    for c in s[..n * 2].as_chunks::<2>().0 {
                        self.line_to(c[0], c[1]);
                    }
                    let c = &s[n * 2..];
                    self.curve_to([c[0], c[1], c[2], c[3], c[4], c[5]]);
                }
                26 => {
                    // vvcurveto: dx1? {dya dxb dyb dyc}+
                    let s = std::mem::take(&mut self.stack);
                    let (mut dx1, rest) = if s.len() % 4 == 1 {
                        (s[0], &s[1..])
                    } else {
                        (0.0, &s[..])
                    };
                    for c in rest.as_chunks::<4>().0 {
                        self.curve_to([dx1, c[0], c[1], c[2], 0.0, c[3]]);
                        dx1 = 0.0;
                    }
                }
                27 => {
                    // hhcurveto: dy1? {dxa dxb dyb dxc}+
                    let s = std::mem::take(&mut self.stack);
                    let (mut dy1, rest) = if s.len() % 4 == 1 {
                        (s[0], &s[1..])
                    } else {
                        (0.0, &s[..])
                    };
                    for c in rest.as_chunks::<4>().0 {
                        self.curve_to([c[0], dy1, c[1], c[2], c[3], 0.0]);
                        dy1 = 0.0;
                    }
                }
                30 | 31 => {
                    // vhcurveto / hvcurveto: alternating, optional last df.
                    let s = std::mem::take(&mut self.stack);
                    let mut horiz = b0 == 31;
                    let n = s.len() / 4;
                    for i in 0..n {
                        let c = &s[i * 4..i * 4 + 4];
                        let last = if i == n - 1 && s.len() % 4 == 1 {
                            s[s.len() - 1]
                        } else {
                            0.0
                        };
                        if horiz {
                            self.curve_to([c[0], 0.0, c[1], c[2], last, c[3]]);
                        } else {
                            self.curve_to([0.0, c[0], c[1], c[2], c[3], last]);
                        }
                        horiz = !horiz;
                    }
                }
                10 | 29 => {
                    let n = self.stack.pop()? as i32;
                    let (idx, bias) = if b0 == 10 {
                        (self.subrs, self.subrs.bias())
                    } else {
                        (self.gsubrs, self.gsubrs.bias())
                    };
                    let i = usize::try_from(n + bias).ok()?;
                    let sub = idx.get(self.b, i)?;
                    self.exec(sub, depth + 1)?;
                }
                11 => return Some(()),
                14 => {
                    let has = self.stack.len() == 1 || self.stack.len() == 5;
                    self.width(has);
                    self.close();
                    self.ended = true;
                    self.stack.clear();
                }
                12 => {
                    let b1 = *cs.get(p)?;
                    p += 1;
                    self.escape(b1)?;
                }
                _ => return None,
            }
        }
        Some(())
    }

    fn push(&mut self, v: f32) -> Option<()> {
        if self.stack.len() >= MAX_STACK {
            return None;
        }
        self.stack.push(v);
        Some(())
    }

    fn arg(&self, i: usize) -> Option<f32> {
        self.stack.get(i).copied()
    }

    fn escape(&mut self, op: u8) -> Option<()> {
        let s = &mut self.stack;
        match op {
            // Arithmetic and stack operators.
            9 => {
                let v = s.pop()?;
                s.push(v.abs());
            }
            10 | 11 | 24 | 12 => {
                let b = s.pop()?;
                let a = s.pop()?;
                s.push(match op {
                    10 => a + b,
                    11 => a - b,
                    24 => a * b,
                    _ if b == 0.0 => 0.0,
                    _ => a / b,
                });
            }
            14 => {
                let v = s.pop()?;
                s.push(-v);
            }
            18 => {
                s.pop()?;
            }
            27 => {
                let v = *s.last()?;
                self.push(v)?;
            }
            28 => {
                let n = s.len();
                if n < 2 {
                    return None;
                }
                s.swap(n - 1, n - 2);
            }
            26 => {
                let v = s.pop()?;
                s.push(v.max(0.0).sqrt());
            }
            // flex family: drawn as two curves.
            35 => {
                let a = std::mem::take(&mut self.stack);
                if a.len() < 12 {
                    return None;
                }
                self.curve_to([a[0], a[1], a[2], a[3], a[4], a[5]]);
                self.curve_to([a[6], a[7], a[8], a[9], a[10], a[11]]);
            }
            34 => {
                // hflex: dx1 dx2 dy2 dx3 dx4 dx5 dx6
                let a = std::mem::take(&mut self.stack);
                if a.len() < 7 {
                    return None;
                }
                self.curve_to([a[0], 0.0, a[1], a[2], a[3], 0.0]);
                self.curve_to([a[4], 0.0, a[5], -a[2], a[6], 0.0]);
            }
            36 => {
                // hflex1: dx1 dy1 dx2 dy2 dx3 dx4 dx5 dy5 dx6
                let a = std::mem::take(&mut self.stack);
                if a.len() < 9 {
                    return None;
                }
                let dy6 = -(a[1] + a[3] + a[7]);
                self.curve_to([a[0], a[1], a[2], a[3], a[4], 0.0]);
                self.curve_to([a[5], 0.0, a[6], a[7], a[8], dy6]);
            }
            37 => {
                // flex1: five points, then d6 along the larger direction.
                let a = std::mem::take(&mut self.stack);
                if a.len() < 11 {
                    return None;
                }
                let dx: f32 = a[0] + a[2] + a[4] + a[6] + a[8];
                let dy: f32 = a[1] + a[3] + a[5] + a[7] + a[9];
                let (dx6, dy6) = if dx.abs() > dy.abs() {
                    (a[10], -dy)
                } else {
                    (-dx, a[10])
                };
                self.curve_to([a[0], a[1], a[2], a[3], a[4], a[5]]);
                self.curve_to([a[6], a[7], a[8], a[9], dx6, dy6]);
            }
            // Operators that only take or leave operands we do not need.
            _ => self.stack.clear(),
        }
        Some(())
    }
}

/// Approximates a cubic Bézier with quadratic pieces, each within about a
/// tenth of a unit of the cubic.
pub(super) fn cubic_as_quads(p0: Pt, c1: Pt, c2: Pt, p3: Pt, sink: &mut dyn OutlineSink) {
    // Error of the single-quad approximation: |p3 - 3c2 + 3c1 - p0| * √3/36,
    // which falls as 1/n³ when the curve is cut in n pieces.
    let ex = p3.0 - 3.0 * c2.0 + 3.0 * c1.0 - p0.0;
    let ey = p3.1 - 3.0 * c2.1 + 3.0 * c1.1 - p0.1;
    let err = (ex * ex + ey * ey).sqrt() * 0.048_112_52;
    let mut n = 1usize;
    while n < 16 && err / (n * n * n) as f32 > 0.1 {
        n += 1;
    }
    let at = |t: f32| -> (Pt, Pt) {
        // Point and derivative of the cubic at t.
        let u = 1.0 - t;
        let p = (
            u * u * u * p0.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p3.1,
        );
        let d = (
            3.0 * (u * u * (c1.0 - p0.0) + 2.0 * u * t * (c2.0 - c1.0) + t * t * (p3.0 - c2.0)),
            3.0 * (u * u * (c1.1 - p0.1) + 2.0 * u * t * (c2.1 - c1.1) + t * t * (p3.1 - c2.1)),
        );
        (p, d)
    };
    let (mut a, mut da) = at(0.0);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let (b, db) = if i == n { (p3, at(1.0).1) } else { at(t) };
        // The piece's own control points, then the usual quad fit
        // (3(c1 + c2) - p0 - p3) / 4.
        let h = 1.0 / (3.0 * n as f32);
        let q1 = (a.0 + da.0 * h, a.1 + da.1 * h);
        let q2 = (b.0 - db.0 * h, b.1 - db.1 * h);
        let c = (
            (3.0 * (q1.0 + q2.0) - a.0 - b.0) / 4.0,
            (3.0 * (q1.1 + q2.1) - a.1 - b.1) / 4.0,
        );
        sink.quad_to(c, b);
        (a, da) = (b, db);
    }
}

#[cfg(test)]
pub(super) mod tests {
    /// A one-glyph-plus-notdef CFF table. Glyph 1 is a 100..600 square
    /// drawn with rlineto, then a curve through a local subroutine and a
    /// global one, with hints and a hintmask; glyph 2 is a seac-free
    /// hvcurveto circle-ish shape.
    pub fn tiny_cff() -> Vec<u8> {
        build(None)
    }

    /// Operand as 28 (int16), so sizes stay fixed.
    fn n(v: i16) -> Vec<u8> {
        let b = v.to_be_bytes();
        vec![28, b[0], b[1]]
    }

    /// `tiny_cff`, or a CFF with the given glyphs and local subroutines.
    fn build(custom: Option<(Vec<Vec<u8>>, Vec<Vec<u8>>)>) -> Vec<u8> {
        fn index(items: &[Vec<u8>]) -> Vec<u8> {
            let mut out = (items.len() as u16).to_be_bytes().to_vec();
            if items.is_empty() {
                return out;
            }
            out.push(2);
            let mut off = 1u16;
            out.extend_from_slice(&off.to_be_bytes());
            for it in items {
                off += it.len() as u16;
                out.extend_from_slice(&off.to_be_bytes());
            }
            for it in items {
                out.extend_from_slice(it);
            }
            out
        }
        let cat = |parts: &[Vec<u8>]| parts.concat();
        let notdef = vec![14u8];
        // width 700, hstem 0 600, hintmask (1 byte), 100 0 rmoveto,
        // 0 600 rlineto, 500 0 rlineto, -12 callsubr (local 95 = bias 107-12),
        // then a global subr with the last side, endchar.
        let g1 = cat(&[
            n(700),
            n(0),
            n(600),
            vec![1],
            vec![19, 0x80],
            n(100),
            n(0),
            vec![21],
            n(0),
            n(600),
            n(500),
            n(0),
            vec![5],
            n(-107),
            vec![10],
            n(-107),
            vec![29],
            vec![14],
        ]);
        let local0 = cat(&[n(0), n(-600), vec![5, 11]]); // down the right side
        let global0 = cat(&[n(-500), n(0), vec![5, 11]]); // back along the bottom
                                                          // Glyph 2: 50 300 rmoveto, hvcurveto 4 args + vhcurveto 4 args.
        let g2 = cat(&[
            n(50),
            n(300),
            vec![21],
            n(0),
            n(100),
            n(100),
            n(100),
            vec![31],
            n(100),
            n(100),
            n(-100),
            n(0),
            vec![30],
            vec![14],
        ]);
        let (glyphs, locals) = custom.unwrap_or((vec![notdef, g1, g2], vec![local0]));
        let charstrings = index(&glyphs);
        let subrs = index(&locals);
        let gsubrs = index(&[global0]);
        // Layout: header(4) names top strings gsubrs | charstrings | private | subrs
        let names = index(&[b"Tiny".to_vec()]);
        let strings = index(&[]);
        let top_len = |cs: usize, priv_size: usize, priv_off: usize| {
            let mut d = Vec::new();
            d.extend(n(cs as i16));
            d.push(17);
            d.extend(n(priv_size as i16));
            d.extend(n(priv_off as i16));
            d.push(18);
            d
        };
        let probe = index(&[top_len(0, 0, 0)]);
        let head_len = 4 + names.len() + probe.len() + strings.len() + gsubrs.len();
        let cs_off = head_len;
        let priv_off = cs_off + charstrings.len();
        let mut private = Vec::new();
        private.extend(n(4)); // Subrs right after the 4-byte Private DICT
        private.push(19);
        let top = index(&[top_len(cs_off, private.len(), priv_off)]);
        let mut out = vec![1, 0, 4, 2];
        out.extend(names);
        out.extend(top);
        out.extend(strings);
        out.extend(gsubrs);
        out.extend(charstrings);
        out.extend(private);
        out.extend(subrs);
        out
    }

    struct Count(usize);
    impl super::OutlineSink for Count {
        fn move_to(&mut self, _: super::Pt) {
            self.0 += 1;
        }
        fn line_to(&mut self, _: super::Pt) {
            self.0 += 1;
        }
        fn quad_to(&mut self, _: super::Pt, _: super::Pt) {
            self.0 += 1;
        }
        fn close(&mut self) {}
    }

    const ID: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

    /// Subroutines that each call the next one 30 times (30^9 calls) stop
    /// on the per-glyph budget, quickly and with a bounded outline.
    #[test]
    fn appels_en_eventail_bornes() {
        let mut locals = Vec::new();
        for i in 0..9i16 {
            let mut s = Vec::new();
            for _ in 0..30 {
                s.extend(n(i + 1 - 107));
                s.push(10);
            }
            s.extend(n(1));
            s.extend(n(0));
            s.push(5); // a line each time, so the sink sees the work
            s.push(11);
            locals.push(s);
        }
        locals.push(vec![11]);
        let mut glyph = n(0);
        glyph.extend(n(0));
        glyph.push(21);
        glyph.extend(n(-107));
        glyph.extend([10, 14]);
        let data = build(Some((vec![vec![14], glyph], locals)));
        let cff = super::Cff::parse(&data, 0).expect("cff");
        let t = std::time::Instant::now();
        let mut c = Count(0);
        assert!(cff.outline(&data, 1, &ID, &mut c).is_none());
        assert!(c.0 < 300_000, "{}", c.0);
        assert!(t.elapsed() < std::time::Duration::from_secs(2));
    }

    /// `dup` respects the operand stack limit.
    #[test]
    fn dup_borne() {
        let mut glyph = n(1);
        for _ in 0..600 {
            glyph.extend([12, 27]);
        }
        glyph.push(14);
        let data = build(Some((vec![vec![14], glyph], vec![vec![11]])));
        let cff = super::Cff::parse(&data, 0).expect("cff");
        assert!(cff.outline(&data, 1, &ID, &mut Count(0)).is_none());
        assert!(cff.outline(&data, 0, &ID, &mut Count(0)).is_some());
    }
}
