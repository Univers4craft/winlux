//! Arbre des périphériques Plug and Play pour `setupapi` et `cfgmgr32`
//! (#271, partie 4).
//!
//! Les logiciels de cartes Arduino, d'imprimantes 3D, de radio et de
//! flashage cherchent leur port COM comme pyserial : `SetupDiGetClassDevs`
//! sur la classe « Ports », `SetupDiOpenDevRegKey` → valeur `PortName`,
//! identifiant d'instance, propriétés (`FRIENDLYNAME`, `HARDWAREID`…), puis
//! `CM_Get_Parent` + `CM_Get_Device_ID` pour lire le VID, le PID et le
//! numéro de série de l'appareil USB parent. Les manettes passent par
//! l'interface HID (`hid.rs`).
//!
//! Nœuds :
//! - `HTREE\ROOT\0`, la racine ;
//! - un port USB (`ttyUSB*`, `ttyACM*`) : `USB\VID_v&PID_p&MI_nn\…`, enfant
//!   de l'appareil `USB\VID_v&PID_p\<numéro de série>` lu dans sysfs ;
//! - un port intégré (`ttyS*`) : `ACPI\PNP0501\n` ; un `WINLUX_COMn` :
//!   `ROOT\PORTS\000n` ;
//! - une collection de tête hidraw : `HID\VID_v&PID_p[&MI_nn][&COLcc]\HIDRAWn`.
//!
//! Un DEVINST est l'indice (plus un) de l'identifiant dans une table qui ne
//! fait que grandir pendant la vie du processus, comme sous Windows.
#![allow(non_snake_case)]

use crate::dlls::hid::{self, HidDevice, HID_GUID};
use crate::dlls::serial;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
const ERROR_NO_MORE_ITEMS: u32 = 259;
const ERROR_INVALID_HANDLE: u32 = 6;

const CR_SUCCESS: u32 = 0;
const CR_INVALID_POINTER: u32 = 3;
const CR_NO_SUCH_DEVNODE: u32 = 0x0D;
const CR_BUFFER_SMALL: u32 = 0x1A;
const CR_NO_SUCH_VALUE: u32 = 0x25;

const DIGCF_ALLCLASSES: u32 = 0x4;
const DIGCF_DEVICEINTERFACE: u32 = 0x10;

/// {4D36E978-E325-11CE-BFC1-08002BE10318} : classe « Ports (COM et LPT) ».
pub const PORTS_CLASS: [u8; 16] = guid(
    0x4D36E978,
    0xE325,
    0x11CE,
    [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
);
/// {86E0D1E0-8089-11D0-9CE4-08003E301F73} : GUID_DEVINTERFACE_COMPORT.
pub const COMPORT_INTERFACE: [u8; 16] = guid(
    0x86E0D1E0,
    0x8089,
    0x11D0,
    [0x9C, 0xE4, 0x08, 0x00, 0x3E, 0x30, 0x1F, 0x73],
);
/// {745A17A0-74D3-11D0-B6FE-00A0C90F57DA} : classe HIDClass.
pub const HID_CLASS: [u8; 16] = guid(
    0x745A17A0,
    0x74D3,
    0x11D0,
    [0xB6, 0xFE, 0x00, 0xA0, 0xC9, 0x0F, 0x57, 0xDA],
);
/// {A5DCBF10-6530-11D2-901F-00C04FB951ED} : GUID_DEVINTERFACE_USB_DEVICE
/// (libusb, outils de flashage, winusb).
pub const USB_DEVICE_INTERFACE: [u8; 16] = guid(
    0xA5DCBF10,
    0x6530,
    0x11D2,
    [0x90, 0x1F, 0x00, 0xC0, 0x4F, 0xB9, 0x51, 0xED],
);
/// {36FC9E60-C465-11CF-8056-444553540000} : classe USB.
pub const USB_CLASS: [u8; 16] = guid(
    0x36FC9E60,
    0xC465,
    0x11CF,
    [0x80, 0x56, 0x44, 0x45, 0x53, 0x54, 0x00, 0x00],
);

/// {50127DC3-0F36-415E-A6CC-4CB3BE910B65} : classe Processor (#1370).
pub const PROCESSOR_CLASS: [u8; 16] = guid(
    0x50127DC3,
    0x0F36,
    0x415E,
    [0xA6, 0xCC, 0x4C, 0xB3, 0xBE, 0x91, 0x0B, 0x65],
);

/// Classes d'installation connues : nom, GUID (devguid.h, en-têtes publics
/// mingw-w64) et description (#1625).
pub const CLASSES: &[(&str, [u8; 16], &str)] = &[
    ("HIDClass", HID_CLASS, "Human Interface Devices"),
    ("USB", USB_CLASS, "Universal Serial Bus controllers"),
    ("Ports", PORTS_CLASS, "Ports (COM & LPT)"),
    ("Processor", PROCESSOR_CLASS, "Processors"),
    (
        "Keyboard",
        guid(
            0x4D36E96B,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        ),
        "Keyboards",
    ),
    (
        "Mouse",
        guid(
            0x4D36E96F,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        ),
        "Mice and other pointing devices",
    ),
    (
        "MEDIA",
        guid(
            0x4D36E96C,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        ),
        "Sound, video and game controllers",
    ),
    (
        "System",
        guid(
            0x4D36E97D,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        ),
        "System devices",
    ),
    (
        "Net",
        guid(
            0x4D36E972,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        ),
        "Network adapters",
    ),
    (
        "Display",
        guid(
            0x4D36E968,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        ),
        "Display adapters",
    ),
    (
        "USBDevice",
        guid(
            0x88BAE032,
            0x5A81,
            0x49F0,
            [0xBC, 0x3D, 0xA4, 0xFF, 0x13, 0x82, 0x16, 0xD6],
        ),
        "Universal Serial Bus devices",
    ),
    (
        "AudioEndpoint",
        guid(
            0xC166523C,
            0xFE0C,
            0x4A94,
            [0xA5, 0x86, 0xF1, 0xA8, 0x0C, 0xFB, 0xBF, 0x3E],
        ),
        "Audio inputs and outputs",
    ),
];

/// Classe connue par son nom (casse indifférente).
pub fn class_by_name(name: &str) -> Option<[u8; 16]> {
    CLASSES
        .iter()
        .find(|(n, _, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, g, _)| *g)
}

/// Nom et description d'une classe connue.
pub fn class_by_guid(g: &[u8; 16]) -> Option<(&'static str, &'static str)> {
    CLASSES
        .iter()
        .find(|(_, c, _)| c == g)
        .map(|(n, _, d)| (*n, *d))
}

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> [u8; 16] {
    let a = a.to_le_bytes();
    let b = b.to_le_bytes();
    let c = c.to_le_bytes();
    [
        a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6],
        d[7],
    ]
}

pub(crate) fn guid_text(g: &[u8; 16]) -> String {
    let a = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let b = u16::from_le_bytes([g[4], g[5]]);
    let c = u16::from_le_bytes([g[6], g[7]]);
    format!(
        "{{{a:08x}-{b:04x}-{c:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}",
        g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    )
}

/// Inverse de `guid_text` : `{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`.
pub fn parse_guid(t: &str) -> Option<[u8; 16]> {
    let h: String = t.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if h.len() != 32 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).ok();
    let mut g = [0u8; 16];
    for (dst, src) in [
        (0, 3),
        (1, 2),
        (2, 1),
        (3, 0),
        (4, 5),
        (5, 4),
        (6, 7),
        (7, 6),
    ] {
        g[dst] = byte(src)?;
    }
    for (i, b) in g.iter_mut().enumerate().skip(8) {
        *b = byte(i)?;
    }
    Some(g)
}

// ============================================================
//  Nœuds
// ============================================================

/// Appareil USB derrière un port série, lu dans sysfs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usb {
    pub vendor: u16,
    pub product: u16,
    pub serial: String,
    pub name: String,
    pub manufacturer: String,
    pub interface: u8,
    /// Chemin sysfs de l'appareil (sert d'identité quand il n'a pas de
    /// numéro de série).
    pub sysfs: String,
}

impl Usb {
    fn device_id(&self) -> String {
        let instance = if self.serial.is_empty() {
            // Comme Windows : identifiant tiré de l'emplacement.
            let tail = self.sysfs.rsplit('/').next().unwrap_or("0");
            format!("5&{}&0&0", tail.replace(['-', '.', ':'], ""))
        } else {
            self.serial.clone()
        };
        format!(
            "USB\\VID_{:04X}&PID_{:04X}\\{instance}",
            self.vendor, self.product
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Root,
    Hid(HidDevice),
    Port {
        port: serial::Port,
        usb: Option<Usb>,
    },
    UsbDevice(Usb),
    /// Processeur logique, tiré de /proc/cpuinfo (#1370).
    Processor(Cpu),
    /// Appareil créé par un installeur (`SetupDiCreateDeviceInfo`, énuméré
    /// sous ROOT\), inscrit dans le registre (#1605).
    Virtual(Virtual),
}

/// Appareil créé par un installeur : ses identifiants et sa classe.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Virtual {
    pub hardware_ids: Vec<String>,
    pub compatible_ids: Vec<String>,
    pub class: [u8; 16],
    pub description: String,
    /// Interface présentée par un appareil d'observation (#1655), ouverte
    /// comme un appareil virtuel (vdev.rs).
    pub interface: Option<[u8; 16]>,
}

const ENUM_ROOT: &str = "hklm\\SYSTEM\\CurrentControlSet\\Enum";

fn multi_of(bytes: &[u8]) -> Vec<String> {
    let w: Vec<u16> = (0..bytes.len() / 2)
        .map(|i| u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]]))
        .collect();
    String::from_utf16_lossy(&w)
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn multi_bytes(v: &[String]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for s in v {
        for u in s.encode_utf16().chain(std::iter::once(0)) {
            out.extend_from_slice(&u.to_le_bytes());
        }
    }
    out.extend_from_slice(&[0, 0]);
    out
}

