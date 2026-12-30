//! Installateurs WiX Burn (« bundles ») : vc_redist.x64.exe, les
//! redistribuables .NET/DirectX et beaucoup d'installeurs d'applications.
//!
//! Un bundle est un `.exe` avec une section `.wixburn` qui décrit des
//! « conteneurs » collés à la fin du fichier, chacun un cabinet (CAB) :
//! - le conteneur 0 (interface) contient le manifeste `BurnManifest.xml`,
//!   sous le nom `0` ;
//! - les suivants contiennent les paquets (MSI, cabinets externes, `.exe`).
//!
//! Winlux n'exécute pas le moteur Burn : il lit le manifeste et installe la
//! chaîne lui-même. Les paquets MSI passent par le msiexec maison (les DLL
//! système vont dans `C:\Windows\System32`, où le chargeur les trouve), les
//! paquets `.exe` sont relancés par Winlux avec leur ligne de commande
//! d'installation, les mises à jour Windows (`.msu`, `.msp`) sont ignorées.

use crate::msi::cab::Cabinet;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAGIC: u32 = 0x00f1_4300;

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// En-tête `.wixburn` : taille du moteur, signature d'origine et tailles
/// des conteneurs.
#[derive(Debug, PartialEq, Eq)]
pub struct Section {
    pub stub_size: usize,
    /// Signature Authenticode du moteur (position et taille), 0 sans
    /// signature. Dans un bundle signé (vc_redist.x64.exe), elle est
    /// rangée juste après le conteneur 0 : les suivants viennent après elle.
    pub signature_offset: usize,
    pub signature_size: usize,
    pub containers: Vec<usize>,
}

/// Cherche la section `.wixburn` d'un PE.
pub fn find_section(data: &[u8]) -> Option<Section> {
    if data.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(data, 0x3c)? as usize;
    if data.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let n = u16::from_le_bytes([*data.get(pe + 6)?, *data.get(pe + 7)?]) as usize;
    let opt = u16::from_le_bytes([*data.get(pe + 20)?, *data.get(pe + 21)?]) as usize;
    let table = pe + 24 + opt;
    for i in 0..n.min(96) {
        let s = table + i * 40;
        if data.get(s..s + 8)? != b".wixburn" {
            continue;
        }
        let raw = u32_at(data, s + 20)? as usize;
        if u32_at(data, raw)? != MAGIC {
            return None;
        }
        let stub_size = u32_at(data, raw + 24)? as usize;
        let signature_offset = u32_at(data, raw + 32)? as usize;
        let signature_size = u32_at(data, raw + 36)? as usize;
        let count = u32_at(data, raw + 44)? as usize;
        if count > 64 {
            return None;
        }
        let containers = (0..count)
            .map(|k| u32_at(data, raw + 48 + 4 * k).map(|v| v as usize))
            .collect::<Option<Vec<_>>>()?;
        return Some(Section {
            stub_size,
            signature_offset,
            signature_size,
            containers,
        });
    }
    None
}

/// Données du conteneur `index` (0 : interface et manifeste).
pub fn container<'a>(data: &'a [u8], s: &Section, index: usize) -> Option<&'a [u8]> {
    let mut start = s.stub_size + s.containers.get(..index)?.iter().sum::<usize>();
    let first_end = s.stub_size + *s.containers.first()?;
    if index > 0 && s.signature_size > 0 && s.signature_offset >= first_end {
        start += s.signature_offset + s.signature_size - first_end;
    }
    data.get(start..start + *s.containers.get(index)?)
}

// ---------- Mini-lecteur XML (suffisant pour BurnManifest.xml) ----------

#[derive(Debug, Clone)]
pub struct Element {
    pub name: String,
    pub attrs: HashMap<String, String>,
    /// Profondeur dans l'arbre (0 : racine).
    pub depth: usize,
}

impl Element {
    pub fn attr(&self, k: &str) -> &str {
        self.attrs.get(k).map(String::as_str).unwrap_or("")
    }
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Éléments ouvrants dans l'ordre du document, avec leur profondeur.
pub fn elements(xml: &str) -> Vec<Element> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        if rest.starts_with('?') || rest.starts_with('!') {
            match rest.find('>') {
                Some(gt) => rest = &rest[gt + 1..],
                None => break,
            }
            continue;
        }
        let Some(gt) = rest.find('>') else { break };
        let tag = &rest[..gt];
        rest = &rest[gt + 1..];
        if let Some(_close) = tag.strip_prefix('/') {
            depth = depth.saturating_sub(1);
            continue;
        }
        let self_closing = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let mut attrs = HashMap::new();
        let mut a = &tag[name_end..];
        while let Some(eq) = a.find('=') {
            let key = a[..eq].trim().to_string();
            let after = a[eq + 1..].trim_start();
            let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                break;
            };
            let body = &after[1..];
            let Some(end) = body.find(q) else { break };
            attrs.insert(key, unescape(&body[..end]));
            a = &body[end + 1..];
        }
        out.push(Element {
            name: tag[..name_end].to_string(),
            attrs,
            depth,
        });
        if !self_closing {
            depth += 1;
        }
    }
    out
}

// ---------- Manifeste ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageKind {
    Msi,
    Exe,
    Msu,
    Msp,
}

#[derive(Debug, Clone)]
pub struct Package {
    pub kind: PackageKind,
    pub id: String,
    pub product_code: String,
    pub install_args: String,
    pub uninstall_args: String,
    /// `InstallCondition` du paquet (vide : toujours installé).
    pub condition: String,
    pub payloads: Vec<String>,
    /// Propriétés `MsiProperty` passées au paquet MSI (valeurs à formater).
    pub msi_props: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct Payload {
    pub file_path: String,
    pub source_path: String,
}

#[derive(Debug, Default)]
pub struct Manifest {
    /// Bundle « par machine » (`Registration PerMachine="yes"`) : demande
    /// les droits d'administrateur (#2180).
    pub per_machine: bool,
    /// Identifiant du bundle (`Registration Id`) : nom de son entrée
    /// Uninstall et de son dossier du cache des paquets (#1115).
    pub bundle_id: String,
    /// Codes de mise à niveau (`RelatedBundle Action="Upgrade"`) : la
    /// famille du bundle, inscrite en `BundleUpgradeCode` (#1115).
    pub upgrade_codes: Vec<String>,
    pub name: String,
    /// `Arp DisplayVersion`, sinon la version du bundle.
    pub display_version: String,
    pub version: String,
    pub publisher: String,
    /// Variables déclarées par le bundle (`<Variable Id Value>`), dans
    /// l'ordre : leur valeur par défaut.
    pub variables: Vec<(String, String)>,
    /// Conteneur → index de pièce jointe.
    pub containers: HashMap<String, usize>,
    pub payloads: HashMap<String, Payload>,
    pub chain: Vec<Package>,
    /// Variables remplies par une `RegistrySearch` → nom de la valeur lue.
    pub registry_searches: HashMap<String, String>,
}

pub fn parse_manifest(xml: &str) -> Manifest {
    let mut m = Manifest::default();
    let els = elements(xml);
    let mut current: Option<(usize, Package)> = None;
    for e in &els {
        if let Some((depth, _)) = &current {
            if e.depth <= *depth {
                m.chain.push(current.take().unwrap().1);
            }
        }
        match e.name.as_str() {
            "Registration" => {
                m.per_machine |= e.attr("PerMachine").eq_ignore_ascii_case("yes");
                if m.version.is_empty() {
                    m.version = e.attr("Version").to_string();
                }
                if m.bundle_id.is_empty() {
                    m.bundle_id = e.attr("Id").to_string();
                }
            }
            "Arp" => {
                m.name = e.attr("DisplayName").to_string();
                m.publisher = e.attr("Publisher").to_string();
                m.display_version = e.attr("DisplayVersion").to_string();
            }
            "RelatedBundle" if e.attr("Action").eq_ignore_ascii_case("upgrade") => {
                m.upgrade_codes.push(e.attr("Id").to_string());
            }
            "Variable" => m
                .variables
                .push((e.attr("Id").to_string(), e.attr("Value").to_string())),
            "MsiProperty" => {
                if let Some((_, p)) = current.as_mut() {
                    p.msi_props
                        .push((e.attr("Id").to_string(), e.attr("Value").to_string()));
                }
            }
            "RegistrySearch" => {
                m.registry_searches
                    .insert(e.attr("Variable").to_string(), e.attr("Value").to_string());
            }
            "Container" => {
                if let Ok(i) = e.attr("AttachedIndex").parse() {
                    m.containers.insert(e.attr("Id").to_string(), i);
                }
            }
            "Payload" => {
                m.payloads.insert(
                    e.attr("Id").to_string(),
                    Payload {
                        file_path: e.attr("FilePath").to_string(),
                        source_path: e.attr("SourcePath").to_string(),
                    },
                );
            }
            "MsiPackage" | "ExePackage" | "MsuPackage" | "MspPackage" => {
                let kind = match e.name.as_str() {
                    "MsiPackage" => PackageKind::Msi,
                    "ExePackage" => PackageKind::Exe,
                    "MsuPackage" => PackageKind::Msu,
                    _ => PackageKind::Msp,
                };
                current = Some((
                    e.depth,
                    Package {
                        kind,
                        id: e.attr("Id").to_string(),
                        product_code: e.attr("ProductCode").to_string(),
                        install_args: e.attr("InstallArguments").to_string(),
                        uninstall_args: e.attr("UninstallArguments").to_string(),
                        condition: e.attr("InstallCondition").to_string(),
                        payloads: Vec::new(),
                        msi_props: Vec::new(),
                    },
                ));
            }
            "PayloadRef" => {
                if let Some((_, p)) = current.as_mut() {
                    p.payloads.push(e.attr("Id").to_string());
                }
            }
            _ => {}
        }
    }
    if let Some((_, p)) = current {
        m.chain.push(p);
    }
    m
}

// ---------- Conditions d'installation ----------
//
// Sous-ensemble de la syntaxe des conditions Burn : variables, chaînes
// entre guillemets, versions `v10.0`, nombres, `= <> < > <= >=`, `NOT`,
// `AND`, `OR` et parenthèses. Winlux se présente comme un Windows 10 64 bits
// sur x64 : vc_redist n'installe ainsi ni ses paquets ARM64 ni ses mises à
// jour pour Windows 7/8.

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Str(String),
    Version(Vec<u64>),
    Num(i64),
    Empty,
}

