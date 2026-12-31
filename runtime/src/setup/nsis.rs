//! Installateurs NSIS 3 (Nullsoft Scriptable Install System).
//!
//! Un installateur NSIS contient, après son programme d'amorce, un en-tête
//! (`firstheader`) puis un bloc compressé (zlib ou LZMA, « solide » ou non)
//! qui renferme le script compilé : sections, instructions (`entries`),
//! chaînes, tables de langues, puis les données des fichiers. Winlux lit ce
//! script et l'interprète lui-même : extraction des fichiers, registre,
//! raccourcis, désinstalleur. Les greffons courants sont reproduits
//! (`plugin_call`) ; les programmes que le script lance (`Exec`,
//! `ExecWait`, `ExecShell`, `nsExec`) passent par `run` : prérequis,
//! msiexec, ancien désinstalleur… Le reste est noté dans le journal.

use super::lzma::{BcjReader, LzmaReader};
use super::{le_u32, Folders, Info, Installer, Kind, Options};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Position de l'en-tête NSIS (`firstheader`), alignée sur 512 octets.
///
/// L'en-tête suit l'amorce (exehead), à une position multiple de 512 octets
/// dans les données qui suivent l'image PE. On ne le cherche plus jusqu'à
/// la fin du fichier, ce qui faisait lire tout .exe à son lancement (#3189),
/// mais dans `super::AFTER_IMAGE` octets après l'image. La position « juste
/// après l'amorce » est une inférence : la description publique du crate
/// `nsis` (docs.rs, header/mod.rs) dit seulement « usually at a 512-byte aligned
/// offset » dans les données qui suivent l'image, et note que certains
/// installateurs glissent des octets entre l'image et l'en-tête ; la marge
/// couvre ce cas. Avec makensis 3.09, l'en-tête est exactement à la fin
/// de l'image (scripts/test-detection-sans-lecture.sh).
pub fn find_header(data: &[u8]) -> Option<usize> {
    let image = super::pe_end(data)?;
    let mut off = (image / 512 * 512).max(512);
    let stop = image.saturating_add(super::AFTER_IMAGE).min(data.len());
    while off + 28 <= data.len() && off < stop {
        if data[off + 4..off + 8] == [0xEF, 0xBE, 0xAD, 0xDE]
            && &data[off + 8..off + 20] == b"NullsoftInst"
        {
            return Some(off);
        }
        off += 512;
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Method {
    Stored,
    Deflate,
    Lzma,
    /// LZMA précédé d'un octet de filtre (1 = BCJ x86).
    LzmaFilter,
    /// `SetCompressor bzip2` (#1203).
    Bzip2,
}

fn guess_method(d: &[u8]) -> Method {
    if d.len() >= 6 && d[0] == 0x5D && d[1] == 0 && d[2] == 0 && d[5] == 0 {
        Method::Lzma
    } else if d.len() >= 7 && d[0] <= 1 && d[1] == 0x5D && d[2] == 0 && d[3] == 0 {
        Method::LzmaFilter
    } else if super::nsis_bzip2::looks_like(d) {
        Method::Bzip2
    } else {
        Method::Deflate
    }
}

fn decoder<'a>(method: Method, raw: &'a [u8]) -> io::Result<Box<dyn Read + 'a>> {
    Ok(match method {
        Method::Stored => Box::new(raw),
        Method::Deflate => Box::new(crate::archive::inflate::Inflater::new(raw)),
        Method::Lzma => Box::new(LzmaReader::new(raw)?),
        Method::Bzip2 => Box::new(super::nsis_bzip2::Bzip2Reader::new(raw)),
        Method::LzmaFilter => {
            let filter = raw[0] == 1;
            let l = LzmaReader::new(&raw[1..])?;
            if filter {
                Box::new(BcjReader::new(l))
            } else {
                Box::new(l)
            }
        }
    })
}

/// Plafonds du cache des fichiers d'un flux solide : les petits fichiers
/// (où les doublons se trouvent), dans une enveloppe mémoire bornée.
const SOLID_CACHE_FILE: usize = 4 << 20;
const SOLID_CACHE_TOTAL: usize = 128 << 20;

/// Accès aux données (fichiers) de l'installateur.
enum Data<'a> {
    /// Flux unique : en-tête puis fichiers, chacun précédé de sa taille.
    Solid {
        raw: &'a [u8],
        method: Method,
        reader: Option<Box<dyn Read + 'a>>,
        pos: u64,
        base: u64,
        /// Fichiers déjà lus, par position. NSIS ne stocke qu'une fois des
        /// fichiers identiques (OBS : les .pak de locales) ; sans ce cache,
        /// chaque relecture en arrière redécompressait le flux depuis le
        /// début (~9 s par fichier après 500 Mo, #1741).
        cache: std::collections::HashMap<u32, Vec<u8>>,
        cached: usize,
        /// Redécompressions depuis le début du flux (mesure, tests).
        restarts: u32,
        /// Lectures encore attendues de chaque position, comptées dans le
        /// script (EW_EXTRACTFILE). Vide : tous les petits fichiers sont
        /// gardés. Rempli : seuls ceux qui seront relus le sont, jusqu'à
        /// leur dernière lecture. Wesnoth relit 428 fichiers partagés dans
        /// un flux de 700 Mo : le cache plein de fichiers lus une seule fois
        /// faisait redécompresser le flux depuis le début à chaque relecture
        /// (#1197).
        wanted: std::collections::HashMap<u32, u32>,
    },
    /// Blocs séparés : `[taille | bit 31 compressé][données]`.
    Blocks { raw: &'a [u8], method: Method },
}

/// Où vont les données d'un fichier : erreurs d'écriture gardées à part,
/// pour les distinguer d'un installateur illisible (#1635).
struct Sink<'w> {
    out: &'w mut dyn Write,
    failed: Option<io::Error>,
    written: u64,
}

impl Write for Sink<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.out.write(buf) {
            Ok(n) => {
                self.written += n as u64;
                Ok(n)
            }
            Err(e) => {
                let kind = e.kind();
                self.failed = Some(e);
                Err(io::Error::new(kind, "écriture"))
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Résultat d'une copie de fichier : erreur de lecture (données) ou
/// d'écriture (destination).
#[derive(Debug)]
enum CopyError {
    Data(io::Error),
    Write(io::Error),
}

impl<'a> Data<'a> {
    /// Contenu du bloc de données situé à `offset`, en mémoire.
    fn read(&mut self, offset: u32) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        match self.copy_to(offset, &mut out) {
            Ok(_) => Ok(out),
            Err(CopyError::Data(e)) | Err(CopyError::Write(e)) => Err(e),
        }
    }

    /// Copie le bloc de données situé à `offset` vers `out`, par morceaux :
    /// un fichier de plusieurs Go n'est jamais gardé entier en mémoire
    /// (#1635). Seuls les petits fichiers du cache d'un flux solide le sont.
    fn copy_to(&mut self, offset: u32, out: &mut dyn Write) -> Result<u64, CopyError> {
        let bad =
            |m: &str| CopyError::Data(io::Error::new(io::ErrorKind::InvalidData, m.to_string()));
        let mut sink = Sink {
            out,
            failed: None,
            written: 0,
        };
        // Erreur de la copie : celle de l'écriture si c'est elle qui a échoué.
        fn split(e: io::Error, sink: &mut Sink) -> CopyError {
            match sink.failed.take() {
                Some(w) => CopyError::Write(w),
                None => CopyError::Data(e),
            }
        }
        match self {
            Data::Blocks { raw, method } => {
                let off = offset as usize;
                let len = le_u32(raw, off).ok_or_else(|| bad("bloc hors limites"))?;
                let size = (len & 0x7FFF_FFFF) as usize;
                let body = raw
                    .get(off + 4..off + 4 + size)
                    .ok_or_else(|| bad("bloc tronqué"))?;
                if len & 0x8000_0000 == 0 {
                    sink.write_all(body).map_err(|e| split(e, &mut sink))?;
                    return Ok(sink.written);
                }
                let mut r = decoder(*method, body).map_err(CopyError::Data)?;
                match io::copy(&mut r, &mut sink) {
                    Ok(n) => Ok(n),
                    // LZMA sans marqueur de fin : la fin du bloc suffit.
                    Err(e)
                        if e.kind() == io::ErrorKind::UnexpectedEof
                            && sink.failed.is_none()
                            && sink.written > 0 =>
                    {
                        Ok(sink.written)
                    }
                    Err(e) => Err(split(e, &mut sink)),
                }
            }
            Data::Solid {
                raw,
                method,
                reader,
                pos,
                base,
                cache,
                cached,
                restarts,
                wanted,
            } => {
                // Lectures restantes après celle-ci (None : script non compté).
                let left = if wanted.is_empty() {
                    None
                } else {
                    let n = wanted.entry(offset).or_insert(1);
                    *n = n.saturating_sub(1);
                    Some(*n)
                };
                let hit = if left == Some(0) {
                    let h = cache.remove(&offset);
                    if let Some(h) = &h {
                        *cached -= h.len();
                    }
                    h
                } else {
                    cache.get(&offset).cloned()
                };
                if let Some(hit) = hit {
                    sink.write_all(&hit).map_err(|e| split(e, &mut sink))?;
                    return Ok(sink.written);
                }
                let target = *base + offset as u64;
                if reader.is_none() || *pos > target {
                    if reader.is_some() {
                        *restarts += 1;
                    }
                    *reader = Some(decoder(*method, raw).map_err(CopyError::Data)?);
                    *pos = 0;
                }
                let r = reader.as_mut().ok_or_else(|| bad("flux"))?;
                let mut buf = vec![0u8; 65536];
                while *pos < target {
                    let n = ((target - *pos) as usize).min(buf.len());
                    r.read_exact(&mut buf[..n]).map_err(CopyError::Data)?;
                    *pos += n as u64;
                }
                let mut len = [0u8; 4];
                r.read_exact(&mut len).map_err(CopyError::Data)?;
                let size = u32::from_le_bytes(len) as usize & 0x7FFF_FFFF;
                let keep = match left {
                    None => size <= SOLID_CACHE_FILE,
                    Some(n) => n > 0,
                } && *cached + size <= SOLID_CACHE_TOTAL;
                if keep {
                    // La taille vient du flux : on lit au plus `size` octets
                    // sans allouer d'avance (un fichier ne peut dépasser le flux).
                    let mut data = Vec::with_capacity(size.min(16 << 20));
                    r.by_ref()
                        .take(size as u64)
                        .read_to_end(&mut data)
                        .map_err(CopyError::Data)?;
                    if data.len() != size {
                        return Err(bad("fichier tronqué"));
                    }
                    *pos += 4 + size as u64;
                    *cached += size;
                    cache.insert(offset, data.clone());
                    sink.write_all(&data).map_err(|e| split(e, &mut sink))?;
                    return Ok(sink.written);
                }
                // Par morceaux : la position du flux suit ce qui a été lu, même
                // si l'écriture échoue en route (le fichier suivant reste juste).
                let mut done = 0u64;
                while done < size as u64 {
                    let n = ((size as u64 - done) as usize).min(buf.len());
                    let got = r.read(&mut buf[..n]).map_err(CopyError::Data)?;
                    if got == 0 {
                        *pos += 4 + done;
                        return Err(bad("fichier tronqué"));
                    }
                    done += got as u64;
                    if let Err(e) = sink.write_all(&buf[..got]) {
                        // Reste du fichier sauté, pour garder le flux aligné.
                        while done < size as u64 {
                            let n = ((size as u64 - done) as usize).min(buf.len());
                            match r.read(&mut buf[..n]) {
                                Ok(0) | Err(_) => break,
                                Ok(k) => done += k as u64,
                            }
                        }
                        *pos += 4 + done;
                        return Err(split(e, &mut sink));
                    }
                }
                *pos += 4 + size as u64;
                Ok(sink.written)
            }
        }
    }
}

const NB_PAGES: usize = 0;
const NB_SECTIONS: usize = 1;
const NB_ENTRIES: usize = 2;
const NB_STRINGS: usize = 3;
const NB_LANGTABLES: usize = 4;

/// Script compilé lu depuis l'en-tête.
struct Script {
    header: Vec<u8>,
    unicode: bool,
    blocks: [(usize, usize); 8],
    lang_table: usize,
    lang_id: u16,
    section_size: usize,
    /// Décalage des champs qui suivent la table des blocs : 0 pour un
    /// installateur 32 bits, 32 pour un installateur 64 bits, dont chaque
    /// bloc commence par un décalage de 8 octets (#1166).
    shift: usize,
    /// Chaînes ANSI de NSIS 2 : codes 255 (langue), 254 (dossier), 253
    /// (variable) et 252 (échappement) au lieu de 1 à 4 (#1194).
    nsis2: bool,
}

impl Script {
    fn int(&self, off: usize) -> i32 {
        le_u32(&self.header, off).unwrap_or(0) as i32
    }

    /// Champ de l'en-tête après la table des blocs, désigné par sa position
    /// dans l'en-tête d'un installateur 32 bits.
    fn field(&self, off32: usize) -> i32 {
        self.int(off32 + self.shift)
    }

    fn entry(&self, i: usize) -> Option<[i32; 7]> {
        let (off, num) = self.blocks[NB_ENTRIES];
        if i >= num {
            return None;
        }
        let base = off + i * 28;
        let mut e = [0i32; 7];
        for (k, v) in e.iter_mut().enumerate() {
            *v = self.int(base + 4 * k);
        }
        Some(e)
    }

    /// Chaîne de langue `index` dans la table choisie.
    fn lang_offset(&self, index: i32) -> i32 {
        let (tab_off, _) = self.blocks[NB_LANGTABLES];
        self.int(tab_off + self.lang_table + 10 + 4 * index as usize)
    }

    /// Code spécial d'une unité de chaîne, ramené à la numérotation de
    /// NSIS 3 : 1 langue, 2 dossier, 3 variable, 4 échappement ; 0 pour un
    /// caractère ordinaire.
    fn code(&self, c: u16) -> u16 {
        match (self.nsis2, c) {
            (false, 1..=4) => c,
            (true, 252..=255) => 256 - c,
            _ => 0,
        }
    }

    /// Caractère `i` (unités de 1 ou 2 octets) de la table des chaînes.
    fn ch(&self, i: usize) -> u16 {
        let base = self.blocks[NB_STRINGS].0;
        if self.unicode {
            let p = base + 2 * i;
            match self.header.get(p..p + 2) {
                Some(b) => u16::from_le_bytes([b[0], b[1]]),
                None => 0,
            }
        } else {
            self.header.get(base + i).copied().unwrap_or(0) as u16
        }
    }

    /// Chaîne brute (sans codes) à une position de la table.
    fn plain(&self, mut i: usize) -> String {
        let mut units = Vec::new();
        loop {
            let c = self.ch(i);
            if c == 0 || units.len() > 4096 {
                break;
            }
            units.push(c);
            i += 1;
        }
        if self.unicode {
            String::from_utf16_lossy(&units)
        } else {
            units.iter().map(|&u| cp1252(u as u8)).collect()
        }
    }
}

fn cp1252(b: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013,
        0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    if (0x80..0xA0).contains(&b) {
        char::from_u32(HIGH[(b - 0x80) as usize] as u32).unwrap_or('?')
    } else {
        b as char
    }
}

// Variables prédéfinies.
const V_CMDLINE: usize = 20;
const V_INSTDIR: usize = 21;
const V_OUTDIR: usize = 22;
const V_EXEDIR: usize = 23;
const V_LANGUAGE: usize = 24;
const V_TEMP: usize = 25;
const V_PLUGINSDIR: usize = 26;
const V_EXEPATH: usize = 27;
const V_EXEFILE: usize = 28;
const V_HWNDPARENT: usize = 29;
const V_OUTDIR2: usize = 31;

// Drapeaux d'exécution (`exec_flags_t`).
const F_ALL_USER: usize = 1;
const F_ERROR: usize = 2;
const F_SILENT: usize = 8;
/// `exec_flags.alter_reg_view` : SetRegView 64 y met KEY_WOW64_64KEY,
/// SetRegView 32 KEY_WOW64_32KEY.
const F_REG_VIEW: usize = 12;

/// Fin anticipée de l'exécution.
enum Stop {
    Abort,
    Quit,
}

/// Interpréteur du script NSIS.
struct Vm<'a, 'b> {
    s: &'a Script,
    data: Data<'a>,
    stub: &'a [u8],
    inst: Option<&'b mut Installer>,
    vars: Vec<String>,
    flags: [i32; 16],
    last_flags: [i32; 16],
    stack: Vec<String>,
    sections: Vec<[i32; 6]>,
    steps: u64,
    depth: u32,
    /// Écritures de registre faites par le script (clé, nom) → valeur texte.
    reg: HashMap<(String, String), String>,
    uninstall_ids: Vec<String>,
    skipped: Vec<String>,
    /// Redirection WOW64 coupée par le script (`${DisableX64FSRedirection}`,
    /// System::Call Wow64EnableWow64FsRedirection(i0)) : `$SYSDIR` vise
    /// alors System32 (#1800).
    fs_redirect_off: bool,
    /// Fichiers ouverts par FileOpen : numéro → fichier.
    files: HashMap<i64, std::fs::File>,
    /// Recherches FindFirst en cours : numéro → noms restants.
    finds: HashMap<i64, std::vec::IntoIter<String>>,
    /// Installation sans interface demandée (/S) : les boîtes de message du
    /// script prennent leur réponse /SD au lieu d'être montrées (#2882).
    silent: bool,
}

/// Réponse à une boîte de message du script (`MessageBox`, style NSIS :
/// drapeaux MB_* et réponse /SD dans les bits 21 à 24). Le manuel NSIS
/// (4.8.1.41 SilentInstall) : « use MessageBox's /SD to specify a default
/// for silent installers » ; une installation suivie par l'utilisateur lui
/// montre donc la boîte (`ask`, drapeaux MB_* seuls) et prend sa réponse.
fn message_box_answer(style: i32, attended: bool, ask: impl FnOnce(u32) -> i32) -> i32 {
    if attended {
        return ask((style & 0x001F_FFFF) as u32);
    }
    let sd = (style >> 21) & 0xF;
    if sd != 0 {
        return sd;
    }
    match style & 0xF {
        2 => 5,     // Abandonner/Réessayer/Ignorer → Ignorer
        3 | 4 => 6, // Oui
        5 => 2,     // Réessayer/Annuler → Annuler
        6 => 11,    // Continuer
        _ => 1,     // OK
    }
}

fn hex_int(s: &str) -> i64 {
    // `myatoi` : décimal, 0x hexadécimal, 0 octal, signe.
    let t = s.trim_start();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let v = if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        let d: String = h.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        i64::from_str_radix(&d, 16).unwrap_or(0)
    } else if t.starts_with('0') && t.len() > 1 {
        let d: String = t.chars().take_while(|c| ('0'..='7').contains(c)).collect();
        i64::from_str_radix(&d, 8).unwrap_or(0)
    } else {
        let d: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
        d.parse().unwrap_or(0)
    };
    if neg {
        -v
    } else {
        v
    }
}