/// Appareils inscrits par des installeurs (`Enum\ROOT\<nom>\<n>`).
pub fn registered_virtual() -> Vec<Node> {
    crate::registry::read(|d| {
        let mut out = Vec::new();
        let base = format!("{ENUM_ROOT}\\ROOT");
        for name in d.subkeys(&base) {
            for inst in d.subkeys(&format!("{base}\\{name}")) {
                let path = format!("{base}\\{name}\\{inst}");
                let Some(hw) = d.get(&path, "HardwareID") else {
                    continue;
                };
                let text = |v: &str| {
                    d.get(&path, v)
                        .map(|v| crate::registry::string_of(&v.bytes))
                        .unwrap_or_default()
                };
                out.push(Node {
                    id: format!("ROOT\\{}\\{}", name.to_ascii_uppercase(), inst),
                    parent: Some(ROOT.into()),
                    kind: Kind::Virtual(Virtual {
                        hardware_ids: multi_of(&hw.bytes),
                        compatible_ids: d
                            .get(&path, "CompatibleIDs")
                            .map(|v| multi_of(&v.bytes))
                            .unwrap_or_default(),
                        class: parse_guid(&text("ClassGUID")).unwrap_or([0; 16]),
                        description: text("DeviceDesc"),
                        interface: None,
                    }),
                });
            }
        }
        Ok(out)
    })
    .unwrap_or_default()
}

/// Inscrit l'appareil créé dans le registre (DIF_REGISTERDEVICE).
pub fn register_virtual(n: &Node) -> Result<(), u32> {
    let Kind::Virtual(v) = &n.kind else {
        return Err(87);
    };
    let path = format!("{ENUM_ROOT}\\{}", n.id);
    crate::registry::write(|d| {
        d.ensure(&path);
        d.set(&path, "HardwareID", 7, multi_bytes(&v.hardware_ids));
        if !v.compatible_ids.is_empty() {
            d.set(&path, "CompatibleIDs", 7, multi_bytes(&v.compatible_ids));
        }
        d.set(
            &path,
            "ClassGUID",
            1,
            crate::registry::utf16z(&guid_text(&v.class)),
        );
        d.set(
            &path,
            "DeviceDesc",
            1,
            crate::registry::utf16z(&v.description),
        );
        Ok(())
    })
    .map_err(|e| e as u32)
}

/// Retire un appareil créé par un installeur (DIF_REMOVE).
pub fn remove_virtual(id: &str) -> bool {
    if !id.to_ascii_uppercase().starts_with("ROOT\\") {
        return false;
    }
    let path = format!("{ENUM_ROOT}\\{id}");
    crate::registry::write(|d| Ok(d.delete_tree(&path))).unwrap_or(false)
}

/// Prochain identifiant libre `ROOT\<NOM>\NNNN` (DICD_GENERATE_ID).
pub fn generate_root_id(name: &str) -> String {
    let name = name.to_ascii_uppercase();
    let used: Vec<String> = registered_virtual().into_iter().map(|n| n.id).collect();
    let pending: Vec<String> = crate::dlls::lock(&SETS)
        .iter()
        .flat_map(|(_, v)| v.iter().map(|n| n.id.clone()))
        .collect();
    (0..10_000)
        .map(|i| format!("ROOT\\{name}\\{i:04}"))
        .find(|id| {
            !used
                .iter()
                .chain(&pending)
                .any(|u| u.eq_ignore_ascii_case(id))
        })
        .unwrap_or_else(|| format!("ROOT\\{name}\\9999"))
}

/// Processeur logique : numéro, nom (« model name ») et fabricant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cpu {
    pub index: u32,
    pub name: String,
    pub vendor: String,
}

/// Processeurs logiques décrits par le texte de /proc/cpuinfo. Sur ARM,
/// sans « model name », le nom vient de « Hardware » ou reste générique.
pub fn parse_cpuinfo(text: &str) -> Vec<Cpu> {
    let mut out: Vec<Cpu> = Vec::new();
    let mut hardware = String::new();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "processor" => out.push(Cpu {
                index: value.parse().unwrap_or(out.len() as u32),
                ..Cpu::default()
            }),
            "model name" | "cpu model" => {
                if let Some(c) = out.last_mut() {
                    c.name = value.split_whitespace().collect::<Vec<_>>().join(" ");
                }
            }
            "vendor_id" | "CPU implementer" => {
                if let Some(c) = out.last_mut() {
                    c.vendor = value.to_string();
                }
            }
            "Hardware" => hardware = value.to_string(),
            _ => {}
        }
    }
    for c in &mut out {
        if c.name.is_empty() {
            c.name = if hardware.is_empty() {
                "Processeur".into()
            } else {
                hardware.clone()
            };
        }
    }
    out
}

fn processors() -> Vec<Cpu> {
    let path = std::env::var_os("WINLUX_CPUINFO").unwrap_or_else(|| "/proc/cpuinfo".into());
    std::fs::read_to_string(path)
        .map(|t| parse_cpuinfo(&t))
        .unwrap_or_default()
}