impl Value {
    fn truthy(&self) -> bool {
        match self {
            Value::Str(s) => !s.is_empty(),
            Value::Version(v) => v.iter().any(|n| *n != 0),
            Value::Num(n) => *n != 0,
            Value::Empty => false,
        }
    }
}

fn parse_version(s: &str) -> Option<Vec<u64>> {
    s.split('.').map(|p| p.parse().ok()).collect()
}

/// Variables du bundle pendant l'installation : valeurs par défaut du
/// manifeste, puis celles de la ligne de commande (`Include_core=1`).
pub type Vars = HashMap<String, String>;

/// Dossiers connus du moteur Burn, aux mêmes emplacements que pour
/// Windows Installer (`msi::install`).
fn builtin_folder(name: &str) -> Option<String> {
    // Dossiers du profil sous `C:\Users\<compte>`, comme %LOCALAPPDATA% (#1724).
    let profile = |rel: &str| crate::paths::profile_path(rel) + "\\";
    Some(
        match name {
            "ProgramFilesFolder" => "C:\\Program Files (x86)\\",
            "ProgramFiles64Folder" | "ProgramFiles6432Folder" => "C:\\Program Files\\",
            "CommonFilesFolder" => "C:\\Program Files (x86)\\Common Files\\",
            "CommonFiles64Folder" | "CommonFiles6432Folder" => "C:\\Program Files\\Common Files\\",
            "WindowsVolume" => "C:\\",
            "WindowsFolder" => "C:\\windows\\",
            // Comme Windows Installer : SystemFolder est SysWOW64 (#1789).
            "SystemFolder" => crate::msi::install::SYSTEM_FOLDER_32,
            "System64Folder" => crate::msi::install::SYSTEM_FOLDER_64,
            "TempFolder" => return Some(profile("AppData\\Local\\Temp")),
            "AppDataFolder" => return Some(profile("AppData\\Roaming")),
            "LocalAppDataFolder" => return Some(profile("AppData\\Local")),
            "CommonAppDataFolder" => "C:\\ProgramData\\",
            "PersonalFolder" => return Some(profile("Documents")),
            _ => return None,
        }
        .to_string(),
    )
}

/// Remplace les `[Variable]` d'une chaîne (valeurs elles-mêmes formatées,
/// profondeur bornée). Une variable inconnue devient vide, comme dans Burn.
pub fn format(vars: &Vars, text: &str) -> String {
    fn go(vars: &Vars, text: &str, depth: u32) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(open) = rest.find('[') {
            let Some(len) = rest[open + 1..].find(']') else {
                break;
            };
            out.push_str(&rest[..open]);
            let name = &rest[open + 1..open + 1 + len];
            let builtin;
            let value = match vars.get(name) {
                Some(v) => v.as_str(),
                None => {
                    builtin = builtin_folder(name).unwrap_or_default();
                    builtin.as_str()
                }
            };
            if depth < 8 {
                out.push_str(&go(vars, value, depth + 1));
            } else {
                out.push_str(value);
            }
            rest = &rest[open + 2 + len..];
        }
        out.push_str(rest);
        out
    }
    go(vars, text, 0)
}

/// Variables de départ : valeurs du manifeste, ligne de commande, puis ce
/// que l'interface du bundle ferait avant d'installer. L'interface de
/// Python, par exemple, choisit `TargetDir` (vide par défaut) entre
/// `DefaultJustForMeTargetDir` et `DefaultAllUsersTargetDir`.
pub fn initial_vars(m: &Manifest, overrides: &[(String, String)]) -> Vars {
    let mut vars: Vars = m.variables.iter().cloned().collect();
    for (k, v) in overrides {
        vars.insert(k.clone(), v.clone());
    }
    // Le CRT universel (ucrtbase.dll) fait partie de Winlux : l'interface de
    // Python le constate et saute son paquet ucrt.msi, téléchargé à part
    // pour Windows 7 et 8 (#1568).
    vars.entry("CRTInstalled".into())
        .or_insert_with(|| "1".into());
    let unset = |vars: &Vars, k: &str| vars.get(k).is_some_and(|v| v.is_empty());
    if unset(&vars, "TargetDir") {
        let all_users = vars
            .get("InstallAllUsers")
            .is_some_and(|v| parse_value(v).truthy());
        let pick = ["DefaultCustomTargetDir"]
            .into_iter()
            .chain(Some(if all_users {
                "DefaultAllUsersTargetDir"
            } else {
                "DefaultJustForMeTargetDir"
            }))
            .find_map(|k| vars.get(k).filter(|v| !v.is_empty()).cloned());
        if let Some(dir) = pick {
            let dir = format(&vars, &dir);
            vars.insert("TargetDir".into(), dir);
        }
    }
    vars
}

/// Valeur d'une variable du bundle : `-1`, `0`, `1` sont des nombres (une
/// condition `Include_core` est vraie pour `1`), `v1.2` une version, le
/// reste une chaîne.
fn parse_value(v: &str) -> Value {
    if v.is_empty() {
        return Value::Empty;
    }
    if let Ok(n) = v.parse() {
        return Value::Num(n);
    }
    if let Some(ver) = v.strip_prefix(['v', 'V']).and_then(parse_version) {
        return Value::Version(ver);
    }
    Value::Str(v.to_string())
}

fn variable(m: &Manifest, vars: &Vars, name: &str) -> Value {
    if let Some(v) = vars.get(name) {
        return parse_value(v);
    }
    match name {
        "VersionNT" | "VersionNT64" => Value::Version(vec![10, 0, 0, 0]),
        "NativeMachine" => Value::Num(0x8664),
        "ProcessorArchitecture" => Value::Num(9),
        "Privileged" | "AdminUser" => Value::Num(1),
        _ => match m.registry_searches.get(name).map(String::as_str) {
            Some(v) if v.eq_ignore_ascii_case("PROCESSOR_ARCHITECTURE") => {
                Value::Str("AMD64".into())
            }
            _ => Value::Empty,
        },
    }
}

fn tokens(s: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut t = String::from("\"");
            loop {
                match chars.next()? {
                    '"' => break,
                    ch => t.push(ch),
                }
            }
            out.push(t);
        } else if "()".contains(c) {
            out.push(chars.next()?.to_string());
        } else if "=<>~".contains(c) {
            let mut t = String::new();
            while let Some(&ch) = chars.peek() {
                if !"=<>~".contains(ch) {
                    break;
                }
                t.push(ch);
                chars.next();
            }
            out.push(t);
        } else {
            let mut t = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() || "()=<>~\"".contains(ch) {
                    break;
                }
                t.push(ch);
                chars.next();
            }
            out.push(t);
        }
    }
    Some(out)
}

struct Eval<'a> {
    m: &'a Manifest,
    vars: &'a Vars,
    t: Vec<String>,
    i: usize,
}

impl Eval<'_> {
    fn peek_word(&self, w: &str) -> bool {
        self.t
            .get(self.i)
            .is_some_and(|t| t.eq_ignore_ascii_case(w))
    }
    fn or(&mut self) -> Option<bool> {
        let mut v = self.and()?;
        while self.peek_word("OR") {
            self.i += 1;
            v |= self.and()?;
        }
        Some(v)
    }
    fn and(&mut self) -> Option<bool> {
        let mut v = self.not()?;
        while self.peek_word("AND") {
            self.i += 1;
            v &= self.not()?;
        }
        Some(v)
    }
    fn not(&mut self) -> Option<bool> {
        if self.peek_word("NOT") {
            self.i += 1;
            return Some(!self.not()?);
        }
        self.comparison()
    }
    fn comparison(&mut self) -> Option<bool> {
        if self.peek_word("(") {
            self.i += 1;
            let v = self.or()?;
            if !self.peek_word(")") {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        let left = self.operand()?;
        let op = match self.t.get(self.i).map(String::as_str) {
            Some(o @ ("=" | "<>" | "<" | ">" | "<=" | ">=" | "~=" | "~<>")) => o.to_string(),
            _ => return Some(left.truthy()),
        };
        self.i += 1;
        let right = self.operand()?;
        let ord = match (&left, &right) {
            (Value::Version(a), Value::Version(b)) => {
                let n = a.len().max(b.len());
                let pad = |v: &Vec<u64>| {
                    (0..n)
                        .map(|k| v.get(k).copied().unwrap_or(0))
                        .collect::<Vec<_>>()
                };
                pad(a).cmp(&pad(b))
            }
            (Value::Num(a), Value::Num(b)) => a.cmp(b),
            (Value::Str(a), Value::Str(b)) if op.starts_with('~') => {
                a.to_lowercase().cmp(&b.to_lowercase())
            }
            (Value::Str(a), Value::Str(b)) => a.cmp(b),
            (Value::Empty, Value::Empty) => std::cmp::Ordering::Equal,
            _ => return Some(op.ends_with("<>")),
        };
        use std::cmp::Ordering::*;
        Some(match op.trim_start_matches('~') {
            "=" => ord == Equal,
            "<>" => ord != Equal,
            "<" => ord == Less,
            ">" => ord == Greater,
            "<=" => ord != Greater,
            _ => ord != Less,
        })
    }
    fn operand(&mut self) -> Option<Value> {
        let t = self.t.get(self.i)?.clone();
        self.i += 1;
        if let Some(s) = t.strip_prefix('"') {
            return Some(Value::Str(s.to_string()));
        }
        if let Some(v) = t.strip_prefix(['v', 'V']).and_then(parse_version) {
            return Some(Value::Version(v));
        }
        if let Ok(n) = t.parse() {
            return Some(Value::Num(n));
        }
        if t.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Some(variable(self.m, self.vars, &t));
        }
        None
    }
}

