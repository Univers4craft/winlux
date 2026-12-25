//! Éléments du shell (IShellItem, IShellItemArray) pour les programmes x86
//! (#2428, lot A).
//!
//! Description des interfaces de `shobjidl_core.h` (en-têtes publics du SDK
//! Windows ; mêmes déclarations dans mingw-w64, domaine public) pour les
//! mandataires COM de `com.rs`. Sans elles, SHCreateItemFromParsingName et
//! ses voisines rendaient au code x86 l'adresse d'un objet à table win64 :
//! le premier appel de méthode faisait mourir le programme sans un mot
//! (famille de #2409). Les objets eux-mêmes sont ceux de
//! `dlls/filedialog_com.rs`.
//!
//! Conventions : un IBindCtx passé est décrit `In(&IUNKNOWN)`, comme dans
//! `IShellFolder` (com.rs) : le runtime ne s'en sert pas ; un REFGUID (bhid)
//! ou un REFPROPERTYKEY est un pointeur vers des données sans pointeur (`I`) ;
//! SFGAOF*, DWORD*, int* aussi ; une chaîne rendue (LPWSTR*) est `OutPtr`.

use super::com::{Iface, A::*, IUNKNOWN};
use crate::dlls::comobj::{guid, Guid};

const fn iid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    guid(d1, d2, d3, d4)
}