impl<'a, 'b> Vm<'a, 'b> {
    /// Développe la chaîne d'index `ptr` (codes de variables, dossiers…).
    fn string(&self, ptr: i32) -> String {
        self.string_depth(ptr, 0)
    }

    fn string_depth(&self, ptr: i32, depth: u32) -> String {
        if depth > 8 {
            return String::new();
        }
        let ptr = if ptr < 0 {
            self.s.lang_offset(-(ptr + 1))
        } else {
            ptr
        };
        if ptr < 0 {
            return String::new();
        }
        let mut i = ptr as usize;
        let mut out = String::new();
        let mut units: Vec<u16> = Vec::new();
        let flush = |units: &mut Vec<u16>, out: &mut String, uni: bool| {
            if uni {
                out.push_str(&String::from_utf16_lossy(units));
            } else {
                out.extend(units.iter().map(|&u| cp1252(u as u8)));
            }
            units.clear();
        };
        loop {
            let c = self.s.ch(i);
            i += 1;
            if c == 0 || out.len() + units.len() > 8192 {
                break;
            }
            let c = match self.s.code(c) {
                0 => {
                    units.push(c);
                    continue;
                }
                k => k,
            };
            if c == 4 {
                units.push(self.s.ch(i));
                i += 1;
                continue;
            }
            // Paramètre sur 2 octets : une unité en Unicode, deux en ANSI.
            let (lo, hi) = if self.s.unicode {
                let p = self.s.ch(i);
                i += 1;
                ((p & 0xFF) as u8, (p >> 8) as u8)
            } else {
                let a = self.s.ch(i) as u8;
                let b = self.s.ch(i + 1) as u8;
                i += 2;
                (a, b)
            };
            let n = (((hi & 0x7F) as i32) << 7) | (lo & 0x7F) as i32;
            flush(&mut units, &mut out, self.s.unicode);
            match c {
                1 => out.push_str(&self.string_depth(-n - 1, depth + 1)),
                2 => out.push_str(&self.shell_folder(lo, hi)),
                3 => {
                    if n as usize == V_HWNDPARENT {
                        out.push('0');
                    } else {
                        out.push_str(self.vars.get(n as usize).map(String::as_str).unwrap_or(""));
                    }
                }
                _ => {}
            }
        }
        flush(&mut units, &mut out, self.s.unicode);
        out
    }

    /// Dossier spécial (CSIDL) d'un code NS_SHELL_CODE.
    fn shell_folder(&self, cur: u8, all: u8) -> String {
        if cur & 0x80 != 0 {
            // Valeur lue dans HKLM\…\CurrentVersion (ProgramFilesDir…).
            let name = self.s.plain((cur & 0x3F) as usize).to_ascii_lowercase();
            let x64 = cur & 0x40 != 0;
            let pf = Folders { x64 }.program_files();
            return if name.contains("common") {
                format!("{pf}\\Common Files")
            } else {
                pf.to_string()
            };
        }
        let id = if self.flags[F_ALL_USER] != 0 {
            all
        } else {
            cur
        };
        // Dossiers du profil sous `C:\Users\<compte>`, comme %LOCALAPPDATA% (#1724).
        let profile = crate::paths::profile_path;
        let roaming = profile("AppData\\Roaming");
        match id & 0x7F {
            0x00 | 0x10 | 0x19 => Folders::desktop(),
            0x02 | 0x17 => Folders::programs(),
            0x05 | 0x2E => profile("Documents"),
            0x06 | 0x1F => profile("Favorites"),
            0x07 | 0x18 => format!("{}\\Startup", Folders::programs()),
            0x08 => format!("{roaming}\\Microsoft\\Windows\\Recent"),
            0x09 => format!("{roaming}\\Microsoft\\Windows\\SendTo"),
            0x0B | 0x16 => Folders::start_menu().into(),
            0x0D => profile("Music"),
            0x0E => profile("Videos"),
            0x14 => "C:\\windows\\Fonts".into(),
            0x15 | 0x2D => format!("{roaming}\\Microsoft\\Windows\\Templates"),
            0x1A => {
                if id == all && self.flags[F_ALL_USER] != 0 || all == 0x1A && cur == 0x1A {
                    // $QUICKLAUNCH : même dossier pour les deux contextes.
                    format!("{roaming}\\Microsoft\\Internet Explorer\\Quick Launch")
                } else {
                    roaming.clone()
                }
            }
            0x1C => profile("AppData\\Local"),
            0x20 => profile("AppData\\Local\\Microsoft\\Windows\\INetCache"),
            0x21 => profile("AppData\\Local\\Microsoft\\Windows\\INetCookies"),
            0x22 => profile("AppData\\Local\\Microsoft\\Windows\\History"),
            0x23 => "C:\\ProgramData".into(),
            0x24 => "C:\\windows".into(),
            // CSIDL_SYSTEM : l'installateur 32 bits voit System32 redirigé
            // vers SysWOW64 par Windows 64 bits, sauf redirection coupée ;
            // une DLL x86 n'y remplace donc pas celle de System32 (#1800).
            0x25 if is_x86_stub(self.stub) && !self.fs_redirect_off => {
                "C:\\windows\\syswow64".into()
            }
            0x25 => "C:\\windows\\system32".into(),
            0x26 => Folders { x64: false }.program_files().into(),
            0x27 => profile("Pictures"),
            0x28 => "C:".into(),
            0x2B => format!("{}\\Common Files", Folders { x64: false }.program_files()),
            0x2F | 0x30 => format!("{}\\Administrative Tools", Folders::programs()),
            0x38 | 0x39 => "C:\\windows\\Resources".into(),
            0x3B => profile("AppData\\Local\\Microsoft\\Windows\\Burn\\Burn"),
            _ => "C:".into(),
        }
    }

    fn int(&self, ptr: i32) -> i64 {
        hex_int(&self.string(ptr))
    }

    /// Valeur numérique d'une variable (numéro de fichier ou de recherche).
    fn var_int(&self, idx: i32) -> i64 {
        hex_int(self.vars.get(idx.max(0) as usize).map_or("", |v| v))
    }

    fn set_var(&mut self, idx: i32, v: String) {
        if idx >= 0 {
            let i = idx as usize;
            if i >= self.vars.len() {
                self.vars.resize(i + 1, String::new());
            }
            self.vars[i] = v;
        }
    }

    fn error(&mut self) {
        self.flags[F_ERROR] += 1;
    }

    /// Adresse de saut (encodée +1, négative : lue dans une variable).
    fn resolve(&self, v: i32) -> i64 {
        if v < 0 {
            hex_int(
                self.vars
                    .get((-(v + 1)) as usize)
                    .map(String::as_str)
                    .unwrap_or(""),
            )
        } else {
            v as i64
        }
    }

    fn run(&mut self, start: i64) -> Result<(), Stop> {
        if start < 0 {
            return Ok(());
        }
        self.depth += 1;
        if self.depth > 64 {
            self.depth -= 1;
            return Ok(());
        }
        let mut pos = start as usize;
        let result = loop {
            self.steps += 1;
            if self.steps > 2_000_000 {
                break Err(Stop::Quit);
            }
            let Some(e) = self.s.entry(pos) else {
                break Ok(());
            };
            if e[0] == 1 {
                break Ok(()); // EW_RET
            }
            match self.exec(&e) {
                Err(s) => break Err(s),
                Ok(jump) => {
                    let target = self.resolve(jump);
                    if target <= 0 {
                        pos += 1;
                    } else {
                        pos = (target - 1) as usize;
                    }
                }
            }
        };
        self.depth -= 1;
        result
    }

    /// Chemin Windows « validé » (comme `validate_filename`).
    fn path(&self, ptr: i32) -> String {
        let p = self.string(ptr);
        let mut out: String = p
            .chars()
            .enumerate()
            .filter(|&(i, c)| !(c < ' ' || "*?|<>/\"".contains(c) || (c == ':' && i != 1)))
            .map(|(_, c)| c)
            .collect();
        while out.ends_with('\\') || out.ends_with(' ') {
            out.pop();
        }
        out
    }

    fn relative(&self, p: String) -> String {
        let b = p.as_bytes();
        if (b.len() >= 2 && b[1] == b':') || p.starts_with("\\\\") {
            p
        } else {
            format!("{}\\{p}", self.vars[V_OUTDIR])
        }
    }

