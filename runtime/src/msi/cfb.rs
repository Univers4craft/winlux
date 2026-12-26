//! Lecture des fichiers composés OLE (Compound File Binary), le conteneur
//! des paquets .msi : en-tête, FAT, mini-FAT et répertoire des flux.

use std::collections::HashMap;

const FREE: u32 = 0xFFFF_FFFF;
const END: u32 = 0xFFFF_FFFE;
const MAX_CHAIN: usize = 1 << 22;

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

pub struct Compound {
    /// Flux à la racine, par nom décodé (`!File`, `!_StringPool`, `Data.cab`…).
    pub streams: HashMap<String, Vec<u8>>,
}

/// Origine des octets du fichier composé : tout en mémoire, ou lu à la
/// demande dans le fichier (gros paquets, processus x86 dont la mémoire
/// basse ne tient pas un .msi de 800 Mo, #1642).
enum Source<'a> {
    Bytes(&'a [u8]),
    File(&'a std::fs::File, u64),
}

impl Source<'_> {
    fn len(&self) -> usize {
        match self {
            Source::Bytes(d) => d.len(),
            Source::File(_, size) => *size as usize,
        }
    }

    fn get(&self, start: usize, len: usize) -> Option<std::borrow::Cow<'_, [u8]>> {
        match self {
            Source::Bytes(d) => d.get(start..start.checked_add(len)?).map(Into::into),
            Source::File(f, size) => {
                use std::os::unix::fs::FileExt;
                if start.checked_add(len)? as u64 > *size {
                    return None;
                }
                let mut buf = vec![0u8; len];
                f.read_exact_at(&mut buf, start as u64).ok()?;
                Some(buf.into())
            }
        }
    }
}

struct Reader<'a> {
    data: Source<'a>,
    sector: usize,
    fat: Vec<u32>,
}

impl Reader<'_> {
    fn sector(&self, n: u32) -> Option<std::borrow::Cow<'_, [u8]>> {
        let start = (n as usize + 1).checked_mul(self.sector)?;
        if let Some(s) = self.data.get(start, self.sector) {
            return Some(s);
        }
        // Dernier secteur incomplet : certains générateurs de .msi coupent
        // le fichier juste après la fin du dernier flux (SuperTux 0.7.0.1,
        // 988 octets sur 4096). Le reste du secteur vaut zéro.
        let len = self.data.len().checked_sub(start).filter(|&l| l > 0)?;
        let mut s = self.data.get(start, len)?.into_owned();
        s.resize(self.sector, 0);
        Some(s.into())
    }

    fn chain(&self, table: &[u32], first: u32) -> Option<Vec<u32>> {
        let mut out = Vec::new();
        let mut n = first;
        while n != END && n != FREE {
            if out.len() > MAX_CHAIN || n as usize >= table.len() {
                return None;
            }
            out.push(n);
            n = *table.get(n as usize)?;
            if out.len() > table.len() {
                return None; // boucle dans la chaîne
            }
        }
        Some(out)
    }

    fn read(&self, first: u32, size: usize) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(size.min(1 << 28));
        for n in self.chain(&self.fat, first)? {
            out.extend_from_slice(&self.sector(n)?);
            if out.len() >= size {
                break;
            }
        }
        if out.len() < size {
            return None;
        }
        out.truncate(size);
        Some(out)
    }
}

/// Décode un nom de flux MSI (caractères compressés 0x3800-0x4840).
pub fn decode_name(raw: &[u16]) -> String {
    fn mime(x: u16) -> char {
        match x {
            0..=9 => (b'0' + x as u8) as char,
            10..=35 => (b'A' + (x - 10) as u8) as char,
            36..=61 => (b'a' + (x - 36) as u8) as char,
            62 => '.',
            _ => '_',
        }
    }
    let mut out = String::new();
    for &c in raw {
        match c {
            0x4840 => out.push('!'),
            0x4800..=0x483F => out.push(mime(c - 0x4800)),
            0x3800..=0x47FF => {
                let v = c - 0x3800;
                out.push(mime(v & 0x3F));
                out.push(mime((v >> 6) & 0x3F));
            }
            _ => out.push(char::from_u32(c as u32).unwrap_or('?')),
        }
    }
    out
}

impl Compound {
    pub fn parse(data: &[u8]) -> Result<Compound, String> {
        Self::read_from(Source::Bytes(data), &|_, _| true)
    }

    /// Lit le fichier à la demande, sans le charger en entier ; `keep`
    /// (nom, taille) dit quels flux charger (#1642).
    pub fn open(
        path: &std::path::Path,
        keep: &dyn Fn(&str, usize) -> bool,
    ) -> Result<Compound, String> {
        let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let size = f.metadata().map_err(|e| e.to_string())?.len();
        Self::read_from(Source::File(&f, size), keep)
    }