/// IShellItem {43826D1E-E718-42EE-BC55-A1E261C37BFE}.
pub(super) static ISHELLITEM: Iface = Iface {
    name: "IShellItem",
    iid: iid(
        0x4382_6D1E,
        0xE718,
        0x42EE,
        [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        Some(&[In(&IUNKNOWN), I, Iid, OutQ]), // BindToHandler(pbc, bhid, riid, ppv)
        Some(&[Out(&ISHELLITEM)]),            // GetParent
        Some(&[I, OutPtr]),                   // GetDisplayName(sigdn, LPWSTR*)
        Some(&[I, I]),                        // GetAttributes(mask, SFGAOF*)
        Some(&[In(&ISHELLITEM), I, I]),       // Compare(psi, hint, int*)
    ],
};

/// IShellItemArray {B63EA76D-1F85-456F-A19C-48159EFA858B}.
pub(super) static ISHELLITEMARRAY: Iface = Iface {
    name: "IShellItemArray",
    iid: iid(
        0xB63E_A76D,
        0x1F85,
        0x456F,
        [0xA1, 0x9C, 0x48, 0x15, 0x9E, 0xFA, 0x85, 0x8B],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        Some(&[In(&IUNKNOWN), I, Iid, OutQ]), // BindToHandler(pbc, bhid, riid, ppv)
        Some(&[I, Iid, OutQ]),                // GetPropertyStore(flags, riid, ppv)
        Some(&[I, Iid, OutQ]),                // GetPropertyDescriptionList(keyType, riid, ppv)
        Some(&[I, I, I]),                     // GetAttributes(flags, mask, SFGAOF*)
        Some(&[I]),                           // GetCount(DWORD*)
        Some(&[I, Out(&ISHELLITEM)]),         // GetItemAt(index, IShellItem**)
        // EnumItems(IEnumShellItems**) : IEnumShellItems::Next rend un
        // tableau d'interfaces, qu'aucun genre de `A` ne décrit encore ; le
        // runtime répond de toute façon E_NOTIMPL (filedialog_com::array_enum),
        // et le mandataire aussi pour une méthode non décrite.
        None,
    ],
};

/// Toutes les interfaces du shell décrites ici, pour `com::by_iid`.
/// IQueryAssociations {C46CA590-3C3F-11D2-BEE6-0000F805CA57} (shlwapi.h ;
/// #2428, lot E). Objet de `dlls/shell32_releve.rs` (ASSOC_VT 8 = 3 + 5).
pub(super) static IQUERYASSOCIATIONS: Iface = Iface {
    name: "IQueryAssociations",
    iid: iid(
        0xC46C_A590,
        0x3C3F,
        0x11D2,
        [0xBE, 0xE6, 0x00, 0x00, 0xF8, 0x05, 0xCA, 0x57],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        Some(&[I, I, I, I]),         // Init(flags, pszAssoc, hkProgid, hwnd)
        Some(&[I, I, I, I, I]),      // GetString(flags, str, extra, pszOut, pcchOut)
        Some(&[I, I, I, OutPtr]),    // GetKey(flags, key, extra, HKEY*)
        Some(&[I, I, I, I, I]),      // GetData(flags, data, extra, pvOut, pcbOut)
        Some(&[I, I, I, Iid, OutQ]), // GetEnum(flags, assocenum, extra, riid, ppv)
    ],
};

/// IServiceProvider {6D5140C1-7436-11CE-8034-00AA006009FA} (servprov.h ;
/// #2428, lot E). IUnknown_QueryService le demande à un objet x86.
pub(super) static ISERVICEPROVIDER: Iface = Iface {
    name: "IServiceProvider",
    iid: iid(
        0x6D51_40C1,
        0x7436,
        0x11CE,
        [0x80, 0x34, 0x00, 0xAA, 0x00, 0x60, 0x09, 0xFA],
    ),
    parent: Some(&IUNKNOWN),
    methods: &[
        Some(&[I, Iid, OutQ]), // QueryService(guidService, riid, ppv)
    ],
};

/// ITaskbarList {56FDF342-FD6D-11D0-958A-006097C9A090} et ses dérivées
/// 2, 3 et 4 (shobjidl_core.h, #2973) : bouton d'un programme dans la barre
/// des tâches (`dlls/taskbarlist_com.rs`, une table de 22 entrées pour les
/// quatre). HWND, HICON, HIMAGELIST, TBPFLAG, STPFLAG et BOOL sont `I`.
/// SetProgressValue prend deux ULONGLONG : deux cases de 8 octets (`Q`).
/// LPTHUMBBUTTON (HICON de la taille d'un pointeur), LPCWSTR et RECT*
/// passent tels quels : le runtime les accepte sans les lire.
pub(super) static ITASKBARLIST: Iface = Iface {
    name: "ITaskbarList",
    iid: crate::dlls::taskbarlist_com::IID_ITASKBAR_LIST,
    parent: Some(&IUNKNOWN),
    methods: &[
        Some(&[]),  // HrInit
        Some(&[I]), // AddTab(hwnd)
        Some(&[I]), // DeleteTab(hwnd)
        Some(&[I]), // ActivateTab(hwnd)
        Some(&[I]), // SetActiveAlt(hwnd)
    ],
};

pub(super) static ITASKBARLIST2: Iface = Iface {
    name: "ITaskbarList2",
    iid: crate::dlls::taskbarlist_com::IID_ITASKBAR_LIST2,
    parent: Some(&ITASKBARLIST),
    methods: &[
        Some(&[I, I]), // MarkFullscreenWindow(hwnd, fFullscreen)
    ],
};

pub(super) static ITASKBARLIST3: Iface = Iface {
    name: "ITaskbarList3",
    iid: crate::dlls::taskbarlist_com::IID_ITASKBAR_LIST3,
    parent: Some(&ITASKBARLIST2),
    methods: &[
        Some(&[I, Q, Q]), // SetProgressValue(hwnd, ullCompleted, ullTotal)
        Some(&[I, I]),    // SetProgressState(hwnd, tbpFlags)
        Some(&[I, I]),    // RegisterTab(hwndTab, hwndMDI)
        Some(&[I]),       // UnregisterTab(hwndTab)
        Some(&[I, I]),    // SetTabOrder(hwndTab, hwndInsertBefore)
        Some(&[I, I, I]), // SetTabActive(hwndTab, hwndMDI, dwReserved)
        Some(&[I, I, I]), // ThumbBarAddButtons(hwnd, cButtons, pButton)
        Some(&[I, I, I]), // ThumbBarUpdateButtons(hwnd, cButtons, pButton)
        Some(&[I, I]),    // ThumbBarSetImageList(hwnd, himl)
        Some(&[I, I, I]), // SetOverlayIcon(hwnd, hIcon, pszDescription)
        Some(&[I, I]),    // SetThumbnailTooltip(hwnd, pszTip)
        Some(&[I, I]),    // SetThumbnailClip(hwnd, prcClip)
    ],
};

pub(super) static ITASKBARLIST4: Iface = Iface {
    name: "ITaskbarList4",
    iid: crate::dlls::taskbarlist_com::IID_ITASKBAR_LIST4,
    parent: Some(&ITASKBARLIST3),
    methods: &[
        Some(&[I, I]), // SetTabProperties(hwndTab, stpFlags)
    ],
};

/// IShellLinkW {000214F9-0000-0000-C000-000000000046} et IShellLinkA
/// {000214EE-…} (shobjidl_core.h, #1161) : raccourcis des installeurs x86
/// (NSIS CreateShortcut, Inno Setup). Objet de `dlls/shell_link.rs`, tables de
/// 21 entrées. Les tampons de chaînes, WIN32_FIND_DATA (sans pointeur), WORD*
/// et int* sont `I` ; la PIDL rendue par GetIDList est `OutPtr`.
const SHELL_LINK_METHODS: &[Option<&[super::com::A]>] = &[
    Some(&[I, I, I, I]), // GetPath(pszFile, cch, pfd, fFlags)
    Some(&[OutPtr]),     // GetIDList(ppidl)
    Some(&[I]),          // SetIDList(pidl)
    Some(&[I, I]),       // GetDescription(psz, cch)
    Some(&[I]),          // SetDescription(psz)
    Some(&[I, I]),       // GetWorkingDirectory(psz, cch)
    Some(&[I]),          // SetWorkingDirectory(psz)
    Some(&[I, I]),       // GetArguments(psz, cch)
    Some(&[I]),          // SetArguments(psz)
    Some(&[I]),          // GetHotkey(WORD*)
    Some(&[I]),          // SetHotkey(WORD)
    Some(&[I]),          // GetShowCmd(int*)
    Some(&[I]),          // SetShowCmd(int)
    Some(&[I, I, I]),    // GetIconLocation(psz, cch, piIcon)
    Some(&[I, I]),       // SetIconLocation(psz, iIcon)
    Some(&[I, I]),       // SetRelativePath(psz, dwReserved)
    Some(&[I, I]),       // Resolve(hwnd, fFlags)
    Some(&[I]),          // SetPath(psz)
];

pub(super) static ISHELLLINKW: Iface = Iface {
    name: "IShellLinkW",
    iid: iid(0x0002_14F9, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]),
    parent: Some(&IUNKNOWN),
    methods: SHELL_LINK_METHODS,
};