    /// EW_EXTRACTFILE : les données vont d'abord dans un fichier temporaire
    /// neuf du même dossier, copiées par morceaux (#1635). La cible n'est
    /// ouverte (contrôles de create_file, programme ouvert…) puis remplacée
    /// qu'une fois tout décodé : un installateur illisible ne tronque jamais
    /// un fichier déjà là.
    fn extract_to(&mut self, name: &str, offset: u32, plugins: bool) -> Result<(), CopyError> {
        let path = crate::paths::to_linux(name);
        let parent = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let made = if plugins {
            std::fs::create_dir_all(&parent)
        } else if let Some(inst) = self.inst.as_deref_mut() {
            inst.mkdirs(&parent)
        } else {
            Ok(())
        };
        made.map_err(CopyError::Write)?;
        let leaf = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut tries = 0u32;
        let (tmp, file) = loop {
            let tmp = parent.join(format!(
                ".{leaf}.winlux-{}-{tries}.part",
                std::process::id()
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
            {
                Ok(f) => break (tmp, f),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && tries < 16 => tries += 1,
                Err(e) => return Err(CopyError::Write(e)),
            }
        };
        let mut out = io::BufWriter::with_capacity(1 << 20, file);
        let copied = match self.data.copy_to(offset, &mut out) {
            Ok(_) => out
                .into_inner()
                .map_err(|e| CopyError::Write(e.into_error()))
                .and_then(|f| f.sync_all().map_err(CopyError::Write)),
            Err(e) => Err(e),
        };
        let placed = copied.and_then(|()| {
            if plugins {
                Ok(())
            } else if let Some(inst) = self.inst.as_deref_mut() {
                // Contrôles et suivi de la cible (dossier, programme ouvert,
                // lecture seule, fichiers créés), sans la tronquer.
                inst.prepare_file(name)
                    .map(|_| ())
                    .map_err(CopyError::Write)
            } else {
                Ok(())
            }
        });
        let placed = placed.and_then(|()| std::fs::rename(&tmp, &path).map_err(CopyError::Write));
        if placed.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        placed
    }

    fn in_plugins(&self, win: &str) -> bool {
        let pd = self.vars[V_PLUGINSDIR].to_ascii_lowercase();
        !pd.is_empty() && win.to_ascii_lowercase().starts_with(&pd)
    }

    fn hive(&self, root: i32) -> &'static str {
        if root == 0 || root == 0x4000_0000 || root == 0x2000_0000 || root == 0x6000_0000 {
            return if self.flags[F_ALL_USER] != 0 {
                "hklm"
            } else {
                "hkcu"
            };
        }
        match (root as u32) & 0x9FFF_FFFF {
            0x8000_0000 => "hkcr",
            0x8000_0001 => "hkcu",
            0x8000_0003 => "hku",
            0x8000_0005 => "hkcc",
            _ => "hklm",
        }
    }

    /// Clé vue par le script (voir `key_in_view`).
    fn reg_view(&self, key: String) -> String {
        key_in_view(key, self.flags[F_REG_VIEW], is_x86_stub(self.stub))
    }

    /// Lecture dans la vue du script (voir `read_in_view`).
    fn reg_read_view(&self, key: &str, name: &str) -> Option<(u32, Vec<u8>)> {
        read_in_view(key, &self.reg_view(key.to_string()), |k| {
            self.reg_read(k, name)
        })
    }

    fn reg_read(&self, key: &str, name: &str) -> Option<(u32, Vec<u8>)> {
        if let Some(v) = self.reg.get(&(key.to_lowercase(), name.to_lowercase())) {
            return Some((1, super::utf16z(v)));
        }
        let b = crate::dlls::advapi32::read_registry_value_internal(key, name)?;
        Some((0, b))
    }

    fn note_uninstall_key(&mut self, key: &str) {
        // Avec ou sans Wow6432Node entre Software et Microsoft (#2883).
        let marker = "microsoft\\windows\\currentversion\\uninstall\\";
        let lower = key.to_lowercase();
        // Identifiant dans sa casse d'origine quand les positions coïncident.
        let src = if lower.len() == key.len() {
            key
        } else {
            &lower
        };
        if let Some(i) = lower.find(marker) {
            let id = src[i + marker.len()..]
                .split('\\')
                .next()
                .unwrap_or("")
                .to_string();
            if !id.is_empty()
                && !self
                    .uninstall_ids
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&id))
            {
                self.uninstall_ids.push(id);
            }
        }
    }

    /// Journal d'un programme lancé (ou non) par le script.
    fn note_run(&mut self, what: &str, outcome: &super::run::Outcome) {
        let line = super::run::describe(what, outcome);
        if let Some(inst) = self.inst.as_mut() {
            inst.log.log(&line);
        }
    }

    /// nsExec::Exec, ExecToLog, ExecToStack : la commande est lancée et
    /// attendue ; code de sortie (« error », « timeout ») au sommet de la
    /// pile, précédé de la sortie pour ExecToStack.
    fn nsexec(&mut self, func: &str) -> PluginDone {
        let func = func.to_ascii_lowercase();
        let mut line = self.stack.pop().unwrap_or_default();
        while line.starts_with('/') {
            // /TIMEOUT=…, /OEM : options avant la commande.
            line = self.stack.pop().unwrap_or_default();
        }
        let dir = self.vars[V_OUTDIR].clone();
        let (outcome, output) = super::run::command_line(&line, &dir, true, func != "exec");
        self.note_run(line.trim(), &outcome);
        use super::run::Outcome;
        let code = match outcome {
            Outcome::Exited(c) => c.to_string(),
            Outcome::TimedOut => "timeout".into(),
            Outcome::Failed(_) => "error".into(),
            Outcome::Started | Outcome::Skipped(_) => "0".into(),
        };
        if func == "exectostack" {
            self.stack.push(output);
        }
        self.stack.push(code);
        PluginDone::default()
    }

    fn skip(&mut self, what: String) {
        if !self.skipped.contains(&what) {
            self.skipped.push(what);
        }
    }

    /// Exécute une instruction ; renvoie l'adresse de saut (0 : suivante).
    fn exec(&mut self, e: &[i32; 7]) -> Result<i32, Stop> {
        let p = &e[1..];
        // Les écritures du registre (WriteRegStr…) sont gardées en attente
        // et appliquées d'un bloc : réécrire tout registry.tsv à chaque
        // valeur prenait plusieurs minutes pour VLC (#157). On les applique
        // avant toute instruction qui lit le registre ou lance du code
        // (programme, greffon, DLL), puis à la fin de l'installation.
        if matches!(e[0], 40 | 41 | 44 | 50 | 52 | 53) {
            if let Some(inst) = self.inst.as_deref_mut() {
                inst.flush_registry();
            }
        }
        match e[0] {
            2 => return Ok(p[0]), // EW_NOP / Goto
            3 => return Err(Stop::Abort),
            4 => return Err(Stop::Quit),
            5 => {
                // EW_CALL
                let target = self.resolve(p[0]) - 1;
                self.run(target)?;
            }
            6..=10 => {} // texte, pause, fenêtre, détails, attributs
            11 => {
                // EW_CREATEDIR (CreateDirectory / SetOutPath)
                let dir = self.path(p[0]);
                if let Some(inst) = self.inst.as_deref_mut() {
                    let plugins = {
                        let pd = self.vars[V_PLUGINSDIR].to_ascii_lowercase();
                        !pd.is_empty() && dir.to_ascii_lowercase().starts_with(&pd)
                    };
                    let res = if plugins {
                        std::fs::create_dir_all(crate::paths::to_linux(&dir))
                            .map(|_| PathBuf::new())
                    } else {
                        inst.mkdirs_win(&dir)
                    };
                    if res.is_err() {
                        self.error();
                    }
                }
                if p[1] != 0 {
                    self.vars[V_OUTDIR] = dir;
                }
            }
            12 => {
                // EW_IFFILEEXISTS
                let f = self.string(p[0]);
                return Ok(if file_exists(&f) { p[1] } else { p[2] });
            }
            13 => {
                // EW_SETFLAG
                let i = (p[0] as usize).min(15);
                if p[2] <= 0 {
                    self.last_flags[i] = self.flags[i];
                    self.flags[i] = self.int(p[1]) as i32;
                } else {
                    self.flags[i] = self.last_flags[i];
                }
            }
            14 => {
                // EW_IFFLAG
                let i = (p[2] as usize).min(15);
                let f = if self.flags[i] != 0 { p[0] } else { p[1] };
                self.flags[i] &= p[3];
                return Ok(f);
            }
            15 => {
                let v = self.flags[(p[1] as usize).min(15)].to_string();
                self.set_var(p[0], v);
            }
            16 => {
                // EW_RENAME
                let from = self.path(p[0]);
                let to = self.path(p[1]);
                if self.inst.is_some() {
                    let a = crate::paths::to_linux(&from);
                    let b = crate::paths::to_linux(&to);
                    if std::fs::rename(&a, &b).is_ok() {
                        if let Some(inst) = self.inst.as_deref_mut() {
                            inst.note_file(&b);
                        }
                    } else {
                        self.error();
                    }
                }
            }
            17 => {
                let v = self.string(p[1]);
                self.set_var(p[0], v);
            }
            18 => {
                self.set_var(p[0], String::new());
                self.error();
            }
            19 => {
                let dir = {
                    let d = self.string(p[1]);
                    if d.is_empty() {
                        self.vars[V_TEMP].clone()
                    } else {
                        d
                    }
                };
                let name = format!("{dir}\\ns{:04X}.tmp", self.steps as u16);
                self.set_var(p[0], name);
            }
            20 => {
                // EW_EXTRACTFILE
                let name = self.relative(self.path(p[1]));
                let overwrite = p[0] & 7;
                if self.inst.is_some() {
                    let exists = crate::paths::to_linux(&name).exists();
                    if !(overwrite == 1 && exists) {
                        // Copié par morceaux, jamais gardé entier en mémoire
                        // (#1635) : un fichier de plusieurs Go s'installe aussi
                        // sur une petite machine.
                        let plugins = self.in_plugins(&name);
                        let res = if plugins || self.inst.is_some() {
                            self.extract_to(&name, p[2] as u32, plugins)
                        } else {
                            Ok(())
                        };
                        match res {
                            Ok(()) => {}
                            Err(CopyError::Write(err)) => {
                                if let Some(inst) = self.inst.as_deref_mut() {
                                    inst.log.log(&format!("{name} : {err}"));
                                }
                                // Programme ouvert que la personne n'a pas
                                // fermé : « Abandonner » de la boîte
                                // d'erreur de NSIS, l'installation
                                // s'arrête au lieu de sauter le fichier
                                // (#2900).
                                if err.kind() == std::io::ErrorKind::ResourceBusy {
                                    return Err(Stop::Abort);
                                }
                                if overwrite == 2 {
                                    self.error();
                                }
                            }
                            Err(CopyError::Data(err)) => {
                                if let Some(inst) = self.inst.as_deref_mut() {
                                    inst.log
                                        .log(&format!("{name} : données illisibles ({err})"));
                                }
                                return Err(Stop::Abort);
                            }
                        }
                    }
                }
            }
            21 => {
                // EW_DELETEFILE
                let f = self.string(p[0]);
                if self.inst.is_some() && self.safe_to_delete(&f) {
                    super::delete_pattern(&f, 0);
                }
            }
            22 => {
                // EW_MESSAGEBOX : posée à l'utilisateur pendant une
                // installation qu'il suit (#2882) ; réponse par défaut (/SD)
                // ou positive seulement sans lui.
                let style = p[0];
                let text = self.string(p[1]);
                let attended = self.inst.is_some() && !self.silent;
                // Titre : le nom du produit, sinon celui de l'installateur
                // (le nom n'est pas encore connu dans .onInit).
                let caption = self
                    .inst
                    .as_deref()
                    .map(|i| i.manifest.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| self.vars[V_EXEFILE].clone());
                let v = message_box_answer(style, attended, |kind| unsafe {
                    crate::dlls::dialogs::message_box(0, &text, &caption, kind)
                });
                if let Some(inst) = self.inst.as_deref_mut() {
                    inst.log.log(&format!(
                        "message : {} (réponse {v})",
                        text.replace("\r\n", " ").replace('\n', " ")
                    ));
                }
                if v == p[2] {
                    return Ok(p[3]);
                }
                if v == p[4] {
                    return Ok(p[5]);
                }
            }
            23 => {
                // EW_RMDIR (retrait sur le dossier d'installation seulement)
                let d = self.path(p[0]);
                if self.inst.is_some() && self.safe_to_delete(&d) {
                    super::delete_pattern(&d, if p[1] & 2 != 0 { 1 } else { 2 });
                    if p[1] & 2 != 0 {
                        let _ = std::fs::remove_dir_all(crate::paths::to_linux(&d));
                    }
                }
            }
            24 => {
                let v = self.string(p[1]).chars().count().to_string();
                self.set_var(p[0], v);
            }
            25 => {
                // EW_ASSIGNVAR (StrCpy avec longueur et départ)
                let src: Vec<char> = self.string(p[1]).chars().collect();
                let lens = self.string(p[2]);
                let mut newlen = if lens.is_empty() {
                    src.len() as i64
                } else {
                    hex_int(&lens)
                };
                let mut start = self.int(p[3]);
                let srclen = src.len() as i64;
                let mut out = String::new();
                if newlen != 0 {
                    if start < 0 {
                        start += srclen;
                    }
                    if start >= 0 {
                        let start = start.min(srclen) as usize;
                        let rest: Vec<char> = src[start..].to_vec();
                        if newlen < 0 {
                            newlen += rest.len() as i64;
                        }
                        let n = newlen.clamp(0, rest.len() as i64) as usize;
                        out = rest[..n].iter().collect();
                    }
                }
                self.set_var(p[0], out);
            }
            26 => {
                // EW_STRCMP
                let a = self.string(p[0]);
                let b = self.string(p[1]);
                let eq = if p[4] != 0 {
                    a == b
                } else {
                    a.to_lowercase() == b.to_lowercase()
                };
                return Ok(if eq { p[2] } else { p[3] });
            }
            27 => {
                // EW_READENVSTR
                let s = self.string(p[1]);
                let v = if p[2] != 0 {
                    std::env::var(&s).ok()
                } else {
                    Some(expand_env(&s))
                };
                match v {
                    Some(v) => self.set_var(p[0], v),
                    None => {
                        self.set_var(p[0], String::new());
                        self.error();
                    }
                }
            }
            28 => {
                // EW_INTCMP
                let a = self.int(p[0]);
                let b = self.int(p[1]);
                let unsigned = p[5] & 1 != 0;
                let (a, b) = if p[5] as i16 as i32 & 0x8000 != 0 {
                    (a, b)
                } else if unsigned {
                    (a as u32 as i64, b as u32 as i64)
                } else {
                    (a as i32 as i64, b as i32 as i64)
                };
                return Ok(if a < b {
                    p[3]
                } else if a > b {
                    p[4]
                } else {
                    p[2]
                });
            }
            29 => {
                // EW_INTOP
                let v = self.int(p[1]) as i32;
                let v2 = self.int(p[2]) as i32;
                let r = match p[3] {
                    0 => v.wrapping_add(v2),
                    1 => v.wrapping_sub(v2),
                    2 => v.wrapping_mul(v2),
                    3 => {
                        if v2 == 0 {
                            self.error();
                            0
                        } else {
                            v.wrapping_div(v2)
                        }
                    }
                    4 => v | v2,
                    5 => v & v2,
                    6 => v ^ v2,
                    7 => (v == 0) as i32,
                    8 => (v != 0 || v2 != 0) as i32,
                    9 => (v != 0 && v2 != 0) as i32,
                    10 => {
                        if v2 == 0 {
                            self.error();
                            0
                        } else {
                            v.wrapping_rem(v2)
                        }
                    }
                    11 => v.wrapping_shl(v2 as u32),
                    12 => v.wrapping_shr(v2 as u32),
                    13 => ((v as u32).wrapping_shr(v2 as u32)) as i32,
                    _ => v,
                };
                self.set_var(p[0], r.to_string());
            }
            30 => {
                let fmt = self.string(p[1]);
                let v = self.int(p[2]);
                self.set_var(p[0], format_int(&fmt, v));
            }
            31 => {
                // EW_PUSHPOP
                if p[2] != 0 {
                    let n = p[2] as usize;
                    if n < self.stack.len() {
                        let top = self.stack.len() - 1;
                        self.stack.swap(top, top - n);
                    } else {
                        self.error();
                    }
                } else if p[1] != 0 {
                    match self.stack.pop() {
                        Some(v) => self.set_var(p[0], v),
                        None => self.error(),
                    }
                } else {
                    let v = self.string(p[0]);
                    self.stack.push(v);
                }
            }
            32 => self.set_var(p[0], "0".into()), // FindWindow
            33 => {
                if p[0] >= 0 {
                    self.set_var(p[0], "0".into());
                }
            }
            34 => return Ok(p[2]), // IsWindow : jamais
            35 => self.set_var(p[0], "0".into()),
            36 | 37 | 39 => {}
            38 => self.set_var(p[0], "0".into()),
            40 => {
                // EW_SHELLEXEC : verbe, fichier, paramètres, affichage, masque
                // SEE_MASK (0x40 NOCLOSEPROCESS : ExecShellWait).
                let file = self.string(p[1]);
                let params = self.string(p[2]);
                let wait = p[4] & 0x40 != 0;
                let what = format!("{file} {params}").trim().to_string();
                if self.inst.is_none() {
                    self.skip(format!("programme non lancé (simulation) : {what}"));
                } else {
                    let dir = self.vars[V_OUTDIR].clone();
                    let outcome = super::run::program(&file, &params, &dir, wait, true);
                    self.note_run(&what, &outcome);
                    if matches!(outcome, super::run::Outcome::Failed(_)) {
                        self.error();
                    }
                }
            }
            41 => {
                // EW_EXECUTE : commande, variable du code de sortie (ou -1),
                // attente (ExecWait). Sans variable, un code non nul lève
                // le drapeau d'erreur.
                let line = self.string(p[0]);
                let wait = p[2] != 0;
                if self.inst.is_none() {
                    self.skip(format!(
                        "programme non lancé (simulation) : {}",
                        line.trim()
                    ));
                    if wait && p[1] >= 0 {
                        self.set_var(p[1], "0".into());
                    }
                } else {
                    let dir = self.vars[V_OUTDIR].clone();
                    let (outcome, _) = super::run::command_line(&line, &dir, wait, false);
                    self.note_run(line.trim(), &outcome);
                    use super::run::Outcome;
                    match outcome {
                        Outcome::Exited(code) if wait => {
                            if p[1] >= 0 {
                                self.set_var(p[1], code.to_string());
                            } else if code != 0 {
                                self.error();
                            }
                        }
                        Outcome::Failed(_) => self.error(),
                        // Ignoré ou toujours en cours : réussite supposée,
                        // pour que l'installation continue.
                        _ => {
                            if wait && p[1] >= 0 {
                                self.set_var(p[1], "0".into());
                            }
                        }
                    }
                }
            }
            42 | 43 => {
                self.set_var(p[1], "0".into());
                self.set_var(p[2], "0".into());
                self.error();
            }
            44 => {
                // EW_REGISTERDLL : greffon NSIS ou inscription COM.
                let dll = self.path(p[0]);
                let func = self.string(p[1]);
                let name = dll.rsplit('\\').next().unwrap_or("").to_string();
                let lang = crate::dlls::dialogs::session_lang();
                let known =
                    if self.in_plugins(&dll) && self.inst.is_some() && is_nsexec(&name, &func) {
                        Some(self.nsexec(&func))
                    } else if self.in_plugins(&dll) {
                        let admin =
                            crate::uac::level_of_file(self.stub) != crate::uac::Level::AsInvoker;
                        plugin_call_with(&name, &func, &mut self.stack, &lang, admin, &self.vars)
                    } else {
                        None
                    };
                match known {
                    Some(done) => {
                        for (var, value) in done.vars {
                            self.set_var(var, value);
                        }
                        if let Some(on) = done.fs_redirection {
                            self.fs_redirect_off = !on;
                        }
                        if let Some(note) = done.note {
                            self.skip(note);
                        }
                    }
                    None => {
                        self.skip(format!("greffon ignoré : {name}::{func}"));
                        if !self.in_plugins(&dll) {
                            self.error();
                        }
                    }
                }
            }
            45 => {
                // EW_CREATESHORTCUT
                let link = self.path(p[0]);
                let target = self.path(p[1]);
                let args = self.string(p[2]);
                let desc = self.string(p[5]);
                let workdir = if p[4] & 0x8000 != 0 {
                    String::new()
                } else {
                    self.vars[V_OUTDIR].clone()
                };
                if let Some(inst) = self.inst.as_deref_mut() {
                    if inst
                        .shortcut(&link, &target, &args, &workdir, &desc)
                        .is_err()
                    {
                        self.flags[F_ERROR] += 1;
                    }
                }
            }
            46 => {
                // EW_COPYFILES
                let from = self.string(p[0]);
                let to = self.string(p[1]);
                if let Some(inst) = self.inst.as_deref_mut() {
                    if !copy_files(inst, &from, &to) {
                        self.flags[F_ERROR] += 1;
                    }
                }
            }
            47 => {}
            48 => {
                // EW_WRITEINI
                if p[0] != 0 && p[1] != 0 && p[4] != 0 {
                    let sec = self.string(p[0]);
                    let key = self.string(p[1]);
                    let val = self.string(p[2]);
                    let file = self.path(p[3]);
                    if let Some(inst) = self.inst.as_deref_mut() {
                        if super::inno::write_ini(inst, &file, &sec, &key, &val).is_err() {
                            self.flags[F_ERROR] += 1;
                        }
                    }
                }
            }
            49 => {
                // EW_READINISTR
                let sec = self.string(p[1]);
                let key = self.string(p[2]);
                let file = self.path(p[3]);
                match read_ini(&file, &sec, &key) {
                    Some(v) => self.set_var(p[0], v),
                    None => {
                        self.set_var(p[0], String::new());
                        self.error();
                    }
                }
            }
            50 => {
                // EW_DELREG : (réservé), racine, clé, valeur, drapeaux (0 :
                // DeleteRegValue ; sinon DeleteRegKey, bit 1 : /ifempty).
                let root = self.hive(p[1]);
                let key = self.reg_view(super::reg_key(root, &self.string(p[2])));
                let name = self.string(p[3]);
                let only_if_empty = (p[4] >> 1) & 1 != 0;
                if let Some(inst) = self.inst.as_deref_mut() {
                    if p[4] == 0 {
                        inst.reg_delete_value(&key, &name);
                    } else if !key.to_lowercase().ends_with("\\software")
                        && key.matches('\\').count() >= 2
                        && (!only_if_empty || crate::dlls::advapi32::registry_key_is_empty(&key))
                    {
                        inst.reg_delete_tree(&key);
                    }
                    inst.flush_registry();
                }
            }
            51 => {
                // EW_WRITEREG
                let root = self.hive(p[0]);
                let key = self.reg_view(super::reg_key(root, &self.string(p[1])));
                let name = self.string(p[2]);
                let (kind, bytes, text) = match p[4] {
                    4 => {
                        let v = self.int(p[3]) as u32;
                        (4, v.to_le_bytes().to_vec(), v.to_string())
                    }
                    3 => {
                        let b = if self.inst.is_some() {
                            self.data.read(p[3] as u32).unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        (p[5] as u32, b, String::new())
                    }
                    _ => {
                        let s = self.string(p[3]);
                        let kind = if p[5] == 2 { 2 } else { 1 };
                        (kind, super::utf16z(&s), s)
                    }
                };
                self.note_uninstall_key(&key);
                self.reg
                    .insert((key.to_lowercase(), name.to_lowercase()), text);
                if let Some(inst) = self.inst.as_deref_mut() {
                    inst.reg_set(&key, &name, kind, bytes, true);
                }
            }
            52 => {
                // EW_READREGSTR : variable, racine, clé, valeur, DWORD voulu.
                let root = self.hive(p[1]);
                let key = super::reg_key(root, &self.string(p[2]));
                let name = self.string(p[3]);
                let want_int = p[4] != 0;
                match self.reg_read_view(&key, &name) {
                    Some((_, b)) => {
                        let v = if want_int && b.len() == 4 {
                            u32::from_le_bytes([b[0], b[1], b[2], b[3]]).to_string()
                        } else {
                            super::utf16_text(&b, true)
                        };
                        self.set_var(p[0], v);
                    }
                    None => {
                        self.set_var(p[0], String::new());
                        self.error();
                    }
                }
            }
            53 => {
                self.set_var(p[0], String::new());
                self.error();
            }
            54 => {
                // EW_FCLOSE : variable du numéro de fichier.
                let h = self.var_int(p[0]);
                self.files.remove(&h);
            }
            55 => {
                // EW_FOPEN : numéro (p0), accès (p1, GENERIC_READ/WRITE),
                // création (p2, CREATE_NEW…OPEN_ALWAYS), chemin (p3).
                let path = crate::paths::to_linux(&self.string(p[3]));
                let write = p[1] as u32 & 0x4000_0000 != 0;
                let existed = path.exists();
                let mut o = std::fs::OpenOptions::new();
                o.read(p[1] as u32 & 0x8000_0000 != 0 || !write)
                    .write(write);
                match p[2] {
                    1 => o.create_new(true),
                    2 => o.create(true).truncate(true),
                    4 => o.create(write),
                    5 => o.truncate(true),
                    _ => &mut o,
                };
                match o.open(&path) {
                    Ok(f) => {
                        let h = (0x7000..)
                            .find(|h| !self.files.contains_key(h))
                            .unwrap_or(0x7000);
                        self.files.insert(h, f);
                        self.set_var(p[0], h.to_string());
                        if write && !existed {
                            if let Some(inst) = self.inst.as_deref_mut() {
                                inst.note_file(&path);
                            }
                        }
                    }
                    Err(_) => {
                        self.set_var(p[0], String::new());
                        self.error();
                    }
                }
            }
            56 | 68 => {
                // EW_FPUTS (FileWrite, FileWriteByte) et EW_FPUTWS
                // (FileWriteUTF16LE, FileWriteWord) : numéro (p0), texte
                // (p1), p2 ≠ 0 : p1 est un nombre écrit sur 1 ou 2 octets.
                use std::io::Write;
                let h = self.var_int(p[0]);
                let text = self.string(p[1]);
                let wide = e[0] == 68;
                let bytes: Vec<u8> = match (p[2] != 0, wide) {
                    (true, false) => vec![hex_int(&text) as u8],
                    (true, true) => (hex_int(&text) as u16).to_le_bytes().to_vec(),
                    (false, false) => text.into_bytes(),
                    (false, true) => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
                };
                let ok = self
                    .files
                    .get_mut(&h)
                    .is_some_and(|f| f.write_all(&bytes).is_ok());
                if !ok {
                    self.error();
                }
            }
            57 | 69 => {
                // EW_FGETS (FileRead, FileReadByte) et EW_FGETWS : numéro
                // (p0), variable (p1), longueur maximale (p2), p3 ≠ 0 : un
                // seul octet ou mot, rendu en nombre.
                let h = self.var_int(p[0]);
                let max = match self.int(p[2]) {
                    n if n > 0 => n as usize,
                    _ => 1023,
                };
                let wide = e[0] == 69;
                let got = self
                    .files
                    .get_mut(&h)
                    .and_then(|f| read_nsis_line(f, wide, p[3] != 0, max));
                match got {
                    Some(v) => self.set_var(p[1], v),
                    None => {
                        self.set_var(p[1], String::new());
                        self.error();
                    }
                }
            }
            58 => {
                // EW_FSEEK : numéro (p0), décalage (p1), position rendue
                // (p2, variable ou -1), origine (p3 : SET, CUR, END).
                use std::io::{Seek, SeekFrom};
                let h = self.var_int(p[0]);
                let off = self.int(p[1]);
                let from = match p[3] {
                    1 => SeekFrom::Current(off),
                    2 => SeekFrom::End(off),
                    _ => SeekFrom::Start(off.max(0) as u64),
                };
                match self.files.get_mut(&h).map(|f| f.seek(from)) {
                    Some(Ok(pos)) => {
                        if p[2] >= 0 {
                            self.set_var(p[2], pos.to_string());
                        }
                    }
                    _ => self.error(),
                }
            }
            59 => {
                // EW_FINDCLOSE : variable du numéro de recherche.
                let h = hex_int(&self.vars.get(p[0] as usize).cloned().unwrap_or_default());
                self.finds.remove(&h);
            }
            60 => {
                // EW_FINDNEXT : nom suivant (p0), numéro de recherche (p1).
                let h = hex_int(&self.vars.get(p[1] as usize).cloned().unwrap_or_default());
                match self.finds.get_mut(&h).and_then(|it| it.next()) {
                    Some(name) => self.set_var(p[0], name),
                    None => {
                        self.set_var(p[0], String::new());
                        self.error();
                    }
                }
            }
            61 => {
                // EW_FINDFIRST : premier nom (p0), numéro (p1), motif (p2).
                // Les noms sont lus d'un coup, comme FindFirstFile les
                // donnerait (« . » et « .. » compris pour un dossier).
                let spec = self.string(p[2]);
                let mut names = find_files(&spec).into_iter();
                match names.next() {
                    Some(first) => {
                        let h = (0x5000..)
                            .find(|h| !self.finds.contains_key(h))
                            .unwrap_or(0x5000);
                        self.finds.insert(h, names);
                        self.set_var(p[0], first);
                        self.set_var(p[1], h.to_string());
                    }
                    None => {
                        self.set_var(p[0], String::new());
                        self.set_var(p[1], "0".into());
                        self.error();
                    }
                }
            }
            62 => {
                // EW_WRITEUNINSTALLER
                let mut name = self.path(p[0]);
                let b = name.as_bytes();
                if !(b.len() >= 2 && b[1] == b':') {
                    name = format!("{}\\{name}", self.vars[V_INSTDIR]);
                }
                if let Some(inst) = self.inst.as_deref_mut() {
                    match inst.write_file(&name, self.stub) {
                        Ok(path) => {
                            inst.manifest.files.retain(|f| f != &path);
                            inst.manifest.uninstaller = Some(path);
                        }
                        Err(_) => self.flags[F_ERROR] += 1,
                    }
                }
            }
            63 => {
                // EW_SECTIONSET
                let x = self.int(p[0]);
                if x < 0 || x as usize >= self.sections.len() {
                    self.error();
                } else if p[2] >= 0 {
                    let idx = (p[2] as usize).min(5);
                    let v = if idx == 0 {
                        self.string(self.sections[x as usize][0])
                    } else {
                        self.sections[x as usize][idx].to_string()
                    };
                    self.set_var(p[1], v);
                } else {
                    let idx = (-p[2] - 1) as usize;
                    if idx > 0 && idx < 6 {
                        let v = self.int(p[1]) as i32;
                        self.sections[x as usize][idx] = v;
                    }
                }
            }
            64 => {
                if p[3] != 0 && p[2] == 0 {
                    self.set_var(p[1], "0".into());
                }
            }
            65 => {
                // EW_GETOSINFO. Opération 1 (GETOSINFO_READMEMORY, utilisée
                // par GetWinVer et WinVer.nsh) : lit `cb` octets à `offset`
                // dans exec_flags_t (14 entiers) suivi de l'osinfo
                // { WVBuild, WVProd, WVSP, WVMin, WVMaj }. Sans elle, les
                // installeurs croyaient le système trop ancien (#799).
                let addr = self.int(p[2]);
                if p[3] == 1 && addr == 0 {
                    let value = os_info_read(&self.flags, self.int(p[4]) as u64);
                    self.set_var(p[1], value.to_string());
                } else {
                    self.set_var(p[1], String::new());
                    self.error();
                }
            }
            _ => {}
        }
        Ok(0)
    }

    /// N'efface que dans le dossier d'installation, les menus ou le Bureau.
    fn safe_to_delete(&self, win: &str) -> bool {
        let w = win.to_ascii_lowercase();
        let inst = self.vars[V_INSTDIR].to_ascii_lowercase();
        let roots = [
            inst.as_str(),
            &Folders::programs().to_ascii_lowercase(),
            &Folders::desktop().to_ascii_lowercase(),
            &self.vars[V_PLUGINSDIR].to_ascii_lowercase(),
        ]
        .map(|s| s.to_string());
        roots
            .iter()
            .any(|r| r.len() > 3 && w.starts_with(r.as_str()) && w.len() > r.len())
    }
}