    fn read_from(src: Source, keep: &dyn Fn(&str, usize) -> bool) -> Result<Compound, String> {
        let head = src.get(0, 512).map(|h| h.into_owned());
        let Some(data) = head
            .as_deref()
            .filter(|d| d[..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
        else {
            return Err("ce fichier n'est pas un paquet Windows Installer".into());
        };
        let bad = || "paquet Windows Installer endommagé".to_string();
        let shift = u16_at(data, 0x1E).ok_or_else(bad)?;
        let mini_shift = u16_at(data, 0x20).ok_or_else(bad)?;
        if !(9..=12).contains(&shift) || mini_shift != 6 {
            return Err(bad());
        }
        let sector = 1usize << shift;
        let n_fat = u32_at(data, 0x2C).ok_or_else(bad)? as usize;
        let first_dir = u32_at(data, 0x30).ok_or_else(bad)?;
        let cutoff = u32_at(data, 0x38).ok_or_else(bad)? as usize;
        let first_mini = u32_at(data, 0x3C).ok_or_else(bad)?;
        let mut difat_next = u32_at(data, 0x44).ok_or_else(bad)?;
        let mut fat_sectors: Vec<u32> = (0..109)
            .filter_map(|i| u32_at(data, 0x4C + i * 4))
            .filter(|&s| s != FREE)
            .collect();
        let mut reader = Reader {
            data: src,
            sector,
            fat: Vec::new(),
        };
        let per = sector / 4;
        let mut guard = 0;
        while difat_next != END && difat_next != FREE && guard < 1 << 16 {
            let s = reader.sector(difat_next).ok_or_else(bad)?;
            for i in 0..per - 1 {
                let v = u32_at(&s, i * 4).ok_or_else(bad)?;
                if v != FREE {
                    fat_sectors.push(v);
                }
            }
            difat_next = u32_at(&s, (per - 1) * 4).ok_or_else(bad)?;
            guard += 1;
        }
        fat_sectors.truncate(n_fat.max(1));
        let mut fat = Vec::with_capacity(fat_sectors.len() * per);
        for s in fat_sectors {
            let bytes = reader.sector(s).ok_or_else(bad)?;
            fat.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c)),
            );
        }
        reader.fat = fat;
        let dir_sectors = reader.chain(&reader.fat, first_dir).ok_or_else(bad)?;
        let mut dir = Vec::new();
        for s in dir_sectors {
            dir.extend_from_slice(&reader.sector(s).ok_or_else(bad)?);
        }
        struct Entry {
            name: String,
            kind: u8,
            left: u32,
            right: u32,
            child: u32,
            start: u32,
            size: usize,
        }
        let entries: Vec<Entry> = dir
            .chunks(128)
            .filter(|e| e.len() == 128)
            .map(|e| {
                let len = (u16_at(e, 64).unwrap_or(0) as usize).min(64) / 2;
                let raw: Vec<u16> = e[..len * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .take_while(|&c| c != 0)
                    .collect();
                Entry {
                    name: decode_name(&raw),
                    kind: e[66],
                    left: u32_at(e, 68).unwrap_or(FREE),
                    right: u32_at(e, 72).unwrap_or(FREE),
                    child: u32_at(e, 76).unwrap_or(FREE),
                    start: u32_at(e, 116).unwrap_or(END),
                    size: u32_at(e, 120).unwrap_or(0) as usize,
                }
            })
            .collect();
        let root = entries.first().filter(|e| e.kind == 5).ok_or_else(bad)?;
        let mini_stream = reader.read(root.start, root.size).unwrap_or_default();
        let mut mini_fat = Vec::new();
        if let Some(chain) = reader.chain(&reader.fat, first_mini) {
            for s in chain {
                let bytes = reader.sector(s).ok_or_else(bad)?;
                mini_fat.extend(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|c| u32::from_le_bytes(*c)),
                );
            }
        }
        let read_mini = |first: u32, size: usize| -> Option<Vec<u8>> {
            // La taille annoncée vient du répertoire : capacité plafonnée.
            let mut out = Vec::with_capacity(size.min(mini_stream.len()));
            for n in reader.chain(&mini_fat, first)? {
                let start = n as usize * 64;
                out.extend_from_slice(mini_stream.get(start..start + 64)?);
                if out.len() >= size {
                    break;
                }
            }
            (out.len() >= size).then(|| {
                out.truncate(size);
                out
            })
        };
        // Parcours de l'arbre des enfants de la racine (frères gauche/droite).
        let mut streams = HashMap::new();
        let mut stack = vec![root.child];
        let mut seen = vec![false; entries.len()];
        while let Some(i) = stack.pop() {
            let Some(e) = entries.get(i as usize) else {
                continue;
            };
            if std::mem::replace(&mut seen[i as usize], true) {
                continue;
            }
            stack.push(e.left);
            stack.push(e.right);
            if e.kind != 2 || !keep(&e.name, e.size) {
                continue;
            }
            let bytes = if e.size == 0 {
                Some(Vec::new())
            } else if e.size < cutoff {
                read_mini(e.start, e.size)
            } else {
                reader.read(e.start, e.size)
            };
            if let Some(bytes) = bytes {
                streams.insert(e.name.clone(), bytes);
            }
        }
        Ok(Compound { streams })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_de_flux_msi() {
        // « !File » : marqueur de table puis « Fi » « le » compressés.
        let pair = |a: u16, b: u16| 0x3800 + a + (b << 6);
        let raw = [0x4840, pair(15, 44), pair(47, 40)];
        assert_eq!(decode_name(&raw), "!File");
        assert_eq!(decode_name(&[0x0005, b'S' as u16]), "\u{5}S");
    }