/// Fabricant affiché : « GenuineIntel » → Intel, « AuthenticAMD » → AMD.
fn cpu_manufacturer(vendor: &str) -> &str {
    match vendor {
        "GenuineIntel" => "Intel",
        "AuthenticAMD" | "HygonGenuine" => "AMD",
        "" => "(Standard)",
        v => v,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub parent: Option<String>,
    pub kind: Kind,
}

const ROOT: &str = "HTREE\\ROOT\\0";

fn read_trim(p: &Path) -> String {
    std::fs::read_to_string(p)
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Appareil USB d'un tty (`ttyUSB0`, `ttyACM0`) : on remonte depuis
/// `/sys/class/tty/<nom>/device` jusqu'au dossier qui porte `idVendor`.
pub fn usb_of_tty(name: &str) -> Option<Usb> {
    let start = std::fs::canonicalize(serial::sys_tty().join(name).join("device")).ok()?;
    let mut interface = 0u8;
    let mut dir: Option<&Path> = Some(&start);
    for _ in 0..8 {
        let d = dir?;
        if let Ok(n) = u8::from_str_radix(&read_trim(&d.join("bInterfaceNumber")), 16) {
            interface = n;
        }
        if d.join("idVendor").is_file() {
            let hex = |f: &str| u16::from_str_radix(&read_trim(&d.join(f)), 16).unwrap_or(0);
            return Some(Usb {
                vendor: hex("idVendor"),
                product: hex("idProduct"),
                serial: read_trim(&d.join("serial")),
                name: read_trim(&d.join("product")),
                manufacturer: read_trim(&d.join("manufacturer")),
                interface,
                sysfs: d.to_string_lossy().into_owned(),
            });
        }
        dir = d.parent();
    }
    None
}

fn port_node(port: &serial::Port) -> (Node, Option<Node>) {
    let file = Path::new(&port.linux)
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let usb = (file.starts_with("ttyUSB") || file.starts_with("ttyACM"))
        .then(|| usb_of_tty(&file))
        .flatten();
    let (id, parent) = match &usb {
        Some(u) => {
            let parent = u.device_id();
            let inst = parent.rsplit('\\').next().unwrap_or("0").to_string();
            (
                format!(
                    "USB\\VID_{:04X}&PID_{:04X}&MI_{:02X}\\{inst}&{:04}",
                    u.vendor, u.product, u.interface, port.number
                ),
                Some(parent),
            )
        }
        None if file.starts_with("ttyS") => (
            format!("ACPI\\PNP0501\\{}", port.number - 1),
            Some(ROOT.to_string()),
        ),
        None => (
            format!("ROOT\\PORTS\\{:04}", port.number),
            Some(ROOT.to_string()),
        ),
    };
    let parent_node = usb.clone().map(|u| Node {
        id: u.device_id(),
        parent: Some(ROOT.to_string()),
        kind: Kind::UsbDevice(u),
    });
    (
        Node {
            id,
            parent,
            kind: Kind::Port {
                port: port.clone(),
                usb,
            },
        },
        parent_node,
    )
}

/// Tous les nœuds présents, la racine en premier.
pub fn nodes() -> Vec<Node> {
    let mut out = vec![Node {
        id: ROOT.into(),
        parent: None,
        kind: Kind::Root,
    }];
    // Une interface par collection de tête, comme Windows (#1523).
    for d in hid::interfaces() {
        out.push(Node {
            id: d.instance_id(),
            parent: Some(ROOT.into()),
            kind: Kind::Hid(d),
        });
    }
    for p in serial::ports() {
        let (node, parent) = port_node(&p);
        if let Some(parent) = parent {
            if !out.iter().any(|n| n.id.eq_ignore_ascii_case(&parent.id)) {
                out.push(parent);
            }
        }
        out.push(node);
    }
    for c in processors() {
        out.push(Node {
            id: format!("ACPI\\ACPI0007\\{}", c.index),
            parent: Some(ROOT.into()),
            kind: Kind::Processor(c),
        });
    }
    // Les autres appareils USB (ceux que winusb ou libusb ouvrent).
    for u in usb_devices() {
        let id = u.device_id();
        if !out.iter().any(|n| n.id.eq_ignore_ascii_case(&id)) {
            out.push(Node {
                id,
                parent: Some(ROOT.into()),
                kind: Kind::UsbDevice(u),
            });
        }
    }
    // Appareils créés par des installeurs de pilotes (#1605).
    out.extend(registered_virtual());
    // Interfaces présentées pour une passe d'observation (#1655).
    out.extend(observation_nodes());
    out
}

/// Classe « System » (devguid.h, public) des appareils d'observation.
const SYSTEM_CLASS: [u8; 16] = [
    0x7d, 0xe9, 0x36, 0x4d, 0x25, 0xe3, 0xce, 0x11, 0xbf, 0xc1, 0x08, 0x00, 0x2b, 0xe1, 0x03, 0x18,
];

/// Un appareil par interface de `WINLUX_VDEV_OBSERVE` : un logiciel qui
/// cherche cette classe d'interface la trouve, l'ouvre, et tout ce qu'il y
/// écrit est journalisé (WINLUX_TRACE, WINLUX_VDEV_DUMP=1) sans être
/// exécuté. Rien n'est présenté sans cette variable.
pub fn observation_nodes() -> Vec<Node> {
    crate::dlls::vdev::observed_interfaces()
        .into_iter()
        .enumerate()
        .map(|(i, guid)| Node {
            id: format!("ROOT\\WINLUX_OBSERVATION\\{i:04}"),
            parent: Some(ROOT.into()),
            kind: Kind::Virtual(Virtual {
                hardware_ids: vec!["ROOT\\WINLUX_OBSERVATION".into()],
                class: SYSTEM_CLASS,
                description: "Appareil d'observation Winlux".into(),
                interface: Some(guid),
                ..Default::default()
            }),
        })
        .collect()
}

/// Racine de sysfs (`WINLUX_SYSFS` pour les tests).
fn sysfs() -> PathBuf {
    std::env::var_os("WINLUX_SYSFS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys"))
}

/// Appareils de `/sys/bus/usb/devices` (sans les concentrateurs racine
/// `usbN` ni les interfaces `1-1:1.0`).
pub fn usb_devices() -> Vec<Usb> {
    let mut names: Vec<String> = std::fs::read_dir(sysfs().join("bus/usb/devices"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.contains(':') && !n.starts_with("usb"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
        .into_iter()
        .filter_map(|n| {
            let d = std::fs::canonicalize(sysfs().join("bus/usb/devices").join(n)).ok()?;
            let hex = |f: &str| u16::from_str_radix(&read_trim(&d.join(f)), 16).ok();
            Some(Usb {
                vendor: hex("idVendor")?,
                product: hex("idProduct").unwrap_or(0),
                serial: read_trim(&d.join("serial")),
                name: read_trim(&d.join("product")),
                manufacturer: read_trim(&d.join("manufacturer")),
                interface: 0,
                sysfs: d.to_string_lossy().into_owned(),
            })
        })
        .collect()
}

/// Chemin d'interface `{a5dcbf10-…}` passé à CreateFile : dossier sysfs de
/// l'appareil USB qu'il désigne.
pub fn usb_device_target(path: &str) -> Option<PathBuf> {
    let lower = path.to_ascii_lowercase().replace("\\\\.\\", "\\\\?\\");
    if !lower.ends_with(&guid_text(&USB_DEVICE_INTERFACE)) {
        return None;
    }
    nodes().into_iter().find_map(|n| match &n.kind {
        Kind::UsbDevice(u) if n.interface_path()?.eq_ignore_ascii_case(&lower) => {
            Some(PathBuf::from(&u.sysfs))
        }
        _ => None,
    })
}

impl Node {
    fn class(&self) -> [u8; 16] {
        match self.kind {
            Kind::Hid(_) => HID_CLASS,
            Kind::Port { .. } => PORTS_CLASS,
            Kind::UsbDevice(_) | Kind::Root => USB_CLASS,
            Kind::Processor(_) => PROCESSOR_CLASS,
            Kind::Virtual(ref v) => v.class,
        }
    }
    fn interface(&self) -> Option<[u8; 16]> {
        match self.kind {
            Kind::Hid(_) => Some(HID_GUID),
            Kind::Port { .. } => Some(COMPORT_INTERFACE),
            Kind::UsbDevice(_) => Some(USB_DEVICE_INTERFACE),
            Kind::Virtual(ref v) => v.interface,
            Kind::Root | Kind::Processor(_) => None,
        }
    }
    /// Chemin rendu par `SetupDiGetDeviceInterfaceDetailW`.
    pub fn interface_path(&self) -> Option<String> {
        match &self.kind {
            Kind::Hid(d) => Some(d.interface_path()),
            Kind::Port { .. } => Some(format!(
                "\\\\?\\{}#{}",
                self.id.to_ascii_lowercase().replace('\\', "#"),
                guid_text(&COMPORT_INTERFACE)
            )),
            Kind::UsbDevice(_) => Some(format!(
                "\\\\?\\{}#{}",
                self.id.to_ascii_lowercase().replace('\\', "#"),
                guid_text(&USB_DEVICE_INTERFACE)
            )),
            Kind::Virtual(Virtual {
                interface: Some(g), ..
            }) => Some(format!(
                "\\\\?\\{}#{}",
                self.id.to_ascii_lowercase().replace('\\', "#"),
                guid_text(g)
            )),
            Kind::Root | Kind::Processor(_) | Kind::Virtual(_) => None,
        }
    }
    fn description(&self) -> String {
        match &self.kind {
            Kind::Root => "Racine".into(),
            Kind::Hid(d) if d.product_string().is_empty() => "Périphérique HID".into(),
            Kind::Hid(d) => d.product_string(),
            Kind::Port { usb: Some(u), .. } if !u.name.is_empty() => u.name.clone(),
            Kind::Port { usb: Some(_), .. } => "USB Serial Device".into(),
            Kind::Port { .. } => "Communications Port".into(),
            Kind::UsbDevice(u) if !u.name.is_empty() => u.name.clone(),
            Kind::UsbDevice(_) => "USB Composite Device".into(),
            Kind::Processor(c) => c.name.clone(),
            Kind::Virtual(v) => v.description.clone(),
        }
    }
    /// Propriété SPDRP_* : (type de registre, chaîne(s) UTF-16 terminées).
    pub fn property(&self, prop: u32) -> Option<(u32, Vec<u16>)> {
        let sz = |s: &str| (1, wide(s));
        let multi = |v: &[String]| {
            let mut out: Vec<u16> = v.iter().flat_map(|s| wide(s)).collect();
            out.push(0);
            (7, out)
        };
        let enumerator = self.id.split('\\').next().unwrap_or("").to_string();
        Some(match prop {
            0 => sz(&self.description()),
            0xC => match &self.kind {
                Kind::Port { port, .. } => {
                    sz(&format!("{} (COM{})", self.description(), port.number))
                }
                _ => sz(&self.description()),
            },
            1 => match &self.kind {
                Kind::Hid(d) => {
                    let id = d.instance_id();
                    let first = id.rsplit_once('\\').map(|x| x.0).unwrap_or(&id).to_string();
                    let tlc = d.tlc();
                    let mut v = vec![first];
                    let plain = format!("HID\\VID_{:04X}&PID_{:04X}", d.vendor, d.product);
                    if !v.contains(&plain) {
                        v.push(plain);
                    }
                    v.push(format!(
                        "HID_DEVICE_UP:{:04X}_U:{:04X}",
                        tlc.usage_page, tlc.usage
                    ));
                    v.push("HID_DEVICE".into());
                    multi(&v)
                }
                Kind::Port { usb: Some(u), .. } => multi(&[
                    format!(
                        "USB\\VID_{:04X}&PID_{:04X}&MI_{:02X}",
                        u.vendor, u.product, u.interface
                    ),
                    format!("USB\\VID_{:04X}&PID_{:04X}", u.vendor, u.product),
                ]),
                Kind::UsbDevice(u) => {
                    multi(&[format!("USB\\VID_{:04X}&PID_{:04X}", u.vendor, u.product)])
                }
                Kind::Port { .. } if enumerator == "ACPI" => {
                    multi(&["ACPI\\PNP0501".into(), "*PNP0501".into()])
                }
                Kind::Port { .. } => multi(&["ROOT\\PORTS".into()]),
                Kind::Processor(_) => multi(&["ACPI\\ACPI0007".into(), "*ACPI0007".into()]),
                Kind::Virtual(v) if !v.hardware_ids.is_empty() => multi(&v.hardware_ids),
                Kind::Root | Kind::Virtual(_) => return None,
            },
            2 => match &self.kind {
                Kind::Virtual(v) if !v.compatible_ids.is_empty() => multi(&v.compatible_ids),
                _ => return None,
            },
            4 => sz(match &self.kind {
                Kind::Hid(_) => "HidUsb",
                Kind::Port { usb: Some(_), .. } => "usbser",
                Kind::Port { .. } => "Serial",
                Kind::UsbDevice(_) => "usbccgp",
                Kind::Processor(c) if c.vendor == "GenuineIntel" => "intelppm",
                Kind::Processor(c) if c.vendor == "AuthenticAMD" => "amdppm",
                Kind::Processor(_) => "Processor",
                Kind::Root | Kind::Virtual(_) => return None,
            }),
            7 => sz(match self.kind {
                Kind::Hid(_) => "HIDClass",
                Kind::Port { .. } => "Ports",
                Kind::Processor(_) => "Processor",
                _ => "USB",
            }),
            8 => sz(&guid_text(&self.class())),
            0xB => match &self.kind {
                Kind::Hid(d) if !d.manufacturer_string().is_empty() => sz(&d.manufacturer_string()),
                Kind::Hid(_) => sz("(Standard)"),
                Kind::Port { usb: Some(u), .. } | Kind::UsbDevice(u)
                    if !u.manufacturer.is_empty() =>
                {
                    sz(&u.manufacturer)
                }
                Kind::Port { .. } => sz("(Types de ports standard)"),
                Kind::Processor(c) => sz(cpu_manufacturer(&c.vendor)),
                _ => sz("(Standard)"),
            },
            0xE => match &self.kind {
                Kind::Port { port, .. } => sz(&port.nt),
                _ => return None,
            },
            0x16 => sz(&enumerator),
            _ => return None,
        })
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `\\?\usb#…#{86e0d1e0-…}` passé à CreateFile : le port COM qu'il désigne.
pub fn comport_alias(path: &str) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    if !lower.ends_with(&guid_text(&COMPORT_INTERFACE)) {
        return None;
    }
    let lower = lower.replace("\\\\.\\", "\\\\?\\");
    nodes().into_iter().find_map(|n| match &n.kind {
        Kind::Port { port, .. } if n.interface_path()?.eq_ignore_ascii_case(&lower) => {
            Some(format!("\\\\.\\COM{}", port.number))
        }
        _ => None,
    })
}

// ============================================================
//  DEVINST
// ============================================================

static IDS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// DEVINST d'un identifiant (créé au premier besoin ; la racine vaut 1).
pub fn devinst(id: &str) -> u32 {
    let mut ids = crate::dlls::lock(&IDS);
    if ids.is_empty() {
        ids.push(ROOT.into());
    }
    if let Some(i) = ids.iter().position(|s| s.eq_ignore_ascii_case(id)) {
        return i as u32 + 1;
    }
    ids.push(id.to_string());
    ids.len() as u32
}

fn node_of(dn: u32) -> Option<Node> {
    let id = {
        let ids = crate::dlls::lock(&IDS);
        if dn == 1 && ids.is_empty() {
            ROOT.to_string()
        } else {
            ids.get((dn as usize).checked_sub(1)?)?.clone()
        }
    };
    nodes().into_iter().find(|n| n.id.eq_ignore_ascii_case(&id))
}

// ============================================================
//  Ensembles setupapi
// ============================================================

static SETS: Mutex<Vec<(usize, Vec<Node>)>> = Mutex::new(Vec::new());
static NEXT_SET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0x5E70_0001);

fn set_nodes(set: usize) -> Option<Vec<Node>> {
    crate::dlls::lock(&SETS)
        .iter()
        .find(|(h, _)| *h == set)
        .map(|(_, d)| d.clone())
}

/// `SetupDiGetClassDevs` : comme sous Windows, une classe sans appareil
/// donne un ensemble vide, pas INVALID_HANDLE_VALUE (#1370). `None` reste
/// pour un appel invalide (ni classe ni DIGCF_ALLCLASSES).
pub fn get_class_devs(
    guid: Option<[u8; 16]>,
    enumerator: Option<&str>,
    flags: u32,
) -> Option<usize> {
    let all = flags & DIGCF_ALLCLASSES != 0;
    let interfaces = flags & DIGCF_DEVICEINTERFACE != 0;
    let wanted = |n: &Node| -> bool {
        if matches!(n.kind, Kind::Root) {
            return false;
        }
        if all {
            return !interfaces || n.interface().is_some();
        }
        let Some(g) = guid else { return false };
        // L'interface HID est acceptée dans les deux modes (SDL, hidapi).
        n.interface() == Some(g) || (!interfaces && n.class() == g)
    };
    if !all && guid.is_none() {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return None;
    }
    let list: Vec<Node> = nodes()
        .into_iter()
        .filter(wanted)
        .filter(|n| {
            enumerator.is_none_or(|e| {
                n.id.split('\\')
                    .next()
                    .is_some_and(|first| first.eq_ignore_ascii_case(e.trim_end_matches('\\')))
            })
        })
        .collect();
    // Observation en boîte noire (#1655) : ce qu'un logiciel demande à
    // notre setupapi (classe ou interface, drapeaux) et ce qu'il obtient.
    crate::trace!(
        "SetupDiGetClassDevs({}, énumérateur {:?}, drapeaux {flags:#x}) = {} élément(s)",
        guid.map(|g| guid_text(&g)).unwrap_or_else(|| "NULL".into()),
        enumerator,
        list.len()
    );
    let h = NEXT_SET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    crate::dlls::lock(&SETS).push((h, list));
    crate::process::set_last_error(0);
    Some(h)
}

/// Nouvel ensemble vide (`SetupDiCreateDeviceInfoList`).
pub fn new_set() -> usize {
    let h = NEXT_SET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    crate::dlls::lock(&SETS).push((h, Vec::new()));
    h
}

/// Ajoute un nœud à l'ensemble et remplit son SP_DEVINFO_DATA.
pub unsafe fn add_to_set(set: usize, node: Node, data: *mut u8) -> bool {
    let mut sets = crate::dlls::lock(&SETS);
    let Some((_, nodes)) = sets.iter_mut().find(|(h, _)| *h == set) else {
        return false;
    };
    nodes.push(node);
    let i = nodes.len() - 1;
    if !data.is_null() {
        write_devinfo(&nodes[i], i, data);
    }
    true
}

/// Ajoute à `dst` les nœuds de `src` (absents de `dst`), puis détruit `src`.
pub fn merge_set(dst: usize, src: usize) -> bool {
    let mut sets = crate::dlls::lock(&SETS);
    let Some(i) = sets.iter().position(|(h, _)| *h == src) else {
        return false;
    };
    let (_, extra) = sets.remove(i);
    let Some((_, nodes)) = sets.iter_mut().find(|(h, _)| *h == dst) else {
        return false;
    };
    for n in extra {
        if !nodes.iter().any(|m| m.id.eq_ignore_ascii_case(&n.id)) {
            nodes.push(n);
        }
    }
    true
}

/// Nœud présent par son identifiant d'instance.
pub fn node_by_id(id: &str) -> Option<Node> {
    nodes().into_iter().find(|n| n.id.eq_ignore_ascii_case(id))
}

/// Modifie le nœud désigné par un SP_DEVINFO_DATA de l'ensemble.
pub unsafe fn with_set_node<T>(
    set: usize,
    data: *const u8,
    f: impl FnOnce(&mut Node) -> T,
) -> Option<T> {
    if data.is_null() {
        return None;
    }
    let i = reserved_index(data);
    let mut sets = crate::dlls::lock(&SETS);
    let (_, nodes) = sets.iter_mut().find(|(h, _)| *h == set)?;
    nodes.get_mut(i).map(f)
}

pub fn destroy(set: usize) -> bool {
    let mut sets = crate::dlls::lock(&SETS);
    let before = sets.len();
    sets.retain(|(h, _)| *h != set);
    sets.len() != before
}

/// Indice d'un SP_DEVINFO_DATA ou SP_DEVICE_INTERFACE_DATA (champ Reserved).
///
/// Reserved est un ULONG_PTR : 4 octets en x86 (structure de 28 octets),
/// 8 en x64 (32 octets). L'écrire sur 8 octets pour un programme 32 bits
/// déborde de 4 octets sur sa pile (#1656).
pub(crate) unsafe fn reserved_index(data: *const u8) -> usize {
    let v = if crate::wow32::pointer_size() == 4 {
        (data.add(24) as *const u32).read_unaligned() as usize
    } else {
        (data.add(24) as *const usize).read_unaligned()
    };
    v.wrapping_sub(1)
}

/// Écrit le champ Reserved (indice + 1) d'un SP_DEVINFO_DATA ou
/// SP_DEVICE_INTERFACE_DATA, à la taille pointeur de l'appelant.
pub(crate) unsafe fn write_reserved(data: *mut u8, index: usize) {
    if crate::wow32::pointer_size() == 4 {
        (data.add(24) as *mut u32).write_unaligned(index as u32 + 1);
    } else {
        (data.add(24) as *mut usize).write_unaligned(index + 1);
    }
}

unsafe fn write_devinfo(n: &Node, index: usize, data: *mut u8) {
    std::ptr::copy_nonoverlapping(n.class().as_ptr(), data.add(4), 16);
    (data.add(20) as *mut u32).write_unaligned(devinst(&n.id));
    write_reserved(data, index);
}

/// SP_DEVINFO_DATA : cbSize, ClassGuid, DevInst, Reserved.
pub unsafe fn enum_device_info(set: usize, index: u32, data: *mut u8) -> Option<bool> {
    let nodes = set_nodes(set)?;
    let Some(n) = nodes.get(index as usize) else {
        crate::process::set_last_error(ERROR_NO_MORE_ITEMS);
        return Some(false);
    };
    if !data.is_null() {
        write_devinfo(n, index as usize, data);
    }
    Some(true)
}

/// SP_DEVICE_INTERFACE_DATA : cbSize, InterfaceClassGuid, Flags, Reserved.
/// Avec un `devinfo`, seules les interfaces de cet appareil.
pub unsafe fn enum_interfaces(
    set: usize,
    devinfo: *const u8,
    guid: Option<[u8; 16]>,
    index: u32,
    data: *mut u8,
) -> Option<bool> {
    let nodes = set_nodes(set)?;
    let only = (!devinfo.is_null()).then(|| reserved_index(devinfo));
    let found = nodes
        .iter()
        .enumerate()
        .filter(|(i, n)| only.is_none_or(|o| o == *i) && n.interface().is_some())
        .filter(|(_, n)| guid.is_none_or(|g| n.interface() == Some(g)))
        .nth(index as usize);
    let Some((i, n)) = found else {
        crate::process::set_last_error(ERROR_NO_MORE_ITEMS);
        return Some(false);
    };
    if !data.is_null() {
        let g = n.interface().unwrap_or_default();
        std::ptr::copy_nonoverlapping(g.as_ptr(), data.add(4), 16);
        (data.add(20) as *mut u32).write_unaligned(1); // SPINT_ACTIVE
        write_reserved(data, i);
    }
    Some(true)
}

/// SP_DEVICE_INTERFACE_DETAIL_DATA_W : cbSize (8 en 64 bits), DevicePath.
pub unsafe fn interface_detail(
    set: usize,
    iface: *const u8,
    detail: *mut u8,
    size: u32,
    required: *mut u32,
    devinfo: *mut u8,
) -> Option<bool> {
    let nodes = set_nodes(set)?;
    if iface.is_null() {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return Some(false);
    }
    let index = reserved_index(iface);
    let Some((n, path)) = nodes
        .get(index)
        .and_then(|n| Some((n, n.interface_path()?)))
    else {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return Some(false);
    };
    let w = wide(&path);
    let needed = 4 + w.len() as u32 * 2;
    if !required.is_null() {
        *required = needed;
    }
    if !devinfo.is_null() {
        write_devinfo(n, index, devinfo);
    }
    if detail.is_null() || size < needed {
        crate::process::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return Some(false);
    }
    std::ptr::copy_nonoverlapping(w.as_ptr() as *const u8, detail.add(4), w.len() * 2);
    Some(true)
}

pub(crate) unsafe fn node_in_set(set: usize, devinfo: *const u8) -> Option<Node> {
    if devinfo.is_null() {
        return None;
    }
    set_nodes(set)?.get(reserved_index(devinfo)).cloned()
}

pub unsafe fn registry_property(
    set: usize,
    devinfo: *const u8,
    prop: u32,
) -> Option<(u32, Vec<u16>)> {
    node_in_set(set, devinfo)?.property(prop)
}

/// Copie une chaîne UTF-16 terminée ; `required` en caractères.
pub(crate) unsafe fn put_wide(s: &str, buf: *mut u16, chars: u32, required: *mut u32) -> bool {
    let w = wide(s);
    if !required.is_null() {
        *required = w.len() as u32;
    }
    if buf.is_null() || (chars as usize) < w.len() {
        crate::process::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return false;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, w.len());
    true
}
unsafe fn put_ansi(s: &str, buf: *mut u8, chars: u32, required: *mut u32) -> bool {
    let mut a = crate::dlls::encode_ansi(s);
    a.push(0);
    if !required.is_null() {
        *required = a.len() as u32;
    }
    if buf.is_null() || (chars as usize) < a.len() {
        crate::process::set_last_error(ERROR_INSUFFICIENT_BUFFER);
        return false;
    }
    std::ptr::copy_nonoverlapping(a.as_ptr(), buf, a.len());
    true
}

pub unsafe extern "win64" fn SetupDiGetDeviceInstanceIdW(
    set: usize,
    devinfo: *const u8,
    buf: *mut u16,
    chars: u32,
    required: *mut u32,
) -> i32 {
    match node_in_set(set, devinfo) {
        Some(n) => put_wide(&n.id, buf, chars, required) as i32,
        None => {
            crate::process::set_last_error(ERROR_INVALID_PARAMETER);
            0
        }
    }
}
pub unsafe extern "win64" fn SetupDiGetDeviceInstanceIdA(
    set: usize,
    devinfo: *const u8,
    buf: *mut u8,
    chars: u32,
    required: *mut u32,
) -> i32 {
    match node_in_set(set, devinfo) {
        Some(n) => put_ansi(&n.id, buf, chars, required) as i32,
        None => {
            crate::process::set_last_error(ERROR_INVALID_PARAMETER);
            0
        }
    }
}

/// Clé `HKLM\SYSTEM\CurrentControlSet\Enum\<instance>\Device Parameters`
/// (`PortName` pour un port), créée à la demande.
pub unsafe extern "win64" fn SetupDiOpenDevRegKey(
    set: usize,
    devinfo: *const u8,
    _scope: u32,
    _profile: u32,
    keytype: u32,
    _access: u32,
) -> usize {
    let Some(n) = node_in_set(set, devinfo) else {
        crate::process::set_last_error(ERROR_INVALID_HANDLE);
        return usize::MAX;
    };
    let key = if keytype == 2 {
        // DIREG_DRV : clé du pilote, sous la classe.
        format!(
            "hklm\\system\\currentcontrolset\\control\\class\\{}\\{:04}",
            guid_text(&n.class()),
            devinst(&n.id)
        )
    } else {
        format!(
            "hklm\\system\\currentcontrolset\\enum\\{}\\device parameters",
            n.id.to_ascii_lowercase()
        )
    };
    let port = match &n.kind {
        Kind::Port { port, .. } => Some(port.number),
        _ => None,
    };
    let ok = crate::registry::write(|d| {
        d.ensure(&key);
        if let Some(p) = port {
            d.set(
                &key,
                "PortName",
                1,
                crate::registry::utf16z(&format!("COM{p}")),
            );
        }
        Ok(())
    });
    match ok.and_then(|_| crate::registry::open(&key)) {
        Ok(h) => h,
        Err(e) => {
            crate::process::set_last_error(e as u32);
            usize::MAX
        }
    }
}

pub(crate) unsafe fn class_guids(name: &str, list: *mut u8, size: u32, required: *mut u32) -> i32 {
    let g = class_by_name(name);
    let count = g.is_some() as u32;
    if !required.is_null() {
        *required = count;
    }
    if let Some(g) = g {
        if list.is_null() || size < 1 {
            crate::process::set_last_error(ERROR_INSUFFICIENT_BUFFER);
            return 0;
        }
        std::ptr::copy_nonoverlapping(g.as_ptr(), list, 16);
    }
    1
}
pub unsafe extern "win64" fn SetupDiClassGuidsFromNameW(
    name: *const u16,
    list: *mut u8,
    size: u32,
    required: *mut u32,
) -> i32 {
    if name.is_null() {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    class_guids(&crate::dlls::wstr(name), list, size, required)
}
pub unsafe extern "win64" fn SetupDiClassGuidsFromNameA(
    name: *const u8,
    list: *mut u8,
    size: u32,
    required: *mut u32,
) -> i32 {
    if name.is_null() {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    class_guids(&crate::dlls::cstr(name), list, size, required)
}

// ============================================================
//  cfgmgr32
// ============================================================

unsafe fn locate(out: *mut u32, id: Option<String>) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let id = match id.filter(|s| !s.is_empty()) {
        None => ROOT.to_string(),
        Some(s) => match nodes().into_iter().find(|n| n.id.eq_ignore_ascii_case(&s)) {
            Some(n) => n.id,
            None => {
                *out = 0;
                return CR_NO_SUCH_DEVNODE;
            }
        },
    };
    *out = devinst(&id);
    CR_SUCCESS
}
pub unsafe extern "win64" fn CM_Locate_DevNodeW(out: *mut u32, id: *const u16, _flags: u32) -> u32 {
    locate(out, (!id.is_null()).then(|| crate::dlls::wstr(id)))
}
pub unsafe extern "win64" fn CM_Locate_DevNodeA(out: *mut u32, id: *const u8, _flags: u32) -> u32 {
    locate(out, (!id.is_null()).then(|| crate::dlls::cstr(id)))
}

pub unsafe extern "win64" fn CM_Get_Parent(out: *mut u32, dn: u32, _flags: u32) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    match node_of(dn).and_then(|n| n.parent) {
        Some(p) => {
            *out = devinst(&p);
            CR_SUCCESS
        }
        None => CR_NO_SUCH_DEVNODE,
    }
}

fn children(id: &str) -> Vec<String> {
    nodes()
        .into_iter()
        .filter(|n| {
            n.parent
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case(id))
        })
        .map(|n| n.id)
        .collect()
}

// --- CM_Get_Device_ID_List(_Size)A/W (Rufus, #604) ---

const CM_GETIDLIST_FILTER_ENUMERATOR: u32 = 0x1;
const CM_GETIDLIST_FILTER_BUSRELATIONS: u32 = 0x20;
const CM_GETIDLIST_FILTER_CLASS: u32 = 0x200;
const CR_INVALID_DATA: u32 = 0x1F;

/// Identifiants retenus par le filtre : tous, ceux d'un énumérateur
/// (« USB », « HID »…), les enfants d'un appareil, ou ceux d'une classe.
/// Les autres filtres (services, relations d'éjection…) ne retiennent rien.
fn device_id_list(filter: Option<&str>, flags: u32) -> Vec<String> {
    let all = nodes();
    let f = filter.unwrap_or("");
    match flags & 0x3FF {
        0 => all.into_iter().map(|n| n.id).collect(),
        CM_GETIDLIST_FILTER_ENUMERATOR => {
            let prefix = format!("{}\\", f.trim_end_matches('\\'));
            all.into_iter()
                .filter(|n| {
                    n.id.len() > prefix.len() && n.id[..prefix.len()].eq_ignore_ascii_case(&prefix)
                })
                .map(|n| n.id)
                .collect()
        }
        CM_GETIDLIST_FILTER_BUSRELATIONS => children(f),
        CM_GETIDLIST_FILTER_CLASS => match parse_guid(f) {
            Some(g) => all
                .into_iter()
                .filter(|n| n.class() == g)
                .map(|n| n.id)
                .collect(),
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Liste double-zéro : chaque identifiant puis un zéro, et un zéro final.
fn id_multi(ids: &[String]) -> String {
    let mut s = String::new();
    for id in ids {
        s.push_str(id);
        s.push('\0');
    }
    s.push('\0');
    s
}

pub unsafe extern "win64" fn CM_Get_Device_ID_List_SizeW(
    out: *mut u32,
    filter: *const u16,
    flags: u32,
) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let f = (!filter.is_null()).then(|| crate::dlls::wstr(filter));
    *out = id_multi(&device_id_list(f.as_deref(), flags))
        .encode_utf16()
        .count() as u32;
    CR_SUCCESS
}

pub unsafe extern "win64" fn CM_Get_Device_ID_List_SizeA(
    out: *mut u32,
    filter: *const u8,
    flags: u32,
) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let f = (!filter.is_null()).then(|| crate::dlls::cstr(filter));
    *out = crate::dlls::encode_ansi(&id_multi(&device_id_list(f.as_deref(), flags))).len() as u32;
    CR_SUCCESS
}

pub unsafe extern "win64" fn CM_Get_Device_ID_ListW(
    filter: *const u16,
    buf: *mut u16,
    len: u32,
    flags: u32,
) -> u32 {
    if buf.is_null() || len == 0 {
        return if buf.is_null() {
            CR_INVALID_POINTER
        } else {
            CR_INVALID_DATA
        };
    }
    let f = (!filter.is_null()).then(|| crate::dlls::wstr(filter));
    let w: Vec<u16> = id_multi(&device_id_list(f.as_deref(), flags))
        .encode_utf16()
        .collect();
    if w.len() > len as usize {
        return CR_BUFFER_SMALL;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), buf, w.len());
    CR_SUCCESS
}

pub unsafe extern "win64" fn CM_Get_Device_ID_ListA(
    filter: *const u8,
    buf: *mut u8,
    len: u32,
    flags: u32,
) -> u32 {
    if buf.is_null() || len == 0 {
        return if buf.is_null() {
            CR_INVALID_POINTER
        } else {
            CR_INVALID_DATA
        };
    }
    let f = (!filter.is_null()).then(|| crate::dlls::cstr(filter));
    let a = crate::dlls::encode_ansi(&id_multi(&device_id_list(f.as_deref(), flags)));
    if a.len() > len as usize {
        return CR_BUFFER_SMALL;
    }
    std::ptr::copy_nonoverlapping(a.as_ptr(), buf, a.len());
    CR_SUCCESS
}

pub unsafe extern "win64" fn CM_Get_Child(out: *mut u32, dn: u32, _flags: u32) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let Some(n) = node_of(dn) else {
        return CR_NO_SUCH_DEVNODE;
    };
    match children(&n.id).first() {
        Some(c) => {
            *out = devinst(c);
            CR_SUCCESS
        }
        None => CR_NO_SUCH_DEVNODE,
    }
}

pub unsafe extern "win64" fn CM_Get_Sibling(out: *mut u32, dn: u32, _flags: u32) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let Some(n) = node_of(dn) else {
        return CR_NO_SUCH_DEVNODE;
    };
    let Some(parent) = n.parent else {
        return CR_NO_SUCH_DEVNODE;
    };
    let kids = children(&parent);
    let next = kids
        .iter()
        .position(|k| k.eq_ignore_ascii_case(&n.id))
        .and_then(|i| kids.get(i + 1));
    match next {
        Some(s) => {
            *out = devinst(s);
            CR_SUCCESS
        }
        None => CR_NO_SUCH_DEVNODE,
    }
}

pub unsafe extern "win64" fn CM_Get_Device_IDW(
    dn: u32,
    buf: *mut u16,
    chars: u32,
    _flags: u32,
) -> u32 {
    let Some(n) = node_of(dn) else {
        return CR_NO_SUCH_DEVNODE;
    };
    if buf.is_null() {
        return CR_INVALID_POINTER;
    }
    if put_wide(&n.id, buf, chars, std::ptr::null_mut()) {
        CR_SUCCESS
    } else {
        CR_BUFFER_SMALL
    }
}
pub unsafe extern "win64" fn CM_Get_Device_IDA(
    dn: u32,
    buf: *mut u8,
    chars: u32,
    _flags: u32,
) -> u32 {
    let Some(n) = node_of(dn) else {
        return CR_NO_SUCH_DEVNODE;
    };
    if buf.is_null() {
        return CR_INVALID_POINTER;
    }
    if put_ansi(&n.id, buf, chars, std::ptr::null_mut()) {
        CR_SUCCESS
    } else {
        CR_BUFFER_SMALL
    }
}
/// Longueur de l'identifiant, sans le zéro final.
pub unsafe extern "win64" fn CM_Get_Device_ID_Size(out: *mut u32, dn: u32, _flags: u32) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    match node_of(dn) {
        Some(n) => {
            *out = n.id.encode_utf16().count() as u32;
            CR_SUCCESS
        }
        None => CR_NO_SUCH_DEVNODE,
    }
}

