//! Encodeurs maison BMP, JPEG, GIF et TIFF (#3457), écrits d'après les
//! spécifications publiques : UIT-T T.81 (JPEG de base, tables
//! optimisées de l'annexe K.2, tables de quantification de l'annexe K.1,
//! JFIF 1.02), GIF89a, TIFF 6.0 (sans compression) et la structure BMP
//! décrite par Learn (BITMAPINFOHEADER, BITMAPV5HEADER).
//!
//! Les pixels arrivent en RVBA 8 bits non prémultiplié, ou en index de
//! palette serrés au bit près (premier pixel dans les bits de poids fort),
//! avec la palette en WICColor 0xAARRGGBB.

use super::jpeg::ZIGZAG;

/// Pixels d'une image à encoder.
pub enum Pixels<'a> {
    Rgba(&'a [u8]),
    Indexed {
        bits: u8,
        data: &'a [u8],
        palette: &'a [u32],
    },
}

/// Octets d'une ligne de `w` pixels sur `bits` bits.
fn packed_row(w: u32, bits: u8) -> usize {
    (w as usize * bits as usize).div_ceil(8)
}

/// Index de chaque pixel, un octet par pixel.
fn unpack(w: u32, h: u32, bits: u8, data: &[u8]) -> Vec<u8> {
    let row = packed_row(w, bits);
    let mask = ((1u16 << bits) - 1) as u8;
    let mut out = Vec::with_capacity(w as usize * h as usize);
    for y in 0..h as usize {
        let line = data.get(y * row..(y + 1) * row).unwrap_or(&[]);
        for x in 0..w as usize {
            let bit = x * bits as usize;
            let b = line.get(bit / 8).copied().unwrap_or(0);
            out.push((b >> (8 - bits as usize - bit % 8)) & mask);
        }
    }
    out
}

fn color_rgba(c: u32) -> [u8; 4] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, (c >> 24) as u8]
}

/// RVBA de n'importe quelle image.
fn to_rgba(w: u32, h: u32, px: &Pixels) -> Vec<u8> {
    match px {
        Pixels::Rgba(d) => d.to_vec(),
        Pixels::Indexed {
            bits,
            data,
            palette,
        } => unpack(w, h, *bits, data)
            .into_iter()
            .flat_map(|i| color_rgba(palette.get(i as usize).copied().unwrap_or(0xFF00_0000)))
            .collect(),
    }
}

fn le16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn le32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn be16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_be_bytes());
}

// --- BMP ------------------------------------------------------------------------

/// BMP : index 1, 4 ou 8 bits avec palette ; sinon 24 bits BGR, ou 32 bits
/// BGRA en BITMAPV5HEADER (masques BI_BITFIELDS) si un pixel n'est pas
/// opaque. Lignes de bas en haut, alignées sur 4 octets.
pub fn bmp(w: u32, h: u32, dpi: (f64, f64), px: &Pixels) -> Vec<u8> {
    let ppm = |d: f64| (d.max(1.0) / 0.0254).round() as u32;
    let (bits, palette, rows): (u16, Vec<u32>, Vec<Vec<u8>>) = match px {
        Pixels::Indexed {
            bits: b @ (1 | 4 | 8),
            data,
            palette,
        } => {
            let row = packed_row(w, *b);
            let rows = (0..h as usize)
                .map(|y| data.get(y * row..(y + 1) * row).unwrap_or(&[]).to_vec())
                .collect();
            (*b as u16, palette.to_vec(), rows)
        }
        _ => {
            let rgba = to_rgba(w, h, px);
            let alpha = rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 255);
            let rows = rgba
                .chunks_exact(w as usize * 4)
                .map(|l| {
                    l.as_chunks::<4>()
                        .0
                        .iter()
                        .flat_map(|p| {
                            if alpha {
                                vec![p[2], p[1], p[0], p[3]]
                            } else {
                                vec![p[2], p[1], p[0]]
                            }
                        })
                        .collect()
                })
                .collect();
            (if alpha { 32 } else { 24 }, Vec::new(), rows)
        }
    };
    let header = if bits == 32 { 124u32 } else { 40 };
    let stride = (w as usize * bits as usize).div_ceil(32) * 4;
    let ncolors = palette.len().min(1 << bits.min(8));
    let off = 14 + header + ncolors as u32 * 4;
    let size = off + (stride * h as usize) as u32;
    let mut v = Vec::with_capacity(size as usize);
    v.extend_from_slice(b"BM");
    le32(&mut v, size);
    le32(&mut v, 0);
    le32(&mut v, off);
    le32(&mut v, header);
    le32(&mut v, w);
    le32(&mut v, h); // positif : de bas en haut
    le16(&mut v, 1);
    le16(&mut v, bits);
    le32(&mut v, if bits == 32 { 3 } else { 0 }); // BI_BITFIELDS / BI_RGB
    le32(&mut v, (stride * h as usize) as u32);
    le32(&mut v, ppm(dpi.0));
    le32(&mut v, ppm(dpi.1));
    le32(&mut v, ncolors as u32);
    le32(&mut v, 0);
    if bits == 32 {
        // BITMAPV5HEADER : masques R, G, B, A, espace sRGB, puis
        // CIEXYZTRIPLE, gammas, intention, profil (inutilisés).
        for m in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
            le32(&mut v, m);
        }
        le32(&mut v, 0x7352_4742); // LCS_sRGB « sRGB »
        v.resize(v.len() + 36 + 12, 0);
        le32(&mut v, 4); // LCS_GM_IMAGES
        le32(&mut v, 0);
        le32(&mut v, 0);
        le32(&mut v, 0);
    }
    for &c in &palette[..ncolors] {
        let [r, g, b, _] = color_rgba(c);
        v.extend_from_slice(&[b, g, r, 0]);
    }
    for row in rows.iter().rev() {
        let start = v.len();
        v.extend_from_slice(row);
        v.resize(start + stride, 0);
    }
    v
}