fn file_exists(win: &str) -> bool {
    let path = crate::paths::to_linux(win);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.contains('*') || name.contains('?') {
        return path
            .parent()
            .and_then(|d| std::fs::read_dir(d).ok())
            .is_some_and(|rd| {
                rd.flatten()
                    .any(|e| super::wildcard(&name, &e.file_name().to_string_lossy()))
            });
    }
    path.exists()
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) => {
                let name = &after[..j];
                let v = match name.to_ascii_uppercase().as_str() {
                    "PROGRAMFILES" | "PROGRAMW6432" => "C:\\Program Files".to_string(),
                    "PROGRAMFILES(X86)" => "C:\\Program Files (x86)".to_string(),
                    "SYSTEMROOT" | "WINDIR" => "C:\\windows".to_string(),
                    "APPDATA" => crate::paths::profile_path("AppData\\Roaming"),
                    "LOCALAPPDATA" => crate::paths::profile_path("AppData\\Local"),
                    "TEMP" | "TMP" => Folders::temp().to_string(),
                    "USERPROFILE" | "HOMEDRIVE" => "C:".to_string(),
                    _ => std::env::var(name).unwrap_or_else(|_| format!("%{name}%")),
                };
                out.push_str(&v);
                rest = &after[j + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn format_int(fmt: &str, v: i64) -> String {
    // Formats usuels d'IntFmt : %d %u %x %X %c, largeur et zéros.
    let Some(i) = fmt.find('%') else {
        return fmt.to_string();
    };
    let spec: String = fmt[i + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || "-0lI".contains(*c))
        .collect();
    let conv = fmt[i + 1 + spec.len()..].chars().next().unwrap_or('d');
    let zero = spec.starts_with('0');
    let width: usize = spec
        .trim_start_matches(['0', '-'])
        .trim_end_matches(['l', 'I'])
        .parse()
        .unwrap_or(0);
    let body = match conv {
        'x' => format!("{:x}", v as u32),
        'X' => format!("{:X}", v as u32),
        'u' => format!("{}", v as u32),
        'c' => char::from_u32(v as u32)
            .map(String::from)
            .unwrap_or_default(),
        _ => format!("{}", v as i32),
    };
    let padded = if body.len() < width {
        let pad = if zero { '0' } else { ' ' };
        std::iter::repeat_n(pad, width - body.len()).collect::<String>() + &body
    } else {
        body
    };
    let end = i + 1 + spec.len() + conv.len_utf8();
    format!("{}{}{}", &fmt[..i], padded, fmt.get(end..).unwrap_or(""))
}

fn read_ini(file: &str, sec: &str, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(crate::paths::to_linux(file)).ok()?;
    let mut in_sec = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_sec = t.trim_matches(['[', ']']).eq_ignore_ascii_case(sec);
        } else if in_sec {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Lit l'en-tête et prépare l'accès aux données.
fn load(data: &[u8]) -> Result<(Script, Data<'_>, usize), String> {
    let fh = find_header(data).ok_or("en-tête NSIS introuvable")?;
    load_at(data, fh)
}

/// Le lecteur NSIS de Winlux sait-il lire cet installateur ? Seul l'en-tête
/// est décompressé. Sinon, l'installateur est lancé tel quel (#1133).
pub fn readable(data: &[u8]) -> Result<(), String> {
    load(data).map(|_| ())
}

/// Le corps est-il un flux « solide » ? (voir `load_at`)
fn is_solid(body: &[u8], first: u32, header_len: usize) -> bool {
    match guess_method(body) {
        Method::Lzma | Method::LzmaFilter => true,
        Method::Bzip2 => !blocks_header_reads(body, first, header_len),
        _ => false,
    }
}

/// Vrai quand `body` se lit en blocs séparés : un en-tête stocké de la
/// bonne longueur, ou un bloc compressé dont la longueur tient dans le
/// fichier et qui rend `header_len` octets (#1669).
fn blocks_header_reads(body: &[u8], first: u32, header_len: usize) -> bool {
    if first as usize == header_len && body.len() >= 4 + header_len {
        return true;
    }
    let size = (first & 0x7FFF_FFFF) as usize;
    if first & 0x8000_0000 == 0 || size >= body.len() {
        return false;
    }
    let Some(raw) = body.get(4..4 + size) else {
        return false;
    };
    let Ok(mut r) = decoder(guess_method(raw), raw) else {
        return false;
    };
    let mut h = vec![0u8; header_len];
    r.read_exact(&mut h).is_ok()
}

fn load_at(data: &[u8], fh: usize) -> Result<(Script, Data<'_>, usize), String> {
    let flags = le_u32(data, fh).unwrap_or(0);
    if flags & 1 != 0 {
        return Err("ce fichier est un désinstalleur NSIS".into());
    }
    let header_len = le_u32(data, fh + 20).ok_or("en-tête tronqué")? as usize;
    let total = le_u32(data, fh + 24).ok_or("en-tête tronqué")? as usize;
    // L'en-tête (pages, sections, entrées, chaînes) fait quelques centaines
    // de Kio au plus : une valeur démesurée est un fichier corrompu.
    if header_len == 0 || header_len > 64 << 20 {
        return Err("en-tête NSIS invraisemblable".into());
    }
    let start = fh + 28;
    let end = (fh + total).min(data.len());
    let body = data.get(start..end).ok_or("installateur tronqué")?;
    let first = le_u32(body, 0).ok_or("installateur tronqué")?;
    // Un flux solide commence tout de suite par ses données compressées ;
    // en blocs séparés, chaque bloc est précédé de sa longueur. Un flux
    // bzip2 solide commence par 0x31 (#1203), mais une longueur de bloc
    // dont l'octet de poids faible vaut 0x31 aussi (#1669) : la lecture en
    // blocs l'emporte dès qu'elle rend l'en-tête entier.
    let solid = is_solid(body, first, header_len);
    let (header, mut data_src) =
        if !solid && first & 0x8000_0000 != 0 && ((first & 0x7FFF_FFFF) as usize) < body.len() {
            // Blocs séparés, en-tête compressé.
            let size = (first & 0x7FFF_FFFF) as usize;
            let method = guess_method(&body[4..]);
            let mut r = decoder(method, &body[4..4 + size]).map_err(|e| e.to_string())?;
            let mut h = vec![0u8; header_len];
            r.read_exact(&mut h).map_err(|e| format!("en-tête : {e}"))?;
            (
                h,
                Data::Blocks {
                    raw: &body[4 + size..],
                    method,
                },
            )
        } else if first as usize == header_len {
            // En-tête stocké sans compression.
            let h = body
                .get(4..4 + header_len)
                .ok_or("en-tête tronqué")?
                .to_vec();
            (
                h,
                Data::Blocks {
                    raw: &body[4 + header_len..],
                    method: Method::Stored,
                },
            )
        } else {
            // Compression « solide ».
            let method = guess_method(body);
            let mut r = decoder(method, body).map_err(|e| e.to_string())?;
            let mut len = [0u8; 4];
            r.read_exact(&mut len)
                .map_err(|e| format!("en-tête : {e}"))?;
            let hlen = u32::from_le_bytes(len) as usize;
            if hlen != header_len {
                return Err("compression NSIS non reconnue".into());
            }
            let mut h = vec![0u8; header_len];
            r.read_exact(&mut h).map_err(|e| format!("en-tête : {e}"))?;
            (
                h,
                Data::Solid {
                    raw: body,
                    method,
                    reader: Some(r),
                    pos: 4 + header_len as u64,
                    base: 4 + header_len as u64,
                    cache: std::collections::HashMap::new(),
                    cached: 0,
                    restarts: 0,
                    wanted: std::collections::HashMap::new(),
                },
            )
        };
    if let Data::Solid { .. } = &data_src {
    } else if let Data::Blocks { method, .. } = &mut data_src {
        if *method == Method::Stored {
            // Données compressées malgré un en-tête stocké : détecté au vol.
            *method = Method::Deflate;
        }
    }
    // Installateur 64 bits (Freeciv 3.2) : chaque bloc est un décalage de 8
    // octets suivi d'un nombre de 4, et les champs suivants avancent de 32.
    let wide = is_64bit_stub(&data[..fh]);
    let (blocks, shift) = read_blocks(&header, wide)?;
    if blocks[NB_PAGES].0 < 68 + shift
        || blocks[NB_ENTRIES].0 >= header.len()
        || blocks[NB_STRINGS].0 >= header.len()
    {
        return Err("format NSIS non pris en charge (NSIS 3 32 bits attendu)".into());
    }
    // Chaînes Unicode : la table commence par un caractère nul sur 2 octets
    // et contient beaucoup d'octets nuls aux positions impaires.
    let strs = &header[blocks[NB_STRINGS].0..blocks[NB_LANGTABLES].0.max(blocks[NB_STRINGS].0)];
    let sample = &strs[..strs.len().min(4096)];
    let zeros_odd = sample
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|&&b| b == 0)
        .count();
    let unicode = sample.len() >= 4 && zeros_odd * 2 > sample.len() / 2 * 3 / 2;
    let nsis2 = !unicode && ansi_nsis2(strs);
    // Taille d'une section : (entrées - sections) / nombre.
    let (soff, snum) = blocks[NB_SECTIONS];
    let section_size = (blocks[NB_ENTRIES].0.saturating_sub(soff))
        .checked_div(snum)
        .unwrap_or(24);
    // Table de langue : celle de l'utilisateur, sinon l'anglais, sinon la première.
    let langtable_size = le_u32(&header, 100 + shift).unwrap_or(0) as usize;
    let (loff, lnum) = blocks[NB_LANGTABLES];
    let want = super::user_language();
    let ids: Vec<u16> = (0..lnum)
        .map(|i| {
            let p = loff + i * langtable_size;
            header
                .get(p..p + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .unwrap_or(0)
        })
        .collect();
    let pick = ids
        .iter()
        .position(|&id| id == want)
        .or_else(|| ids.iter().position(|&id| id & 0x3FF == want & 0x3FF))
        .or_else(|| ids.iter().position(|&id| id == 0x0409))
        .unwrap_or(0);
    let script = Script {
        header,
        unicode,
        blocks,
        lang_table: pick * langtable_size,
        lang_id: ids.get(pick).copied().unwrap_or(0x0409),
        section_size,
        shift,
        nsis2,
    };
    Ok((script, data_src, fh))
}

/// Table de chaînes ANSI écrite par NSIS 2 (Hedgewars 1.0.0, #1194). Une
/// variable ou une chaîne de langue y est un code suivi de deux octets dont
/// le bit haut est mis : 253 ou 255 en NSIS 2, 3 ou 1 en NSIS 3. On compte
/// les deux formes ; un « ü » ou un « ÿ » du texte n'est presque jamais
/// suivi de deux octets hauts.
fn ansi_nsis2(strs: &[u8]) -> bool {
    let count = |codes: [u8; 2]| {
        strs.windows(3)
            .filter(|w| codes.contains(&w[0]) && w[1] >= 0x80 && w[2] >= 0x80)
            .count()
    };
    let (v2, v3) = (count([253, 255]), count([1, 3]));
    v2 >= 4 && v3 * 16 < v2
}

/// Nombre de lectures de chaque position de données par les EW_EXTRACTFILE
/// du script (#1197).
fn extract_reads(script: &Script) -> std::collections::HashMap<u32, u32> {
    let mut n = std::collections::HashMap::new();
    let mut i = 0;
    while let Some(e) = script.entry(i) {
        if e[0] == 20 {
            *n.entry(e[3] as u32).or_insert(0) += 1;
        }
        i += 1;
    }
    n
}

/// Type de page `PWP_LICENSE` (en-tête NSIS 3, `page.wndproc_id`).
const PWP_LICENSE: i32 = 0;

impl Script {
    /// Texte de licence : pas de limite de 4 Kio, codes de
    /// variables ignorés, caractères échappés (code 4) gardés.
    fn long_string(&self, ptr: i32) -> String {
        let ptr = if ptr < 0 {
            self.lang_offset(-(ptr + 1))
        } else {
            ptr
        };
        if ptr < 0 {
            return String::new();
        }
        let mut i = ptr as usize;
        // Texte de licence : le premier caractère donne son format pour le
        // contrôle d'édition (texte ou RTF, Unicode). Il n'est ni un code
        // de variable ni du contenu (#2124).
        let first = self.ch(i);
        if first != 0 && first < 0x20 && !matches!(first, 9 | 10 | 13) {
            i += 1;
        }
        let mut units = Vec::new();
        while units.len() < 8 << 20 {
            let c = self.ch(i);
            i += 1;
            if c == 0 {
                break;
            }
            match self.code(c) {
                4 => {
                    units.push(self.ch(i));
                    i += 1;
                }
                1..=3 => i += if self.unicode { 1 } else { 2 },
                _ => units.push(c),
            }
        }
        if self.unicode {
            String::from_utf16_lossy(&units)
        } else {
            units.iter().map(|&u| cp1252(u as u8)).collect()
        }
    }
}

/// Texte de la page de licence (`LicenseData`) de l'installateur (#2124).
/// Une page compte 16 entiers : `dlg_id`, `wndproc_id`, trois fonctions,
/// `flags`, cinq textes de boutons et de titre, puis `parms[5]`, dont
/// `parms[1]` désigne la chaîne de licence.
pub fn license(data: &[u8]) -> Option<String> {
    let (script, _, _) = load(data).ok()?;
    let (off, num) = script.blocks[NB_PAGES];
    let size = script.blocks[NB_SECTIONS]
        .0
        .saturating_sub(off)
        .checked_div(num)
        .unwrap_or(0);
    if size < 64 {
        return None;
    }
    (0..num.min(64))
        .map(|k| off + k * size)
        .filter(|&p| script.int(p + 4) == PWP_LICENSE)
        .map(|p| script.long_string(script.int(p + 48)))
        .map(|t| super::license::from_text(&t))
        .find(|t| !t.trim().is_empty())
}

/// Exécute .onInit puis les sections cochées. `inst` absent : simulation
/// (pour lire le nom et le dossier sans rien écrire).
fn execute(
    data: &[u8],
    path: &Path,
    opts: &Options,
    inst: Option<&mut Installer>,
) -> Result<Executed, String> {
    let (script, mut data_src, fh) = load(data)?;
    if let Data::Solid { wanted, .. } = &mut data_src {
        *wanted = extract_reads(&script);
    }
    let h = &script;
    let mut vars = vec![String::new(); 64];
    let exe = crate::paths::to_windows(path);
    let (exedir, exefile) = exe
        .rsplit_once('\\')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap_or_default();
    let temp = Folders::temp().to_string();
    let plugins_dir = if inst.is_some() {
        let d = crate::paths::setup_work_dir("nsis");
        let _ = std::fs::create_dir_all(&d);
        Some(d)
    } else {
        None
    };
    vars[V_CMDLINE] = format!("\"{exe}\"");
    vars[V_EXEDIR] = exedir;
    vars[V_EXEPATH] = exe.clone();
    vars[V_EXEFILE] = exefile;
    vars[V_TEMP] = temp.clone();
    vars[V_LANGUAGE] = script.lang_id.to_string();
    vars[V_PLUGINSDIR] = plugins_dir
        .as_ref()
        .map(|d| crate::paths::to_windows(d))
        .unwrap_or_else(|| format!("{temp}\\nsWinlux.tmp"));
    let mut sections = Vec::new();
    let (soff, snum) = script.blocks[NB_SECTIONS];
    for i in 0..snum {
        let b = soff + i * script.section_size;
        let mut s = [0i32; 6];
        for (k, v) in s.iter_mut().enumerate() {
            *v = script.int(b + 4 * k);
        }
        sections.push(s);
    }
    let stub = &data[..fh];
    let mut vm = Vm {
        s: &script,
        data: data_src,
        stub,
        inst,
        vars,
        flags: [0; 16],
        last_flags: [0; 16],
        stack: Vec::new(),
        sections,
        steps: 0,
        depth: 0,
        reg: HashMap::new(),
        uninstall_ids: Vec::new(),
        skipped: Vec::new(),
        fs_redirect_off: false,
        files: HashMap::new(),
        finds: HashMap::new(),
        silent: opts.silent,
    };
    vm.flags[F_SILENT] = 1;
    // Dossier par défaut (InstallDir, ou InstallDirRegKey s'il existe).
    let hsize = h.blocks[NB_PAGES].0;
    let dir_ptr = h.int(hsize - 20);
    let mut instdir = vm.path(dir_ptr);
    let reg_key_ptr = h.field(72);
    if reg_key_ptr > 0 {
        let root = vm.hive(h.field(68));
        let key = super::reg_key(root, &vm.string(reg_key_ptr));
        let name = vm.string(h.field(76));
        if let Some((_, b)) = vm.reg_read_view(&key, &name) {
            let v = super::utf16_text(&b, true);
            if !v.is_empty() {
                instdir = v.trim_matches('"').trim_end_matches('\\').to_string();
            }
        }
    }
    vm.vars[V_INSTDIR] = instdir;
    // .onInit
    let on_init = h.field(108);
    if on_init >= 0 {
        match vm.run(on_init as i64) {
            Err(Stop::Quit) => {
                return Err("l'installateur s'est arrêté pendant son initialisation".into())
            }
            Err(Stop::Abort) | Ok(()) => {}
        }
    }
    if let Some(d) = &opts.dir {
        vm.vars[V_INSTDIR] = d.clone();
    }
    vm.vars[V_OUTDIR] = vm.vars[V_INSTDIR].clone();
    vm.vars[V_OUTDIR2] = vm.vars[V_INSTDIR].clone();
    let instdir = vm.vars[V_INSTDIR].clone();
    {
        // Sections cochées, dans l'ordre (sans écriture en simulation).
        let list = vm.sections.clone();
        for (i, s) in list.iter().enumerate() {
            let flags = vm.sections[i][2];
            let code = s[3];
            if flags & 1 == 0 || flags & 6 != 0 || code < 0 {
                continue;
            }
            vm.flags[F_ERROR] = 0;
            match vm.run(code as i64) {
                Ok(()) => {}
                Err(Stop::Abort) => {
                    return Err("l'installateur a interrompu l'installation".into());
                }
                Err(Stop::Quit) => break,
            }
        }
    }
    // Nom, version, éditeur : inscription « Uninstall » du script.
    let id = vm.uninstall_ids.first().cloned().unwrap_or_default();
    let ukey = format!(
        "hklm\\software\\microsoft\\windows\\currentversion\\uninstall\\{}",
        id.to_lowercase()
    );
    let get = |vm: &Vm, n: &str| -> String {
        for root in ["hklm", "hkcu"] {
            let k = ukey.replacen("hklm", root, 1);
            // Clé écrite dans la vue 32 bits d'abord (#2883).
            for k in [vm.reg_view(k.clone()).to_lowercase(), k] {
                if let Some(v) = vm.reg.get(&(k, n.to_lowercase())) {
                    return v.clone();
                }
            }
        }
        String::new()
    };
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    // LANG_NAME : « Name » du script, pour l'assistant (#1210).
    let (name, display) = product_names(&vm.string(-3), &get(&vm, "DisplayName"), &stem);
    // Sans DisplayVersion ni Publisher : les ressources de version de
    // l'installateur (VIProductVersion, VIAddVersionKey), Luanti (#1259).
    let version = or_version_key(get(&vm, "DisplayVersion"), stub, "ProductVersion");
    let publisher = or_version_key(get(&vm, "Publisher"), stub, "CompanyName");
    // Dossier posé par une section et non par l'en-tête ou .onInit (#1259).
    let instdir = final_instdir(&instdir, &vm.vars[V_INSTDIR]);
    let skipped = std::mem::take(&mut vm.skipped);
    let ids = vm.uninstall_ids.clone();
    if let Some(d) = plugins_dir {
        let _ = std::fs::remove_dir_all(d);
    }
    Ok(Executed {
        name,
        display,
        version,
        publisher,
        instdir,
        ids,
        skipped,
    })
}

/// `value`, ou à défaut la chaîne `key` des ressources de version de l'exe.
fn or_version_key(value: String, exe: &[u8], key: &str) -> String {
    if !value.trim().is_empty() {
        return value;
    }
    crate::netports::version_string(exe, key)
        .map(|v| v.trim().to_string())
        .unwrap_or_default()
}

/// Dossier d'installation retenu : celui d'avant les sections, sauf s'il
/// était vide et qu'une section l'a posé (Luanti : `StrCpy $INSTDIR` dans
/// sa section, #1259).
fn final_instdir(before: &str, after: &str) -> String {
    if before.trim().is_empty() {
        after.trim().to_string()
    } else {
        before.to_string()
    }
}

/// Ce qu'une exécution du script a appris du programme.
struct Executed {
    /// Nom montré par l'assistant : « Name » du script.
    name: String,
    /// Nom de la liste des applications : DisplayName de la clé Uninstall.
    display: String,
    version: String,
    publisher: String,
    instdir: String,
    ids: Vec<String>,
    skipped: Vec<String>,
}

/// (nom de l'assistant, nom de la liste des applications). L'assistant
/// montre le « Name » du script, comme Windows : un DisplayName comme
/// « Naev (remove only) » ne vaut que pour la liste des applications
/// (#1210). Chacun prend l'autre à défaut, puis le nom du fichier.
fn product_names(script_name: &str, display_name: &str, stem: &str) -> (String, String) {
    let script_name = script_name.trim();
    let display_name = display_name.trim();
    let pick = |first: &str, second: &str| {
        [first, second, stem]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default()
            .to_string()
    };
    (
        pick(script_name, display_name),
        pick(display_name, script_name),
    )
}

pub fn info(data: &[u8], path: &Path) -> Result<Info, String> {
    let run = execute(data, path, &Options::default(), None)?;
    Ok(Info {
        kind: Kind::Nsis,
        name: run.name,
        version: run.version,
        publisher: run.publisher,
        default_dir: run.instdir,
    })
}

pub fn install(
    data: &[u8],
    path: &Path,
    opts: &Options,
    inst: &mut Installer,
) -> Result<(), String> {
    let Executed {
        name,
        display,
        version,
        publisher,
        instdir: dir,
        ids,
        skipped,
    } = execute(data, path, opts, Some(inst))?;
    for s in &skipped {
        inst.log.log(s);
    }
    inst.adopt_untracked_files();
    inst.log.log(&format!("{name} {version} (NSIS) vers {dir}"));
    inst.manifest.name = display;
    inst.manifest.version = version;
    inst.manifest.publisher = publisher;
    inst.manifest.location = dir;
    if let Some(id) = ids.first() {
        inst.manifest.id = id.clone();
        // Sous Wow6432Node pour un installateur x86 (#2883).
        let uk_m = format!(
            "\\microsoft\\windows\\currentversion\\uninstall\\{}",
            id.to_lowercase()
        );
        // Clé réellement utilisée (HKLM ou HKCU).
        let key = inst
            .manifest
            .keys
            .iter()
            .find(|k| k.ends_with(&uk_m))
            .cloned()
            .unwrap_or_else(|| format!("hklm\\{uk_m}"));
        inst.manifest.uninstall_key = key;
    }
    Ok(())
}

fn is_nsexec(dll: &str, func: &str) -> bool {
    dll.to_ascii_lowercase().trim_end_matches(".dll") == "nsexec"
        && matches!(
            func.to_ascii_lowercase().as_str(),
            "exec" | "exectolog" | "exectostack"
        )
}

/// Clé vue par le script. Comme tout programme 32 bits, un installateur
/// x86 lit et écrit `HKLM\Software\…` sous Wow6432Node, sauf après
/// SetRegView 64 ; un installateur x64 y entre par SetRegView 32
/// (Registry Redirector, #2883). `view` : `exec_flags.alter_reg_view`.
fn key_in_view(key: String, view: i32, x86: bool) -> String {
    let v = view as u32;
    let want32 = v & 0x200 != 0 || (v & 0x100 == 0 && x86);
    if !want32 {
        return key;
    }
    crate::wow32::wow_path(&key).unwrap_or(key)
}

/// Lecture de `key` vue comme `view`. Une clé d'éditeur absente de la vue
/// 32 bits reste introuvable, comme sous Windows : la clé d'une
/// installation x64 ne décide pas du dossier d'une x86 (#2883). Seules les
/// clés système (`Software\Microsoft`), que Winlux pose sans double 32
/// bits, retombent sur la vue 64 bits, comme dans `registry_view`.
fn read_in_view<T>(key: &str, view: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
    if view != key {
        if let Some(v) = read(view) {
            return Some(v);
        }
        if !key
            .to_ascii_lowercase()
            .starts_with("hklm\\software\\microsoft\\")
        {
            return None;
        }
    }
    read(key)
}

/// Table des huit blocs de l'en-tête (décalage, nombre) et décalage des
/// champs qui la suivent. En 64 bits, chaque décalage occupe 8 octets
/// (#1166).
fn read_blocks(header: &[u8], wide: bool) -> Result<([(usize, usize); 8], usize), String> {
    let (stride, shift) = if wide { (12, 32) } else { (8, 0) };
    let mut blocks = [(0usize, 0usize); 8];
    for (i, b) in blocks.iter_mut().enumerate() {
        let at = 4 + stride * i;
        let off = le_u32(header, at).unwrap_or(0) as usize;
        let num = le_u32(header, at + stride - 4).unwrap_or(0) as usize;
        if wide && le_u32(header, at + 4).unwrap_or(0) != 0 {
            return Err("format NSIS non pris en charge (en-tête 64 bits invraisemblable)".into());
        }
        *b = (off, num);
    }
    Ok((blocks, shift))
}

/// Machine (IMAGE_FILE_MACHINE_*) de l'exécutable de l'installateur.
fn stub_machine(stub: &[u8]) -> Option<u16> {
    let at = |o: usize, n: usize| stub.get(o..o + n);
    let pe = at(0x3C, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)?;
    if at(pe, 4) != Some(b"PE\0\0") {
        return None;
    }
    at(pe + 4, 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

/// Vrai si l'exécutable de l'installateur est un PE x86 (IMAGE_FILE_MACHINE_I386).
fn is_x86_stub(stub: &[u8]) -> bool {
    stub_machine(stub) == Some(0x014C)
}

/// Installateur 64 bits (AMD64 ou ARM64) : en-tête à blocs larges (#1166).
fn is_64bit_stub(stub: &[u8]) -> bool {
    matches!(stub_machine(stub), Some(0x8664 | 0xAA64))
}

/// Effet d'un System::Call sur la redirection WOW64 du système de
/// fichiers : Wow64EnableWow64FsRedirection(i0|i1), Wow64Disable… et
/// Wow64Revert….
fn fs_redirection_call(call: &str) -> Option<bool> {
    let c = call.to_ascii_lowercase().replace(' ', "");
    if c.contains("wow64disablewow64fsredirection") {
        return Some(false);
    }
    if c.contains("wow64revertwow64fsredirection") {
        return Some(true);
    }
    let rest = &c[c.find("wow64enablewow64fsredirection")? + 29..];
    if rest.starts_with("(i0") || rest.starts_with("(b0") {
        Some(false)
    } else {
        Some(true)
    }
}

/// Opérations de System::Int64Op (comparaisons et opérateurs logiques
/// rendent 1 ou 0 ; division par zéro : 0).
fn int64_op(a: i64, op: &str, b: i64) -> i64 {
    match op {
        "+" => a.wrapping_add(b),
        "-" => a.wrapping_sub(b),
        "*" => a.wrapping_mul(b),
        "/" => a.checked_div(b).unwrap_or(0),
        "%" => a.checked_rem(b).unwrap_or(0),
        "<<" => a.wrapping_shl(b as u32),
        ">>" => a.wrapping_shr(b as u32),
        ">>>" => ((a as u64).wrapping_shr(b as u32)) as i64,
        "&" => a & b,
        "|" => a | b,
        "^" => a ^ b,
        "~" => !a,
        "!" => i64::from(a == 0),
        "&&" => i64::from(a != 0 && b != 0),
        "||" => i64::from(a != 0 || b != 0),
        "<" => i64::from(a < b),
        ">" => i64::from(a > b),
        "=" => i64::from(a == b),
        _ => 0,
    }
}
/// Noms trouvés par FindFirstFile pour un motif Windows (« C:\dir\* »,
/// « C:\dir\*.dll », ou un chemin exact) : « . » et « .. » d'abord quand
/// le motif les accepte et que le dossier n'est pas une racine, puis les
/// entrées du dossier dans l'ordre des noms.
fn find_files(spec: &str) -> Vec<String> {
    let (dir, pattern) = match spec.rfind('\\') {
        Some(i) => (&spec[..i], &spec[i + 1..]),
        None => ("", spec),
    };
    if pattern.is_empty() {
        return Vec::new();
    }
    // « *.* » prend aussi les noms sans point, comme sous Windows.
    let pattern = if pattern == "*.*" { "*" } else { pattern };
    let linux = crate::paths::to_linux(if dir.is_empty() { "." } else { dir });
    let Ok(entries) = std::fs::read_dir(&linux) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| super::wildcard(pattern, n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    let root = dir.len() <= 2;
    let dots = ["..", "."]
        .into_iter()
        .filter(|d| !root && super::wildcard(pattern, d));
    for d in dots {
        names.insert(0, d.to_string());
    }
    names
}

/// CopyFiles (SHFileOperation FO_COPY) : la source est un fichier, un
/// dossier (copié avec son contenu) ou un motif dans un dossier
/// (« $EXEDIR\core\* » de l'installeur de Thunderbird). Si la destination
/// est un dossier existant, ou si la source est un motif, les éléments
/// vont dedans ; sinon la destination est le nom de la copie. Faux si rien
/// n'a été copié ou si une copie a échoué.
fn copy_files(inst: &mut Installer, from: &str, to: &str) -> bool {
    fn copy_tree(inst: &mut Installer, src: &Path, target: &Path) -> bool {
        if src.is_dir() {
            if inst.mkdirs(target).is_err() {
                return false;
            }
            let Ok(entries) = std::fs::read_dir(src) else {
                return false;
            };
            let mut ok = true;
            for e in entries.flatten() {
                ok &= copy_tree(inst, &e.path(), &target.join(e.file_name()));
            }
            ok
        } else if std::fs::copy(src, target).is_ok() {
            inst.note_file(target);
            true
        } else {
            false
        }
    }
    let (dir, pattern) = match from.rfind('\\') {
        Some(i) if from[i + 1..].contains(['*', '?']) => (&from[..i], Some(&from[i + 1..])),
        _ => (from, None),
    };
    let dest = crate::paths::to_linux(to);
    let sources: Vec<PathBuf> = match pattern {
        None => vec![crate::paths::to_linux(dir)],
        Some(pat) => {
            let mut v: Vec<PathBuf> = std::fs::read_dir(crate::paths::to_linux(dir))
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| super::wildcard(pat, &e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect();
            v.sort();
            v
        }
    };
    if sources.is_empty() || !sources.iter().all(|s| s.exists()) {
        return false;
    }
    let into = pattern.is_some() || dest.is_dir();
    if into && inst.mkdirs(&dest).is_err() {
        return false;
    }
    let mut ok = true;
    for src in &sources {
        let target = if into {
            dest.join(src.file_name().unwrap_or_default())
        } else {
            dest.clone()
        };
        ok &= copy_tree(inst, src, &target);
    }
    ok
}

/// Où un System::Call range une sortie : variable ($0-$9 = 0-9,
/// $R0-$R9 = 10-19) ou pile.
#[derive(Debug, PartialEq)]
enum CallDest {
    Var(i32),
    Stack,
}

/// Un System::Call lu : nom de la fonction (en minuscules), ou pour une
/// opération sur une structure (« *ptr(champs) ») l'adresse donnée
/// (`Some("")` : nouvelle structure) ; puis source et destination de
/// chaque paramètre et destination de la valeur de retour.
#[derive(Debug, PartialEq)]
struct SystemCall {
    name: String,
    structure: Option<String>,
    params: Vec<(Option<String>, Option<CallDest>)>,
    ret: Option<CallDest>,
}

/// Lit « dll::Fonction(type source destination, …)type .destination ?options »
/// (syntaxe du greffon System de NSIS). Une source « . » est absente.
fn parse_system_call(call: &str) -> SystemCall {
    let (head, params, ret) = match (call.find('('), call.rfind(')')) {
        (Some(a), Some(b)) if b > a => (&call[..a], &call[a + 1..b], &call[b + 1..]),
        _ => (call, "", ""),
    };
    let head = head.trim();
    let structure = head
        .strip_prefix('*')
        .filter(|_| !head.contains("::"))
        .map(|p| p.trim().to_string());
    let name = head
        .rsplit("::")
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let mut parts = Vec::new();
    let (mut depth, mut quoted, mut start) = (0, None::<char>, 0);
    for (i, c) in params.char_indices() {
        match (quoted, c) {
            (Some(q), _) if c == q => quoted = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quoted = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(&params[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if !params.trim().is_empty() {
        parts.push(&params[start..]);
    }
    let ret = ret.split('?').next().unwrap_or("");
    SystemCall {
        name,
        structure,
        params: parts.iter().map(|p| split_call_param(p)).collect(),
        ret: split_call_param(ret).1,
    }
}

thread_local! {
    /// Structures créées par « System::Call '*(…)' » : adresse fictive →
    /// valeurs des champs. Assez pour les scripts qui remplissent une
    /// structure, la passent à une fonction simulée puis la relisent.
    static SYSTEM_STRUCTS: RefCell<(u64, HashMap<u64, Vec<String>>)> =
        RefCell::new((0x10_0000, HashMap::new()));
}

/// Valeur d'une source : nombre ou texte littéral, variable ($0-$9 « r0 »,
/// $R0-$R9 « R0 »), ou valeur retirée de la pile (« s », déjà lue).
fn call_source(source: &str, vars: &[String], popped: &mut impl Iterator<Item = String>) -> String {
    let var = |i: usize| vars.get(i).cloned().unwrap_or_default();
    match source.as_bytes() {
        [b's'] => popped.next().unwrap_or_default(),
        [b'n'] => "0".into(),
        [b'r', d] if d.is_ascii_digit() => var((d - b'0') as usize),
        [b'R', d] if d.is_ascii_digit() => var((d - b'0') as usize + 10),
        [q, .., e] if matches!(q, b'"' | b'\'' | b'`') && q == e => {
            source[1..source.len() - 1].into()
        }
        _ => source.to_string(),
    }
}

/// OSVERSIONINFOEXW d'un Windows 10 22H2 64 bits (poste de travail) :
/// taille, version 10.0.19045, plate-forme NT, pas de service pack.
fn os_version_info(size: &str) -> Vec<String> {
    let size = if size.is_empty() { "284" } else { size };
    [size, "10", "0", "19045", "2", "", "0", "0", "0", "1", "0"]
        .map(String::from)
        .to_vec()
}

/// Source et destination d'un paramètre : « i 10 », « ps », « *i.r0 »,
/// « *i0s », « i .s ».
fn split_call_param(p: &str) -> (Option<String>, Option<CallDest>) {
    let p = p.trim();
    let structure = p.trim_start_matches('*').starts_with('&');
    let mut rest = p.trim_start_matches(['*', '&']);
    // Type : une lettre (i, p, l, b, h, t, w, m, g, k), suivie d'une
    // taille pour les types de structure (&l4, &i2…).
    match rest.chars().next() {
        Some(c) if c.is_ascii_alphabetic() => {
            let end = if structure {
                rest[1..]
                    .find(|c: char| !c.is_ascii_digit())
                    .map_or(rest.len(), |e| e + 1)
            } else {
                1
            };
            rest = &rest[end..];
        }
        _ => return (None, None),
    }
    let rest = rest.trim_start();
    // Source.
    let (source, rest) = if let Some(r) = rest.strip_prefix('.') {
        (None, r)
    } else if let Some(q) = rest
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))
    {
        let end = rest[1..].find(q).map_or(rest.len(), |e| e + 2);
        (Some(rest[..end].to_string()), &rest[end..])
    } else if rest.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
        // Nombre décimal ou 0x… ; « 0s » : la destination suit, collée.
        let end = rest
            .char_indices()
            .skip(1)
            .find(|(_, c)| !(c.is_ascii_hexdigit() || *c == 'x'))
            .map_or(rest.len(), |(i, _)| i);
        (Some(rest[..end].to_string()), &rest[end..])
    } else if rest.starts_with(['r', 'R']) && rest[1..].starts_with(|c: char| c.is_ascii_digit()) {
        (Some(rest[..2].to_string()), &rest[2..])
    } else if rest.starts_with(['s', 'n']) {
        (Some(rest[..1].to_string()), &rest[1..])
    } else {
        (None, rest)
    };
    let d = rest.trim().trim_start_matches('.').trim();
    let dest = if d == "s" {
        Some(CallDest::Stack)
    } else if d.len() == 2 && d.starts_with(['r', 'R']) {
        d[1..]
            .parse::<i32>()
            .ok()
            .map(|n| CallDest::Var(n + if d.starts_with('R') { 10 } else { 0 }))
    } else {
        None
    };
    (source, dest)
}

/// Réponses de Windows pour les tests d'environnement des installateurs :
/// processus 32 bits sur un système x64 (x64.nsh : ${RunningX64}),
/// processeur SSE2 (Firefox, Thunderbird). Tout le reste rend 0.
/// Renvoie (sorties des paramètres par position, valeur de retour).
fn system_call_results(name: &str) -> (Vec<&'static str>, &'static str) {
    match name {
        "getcurrentprocess" => (vec![], "-1"),
        "iswow64process" => (vec!["0", "1"], "1"),
        // IMAGE_FILE_MACHINE_I386 (332) dans un système AMD64 (34404).
        "iswow64process2" => (vec!["0", "332", "34404"], "1"),
        "isprocessorfeaturepresent" => (vec![], "1"),
        _ => (vec![], "0"),
    }
}

/// Lecture de FileRead : une ligne (fin de ligne comprise, au plus `max`
/// caractères), ou avec `one` un seul octet (mot en UTF-16) rendu en
/// nombre. `None` en fin de fichier.
fn read_nsis_line(f: &mut std::fs::File, wide: bool, one: bool, max: usize) -> Option<String> {
    let unit = if wide { 2 } else { 1 };
    let mut next = || {
        let mut b = [0u8; 2];
        f.read_exact(&mut b[..unit]).ok()?;
        Some(if wide {
            u16::from_le_bytes(b)
        } else {
            b[0] as u16
        })
    };
    if one {
        return next().map(|c| c.to_string());
    }
    let mut units = Vec::new();
    while units.len() < max {
        let Some(c) = next() else { break };
        units.push(c);
        if c == u16::from(b'\n') {
            break;
        }
    }
    if units.is_empty() {
        return None;
    }
    Some(if wide {
        String::from_utf16_lossy(&units)
    } else {
        let bytes: Vec<u8> = units.iter().map(|&c| c as u8).collect();
        String::from_utf8(bytes.clone())
            .unwrap_or_else(|_| bytes.iter().map(|&b| b as char).collect())
    })
}

/// Effet d'un greffon NSIS reproduit par Winlux.
#[derive(Debug, Default, PartialEq)]
struct PluginDone {
    /// Variables écrites ($0-$9 = 0-9, $R0-$R9 = 10-19).
    vars: Vec<(i32, String)>,
    /// Ce qui n'a pas été fait réellement (journal de l'installation).
    note: Option<String>,
    /// Redirection WOW64 rétablie (`Some(true)`) ou coupée (`Some(false)`).
    fs_redirection: Option<bool>,
}

/// Greffons NSIS courants, interprétés sans exécuter leur code : chacun
/// retire de la pile exactement ses paramètres et y pose ses résultats,
/// pour que le script continue comme sous Windows. `None` : greffon
/// inconnu, pile laissée telle quelle.
/// `admin` : l'installateur demande l'élévation dans son manifeste
/// (`RequestExecutionLevel admin`) ; Winlux l'a accordée avant de le
/// dérouler, son jeton est donc celui d'un administrateur.
#[cfg(test)]
fn plugin_call(
    dll: &str,
    func: &str,
    stack: &mut Vec<String>,
    lang: &str,
    admin: bool,
) -> Option<PluginDone> {
    plugin_call_with(dll, func, stack, lang, admin, &[])
}

/// `plugin_call` avec les variables du script ($0-$9 puis $R0-$R9), que
/// System::Call lit comme sources (« r0 », « R7 »).
fn plugin_call_with(
    dll: &str,
    func: &str,
    stack: &mut Vec<String>,
    lang: &str,
    admin: bool,
    vars: &[String],
) -> Option<PluginDone> {
    let dll = dll.to_ascii_lowercase();
    let dll = dll.trim_end_matches(".dll");
    let func = func.to_ascii_lowercase();
    fn take(stack: &mut Vec<String>, n: usize) -> Vec<String> {
        (0..n).map(|_| stack.pop().unwrap_or_default()).collect()
    }
    let mut done = PluginDone::default();
    let mut push = Vec::new();
    match (dll, func.as_str()) {
        // Langue de l'installation : celle de la session si elle est proposée.
        ("langdll", "langdialog") => {
            take(stack, 3); // titre, texte, options
            let mut choices = Vec::new();
            loop {
                let name = take(stack, 1).remove(0);
                if name.is_empty() {
                    break;
                }
                let id = take(stack, 1).remove(0);
                choices.push((name, id));
                if choices.len() > 200 {
                    break;
                }
            }
            // Noms anglais (LangDLL de base) ou natifs (MUI2).
            let wanted: &[&str] = match lang {
                "fr" => &["french", "fran"],
                "de" => &["german", "deutsch"],
                "es" => &["spanish", "espa"],
                "it" => &["italian", "italiano"],
                "pt" => &["portug"],
                _ => &["english"],
            };
            let chosen = choices
                .iter()
                .find(|(n, _)| {
                    let n = n.to_lowercase();
                    wanted.iter().any(|w| n.starts_with(w))
                })
                .or(choices.first())
                .map_or_else(String::new, |(_, id)| id.clone());
            push.push(chosen);
        }
        // Compte de l'utilisateur : les scripts CPack installent dans
        // $DOCUMENTS quand le type n'est pas « Admin » (OpenTTD 15.3).
        ("userinfo", "getname") => push.push(crate::paths::user_name()),
        ("userinfo", "getaccounttype" | "getoriginalaccounttype") => {
            push.push(if admin { "Admin" } else { "User" }.into());
        }
        // Commandes lancées par l'installateur : notées, pas exécutées ;
        // code de sortie 0 pour que l'installation continue.
        ("nsexec", "exec" | "exectolog" | "exectostack") => {
            let mut args = take(stack, 1);
            while args.last().is_some_and(|a| a.starts_with('/')) {
                args = take(stack, 1); // /TIMEOUT=…, /OEM : options avant la commande
            }
            done.note = Some(format!("commande ignorée : {}", args.join(" ").trim()));
            if func == "exectostack" {
                push.push(String::new());
            }
            push.push("0".into());
        }
        ("nsprocess", "_findprocess" | "_killprocess" | "_closeprocess") => {
            take(stack, 1);
            push.push("603".into()); // processus absent
        }
        ("nsprocess", "_unload") => {}
        // Greffon UAC (UAC_RunElevated : « UAC::_ 0 ») : Winlux installe
        // pour l'utilisateur courant, sans élévation. On répond « déjà
        // administrateur » : $0 = 0 (pas d'erreur), $1 = 0 (pas d'instance
        // élevée lancée, on continue ici), $2 et $3 = 1 (droits suffisants).
        // Sans réponse, FileZilla affichait « Could not elevate process »
        // (#158). Les autres opérations restent inconnues.
        ("uac", "_") if stack.last().is_some_and(|op| op == "0") => {
            take(stack, 1);
            for (var, value) in [(0, "0"), (1, "0"), (2, "1"), (3, "1")] {
                done.vars.push((var, value.into()));
            }
            done.note = Some("élévation UAC demandée : déjà suffisante sous Winlux".into());
        }
        // System::Call : la fonction n'est pas appelée ; ses sorties sont
        // simulées (0, ou la réponse de Windows pour quelques tests
        // d'environnement, voir `system_call_results`), les entrées « s »
        // sont retirées de la pile et les sorties « s » y sont posées ;
        // « ?e » pose la dernière erreur.
        ("system", "call") => {
            let call = take(stack, 1).remove(0);
            let parsed = parse_system_call(&call);
            let inputs = parsed
                .params
                .iter()
                .filter(|(src, _)| src.as_deref() == Some("s"))
                .count();
            let mut popped = take(stack, inputs).into_iter();
            let sources: Vec<Option<String>> = parsed
                .params
                .iter()
                .map(|(src, _)| src.as_deref().map(|v| call_source(v, vars, &mut popped)))
                .collect();
            // Valeurs des paramètres après l'appel, et valeur de retour.
            let (outs, ret): (Vec<String>, String) = match &parsed.structure {
                Some(addr) => SYSTEM_STRUCTS.with(|m| {
                    let (next, structs) = &mut *m.borrow_mut();
                    let addr = match addr.parse::<u64>() {
                        Ok(a) if a != 0 => a,
                        _ => {
                            *next += 0x1000;
                            *next
                        }
                    };
                    let fields = structs.entry(addr).or_default();
                    if fields.len() < sources.len() {
                        fields.resize(sources.len(), "0".into());
                    }
                    for (i, src) in sources.iter().enumerate() {
                        if let Some(v) = src {
                            fields[i] = v.clone();
                        }
                    }
                    (fields.clone(), addr.to_string())
                }),
                None => {
                    let (params, ret) = system_call_results(&parsed.name);
                    let mut outs: Vec<String> = (0..sources.len())
                        .map(|i| params.get(i).copied().unwrap_or("0").to_string())
                        .collect();
                    // GetVersionEx remplit la structure qu'on lui passe.
                    if matches!(
                        parsed.name.as_str(),
                        "getversionexw" | "getversionexa" | "getversionex" | "rtlgetversion"
                    ) {
                        if let Some(addr) = sources
                            .first()
                            .and_then(|a| a.as_deref()?.parse::<u64>().ok())
                        {
                            SYSTEM_STRUCTS.with(|m| {
                                let structs = &mut m.borrow_mut().1;
                                let size = structs
                                    .get(&addr)
                                    .and_then(|f| f.first().cloned())
                                    .unwrap_or_default();
                                structs.insert(addr, os_version_info(&size));
                            });
                        }
                        outs.clear();
                        outs.resize(sources.len(), "0".into());
                    }
                    (outs, ret.to_string())
                }
            };
            // Sorties : variables, et pile dans l'ordre inverse (le premier
            // paramètre se retrouve au sommet, la valeur de retour au-dessus).
            let mut stacked = Vec::new();
            for (i, (_, dest)) in parsed.params.iter().enumerate() {
                match dest {
                    Some(CallDest::Var(n)) => done.vars.push((*n, outs[i].clone())),
                    Some(CallDest::Stack) => stacked.push(outs[i].clone()),
                    None => {}
                }
            }
            push.extend(stacked.into_iter().rev());
            match parsed.ret {
                Some(CallDest::Var(n)) => done.vars.push((n, ret)),
                Some(CallDest::Stack) => push.push(ret),
                None => {}
            }
            if call.contains("?e") {
                push.push("0".into());
            }
            done.fs_redirection = fs_redirection_call(&call);
            done.note = Some(format!(
                "appel système ignoré : {}",
                call.chars().take(80).collect::<String>()
            ));
        }
        // System::Int64Op a op [b] : calcul sur 64 bits, résultat sur la
        // pile. Sans lui, ses opérandes restaient sur la pile et le
        // parcours de dossiers de Mozilla y reprenait « / » comme chemin.
        ("system", "int64op") => {
            let a = hex_int(&take(stack, 1).remove(0));
            let op = take(stack, 1).remove(0);
            let unary = matches!(op.as_str(), "~" | "!");
            let b = if unary {
                0
            } else {
                hex_int(&take(stack, 1).remove(0))
            };
            push.push(int64_op(a, &op, b).to_string());
        }
        ("system", "alloc") => {
            take(stack, 1);
            let addr = SYSTEM_STRUCTS.with(|m| {
                let (next, structs) = &mut *m.borrow_mut();
                *next += 0x1000;
                structs.insert(*next, Vec::new());
                *next
            });
            push.push(addr.to_string());
        }
        ("system", "free") => {
            let addr = take(stack, 1).remove(0);
            if let Ok(a) = addr.parse::<u64>() {
                SYSTEM_STRUCTS.with(|m| m.borrow_mut().1.remove(&a));
            }
        }
        // Pages personnalisées : rien n'est affiché en installation
        // automatique, chaque contrôle reçoit un identifiant.
        ("nsdialogs", "create") => {
            take(stack, 1);
            push.push("1".into());
        }
        ("nsdialogs", "createcontrol") => {
            take(stack, 8);
            push.push("1".into());
        }
        ("nsdialogs", "show") => {}
        ("nsdialogs", "setuserdata" | "onclick" | "onchange" | "onnotify" | "createtimer") => {
            take(stack, 2);
        }
        ("nsdialogs", "onback" | "killtimer") => {
            take(stack, 1);
        }
        ("nsdialogs", "getuserdata") => {
            take(stack, 1);
            push.push(String::new());
        }
        ("nsdialogs", "selectfiledialog") => {
            take(stack, 3);
            push.push(String::new());
        }
        ("nsdialogs", "selectfolderdialog") => {
            take(stack, 2);
            push.push("error".into());
        }
        // Téléchargements pendant l'installation : non faits, résultat
        // « annulé » que les scripts traitent comme un échec propre.
        ("nsisdl", "download" | "download_quiet") => {
            let args = take(stack, 2);
            done.note = Some(format!("téléchargement ignoré : {}", args[0]));
            push.push("cancel".into());
        }
        ("inetc", "get" | "post" | "head" | "put") => {
            let mut first = String::new();
            for _ in 0..64 {
                let a = take(stack, 1).remove(0);
                if a.eq_ignore_ascii_case("/end") || (a.is_empty() && stack.is_empty()) {
                    break;
                }
                if first.is_empty() && !a.starts_with('/') {
                    first = a;
                }
            }
            done.note = Some(format!("téléchargement ignoré : {first}"));
            push.push("Cancelled".into());
        }
        _ => return None,
    }
    stack.extend(push);
    Some(done)
}

/// EW_GETOSINFO / GETOSINFO_READMEMORY à l'adresse 0 (ABI_OSINFOADDRESS) :
/// `spec` donne la taille lue (octet bas) et le décalage (octet haut) dans
/// exec_flags_t (14 entiers) suivi de l'osinfo { WVBuild, WVProd, WVSP,
/// WVMin, WVMaj } ; Winlux répond Windows 10 22H2, poste de travail (#799).
fn os_info_read(flags: &[i32], spec: u64) -> u64 {
    let (cb, offset) = ((spec & 0xFF) as usize, ((spec >> 24) & 0xFF) as usize);
    let mut mem = [0u8; 64];
    for (k, f) in flags.iter().take(14).enumerate() {
        mem[4 * k..4 * k + 4].copy_from_slice(&f.to_le_bytes());
    }
    mem[56..60].copy_from_slice(&19045u32.to_le_bytes());
    mem[60..64].copy_from_slice(&[1, 0, 0, 10]);
    let mut value = 0u64;
    for k in 0..cb.min(8) {
        value |= u64::from(*mem.get(offset + k).unwrap_or(&0)) << (8 * k);
    }
    value
}

#[cfg(test)]
mod tests {
    #[test]
    fn longueur_d_en_tete_en_0x31_n_est_pas_du_bzip2_solide_1669() {
        // En-tête de 44 octets dans un bloc deflate « stocké » de 49 octets :
        // la longueur 0x80000031 commence le corps par 0x31.
        let header: Vec<u8> = (0..44u8).collect();
        let mut body = (0x8000_0031u32).to_le_bytes().to_vec();
        body.extend([0x01, 44, 0, !44, 0xFF]);
        body.extend(&header);
        body.extend([0u8; 16]); // premier bloc de fichier
        assert_eq!(body[0], 0x31);
        assert_eq!(guess_method(&body), Method::Bzip2, "le piège doit être là");
        let first = le_u32(&body, 0).unwrap();
        assert!(!is_solid(&body, first, header.len()));
        // Flux bzip2 solide véritable (testdata de #1203) : toujours solide.
        let raw = include_bytes!("testdata/nsis-bzip2-2500000.bz");
        assert!(is_solid(raw, le_u32(raw, 0).unwrap(), 2_500_000 - 4));
    }

    use super::*;

    fn plugin_call_t(
        dll: &str,
        func: &str,
        stack: &mut Vec<String>,
        lang: &str,
    ) -> Option<PluginDone> {
        plugin_call(dll, func, stack, lang, false)
    }

    #[test]
    fn dossier_et_version_poses_hors_de_l_en_tete_1259() {
        let dossier = "C:\\Users\\a\\AppData\\Local\\luanti\\5.18.1";
        assert_eq!(final_instdir("", dossier), dossier);
        assert_eq!(final_instdir("  ", dossier), dossier);
        // Un dossier choisi avant les sections reste le dossier annoncé.
        assert_eq!(final_instdir("C:\\Jeu", dossier), "C:\\Jeu");
        assert_eq!(final_instdir("", ""), "");
        // Version : la clé Uninstall d'abord, sinon la ressource de version
        // (structures String de StringFileInfo, alignées sur 4 octets).
        let mut exe = vec![0u8; 8];
        for (key, value) in [("ProductVersion", "5.18.1"), ("CompanyName", "Luanti")] {
            let start = exe.len();
            exe.extend_from_slice(&[0, 0]);
            exe.extend_from_slice(&(value.encode_utf16().count() as u16 + 1).to_le_bytes());
            exe.extend_from_slice(&1u16.to_le_bytes());
            for u in key.encode_utf16().chain([0]) {
                exe.extend_from_slice(&u.to_le_bytes());
            }
            while exe.len() % 4 != 0 {
                exe.push(0);
            }
            for u in value.encode_utf16().chain([0]) {
                exe.extend_from_slice(&u.to_le_bytes());
            }
            while exe.len() % 4 != 0 {
                exe.push(0);
            }
            let length = (exe.len() - start) as u16;
            exe[start..start + 2].copy_from_slice(&length.to_le_bytes());
        }
        assert_eq!(or_version_key("1.0".into(), &exe, "ProductVersion"), "1.0");
        assert_eq!(or_version_key(" ".into(), &exe, "ProductVersion"), "5.18.1");
        assert_eq!(or_version_key(String::new(), &exe, "CompanyName"), "Luanti");
        assert_eq!(or_version_key(String::new(), b"MZ", "ProductVersion"), "");
    }

    #[test]
    fn nom_du_script_dans_l_assistant_1210() {
        // Naev 0.12.6 : Name « Naev », DisplayName « Naev (remove only) ».
        assert_eq!(
            product_names("Naev", "Naev (remove only)", "naev-0.12.6-win64"),
            ("Naev".to_string(), "Naev (remove only)".to_string())
        );
        // Sans Name : le DisplayName partout ; sans les deux : le fichier.
        assert_eq!(
            product_names("", "Jeu", "setup"),
            ("Jeu".to_string(), "Jeu".to_string())
        );
        assert_eq!(
            product_names(" Jeu ", "", "setup"),
            ("Jeu".to_string(), "Jeu".to_string())
        );
        assert_eq!(
            product_names("", "  ", "setup"),
            ("setup".to_string(), "setup".to_string())
        );
    }

    #[test]
    fn userinfo_type_de_compte_selon_l_elevation() {
        // Script CPack (OpenTTD 15.3) : ClearErrors, UserInfo::GetName,
        // IfErrors, Pop, UserInfo::GetAccountType, Pop.
        let mut stack = vec!["base".to_string()];
        plugin_call("UserInfo.dll", "GetName", &mut stack, "fr", true).unwrap();
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[1], crate::paths::user_name());
        stack.pop();
        plugin_call("UserInfo.dll", "GetAccountType", &mut stack, "fr", true).unwrap();
        assert_eq!(stack, vec!["base", "Admin"]);
        let mut stack = Vec::new();
        plugin_call(
            "UserInfo.dll",
            "GetOriginalAccountType",
            &mut stack,
            "fr",
            false,
        )
        .unwrap();
        assert_eq!(stack, vec!["User"]);
    }

    #[test]
    fn boite_de_message_posee_a_l_utilisateur_present() {
        // #2882 : MB_YESNO (4) avec /SD IDYES (6 << 21), comme la question
        // de Notepad++ x86 sur la version x64 déjà installée.
        let style = 4 | (6 << 21);
        let mut vu = None;
        let r = message_box_answer(style, true, |k| {
            vu = Some(k);
            7 // IDNO choisi par l'utilisateur
        });
        assert_eq!(r, 7, "la réponse de l'utilisateur est retenue");
        assert_eq!(vu, Some(4), "boîte montrée avec ses seuls drapeaux MB_*");
        // Sans utilisateur (/S) : /SD, sinon la réponse positive.
        let jamais = |_| -> i32 { panic!("pas de boîte en silencieux") };
        assert_eq!(message_box_answer(style, false, jamais), 6);
        assert_eq!(message_box_answer(4 | (7 << 21), false, jamais), 7);
        assert_eq!(message_box_answer(4, false, jamais), 6);
        assert_eq!(message_box_answer(0, false, jamais), 1);
    }

    #[test]
    fn en_tete_d_un_installateur_64_bits_1166() {
        // #1166 : blocs (décalage sur 8 octets, nombre sur 4), puis les
        // champs, 32 octets plus loin qu'en 32 bits.
        let blocs = [(332u64, 10u32), (972, 45), (739_332, 6569), (923_264, 0)];
        let mut h = vec![0u8; 400];
        for (i, (off, num)) in blocs.iter().enumerate() {
            h[4 + 12 * i..12 + 12 * i].copy_from_slice(&off.to_le_bytes());
            h[12 + 12 * i..16 + 12 * i].copy_from_slice(&num.to_le_bytes());
        }
        h[108 + 32..112 + 32].copy_from_slice(&6306i32.to_le_bytes()); // .onInit
        let (b, shift) = read_blocks(&h, true).unwrap();
        assert_eq!(b[NB_PAGES], (332, 10));
        assert_eq!(b[NB_SECTIONS], (972, 45));
        assert_eq!(b[NB_ENTRIES], (739_332, 6569));
        assert_eq!(b[NB_STRINGS], (923_264, 0));
        assert_eq!(shift, 32);
        let script = Script {
            header: h.clone(),
            unicode: true,
            blocks: b,
            lang_table: 0,
            lang_id: 0x0409,
            section_size: 24,
            shift,
            nsis2: false,
        };
        assert_eq!(script.field(108), 6306);
        // Lu en 32 bits, le même en-tête donnait des blocs faux : la moitié
        // haute d'un décalage passait pour un nombre.
        let (b32, s32) = read_blocks(&h, false).unwrap();
        assert_eq!((b32[NB_PAGES], s32), ((332, 0), 0));
        // Un décalage de plus de 4 Gio n'est pas un en-tête 64 bits.
        h[8] = 1;
        assert!(read_blocks(&h, true).is_err());
        let mut pe = vec![0u8; 0x200];
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        for (m, w) in [(0x8664u16, true), (0xAA64, true), (0x014C, false)] {
            pe[0x84..0x86].copy_from_slice(&m.to_le_bytes());
            assert_eq!(is_64bit_stub(&pe), w, "{m:#x}");
        }
    }

    #[test]
    fn chaines_ansi_de_nsis_2_1194() {
        // #1194 : « $INSTDIR\\Jeu » écrit par NSIS 2 (code 253) puis par
        // NSIS 3 (code 3) ; 21 = $INSTDIR, sur deux octets à bit haut.
        let decode = |strs: &[u8], nsis2: bool| {
            let mut header = vec![0u8; 16];
            let base = header.len();
            header.extend_from_slice(strs);
            let mut blocks = [(0usize, 0usize); 8];
            blocks[NB_STRINGS] = (base, 0);
            blocks[NB_LANGTABLES] = (header.len(), 0);
            let script = Script {
                header,
                unicode: false,
                blocks,
                lang_table: 0,
                lang_id: 0x0409,
                section_size: 24,
                nsis2,
                shift: 0,
            };
            let mut vars = vec![String::new(); 64];
            vars[V_INSTDIR] = "C:\\Jeux".to_string();
            let vm = Vm {
                s: &script,
                data: Data::Solid {
                    raw: &[],
                    method: Method::Stored,
                    reader: None,
                    pos: 0,
                    base: 0,
                    cache: HashMap::new(),
                    cached: 0,
                    restarts: 0,
                    wanted: HashMap::new(),
                },
                stub: &[],
                inst: None,
                vars,
                flags: [0; 16],
                last_flags: [0; 16],
                stack: Vec::new(),
                sections: Vec::new(),
                steps: 0,
                depth: 0,
                reg: HashMap::new(),
                uninstall_ids: Vec::new(),
                skipped: Vec::new(),
                fs_redirect_off: false,
                files: HashMap::new(),
                finds: HashMap::new(),
                silent: false,
            };
            vm.string(0)
        };
        let v2 = b"\xFD\x95\x80\\Jeu\0";
        let v3 = b"\x03\x95\x80\\Jeu\0";
        assert_eq!(decode(v2, true), "C:\\Jeux\\Jeu");
        assert_eq!(decode(v3, false), "C:\\Jeux\\Jeu");
        // Lu en NSIS 3, le code 253 était un « ý » : dossier relatif faux.
        assert_ne!(decode(v2, false), "C:\\Jeux\\Jeu");
        // Détection : quatre variables NSIS 2, et un texte allemand en NSIS 3
        // (« ü » = 0xFC suivi d'une lettre) qui reste en NSIS 3.
        assert!(ansi_nsis2(&v2.repeat(4)));
        assert!(!ansi_nsis2(&v3.repeat(4)));
        let allemand = [&v3[..], "Gr\u{fc}n".as_bytes(), b"\xFCber\xFD\0"].concat();
        assert!(!ansi_nsis2(&allemand.repeat(8)));
    }

    #[test]
    fn sysdir_d_un_installateur_x86() {
        // $SYSDIR (#1800) : SysWOW64 seulement pour un installateur x86.
        let mut pe = vec![0u8; 0x100];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        assert!(is_x86_stub(&pe));
        pe[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        assert!(!is_x86_stub(&pe));
        assert!(!is_x86_stub(b"MZ"));
    }

    /// Vue du registre d'un installateur (#2883) : la clé d'une
    /// installation x64 ne décide pas du dossier proposé à une x86.
    #[test]
    fn registre_vu_par_un_installateur_x86() {
        let k = |s: &str| s.to_string();
        let npp = "hklm\\SOFTWARE\\Notepad++";
        assert_eq!(
            key_in_view(k(npp), 0, true),
            "hklm\\SOFTWARE\\Wow6432Node\\Notepad++"
        );
        assert_eq!(key_in_view(k(npp), 0x100, true), npp, "SetRegView 64");
        assert_eq!(key_in_view(k(npp), 0, false), npp, "installateur x64");
        assert_eq!(
            key_in_view(k(npp), 0x200, false),
            "hklm\\SOFTWARE\\Wow6432Node\\Notepad++",
            "SetRegView 32"
        );
        assert_eq!(
            key_in_view(k("hkcu\\Software\\X"), 0, true),
            "hkcu\\Software\\X"
        );

        // Seule la clé de l'installation x64 existe : introuvable en x86.
        let x64_only = |key: &str| (!key.contains("Wow6432Node")).then_some(1);
        let view = key_in_view(k(npp), 0, true);
        assert_eq!(read_in_view(npp, &view, x64_only), None);
        assert_eq!(read_in_view(npp, npp, x64_only), Some(1));
        // Clé système posée par Winlux sans double 32 bits : lue quand même.
        let cv = "hklm\\Software\\Microsoft\\Windows\\CurrentVersion";
        let view = key_in_view(k(cv), 0, true);
        assert_eq!(read_in_view(cv, &view, x64_only), Some(1));
        // La vue 32 bits gagne quand elle existe.
        let both = |key: &str| Some(if key.contains("Wow6432Node") { 32 } else { 64 });
        let view = key_in_view(k(npp), 0, true);
        assert_eq!(read_in_view(npp, &view, both), Some(32));
    }

    /// Int64Op retire ses opérandes et pose le résultat (FileFunc.nsh,
    /// x64.nsh, calcul de taille de Mozilla).
    #[test]
    fn int64op_calcule_et_vide_la_pile() {
        let op = |args: &[&str]| {
            let mut stack: Vec<String> = std::iter::once("bas")
                .chain(args.iter().rev().copied())
                .map(String::from)
                .collect();
            plugin_call("System.dll", "Int64Op", &mut stack, "fr", false).unwrap();
            stack
        };
        assert_eq!(op(&["5000000000", "/", "1024"]), vec!["bas", "4882812"]);
        assert_eq!(op(&["0x10", "|", "1"]), vec!["bas", "17"]);
        assert_eq!(op(&["3", "<", "4"]), vec!["bas", "1"]);
        assert_eq!(op(&["0", "!"]), vec!["bas", "1"]);
        assert_eq!(op(&["7", "/", "0"]), vec!["bas", "0"]);
    }

    /// Tests d'environnement des installateurs Mozilla (x64.nsh, SSE2) :
    /// sans réponse, Thunderbird refusait de s'installer (« nécessite
    /// Windows 10 x64 … SSE2 »).
    #[test]
    fn system_call_tests_d_environnement() {
        let call = |c: &str, stack: &mut Vec<String>| {
            stack.push(c.to_string());
            plugin_call("System.dll", "Call", stack, "fr", false).unwrap()
        };
        let mut stack = vec!["bas".to_string()];
        call("kernel32::GetCurrentProcess()p.s", &mut stack);
        assert_eq!(stack, vec!["bas", "-1"]);
        let done = call("kernel32::IsWow64Process2(ps,*i.r0,*i.r1)i.s", &mut stack);
        assert_eq!(
            done.vars,
            vec![(0, "332".to_string()), (1, "34404".to_string())]
        );
        assert_eq!(stack, vec!["bas", "1"]);
        stack.pop();
        call("kernel32::GetCurrentProcess()p.s", &mut stack);
        call("kernel32::IsWow64Process(ps,*i0s)", &mut stack);
        assert_eq!(stack, vec!["bas", "1"]);
        stack.pop();
        let done = call("kernel32::IsProcessorFeaturePresent(i 10)i .R7", &mut stack);
        assert_eq!(done.vars, vec![(17, "1".to_string())]);
        assert_eq!(stack, vec!["bas"]);
        // Une fonction inconnue rend toujours 0.
        let done = call("user32::GetSystemMetrics(i 80)i.r2", &mut stack);
        assert_eq!(done.vars, vec![(2, "0".to_string())]);
        assert_eq!(
            parse_system_call("kernel32::GetVersionEx(p r1) i .s ? e").ret,
            Some(CallDest::Stack)
        );
    }

    /// WinVer.nsh (${AtLeastWin10}) : structure créée, passée à
    /// GetVersionEx, puis relue champ par champ, le premier au sommet.
    #[test]
    fn system_call_structure_de_version() {
        let mut vars = vec![String::new(); 20];
        let mut stack = vec!["bas".to_string()];
        let call = |c: &str, stack: &mut Vec<String>, vars: &mut Vec<String>| {
            stack.push(c.to_string());
            let done = plugin_call_with("System.dll", "Call", stack, "fr", false, vars).unwrap();
            for (i, v) in done.vars {
                vars[i as usize] = v;
            }
        };
        call("*(&i284)p.r0", &mut stack, &mut vars);
        assert_ne!(vars[0], "0");
        let ptr = vars[0].clone();
        call(&format!("*{ptr}(i 284)"), &mut stack, &mut vars);
        call("kernel32::GetVersionEx(pr0)i.r3", &mut stack, &mut vars);
        call(
            &format!("*{ptr}(i.s,i.r1,i.r2,i.r3,i.s,&t128.s,&i2.s,&i2,&i2,&i1.s,&i1)"),
            &mut stack,
            &mut vars,
        );
        assert_eq!((&*vars[1], &*vars[2], &*vars[3]), ("10", "0", "19045"));
        assert_eq!(stack, vec!["bas", "1", "0", "", "2", "284"]);
    }

    /// FileRead / FileReadUTF16LE / FileReadByte (journal relu par les
    /// installeurs de Mozilla).
    #[test]
    fn lecture_de_fichier_par_ligne() {
        let path = std::env::temp_dir().join(format!("winlux-nsis-lire-{}", std::process::id()));
        std::fs::write(&path, b"un\r\ndeux").unwrap();
        let mut f = std::fs::File::open(&path).unwrap();
        assert_eq!(
            read_nsis_line(&mut f, false, false, 1023).as_deref(),
            Some("un\r\n")
        );
        assert_eq!(
            read_nsis_line(&mut f, false, true, 1023).as_deref(),
            Some("100")
        );
        assert_eq!(
            read_nsis_line(&mut f, false, false, 2).as_deref(),
            Some("eu")
        );
        assert_eq!(
            read_nsis_line(&mut f, false, false, 1023).as_deref(),
            Some("x")
        );
        assert_eq!(read_nsis_line(&mut f, false, false, 1023), None);
        let wide: Vec<u8> = "é\nz".encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(&path, wide).unwrap();
        let mut f = std::fs::File::open(&path).unwrap();
        assert_eq!(
            read_nsis_line(&mut f, true, false, 1023).as_deref(),
            Some("é\n")
        );
        assert_eq!(
            read_nsis_line(&mut f, true, true, 1023).as_deref(),
            Some("122")
        );
        let _ = std::fs::remove_file(&path);
    }

    /// CopyFiles « $EXEDIR\core\* » « $INSTDIR » (Thunderbird) : tout le
    /// contenu, sous-dossiers compris, est copié et noté pour la
    /// désinstallation ; un dossier seul est copié avec son contenu.
    #[test]
    fn copyfiles_motif_et_dossiers() {
        let root = std::env::temp_dir().join(format!("winlux-copyfiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let core = root.join("src").join("core");
        std::fs::create_dir_all(core.join("defaults").join("pref")).unwrap();
        std::fs::write(core.join("thunderbird.exe"), b"exe").unwrap();
        std::fs::write(core.join("defaults").join("pref").join("p.js"), b"js").unwrap();
        let win = |p: &Path| crate::paths::to_windows(p);
        let dest = root.join("Program Files").join("Mozilla Thunderbird");
        let mut inst = Installer::new(Kind::Nsis, super::super::Logger { quiet: true });

        assert!(copy_files(
            &mut inst,
            &format!("{}\\*", win(&core)),
            &win(&dest)
        ));
        assert_eq!(std::fs::read(dest.join("thunderbird.exe")).unwrap(), b"exe");
        assert_eq!(
            std::fs::read(dest.join("defaults/pref/p.js")).unwrap(),
            b"js"
        );
        assert!(inst
            .manifest
            .files
            .contains(&dest.join("defaults/pref/p.js")));
        assert!(inst.manifest.dirs.contains(&dest.join("defaults")));

        // FindFirst/FindNext (FileFunc.nsh ${Locate}, CopyFilesFromDir de Mozilla).
        assert_eq!(
            find_files(&format!("{}\\*", win(&core))),
            vec![".", "..", "defaults", "thunderbird.exe"]
        );
        assert_eq!(
            find_files(&format!("{}\\*.exe", win(&core))),
            vec!["thunderbird.exe"]
        );
        assert!(find_files(&format!("{}\\*.dll", win(&core))).is_empty());
        assert_eq!(find_files(&format!("{}\\*.*", win(&core))).len(), 4);

        let copie = root.join("copie");
        assert!(copy_files(&mut inst, &win(&core), &win(&copie)));
        assert!(copie.join("defaults/pref/p.js").is_file());
        assert!(!copy_files(
            &mut inst,
            &format!("{}\\*.dll", win(&core)),
            &win(&dest)
        ));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn greffon_uac_sans_elevation() {
        let mut stack = vec!["avant".to_string(), "0".to_string()];
        let done = plugin_call("UAC.dll", "_", &mut stack, "fr", false).unwrap();
        assert_eq!(stack, vec!["avant"]);
        assert_eq!(
            done.vars,
            vec![
                (0, "0".to_string()),
                (1, "0".to_string()),
                (2, "1".to_string()),
                (3, "1".to_string())
            ]
        );
        // Opération inconnue : pile laissée telle quelle.
        let mut stack = vec!["5".to_string()];
        assert!(plugin_call("UAC.dll", "_", &mut stack, "fr", false).is_none());
        assert_eq!(stack, vec!["5"]);
    }

    #[test]
    fn greffons_courants() {
        // LangDLL : la langue de la session parmi celles proposées.
        let mut stack: Vec<String> = [
            "",
            "1033",
            "English",
            "1036",
            "Français",
            "A",
            "texte",
            "titre",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert!(plugin_call_t("LangDLL.dll", "LangDialog", &mut stack, "fr").is_some());
        assert_eq!(stack, vec!["1036".to_string()]);
        // nsExec::ExecToStack : code de sortie au sommet, puis la sortie.
        let mut stack = vec!["avant".to_string(), "cmd /c echo".to_string()];
        let done = plugin_call_t("nsExec.dll", "ExecToStack", &mut stack, "en").unwrap();
        assert_eq!(stack, vec!["avant", "", "0"]);
        assert!(done.note.unwrap().contains("cmd /c echo"));
        // System::Call : sorties .r0 et .R1, ?e pose l'erreur.
        let mut stack = vec!["kernel32::CreateMutex(i 0, i 0, t \"x\") i .r0 ?e".to_string()];
        let done = plugin_call_t("System.dll", "Call", &mut stack, "en").unwrap();
        assert_eq!(done.fs_redirection, None);
        assert_eq!(done.vars, vec![(0, "0".to_string())]);
        assert_eq!(stack, vec!["0"]);
        // ${DisableX64FSRedirection} / ${EnableX64FSRedirection} (#1800).
        let mut stack = vec!["kernel32::Wow64EnableWow64FsRedirection(i0)".to_string()];
        let done = plugin_call_t("System.dll", "Call", &mut stack, "en").unwrap();
        assert_eq!(done.fs_redirection, Some(false));
        assert_eq!(
            fs_redirection_call("kernel32::Wow64EnableWow64FsRedirection(i 1)"),
            Some(true)
        );
        assert_eq!(
            fs_redirection_call("kernel32::Wow64DisableWow64FsRedirection(*i.r0)"),
            Some(false)
        );
        // nsDialogs : la pile reste équilibrée.
        let mut stack: Vec<String> = ["base", "Texte", "10", "200", "0", "0", "0", "0", "STATIC"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        plugin_call_t("nsDialogs.dll", "CreateControl", &mut stack, "en").unwrap();
        assert_eq!(stack, vec!["base", "1"]);
        let mut stack = vec![
            "/END".to_string(),
            "C:\\x.zip".to_string(),
            "https://exemple.org/x.zip".to_string(),
        ];
        plugin_call_t("INetC.dll", "get", &mut stack, "en").unwrap();
        assert_eq!(stack, vec!["Cancelled"]);
        assert!(plugin_call_t("Inconnu.dll", "Truc", &mut stack, "en").is_none());
    }

    #[test]
    fn getwinver_windows_10() {
        // WinVer.nsh : WVMaj (1 octet à 63), WVMin (62), WVBuild (4 octets à 56),
        // WVProd (60) ; un drapeau d'exécution reste lisible à son décalage.
        let mut flags = [0i32; 14];
        flags[3] = 0x1234;
        assert_eq!(os_info_read(&flags, (63 << 24) | 1), 10);
        assert_eq!(os_info_read(&flags, (62 << 24) | 1), 0);
        assert_eq!(os_info_read(&flags, (56 << 24) | 4), 19045);
        assert_eq!(os_info_read(&flags, (60 << 24) | 1), 1);
        assert_eq!(os_info_read(&flags, (12 << 24) | 4), 0x1234);
        assert_eq!(os_info_read(&flags, (63 << 24) | 4), 10); // au-delà : zéros
    }

    #[test]
    fn seuls_les_fichiers_relus_restent_en_cache_1197() {
        // #1197 : 300 fichiers de 1 Mio, dont le premier et le dixième sont
        // relus à la fin. Garder tous les petits fichiers remplissait le
        // cache (128 Mio) avant les relectures : le flux repartait du début.
        let mut raw = Vec::new();
        let mut offsets = Vec::new();
        for i in 0..300u32 {
            offsets.push(raw.len() as u32);
            let body = vec![(i % 251) as u8; 1 << 20];
            raw.extend_from_slice(&(body.len() as u32).to_le_bytes());
            raw.extend_from_slice(&body);
        }
        let mut wanted = std::collections::HashMap::new();
        for &o in &offsets {
            wanted.insert(o, 1);
        }
        wanted.insert(offsets[0], 2);
        wanted.insert(offsets[9], 3);
        let mut data = Data::Solid {
            raw: &raw,
            method: Method::Stored,
            reader: None,
            pos: 0,
            base: 0,
            cache: std::collections::HashMap::new(),
            cached: 0,
            restarts: 0,
            wanted,
        };
        for &o in &offsets {
            data.read(o).unwrap();
        }
        for o in [offsets[0], offsets[9], offsets[9]] {
            assert_eq!(data.read(o).unwrap().len(), 1 << 20);
        }
        let Data::Solid {
            restarts,
            cached,
            cache,
            ..
        } = data
        else {
            unreachable!()
        };
        assert_eq!(restarts, 0, "relectures servies par le cache");
        // Dernière lecture faite : plus rien n'est gardé.
        assert_eq!((cached, cache.len()), (0, 0));
    }

    #[test]
    fn fichiers_partages_lus_sans_tout_redecompresser() {
        // Flux solide : 5000 petits fichiers, puis des entrées qui
        // réutilisent des données déjà passées (fichiers identiques, #1741).
        let mut raw = Vec::new();
        let mut offsets = Vec::new();
        for i in 0..5000u32 {
            offsets.push(raw.len() as u32);
            let body = format!("pak{i}");
            raw.extend_from_slice(&(body.len() as u32).to_le_bytes());
            raw.extend_from_slice(body.as_bytes());
        }
        let mut data = Data::Solid {
            raw: &raw,
            method: Method::Stored,
            reader: None,
            pos: 0,
            base: 0,
            cache: std::collections::HashMap::new(),
            cached: 0,
            restarts: 0,
            wanted: std::collections::HashMap::new(),
        };
        for (i, &o) in offsets.iter().enumerate() {
            assert_eq!(data.read(o).unwrap(), format!("pak{i}").into_bytes());
            // Chaque fichier relit aussi un fichier déjà passé.
            let back = offsets[i / 2];
            assert_eq!(
                data.read(back).unwrap(),
                format!("pak{}", i / 2).into_bytes()
            );
        }
        let Data::Solid { restarts, .. } = data else {
            unreachable!()
        };
        assert_eq!(restarts, 0, "relectures en arrière servies par le cache");
    }

    /// #1635 : un gros fichier d'un flux solide est copié par morceaux,
    /// sans entrer dans le cache ; une écriture en échec est signalée comme
    /// telle et le fichier suivant reste lisible.
    #[test]
    fn gros_fichier_copie_par_morceaux_1635() {
        struct Compte {
            total: u64,
            plus_gros: usize,
            echoue_apres: Option<u64>,
        }
        impl std::io::Write for Compte {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                if self.echoue_apres.is_some_and(|n| self.total >= n) {
                    return Err(std::io::Error::other("disque plein"));
                }
                self.total += buf.len() as u64;
                self.plus_gros = self.plus_gros.max(buf.len());
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let big = SOLID_CACHE_FILE * 3;
        let mut raw = Vec::new();
        let mut offsets = Vec::new();
        for (i, len) in [big, 10, big, 7].into_iter().enumerate() {
            offsets.push(raw.len() as u32);
            raw.extend_from_slice(&(len as u32).to_le_bytes());
            raw.extend(std::iter::repeat_n(i as u8 + 1, len));
        }
        let mut data = Data::Solid {
            raw: &raw,
            method: Method::Stored,
            reader: None,
            pos: 0,
            base: 0,
            cache: std::collections::HashMap::new(),
            cached: 0,
            restarts: 0,
            wanted: std::collections::HashMap::new(),
        };
        let mut out = Compte {
            total: 0,
            plus_gros: 0,
            echoue_apres: None,
        };
        assert_eq!(data.copy_to(offsets[0], &mut out).unwrap(), big as u64);
        assert_eq!(out.total, big as u64);
        assert!(
            out.plus_gros <= 65536,
            "morceaux de {} octets",
            out.plus_gros
        );
        assert_eq!(data.read(offsets[1]).unwrap(), vec![2u8; 10]);
        // Écriture en échec au milieu du troisième : erreur d'écriture, puis
        // le quatrième se lit sans repartir du début du flux.
        let mut out = Compte {
            total: 0,
            plus_gros: 0,
            echoue_apres: Some(1 << 20),
        };
        assert!(matches!(
            data.copy_to(offsets[2], &mut out),
            Err(CopyError::Write(_))
        ));
        assert_eq!(data.read(offsets[3]).unwrap(), vec![4u8; 7]);
        let Data::Solid {
            cache, restarts, ..
        } = data
        else {
            unreachable!()
        };
        assert_eq!(restarts, 0);
        assert!(cache.values().all(|v| v.len() <= SOLID_CACHE_FILE));
        // Blocs séparés, stockés et compressés : même contenu par copy_to.
        let mut blocks = Vec::new();
        blocks.extend_from_slice(&(big as u32).to_le_bytes());
        blocks.extend(std::iter::repeat_n(9u8, big));
        let mut data = Data::Blocks {
            raw: &blocks,
            method: Method::Stored,
        };
        let mut out = Compte {
            total: 0,
            plus_gros: 0,
            echoue_apres: None,
        };
        assert_eq!(data.copy_to(0, &mut out).unwrap(), big as u64);
        let mut out = Compte {
            total: 0,
            plus_gros: 0,
            echoue_apres: Some(0),
        };
        assert!(matches!(
            data.copy_to(0, &mut out),
            Err(CopyError::Write(_))
        ));
    }

    #[test]
    fn en_tete_lisible_ou_installateur_lance_tel_quel() {
        // #1133 : en-tête stocké lisible, puis données d'un format inconnu
        // (début de celles de 0 A.D. 0.28) qui renvoient au vrai installateur.
        let header_len = 128usize;
        let first = |total: usize| {
            let mut v = Vec::new();
            v.extend_from_slice(&0u32.to_le_bytes());
            v.extend_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
            v.extend_from_slice(b"NullsoftInst");
            v.extend_from_slice(&(header_len as u32).to_le_bytes());
            v.extend_from_slice(&(total as u32).to_le_bytes());
            v
        };
        let mut header = vec![0u8; header_len];
        for (i, off) in [68u32, 68, 80, 90, 100].iter().enumerate() {
            header[4 + 8 * i..8 + 8 * i].copy_from_slice(&off.to_le_bytes());
        }
        let mut good = first(28 + 4 + header_len);
        good.extend_from_slice(&(header_len as u32).to_le_bytes());
        good.extend_from_slice(&header);
        assert!(load_at(&good, 0).is_ok());
        let mut bad = first(28 + 64);
        bad.extend_from_slice(&[
            0xa6, 0x08, 0x6a, 0xfb, 0, 0, 0, 0, 0x46, 0x83, 0x00, 0x5d, 0x33, 0x37, 0x23, 0,
        ]);
        bad.extend_from_slice(&[0x5a; 48]);
        assert!(load_at(&bad, 0).is_err());
    }

    #[test]
    fn atoi_like_nsis() {
        assert_eq!(hex_int("0x1F"), 31);
        assert_eq!(hex_int("-12abc"), -12);
        assert_eq!(hex_int("010"), 8);
        assert_eq!(hex_int(""), 0);
    }

    #[test]
    fn intfmt() {
        assert_eq!(format_int("%08X", 255), "000000FF");
        assert_eq!(format_int("v%d.", 7), "v7.");
    }
}
