//! Nom, numéro de série et système de fichiers d'un volume, pour
//! `GetVolumeInformation` (#1303).
//!
//! Une clé USB FAT32 ou un disque NTFS doivent se présenter à un programme
//! avec leur vrai nom (« CLE_TEST »), leur vrai système de fichiers
//! (« FAT32 », « NTFS »…) et leur numéro de série : certains installeurs
//! refusent un disque qui n'est pas en NTFS, d'autres avertissent qu'un
//! fichier de plus de 4 Go ne tiendra pas sur du FAT32, et le nom s'affiche
//! dans les listes de lecteurs. Les dossiers Linux (C:, Z:) gardent la
//! description Winlux habituelle.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub label: String,
    pub serial: u32,
    pub fs: String,
    pub flags: u32,
}

/// Description par défaut : dossiers Linux, lecteurs réseau, inconnus.
pub fn winlux_default() -> Volume {
    Volume {
        label: "WINLUX".into(),
        serial: 0x5731_4E4C,
        fs: "WINLUXFS".into(),
        flags: 0,
    }
}

const FILE_CASE_SENSITIVE_SEARCH: u32 = 0x1;
const FILE_CASE_PRESERVED_NAMES: u32 = 0x2;
const FILE_UNICODE_ON_DISK: u32 = 0x4;
const FILE_READ_ONLY_VOLUME: u32 = 0x8_0000;

/// Point de montage le plus long qui contient `path`, dans le format de
/// `/proc/self/mountinfo` : (majeur:mineur, type, point de montage, source).
fn mount_of(mountinfo: &str, path: &Path) -> Option<(String, String, PathBuf, String)> {
    let mut best: Option<(String, String, PathBuf, String)> = None;
    for line in mountinfo.lines() {
        let Some((left, right)) = line.split_once(" - ") else {
            continue;
        };
        let l: Vec<&str> = left.split(' ').collect();
        let r: Vec<&str> = right.split(' ').collect();
        if l.len() < 5 || r.len() < 2 {
            continue;
        }
        let point = PathBuf::from(unescape_mount(l[4]));
        if !path.starts_with(&point) {
            continue;
        }
        if best
            .as_ref()
            .is_some_and(|b| b.2.as_os_str().len() > point.as_os_str().len())
        {
            continue;
        }
        best = Some((l[2].to_string(), r[0].to_string(), point, r[1].to_string()));
    }
    best
}