// --- JPEG -----------------------------------------------------------------------

/// Tables de quantification de l'annexe K.1 (ordre naturel).
const QUANT_LUMA: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const QUANT_CHROMA: [u16; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

/// Table mise à l'échelle d'une qualité 1 à 100 (50 = table de l'annexe).
fn scaled_quant(base: &[u16; 64], quality: u32) -> [u16; 64] {
    let q = quality.clamp(1, 100);
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let mut t = [0u16; 64];
    for (o, &b) in t.iter_mut().zip(base) {
        *o = ((b as u32 * scale + 50) / 100).clamp(1, 255) as u16;
    }
    t
}

/// Sous-échantillonnage de la chrominance (facteurs de la luminance).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Subsampling {
    S420,
    S422,
    S444,
    S440,
}

impl Subsampling {
    fn factors(self) -> (usize, usize) {
        match self {
            Subsampling::S420 => (2, 2),
            Subsampling::S422 => (2, 1),
            Subsampling::S444 => (1, 1),
            Subsampling::S440 => (1, 2),
        }
    }
}

/// Table de Huffman : nombre de codes par longueur (1 à 16), symboles,
/// et code de chaque symbole (code, longueur).
struct HuffTable {
    bits: [u8; 16],
    vals: Vec<u8>,
    codes: [(u16, u8); 256],
}

/// Table optimale pour des fréquences de symboles (annexe K.2 : longueurs
/// de code, limitées à 16 bits, avec un symbole réservé qui empêche un
/// code fait uniquement de 1).
fn optimal_table(counts: &[u32; 256]) -> HuffTable {
    let mut freq = [0u64; 257];
    for (f, &c) in freq.iter_mut().zip(counts) {
        *f = c as u64;
    }
    freq[256] = 1;
    let mut size = [0usize; 257];
    let mut others = [usize::MAX; 257];
    loop {
        // v1 : plus petite fréquence non nulle ; v2 : la suivante.
        let mut v1 = usize::MAX;
        for i in 0..257 {
            if freq[i] > 0 && (v1 == usize::MAX || freq[i] <= freq[v1]) {
                v1 = i;
            }
        }
        let mut v2 = usize::MAX;
        for i in 0..257 {
            if i != v1 && freq[i] > 0 && (v2 == usize::MAX || freq[i] <= freq[v2]) {
                v2 = i;
            }
        }
        if v2 == usize::MAX {
            break;
        }
        freq[v1] += freq[v2];
        freq[v2] = 0;
        let mut i = v1;
        size[i] += 1;
        while others[i] != usize::MAX {
            i = others[i];
            size[i] += 1;
        }
        others[i] = v2;
        let mut i = v2;
        size[i] += 1;
        while others[i] != usize::MAX {
            i = others[i];
            size[i] += 1;
        }
    }
    let mut bits = [0u32; 64];
    for &s in &size {
        if s > 0 {
            bits[s] += 1;
        }
    }
    // Ramène les codes plus longs que 16 bits (annexe K.3).
    let mut i = 63;
    while i > 16 {
        while bits[i] > 0 {
            let mut j = i - 2;
            while bits[j] == 0 {
                j -= 1;
            }
            bits[i] -= 2;
            bits[i - 1] += 1;
            bits[j + 1] += 2;
            bits[j] -= 1;
        }
        i -= 1;
    }
    // Retire le symbole réservé (le code le plus long).
    let Some(i) = (1..=16).rev().find(|&i| bits[i] > 0) else {
        // Table inutilisée : aucun symbole.
        return HuffTable {
            bits: [0; 16],
            vals: Vec::new(),
            codes: [(0, 0); 256],
        };
    };
    bits[i] -= 1;
    // Symboles par longueur de code croissante.
    let mut order: Vec<usize> = (0..256).filter(|&s| size[s] > 0).collect();
    order.sort_by_key(|&s| (size[s], s));
    let total: u32 = bits[1..=16].iter().sum();
    let vals: Vec<u8> = order
        .iter()
        .take(total as usize)
        .map(|&s| s as u8)
        .collect();
    let mut out = HuffTable {
        bits: [0; 16],
        vals,
        codes: [(0, 0); 256],
    };
    for (dst, &n) in out.bits.iter_mut().zip(&bits[1..=16]) {
        *dst = n as u8;
    }
    // Codes canoniques.
    let mut code = 0u16;
    let mut k = 0;
    for l in 1..=16u8 {
        for _ in 0..out.bits[l as usize - 1] {
            out.codes[out.vals[k] as usize] = (code, l);
            code += 1;
            k += 1;
        }
        code <<= 1;
    }
    out
}