/// DN_DRIVER_LOADED | DN_STARTED | DN_DISABLEABLE | DN_NT_ENUMERATOR | DN_NT_DRIVER.
pub unsafe extern "win64" fn CM_Get_DevNode_Status(
    status: *mut u32,
    problem: *mut u32,
    dn: u32,
    _flags: u32,
) -> u32 {
    if status.is_null() || problem.is_null() {
        return CR_INVALID_POINTER;
    }
    if node_of(dn).is_none() {
        return CR_NO_SUCH_DEVNODE;
    }
    *status = 0x0180_200A;
    *problem = 0;
    CR_SUCCESS
}

/// `CM_DRP_*` = `SPDRP_*` + 1.
pub unsafe extern "win64" fn CM_Get_DevNode_Registry_PropertyW(
    dn: u32,
    prop: u32,
    kind: *mut u32,
    buf: *mut u8,
    len: *mut u32,
    _flags: u32,
) -> u32 {
    let Some(n) = node_of(dn) else {
        return CR_NO_SUCH_DEVNODE;
    };
    if len.is_null() {
        return CR_INVALID_POINTER;
    }
    let Some((t, value)) = prop.checked_sub(1).and_then(|p| n.property(p)) else {
        return CR_NO_SUCH_VALUE;
    };
    let bytes = value.len() as u32 * 2;
    if !kind.is_null() {
        *kind = t;
    }
    let room = *len;
    *len = bytes;
    if buf.is_null() || room < bytes {
        return CR_BUFFER_SMALL;
    }
    std::ptr::copy_nonoverlapping(value.as_ptr() as *const u8, buf, bytes as usize);
    CR_SUCCESS
}