    /// Fichier composé v3 : secteur 0 = FAT, 1 = répertoire, 2.. = un flux
    /// de 5 000 octets (au-delà du seuil du mini-flux), puis fichier coupé
    /// au dernier octet utile du flux.
    fn compose_tronque() -> (Vec<u8>, Vec<u8>) {
        const S: usize = 512;
        let flux: Vec<u8> = (0..5000u32).map(|i| (i * 7 % 251) as u8 + 1).collect();
        let n = flux.len().div_ceil(S);
        let mut f = vec![0u8; S * (3 + n)];
        f[..8].copy_from_slice(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]);
        let put16 = |f: &mut [u8], o: usize, v: u16| f[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let put32 = |f: &mut [u8], o: usize, v: u32| f[o..o + 4].copy_from_slice(&v.to_le_bytes());
        put16(&mut f, 0x18, 0x3E);
        put16(&mut f, 0x1A, 3);
        put16(&mut f, 0x1C, 0xFFFE);
        put16(&mut f, 0x1E, 9);
        put16(&mut f, 0x20, 6);
        put32(&mut f, 0x2C, 1);
        put32(&mut f, 0x30, 1);
        put32(&mut f, 0x38, 4096);
        put32(&mut f, 0x3C, END);
        put32(&mut f, 0x44, END);
        for i in 0..109 {
            put32(&mut f, 0x4C + i * 4, if i == 0 { 0 } else { FREE });
        }
        // FAT (secteur 0, à l'octet 512).
        for i in 0..S / 4 {
            let v = match i {
                0 => 0xFFFF_FFFD,
                1 => END,
                i if i >= 2 && i < 2 + n - 1 => i as u32 + 1,
                i if i == 2 + n - 1 => END,
                _ => FREE,
            };
            put32(&mut f, S + i * 4, v);
        }
        // Répertoire (secteur 1, à l'octet 1024) : racine puis le flux « S ».
        let dir = 2 * S;
        for e in 0..4 {
            let o = dir + e * 128;
            for k in [68, 72, 76] {
                put32(&mut f, o + k, FREE);
            }
            put32(&mut f, o + 116, END);
        }
        for (i, c) in "Root Entry".encode_utf16().enumerate() {
            put16(&mut f, dir + i * 2, c);
        }
        put16(&mut f, dir + 64, 22);
        f[dir + 66] = 5;
        put32(&mut f, dir + 76, 1);
        put16(&mut f, dir + 128, b'S' as u16);
        put16(&mut f, dir + 128 + 64, 4);
        f[dir + 128 + 66] = 2;
        put32(&mut f, dir + 128 + 116, 2);
        put32(&mut f, dir + 128 + 120, flux.len() as u32);
        f[3 * S..3 * S + flux.len()].copy_from_slice(&flux);
        f.truncate(3 * S + flux.len());
        (f, flux)
    }

    #[test]
    fn dernier_secteur_incomplet() {
        let (f, flux) = compose_tronque();
        assert_ne!(f.len() % 512, 0);
        let c = Compound::parse(&f).expect("paquet lu");
        assert_eq!(c.streams.get("S"), Some(&flux));
        let chemin = std::env::temp_dir().join(format!("wlx-cfb-{}.msi", std::process::id()));
        std::fs::write(&chemin, &f).unwrap();
        let c = Compound::open(&chemin, &|_, _| true).expect("paquet lu depuis le disque");
        std::fs::remove_file(&chemin).ok();
        assert_eq!(c.streams.get("S"), Some(&flux));
    }
}