/// Bits du flux entropique, octets 0xFF suivis de 0x00.
struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl BitWriter {
    fn put(&mut self, code: u32, len: u32) {
        if len == 0 {
            return;
        }
        self.acc = (self.acc << len) | (code & ((1 << len) - 1));
        self.n += len;
        while self.n >= 8 {
            let b = (self.acc >> (self.n - 8)) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0);
            }
            self.n -= 8;
        }
        self.acc &= (1 << self.n) - 1;
    }
    fn flush(&mut self) {
        if self.n > 0 {
            let pad = 8 - self.n;
            self.put((1 << pad) - 1, pad);
        }
    }
}

/// Catégorie (nombre de bits) d'une valeur et ses bits complémentés.
fn category(v: i32) -> (u32, u32) {
    let a = v.unsigned_abs();
    let n = 32 - a.leading_zeros();
    let bits = if v < 0 { (v - 1) as u32 } else { v as u32 };
    (n, bits & ((1u32 << n) - 1))
}

/// Transformée en cosinus discrète directe d'un bloc 8×8 (T.81 A.3.3),
/// puis quantification ; coefficients dans l'ordre naturel.
fn fdct_quant(block: &[f32; 64], q: &[u16; 64], cos: &[[f32; 8]; 8]) -> [i32; 64] {
    let mut tmp = [0f32; 64];
    for y in 0..8 {
        for u in 0..8 {
            let mut s = 0.0;
            for x in 0..8 {
                s += block[y * 8 + x] * cos[u][x];
            }
            tmp[y * 8 + u] = s;
        }
    }
    let mut out = [0i32; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut s = 0.0;
            for y in 0..8 {
                s += tmp[y * 8 + u] * cos[v][y];
            }
            let cu = if u == 0 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.0
            };
            let cv = if v == 0 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.0
            };
            let f = 0.25 * cu * cv * s;
            out[v * 8 + u] = (f / q[v * 8 + u] as f32).round() as i32;
        }
    }
    out
}

/// Symboles (et bits complémentaires) d'un bloc quantifié, en zigzag.
fn block_symbols(coef: &[i32; 64], pred: &mut i32, out: &mut Vec<(bool, u8, u32, u32)>) {
    let diff = coef[0] - *pred;
    *pred = coef[0];
    let (n, b) = category(diff);
    out.push((true, n as u8, b, n));
    let mut run = 0u8;
    for &z in &ZIGZAG[1..] {
        let c = coef[z];
        if c == 0 {
            run += 1;
            continue;
        }
        while run >= 16 {
            out.push((false, 0xF0, 0, 0));
            run -= 16;
        }
        let (n, b) = category(c);
        out.push((false, (run << 4) | n as u8, b, n));
        run = 0;
    }
    if run > 0 {
        out.push((false, 0x00, 0, 0));
    }
}