/// Le paquet doit-il être installé ? Une condition illisible l'installe,
/// comme avant la prise en charge des conditions.
pub fn should_install(m: &Manifest, vars: &Vars, condition: &str) -> bool {
    if condition.trim().is_empty() {
        return true;
    }
    let Some(t) = tokens(condition) else {
        return true;
    };
    let mut e = Eval { m, vars, t, i: 0 };
    match e.or() {
        Some(v) if e.i == e.t.len() => v,
        _ => true,
    }
}

/// Bundle complet : manifeste et contenu de chaque fichier embarqué
/// (par `SourcePath`, comme `a0`, `a1`…).
pub struct Bundle {
    pub manifest: Manifest,
    pub files: HashMap<String, Vec<u8>>,
}

pub fn open(data: &[u8]) -> Result<Bundle, String> {
    let s = find_section(data).ok_or("pas un installateur WiX Burn")?;
    let ux = container(data, &s, 0).ok_or("conteneur d'interface tronqué")?;
    let mut xml = None;
    Cabinet::parse(ux)?.extract(&mut |name, bytes| {
        if name == "0" {
            xml = Some(String::from_utf8_lossy(bytes).into_owned());
        }
        Ok(())
    })?;
    let manifest = parse_manifest(&xml.ok_or("BurnManifest.xml absent")?);
    let mut files = HashMap::new();
    let mut indexes: Vec<usize> = manifest.containers.values().copied().collect();
    indexes.sort_unstable();
    indexes.dedup();
    for i in indexes {
        let Some(c) = container(data, &s, i) else {
            return Err(format!("conteneur {i} tronqué"));
        };
        Cabinet::parse(c)?.extract(&mut |name, bytes| {
            files.insert(name.to_string(), bytes.to_vec());
            Ok(())
        })?;
    }
    Ok(Bundle { manifest, files })
}

pub fn is_bundle_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() < 4096 {
        return false;
    }
    // Projeté, pas lu : lancer claude.exe (300 Mo) en faisait une copie (#997).
    crate::loader::ImageFile::open(path).is_ok_and(|d| find_section(&d).is_some())
}

/// Écrit les fichiers d'un paquet dans `dir`, chemins relatifs conservés
/// (un MSI y retrouve ses cabinets externes). Renvoie le premier fichier.
fn stage(b: &Bundle, p: &Package, dir: &Path) -> Result<Option<PathBuf>, String> {
    let mut first = None;
    for id in &p.payloads {
        let Some(pl) = b.manifest.payloads.get(id) else {
            continue;
        };
        let Some(bytes) = b.files.get(&pl.source_path) else {
            return Err(format!(
                "{} absent du bundle (téléchargement non pris en charge)",
                pl.file_path
            ));
        };
        let rel: PathBuf = pl
            .file_path
            .split(['\\', '/'])
            .filter(|c| !c.is_empty() && *c != "..")
            .collect();
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{} : {e}", path.display()))?;
        first.get_or_insert(path);
    }
    Ok(first)
}

fn split_args(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_string).collect()
}