/// Toutes les interfaces présentes : (classe d'interface, chemin), pour les
/// avis de branchement (`devnotify`).
pub fn interface_paths() -> Vec<([u8; 16], String)> {
    nodes()
        .iter()
        .filter_map(|n| Some((n.interface()?, n.interface_path()?)))
        .collect()
}

/// MULTI_SZ des chemins d'interface d'une classe d'interface.
fn interface_list(guid: [u8; 16], device: Option<&str>) -> Vec<u16> {
    let mut out: Vec<u16> = nodes()
        .iter()
        .filter(|n| n.interface() == Some(guid))
        .filter(|n| device.is_none_or(|d| d.is_empty() || n.id.eq_ignore_ascii_case(d)))
        .filter_map(|n| n.interface_path())
        .flat_map(|p| wide(&p))
        .collect();
    out.push(0);
    out
}
unsafe fn read_guid(g: *const u8) -> Option<[u8; 16]> {
    (!g.is_null()).then(|| std::ptr::read_unaligned(g as *const [u8; 16]))
}
pub unsafe extern "win64" fn CM_Get_Device_Interface_List_SizeW(
    out: *mut u32,
    guid: *const u8,
    device: *const u16,
    _flags: u32,
) -> u32 {
    let (Some(g), false) = (read_guid(guid), out.is_null()) else {
        return CR_INVALID_POINTER;
    };
    let dev = (!device.is_null()).then(|| crate::dlls::wstr(device));
    *out = interface_list(g, dev.as_deref()).len() as u32;
    CR_SUCCESS
}
pub unsafe extern "win64" fn CM_Get_Device_Interface_ListW(
    guid: *const u8,
    device: *const u16,
    buf: *mut u16,
    chars: u32,
    _flags: u32,
) -> u32 {
    let (Some(g), false) = (read_guid(guid), buf.is_null()) else {
        return CR_INVALID_POINTER;
    };
    let dev = (!device.is_null()).then(|| crate::dlls::wstr(device));
    let list = interface_list(g, dev.as_deref());
    if (chars as usize) < list.len() {
        return CR_BUFFER_SMALL;
    }
    std::ptr::copy_nonoverlapping(list.as_ptr(), buf, list.len());
    CR_SUCCESS
}