/// JPEG de base (SOF0) en JFIF : YCbCr avec le sous-échantillonnage
/// demandé, ou une seule composante si `gray`. L'alpha est ignoré, comme
/// l'encodeur JPEG de WIC qui n'écrit que du BGR 24 bits ou du gris.
/// `quality` va de 1 à 100.
pub fn jpeg(
    w: u32,
    h: u32,
    dpi: (f64, f64),
    px: &Pixels,
    quality: u32,
    sub: Subsampling,
    gray: bool,
) -> Vec<u8> {
    let rgba = to_rgba(w, h, px);
    let (w_, h_) = (w as usize, h as usize);
    let ncomp = if gray { 1 } else { 3 };
    let (hs, vs) = if gray { (1, 1) } else { sub.factors() };
    // Plans Y, Cb, Cr en pleine résolution (T.81/JFIF : BT.601 plein).
    let mut planes = vec![vec![0f32; w_ * h_]; ncomp];
    for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        planes[0][i] = 0.299 * r + 0.587 * g + 0.114 * b;
        if !gray {
            planes[1][i] = -0.168_736 * r - 0.331_264 * g + 0.5 * b + 128.0;
            planes[2][i] = 0.5 * r - 0.418_688 * g - 0.081_312 * b + 128.0;
        }
    }
    let qt = [
        scaled_quant(&QUANT_LUMA, quality),
        scaled_quant(&QUANT_CHROMA, quality),
    ];
    let mut cos = [[0f32; 8]; 8];
    for (u, row) in cos.iter_mut().enumerate() {
        for (x, c) in row.iter_mut().enumerate() {
            *c = (((2 * x + 1) * u) as f32 * std::f32::consts::PI / 16.0).cos();
        }
    }
    let (mcu_w, mcu_h) = (8 * hs, 8 * vs);
    let (mx, my) = (w_.div_ceil(mcu_w), h_.div_ceil(mcu_h));
    // Valeur d'un plan, bords répétés ; chrominance moyennée sur hs×vs.
    let sample = |c: usize, x: usize, y: usize| -> f32 {
        if c == 0 {
            planes[0][y.min(h_ - 1) * w_ + x.min(w_ - 1)]
        } else {
            let mut s = 0.0;
            for dy in 0..vs {
                for dx in 0..hs {
                    let (xx, yy) = ((x * hs + dx).min(w_ - 1), (y * vs + dy).min(h_ - 1));
                    s += planes[c][yy * w_ + xx];
                }
            }
            s / (hs * vs) as f32
        }
    };
    // Premier passage : symboles et fréquences.
    let mut syms: Vec<(bool, u8, u32, u32, usize)> = Vec::new();
    let mut freq = [[0u32; 256]; 4]; // DC luma, AC luma, DC chroma, AC chroma
    let mut pred = [0i32; 3];
    let mut tmp = Vec::new();
    for by in 0..my {
        for bx in 0..mx {
            for c in 0..ncomp {
                let (nh, nv) = if c == 0 { (hs, vs) } else { (1, 1) };
                for v in 0..nv {
                    for u in 0..nh {
                        let mut blk = [0f32; 64];
                        let (x0, y0) = ((bx * nh + u) * 8, (by * nv + v) * 8);
                        for y in 0..8 {
                            for x in 0..8 {
                                blk[y * 8 + x] = sample(c, x0 + x, y0 + y) - 128.0;
                            }
                        }
                        let coef = fdct_quant(&blk, &qt[(c > 0) as usize], &cos);
                        tmp.clear();
                        block_symbols(&coef, &mut pred[c], &mut tmp);
                        let t = if c == 0 { 0 } else { 2 };
                        for &(dc, s, b, n) in &tmp {
                            let table = t + (!dc) as usize;
                            freq[table][s as usize] += 1;
                            syms.push((dc, s, b, n, table));
                        }
                    }
                }
            }
        }
    }
    let tables: Vec<HuffTable> = freq.iter().map(optimal_table).collect();
    let mut bw = BitWriter {
        out: Vec::new(),
        acc: 0,
        n: 0,
    };
    for &(_, s, b, n, t) in &syms {
        let (code, len) = tables[t].codes[s as usize];
        bw.put(code as u32, len as u32);
        bw.put(b, n);
    }
    bw.flush();

    let mut v = vec![0xFF, 0xD8];
    // APP0 JFIF 1.02, densité en points par pouce.
    v.extend_from_slice(&[0xFF, 0xE0]);
    be16(&mut v, 16);
    v.extend_from_slice(b"JFIF\0");
    v.extend_from_slice(&[1, 2, 1]);
    be16(&mut v, dpi.0.round().clamp(1.0, 65535.0) as u16);
    be16(&mut v, dpi.1.round().clamp(1.0, 65535.0) as u16);
    v.extend_from_slice(&[0, 0]);
    // DQT.
    for (id, t) in qt.iter().enumerate().take(if gray { 1 } else { 2 }) {
        v.extend_from_slice(&[0xFF, 0xDB]);
        be16(&mut v, 67);
        v.push(id as u8);
        for &z in &ZIGZAG {
            v.push(t[z] as u8);
        }
    }
    // SOF0.
    v.extend_from_slice(&[0xFF, 0xC0]);
    be16(&mut v, 8 + 3 * ncomp as u16);
    v.push(8);
    be16(&mut v, h as u16);
    be16(&mut v, w as u16);
    v.push(ncomp as u8);
    for c in 0..ncomp {
        v.push(c as u8 + 1);
        v.push(if c == 0 { ((hs << 4) | vs) as u8 } else { 0x11 });
        v.push((c > 0) as u8);
    }
    // DHT : classe 0 (DC) / 1 (AC), table 0 (luma) / 1 (chroma).
    for (t, table) in tables.iter().enumerate().take(if gray { 2 } else { 4 }) {
        v.extend_from_slice(&[0xFF, 0xC4]);
        be16(&mut v, (2 + 1 + 16 + table.vals.len()) as u16);
        v.push((((t % 2) << 4) | (t / 2)) as u8);
        v.extend_from_slice(&table.bits);
        v.extend_from_slice(&table.vals);
    }
    // SOS.
    v.extend_from_slice(&[0xFF, 0xDA]);
    be16(&mut v, 6 + 2 * ncomp as u16);
    v.push(ncomp as u8);
    for c in 0..ncomp {
        v.push(c as u8 + 1);
        v.push(if c == 0 { 0x00 } else { 0x11 });
    }
    v.extend_from_slice(&[0, 63, 0]);
    v.extend_from_slice(&bw.out);
    v.extend_from_slice(&[0xFF, 0xD9]);
    v
}