/// Installe (ou, avec `uninstall`, désinstalle) la chaîne d'un bundle.
pub fn run(
    path: &Path,
    uninstall: bool,
    repair: bool,
    quiet: bool,
    log_file: Option<&Path>,
    overrides: &[(String, String)],
) -> i32 {
    // Projeté, pas lu entier (#1126).
    let data = match crate::loader::ImageFile::open(path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("winlux: {} : {e}", path.display());
            return 1;
        }
    };
    let bundle = match open(&data) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("winlux: {} : {e}", path.display());
            return 1;
        }
    };
    let file = log_file.and_then(|f| {
        if let Some(parent) = f.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::File::create(f).ok()
    });
    let mut log = crate::msi::install::Logger { file, quiet };
    let name = if bundle.manifest.name.is_empty() {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        bundle.manifest.name.clone()
    };
    log.log(&format!(
        "{} de {name} {} (WiX Burn, {} paquet(s))",
        if uninstall {
            "Désinstallation"
        } else if repair {
            "Réparation"
        } else {
            "Installation"
        },
        bundle.manifest.version,
        bundle.manifest.chain.len()
    ));
    let work = crate::paths::setup_work_dir("burn");
    let vars = initial_vars(&bundle.manifest, overrides);
    let mut status = 0;
    // Paquets réellement installés : un bundle qui n'en installe aucun n'a
    // pas réussi, même si rien n'a échoué (#1555).
    let mut installed = 0;
    // Paquets laissés de côté parce qu'une version plus récente est déjà
    // en place (#1114).
    let mut newer = 0;
    if !uninstall && !repair {
        if let Some((other, version)) = newer_related_bundle(&bundle.manifest) {
            log.log(&format!(
                "{other} {version} est déjà installé, plus récent que {name} {} : rien n'est remplacé.",
                bundle.manifest.version
            ));
            let _ = std::fs::remove_dir_all(&work);
            if quiet && std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                eprintln!(
                    "{}",
                    quiet_summary(&name, uninstall, ERROR_PRODUCT_VERSION, log_file)
                );
            }
            return ERROR_PRODUCT_VERSION;
        }
    }
    let chain: Vec<&Package> = if uninstall {
        bundle.manifest.chain.iter().rev().collect()
    } else {
        bundle.manifest.chain.iter().collect()
    };
    for p in chain {
        if !uninstall && !should_install(&bundle.manifest, &vars, &p.condition) {
            log.log(&format!(
                "{} : condition « {} » fausse, paquet ignoré",
                p.id,
                p.condition.trim()
            ));
            continue;
        }
        let dir = work.join(&p.id);
        match p.kind {
            PackageKind::Msi if uninstall => {
                if !p.product_code.is_empty() {
                    let r = crate::msi::install::uninstall(&p.product_code, &mut log);
                    if r != 0 {
                        log.log(&format!("{} : déjà absent ({r})", p.id));
                    }
                }
            }
            // Paquet déjà inscrit : rien ne change sans /repair (#2181). La
            // page « Modify » de WixStdBA n'est montrée qu'« after the
            // bundle has been installed, to allow for repair and
            // uninstall » : relancer un bundle installé ne le réinstalle pas.
            PackageKind::Msi
                if !repair
                    && !p.product_code.is_empty()
                    && crate::msi::install::Manifest::find(&p.product_code).is_some() =>
            {
                log.log(&format!(
                    "{} : déjà installé, inchangé (/repair pour le réinstaller)",
                    p.id
                ));
                installed += 1;
            }
            PackageKind::Msi => match stage(&bundle, p, &dir) {
                Ok(Some(msi)) => {
                    let props = p
                        .msi_props
                        .iter()
                        .map(|(k, v)| (k.clone(), format(&vars, v)))
                        .filter(|(_, v)| !v.is_empty())
                        .collect();
                    let opts = crate::msi::install::Options {
                        props,
                        quiet,
                        admin: false,
                    };
                    let r = crate::msi::install::install(&msi, &opts, &mut log);
                    if r == 0 || r == 3010 {
                        installed += 1;
                    } else if r == ERROR_PRODUCT_VERSION {
                        newer += 1;
                    } else {
                        status = r;
                    }
                }
                Ok(None) => log.log(&format!("{} : paquet vide, ignoré", p.id)),
                Err(e) => {
                    log.log(&format!("{} : {e}", p.id));
                    status = 1603;
                }
            },
            PackageKind::Exe => {
                if uninstall && p.uninstall_args.is_empty() {
                    continue;
                }
                match stage(&bundle, p, &dir) {
                    Ok(Some(exe)) => {
                        let args = split_args(if uninstall {
                            &p.uninstall_args
                        } else {
                            &p.install_args
                        });
                        let me =
                            std::env::current_exe().unwrap_or_else(|_| PathBuf::from("winlux"));
                        match std::process::Command::new(me)
                            .arg(&exe)
                            .args(&args)
                            .status()
                        {
                            Ok(s) if s.success() || s.code() == Some(3010) => installed += 1,
                            Ok(s) => {
                                log.log(&format!("{} : code {}", p.id, s.code().unwrap_or(-1)))
                            }
                            Err(e) => log.log(&format!("{} : {e}", p.id)),
                        }
                    }
                    Ok(None) => {}
                    Err(e) => log.log(&format!("{} : {e}", p.id)),
                }
            }
            PackageKind::Msu | PackageKind::Msp => {
                log.log(&format!(
                    "{} : mise à jour Windows, inutile sous Winlux",
                    p.id
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    if uninstall {
        unregister(&bundle.manifest);
    }
    if status == 0 && !uninstall && installed == 0 && newer > 0 {
        log.log(&format!(
            "{name} : une version plus récente est déjà installée, rien n'a changé."
        ));
        status = ERROR_PRODUCT_VERSION;
    }
    if status == 0 && !uninstall && installed == 0 {
        log.log(&format!(
            "{name} : aucun paquet installé, installation en échec."
        ));
        status = 1603;
    }
    if status == 0 {
        if !uninstall {
            register(&bundle.manifest, path, &name);
            remove_older_related(&bundle.manifest);
        }
        log.log(&format!("{name} : terminé."));
    }
    // Silencieux (/quiet) lancé d'un terminal : une ligne de bilan sur
    // stderr et le chemin du journal, plutôt que rien du tout (#1592).
    if quiet && std::io::IsTerminal::is_terminal(&std::io::stderr()) {
        eprintln!("{}", quiet_summary(&name, uninstall, status, log_file));
    }
    status
}

/// Entrée Uninstall du bundle (#1115) : `HKLM` pour un bundle par
/// machine, dans la vue 32 bits où l'écrit le moteur Burn (programme
/// 32 bits), sinon `HKCU`. `None` sans `Registration Id` valide.
fn bundle_key(m: &Manifest) -> Option<String> {
    let id = bundle_id(m)?;
    let tail = format!("microsoft\\windows\\currentversion\\uninstall\\{id}");
    Some(if m.per_machine {
        format!("hklm\\software\\wow6432node\\{tail}")
    } else {
        format!("hkcu\\software\\{tail}")
    })
}

/// `Registration Id` du bundle s'il a la forme d'un GUID entre accolades,
/// la seule servie : il devient un nom de clé et de dossier.
fn bundle_id(m: &Manifest) -> Option<&str> {
    let id = m.bundle_id.trim();
    let inner = id.strip_prefix('{')?.strip_suffix('}')?;
    let groups: Vec<&str> = inner.split('-').collect();
    let ok = groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.chars().all(|c| c.is_ascii_hexdigit()));
    ok.then_some(id)
}

/// Dossier du bundle dans le cache des paquets, où le moteur garde une
/// copie de l'installeur pour la désinstallation et la réparation.
fn bundle_cache(m: &Manifest) -> Option<String> {
    let id = bundle_id(m)?;
    let base = if m.per_machine {
        "C:\\ProgramData\\Package Cache".to_string()
    } else {
        format!(
            "{}\\AppData\\Local\\Package Cache",
            crate::paths::profile_windows()
        )
    };
    Some(format!("{base}\\{id}"))
}

/// Inscrit le bundle installé dans « Programmes installés » (#1115) : son
/// nom, sa version, son éditeur, sa famille (`BundleUpgradeCode`) et la
/// commande qui le désinstalle depuis le cache des paquets.
fn register(m: &Manifest, path: &Path, name: &str) {
    let (Some(key), Some(cache)) = (bundle_key(m), bundle_cache(m)) else {
        return;
    };
    let file = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "bundle.exe".into());
    let cached = format!("{cache}\\{file}");
    let dest = crate::paths::to_linux(&cached);
    if let Some(dir) = dest.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if dest != path {
        let _ = std::fs::copy(path, &dest);
    }
    let sz = |n: &str, v: &str| crate::dlls::advapi32::RegEdit::Set {
        key: key.clone(),
        name: n.into(),
        kind: crate::registry::REG_SZ,
        bytes: crate::registry::utf16z(v),
    };
    let version = if m.display_version.is_empty() {
        &m.version
    } else {
        &m.display_version
    };
    let mut multi: Vec<u8> = Vec::new();
    for code in &m.upgrade_codes {
        multi.extend(code.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    multi.extend([0, 0]);
    let mut edits = vec![
        crate::dlls::advapi32::RegEdit::DeleteTree(key.clone()),
        sz("DisplayName", name),
        sz("DisplayVersion", version),
        sz("BundleVersion", &m.version),
        sz("BundleCachePath", &cached),
        sz("UninstallString", &format!("\"{cached}\" /uninstall")),
        sz(
            "QuietUninstallString",
            &format!("\"{cached}\" /uninstall /quiet"),
        ),
        sz("ModifyPath", &format!("\"{cached}\" /modify")),
        crate::dlls::advapi32::RegEdit::Set {
            key: key.clone(),
            name: "BundleUpgradeCode".into(),
            kind: crate::registry::REG_MULTI_SZ,
            bytes: multi,
        },
        crate::dlls::advapi32::RegEdit::Set {
            key: key.clone(),
            name: "Installed".into(),
            kind: crate::registry::REG_DWORD,
            bytes: 1u32.to_le_bytes().to_vec(),
        },
    ];
    if !m.publisher.is_empty() {
        edits.push(sz("Publisher", &m.publisher));
    }
    crate::dlls::advapi32::apply_registry_edits(&edits);
}

/// « Another version of this product is already installed ».
const ERROR_PRODUCT_VERSION: i32 = 1638;

/// Version de bundle, complétée à quatre champs (`14.40.1` = `14.40.1.0`).
fn bundle_version(s: &str) -> Option<[u64; 4]> {
    let v = parse_version(s.trim())?;
    if v.is_empty() || v.len() > 4 {
        return None;
    }
    let mut out = [0; 4];
    out[..v.len()].copy_from_slice(&v);
    Some(out)
}

/// Clés Uninstall où un bundle peut être inscrit.
const UNINSTALL_ROOTS: [&str; 3] = [
    "hklm\\software\\wow6432node\\microsoft\\windows\\currentversion\\uninstall",
    "hklm\\software\\microsoft\\windows\\currentversion\\uninstall",
    "hkcu\\software\\microsoft\\windows\\currentversion\\uninstall",
];

/// Bundles installés de la même famille que `m` (un `BundleUpgradeCode`
/// commun), autres que lui : (clé, nom, version).
fn related_bundles(m: &Manifest) -> Vec<(String, String, String)> {
    if m.upgrade_codes.is_empty() {
        return Vec::new();
    }
    let text = |b: &[u8]| {
        String::from_utf16_lossy(
            &b.as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect::<Vec<_>>(),
        )
    };
    let mut out = Vec::new();
    for root in UNINSTALL_ROOTS {
        let subkeys = crate::registry::read(|d| Ok(d.subkeys(root))).unwrap_or_default();
        for sub in subkeys {
            let name = sub.rsplit('\\').next().unwrap_or(&sub).to_string();
            if name.eq_ignore_ascii_case(m.bundle_id.trim()) {
                continue;
            }
            let key = format!("{root}\\{name}");
            let read = |n: &str| crate::dlls::advapi32::read_registry_value_internal(&key, n);
            let Some(codes) = read("BundleUpgradeCode") else {
                continue;
            };
            let codes = text(&codes);
            let same = codes.split('\0').any(|c| {
                m.upgrade_codes
                    .iter()
                    .any(|u| !c.is_empty() && u.trim().eq_ignore_ascii_case(c.trim()))
            });
            if !same {
                continue;
            }
            let field = |n: &str| {
                read(n)
                    .map(|b| text(&b).trim_end_matches('\0').to_string())
                    .unwrap_or_default()
            };
            out.push((key.clone(), field("DisplayName"), field("BundleVersion")));
        }
    }
    out
}

/// Bundle de la même famille déjà installé et plus récent : nom, version
/// (#1114). Le moteur Burn ne rétrograde pas : il rend 1638 sans toucher
/// aux paquets.
fn newer_related_bundle(m: &Manifest) -> Option<(String, String)> {
    let ours = bundle_version(&m.version)?;
    related_bundles(m)
        .into_iter()
        .find_map(|(_, name, version)| {
            bundle_version(&version)
                .filter(|v| *v > ours)
                .map(|_| (name, version))
        })
}

/// Une fois installé, le bundle remplace les versions plus anciennes de sa
/// famille : leur entrée disparaît de « Programmes installés » (#1114).
fn remove_older_related(m: &Manifest) {
    let Some(ours) = bundle_version(&m.version) else {
        return;
    };
    let edits: Vec<_> = related_bundles(m)
        .into_iter()
        .filter(|(_, _, v)| bundle_version(v).is_some_and(|v| v < ours))
        .map(|(key, _, _)| crate::dlls::advapi32::RegEdit::DeleteTree(key))
        .collect();
    if !edits.is_empty() {
        crate::dlls::advapi32::apply_registry_edits(&edits);
    }
}

/// Retire l'entrée Uninstall et la copie en cache du bundle (#1115).
fn unregister(m: &Manifest) {
    let Some(key) = bundle_key(m) else {
        return;
    };
    crate::dlls::advapi32::apply_registry_edits(&[crate::dlls::advapi32::RegEdit::DeleteTree(key)]);
    if let Some(cache) = bundle_cache(m) {
        let _ = std::fs::remove_dir_all(crate::paths::to_linux(&cache));
    }
}

/// Bilan d'une installation silencieuse, pour le terminal (#1592).
fn quiet_summary(name: &str, uninstall: bool, status: i32, log_file: Option<&Path>) -> String {
    let what = match (uninstall, status) {
        (false, 0) => "installation terminée",
        (true, 0) => "désinstallation terminée",
        (false, _) => "installation en échec",
        (true, _) => "désinstallation en échec",
    };
    match log_file {
        Some(f) => format!(
            "winlux : {name} : {what} (code {status}). Journal : {}",
            f.display()
        ),
        None => format!("winlux : {name} : {what} (code {status})."),
    }
}

/// `Nom=Valeur` de la ligne de commande : variables du bundle.
fn overrides(args: &[String]) -> Vec<(String, String)> {
    args.iter()
        .filter(|a| !a.starts_with(['/', '-']))
        .filter_map(|a| a.split_once('='))
        .filter(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .map(|(k, v)| (k.to_string(), v.trim_matches('"').to_string()))
        .collect()
}

/// `winlux --setup --info` : nom, version et éditeur du bundle.
pub fn info(path: &Path) -> Option<(String, String, String)> {
    if !is_bundle_file(path) {
        return None;
    }
    let data = crate::loader::ImageFile::open(path).ok()?;
    let b = open(&data).ok()?;
    let name = if b.manifest.name.is_empty() {
        path.file_stem()?.to_string_lossy().into_owned()
    } else {
        b.manifest.name
    };
    Some((name, b.manifest.version, b.manifest.publisher))
}

/// Contrat de licence de l'interface standard du bundle (#2126) :
/// `WixStdbaInformation` de `BootstrapperApplicationData.xml` désigne un
/// fichier (`LicenseFile`, souvent RTF, éventuellement par langue sous
/// `1036\\`) ou une adresse (`LicenseUrl`).
pub fn license(path: &Path) -> Option<String> {
    if !is_bundle_file(path) {
        return None;
    }
    let data = crate::loader::ImageFile::open(path).ok()?;
    let s = find_section(&data)?;
    let mut ux = HashMap::new();
    Cabinet::parse(container(&data, &s, 0)?)
        .ok()?
        .extract(&mut |name, bytes| {
            ux.insert(name.to_string(), bytes.to_vec());
            Ok(())
        })
        .ok()?;
    license_from_ux(&ux, super::user_language())
}

/// Texte d'un fichier XML de l'interface : UTF-8 ou UTF-16, reconnu à sa
/// marque d'ordre des octets ou, sans marque, à « < » suivi d'un octet nul
/// (détection de l'annexe F de la recommandation XML 1.0 du W3C). Le
/// `BootstrapperApplicationData.xml` des bundles comme vc_redist est en
/// UTF-16 (#2126).
fn xml_text(b: &[u8]) -> String {
    use crate::intl::text::{decode, Encoding};
    let enc = if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(b"<\0") {
        Encoding::Utf16Le
    } else if b.starts_with(&[0xFE, 0xFF]) || b.starts_with(b"\0<") {
        Encoding::Utf16Be
    } else if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Encoding::Utf8Bom
    } else {
        Encoding::Utf8
    };
    decode(b, enc)
}

fn license_from_ux(ux: &HashMap<String, Vec<u8>>, lang: u16) -> Option<String> {
    let manifest = parse_manifest(&xml_text(ux.get("0")?));
    let by_path = |want: &str| {
        manifest
            .payloads
            .values()
            .find(|p| p.file_path.replace('/', "\\").eq_ignore_ascii_case(want))
            .and_then(|p| ux.get(&p.source_path))
    };
    let ba = xml_text(by_path("BootstrapperApplicationData.xml")?);
    let info = elements(&ba)
        .into_iter()
        .find(|e| e.name == "WixStdbaInformation")?;
    let file = info.attr("LicenseFile").replace('/', "\\");
    if !file.is_empty() {
        let localized = |id: u16| by_path(&format!("{id}\\{file}"));
        if let Some(b) = localized(lang)
            .or_else(|| by_path(&file))
            .or_else(|| localized(0x0409))
        {
            return Some(super::license::from_bytes(b));
        }
    }
    let url = info.attr("LicenseUrl");
    (!url.is_empty()).then(|| url.to_string())
}

/// Bundle « par machine » (#2180) ; `None` si ce n'est pas un bundle.
pub fn per_machine(path: &Path) -> Option<bool> {
    if !is_bundle_file(path) {
        return None;
    }
    let data = crate::loader::ImageFile::open(path).ok()?;
    let s = find_section(&data)?;
    let mut xml = None;
    Cabinet::parse(container(&data, &s, 0)?)
        .ok()?
        .extract(&mut |name, bytes| {
            if name == "0" {
                xml = Some(xml_text(bytes));
            }
            Ok(())
        })
        .ok()?;
    Some(parse_manifest(&xml?).per_machine)
}

/// Bundle déjà inscrit comme installé (#1118) : son entrée Uninstall
/// (celle que pose `register`) porte `Installed` = 1.
fn is_installed(m: &Manifest) -> bool {
    bundle_key(m)
        .and_then(|k| crate::dlls::advapi32::read_registry_value_internal(&k, "Installed"))
        .is_some_and(|b| b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 1)
}

/// Le bundle de ce fichier est-il déjà installé (#1118) ?
pub fn installed(path: &Path) -> bool {
    if !is_bundle_file(path) {
        return false;
    }
    let Ok(data) = crate::loader::ImageFile::open(path) else {
        return false;
    };
    open(&data).is_ok_and(|b| is_installed(&b.manifest))
}

/// Codes de la page « Modifier » de l'assistant
/// (`winlux-setup-wizard FICHIER --modification-seulement`, #1118).
pub const CHOICE_REPAIR: i32 = 10;
pub const CHOICE_UNINSTALL: i32 = 11;

/// Réponse de l'utilisateur à la page « Modifier ».
enum Choice {
    Repair,
    Uninstall,
    Close,
    NoDisplay,
}

fn ask_maintenance(path: &Path) -> Choice {
    let display = ["DISPLAY", "WAYLAND_DISPLAY"]
        .iter()
        .any(|v| std::env::var_os(v).is_some_and(|d| !d.is_empty()));
    if !display {
        return Choice::NoDisplay;
    }
    let wizard = std::env::var_os("WINLUX_SETUP_WIZARD")
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| "winlux-setup-wizard".into());
    let mut cmd = std::process::Command::new(wizard);
    cmd.arg(path).arg("--modification-seulement");
    if let Ok(me) = std::env::current_exe() {
        cmd.env("WINLUX_BIN", me);
    }
    match cmd.status().map(|s| s.code()) {
        Ok(Some(CHOICE_REPAIR)) => Choice::Repair,
        Ok(Some(CHOICE_UNINSTALL)) => Choice::Uninstall,
        Ok(Some(c)) if c == super::license::REFUSED || c == super::license::REFUSED % 256 => {
            Choice::Close
        }
        _ => Choice::NoDisplay,
    }
}

/// Bundle déjà installé, lancé avec interface sans action (double-clic,
/// ou `/modify` de son entrée « Programmes installés ») : comme l'interface
/// standard de Burn, la page « Modifier » s'ouvre (Réparer, Désinstaller,
/// Fermer) à la place du contrat de licence et de l'installation (#1118).
/// Fermer rend 1602, comme une annulation. Rend le code à renvoyer, `None`
/// quand le lancement suit son cours normal (bundle pas encore installé,
/// action ou option silencieuse données, sous-installateur).
pub fn maintain(exe: &Path, args: &[String]) -> Option<i32> {
    let has = |w: &str| {
        args.iter()
            .any(|a| a.trim_start_matches(['/', '-']).eq_ignore_ascii_case(w))
    };
    if ["install", "repair", "uninstall", "layout"]
        .iter()
        .any(|w| has(w))
        || super::license::silent_flag(args)
        || std::env::var("WINLUX_SETUP_DEPTH")
            .ok()
            .and_then(|d| d.parse::<u32>().ok())
            .is_some_and(|d| d > 0)
        || !installed(exe)
    {
        return None;
    }
    let log = log_path(exe, args, false);
    let over = overrides(args);
    match ask_maintenance(exe) {
        Choice::Repair => Some(run(exe, false, true, false, log.as_deref(), &over)),
        Choice::Uninstall => Some(run(exe, true, false, false, log.as_deref(), &over)),
        Choice::Close => Some(super::license::REFUSED),
        Choice::NoDisplay => {
            let name = exe
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            eprintln!(
                "winlux : « {name} » est déjà installé, et aucun affichage ne permet de \
                 proposer de le réparer ou de le désinstaller ici. Relancez-le avec /repair \
                 ou /uninstall (et /quiet pour se passer de fenêtre). Rien n'a changé \
                 (code {}).",
                super::license::REFUSED
            );
            Some(super::license::REFUSED)
        }
    }
}

/// Lancement direct d'un bundle (double-clic, ou par un autre installeur).
/// Options reconnues : /install, /repair, /uninstall, /quiet, /passive, /norestart.
pub fn launch(exe: &Path, args: &[String]) -> Option<i32> {
    if !is_bundle_file(exe) {
        return None;
    }
    let has = |w: &str| {
        args.iter()
            .any(|a| a.trim_start_matches(['/', '-']).eq_ignore_ascii_case(w))
    };
    let quiet = has("quiet") || has("q") || has("passive") || has("silent");
    let log = log_path(exe, args, quiet);
    Some(run(
        exe,
        has("uninstall"),
        has("repair"),
        quiet,
        log.as_deref(),
        &overrides(args),
    ))
}

/// Journal de l'installation : `/log <fichier>` (ou `/l`), comme Burn ;
/// en mode silencieux sans `/log`, `%TEMP%\<programme>_<date>.log`, pour
/// qu'une installation sans fenêtre laisse quand même une trace.
fn log_path(exe: &Path, args: &[String], quiet: bool) -> Option<PathBuf> {
    let at = args.iter().position(|a| {
        let w = a.trim_start_matches(['/', '-']);
        w.eq_ignore_ascii_case("log") || w.eq_ignore_ascii_case("l")
    });
    if let Some(f) = at.and_then(|i| args.get(i + 1)) {
        return Some(crate::paths::to_linux(f));
    }
    if !quiet {
        return None;
    }
    let stem = exe
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "burn".into());
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Some(crate::paths::to_linux("C:\\AppData\\Local\\Temp").join(format!("{stem}_{secs}.log")))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::msi::cab::tests::build_mszip;

    const MANIFEST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<BurnManifest xmlns="http://schemas.microsoft.com/wix/2008/Burn">
  <Registration Id="{X}" Version="14.40.0.0"><Arp DisplayName="Redistribuable &amp; test" /></Registration>
  <Container Id="WixAttachedContainer" Attached="yes" AttachedIndex="1" FilePath="b.exe" />
  <Payload Id="msi" FilePath="packages\min\min.msi" Packaging="embedded" SourcePath="a0" Container="WixAttachedContainer" />
  <Payload Id="cab" FilePath="packages\min\cab1.cab" Packaging="embedded" SourcePath="a1" Container="WixAttachedContainer" />
  <Payload Id="kb" FilePath="kb.msu" Packaging="embedded" SourcePath="a2" Container="WixAttachedContainer" />
  <Chain>
    <MsuPackage Id="kb"><PayloadRef Id="kb" /></MsuPackage>
    <MsiPackage Id="min" ProductCode="{P}">
      <MsiProperty Id="ARPSYSTEMCOMPONENT" Value="1" />
      <PayloadRef Id="msi" />
      <PayloadRef Id="cab" />
    </MsiPackage>
    <ExePackage Id="exe" InstallArguments="/install /quiet" />
  </Chain>
</BurnManifest>"#;

    /// Bundle minimal : un PE avec une section `.wixburn`, suivi de deux cabinets.
    pub fn build_bundle(files: &[(&str, &[u8])]) -> Vec<u8> {
        build_bundle_with(MANIFEST, files)
    }

    pub fn build_bundle_with(manifest: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        build_bundle_ux(manifest, &[], files)
    }

    /// Bundle dont le conteneur d'interface porte aussi `ux` (u0, u1…).
    pub fn build_bundle_ux(
        manifest: &str,
        ux_files: &[(&str, &[u8])],
        files: &[(&str, &[u8])],
    ) -> Vec<u8> {
        let mut ux_all: Vec<(&str, &[u8])> = vec![("0", manifest.as_bytes())];
        ux_all.extend_from_slice(ux_files);
        let ux = build_mszip(&ux_all);
        let attached = build_mszip(files);
        let mut pe = vec![0u8; 0x400];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        pe[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        pe[0x94..0x96].copy_from_slice(&0xF0u16.to_le_bytes());
        let sec = 0x80 + 24 + 0xF0;
        pe[sec..sec + 8].copy_from_slice(b".wixburn");
        pe[sec + 20..sec + 24].copy_from_slice(&0x300u32.to_le_bytes());
        let h = 0x300;
        pe[h..h + 4].copy_from_slice(&MAGIC.to_le_bytes());
        pe[h + 4..h + 8].copy_from_slice(&2u32.to_le_bytes());
        pe[h + 24..h + 28].copy_from_slice(&0x400u32.to_le_bytes());
        pe[h + 40..h + 44].copy_from_slice(&1u32.to_le_bytes());
        pe[h + 44..h + 48].copy_from_slice(&2u32.to_le_bytes());
        pe[h + 48..h + 52].copy_from_slice(&(ux.len() as u32).to_le_bytes());
        pe[h + 52..h + 56].copy_from_slice(&(attached.len() as u32).to_le_bytes());
        pe.extend_from_slice(&ux);
        pe.extend_from_slice(&attached);
        pe
    }

    #[test]
    fn bilan_silencieux_pour_le_terminal() {
        let log = Path::new("/tmp/python_1.log");
        assert_eq!(
            quiet_summary("Python 3.12.10 (64-bit)", false, 0, Some(log)),
            "winlux : Python 3.12.10 (64-bit) : installation terminée (code 0). Journal : /tmp/python_1.log"
        );
        assert_eq!(
            quiet_summary("Python", true, 1603, None),
            "winlux : Python : désinstallation en échec (code 1603)."
        );
    }

    #[test]
    fn contrat_de_l_interface_standard() {
        // #2126 : LicenseFile par langue, sinon à la racine ; LicenseUrl.
        let manifest = r#"<BurnManifest><UX>
<Payload Id="ba" FilePath="BootstrapperApplicationData.xml" SourcePath="u0" />
<Payload Id="l1036" FilePath="1036\licence.rtf" SourcePath="u1" />
<Payload Id="l" FilePath="licence.rtf" SourcePath="u2" />
</UX><Registration Version="1.0" /></BurnManifest>"#;
        let ba = br#"<BootstrapperApplicationData><WixStdbaInformation LicenseFile="licence.rtf" /></BootstrapperApplicationData>"#;
        let ux: HashMap<String, Vec<u8>> = [
            ("0", manifest.as_bytes()),
            ("u0", &ba[..]),
            ("u1", br"{\rtf1\ansi Contrat fran\'e7ais\par}"),
            ("u2", b"English license"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect();
        assert_eq!(
            license_from_ux(&ux, 0x040C).as_deref().map(str::trim),
            Some("Contrat français")
        );
        assert_eq!(
            license_from_ux(&ux, 0x0407).as_deref(),
            Some("English license")
        );
        let mut url = ux.clone();
        url.insert(
            "u0".into(),
            br#"<BootstrapperApplicationData><WixStdbaInformation LicenseUrl="https://exemple.org/eula" /></BootstrapperApplicationData>"#.to_vec(),
        );
        assert_eq!(
            license_from_ux(&url, 0x040C).as_deref(),
            Some("https://exemple.org/eula")
        );
        // vc_redist : BootstrapperApplicationData.xml en UTF-16 LE avec BOM,
        // ou sans BOM ; UTF-16 BE ; UTF-8 avec BOM.
        let utf16 = |be: bool, bom: bool| -> Vec<u8> {
            let text = std::str::from_utf8(&ba[..]).unwrap();
            let mut v: Vec<u8> = if bom { vec![0xFF, 0xFE] } else { vec![] };
            if be && bom {
                v = vec![0xFE, 0xFF];
            }
            for u in text.encode_utf16() {
                v.extend(if be { u.to_be_bytes() } else { u.to_le_bytes() });
            }
            v
        };
        let mut utf8_bom = b"\xEF\xBB\xBF".to_vec();
        utf8_bom.extend_from_slice(&ba[..]);
        for data in [
            utf16(false, true),
            utf16(false, false),
            utf16(true, true),
            utf16(true, false),
            utf8_bom,
        ] {
            let mut enc = ux.clone();
            enc.insert("u0".into(), data);
            assert_eq!(
                license_from_ux(&enc, 0x040C).as_deref().map(str::trim),
                Some("Contrat français")
            );
        }
        let mut none = ux;
        none.remove("u0");
        assert_eq!(license_from_ux(&none, 0x040C), None);
        // Bout à bout : un bundle avec son conteneur d'interface.
        let dir = std::env::temp_dir().join(format!("winlux-burn-licence-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("bundle.exe");
        let mut data = build_bundle_ux(manifest, &[("u0", ba), ("u2", b"English license")], &[]);
        data.resize(data.len().max(8192), 0);
        std::fs::write(&exe, &data).unwrap();
        assert_eq!(
            crate::setup::license::of_package(&exe).as_deref(),
            Some("English license")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lit_le_manifeste() {
        let m = parse_manifest(MANIFEST);
        assert_eq!(m.name, "Redistribuable & test");
        assert_eq!(m.version, "14.40.0.0");
        assert_eq!(m.containers.get("WixAttachedContainer"), Some(&1));
        assert_eq!(m.chain.len(), 3);
        assert_eq!(m.chain[0].kind, PackageKind::Msu);
        assert_eq!(m.chain[1].kind, PackageKind::Msi);
        assert_eq!(m.chain[1].product_code, "{P}");
        assert_eq!(m.chain[1].payloads, vec!["msi", "cab"]);
        assert_eq!(m.chain[2].install_args, "/install /quiet");
        assert_eq!(m.payloads["cab"].source_path, "a1");
    }

    #[test]
    fn ouvre_un_bundle_et_place_les_fichiers() {
        let data = build_bundle(&[("a0", b"MSI"), ("a1", b"CAB"), ("a2", b"MSU")]);
        let s = find_section(&data).unwrap();
        assert_eq!(s.stub_size, 0x400);
        assert_eq!(s.containers.len(), 2);
        let b = open(&data).unwrap();
        assert_eq!(b.files["a1"], b"CAB");
        let dir = std::env::temp_dir().join(format!("winlux-burn-test-{}", std::process::id()));
        let first = stage(&b, &b.manifest.chain[1], &dir).unwrap().unwrap();
        assert!(first.ends_with("packages/min/min.msi"));
        assert_eq!(
            std::fs::read(dir.join("packages/min/cab1.cab")).unwrap(),
            b"CAB"
        );
        let _ = std::fs::remove_dir_all(dir);
        assert!(find_section(b"MZ pas un bundle").is_none());
    }

    /// Bundle signé (comme vc_redist.x64.exe) : la signature du moteur est
    /// collée après le conteneur 0, avant les paquets.
    #[test]
    fn ouvre_un_bundle_signe() {
        let mut data = build_bundle(&[("a0", b"MSI"), ("a1", b"CAB"), ("a2", b"MSU")]);
        let s = find_section(&data).unwrap();
        let after_ux = s.stub_size + s.containers[0];
        let signature_offset = (after_ux + 7) & !7;
        let mut signed = data[..after_ux].to_vec();
        signed.resize(signature_offset, 0);
        signed.extend_from_slice(&[0x30; 0x123]);
        signed.extend_from_slice(&data[after_ux..]);
        signed[0x300 + 32..0x300 + 36].copy_from_slice(&(signature_offset as u32).to_le_bytes());
        signed[0x300 + 36..0x300 + 40].copy_from_slice(&0x123u32.to_le_bytes());
        data = signed;
        let b = open(&data).unwrap();
        assert_eq!(b.files["a1"], b"CAB");
        assert_eq!(b.manifest.chain.len(), 3);
    }

    #[test]
    fn conditions_de_vc_redist() {
        let m = parse_manifest(
            r#"<BurnManifest><RegistrySearch Id="r" Variable="Arm64_Check" Root="HKLM" Key="k" Value="PROCESSOR_ARCHITECTURE" /></BurnManifest>"#,
        );
        assert!(should_install(
            &m,
            &Vars::new(),
            "(VersionNT64) AND NOT (Arm64_Check = \"ARM64\")"
        ));
        assert!(!should_install(&m, &Vars::new(), "Arm64_Check = \"ARM64\""));
        assert!(!should_install(
            &m,
            &Vars::new(),
            "VersionNT = v6.1 AND VersionNT64"
        ));
        assert!(!should_install(
            &m,
            &Vars::new(),
            "VersionNT = v6.3 AND NOT VersionNT64"
        ));
        assert!(should_install(&m, &Vars::new(), "VersionNT >= v6.1"));
        assert!(should_install(
            &m,
            &Vars::new(),
            "NOT Inconnue OR (Inconnue"
        ));
        assert!(should_install(&m, &Vars::new(), ""));
    }

    /// Bundle de Python (python.org, sources Tools/msi/bundle) : variables
    /// Include_* à 1 par défaut, InstallAllUsers à 0, TargetDir choisi par
    /// l'interface, passé au MSI par MsiProperty.
    const PYTHON_MANIFEST: &str = r#"<BurnManifest>
  <Variable Id="InstallAllUsers" Value="0" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="Include_core" Value="1" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="Include_exe" Value="1" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="Include_launcher" Value="-1" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="Include_pip" Value="1" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="Include_symbols" Value="0" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="LauncherOnly" Value="0" Type="numeric" Hidden="no" Persisted="no" />
  <Variable Id="WinVerNoDot" Value="312" Type="string" Hidden="no" Persisted="no" />
  <Variable Id="TargetDir" Value="" Type="string" Hidden="no" Persisted="no" />
  <Variable Id="DefaultAllUsersTargetDir" Value="[ProgramFiles64Folder]Python[WinVerNoDot]" Type="string" Hidden="no" Persisted="no" />
  <Variable Id="DefaultJustForMeTargetDir" Value="[LocalAppDataFolder]Programs\Python\Python[WinVerNoDot]" Type="string" Hidden="no" Persisted="no" />
  <Variable Id="DefaultCustomTargetDir" Value="" Type="string" Hidden="no" Persisted="no" />
  <Registration Version="3.12.10150.0"><Arp DisplayName="Python 3.12.10 (64-bit)" Publisher="Python Software Foundation" /></Registration>
  <Chain>
    <MsiPackage Id="core_JustForMe" InstallCondition="not InstallAllUsers and (Include_core or Include_exe or Include_launcher or Include_pip) and not LauncherOnly">
      <MsiProperty Id="TARGETDIR" Value="[TargetDir]" />
    </MsiPackage>
  </Chain>
</BurnManifest>"#;

    #[test]
    fn variables_du_bundle_python() {
        let m = parse_manifest(PYTHON_MANIFEST);
        assert_eq!(m.publisher, "Python Software Foundation");
        let cond = &m.chain[0].condition;
        let vars = initial_vars(&m, &[]);
        assert!(should_install(&m, &vars, cond), "valeurs par défaut");
        assert!(!should_install(&m, &vars, "Include_symbols"));
        assert!(!should_install(
            &m,
            &vars,
            "not InstallAllUsers and not CRTInstalled and (Include_core or Include_exe or Include_pip) and not LauncherOnly"
        ));
        assert_eq!(
            vars["TargetDir"],
            crate::paths::profile_path("AppData\\Local\\Programs\\Python\\Python312")
        );
        assert_eq!(
            m.chain[0].msi_props,
            vec![("TARGETDIR".into(), "[TargetDir]".into())]
        );
        assert_eq!(format(&vars, "[TargetDir]"), vars["TargetDir"]);
        // Ligne de commande : InstallAllUsers=1 change de paquet et de dossier.
        let all = overrides(&["/quiet".into(), "InstallAllUsers=1".into(), "/log".into()]);
        let vars = initial_vars(&m, &all);
        assert!(!should_install(&m, &vars, cond));
        assert_eq!(vars["TargetDir"], "C:\\Program Files\\Python312");
        let none = overrides(&[
            "Include_core=0".into(),
            "Include_exe=0".into(),
            "Include_launcher=0".into(),
            "Include_pip=0".into(),
        ]);
        assert!(!should_install(&m, &initial_vars(&m, &none), cond));
        let custom = overrides(&["TargetDir=D:\\Py".into()]);
        assert_eq!(initial_vars(&m, &custom)["TargetDir"], "D:\\Py");
    }

    /// Aucun paquet installé : code 1603, jamais un faux succès.
    #[test]
    fn aucun_paquet_installe_est_un_echec() {
        let root = std::env::temp_dir().join(format!("winlux-burn-vide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("python-test.exe");
        // Assez gros pour être reconnu (4 Kio au moins).
        let filler = vec![0u8; 8192];
        std::fs::write(&exe, build_bundle_with(PYTHON_MANIFEST, &[("a9", &filler)])).unwrap();
        let log = root.join("bundle.log");
        let mut args: Vec<String> = [
            "/quiet",
            "Include_core=0",
            "Include_exe=0",
            "Include_launcher=0",
            "Include_pip=0",
            "/log",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        args.push(log.to_string_lossy().into_owned());
        assert_eq!(launch(&exe, &args), Some(1603));
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        assert!(text.contains("aucun paquet installé"), "{text}");
        assert!(!text.contains("terminé"), "{text}");
        assert_eq!(
            info(&exe),
            Some((
                "Python 3.12.10 (64-bit)".into(),
                "3.12.10150.0".into(),
                "Python Software Foundation".into()
            ))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn journal_silencieux_et_option_log() {
        let exe = Path::new("/x/vc_redist.x86.exe");
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(log_path(exe, &a(&["/install"]), false).is_none());
        let q = log_path(exe, &a(&["/install", "/quiet"]), true).unwrap();
        let name = q.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("vc_redist.x86_") && name.ends_with(".log"),
            "{name}"
        );
        assert!(q.to_string_lossy().contains("Temp"), "{}", q.display());
        let l = log_path(exe, &a(&["/quiet", "/log", "/tmp/r.log"]), true).unwrap();
        assert!(l.ends_with("r.log"), "{}", l.display());
    }

    const REDIST_MANIFEST: &str = r#"<BurnManifest>
  <RelatedBundle Id="{A1150000-1115-4115-8115-000000001115}" Action="Upgrade" />
  <RelatedBundle Id="{D0000000-1115-4115-8115-000000001115}" Action="Detect" />
  <Registration Id="{B1150000-1115-4115-8115-000000001115}" Version="14.40.1"><Arp DisplayName="Winlux Redistribuable" DisplayVersion="14.40.1.0" Publisher="Winlux" /></Registration>
  <Container Id="WixAttachedContainer" AttachedIndex="1" />
  <Payload Id="msi" FilePath="packages\redist.msi" SourcePath="a0" Container="WixAttachedContainer" />
  <Chain>
    <MsiPackage Id="redist" ProductCode="{7B2C6D1F-2222-4333-8444-A55566667777}"><PayloadRef Id="msi" /></MsiPackage>
  </Chain>
</BurnManifest>"#;

    /// Bundle réel : le MSI (wixl) dépose une DLL dans System32, où le
    /// chargeur la trouve ; /uninstall la retire.
    #[test]
    fn installe_un_redistribuable_dans_system32() {
        let _a = crate::mounts::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _b = crate::dlls::advapi32::REGISTRY_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let root = std::env::temp_dir().join(format!("winlux-burn-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("c")).unwrap();
        let vars = [
            ("WINLUX_DRIVE_C", root.join("c")),
            ("XDG_DATA_HOME", root.join("data")),
            ("XDG_CONFIG_HOME", root.join("config")),
            ("WINLUX_REGISTRY_PATH", root.join("registry.tsv")),
        ];
        let saved: Vec<_> = vars
            .iter()
            .map(|(k, _)| (*k, std::env::var_os(k)))
            .collect();
        for (k, v) in &vars {
            std::env::set_var(k, v);
        }
        let msi: &[u8] = include_bytes!("../msi/testdata/redist.msi");
        let exe = root.join("vc_redist.x64.exe");
        std::fs::write(&exe, build_bundle_with(REDIST_MANIFEST, &[("a0", msi)])).unwrap();
        assert!(is_bundle_file(&exe));
        assert_eq!(launch(&exe, &["/install".into(), "/quiet".into()]), Some(0));
        let found =
            crate::loader::find_dll_file("WINLUX_REDIST_TEST.dll", &root.join("app/app.exe"));
        let ok = found
            .as_ref()
            .is_some_and(|p| std::fs::read(p).unwrap() == b"MZ-winlux-redist");
        assert!(ok, "DLL trouvée dans System32 : {found:?}");
        // #2181 : relancé alors qu'il est installé, le bundle ne réinstalle
        // rien ; /repair remet les fichiers en place.
        let dll = found.unwrap();
        std::fs::write(&dll, b"abime").unwrap();
        assert_eq!(launch(&exe, &["/install".into(), "/quiet".into()]), Some(0));
        let after_rerun = std::fs::read(&dll).unwrap();
        // #1115 : le bundle a son entrée dans « Programmes installés », et
        // une copie de lui-même pour la désinstallation.
        let key = "hkcu\\software\\microsoft\\windows\\currentversion\\uninstall\\{B1150000-1115-4115-8115-000000001115}";
        let text = |n: &str| {
            crate::dlls::advapi32::read_registry_value_internal(key, n).map(|b| {
                String::from_utf16_lossy(
                    &b.chunks(2)
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .collect::<Vec<_>>(),
                )
            })
        };
        let entry = (
            text("DisplayName"),
            text("DisplayVersion"),
            text("Publisher"),
            text("BundleUpgradeCode"),
            text("QuietUninstallString"),
        );
        let cached = text("BundleCachePath")
            .map(|p| crate::paths::to_linux(p.trim_end_matches('\0')).is_file());
        // #1114 : un bundle plus ancien de la même famille ne remplace rien
        // et rend 1638.
        let older = REDIST_MANIFEST
            .replace("{B1150000-", "{B1140000-")
            .replace("Version=\"14.40.1\"", "Version=\"14.30.0\"");
        let old_exe = root.join("vc_redist_ancien.x64.exe");
        std::fs::write(&old_exe, build_bundle_with(&older, &[("a0", msi)])).unwrap();
        let older_code = launch(&old_exe, &["/install".into(), "/quiet".into()]);
        let after_older = std::fs::read(&dll).unwrap();
        assert_eq!(launch(&exe, &["/repair".into(), "/quiet".into()]), Some(0));
        let after_repair = std::fs::read(&dll).unwrap();
        assert_eq!(
            launch(&exe, &["/uninstall".into(), "/quiet".into()]),
            Some(0)
        );
        let gone =
            crate::loader::find_dll_file("winlux_redist_test.dll", &root.join("app/app.exe"));
        let entry_gone = text("DisplayName").is_none();
        for (k, v) in saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(after_rerun, b"abime", "relancé : rien de réinstallé");
        assert_eq!(after_repair, b"MZ-winlux-redist", "/repair : fichier remis");
        assert!(gone.is_none(), "désinstallé");
        let z = |s: &str| Some(format!("{s}\0"));
        assert_eq!(entry.0, z("Winlux Redistribuable"));
        assert_eq!(entry.1, z("14.40.1.0"));
        assert_eq!(entry.2, z("Winlux"));
        assert_eq!(
            entry.3,
            Some("{A1150000-1115-4115-8115-000000001115}\0\0".to_string()),
            "seul le code « Upgrade » est la famille du bundle"
        );
        assert!(
            entry.4.as_deref().is_some_and(|u| u.contains(
                "Package Cache\\{B1150000-1115-4115-8115-000000001115}\\vc_redist.x64.exe\" /uninstall /quiet"
            )),
            "{:?}",
            entry.4
        );
        assert_eq!(cached, Some(true), "copie dans le cache des paquets");
        assert!(entry_gone, "/uninstall retire l'entrée du bundle");
        assert_eq!(older_code, Some(1638), "bundle plus ancien : 1638");
        assert_eq!(after_older, b"abime", "bundle plus ancien : rien remplacé");
    }

    const REDIST_MANIFEST_LICENCE: &str = r#"<BurnManifest>
  <UX>
    <Payload Id="ba" FilePath="BootstrapperApplicationData.xml" SourcePath="u0" />
    <Payload Id="l" FilePath="licence.rtf" SourcePath="u1" />
  </UX>
  <Registration Id="{B1180000-1118-4118-8118-000000001118}" Version="12.0.40664"><Arp DisplayName="Winlux Redistribuable 1118" DisplayVersion="12.0.40664.0" Publisher="Winlux" /></Registration>
  <Container Id="WixAttachedContainer" AttachedIndex="1" />
  <Payload Id="msi" FilePath="packages\redist.msi" SourcePath="a0" Container="WixAttachedContainer" />
  <Chain>
    <MsiPackage Id="redist" ProductCode="{7B2C6D1F-2222-4333-8444-A55566667777}"><PayloadRef Id="msi" /></MsiPackage>
  </Chain>
</BurnManifest>"#;

    /// #1118 : un bundle déjà installé, relancé avec interface et sans
    /// action, ouvre la page « Modifier » (Réparer, Désinstaller, Fermer)
    /// au lieu du contrat de licence ; le choix est fait par le runtime.
    /// `/install` ou une option silencieuse gardent le déroulé habituel.
    #[test]
    fn bundle_installe_propose_de_modifier_1118() {
        let _a = crate::mounts::TEST_ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _b = crate::dlls::advapi32::REGISTRY_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("winlux-burn-1118-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("c")).unwrap();
        let calls = root.join("appels.txt");
        let answer = root.join("reponse.txt");
        let wizard = root.join("assistant.sh");
        std::fs::write(
            &wizard,
            format!(
                "#!/bin/sh\necho \"$2\" >> '{}'\nexit $(cat '{}')\n",
                calls.display(),
                answer.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wizard, std::fs::Permissions::from_mode(0o755)).unwrap();
        let vars = [
            ("WINLUX_DRIVE_C", Some(root.join("c"))),
            ("XDG_DATA_HOME", Some(root.join("data"))),
            ("XDG_CONFIG_HOME", Some(root.join("config"))),
            ("WINLUX_REGISTRY_PATH", Some(root.join("registry.tsv"))),
            ("DISPLAY", Some(":99".into())),
            ("WAYLAND_DISPLAY", None),
            ("WINLUX_SETUP_DEPTH", None),
            ("WINLUX_SETUP_WIZARD", Some(wizard.clone())),
        ];
        let saved: Vec<_> = vars
            .iter()
            .map(|(k, _)| (*k, std::env::var_os(k)))
            .collect();
        for (k, v) in &vars {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let ba = br#"<BootstrapperApplicationData><WixStdbaInformation LicenseFile="licence.rtf" /></BootstrapperApplicationData>"#;
        let msi: &[u8] = include_bytes!("../msi/testdata/redist.msi");
        let exe = root.join("vcredist_x64.exe");
        std::fs::write(
            &exe,
            build_bundle_ux(
                REDIST_MANIFEST_LICENCE,
                &[("u0", &ba[..]), ("u1", b"Licence du redistribuable")],
                &[("a0", msi)],
            ),
        )
        .unwrap();
        let calls_seen = || {
            let t = std::fs::read_to_string(&calls).unwrap_or_default();
            let _ = std::fs::remove_file(&calls);
            t.lines().map(str::to_string).collect::<Vec<_>>()
        };
        let dll_path =
            || crate::loader::find_dll_file("WINLUX_REDIST_TEST.dll", &root.join("app/app.exe"));
        // Première installation avec interface : le contrat, accepté.
        std::fs::write(&answer, "0").unwrap();
        let first = crate::setup::launch(&exe, &[]);
        let first_calls = calls_seen();
        let was_installed = installed(&exe);
        let dll = dll_path();
        if let Some(d) = &dll {
            std::fs::write(d, b"abime").unwrap();
        }
        // Relancé : la page « Modifier », Fermer ne change rien.
        std::fs::write(&answer, "1602").unwrap();
        let closed = crate::setup::launch(&exe, &[]);
        let closed_calls = calls_seen();
        let untouched = dll.as_ref().map(|d| std::fs::read(d).unwrap());
        // Réparer : les fichiers reviennent.
        std::fs::write(&answer, CHOICE_REPAIR.to_string()).unwrap();
        let repaired = crate::setup::launch(&exe, &[]);
        let repair_calls = calls_seen();
        let after_repair = dll.as_ref().map(|d| std::fs::read(d).unwrap());
        // `/modify` (entrée « Programmes installés ») : la même page.
        std::fs::write(&answer, "1602").unwrap();
        let modify = crate::setup::launch(&exe, &["/modify".into()]);
        let modify_calls = calls_seen();
        // `/install` garde le contrat ; `/quiet` ne demande rien.
        std::fs::write(&answer, "1602").unwrap();
        let explicit = crate::setup::launch(&exe, &["/install".into()]);
        let explicit_calls = calls_seen();
        let quiet = crate::setup::launch(&exe, &["/quiet".into()]);
        let quiet_calls = calls_seen();
        // Désinstaller.
        std::fs::write(&answer, CHOICE_UNINSTALL.to_string()).unwrap();
        let removed = crate::setup::launch(&exe, &[]);
        let remove_calls = calls_seen();
        let gone = dll_path().is_none() && !installed(&exe);
        for (k, v) in saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(first, Some(0));
        assert_eq!(first_calls, ["--contrat-seulement"]);
        assert!(was_installed, "inscrit comme installé");
        assert!(dll.is_some(), "DLL posée");
        assert_eq!(closed, Some(1602), "Fermer");
        assert_eq!(
            closed_calls,
            ["--modification-seulement"],
            "page Modifier, pas le contrat"
        );
        assert_eq!(
            untouched.as_deref(),
            Some(&b"abime"[..]),
            "Fermer : rien de réinstallé"
        );
        assert_eq!(repaired, Some(0));
        assert_eq!(repair_calls, ["--modification-seulement"]);
        assert_eq!(
            after_repair.as_deref(),
            Some(&b"MZ-winlux-redist"[..]),
            "Réparer"
        );
        assert_eq!(modify, Some(1602));
        assert_eq!(modify_calls, ["--modification-seulement"], "/modify");
        assert_eq!(explicit, Some(1602), "/install : contrat refusé");
        assert_eq!(explicit_calls, ["--contrat-seulement"], "/install");
        assert_eq!(quiet, Some(0));
        assert!(quiet_calls.is_empty(), "/quiet : aucune page");
        assert_eq!(removed, Some(0));
        assert_eq!(remove_calls, ["--modification-seulement"]);
        assert!(gone, "Désinstaller");
    }

    /// #1115 : un bundle par machine s'inscrit dans la vue 32 bits de HKLM,
    /// comme le moteur Burn, programme 32 bits ; un identifiant douteux
    /// n'est pas inscrit.
    #[test]
    fn entree_uninstall_du_bundle_1115() {
        let mut m = parse_manifest(REDIST_MANIFEST);
        assert_eq!(m.bundle_id, "{B1150000-1115-4115-8115-000000001115}");
        assert_eq!(m.upgrade_codes, ["{A1150000-1115-4115-8115-000000001115}"]);
        assert_eq!(m.display_version, "14.40.1.0");
        m.per_machine = true;
        assert_eq!(
            bundle_key(&m).unwrap(),
            "hklm\\software\\wow6432node\\microsoft\\windows\\currentversion\\uninstall\\{B1150000-1115-4115-8115-000000001115}"
        );
        assert!(bundle_cache(&m)
            .unwrap()
            .starts_with("C:\\ProgramData\\Package Cache\\{B115"));
        assert_eq!(bundle_version("14.40.1"), bundle_version("14.40.1.0"));
        assert!(bundle_version("14.52.37025.0") > bundle_version("14.9"));
        assert!(bundle_version("1.2.3.4.5").is_none());
        for bad in [
            "..\\x",
            "..",
            ".",
            "...",
            "{..}",
            "{B1150000-1115-4115-8115-00000000111}",
            "B1150000-1115-4115-8115-000000001115",
        ] {
            m.bundle_id = bad.into();
            assert!(
                bundle_key(&m).is_none() && bundle_cache(&m).is_none(),
                "{bad}"
            );
        }
        m.bundle_id.clear();
        assert!(bundle_key(&m).is_none());
    }
}
