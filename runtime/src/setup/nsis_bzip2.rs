//! Décodeur bzip2 des installateurs NSIS (`SetCompressor bzip2`, #1203).
//!
//! NSIS écrit une variante allégée du format bzip2 : pas d'en-tête « BZh »,
//! chaque bloc commence par un seul octet 0x31 au lieu des six octets
//! 0x314159265359, sans CRC ni bit de « randomisation », et le flux finit par
//! un octet 0x17. Le corps d'un bloc est celui du format bzip2 publié
//! (tables de Huffman, MTF, Burrows-Wheeler inverse, puis répétitions de
//! quatre octets suivies d'un compteur). Cette description vient de
//! l'observation des installateurs fabriqués par makensis 3 (paquet nsis
//! d'Ubuntu) et de la description publique du format bzip2 ; aucun code de
//! bzip2 ni de NSIS n'a été repris.

use std::io::{self, Read};

/// Plus grand bloc accepté : bzip2 s'arrête à 900 000 octets avant le
/// dernier passage ; on laisse de la marge sans accepter n'importe quoi.
const MAX_BLOCK: usize = 1_000_000;
const BLOCK_MARK: u32 = 0x31;
const END_MARK: u32 = 0x17;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("bzip2 : {what}"))
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> io::Result<u32> {
        let byte = *self
            .data
            .get(self.pos / 8)
            .ok_or_else(|| bad("flux tronqué"))?;
        let b = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        Ok(b as u32)
    }
    fn get(&mut self, n: u32) -> io::Result<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Ok(v)
    }
}

/// Table de Huffman canonique d'un groupe : pour chaque longueur, le premier
/// code, sa place dans `symbols` et le nombre de codes.
struct Huffman {
    first_code: [u32; 21],
    first_index: [u32; 21],
    count: [u32; 21],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> io::Result<Self> {
        let mut count = [0u32; 21];
        for &l in lengths {
            count[l as usize] += 1;
        }
        let mut symbols = Vec::with_capacity(lengths.len());
        for len in 1..=20u8 {
            for (s, &l) in lengths.iter().enumerate() {
                if l == len {
                    symbols.push(s as u16);
                }
            }
        }
        let (mut first_code, mut first_index) = ([0u32; 21], [0u32; 21]);
        let (mut code, mut index) = (0u32, 0u32);
        for len in 1..=20 {
            first_code[len] = code;
            first_index[len] = index;
            code += count[len];
            index += count[len];
            if code > 1 << len {
                return Err(bad("table de Huffman invalide"));
            }
            code <<= 1;
        }
        Ok(Huffman {
            first_code,
            first_index,
            count,
            symbols,
        })
    }
    fn decode(&self, bits: &mut Bits) -> io::Result<u16> {
        let mut code = 0u32;
        for len in 1..=20 {
            code = (code << 1) | bits.bit()?;
            let offset = code.wrapping_sub(self.first_code[len]);
            if code >= self.first_code[len] && offset < self.count[len] {
                return Ok(self.symbols[(self.first_index[len] + offset) as usize]);
            }
        }
        Err(bad("code de Huffman inconnu"))
    }
}