// --- GIF ------------------------------------------------------------------------

/// Palette d'au plus 256 couleurs pour une image RVBA : ses couleurs
/// exactes s'il y en a assez peu, sinon un cube 6×7×6 ; une entrée
/// transparente s'ajoute si un pixel a un alpha inférieur à 128.
fn quantize(rgba: &[u8]) -> (Vec<u32>, Vec<u8>) {
    let transparent = rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 128);
    let limit = if transparent { 255 } else { 256 };
    let mut exact: std::collections::HashMap<u32, u8> = std::collections::HashMap::new();
    let mut palette: Vec<u32> = Vec::new();
    if transparent {
        palette.push(0);
    }
    let key =
        |p: &[u8; 4]| 0xFF00_0000 | ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32;
    let mut fits = true;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128) {
        let k = key(p);
        if !exact.contains_key(&k) {
            if exact.len() == limit {
                fits = false;
                break;
            }
            exact.insert(k, palette.len() as u8);
            palette.push(k);
        }
    }
    if fits {
        let idx = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| if p[3] < 128 { 0 } else { exact[&key(p)] })
            .collect();
        return (palette, idx);
    }
    // Trop de couleurs : le cube remplace les couleurs exactes déjà vues.
    palette.truncate(transparent as usize);
    let base = palette.len() as u32;
    for r in 0..6u32 {
        for g in 0..7u32 {
            for b in 0..6u32 {
                palette.push(0xFF00_0000 | ((r * 51) << 16) | ((g * 255 / 6) << 8) | (b * 51));
            }
        }
    }
    let idx = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            if p[3] < 128 {
                return 0;
            }
            let r = (p[0] as u32 * 5 + 127) / 255;
            let g = (p[1] as u32 * 6 + 127) / 255;
            let b = (p[2] as u32 * 5 + 127) / 255;
            (base + (r * 7 + g) * 6 + b) as u8
        })
        .collect();
    (palette, idx)
}

/// Compression LZW du GIF (codes de longueur variable jusqu'à 12 bits,
/// bits de poids faible d'abord).
fn gif_lzw(indices: &[u8], min: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut acc, mut nacc) = (0u32, 0u32);
    let mut emit = |code: u16, size: u32, out: &mut Vec<u8>| {
        acc |= (code as u32) << nacc;
        nacc += size;
        while nacc >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            nacc -= 8;
        }
    };
    let clear = 1u16 << min;
    let eoi = clear + 1;
    let mut size = min as u32 + 1;
    let mut next = eoi + 1;
    let mut dict: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::new();
    emit(clear, size, &mut out);
    let Some((&first, rest)) = indices.split_first() else {
        emit(eoi, size, &mut out);
        if nacc > 0 {
            out.push(acc as u8);
        }
        return out;
    };
    let mut prefix = first as u16;
    for &k in rest {
        if let Some(&c) = dict.get(&(prefix, k)) {
            prefix = c;
            continue;
        }
        emit(prefix, size, &mut out);
        if next < 4096 {
            dict.insert((prefix, k), next);
            if next == 1 << size && size < 12 {
                size += 1;
            }
            next += 1;
        } else {
            emit(clear, size, &mut out);
            dict.clear();
            size = min as u32 + 1;
            next = eoi + 1;
        }
        prefix = k as u16;
    }
    emit(prefix, size, &mut out);
    emit(eoi, size, &mut out);
    if nacc > 0 {
        out.push(acc as u8);
    }
    out
}