pub(super) static ISHELLLINKA: Iface = Iface {
    name: "IShellLinkA",
    iid: iid(0x0002_14EE, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]),
    parent: Some(&IUNKNOWN),
    methods: SHELL_LINK_METHODS,
};

/// IPersistFile {0000010B-0000-0000-C000-000000000046} (objidl.h) : Save
/// écrit le raccourci. Chemins LPCOLESTR `I`, GetCurFile rend un LPOLESTR.
pub(super) static IPERSISTFILE: Iface = Iface {
    name: "IPersistFile",
    iid: iid(0x0000_010B, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]),
    parent: Some(&super::com::IPERSIST),
    methods: &[
        Some(&[]),       // IsDirty
        Some(&[I, I]),   // Load(pszFileName, dwMode)
        Some(&[I, I]),   // Save(pszFileName, fRemember)
        Some(&[I]),      // SaveCompleted(pszFileName)
        Some(&[OutPtr]), // GetCurFile(LPOLESTR*)
    ],
};

pub(super) static ALL: &[&Iface] = &[
    &ISHELLITEM,
    &ISHELLITEMARRAY,
    &IQUERYASSOCIATIONS,
    &ISERVICEPROVIDER,
    &ITASKBARLIST,
    &ITASKBARLIST2,
    &ITASKBARLIST3,
    &ITASKBARLIST4,
    &ISHELLLINKW,
    &ISHELLLINKA,
    &IPERSISTFILE,
];

#[cfg(test)]
mod tests {
    use super::super::com::{api_kinds, slots};
    use super::*;