// ============================================================
//  Propriétés unifiées (DEVPROPKEY) : hidapi, SDL, logiciels de matériel
// ============================================================

/// {A45C254E-DF1C-4EFD-8020-67D146A850E0} : propriétés générales d'appareil.
const DEVPKEY_DEVICE: [u8; 16] = guid(
    0xA45C254E,
    0xDF1C,
    0x4EFD,
    [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
);
/// {78C34FC8-104A-4ACA-9EA4-524D52996E57}, pid 256 : DEVPKEY_Device_InstanceId.
const DEVPKEY_INSTANCE: [u8; 16] = guid(
    0x78C34FC8,
    0x104A,
    0x4ACA,
    [0x9E, 0xA4, 0x52, 0x4D, 0x52, 0x99, 0x6E, 0x57],
);
/// {4340A6C5-93FA-4706-972C-7B648008A5A7} : relations (Parent 8, Children 9).
const DEVPKEY_RELATIONS: [u8; 16] = guid(
    0x4340A6C5,
    0x93FA,
    0x4706,
    [0x97, 0x2C, 0x7B, 0x64, 0x80, 0x08, 0xA5, 0xA7],
);
const DEVPROP_TYPE_GUID: u32 = 0x0D;
const DEVPROP_TYPE_STRING: u32 = 0x12;
const DEVPROP_TYPE_STRING_LIST: u32 = 0x2012;

fn bytes16(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|c| c.to_le_bytes()).collect()
}

/// Valeur d'une propriété DEVPROPKEY : (DEVPROPTYPE, octets).
pub fn devprop(n: &Node, key: &[u8; 16], pid: u32) -> Option<(u32, Vec<u8>)> {
    let reg = |spdrp: u32| {
        n.property(spdrp).map(|(t, v)| {
            let kind = if t == 7 {
                DEVPROP_TYPE_STRING_LIST
            } else {
                DEVPROP_TYPE_STRING
            };
            (kind, bytes16(&v))
        })
    };
    if key == &DEVPKEY_INSTANCE && pid == 256 {
        return Some((DEVPROP_TYPE_STRING, bytes16(&wide(&n.id))));
    }
    if key == &DEVPKEY_RELATIONS && pid == 8 {
        let parent = n.parent.clone()?;
        return Some((DEVPROP_TYPE_STRING, bytes16(&wide(&parent))));
    }
    if key != &DEVPKEY_DEVICE {
        return None;
    }
    match pid {
        2 => reg(0), // DeviceDesc
        3 => reg(1), // HardwareIds
        4 => reg(2), // CompatibleIds
        6 => reg(4), // Service
        9 => reg(7), // Class
        10 => Some((DEVPROP_TYPE_GUID, n.class().to_vec())),
        13 => reg(0xB),  // Manufacturer
        14 => reg(0xC),  // FriendlyName
        15 => reg(0xE),  // LocationInfo
        24 => reg(0x16), // EnumeratorName
        _ => None,
    }
}

unsafe fn put_devprop(
    value: Option<(u32, Vec<u8>)>,
    kind: *mut u32,
    buf: *mut u8,
    len: *mut u32,
) -> u32 {
    let Some((t, v)) = value else {
        return CR_NO_SUCH_VALUE;
    };
    if len.is_null() || kind.is_null() {
        return CR_INVALID_POINTER;
    }
    *kind = t;
    let room = *len as usize;
    *len = v.len() as u32;
    if buf.is_null() || room < v.len() {
        return CR_BUFFER_SMALL;
    }
    std::ptr::copy_nonoverlapping(v.as_ptr(), buf, v.len());
    CR_SUCCESS
}

unsafe fn read_key(key: *const u8) -> Option<([u8; 16], u32)> {
    let g = read_guid(key)?;
    Some((g, (key.add(16) as *const u32).read_unaligned()))
}

pub unsafe extern "win64" fn CM_Get_DevNode_PropertyW(
    dn: u32,
    key: *const u8,
    kind: *mut u32,
    buf: *mut u8,
    len: *mut u32,
    _flags: u32,
) -> u32 {
    let Some(n) = node_of(dn) else {
        return CR_NO_SUCH_DEVNODE;
    };
    let Some((g, pid)) = read_key(key) else {
        return CR_INVALID_POINTER;
    };
    put_devprop(devprop(&n, &g, pid), kind, buf, len)
}

/// Nœud qui porte un chemin d'interface.
fn node_of_interface(path: &str) -> Option<Node> {
    let lower = path.to_ascii_lowercase().replace("\\\\.\\", "\\\\?\\");
    nodes().into_iter().find(|n| {
        n.interface_path()
            .is_some_and(|p| p.eq_ignore_ascii_case(&lower))
    })
}

/// Propriétés d'une interface : celles de son appareil (hidapi y lit
/// DEVPKEY_Device_InstanceId).
pub unsafe extern "win64" fn CM_Get_Device_Interface_PropertyW(
    path: *const u16,
    key: *const u8,
    kind: *mut u32,
    buf: *mut u8,
    len: *mut u32,
    _flags: u32,
) -> u32 {
    if path.is_null() {
        return CR_INVALID_POINTER;
    }
    let Some(n) = node_of_interface(&crate::dlls::wstr(path)) else {
        return 0x33; // CR_NO_SUCH_DEVICE_INTERFACE
    };
    let Some((g, pid)) = read_key(key) else {
        return CR_INVALID_POINTER;
    };
    put_devprop(devprop(&n, &g, pid), kind, buf, len)
}

pub unsafe extern "win64" fn SetupDiGetDevicePropertyW(
    set: usize,
    devinfo: *const u8,
    key: *const u8,
    kind: *mut u32,
    buf: *mut u8,
    size: u32,
    required: *mut u32,
    _flags: u32,
) -> i32 {
    let Some(n) = node_in_set(set, devinfo) else {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    };
    let Some((g, pid)) = read_key(key) else {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    };
    let mut len = size;
    let mut t = 0u32;
    let r = put_devprop(devprop(&n, &g, pid), &mut t, buf, &mut len);
    if !kind.is_null() {
        *kind = t;
    }
    if !required.is_null() {
        *required = len;
    }
    match r {
        CR_SUCCESS => 1,
        CR_BUFFER_SMALL => {
            crate::process::set_last_error(ERROR_INSUFFICIENT_BUFFER);
            0
        }
        _ => {
            crate::process::set_last_error(0xE000_0225); // ERROR_NOT_FOUND
            0
        }
    }
}