/// mountinfo échappe espace, tabulation, retour et barre oblique inverse en octal.
fn unescape_mount(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0');
            out.push(v);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `ID_FS_LABEL_ENC` de udev : caractères gênants écrits `\xNN`.
fn unescape_udev(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' {
            if let Ok(v) = u8::from_str_radix(&s[i + 2..i + 4], 16) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Propriétés `E:CLE=valeur` de la base udev pour un périphérique bloc.
fn udev_props(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| l.strip_prefix("E:"))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Numéro de série Windows tiré de l'UUID du volume : « ABCD-1234 » en
/// FAT/exFAT, les 8 derniers chiffres hexadécimaux du numéro NTFS.
fn serial_from_uuid(uuid: &str) -> Option<u32> {
    let hex: String = uuid.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() < 8 || hex.len() != uuid.chars().filter(|c| *c != '-').count() {
        return None;
    }
    u32::from_str_radix(&hex[hex.len() - 8..], 16).ok()
}

/// Décrit le volume à partir du type, de l'étiquette et de l'UUID lus
/// (udev, sinon mountinfo). `None` : pas un système de fichiers de Windows.
pub fn describe(
    fstype: &str,
    version: &str,
    label: &str,
    uuid: &str,
    read_only: bool,
) -> Option<Volume> {
    let fs = match fstype {
        "vfat" | "msdos" | "fat" => {
            if version.eq_ignore_ascii_case("FAT12") || version.eq_ignore_ascii_case("FAT16") {
                "FAT"
            } else {
                "FAT32"
            }
        }
        "exfat" => "exFAT",
        "ntfs" | "ntfs3" | "ntfs-3g" => "NTFS",
        "iso9660" => "CDFS",
        "udf" => "UDF",
        _ => return None,
    };
    let mut flags = FILE_CASE_PRESERVED_NAMES | FILE_UNICODE_ON_DISK;
    if fs == "NTFS" {
        flags |= FILE_CASE_SENSITIVE_SEARCH;
    }
    if read_only || fs == "CDFS" {
        flags |= FILE_READ_ONLY_VOLUME;
    }
    let base = winlux_default();
    Some(Volume {
        label: if label.is_empty() {
            String::new()
        } else {
            label.to_string()
        },
        serial: serial_from_uuid(uuid).unwrap_or(base.serial),
        fs: fs.into(),
        flags,
    })
}

/// Description du volume qui porte `path` (chemin Linux).
pub fn for_path(path: &Path) -> Volume {
    for_path_in(
        path,
        Path::new("/proc/self/mountinfo"),
        Path::new("/run/udev/data"),
    )
}

pub fn for_path_in(path: &Path, mountinfo: &Path, udev: &Path) -> Volume {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let Ok(info) = std::fs::read_to_string(mountinfo) else {
        return winlux_default();
    };
    let Some((devno, mut fstype, _point, _source)) = mount_of(&info, &path) else {
        return winlux_default();
    };
    let props = std::fs::read_to_string(udev.join(format!("b{devno}")))
        .map(|t| udev_props(&t))
        .unwrap_or_default();
    let get = |k: &str| {
        props
            .iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    // ntfs-3g et exfat-fuse se montent en « fuseblk » : udev connaît le vrai type.
    let udev_type = get("ID_FS_TYPE");
    if !udev_type.is_empty() {
        fstype = udev_type;
    }
    let label = {
        let enc = get("ID_FS_LABEL_ENC");
        if enc.is_empty() {
            get("ID_FS_LABEL")
        } else {
            unescape_udev(&enc)
        }
    };
    let read_only = {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap_or_default();
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        unsafe { libc::statvfs(c.as_ptr(), &mut st) == 0 && st.f_flag & libc::ST_RDONLY != 0 }
    };
    describe(
        &fstype,
        &get("ID_FS_VERSION"),
        &label,
        &get("ID_FS_UUID"),
        read_only,
    )
    .unwrap_or_else(winlux_default)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO: &str = "\
22 1 252:1 / / rw,relatime shared:1 - ext4 /dev/vda1 rw
95 22 8:1 / /media/anne/CLE\\040USB rw,nosuid,nodev,relatime shared:50 - vfat /dev/sda1 rw,uid=1000
96 22 8:17 / /media/anne/Donnees rw,relatime shared:51 - fuseblk /dev/sdb1 rw,user_id=0
";

    #[test]
    fn le_montage_le_plus_long_l_emporte_et_les_espaces_sont_decodes() {
        let m = mount_of(MOUNTINFO, Path::new("/media/anne/CLE USB/photos")).unwrap();
        assert_eq!((m.0.as_str(), m.1.as_str()), ("8:1", "vfat"));
        let root = mount_of(MOUNTINFO, Path::new("/home/anne")).unwrap();
        assert_eq!(root.1, "ext4");
    }

    #[test]
    fn cle_fat32_et_disque_ntfs_gardent_leur_identite() {
        let dir = std::env::temp_dir().join(format!("wlx-volinfo-{}", std::process::id()));
        let udev = dir.join("udev");
        let cle = dir.join("media/anne/CLE USB");
        let ntfs = dir.join("media/anne/Donnees");
        std::fs::create_dir_all(&udev).unwrap();
        std::fs::create_dir_all(&cle).unwrap();
        std::fs::create_dir_all(&ntfs).unwrap();
        let info = MOUNTINFO
            .replace(
                "/media/anne/CLE\\040USB",
                &format!("{}/media/anne/CLE\\040USB", dir.display()),
            )
            .replace(
                "/media/anne/Donnees",
                &format!("{}/media/anne/Donnees", dir.display()),
            );
        let mi = dir.join("mountinfo");
        std::fs::write(&mi, info).unwrap();
        std::fs::write(
            udev.join("b8:1"),
            "E:ID_FS_TYPE=vfat\nE:ID_FS_VERSION=FAT32\nE:ID_FS_LABEL=CLE_USB\nE:ID_FS_LABEL_ENC=CLE\\x20USB\nE:ID_FS_UUID=3A1F-0C2E\n",
        )
        .unwrap();
        std::fs::write(
            udev.join("b8:17"),
            "E:ID_FS_TYPE=ntfs\nE:ID_FS_LABEL=Donnees\nE:ID_FS_UUID=01DA2F3C4B5E6A70\n",
        )
        .unwrap();
        let v = for_path_in(&cle, &mi, &udev);
        assert_eq!(v.label, "CLE USB");
        assert_eq!(v.fs, "FAT32");
        assert_eq!(v.serial, 0x3A1F_0C2E);
        let n = for_path_in(&ntfs, &mi, &udev);
        assert_eq!(
            (n.label.as_str(), n.fs.as_str(), n.serial),
            ("Donnees", "NTFS", 0x4B5E_6A70)
        );
        // Un dossier Linux ordinaire garde la description Winlux.
        let home = for_path_in(&dir, &mi, &udev);
        assert_eq!(home, winlux_default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn types_reconnus() {
        assert_eq!(describe("vfat", "FAT16", "", "", false).unwrap().fs, "FAT");
        assert_eq!(
            describe("exfat", "", "X", "64A2-1B3C", false).unwrap().fs,
            "exFAT"
        );
        let cd = describe("iso9660", "", "UBUNTU", "2026-04-23-10-00-00-00", true).unwrap();
        assert_eq!(cd.fs, "CDFS");
        assert_ne!(cd.flags & FILE_READ_ONLY_VOLUME, 0);
        assert!(describe("ext4", "", "", "", false).is_none());
    }
}