/// Décode le corps d'un bloc (après son octet 0x31) et rend ses octets.
fn block(bits: &mut Bits) -> io::Result<Vec<u8>> {
    let orig_ptr = bits.get(24)? as usize;
    // Octets présents : 16 groupes de 16.
    let used16 = bits.get(16)?;
    let mut seq: Vec<u8> = Vec::new();
    for i in 0..16 {
        if used16 & (0x8000 >> i) != 0 {
            let used = bits.get(16)?;
            for j in 0..16 {
                if used & (0x8000 >> j) != 0 {
                    seq.push((i * 16 + j) as u8);
                }
            }
        }
    }
    if seq.is_empty() {
        return Err(bad("bloc sans octet"));
    }
    let alpha = seq.len() + 2;
    let groups = bits.get(3)? as usize;
    if !(2..=6).contains(&groups) {
        return Err(bad("nombre de tables invalide"));
    }
    let selectors_n = bits.get(15)? as usize;
    if selectors_n == 0 {
        return Err(bad("aucun sélecteur"));
    }
    let mut mtf_groups: Vec<u8> = (0..groups as u8).collect();
    let mut selectors = Vec::with_capacity(selectors_n);
    for _ in 0..selectors_n {
        let mut j = 0;
        while bits.bit()? == 1 {
            j += 1;
            if j >= groups {
                return Err(bad("sélecteur invalide"));
            }
        }
        let g = mtf_groups.remove(j);
        mtf_groups.insert(0, g);
        selectors.push(g);
    }
    let mut tables = Vec::with_capacity(groups);
    for _ in 0..groups {
        let mut len = bits.get(5)? as i32;
        let mut lengths = vec![0u8; alpha];
        for l in lengths.iter_mut() {
            loop {
                if !(1..=20).contains(&len) {
                    return Err(bad("longueur de code invalide"));
                }
                if bits.bit()? == 0 {
                    break;
                }
                len += if bits.bit()? == 0 { 1 } else { -1 };
            }
            *l = len as u8;
        }
        tables.push(Huffman::new(&lengths)?);
    }

    // Symboles, puis MTF et séries RUNA/RUNB.
    let end_of_block = (alpha - 1) as u16;
    let mut mtf: Vec<u8> = (0..=255u8).collect();
    let mut out: Vec<u8> = Vec::new();
    let (mut run, mut weight) = (0usize, 1usize);
    let mut decoded = 0usize;
    loop {
        let group = *selectors
            .get(decoded / 50)
            .ok_or_else(|| bad("sélecteurs épuisés"))?;
        let sym = tables[group as usize].decode(bits)?;
        decoded += 1;
        if sym <= 1 {
            run += weight << sym;
            weight <<= 1;
            if run > MAX_BLOCK {
                return Err(bad("bloc trop long"));
            }
            continue;
        }
        if run > 0 {
            let b = seq[mtf[0] as usize];
            out.extend(std::iter::repeat_n(b, run));
            run = 0;
            weight = 1;
        }
        if sym == end_of_block {
            break;
        }
        let n = (sym - 1) as usize;
        if n >= seq.len() {
            return Err(bad("symbole hors de la table"));
        }
        let v = mtf.remove(n);
        mtf.insert(0, v);
        out.push(seq[v as usize]);
        if out.len() > MAX_BLOCK {
            return Err(bad("bloc trop long"));
        }
    }
    if orig_ptr >= out.len().max(1) {
        return Err(bad("pointeur d'origine hors du bloc"));
    }

    // Burrows-Wheeler inverse.
    let mut start = [0u32; 256];
    for &b in &out {
        start[b as usize] += 1;
    }
    let mut sum = 0u32;
    for s in start.iter_mut() {
        let c = *s;
        *s = sum;
        sum += c;
    }
    let mut t = vec![0u32; out.len()];
    for (i, &b) in out.iter().enumerate() {
        let at = start[b as usize] as usize;
        t[at] |= (i as u32) << 8;
        start[b as usize] += 1;
    }
    for (i, &b) in out.iter().enumerate() {
        t[i] |= b as u32;
    }
    let mut bwt = Vec::with_capacity(out.len());
    let mut pos = (t[orig_ptr] >> 8) as usize;
    for _ in 0..out.len() {
        let v = t[pos];
        bwt.push(v as u8);
        pos = (v >> 8) as usize;
    }

    // Quatre octets identiques sont suivis du nombre de répétitions en plus.
    let mut plain = Vec::with_capacity(bwt.len());
    let mut i = 0;
    while i < bwt.len() {
        let b = bwt[i];
        let mut same = 1;
        while same < 4 && i + same < bwt.len() && bwt[i + same] == b {
            same += 1;
        }
        plain.extend(std::iter::repeat_n(b, same));
        i += same;
        if same == 4 {
            if let Some(&extra) = bwt.get(i) {
                plain.extend(std::iter::repeat_n(b, extra as usize));
                i += 1;
            }
        }
    }
    Ok(plain)
}