/// Ajoute à un ensemble l'interface désignée par son chemin.
pub unsafe extern "win64" fn SetupDiOpenDeviceInterfaceW(
    set: usize,
    path: *const u16,
    _flags: u32,
    data: *mut u8,
) -> i32 {
    if path.is_null() {
        crate::process::set_last_error(ERROR_INVALID_PARAMETER);
        return 0;
    }
    let Some(n) = node_of_interface(&crate::dlls::wstr(path)) else {
        crate::process::set_last_error(0xE000_0206); // ERROR_NO_SUCH_DEVICE_INTERFACE
        return 0;
    };
    let index = {
        let mut sets = crate::dlls::lock(&SETS);
        let Some((_, list)) = sets.iter_mut().find(|(h, _)| *h == set) else {
            crate::process::set_last_error(ERROR_INVALID_PARAMETER);
            return 0;
        };
        match list.iter().position(|x| x.id.eq_ignore_ascii_case(&n.id)) {
            Some(i) => i,
            None => {
                list.push(n.clone());
                list.len() - 1
            }
        }
    };
    if !data.is_null() {
        let g = n.interface().unwrap_or_default();
        std::ptr::copy_nonoverlapping(g.as_ptr(), data.add(4), 16);
        (data.add(20) as *mut u32).write_unaligned(1); // SPINT_ACTIVE
        write_reserved(data, index);
    }
    1
}

// ---- Variantes _Ex et configurations logiques (#1625) --------------------
//
// Winlux ne gère que la machine locale : CM_Connect_MachineW rend une
// poignée locale pour un nom vide ou local, CR_REMOTE_COMM_FAILURE sinon.
// Aucun appareil n'a de configuration logique de ressources (ports, IRQ)
// exposée : CM_Get_First_Log_Conf répond CR_NO_MORE_LOG_CONF.

const CR_INVALID_FLAG: u32 = 0x04;
const CR_INVALID_RES_DES: u32 = 0x06;
const CR_INVALID_LOG_CONF: u32 = 0x07;
const CR_NO_MORE_LOG_CONF: u32 = 0x0E;
const CR_REMOTE_COMM_FAILURE: u32 = 0x30;
/// Poignée de la machine locale rendue par CM_Connect_Machine.
const LOCAL_MACHINE: usize = 0x10CA_1000;

fn is_local_machine(name: &str) -> bool {
    let n = name.trim_start_matches('\\');
    if n.is_empty() || n == "." || n.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    n.eq_ignore_ascii_case(host.trim())
}