/// GIF89a d'une seule image, palette globale ; l'index transparent est la
/// première couleur de la palette dont l'alpha est nul.
pub fn gif(w: u32, h: u32, px: &Pixels) -> Vec<u8> {
    let (palette, idx) = match px {
        Pixels::Indexed {
            bits,
            data,
            palette,
        } => (palette.to_vec(), unpack(w, h, *bits, data)),
        Pixels::Rgba(d) => quantize(d),
    };
    let mut palette = palette;
    palette.truncate(256);
    if palette.is_empty() {
        palette.push(0xFF00_0000);
    }
    let used = idx.iter().copied().max().unwrap_or(0) as usize + 1;
    let n = palette.len().max(used).max(2);
    let depth = (usize::BITS - (n - 1).leading_zeros()).max(1) as u8;
    let mut v = Vec::new();
    v.extend_from_slice(b"GIF89a");
    le16(&mut v, w as u16);
    le16(&mut v, h as u16);
    v.push(0x80 | ((depth - 1) << 4) | (depth - 1));
    v.push(0);
    v.push(0);
    for i in 0..(1usize << depth) {
        let [r, g, b, _] = color_rgba(palette.get(i).copied().unwrap_or(0xFF00_0000));
        v.extend_from_slice(&[r, g, b]);
    }
    if let Some(t) = palette.iter().position(|&c| c >> 24 == 0) {
        v.extend_from_slice(&[0x21, 0xF9, 4, 0x01, 0, 0, t as u8, 0]);
    }
    v.push(0x2C);
    le16(&mut v, 0);
    le16(&mut v, 0);
    le16(&mut v, w as u16);
    le16(&mut v, h as u16);
    v.push(0);
    let min = depth.max(2);
    v.push(min);
    for chunk in gif_lzw(&idx, min).chunks(255) {
        v.push(chunk.len() as u8);
        v.extend_from_slice(chunk);
    }
    v.push(0);
    v.push(0x3B);
    v
}

// --- TIFF -----------------------------------------------------------------------

