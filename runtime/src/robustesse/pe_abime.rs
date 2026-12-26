//! Images PE abîmées : le chargeur doit les refuser proprement (une erreur,
//! un message) ou les charger, jamais planter, boucler ni lire ou écrire
//! hors de l'image.
//!
//! Une image témoin valide est construite ici même, en PE32+ (x86-64) et en
//! PE32 (x86), avec tout ce que le chargeur parcourt : en-têtes, quatre
//! sections, imports (KERNEL32!GetTickCount), exports (dont un export
//! transféré), ressources (un manifeste) et relocations. Chaque cas lui
//! applique de une à trois mutations tirées d'une graine : valeurs limites
//! dans un champ connu, octets inversés, fichier tronqué, mots recopiés.
//!
//! Le cas `n` de la graine `g` est toujours le même : pour en rejouer un,
//!
//! ```text
//! WINLUX_PE_GRAINE=g WINLUX_PE_SEUL=n cargo test -p winlux pe_abime -- --test-threads=1
//! ```
//!
//! Les cas qui plantent sont aussi écrits dans le dossier affiché par le
//! test, prêts à être lancés dans la VM avec `scripts/pe-abime.sh rejouer`.
//! Le même corpus, en .exe, sort de `scripts/pe-abime.sh corpus`.

use super::isolement::{bac_a_sable, dossier_temporaire, env_u64, isole, Issue, DELAI_S};
use crate::loader;
use crate::pe::PeImage;
use std::path::Path;

/// Graine par défaut : changer de graine, c'est changer de corpus.
pub const GRAINE: u64 = 0x5EED_2026_1219_0001;
/// Cas par architecture quand `WINLUX_PE_CAS` n'est pas donné.
pub const CAS: u64 = 300;
/// Au-delà, la suite s'arrête : inutile de dépasser la borne de la CI.
/// `WINLUX_PE_MAX_ECHECS` la relève pour dresser la liste complète.
const MAX_ECHECS: usize = 25;

// ── Générateur pseudo-aléatoire (splitmix64) ────────────────────────

pub struct Hasard(u64);