    #[test]
    fn elements_du_shell_decrits_pour_le_code_x86() {
        // Nombre de méthodes propres : celui de shobjidl_core.h, et celui des
        // tables de dlls/filedialog_com.rs (ITEM_VT 8 = 3 + 5, ARRAY_VT 10 = 3 + 7).
        assert_eq!(ISHELLITEM.methods.len(), 5);
        assert_eq!(ISHELLITEMARRAY.methods.len(), 7);
        assert!(ISHELLITEM.methods.iter().all(Option::is_some));
        assert_eq!(
            ISHELLITEMARRAY
                .methods
                .iter()
                .filter(|m| m.is_none())
                .count(),
            1
        );
        let mut seen = std::collections::HashSet::new();
        assert!(ALL.iter().all(|f| seen.insert(f.iid)), "IID en double");
    }

    #[test]
    fn fonctions_du_lot_a_decrites_a_la_taille_de_stdcall() {
        // (fonction, octets d'arguments x86 de stdcall.tsv)
        for (f, bytes) in [
            ("SHCreateItemFromParsingName", 16),
            ("SHCreateItemFromIDList", 12),
            ("SHCreateItemWithParent", 20),
            ("SHCreateItemFromRelativeName", 20),
            ("SHCreateItemInKnownFolder", 20),
            ("SHCreateShellItem", 16),
            ("SHCreateShellItemArray", 20),
            ("SHCreateShellItemArrayFromDataObject", 12),
            ("SHCreateShellItemArrayFromIDLists", 12),
            ("SHCreateShellItemArrayFromShellItem", 12),
            ("SHBindToParent", 16),
        ] {
            let (k, ret) = api_kinds("shell32", f).unwrap_or_else(|| panic!("{f} non décrite"));
            assert!(ret.is_none(), "{f}");
            assert_eq!(slots(k) * 4, bytes, "{f}");
            assert_eq!(
                Some(bytes as u16),
                super::super::stdcall_bytes("shell32", f),
                "{f}"
            );
        }
    }

    /// #2428, lot E : associations, objet de données et service demandé à
    /// un objet x86 passent par un mandataire, à la taille de stdcall.tsv.
    #[test]
    fn fonctions_du_lot_e_decrites_a_la_taille_de_stdcall() {
        assert_eq!(IQUERYASSOCIATIONS.methods.len(), 5);
        assert_eq!(ISERVICEPROVIDER.methods.len(), 1);
        for (dll, f, octets) in [
            ("shell32", "SHCreateDataObject", 24),
            ("shlwapi", "AssocCreate", 24),
            ("shlwapi", "IUnknown_QueryService", 16),
            ("shlwapi", "#176", 16),
        ] {
            let (k, r) = api_kinds(dll, f).unwrap_or_else(|| panic!("{f} non décrite"));
            assert!(r.is_none(), "{f}");
            assert_eq!(slots(k) * 4, octets, "{f}");
            if !f.starts_with('#') {
                assert_eq!(
                    super::super::stdcall_bytes(dll, f),
                    Some(octets as u16),
                    "{f}"
                );
            }
            assert!(matches!(k[k.len() - 2..], [Iid, OutQ]), "{f}");
        }
        // L'objet x86 interrogé est converti, pas passé brut.
        let (k, _) = api_kinds("shlwapi", "IUnknown_QueryService").unwrap();
        assert!(matches!(k[0], In(f) if std::ptr::eq(f, &IUNKNOWN)));
        // AssocCreate reçoit son CLSID par valeur : quatre cases x86.
        let (k, _) = api_kinds("shlwapi", "AssocCreate").unwrap();
        assert!(matches!(k[0], GuidIn));
    }