pub unsafe extern "win64" fn CM_Connect_MachineW(name: *const u16, out: *mut usize) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let local = name.is_null() || is_local_machine(&crate::dlls::wstr(name));
    if !local {
        *out = 0;
        return CR_REMOTE_COMM_FAILURE;
    }
    *out = LOCAL_MACHINE;
    CR_SUCCESS
}
pub unsafe extern "win64" fn CM_Connect_MachineA(name: *const u8, out: *mut usize) -> u32 {
    if out.is_null() {
        return CR_INVALID_POINTER;
    }
    let local = name.is_null() || is_local_machine(&crate::dlls::cstr(name));
    if !local {
        *out = 0;
        return CR_REMOTE_COMM_FAILURE;
    }
    *out = LOCAL_MACHINE;
    CR_SUCCESS
}
pub extern "win64" fn CM_Disconnect_Machine(_machine: usize) -> u32 {
    CR_SUCCESS
}
pub unsafe extern "win64" fn CM_Locate_DevNode_ExW(
    out: *mut u32,
    id: *const u16,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Locate_DevNodeW(out, id, flags)
}
pub unsafe extern "win64" fn CM_Locate_DevNode_ExA(
    out: *mut u32,
    id: *const u8,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Locate_DevNodeA(out, id, flags)
}
pub unsafe extern "win64" fn CM_Get_Device_ID_ExW(
    dn: u32,
    buf: *mut u16,
    chars: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Device_IDW(dn, buf, chars, flags)
}
pub unsafe extern "win64" fn CM_Get_Device_ID_ExA(
    dn: u32,
    buf: *mut u8,
    chars: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Device_IDA(dn, buf, chars, flags)
}
pub unsafe extern "win64" fn CM_Get_Device_ID_Size_Ex(
    out: *mut u32,
    dn: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Device_ID_Size(out, dn, flags)
}
pub unsafe extern "win64" fn CM_Get_DevNode_Status_Ex(
    status: *mut u32,
    problem: *mut u32,
    dn: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_DevNode_Status(status, problem, dn, flags)
}
pub unsafe extern "win64" fn CM_Get_Parent_Ex(
    out: *mut u32,
    dn: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Parent(out, dn, flags)
}
pub unsafe extern "win64" fn CM_Get_Child_Ex(out: *mut u32, dn: u32, flags: u32, _m: usize) -> u32 {
    CM_Get_Child(out, dn, flags)
}
pub unsafe extern "win64" fn CM_Get_Sibling_Ex(
    out: *mut u32,
    dn: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Sibling(out, dn, flags)
}
/// Réénumération : l'arbre est relu à chaque appel, rien à faire.
pub extern "win64" fn CM_Reenumerate_DevNode(dn: u32, _flags: u32) -> u32 {
    if node_of(dn).is_some() {
        CR_SUCCESS
    } else {
        CR_NO_SUCH_DEVNODE
    }
}
pub extern "win64" fn CM_Reenumerate_DevNode_Ex(dn: u32, flags: u32, _m: usize) -> u32 {
    CM_Reenumerate_DevNode(dn, flags)
}
pub unsafe extern "win64" fn CM_Get_First_Log_Conf(out: *mut usize, dn: u32, flags: u32) -> u32 {
    if flags > 6 {
        return CR_INVALID_FLAG;
    }
    if !out.is_null() {
        *out = 0;
    }
    if node_of(dn).is_none() {
        return CR_NO_SUCH_DEVNODE;
    }
    CR_NO_MORE_LOG_CONF
}
pub unsafe extern "win64" fn CM_Get_First_Log_Conf_Ex(
    out: *mut usize,
    dn: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_First_Log_Conf(out, dn, flags)
}
pub unsafe extern "win64" fn CM_Get_Next_Log_Conf(out: *mut usize, _lc: usize, _flags: u32) -> u32 {
    if !out.is_null() {
        *out = 0;
    }
    CR_INVALID_LOG_CONF
}
pub unsafe extern "win64" fn CM_Get_Next_Log_Conf_Ex(
    out: *mut usize,
    lc: usize,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Next_Log_Conf(out, lc, flags)
}
/// Aucune configuration logique n'est jamais rendue : toute poignée est invalide.
pub unsafe extern "win64" fn CM_Get_Next_Res_Des(
    out: *mut usize,
    _rd: usize,
    _for_resource: u32,
    resource_id: *mut u32,
    _flags: u32,
) -> u32 {
    if !out.is_null() {
        *out = 0;
    }
    if !resource_id.is_null() {
        *resource_id = 0;
    }
    CR_INVALID_LOG_CONF
}
pub unsafe extern "win64" fn CM_Get_Next_Res_Des_Ex(
    out: *mut usize,
    rd: usize,
    for_resource: u32,
    resource_id: *mut u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Next_Res_Des(out, rd, for_resource, resource_id, flags)
}
pub extern "win64" fn CM_Get_Res_Des_Data(
    _rd: usize,
    _buf: *mut u8,
    _len: u32,
    _flags: u32,
) -> u32 {
    CR_INVALID_RES_DES
}
pub extern "win64" fn CM_Get_Res_Des_Data_Ex(
    rd: usize,
    buf: *mut u8,
    len: u32,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Res_Des_Data(rd, buf, len, flags)
}
pub unsafe extern "win64" fn CM_Get_Res_Des_Data_Size(
    size: *mut u32,
    _rd: usize,
    _flags: u32,
) -> u32 {
    if size.is_null() {
        return CR_INVALID_POINTER;
    }
    *size = 0;
    CR_INVALID_RES_DES
}
pub unsafe extern "win64" fn CM_Get_Res_Des_Data_Size_Ex(
    size: *mut u32,
    rd: usize,
    flags: u32,
    _m: usize,
) -> u32 {
    CM_Get_Res_Des_Data_Size(size, rd, flags)
}
pub extern "win64" fn CM_Free_Log_Conf_Handle(lc: usize) -> u32 {
    if lc == 0 {
        CR_INVALID_LOG_CONF
    } else {
        CR_SUCCESS
    }
}
pub extern "win64" fn CM_Free_Res_Des_Handle(rd: usize) -> u32 {
    if rd == 0 {
        CR_INVALID_RES_DES
    } else {
        CR_SUCCESS
    }
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "CM_Get_DevNode_PropertyW" => fn CM_Get_DevNode_PropertyW,
        "CM_Get_Device_Interface_PropertyW" => fn CM_Get_Device_Interface_PropertyW,
        "SetupDiGetDevicePropertyW" => fn SetupDiGetDevicePropertyW,
        "SetupDiOpenDeviceInterfaceW" => fn SetupDiOpenDeviceInterfaceW,
        "SetupDiGetDeviceInstanceIdW" => fn SetupDiGetDeviceInstanceIdW,
        "SetupDiGetDeviceInstanceIdA" => fn SetupDiGetDeviceInstanceIdA,
        "SetupDiOpenDevRegKey" => fn SetupDiOpenDevRegKey,
        "SetupDiClassGuidsFromNameW" => fn SetupDiClassGuidsFromNameW,
        "SetupDiClassGuidsFromNameA" => fn SetupDiClassGuidsFromNameA,
        "CM_Locate_DevNodeW" => fn CM_Locate_DevNodeW,
        "CM_Locate_DevNodeA" => fn CM_Locate_DevNodeA,
        "CM_Get_Parent" => fn CM_Get_Parent,
        "CM_Get_Child" => fn CM_Get_Child,
        "CM_Get_Sibling" => fn CM_Get_Sibling,
        "CM_Get_Device_IDW" => fn CM_Get_Device_IDW,
        "CM_Get_Device_IDA" => fn CM_Get_Device_IDA,
        "CM_Get_Device_ID_Size" => fn CM_Get_Device_ID_Size,
        "CM_Get_Device_ID_List_SizeW" => fn CM_Get_Device_ID_List_SizeW,
        "CM_Get_Device_ID_List_SizeA" => fn CM_Get_Device_ID_List_SizeA,
        "CM_Get_Device_ID_ListW" => fn CM_Get_Device_ID_ListW,
        "CM_Get_Device_ID_ListA" => fn CM_Get_Device_ID_ListA,
        "CM_Get_DevNode_Status" => fn CM_Get_DevNode_Status,
        "CM_Get_DevNode_Registry_PropertyW" => fn CM_Get_DevNode_Registry_PropertyW,
        "CM_Get_Device_Interface_List_SizeW" => fn CM_Get_Device_Interface_List_SizeW,
        "CM_Get_Device_Interface_ListW" => fn CM_Get_Device_Interface_ListW,
        "CM_Connect_MachineW" => fn CM_Connect_MachineW,
        "CM_Connect_MachineA" => fn CM_Connect_MachineA,
        "CM_Disconnect_Machine" => fn CM_Disconnect_Machine,
        "CM_Locate_DevNode_ExW" => fn CM_Locate_DevNode_ExW,
        "CM_Locate_DevNode_ExA" => fn CM_Locate_DevNode_ExA,
        "CM_Get_Device_ID_ExW" => fn CM_Get_Device_ID_ExW,
        "CM_Get_Device_ID_ExA" => fn CM_Get_Device_ID_ExA,
        "CM_Get_Device_ID_Size_Ex" => fn CM_Get_Device_ID_Size_Ex,
        "CM_Get_DevNode_Status_Ex" => fn CM_Get_DevNode_Status_Ex,
        "CM_Get_Parent_Ex" => fn CM_Get_Parent_Ex,
        "CM_Get_Child_Ex" => fn CM_Get_Child_Ex,
        "CM_Get_Sibling_Ex" => fn CM_Get_Sibling_Ex,
        "CM_Reenumerate_DevNode" => fn CM_Reenumerate_DevNode,
        "CM_Reenumerate_DevNode_Ex" => fn CM_Reenumerate_DevNode_Ex,
        "CM_Get_First_Log_Conf" => fn CM_Get_First_Log_Conf,
        "CM_Get_First_Log_Conf_Ex" => fn CM_Get_First_Log_Conf_Ex,
        "CM_Get_Next_Log_Conf" => fn CM_Get_Next_Log_Conf,
        "CM_Get_Next_Log_Conf_Ex" => fn CM_Get_Next_Log_Conf_Ex,
        "CM_Get_Next_Res_Des" => fn CM_Get_Next_Res_Des,
        "CM_Get_Next_Res_Des_Ex" => fn CM_Get_Next_Res_Des_Ex,
        "CM_Get_Res_Des_Data" => fn CM_Get_Res_Des_Data,
        "CM_Get_Res_Des_Data_Ex" => fn CM_Get_Res_Des_Data_Ex,
        "CM_Get_Res_Des_Data_Size" => fn CM_Get_Res_Des_Data_Size,
        "CM_Get_Res_Des_Data_Size_Ex" => fn CM_Get_Res_Des_Data_Size_Ex,
        "CM_Free_Log_Conf_Handle" => fn CM_Free_Log_Conf_Handle,
        "CM_Free_Res_Des_Handle" => fn CM_Free_Res_Des_Handle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #604 : la liste des identifiants, sa taille, et un filtre qui ne
    /// retient rien (liste vide : un seul zéro).
    #[test]
    fn liste_des_identifiants_d_appareils() {
        unsafe {
            let mut n = 0u32;
            assert_eq!(
                CM_Get_Device_ID_List_SizeA(&mut n, std::ptr::null(), 0),
                CR_SUCCESS
            );
            let mut buf = vec![0xFFu8; n as usize];
            assert_eq!(
                CM_Get_Device_ID_ListA(std::ptr::null(), buf.as_mut_ptr(), n, 0),
                CR_SUCCESS
            );
            assert!(buf.starts_with(ROOT.as_bytes()));
            assert_eq!(&buf[buf.len() - 2..], [0, 0]);
            // Filtre par service : rien.
            let svc = b"USBSTOR\0";
            assert_eq!(
                CM_Get_Device_ID_List_SizeA(&mut n, svc.as_ptr(), 2),
                CR_SUCCESS
            );
            assert_eq!(n, 1);
            let mut one = [0xFFu8; 1];
            assert_eq!(
                CM_Get_Device_ID_ListA(svc.as_ptr(), one.as_mut_ptr(), 1, 2),
                CR_SUCCESS
            );
            assert_eq!(one, [0]);
            let w: Vec<u16> = "USBSTOR".encode_utf16().chain([0]).collect();
            assert_eq!(
                CM_Get_Device_ID_List_SizeW(&mut n, w.as_ptr(), 2),
                CR_SUCCESS
            );
            assert_eq!(n, 1);
            let mut small = [0u8; 1];
            assert_eq!(
                CM_Get_Device_ID_ListA(std::ptr::null(), small.as_mut_ptr(), 1, 0),
                CR_BUFFER_SMALL
            );
        }
        let ex = exports();
        for f in [
            "CM_Get_Device_ID_ListA",
            "CM_Get_Device_ID_List_SizeA",
            "CM_Get_Device_ID_ListW",
            "CM_Get_Device_ID_List_SizeW",
        ] {
            assert!(ex.contains_key(f), "{f}");
        }
    }

    #[test]
    fn guid_de_classe_aller_retour() {
        // GUID_DEVCLASS_HIDCLASS, lu et réécrit au registre d'un appareil racine (#1605).
        let g = parse_guid("{745a17a0-74d3-11d0-b6fe-00a0c90f57da}").unwrap();
        assert_eq!(&g[..4], &[0xa0, 0x17, 0x5a, 0x74]);
        assert_eq!(
            guid_text(&g).to_ascii_lowercase(),
            "{745a17a0-74d3-11d0-b6fe-00a0c90f57da}"
        );
        assert_eq!(parse_guid("{745a17a0}"), None);
    }

    #[test]
    fn classe_processor_depuis_cpuinfo() {
        let text = "processor\t: 0\nvendor_id\t: GenuineIntel\nmodel name\t: Intel(R) Core(TM)  i7-1165G7 @ 2.80GHz\n\n\
                    processor\t: 1\nvendor_id\t: GenuineIntel\nmodel name\t: Intel(R) Core(TM)  i7-1165G7 @ 2.80GHz\n";
        let cpus = parse_cpuinfo(text);
        assert_eq!(cpus.len(), 2);
        assert_eq!(cpus[1].index, 1);
        assert_eq!(cpus[0].name, "Intel(R) Core(TM) i7-1165G7 @ 2.80GHz");
        assert_eq!(
            guid_text(&PROCESSOR_CLASS).to_ascii_lowercase(),
            "{50127dc3-0f36-415e-a6cc-4cb3be910b65}"
        );
        // ARM sans « model name » : nom générique.
        assert_eq!(
            parse_cpuinfo("processor : 0\nCPU implementer : 0x41\n")[0].name,
            "Processeur"
        );

        // Nœud Processor : nom lisible, classe et fabricant.
        let node = Node {
            id: "ACPI\\ACPI0007\\0".into(),
            parent: Some(ROOT.into()),
            kind: Kind::Processor(cpus[0].clone()),
        };
        let name = node.property(0xC).unwrap().1;
        assert_eq!(
            String::from_utf16_lossy(&name[..name.len() - 1]),
            cpus[0].name
        );
        assert_eq!(node.property(7).unwrap().1, wide("Processor"));
        assert_eq!(node.property(0xB).unwrap().1, wide("Intel"));
        assert_eq!(node.class(), PROCESSOR_CLASS);
        // Classe Processor : un appareil par processeur logique de la machine
        // (sans variable d'environnement : les tests tournent en parallèle).
        let expected = std::fs::read_to_string("/proc/cpuinfo")
            .map(|t| parse_cpuinfo(&t).len())
            .unwrap_or(0);
        let set = get_class_devs(Some(PROCESSOR_CLASS), None, 0x2).expect("ensemble");
        assert_eq!(set_nodes(set).unwrap().len(), expected);
        destroy(set);
        // Classe sans appareil : ensemble vide, pas INVALID_HANDLE_VALUE.
        let unknown = guid(
            0x4D36E968,
            0xE325,
            0x11CE,
            [0xBF, 0xC1, 0x08, 0x00, 0x2B, 0xE1, 0x03, 0x18],
        );
        let set = get_class_devs(Some(unknown), None, 0x2).expect("ensemble vide");
        assert!(set_nodes(set).unwrap().is_empty());
        destroy(set);
        assert!(get_class_devs(None, None, 0x2).is_none());
    }

    #[test]
    fn guids_au_format_windows() {
        assert_eq!(
            guid_text(&PORTS_CLASS),
            "{4d36e978-e325-11ce-bfc1-08002be10318}"
        );
        assert_eq!(
            guid_text(&COMPORT_INTERFACE),
            "{86e0d1e0-8089-11d0-9ce4-08003e301f73}"
        );
        assert_eq!(
            guid_text(&HID_GUID),
            "{4d1e55b2-f16f-11cf-88cb-001111000030}"
        );
    }

    #[test]
    fn port_usb_et_son_parent() {
        let usb = Usb {
            vendor: 0x2341,
            product: 0x0043,
            serial: "SN123".into(),
            name: "Arduino Uno".into(),
            manufacturer: "Arduino".into(),
            interface: 0,
            sysfs: "/sys/devices/usb1/1-1".into(),
        };
        let n = Node {
            id: "USB\\VID_2341&PID_0043&MI_00\\SN123&0005".into(),
            parent: Some(usb.device_id()),
            kind: Kind::Port {
                port: serial::Port {
                    number: 5,
                    linux: "/dev/ttyACM0".into(),
                    nt: "\\Device\\USBSER000".into(),
                },
                usb: Some(usb.clone()),
            },
        };
        assert_eq!(usb.device_id(), "USB\\VID_2341&PID_0043\\SN123");
        assert_eq!(n.property(0xC).unwrap().1, wide("Arduino Uno (COM5)"));
        assert_eq!(n.property(4).unwrap().1, wide("usbser"));
        assert_eq!(
            n.interface_path().unwrap(),
            "\\\\?\\usb#vid_2341&pid_0043&mi_00#sn123&0005#{86e0d1e0-8089-11d0-9ce4-08003e301f73}"
        );
        let ids = n.property(1).unwrap();
        assert_eq!(ids.0, 7);
        assert_eq!(*ids.1.last().unwrap(), 0);
    }

    #[test]
    fn devinst_stable_et_racine_a_un() {
        assert_eq!(devinst(ROOT), 1);
        let a = devinst("TEST\\DEVNODES\\A");
        assert_eq!(devinst("test\\devnodes\\a"), a);
        assert_ne!(devinst("TEST\\DEVNODES\\B"), a);
    }

    #[test]
    fn sans_numero_de_serie_l_emplacement_sert_d_identite() {
        let u = Usb {
            vendor: 0x1A86,
            product: 0x7523,
            sysfs: "/sys/devices/pci0000:00/usb1/1-2.3".into(),
            ..Default::default()
        };
        assert_eq!(u.device_id(), "USB\\VID_1A86&PID_7523\\5&123&0&0");
    }
}