impl Hasard {
    pub fn new(graine: u64) -> Self {
        Hasard(graine)
    }
    pub fn suivant(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn sous(&mut self, n: usize) -> usize {
        (self.suivant() % n.max(1) as u64) as usize
    }
}

// ── Image témoin ────────────────────────────────────────────────────

const E_LFANEW: usize = 0x3c;
const NT: usize = 0x80;
const COFF: usize = NT + 4;
const OPT: usize = COFF + 20;
const TAILLE_FICHIER: usize = 0xC00;
const TAILLE_IMAGE: u32 = 0x5000;

/// Sections : nom, RVA, décalage dans le fichier, caractéristiques.
const SECTIONS: [(&[u8], u32, u32, u32); 4] = [
    (b".text", 0x1000, 0x400, 0x6000_0020),
    (b".rdata", 0x2000, 0x600, 0x4000_0040),
    (b".rsrc", 0x3000, 0x800, 0x4000_0040),
    (b".reloc", 0x4000, 0xA00, 0x4200_0040),
];

fn p16(f: &mut [u8], o: usize, v: u16) {
    f[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn p32(f: &mut [u8], o: usize, v: u32) {
    f[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn p64(f: &mut [u8], o: usize, v: u64) {
    f[o..o + 8].copy_from_slice(&v.to_le_bytes());
}

/// Décalage dans le fichier d'une RVA de la section `.rdata` ou suivantes.
fn fo(rva: u32) -> usize {
    let (_, s_rva, s_raw, _) = SECTIONS.iter().rev().find(|s| rva >= s.1).copied().unwrap();
    (rva - s_rva + s_raw) as usize
}

fn taille_opt(x86: bool) -> usize {
    if x86 {
        0xE0
    } else {
        0xF0
    }
}

fn repertoires(x86: bool) -> usize {
    OPT + if x86 { 96 } else { 112 }
}

fn table_sections(x86: bool) -> usize {
    OPT + taille_opt(x86)
}

pub fn base_preferee(x86: bool) -> u64 {
    if x86 {
        0x1000_0000
    } else {
        0x1_8000_0000
    }
}

/// Programme console minimal, valide : `xor eax, eax ; ret`.
pub fn image_temoin(x86: bool) -> Vec<u8> {
    let mut f = vec![0u8; TAILLE_FICHIER];
    let base = base_preferee(x86);
    f[..2].copy_from_slice(b"MZ");
    p32(&mut f, E_LFANEW, NT as u32);
    f[NT..NT + 4].copy_from_slice(b"PE\0\0");
    p16(&mut f, COFF, if x86 { 0x14c } else { 0x8664 });
    p16(&mut f, COFF + 2, SECTIONS.len() as u16);
    p16(&mut f, COFF + 16, taille_opt(x86) as u16);
    // EXECUTABLE_IMAGE, puis LARGE_ADDRESS_AWARE (64 bits) ou 32BIT_MACHINE.
    p16(&mut f, COFF + 18, if x86 { 0x0102 } else { 0x0022 });
    p16(&mut f, OPT, if x86 { 0x10b } else { 0x20b });
    p32(&mut f, OPT + 16, 0x1000); // point d'entrée
    if x86 {
        p32(&mut f, OPT + 28, base as u32);
    } else {
        p64(&mut f, OPT + 24, base);
    }
    p32(&mut f, OPT + 32, 0x1000); // SectionAlignment
    p32(&mut f, OPT + 36, 0x200); // FileAlignment
    p16(&mut f, OPT + 40, 6); // version de l'OS
    p16(&mut f, OPT + 48, 6); // version du sous-système
    p32(&mut f, OPT + 56, TAILLE_IMAGE);
    p32(&mut f, OPT + 60, 0x400); // SizeOfHeaders
    p16(&mut f, OPT + 68, 3); // console
    p16(&mut f, OPT + 70, 0x8160); // DYNAMIC_BASE, NX_COMPAT, HIGH_ENTROPY_VA, TS_AWARE
    if x86 {
        p32(&mut f, OPT + 72, 0x10_0000);
        p32(&mut f, OPT + 76, 0x1000);
        p32(&mut f, OPT + 80, 0x10_0000);
        p32(&mut f, OPT + 84, 0x1000);
        p32(&mut f, OPT + 92, 16);
    } else {
        p64(&mut f, OPT + 72, 0x10_0000);
        p64(&mut f, OPT + 80, 0x1000);
        p64(&mut f, OPT + 88, 0x10_0000);
        p64(&mut f, OPT + 96, 0x1000);
        p32(&mut f, OPT + 108, 16);
    }
    let dirs = repertoires(x86);
    for (i, rva, taille) in [
        (0usize, 0x2100u32, 0x100u32), // exports
        (1, 0x2000, 0x28),             // imports
        (2, 0x3000, 0x100),            // ressources
        (5, 0x4000, 12),               // relocations
        (12, 0x2060, 0x10),            // IAT
    ] {
        p32(&mut f, dirs + i * 8, rva);
        p32(&mut f, dirs + i * 8 + 4, taille);
    }
    let st = table_sections(x86);
    for (i, (nom, rva, raw, carac)) in SECTIONS.iter().enumerate() {
        let s = st + i * 40;
        f[s..s + nom.len()].copy_from_slice(nom);
        p32(&mut f, s + 8, 0x200);
        p32(&mut f, s + 12, *rva);
        p32(&mut f, s + 16, 0x200);
        p32(&mut f, s + 20, *raw);
        p32(&mut f, s + 36, *carac);
    }
    // .text : le code, puis une adresse absolue que la relocation corrige.
    f[0x400..0x403].copy_from_slice(&[0x31, 0xC0, 0xC3]);
    if x86 {
        p32(&mut f, 0x410, (base + 0x1000) as u32);
    } else {
        p64(&mut f, 0x410, base + 0x1000);
    }
    // .rdata : un descripteur d'import et son terminateur.
    let ptr = if x86 { 4 } else { 8 };
    p32(&mut f, fo(0x2000), 0x2040); // OriginalFirstThunk
    p32(&mut f, fo(0x2000) + 12, 0x2080); // Name
    p32(&mut f, fo(0x2000) + 16, 0x2060); // FirstThunk
    for table in [0x2040, 0x2060] {
        if ptr == 4 {
            p32(&mut f, fo(table), 0x20A0);
        } else {
            p64(&mut f, fo(table), 0x20A0);
        }
    }
    f[fo(0x2080)..fo(0x2080) + 13].copy_from_slice(b"KERNEL32.dll\0");
    f[fo(0x20A2)..fo(0x20A2) + 13].copy_from_slice(b"GetTickCount\0");
    // Exports : « Demo » (le code) et « Fwd », transféré à KERNEL32.
    let e = fo(0x2100);
    p32(&mut f, e + 12, 0x2180); // Name
    p32(&mut f, e + 16, 1); // Base
    p32(&mut f, e + 20, 2); // NumberOfFunctions
    p32(&mut f, e + 24, 2); // NumberOfNames
    p32(&mut f, e + 28, 0x2140);
    p32(&mut f, e + 32, 0x2150);
    p32(&mut f, e + 36, 0x2160);
    p32(&mut f, fo(0x2140), 0x1000);
    p32(&mut f, fo(0x2144), 0x21A0);
    p32(&mut f, fo(0x2150), 0x2190);
    p32(&mut f, fo(0x2154), 0x2198);
    p16(&mut f, fo(0x2160), 0);
    p16(&mut f, fo(0x2162), 1);
    f[fo(0x2180)..fo(0x2180) + 9].copy_from_slice(b"fuzz.dll\0");
    f[fo(0x2190)..fo(0x2190) + 5].copy_from_slice(b"Demo\0");
    f[fo(0x2198)..fo(0x2198) + 4].copy_from_slice(b"Fwd\0");
    f[fo(0x21A0)..fo(0x21A0) + 22].copy_from_slice(b"KERNEL32.GetTickCount\0");
    // Ressources : RT_MANIFEST (24) → 1 → langue 0x409 → données.
    let r = fo(0x3000);
    p16(&mut f, r + 14, 1);
    p32(&mut f, r + 0x10, 24);
    p32(&mut f, r + 0x14, 0x8000_0018);
    p16(&mut f, r + 0x18 + 14, 1);
    p32(&mut f, r + 0x28, 1);
    p32(&mut f, r + 0x2C, 0x8000_0030);
    p16(&mut f, r + 0x30 + 14, 1);
    p32(&mut f, r + 0x40, 0x409);
    p32(&mut f, r + 0x44, 0x50);
    p32(&mut f, r + 0x50, 0x3060); // OffsetToData (RVA)
    p32(&mut f, r + 0x54, 21); // Size
    f[r + 0x60..r + 0x60 + 21].copy_from_slice(b"<assembly></assembly>");
    // Relocations : un bloc pour la page 0x1000, une entrée et un bourrage.
    let l = fo(0x4000);
    p32(&mut f, l, 0x1000);
    p32(&mut f, l + 4, 12);
    p16(&mut f, l + 8, (if x86 { 3u16 } else { 10 }) << 12 | 0x10);
    f
}

/// Champs connus de l'image témoin : décalage dans le fichier et largeur.
fn champs(x86: bool) -> Vec<(usize, usize, &'static str)> {
    let mut v = vec![
        (E_LFANEW, 4, "e_lfanew"),
        (COFF, 2, "Machine"),
        (COFF + 2, 2, "NumberOfSections"),
        (COFF + 16, 2, "SizeOfOptionalHeader"),
        (COFF + 18, 2, "Characteristics"),
        (OPT, 2, "Magic"),
        (OPT + 16, 4, "AddressOfEntryPoint"),
        (OPT + if x86 { 28 } else { 24 }, 4, "ImageBase"),
        (OPT + 32, 4, "SectionAlignment"),
        (OPT + 36, 4, "FileAlignment"),
        (OPT + 56, 4, "SizeOfImage"),
        (OPT + 60, 4, "SizeOfHeaders"),
        (OPT + 68, 2, "Subsystem"),
        (OPT + 70, 2, "DllCharacteristics"),
        (OPT + 72, 4, "SizeOfStackReserve"),
        (repertoires(x86) - 4, 4, "NumberOfRvaAndSizes"),
    ];
    if !x86 {
        v.push((OPT + 28, 4, "ImageBase (haut)"));
    }
    const NOMS_REP: [&str; 16] = [
        "export",
        "import",
        "ressources",
        "exceptions",
        "sécurité",
        "relocations",
        "débogage",
        "architecture",
        "globalptr",
        "tls",
        "loadconfig",
        "boundimport",
        "iat",
        "delayimport",
        "clr",
        "réservé",
    ];
    for (i, nom) in NOMS_REP.iter().enumerate() {
        let d = repertoires(x86) + i * 8;
        v.push((d, 4, nom));
        v.push((d + 4, 4, nom));
    }
    for i in 0..SECTIONS.len() {
        let s = table_sections(x86) + i * 40;
        v.push((s + 8, 4, "section.VirtualSize"));
        v.push((s + 12, 4, "section.VirtualAddress"));
        v.push((s + 16, 4, "section.SizeOfRawData"));
        v.push((s + 20, 4, "section.PointerToRawData"));
        v.push((s + 36, 4, "section.Characteristics"));
    }
    let i = fo(0x2000);
    v.extend([
        (i, 4, "import.OriginalFirstThunk"),
        (i + 12, 4, "import.Name"),
        (i + 16, 4, "import.FirstThunk"),
        (fo(0x2040), 4, "import.ILT[0]"),
        (fo(0x2044), 4, "import.ILT[0] (haut)"),
        (fo(0x2060), 4, "import.IAT[0]"),
        (fo(0x2064), 4, "import.IAT[0] (haut)"),
    ]);
    let e = fo(0x2100);
    v.extend([
        (e + 12, 4, "export.Name"),
        (e + 16, 4, "export.Base"),
        (e + 20, 4, "export.NumberOfFunctions"),
        (e + 24, 4, "export.NumberOfNames"),
        (e + 28, 4, "export.AddressOfFunctions"),
        (e + 32, 4, "export.AddressOfNames"),
        (e + 36, 4, "export.AddressOfNameOrdinals"),
        (fo(0x2140), 4, "export.fonction[0]"),
        (fo(0x2144), 4, "export.fonction[1]"),
        (fo(0x2150), 4, "export.nom[0]"),
        (fo(0x2160), 2, "export.ordinal[0]"),
        (fo(0x2162), 2, "export.ordinal[1]"),
    ]);
    let r = fo(0x3000);
    v.extend([
        (r + 12, 2, "rsrc.racine.nommées"),
        (r + 14, 2, "rsrc.racine.ids"),
        (r + 0x10, 4, "rsrc.type.id"),
        (r + 0x14, 4, "rsrc.type.décalage"),
        (r + 0x18 + 12, 2, "rsrc.noms.nommées"),
        (r + 0x18 + 14, 2, "rsrc.noms.ids"),
        (r + 0x2C, 4, "rsrc.nom.décalage"),
        (r + 0x30 + 14, 2, "rsrc.langues.ids"),
        (r + 0x44, 4, "rsrc.langue.décalage"),
        (r + 0x50, 4, "rsrc.données.RVA"),
        (r + 0x54, 4, "rsrc.données.Size"),
    ]);
    let l = fo(0x4000);
    v.extend([
        (l, 4, "reloc.VirtualAddress"),
        (l + 4, 4, "reloc.SizeOfBlock"),
        (l + 8, 2, "reloc.entrée[0]"),
        (l + 10, 2, "reloc.entrée[1]"),
    ]);
    v
}

const LIMITES: [u32; 24] = [
    0,
    1,
    2,
    4,
    0x7f,
    0x80,
    0xff,
    0x200,
    0xfff,
    0x1000,
    0x7fff,
    0x8000,
    0xffff,
    0x1_0000,
    0x3fff_fff0,
    0x7fff_fffe,
    0x7fff_ffff,
    0x8000_0000,
    0x8000_0001,
    0xffff_fff0,
    0xffff_fffe,
    0xffff_ffff,
    TAILLE_IMAGE - 1,
    TAILLE_IMAGE,
];

/// Applique une mutation et la décrit.
fn mute(f: &mut Vec<u8>, champs: &[(usize, usize, &'static str)], h: &mut Hasard) -> String {
    let n = f.len();
    match h.sous(12) {
        // Une valeur limite dans un champ connu (le cas le plus fréquent).
        0..=5 => {
            let (o, w, nom) = champs[h.sous(champs.len())];
            let v = match h.sous(4) {
                0 => n as u32,
                1 => h.suivant() as u32,
                _ => LIMITES[h.sous(LIMITES.len())],
            };
            if o + w > n {
                return format!("{nom} hors du fichier tronqué");
            }
            if w == 2 {
                p16(f, o, v as u16);
                format!("{nom} = 0x{:x}", v as u16)
            } else {
                p32(f, o, v);
                format!("{nom} = 0x{v:x}")
            }
        }
        // Un champ connu décalé de peu : erreurs d'une unité.
        6 => {
            let (o, w, nom) = champs[h.sous(champs.len())];
            if o + w > n {
                return format!("{nom} hors du fichier tronqué");
            }
            let d = [1i64, -1, 2, -2, 8, -8, 0x1000, -0x1000][h.sous(8)];
            if w == 2 {
                let v = u16::from_le_bytes([f[o], f[o + 1]]).wrapping_add(d as u16);
                p16(f, o, v);
                format!("{nom} {d:+} → 0x{v:x}")
            } else {
                let v = u32::from_le_bytes(f[o..o + 4].try_into().unwrap()).wrapping_add(d as u32);
                p32(f, o, v);
                format!("{nom} {d:+} → 0x{v:x}")
            }
        }
        // Quelques octets inversés n'importe où.
        7 | 8 => {
            let k = 1 + h.sous(8);
            let mut d = Vec::new();
            for _ in 0..k {
                let o = h.sous(n);
                let b = 1u8 << h.sous(8);
                f[o] ^= b;
                d.push(format!("0x{o:x}^0x{b:02x}"));
            }
            format!("octets inversés {}", d.join(" "))
        }
        // Fichier tronqué.
        9 => {
            let l = h.sous(n);
            f.truncate(l);
            format!("tronqué à 0x{l:x} octets")
        }
        // Quatre octets recopiés ailleurs (décalages croisés).
        10 => {
            let a = h.sous(n.saturating_sub(4).max(1));
            let b = h.sous(n.saturating_sub(4).max(1));
            if a + 4 <= n && b + 4 <= n {
                let m: [u8; 4] = f[a..a + 4].try_into().unwrap();
                f[b..b + 4].copy_from_slice(&m);
            }
            format!("0x{a:x}..+4 recopié en 0x{b:x}")
        }
        // Fichier allongé de zéros (sections « au-delà de la fin » valides).
        _ => {
            let l = n + 0x200 * (1 + h.sous(8));
            f.resize(l, 0);
            format!("allongé à 0x{l:x} octets")
        }
    }
}

pub fn arch(x86: bool) -> &'static str {
    if x86 {
        "pe32"
    } else {
        "pe32plus"
    }
}

/// Le cas `cas` de la graine : l'image et la liste de ses mutations.
pub fn cas_abime(graine: u64, x86: bool, cas: u64) -> (Vec<u8>, Vec<String>) {
    let mut h = Hasard::new(
        graine ^ cas.wrapping_mul(0xA24B_AED4_963E_E407) ^ if x86 { 0x3232 } else { 0x6464 },
    );
    let mut f = image_temoin(x86);
    let ch = champs(x86);
    let k = [1, 1, 1, 2, 2, 3][h.sous(6)];
    let journal = (0..k).map(|_| mute(&mut f, &ch, &mut h)).collect();
    (f, journal)
}

/// Tout ce que Winlux fait d'un .exe ou d'une .dll avant d'en exécuter le
/// code : détection d'installeur et d'assembly .NET, lecture des en-têtes,
/// chargement en données et comme image, imports, exports, ressources.
/// Rend (image chargée ?, manifeste lu ?).
pub fn exerce(octets: &[u8], dossier: &Path) -> (u64, u64) {
    let _ = PeImage::parse(octets);
    let _ = PeImage::parse_il_only(octets);
    let _ = PeImage::parse_resources(octets);
    let _ = crate::pe::peek_subsystem(octets);
    let _ = crate::setup::detect(octets);
    let _ = crate::setup::burn::find_section(octets);
    let _ = crate::setup::resource_section(octets);
    let _ = crate::setup::squirrel::find_resource(octets, "DATA", 131);
    let chemin = dossier.join("fuzz.dll");
    std::fs::write(&chemin, octets).unwrap();
    let _ = crate::managed::managed_image(&chemin, octets);
    if crate::process::teb() == 0 {
        crate::process::init_thread();
    }
    if let Ok(h) = loader::load_data(&chemin, 2) {
        let base = h & !loader::DATA_HANDLE_BITS;
        let _ = crate::dlls::resource::manifest(base);
        let _ = crate::dlls::resource::resource_bytes(h, 1, 24);
        loader::free_data(h);
    }
    let Ok(m) = loader::load(&chemin, false) else {
        return (0, 0);
    };
    let _ = m.import_names();
    for nom in ["Demo", "Fwd", "Absent", ""] {
        let _ = loader::export_by_name(&m, nom);
    }
    for ord in [0, 1, 2, 3, 0xffff, u32::MAX] {
        let _ = loader::export_by_ordinal(&m, ord);
    }
    let manifeste = crate::dlls::resource::manifest(m.base);
    let _ = crate::dlls::resource::resource_bytes(m.base, 1, 24);
    let _ = loader::list_modules();
    (1, manifeste.is_some() as u64)
}

/// L'image témoin est valide : chargée, avec son manifeste. Sans ce
/// contrôle, un témoin cassé ferait passer tous les cas pour des refus.
#[test]
fn l_image_temoin_se_charge() {
    let racine = dossier_temporaire("pe-temoin");
    for x86 in [false, true] {
        let octets = image_temoin(x86);
        let img = PeImage::parse(&octets).expect("témoin illisible");
        assert_eq!(img.x86, x86);
        assert_eq!(img.sections.len(), 4);
        if x86 {
            // Sans la couche 32 bits active, une image x86 n'est pas
            // projetée dans un processus 64 bits : seule la lecture compte.
            continue;
        }
        let dossier = racine.join(arch(x86));
        let issue = isole(DELAI_S, || {
            bac_a_sable(&dossier);
            exerce(&octets, &dossier)
        });
        assert_eq!(issue, Issue::Fini(1, 1), "témoin {} : {issue}", arch(x86));
    }
    let _ = std::fs::remove_dir_all(&racine);
}

#[test]
fn images_abimees_ne_plantent_pas_le_chargeur() {
    let graine = env_u64("WINLUX_PE_GRAINE").unwrap_or(GRAINE);
    let nombre = env_u64("WINLUX_PE_CAS").unwrap_or(CAS);
    let seul = env_u64("WINLUX_PE_SEUL");
    let racine = dossier_temporaire("pe-abime");
    let mut echecs = Vec::new();
    let (mut charges, mut refuses) = (0, 0);
    'archs: for x86 in [false, true] {
        for cas in 0..nombre {
            if seul.is_some_and(|s| s != cas) {
                continue;
            }
            if echecs.len() >= env_u64("WINLUX_PE_MAX_ECHECS").map_or(MAX_ECHECS, |n| n as usize) {
                break 'archs;
            }
            let (octets, journal) = cas_abime(graine, x86, cas);
            let dossier = racine.join(format!("{}-{cas:04}", arch(x86)));
            let issue = isole(DELAI_S, || {
                bac_a_sable(&dossier);
                exerce(&octets, &dossier)
            });
            let _ = std::fs::remove_dir_all(&dossier);
            match issue {
                Issue::Fini(1, _) => charges += 1,
                Issue::Fini(..) => refuses += 1,
                _ => {
                    let garde = racine.join(format!("{}-{cas:04}.exe", arch(x86)));
                    std::fs::write(&garde, &octets).unwrap();
                    echecs.push(format!(
                        "{} cas {cas} : {issue}\n    mutations : {}\n    fichier : {}",
                        arch(x86),
                        journal.join(" ; "),
                        garde.display()
                    ));
                }
            }
        }
    }
    eprintln!(
        "images abîmées (graine 0x{graine:x}) : {charges} chargées, {refuses} refusées, {} plantages",
        echecs.len()
    );
    if echecs.is_empty() {
        let _ = std::fs::remove_dir_all(&racine);
    }
    assert!(
        echecs.is_empty(),
        "le chargeur plante sur {} image(s) abîmée(s) ; rejouer avec \
         WINLUX_PE_GRAINE=0x{graine:x} WINLUX_PE_SEUL=<cas> :\n{}",
        echecs.len(),
        echecs.join("\n")
    );
}

/// Les lecteurs d'en-têtes seuls, dans le processus, sans fork ni
/// chargeur : utilisable sous Miri (`cargo +nightly miri test -p winlux
/// lecture_seule`), qui y signale lectures hors limites, arithmétique qui
/// déborde et comportements indéfinis. Une panique (débordement d'entier
/// en debug) est rapportée avec son cas.
#[test]
fn images_abimees_lecture_seule() {
    let graine = env_u64("WINLUX_PE_GRAINE").unwrap_or(GRAINE);
    let defaut = if cfg!(miri) { 6 } else { CAS };
    let nombre = env_u64("WINLUX_PE_CAS").unwrap_or(defaut);
    let mut echecs = Vec::new();
    for x86 in [false, true] {
        for cas in 0..nombre {
            let (octets, journal) = cas_abime(graine, x86, cas);
            let r = std::panic::catch_unwind(|| {
                let _ = PeImage::parse(&octets);
                let _ = PeImage::parse_il_only(&octets);
                let _ = PeImage::parse_resources(&octets);
                let _ = crate::pe::peek_subsystem(&octets);
                let _ = crate::setup::detect(&octets);
                let _ = crate::setup::burn::find_section(&octets);
                let _ = crate::setup::resource_section(&octets);
                let _ = crate::setup::squirrel::find_resource(&octets, "DATA", 131);
            });
            if r.is_err() {
                echecs.push(format!("{} cas {cas} : {}", arch(x86), journal.join(" ; ")));
            }
        }
    }
    assert!(
        echecs.is_empty(),
        "lecture d'en-têtes abîmés en panique (graine 0x{graine:x}) :\n{}",
        echecs.join("\n")
    );
}

/// Corpus pour la VM : `WINLUX_PE_CORPUS=<dossier>` ; lancé par
/// `scripts/pe-abime.sh corpus`. Un .exe par cas et un index TSV.
#[test]
#[ignore]
fn ecrit_le_corpus_pe_abime() {
    let Some(sortie) = std::env::var_os("WINLUX_PE_CORPUS") else {
        eprintln!("WINLUX_PE_CORPUS non défini : rien à écrire");
        return;
    };
    let sortie = std::path::PathBuf::from(sortie);
    std::fs::create_dir_all(&sortie).unwrap();
    let graine = env_u64("WINLUX_PE_GRAINE").unwrap_or(GRAINE);
    let nombre = env_u64("WINLUX_PE_CAS").unwrap_or(CAS);
    let mut index = format!("# graine 0x{graine:x}\nfichier\tarchitecture\tcas\tmutations\n");
    for x86 in [false, true] {
        let nom = format!("{}-temoin.exe", arch(x86));
        std::fs::write(sortie.join(&nom), image_temoin(x86)).unwrap();
        index.push_str(&format!("{nom}\t{}\ttémoin\t(aucune)\n", arch(x86)));
        for cas in 0..nombre {
            let (octets, journal) = cas_abime(graine, x86, cas);
            let nom = format!("{}-{cas:04}.exe", arch(x86));
            std::fs::write(sortie.join(&nom), octets).unwrap();
            index.push_str(&format!(
                "{nom}\t{}\t{cas}\t{}\n",
                arch(x86),
                journal.join(" ; ")
            ));
        }
    }
    std::fs::write(sortie.join("index.tsv"), index).unwrap();
}

/// Fichiers de reproduction des défauts trouvés (#352, #354, #361), pour
/// la VM : `WINLUX_PE_REPRO=<dossier>` ; `scripts/pe-abime.sh repro`.
/// Chacun est l'image témoin avec un seul défaut ; une fois corrigé, le
/// programme se lance et sort avec le code 0.
pub fn reproductions() -> Vec<(&'static str, Vec<u8>)> {
    let mut v = Vec::new();
    // #352 : taille de la ressource manifeste démesurée.
    let mut f = image_temoin(false);
    p32(&mut f, fo(0x3000) + 0x54, 0xffff_0000);
    v.push(("352-manifeste-demesure.exe", f));
    // #354 : le programme importe boucle.dll!Fwd, que boucle.dll transfère
    // à boucle.Fwd, c'est-à-dire à lui-même.
    let mut exe = image_temoin(false);
    exe[fo(0x2080)..fo(0x2080) + 12].copy_from_slice(b"boucle.dll\0\0");
    exe[fo(0x20A2)..fo(0x20A2) + 13].fill(0);
    exe[fo(0x20A2)..fo(0x20A2) + 4].copy_from_slice(b"Fwd\0");
    v.push(("354-importe-boucle.exe", exe));
    let mut dll = image_temoin(false);
    p16(&mut dll, COFF + 18, 0x2022); // DLL
    p32(&mut dll, OPT + 16, 0); // sans DllMain
    p64(&mut dll, OPT + 24, 0x1_9000_0000);
    dll[fo(0x2180)..fo(0x2180) + 11].copy_from_slice(b"boucle.dll\0");
    dll[fo(0x21A0)..fo(0x21A0) + 22].fill(0);
    dll[fo(0x21A0)..fo(0x21A0) + 11].copy_from_slice(b"boucle.Fwd\0");
    v.push(("boucle.dll", dll));
    // #361 : en-tête PE placé au-delà de SizeOfImage, image relogée.
    let mut f = vec![0u8; 0x2600];
    let nt = 0x2400;
    f[..2].copy_from_slice(b"MZ");
    p32(&mut f, E_LFANEW, nt as u32);
    f[nt..nt + 4].copy_from_slice(b"PE\0\0");
    let coff = nt + 4;
    p16(&mut f, coff, 0x8664);
    p16(&mut f, coff + 2, 1);
    p16(&mut f, coff + 16, 0xf0);
    p16(&mut f, coff + 18, 0x0022);
    let opt = coff + 20;
    p16(&mut f, opt, 0x20b);
    p32(&mut f, opt + 16, 0x1000);
    p64(&mut f, opt + 24, 0x1_0001); // non alignée : relogée
    p32(&mut f, opt + 32, 0x1000);
    p32(&mut f, opt + 36, 0x200);
    p16(&mut f, opt + 40, 6);
    p16(&mut f, opt + 48, 6);
    p32(&mut f, opt + 56, 0x2000);
    p32(&mut f, opt + 60, 0x200);
    p16(&mut f, opt + 68, 3);
    p64(&mut f, opt + 72, 0x10_0000);
    p64(&mut f, opt + 80, 0x1000);
    p64(&mut f, opt + 88, 0x10_0000);
    p64(&mut f, opt + 96, 0x1000);
    p32(&mut f, opt + 108, 16);
    p32(&mut f, 0x100, 0x1000); // bloc de relocations vide
    p32(&mut f, 0x104, 8);
    p32(&mut f, opt + 112 + 5 * 8, 0x100);
    p32(&mut f, opt + 116 + 5 * 8, 8);
    let sec = opt + 0xf0;
    f[sec..sec + 5].copy_from_slice(b".text");
    p32(&mut f, sec + 8, 0x200);
    p32(&mut f, sec + 12, 0x1000);
    p32(&mut f, sec + 16, 0x200);
    p32(&mut f, sec + 20, 0x200);
    p32(&mut f, sec + 36, 0x6000_0020);
    f[0x200..0x203].copy_from_slice(&[0x31, 0xC0, 0xC3]);
    v.push(("361-en-tete-hors-image.exe", f));
    // #359 : refusee.dll (256 Mio, relocation de type inconnu) refusée
    // 100 fois par LoadLibraryA, puis ouverte en écriture. Code de sortie
    // 0 si l'ouverture réussit, 5 si le fichier est resté verrouillé ; le
    // programme dort 8 s avant de sortir pour qu'on lise son VmSize.
    v.push(("359-charge-refusee-en-boucle.exe", programme_359()));
    let mut dll = vec![0u8; 0x400];
    dll[..2].copy_from_slice(b"MZ");
    p32(&mut dll, E_LFANEW, 0x40);
    dll[0x40..0x44].copy_from_slice(b"PE\0\0");
    p16(&mut dll, 0x44, 0x8664);
    p16(&mut dll, 0x46, 1);
    p16(&mut dll, 0x44 + 16, 0xf0);
    p16(&mut dll, 0x44 + 18, 0x2022);
    let opt = 0x58;
    p16(&mut dll, opt, 0x20b);
    p64(&mut dll, opt + 24, 0x1_0001);
    p32(&mut dll, opt + 32, 0x1000);
    p32(&mut dll, opt + 36, 0x200);
    p32(&mut dll, opt + 56, 0x1000_0000);
    p32(&mut dll, opt + 60, 0x200);
    p16(&mut dll, opt + 68, 3);
    p32(&mut dll, opt + 108, 16);
    p32(&mut dll, 0x180, 0x1000);
    p32(&mut dll, 0x184, 10);
    p16(&mut dll, 0x188, 5 << 12);
    p32(&mut dll, opt + 112 + 5 * 8, 0x180);
    p32(&mut dll, opt + 116 + 5 * 8, 10);
    let sec = opt + 0xf0;
    dll[sec..sec + 5].copy_from_slice(b".text");
    p32(&mut dll, sec + 8, 0x200);
    p32(&mut dll, sec + 12, 0x1000);
    p32(&mut dll, sec + 16, 0x200);
    p32(&mut dll, sec + 20, 0x200);
    p32(&mut dll, sec + 36, 0x6000_0020);
    v.push(("refusee.dll", dll));
    v.push(("374-comparestring-nul.exe", programme_374()));
    v.push(("376-localalloc-4-gio.exe", programme_376()));
    // Images du corpus : #370 (Squirrel) et #372 (section sans droits).
    v.push(("370-squirrel-pe32-0115.exe", cas_abime(GRAINE, true, 115).0));
    v.push((
        "372-section-sans-droits-0190.exe",
        cas_abime(GRAINE, false, 190).0,
    ));
    v
}

/// Programme de #359, assemblé à la main (x86-64, adresses relatives à RIP).
fn programme_359() -> Vec<u8> {
    let mut f = vec![0u8; 0xA00];
    f[..2].copy_from_slice(b"MZ");
    p32(&mut f, E_LFANEW, NT as u32);
    f[NT..NT + 4].copy_from_slice(b"PE\0\0");
    p16(&mut f, COFF, 0x8664);
    p16(&mut f, COFF + 2, 2);
    p16(&mut f, COFF + 16, 0xf0);
    p16(&mut f, COFF + 18, 0x0022);
    p16(&mut f, OPT, 0x20b);
    p32(&mut f, OPT + 16, 0x1000);
    p64(&mut f, OPT + 24, 0x1_4000_0000);
    p32(&mut f, OPT + 32, 0x1000);
    p32(&mut f, OPT + 36, 0x200);
    p16(&mut f, OPT + 40, 6);
    p16(&mut f, OPT + 48, 6);
    p32(&mut f, OPT + 56, 0x3000);
    p32(&mut f, OPT + 60, 0x400);
    p16(&mut f, OPT + 68, 3);
    p64(&mut f, OPT + 72, 0x10_0000);
    p64(&mut f, OPT + 80, 0x1000);
    p64(&mut f, OPT + 88, 0x10_0000);
    p64(&mut f, OPT + 96, 0x1000);
    p32(&mut f, OPT + 108, 16);
    let dirs = OPT + 112;
    p32(&mut f, dirs + 8, 0x2000); // imports
    p32(&mut f, dirs + 12, 0x28);
    p32(&mut f, dirs + 12 * 8, 0x2240); // IAT
    p32(&mut f, dirs + 12 * 8 + 4, 0x28);
    let st = OPT + 0xf0;
    for (i, (nom, rva, raw, taille, carac)) in [
        (&b".text"[..], 0x1000u32, 0x400u32, 0x200u32, 0x6000_0020u32),
        (&b".rdata"[..], 0x2000, 0x600, 0x400, 0xC000_0040),
    ]
    .into_iter()
    .enumerate()
    {
        let s = st + i * 40;
        f[s..s + nom.len()].copy_from_slice(nom);
        p32(&mut f, s + 8, taille);
        p32(&mut f, s + 12, rva);
        p32(&mut f, s + 16, taille);
        p32(&mut f, s + 20, raw);
        p32(&mut f, s + 36, carac);
    }
    // .rdata (RVA 0x2000 = fichier 0x600) : descripteur, ILT, IAT, noms.
    let d = |rva: usize| rva - 0x2000 + 0x600;
    p32(&mut f, d(0x2000), 0x2200);
    p32(&mut f, d(0x2000) + 12, 0x2280);
    p32(&mut f, d(0x2000) + 16, 0x2240);
    let fonctions: [&[u8]; 4] = [b"LoadLibraryA", b"CreateFileA", b"Sleep", b"ExitProcess"];
    for (i, nom) in fonctions.iter().enumerate() {
        let hn = 0x22A0 + i * 0x18;
        p64(&mut f, d(0x2200 + i * 8), hn as u64);
        p64(&mut f, d(0x2240 + i * 8), hn as u64);
        f[d(hn) + 2..d(hn) + 2 + nom.len()].copy_from_slice(nom);
    }
    f[d(0x2280)..d(0x2280) + 12].copy_from_slice(b"KERNEL32.dll");
    f[d(0x2300)..d(0x2300) + 11].copy_from_slice(b"refusee.dll");
    // .text (RVA 0x1000 = fichier 0x400).
    let mut c: Vec<u8> = Vec::new();
    let rip = |c: &Vec<u8>, fin: usize, cible: u32| -> [u8; 4] {
        (cible as i64 - (0x1000 + c.len() + fin) as i64).to_le_bytes()[..4]
            .try_into()
            .unwrap()
    };
    let iat = |i: u32| 0x2240 + i * 8;
    c.extend([0x48, 0x83, 0xEC, 0x38]); // sub rsp, 0x38
    c.extend([0xBB, 100, 0, 0, 0]); // mov ebx, 100
    let boucle = c.len();
    c.extend([0x48, 0x8D, 0x0D]); // lea rcx, [rip+nom]
    let r = rip(&c, 4, 0x2300);
    c.extend(r);
    c.extend([0xFF, 0x15]); // call [LoadLibraryA]
    let r = rip(&c, 4, iat(0));
    c.extend(r);
    c.extend([0xFF, 0xCB]); // dec ebx
    let saut = boucle as i64 - (c.len() + 2) as i64;
    c.extend([0x75, saut as u8]); // jnz boucle
    c.extend([0x48, 0x8D, 0x0D]); // lea rcx, [rip+nom]
    let r = rip(&c, 4, 0x2300);
    c.extend(r);
    c.extend([0xBA, 0, 0, 0, 0x40]); // mov edx, GENERIC_WRITE
    c.extend([0x45, 0x31, 0xC0, 0x45, 0x31, 0xC9]); // xor r8d, r8d ; xor r9d, r9d
    c.extend([0x48, 0xC7, 0x44, 0x24, 0x20, 3, 0, 0, 0]); // OPEN_EXISTING
    c.extend([0x48, 0xC7, 0x44, 0x24, 0x28, 0x80, 0, 0, 0]); // FILE_ATTRIBUTE_NORMAL
    c.extend([0x48, 0xC7, 0x44, 0x24, 0x30, 0, 0, 0, 0]); // hTemplateFile
    c.extend([0xFF, 0x15]); // call [CreateFileA]
    let r = rip(&c, 4, iat(1));
    c.extend(r);
    c.extend([0x48, 0x89, 0xC6]); // mov rsi, rax
    c.extend([0xB9, 0x40, 0x1F, 0, 0]); // mov ecx, 8000
    c.extend([0xFF, 0x15]); // call [Sleep]
    let r = rip(&c, 4, iat(2));
    c.extend(r);
    c.extend([0x31, 0xC9]); // xor ecx, ecx
    c.extend([0x48, 0x83, 0xFE, 0xFF]); // cmp rsi, -1
    c.extend([0x75, 0x05]); // jne +5
    c.extend([0xB9, 5, 0, 0, 0]); // mov ecx, 5
    c.extend([0xFF, 0x15]); // call [ExitProcess]
    let r = rip(&c, 4, iat(3));
    c.extend(r);
    f[0x400..0x400 + c.len()].copy_from_slice(&c);
    f
}

/// Petit programme x64 qui n'importe que de KERNEL32 : même disposition que
/// `programme_359` (.text en 0x1000, imports en 0x2000, IAT en 0x2240,
/// noms en 0x22A0, données libres à partir de 0x2300). `code` reçoit le
/// tampon d'instructions et rend les données à poser en 0x2300.
fn programme(fonctions: &[&[u8]], donnees: &[u8], code: impl FnOnce(&mut Asm)) -> Vec<u8> {
    let mut f = programme_359();
    let d = |rva: usize| rva - 0x2000 + 0x600;
    f[d(0x2200)..d(0x2400)].fill(0);
    f[0x400..0x600].fill(0);
    for (i, nom) in fonctions.iter().enumerate() {
        let hn = 0x22A0 + i * 0x18;
        p64(&mut f, d(0x2200 + i * 8), hn as u64);
        p64(&mut f, d(0x2240 + i * 8), hn as u64);
        f[d(hn) + 2..d(hn) + 2 + nom.len()].copy_from_slice(nom);
    }
    f[d(0x2280)..d(0x2280) + 12].copy_from_slice(b"KERNEL32.dll");
    f[d(0x2300)..d(0x2300) + donnees.len()].copy_from_slice(donnees);
    let mut a = Asm(Vec::new());
    code(&mut a);
    f[0x400..0x400 + a.0.len()].copy_from_slice(&a.0);
    f
}

/// Tampon d'instructions placé en RVA 0x1000.
struct Asm(Vec<u8>);

impl Asm {
    fn o(&mut self, octets: &[u8]) -> &mut Self {
        self.0.extend(octets);
        self
    }
    /// Déplacement relatif à RIP vers `cible`, l'instruction finissant
    /// `apres` octets après lui.
    fn rip(&mut self, cible: u32, apres: usize) -> &mut Self {
        let fin = 0x1000 + self.0.len() + 4 + apres;
        let d = (cible as i64 - fin as i64) as i32;
        self.0.extend(d.to_le_bytes());
        self
    }
    /// call [IAT + 8 i]
    fn appel(&mut self, i: u32) -> &mut Self {
        self.o(&[0xFF, 0x15]).rip(0x2240 + i * 8, 0)
    }
}

/// #374 : CompareStringA(0x400, 0, NULL, 3, "abc", 3). Code de sortie :
/// GetLastError() si l'appel rend 0 (87 attendu), 0xEEEE sinon.
fn programme_374() -> Vec<u8> {
    programme(
        &[b"CompareStringA", b"GetLastError", b"ExitProcess"],
        b"abc\0",
        |a| {
            a.o(&[0x48, 0x83, 0xEC, 0x38]) // sub rsp, 0x38
                .o(&[0xB9, 0x00, 0x04, 0, 0]) // mov ecx, 0x400
                .o(&[0x31, 0xD2]) // xor edx, edx
                .o(&[0x45, 0x31, 0xC0]) // xor r8d, r8d : chaîne nulle
                .o(&[0x41, 0xB9, 3, 0, 0, 0]) // mov r9d, 3
                .o(&[0x48, 0x8D, 0x05]) // lea rax, [rip+"abc"]
                .rip(0x2300, 0)
                .o(&[0x48, 0x89, 0x44, 0x24, 0x20]) // mov [rsp+0x20], rax
                .o(&[0x48, 0xC7, 0x44, 0x24, 0x28, 3, 0, 0, 0]) // 3
                .appel(0)
                .o(&[0x89, 0xC3]) // mov ebx, eax
                .appel(1)
                .o(&[0x89, 0xC1]) // mov ecx, eax
                .o(&[0x85, 0xDB]) // test ebx, ebx
                .o(&[0x74, 0x05]) // jz +5
                .o(&[0xB9, 0xEE, 0xEE, 0, 0]) // mov ecx, 0xEEEE
                .appel(2);
        },
    )
}

/// #376 : LocalAlloc(LPTR, 0xFFFFFFFF), chronométré. Code de sortie : la
/// durée de l'appel en millisecondes (GetTickCount).
fn programme_376() -> Vec<u8> {
    programme(
        &[b"GetTickCount", b"LocalAlloc", b"ExitProcess"],
        b"",
        |a| {
            a.o(&[0x48, 0x83, 0xEC, 0x28]) // sub rsp, 0x28
                .appel(0)
                .o(&[0x89, 0xC6]) // mov esi, eax
                .o(&[0xB9, 0x40, 0, 0, 0]) // mov ecx, LPTR
                .o(&[0xBA, 0xFF, 0xFF, 0xFF, 0xFF]) // mov edx, 0xFFFFFFFF
                .appel(1)
                .appel(0)
                .o(&[0x29, 0xF0]) // sub eax, esi
                .o(&[0x89, 0xC1]) // mov ecx, eax
                .appel(2);
        },
    )
}

#[test]
#[ignore]
fn ecrit_les_reproductions() {
    let Some(sortie) = std::env::var_os("WINLUX_PE_REPRO") else {
        return;
    };
    let sortie = std::path::PathBuf::from(sortie);
    std::fs::create_dir_all(&sortie).unwrap();
    for (nom, octets) in reproductions() {
        std::fs::write(sortie.join(nom), octets).unwrap();
    }
}

#[test]
fn les_reproductions_se_lisent() {
    // Les images tirées du corpus (#370, #372) n'ont pas à se lire.
    for (nom, octets) in reproductions()
        .into_iter()
        .filter(|(n, _)| !n.starts_with("370-") && !n.starts_with("372-"))
    {
        assert!(PeImage::parse(&octets).is_ok(), "{nom}");
    }
}

#[test]
fn le_corpus_est_reproductible() {
    for x86 in [false, true] {
        for cas in [0, 1, 17, 299] {
            assert_eq!(cas_abime(GRAINE, x86, cas), cas_abime(GRAINE, x86, cas));
        }
        assert_ne!(cas_abime(GRAINE, x86, 1).0, cas_abime(GRAINE, x86, 2).0);
    }
}

/// Nombre de projections du processus (lignes de /proc/self/maps).
fn projections() -> u64 {
    std::fs::read_to_string("/proc/self/maps").map_or(0, |m| m.lines().count() as u64)
}

/// Les fichiers de reproduction passés au chargeur, chacun dans un processus
/// à part : ni plantage, ni débordement de pile, ni projection ou verrou
/// laissés par un chargement refusé.
#[test]
fn les_reproductions_ne_plantent_pas_le_chargeur() {
    let fichiers = reproductions();
    let octets = |nom: &str| fichiers.iter().find(|(n, _)| *n == nom).unwrap().1.clone();
    let racine = dossier_temporaire("pe-repro");
    let mut echecs = Vec::new();
    let mut verifie = |nom: &str, issue: Issue, attendu: fn(u64, u64) -> bool| {
        let bon = matches!(issue, Issue::Fini(a, b) if attendu(a, b));
        if !bon {
            echecs.push(format!("{nom} : {issue}"));
        }
    };
    // #352 et #361 : tout le parcours d'exerce.
    for nom in ["352-manifeste-demesure.exe", "361-en-tete-hors-image.exe"] {
        let f = octets(nom);
        let dossier = racine.join(nom);
        let issue = isole(DELAI_S, || {
            bac_a_sable(&dossier);
            exerce(&f, &dossier)
        });
        verifie(nom, issue, |_, _| true);
    }
    // #354 : export transféré à lui-même, résolu par nom et par ordinal.
    let dll = octets("boucle.dll");
    let dossier = racine.join("354");
    let issue = isole(DELAI_S, || {
        bac_a_sable(&dossier);
        if crate::process::teb() == 0 {
            crate::process::init_thread();
        }
        let chemin = dossier.join("boucle.dll");
        std::fs::write(&chemin, &dll).unwrap();
        let m = loader::load(&chemin, false).unwrap();
        let a = loader::export_by_name(&m, "Fwd");
        let b = loader::export_by_ordinal(&m, 2);
        (a.is_some() as u64, b.is_some() as u64)
    });
    verifie("354 boucle.dll!Fwd", issue, |_, _| true);
    // #359 : cent chargements refusés ne laissent ni projection ni verrou.
    let dll = octets("refusee.dll");
    let dossier = racine.join("359");
    let issue = isole(DELAI_S, || {
        bac_a_sable(&dossier);
        if crate::process::teb() == 0 {
            crate::process::init_thread();
        }
        let chemin = dossier.join("refusee.dll");
        std::fs::write(&chemin, &dll).unwrap();
        let _ = loader::load(&chemin, false);
        let avant = projections();
        for _ in 0..100 {
            assert!(loader::load(&chemin, false).is_err());
        }
        let apres = projections();
        (
            apres.saturating_sub(avant),
            crate::image_lock::in_use(&chemin) as u64,
        )
    });
    if let Issue::Fini(plus, verrou) = issue {
        eprintln!("359 : {plus} projection(s) de plus, verrou {verrou}");
    }
    verifie("359 refusee.dll x100", issue, |plus, verrou| {
        plus < 10 && verrou == 0
    });
    let _ = std::fs::remove_dir_all(&racine);
    assert!(echecs.is_empty(), "{}", echecs.join("\n"));
}

/// Les images de la graine par défaut qui faisaient planter le chargeur de
/// master au 19/12/2026 (relevé complet, sans plafond), avec l'issue qui
/// les couvre : (PE32 ?, cas, issue). Rejouées à chaque passage, elles
/// gardent ces défauts fermés même si la graine ou le nombre de cas change.
pub const CAS_CONNUS: &[(bool, u64, u32)] = &[
    (false, 64, 372),
    (false, 74, 370),
    (false, 108, 370),
    (false, 190, 372),
    (false, 204, 370),
    (false, 207, 352),
    (false, 210, 352),
    (false, 214, 352),
    (false, 215, 352),
    (false, 239, 370),
    (false, 245, 370),
    (false, 246, 352),
    (false, 247, 370),
    (false, 262, 370),
    (false, 273, 370),
    (true, 8, 352),
    (true, 33, 352),
    (true, 59, 370),
    (true, 102, 370),
    (true, 115, 370),
    (true, 131, 370),
    (true, 156, 352),
    (true, 159, 352),
    (true, 178, 370),
    (true, 187, 352),
    (true, 193, 352),
    (true, 213, 370),
    (true, 214, 370),
    (true, 294, 370),
];

/// Non-régression : chacune des images de `CAS_CONNUS`, dans un processus à
/// part, est chargée ou refusée sans planter.
#[test]
fn les_images_qui_plantaient_ne_plantent_plus() {
    let racine = dossier_temporaire("pe-connus");
    let mut echecs = Vec::new();
    for &(x86, cas, issue) in CAS_CONNUS {
        let (octets, journal) = cas_abime(GRAINE, x86, cas);
        let dossier = racine.join(format!("{}-{cas:04}", arch(x86)));
        let r = isole(DELAI_S, || {
            bac_a_sable(&dossier);
            exerce(&octets, &dossier)
        });
        if r.plantage() {
            echecs.push(format!(
                "{} cas {cas} (#{issue}) : {r} ; {}",
                arch(x86),
                journal.join(" ; ")
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&racine);
    assert!(echecs.is_empty(), "{}", echecs.join("\n"));
}