/// Lecteur d'un flux bzip2 NSIS : décode un bloc à la fois.
pub struct Bzip2Reader<'a> {
    bits: Bits<'a>,
    buf: Vec<u8>,
    at: usize,
    done: bool,
}

impl<'a> Bzip2Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Bzip2Reader {
            bits: Bits { data, pos: 0 },
            buf: Vec::new(),
            at: 0,
            done: false,
        }
    }
}

impl Read for Bzip2Reader<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        while self.at == self.buf.len() {
            if self.done || out.is_empty() {
                return Ok(0);
            }
            match self.bits.get(8)? {
                BLOCK_MARK => {
                    self.buf = block(&mut self.bits)?;
                    self.at = 0;
                }
                END_MARK => self.done = true,
                _ => return Err(bad("marque de bloc inconnue")),
            }
        }
        let n = out.len().min(self.buf.len() - self.at);
        out[..n].copy_from_slice(&self.buf[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Un flux bzip2 NSIS commence par 0x31. Le même octet ouvre aussi un bloc
/// deflate « stocké » final : celui-ci porte alors sa longueur et son
/// complément, ce qu'un bloc bzip2 n'a pas.
pub fn looks_like(d: &[u8]) -> bool {
    if d.len() < 8 || d[0] != BLOCK_MARK as u8 {
        return false;
    }
    let len = u16::from_le_bytes([d[1], d[2]]);
    let nlen = u16::from_le_bytes([d[3], d[4]]);
    len != !nlen
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contenu de `big.bin` décrit dans testdata/LISEZMOI-nsis-bzip2.md :
    /// séries d'un même octet, texte répété et octets variés, par tranches
    /// de 1 000.
    fn generated(n: usize) -> Vec<u8> {
        let text = b"winlux bzip2 ";
        (0..n)
            .map(|i| match (i / 1000) % 3 {
                0 => b'A',
                1 => text[i % 13],
                _ => ((i as u64 * i as u64 * 31 + i as u64 / 7) % 251) as u8,
            })
            .collect()
    }

    #[test]
    fn bloc_de_fichier_makensis_sur_trois_blocs_bzip2_1203() {
        let raw = include_bytes!("testdata/nsis-bzip2-2500000.bz");
        assert!(looks_like(raw));
        let mut out = Vec::new();
        Bzip2Reader::new(raw).read_to_end(&mut out).unwrap();
        // Bloc non solide : le flux décompressé est le fichier seul.
        assert_eq!(out.len(), 2_500_000);
        assert!(out == generated(2_500_000), "contenu décodé différent");
    }

    #[test]
    fn flux_abime_rend_une_erreur_et_non_des_octets_1203() {
        let mut raw = include_bytes!("testdata/nsis-bzip2-2500000.bz").to_vec();
        let mid = raw.len() / 2;
        raw[mid] ^= 0x5A;
        let mut out = Vec::new();
        let r = Bzip2Reader::new(&raw).read_to_end(&mut out);
        assert!(r.is_err() || out != generated(2_500_000));
        // Tronqué : erreur, jamais une fin propre.
        let mut out = Vec::new();
        assert!(Bzip2Reader::new(&raw[..100]).read_to_end(&mut out).is_err());
    }

    #[test]
    fn deflate_stocke_n_est_pas_pris_pour_du_bzip2_1203() {
        // Bloc deflate final « stocké » : 0x31, LEN = 5, NLEN = !5.
        let stored = [0x31, 5, 0, 0xFA, 0xFF, b'h', b'e', b'l', b'l', b'o'];
        assert!(!looks_like(&stored));
        assert!(!looks_like(&[0x31, 0, 0]));
        assert!(!looks_like(b"\x5d\0\0\x10\0\0\0\0\0"));
    }
}