/// TIFF 6.0 petit-boutiste, une bande sans compression : palette (1, 2, 4
/// ou 8 bits) si toutes ses couleurs sont opaques, sinon RVBA 8 bits avec
/// alpha non associé (ExtraSamples = 2), ou RVB si tout est opaque.
pub fn tiff(w: u32, h: u32, dpi: (f64, f64), px: &Pixels) -> Vec<u8> {
    enum Kind {
        Palette(u8, Vec<u32>),
        Rgb,
        Rgba,
    }
    let (kind, data): (Kind, Vec<u8>) = match px {
        Pixels::Indexed {
            bits,
            data,
            palette,
        } if palette.iter().all(|&c| c >> 24 == 0xFF) => {
            (Kind::Palette(*bits, palette.to_vec()), data.to_vec())
        }
        _ => {
            let rgba = to_rgba(w, h, px);
            if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
                let rgb = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[0], p[1], p[2]])
                    .collect();
                (Kind::Rgb, rgb)
            } else {
                (Kind::Rgba, rgba)
            }
        }
    };
    let mut v = Vec::new();
    v.extend_from_slice(b"II*\0");
    le32(&mut v, 8);
    // Données annexes après l'IFD : BitsPerSample, résolutions, ColorMap,
    // puis l'image.
    let mut tags: Vec<(u16, u16, u32, Vec<u8>)> = Vec::new(); // tag, type, count, valeur
    let short = |x: u16| x.to_le_bytes().to_vec();
    let long = |x: u32| x.to_le_bytes().to_vec();
    let (spp, bits) = match &kind {
        Kind::Palette(b, _) => (1u16, *b as u16),
        Kind::Rgb => (3, 8),
        Kind::Rgba => (4, 8),
    };
    tags.push((256, 4, 1, long(w)));
    tags.push((257, 4, 1, long(h)));
    tags.push((
        258,
        3,
        spp as u32,
        (0..spp).flat_map(|_| bits.to_le_bytes()).collect(),
    ));
    tags.push((259, 3, 1, short(1)));
    tags.push((
        262,
        3,
        1,
        short(if matches!(kind, Kind::Palette(..)) {
            3
        } else {
            2
        }),
    ));
    tags.push((273, 4, 1, long(0))); // StripOffsets, rempli plus bas
    tags.push((277, 3, 1, short(spp)));
    tags.push((278, 4, 1, long(h)));
    tags.push((279, 4, 1, long(data.len() as u32)));
    let rational = |d: f64| {
        let mut r = ((d.max(1.0) * 1000.0).round() as u32)
            .to_le_bytes()
            .to_vec();
        r.extend_from_slice(&1000u32.to_le_bytes());
        r
    };
    tags.push((282, 5, 1, rational(dpi.0)));
    tags.push((283, 5, 1, rational(dpi.1)));
    tags.push((284, 3, 1, short(1)));
    tags.push((296, 3, 1, short(2)));
    if let Kind::Palette(b, pal) = &kind {
        // ColorMap : 2^bits rouges, puis verts, puis bleus, sur 16 bits.
        let n = 1usize << b;
        let mut map = Vec::with_capacity(n * 6);
        for shift in [16, 8, 0] {
            for i in 0..n {
                let c = (pal.get(i).copied().unwrap_or(0) >> shift) as u8 as u16;
                map.extend_from_slice(&(c * 257).to_le_bytes());
            }
        }
        tags.push((320, 3, (n * 3) as u32, map));
    }
    if matches!(kind, Kind::Rgba) {
        tags.push((338, 3, 1, short(2)));
    }
    let ifd_len = 2 + tags.len() * 12 + 4;
    let mut extra_off = 8 + ifd_len;
    let mut extra = Vec::new();
    let mut entries = Vec::new();
    for (tag, ty, count, val) in &tags {
        let mut e = Vec::new();
        le16(&mut e, *tag);
        le16(&mut e, *ty);
        le32(&mut e, *count);
        if val.len() <= 4 {
            let mut x = val.clone();
            x.resize(4, 0);
            e.extend_from_slice(&x);
        } else {
            le32(&mut e, extra_off as u32);
            extra.extend_from_slice(val);
            if val.len() % 2 == 1 {
                extra.push(0);
            }
            extra_off = 8 + ifd_len + extra.len();
        }
        entries.push(e);
    }
    let strip = (8 + ifd_len + extra.len()) as u32;
    le16(&mut v, tags.len() as u16);
    for (i, e) in entries.iter_mut().enumerate() {
        if tags[i].0 == 273 {
            e[8..12].copy_from_slice(&strip.to_le_bytes());
        }
        v.extend_from_slice(e);
    }
    le32(&mut v, 0);
    v.extend_from_slice(&extra);
    v.extend_from_slice(&data);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dégradé RVBA w×h, opaque sauf si `alpha`.
    fn degrade(w: u32, h: u32, alpha: bool) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let a = if alpha && x < w / 2 { 0x40 } else { 255 };
                v.extend_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, 0x80, a]);
            }
        }
        v
    }

    fn decode(d: &[u8], ext: &str) -> super::super::Raster {
        super::super::decode_bytes(d, ext)
            .expect("décodage")
            .pages
            .remove(0)
            .into_raster()
    }

    #[test]
    fn bmp_24_32_et_indexe_relus_a_l_identique_3457() {
        for alpha in [false, true] {
            let px = degrade(13, 7, alpha);
            let d = bmp(13, 7, (96.0, 96.0), &Pixels::Rgba(&px));
            let r = decode(&d, "bmp");
            assert_eq!((r.w, r.h), (13, 7));
            assert_eq!(r.px, px, "alpha {alpha}");
        }
        let pal = [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF];
        let data: Vec<u8> = (0..5 * 3).map(|i| (i % 3) as u8).collect();
        let d = bmp(
            5,
            3,
            (96.0, 96.0),
            &Pixels::Indexed {
                bits: 8,
                data: &data,
                palette: &pal,
            },
        );
        assert_eq!(u16::from_le_bytes([d[28], d[29]]), 8);
        let r = decode(&d, "bmp");
        assert_eq!(r.get(1, 0), [0, 255, 0, 255]);
        assert_eq!(r.get(2, 2), [255, 0, 0, 255]);
        assert_eq!(r.get(4, 2), [0, 0, 255, 255]);
    }

    #[test]
    fn jpeg_relu_proche_de_l_original_3457() {
        let (w, h) = (37, 21);
        let px = degrade(w, h, false);
        for sub in [Subsampling::S420, Subsampling::S444, Subsampling::S422] {
            let d = jpeg(w, h, (96.0, 96.0), &Pixels::Rgba(&px), 90, sub, false);
            assert_eq!(&d[..2], &[0xFF, 0xD8]);
            let r = decode(&d, "jpg");
            assert_eq!((r.w, r.h), (w, h));
            let err: u64 =
                r.px.as_chunks::<4>()
                    .0
                    .iter()
                    .zip(px.as_chunks::<4>().0.iter())
                    .map(|(a, b)| {
                        (0..3)
                            .map(|i| (a[i] as i32 - b[i] as i32).unsigned_abs() as u64)
                            .sum::<u64>()
                    })
                    .sum();
            let moyenne = err as f64 / (w * h * 3) as f64;
            assert!(moyenne < 3.0, "{sub:?} : écart moyen {moyenne}");
        }
        // Gris : une composante.
        let d = jpeg(
            w,
            h,
            (96.0, 96.0),
            &Pixels::Rgba(&px),
            90,
            Subsampling::S420,
            true,
        );
        let sof = d.windows(2).position(|m| m == [0xFF, 0xC0]).unwrap();
        assert_eq!(d[sof + 9], 1);
        decode(&d, "jpg");
    }

    #[test]
    fn jpeg_qualite_change_la_taille_3457() {
        let px = degrade(64, 64, false);
        let petite = jpeg(
            64,
            64,
            (96.0, 96.0),
            &Pixels::Rgba(&px),
            10,
            Subsampling::S420,
            false,
        );
        let grande = jpeg(
            64,
            64,
            (96.0, 96.0),
            &Pixels::Rgba(&px),
            100,
            Subsampling::S420,
            false,
        );
        assert!(petite.len() < grande.len());
        decode(&petite, "jpg");
        decode(&grande, "jpg");
    }

    #[test]
    fn huffman_limite_a_16_bits_3457() {
        // Fréquences de Fibonacci : sans ajustement, codes de plus de 16 bits.
        let mut counts = [0u32; 256];
        let (mut a, mut b) = (1u32, 1u32);
        for c in counts.iter_mut().take(30) {
            *c = a;
            (a, b) = (b, a.saturating_add(b));
        }
        let t = optimal_table(&counts);
        assert_eq!(t.vals.len(), 30);
        assert!(t.codes.iter().all(|&(_, l)| l <= 16));
        // Kraft : la somme des 2^-l reste strictement sous 1.
        let kraft: f64 = (1..=16)
            .map(|l| t.bits[l - 1] as f64 / (1u64 << l) as f64)
            .sum();
        assert!(kraft < 1.0);
    }

    #[test]
    fn gif_indexe_et_rvba_relus_a_l_identique_3457() {
        let pal = [0x00FF_FFFF, 0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF];
        let (w, h) = (300u32, 200u32);
        let data: Vec<u8> = (0..w * h).map(|i| ((i * 7 / 3) % 4) as u8).collect();
        let d = gif(
            w,
            h,
            &Pixels::Indexed {
                bits: 8,
                data: &data,
                palette: &pal,
            },
        );
        let r = decode(&d, "gif");
        for (i, &k) in data.iter().enumerate() {
            let want = if k == 0 { 0 } else { 255 };
            assert_eq!(r.px[i * 4 + 3], want, "pixel {i}");
        }
        assert_eq!(r.get(1, 0)[..3], color_rgba(pal[data[1] as usize])[..3]);
        // RVBA à plus de 256 couleurs : beaucoup de codes, plusieurs Clear.
        let px = degrade(256, 256, false);
        let d = gif(256, 256, &Pixels::Rgba(&px));
        let r = decode(&d, "gif");
        assert_eq!((r.w, r.h), (256, 256));
        for (n, (a, b)) in
            r.px.as_chunks::<4>()
                .0
                .iter()
                .zip(px.as_chunks::<4>().0.iter())
                .enumerate()
        {
            for i in 0..3 {
                assert!(
                    (a[i] as i32 - b[i] as i32).abs() <= 26,
                    "pixel {n} : {a:?} / {b:?}"
                );
            }
        }
    }

    #[test]
    fn tiff_rvb_rvba_et_palette_relus_a_l_identique_3457() {
        for alpha in [false, true] {
            let px = degrade(11, 6, alpha);
            let d = tiff(11, 6, (96.0, 96.0), &Pixels::Rgba(&px));
            let r = decode(&d, "tif");
            assert_eq!(r.px, px, "alpha {alpha}");
        }
        let pal = [0xFF10_2030, 0xFFA0_B0C0];
        let data = [0b1010_0000u8, 0b0110_0000];
        let d = tiff(
            3,
            2,
            (72.0, 72.0),
            &Pixels::Indexed {
                bits: 1,
                data: &data,
                palette: &pal,
            },
        );
        let r = decode(&d, "tif");
        assert_eq!(r.get(0, 0), [0xA0, 0xB0, 0xC0, 255]);
        assert_eq!(r.get(1, 0), [0x10, 0x20, 0x30, 255]);
        assert_eq!(r.get(1, 1), [0xA0, 0xB0, 0xC0, 255]);
    }
}