    /// #2973 : la liste des boutons de la barre des tâches, décrite en
    /// chaîne comme la table du runtime (22 entrées), et SetProgressValue
    /// appelé de bout en bout depuis une pile x86 : les deux ULONGLONG
    /// arrivent entiers (moitiés hautes comprises).
    #[test]
    fn liste_de_la_barre_des_taches_2973() {
        use super::super::com::{by_iid, from32};
        use crate::dlls::taskbarlist_com as tb;
        assert_eq!(ITASKBARLIST.count(), 8);
        assert_eq!(ITASKBARLIST2.count(), 9);
        assert_eq!(ITASKBARLIST3.count(), 21);
        assert_eq!(ITASKBARLIST4.count(), 22);
        for f in [
            &ITASKBARLIST,
            &ITASKBARLIST2,
            &ITASKBARLIST3,
            &ITASKBARLIST4,
        ] {
            assert!(
                by_iid(&f.iid).is_some_and(|g| std::ptr::eq(g, f)),
                "{}",
                f.name
            );
            assert!((3..f.count()).all(|i| f.method(i).is_some()), "{}", f.name);
        }
        assert_eq!(slots(ITASKBARLIST3.method(9).unwrap()), 5);
        unsafe {
            let mut obj: *mut std::ffi::c_void = std::ptr::null_mut();
            let clsid =
                &*(&tb::CLSID_TASKBAR_LIST as *const Guid as *const crate::dlls::ole32::Guid);
            let iid = &*(&tb::IID_ITASKBAR_LIST3 as *const Guid as *const crate::dlls::ole32::Guid);
            assert_eq!(tb::create_builtin(clsid, iid, &mut obj), Some(0));
            let vt = *(obj as *const *const usize);
            let pile = libc::mmap(
                std::ptr::null_mut(),
                4096,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                -1,
                0,
            );
            assert_ne!(pile, libc::MAP_FAILED);
            let a = pile as *mut u32;
            // hwnd, ullCompleted = 1 << 32, ullTotal = 4 << 32.
            for (i, v) in [0x2973_0001u32, 0, 1, 0, 4].iter().enumerate() {
                *a.add(i) = *v;
            }
            let r = from32(
                *vt.add(9),
                Some(obj as u64),
                a as usize as u32,
                ITASKBARLIST3.method(9).unwrap(),
            );
            assert_eq!(r, 0);
            assert_eq!(tb::progress(0x2973_0001).map(|p| p.permille), Some(250));
            libc::munmap(pile, 4096);
        }
    }

    /// #1161 : le raccourci d'un installeur x86. Tables décrites à la
    /// longueur de celles du runtime (21 et 9 entrées), et SetPath puis
    /// GetPath appelés depuis une pile x86.
    #[test]
    fn raccourci_pour_le_code_x86_1161() {
        use super::super::com::{by_iid, from32};
        use crate::dlls::shell_link as sl;
        assert_eq!(ISHELLLINKW.count(), 21);
        assert_eq!(ISHELLLINKA.count(), 21);
        assert_eq!(IPERSISTFILE.count(), 9);
        for f in [&ISHELLLINKW, &ISHELLLINKA, &IPERSISTFILE] {
            assert!(
                by_iid(&f.iid).is_some_and(|g| std::ptr::eq(g, f)),
                "{}",
                f.name
            );
        }
        unsafe {
            let mut obj: *mut std::ffi::c_void = std::ptr::null_mut();
            let clsid = &sl::CLSID_SHELL_LINK;
            let iid = &*(&ISHELLLINKW.iid as *const Guid as *const crate::dlls::ole32::Guid);
            assert_eq!(sl::create_builtin(clsid, iid, &mut obj), Some(0));
            let vt = *(obj as *const *const usize);
            let pile = libc::mmap(
                std::ptr::null_mut(),
                4096,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                -1,
                0,
            );
            assert_ne!(pile, libc::MAP_FAILED);
            let base = pile as usize;
            let chemin: Vec<u16> = "C:\\Jeux\\jeu.exe\0".encode_utf16().collect();
            let texte = (base + 1024) as *mut u16;
            std::ptr::copy_nonoverlapping(chemin.as_ptr(), texte, chemin.len());
            let a = pile as *mut u32;
            // SetPath (entrée 20) : un seul argument.
            *a = texte as u32;
            let r = from32(
                *vt.add(20),
                Some(obj as u64),
                base as u32,
                ISHELLLINKW.method(20).unwrap(),
            );
            assert_eq!(r, 0);
            // GetPath (entrée 3) : tampon de 260 caractères, sans WIN32_FIND_DATA.
            let tampon = base + 2048;
            for (i, v) in [tampon as u32, 260, 0, 0].iter().enumerate() {
                *a.add(i) = *v;
            }
            let r = from32(
                *vt.add(3),
                Some(obj as u64),
                base as u32,
                ISHELLLINKW.method(3).unwrap(),
            );
            assert_eq!(r, 0);
            let lu = std::slice::from_raw_parts(tampon as *const u16, chemin.len() - 1);
            assert_eq!(String::from_utf16_lossy(lu), "C:\\Jeux\\jeu.exe");
            libc::munmap(pile, 4096);
        }
    }
}
