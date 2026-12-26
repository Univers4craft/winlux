//! Droits Linux → sécurité Windows.

use super::*;
use std::os::unix::fs::PermissionsExt;

#[test]
fn sid_texte_et_binaire() {
    for s in [
        "S-1-1-0",
        "S-1-5-32-544",
        "S-1-5-21-1-2-3-1000",
        "S-1-16-12288",
    ] {
        assert_eq!(sid_text(&sid_bytes(s).unwrap()).as_deref(), Some(s));
    }
    assert_eq!(
        sid_bytes("S-1-5-32-544").unwrap(),
        [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0]
    );
    assert!(sid_bytes("S-2-5").is_none());
    assert!(sid_bytes("pas un SID").is_none());
    assert!(sid_text(&[1, 3, 0, 0]).is_none());
    assert_eq!(uid_sid(0), "S-1-5-18");
    assert!(uid_sid(1000).ends_with("-1000"));
    assert!(uid_sid(33).ends_with(&format!("-{}", 33 + 0x40000)));
    assert_eq!(uid_sid(1000), uid_sid(1000), "stable");
    assert_ne!(uid_sid(1000), uid_sid(1001));
}

#[test]
fn bits_rwx_en_droits_windows() {
    assert_eq!(rights_of(7, true, false), FILE_ALL_ACCESS);
    assert_eq!(
        rights_of(5, false, true),
        FILE_GENERIC_READ | FILE_GENERIC_EXECUTE
    );
    assert_eq!(rights_of(4, false, false), FILE_GENERIC_READ);
    assert_eq!(rights_of(0, false, false), 0);
    let owner_rw = rights_of(6, true, false);
    assert_eq!(owner_rw & FILE_GENERIC_WRITE, FILE_GENERIC_WRITE);
    assert_ne!(owner_rw & WRITE_DAC, 0);
    assert_eq!(
        owner_rw & FILE_GENERIC_EXECUTE & !FILE_GENERIC_READ & !FILE_GENERIC_WRITE,
        0
    );
    // Dossier rwx pour le groupe : il peut supprimer ce qu'il contient.
    assert_ne!(rights_of(7, false, true) & FILE_DELETE_CHILD, 0);
}

#[test]
fn descripteur_d_un_fichier_linux() {
    let dir = std::env::temp_dir().join(format!("winlux-sd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("notes.txt");
    std::fs::write(&f, b"x").unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
    let meta = std::fs::metadata(&f).unwrap();

    let sd = file_descriptor(&f, 1 | 2 | 4).unwrap();
    unsafe {
        assert_eq!(IsValidSecurityDescriptor(sd.as_ptr()), 1);
        assert_eq!(GetSecurityDescriptorLength(sd.as_ptr()) as usize, sd.len());
        let mut owner = std::ptr::null_mut();
        assert_eq!(
            GetSecurityDescriptorOwner(sd.as_ptr(), &mut owner, std::ptr::null_mut()),
            1
        );
        assert_eq!(
            sid_text(sid_at(owner).unwrap()).unwrap(),
            uid_sid(meta.uid())
        );
        let mut group = std::ptr::null_mut();
        GetSecurityDescriptorGroup(sd.as_ptr(), &mut group, std::ptr::null_mut());
        assert_eq!(
            sid_text(sid_at(group).unwrap()).unwrap(),
            gid_sid(meta.gid())
        );
        let (mut present, mut dacl) = (0, std::ptr::null_mut());
        assert_eq!(
            GetSecurityDescriptorDacl(sd.as_ptr(), &mut present, &mut dacl, std::ptr::null_mut()),
            1
        );
        assert_eq!(present, 1);
        let mut info = [0u32; 3];
        assert_eq!(GetAclInformation(dacl, info.as_mut_ptr(), 12, 2), 1);
        // propriétaire rw-, groupe r--, autres --- (pas d'entrée), + SYSTEM si non root.
        let expected = if meta.uid() == 0 { 2 } else { 3 };
        assert_eq!(info[0], expected);
        let mut ace = std::ptr::null_mut();
        assert_eq!(GetAce(dacl, 1, &mut ace), 1);
        let mask = std::ptr::read_unaligned(ace.add(4) as *const u32);
        assert_eq!(mask, FILE_GENERIC_READ);
        assert_eq!(
            sid_text(sid_at(ace.add(8)).unwrap()).unwrap(),
            gid_sid(meta.gid())
        );
        assert_eq!(GetAce(dacl, 9, &mut ace), 0);
    }
    // Seulement le propriétaire demandé : pas de DACL.
    let only_owner = file_descriptor(&f, 1).unwrap();
    assert_eq!(
        u32::from_le_bytes(only_owner[16..20].try_into().unwrap()),
        0
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn jeton_du_processus() {
    unsafe {
        let mut tok = 0usize;
        assert_eq!(OpenProcessToken(usize::MAX, 8, &mut tok), 1);
        let mut need = 0u32;
        assert_eq!(
            GetTokenInformation(tok, 1, std::ptr::null_mut(), 0, &mut need),
            0
        );
        let mut buf = vec![0u8; need as usize];
        assert_eq!(
            GetTokenInformation(tok, 1, buf.as_mut_ptr(), need, &mut need),
            1
        );
        let sid_ptr = std::ptr::read_unaligned(buf.as_ptr() as *const *const u8);
        assert_eq!(
            sid_ptr,
            buf.as_ptr().add(16),
            "le PSID pointe dans le tampon"
        );
        assert_eq!(
            sid_text(sid_at(sid_ptr).unwrap()).unwrap(),
            uid_sid(libc::geteuid())
        );

        let mut elev = [0u8; 4];
        assert_eq!(
            GetTokenInformation(tok, 20, elev.as_mut_ptr(), 4, &mut need),
            1
        );
        assert_eq!(u32::from_le_bytes(elev), elevated() as u32);

        let mut groups = vec![0u8; 512];
        assert_eq!(
            GetTokenInformation(tok, 2, groups.as_mut_ptr(), 512, &mut need),
            1
        );
        let count = u32::from_le_bytes(groups[0..4].try_into().unwrap()) as usize;
        assert!(count >= 4);
        let first = std::ptr::read_unaligned(groups.as_ptr().add(8) as *const *const u8);
        assert_eq!(sid_text(sid_at(first).unwrap()).unwrap(), EVERYONE);

        // TokenLogonSid (#747) : un seul groupe, le SID de session S-1-5-5-….
        let mut logon = vec![0u8; 128];
        assert_eq!(
            GetTokenInformation(tok, 28, logon.as_mut_ptr(), 128, &mut need),
            1
        );
        assert_eq!(u32::from_le_bytes(logon[0..4].try_into().unwrap()), 1);
        let sid = std::ptr::read_unaligned(logon.as_ptr().add(8) as *const *const u8);
        assert!(sid_text(sid_at(sid).unwrap())
            .unwrap()
            .starts_with("S-1-5-5-"));
        let attrs = u32::from_le_bytes(logon[16..20].try_into().unwrap());
        assert_ne!(attrs & SE_GROUP_LOGON_ID, 0);

        let everyone = sid_bytes(EVERYONE).unwrap();
        let admins = sid_bytes(ADMINISTRATORS).unwrap();
        let mut member = 0;
        assert_eq!(CheckTokenMembership(0, everyone.as_ptr(), &mut member), 1);
        assert_eq!(member, 1);
        assert_eq!(CheckTokenMembership(0, admins.as_ptr(), &mut member), 1);
        assert_eq!(
            member,
            elevated() as i32,
            "administrateur seulement une fois élevé"
        );
        assert_eq!(IsUserAnAdmin(), elevated() as i32);
        assert_eq!(
            GetTokenInformation(tok, 999, groups.as_mut_ptr(), 512, &mut need),
            0
        );
    }
}

#[test]
fn sid_alloues_et_convertis() {
    unsafe {
        let nt = [0u8, 0, 0, 0, 0, 5];
        let mut sid = std::ptr::null_mut();
        assert_eq!(
            AllocateAndInitializeSid(nt.as_ptr(), 2, 32, 544, 0, 0, 0, 0, 0, 0, &mut sid),
            1
        );
        assert_eq!(GetLengthSid(sid), 16);
        let admins = sid_bytes(ADMINISTRATORS).unwrap();
        assert_eq!(EqualSid(sid, admins.as_ptr()), 1);
        assert_eq!(*GetSidSubAuthority(sid, 1), 544);
        let mut text = std::ptr::null_mut();
        assert_eq!(ConvertSidToStringSidW(sid, &mut text), 1);
        assert_eq!(crate::dlls::wstr(text), "S-1-5-32-544");
        crate::dlls::kernel32_misc::local_free(text.cast());
        FreeSid(sid.cast());
        let alias: Vec<u16> = "BU\0".encode_utf16().collect();
        let mut users = std::ptr::null_mut();
        assert_eq!(ConvertStringSidToSidW(alias.as_ptr(), &mut users), 1);
        assert_eq!(sid_text(sid_at(users).unwrap()).unwrap(), USERS);
        FreeSid(users.cast());
        let mut luid = [0u32; 2];
        let name: Vec<u16> = "SeShutdownPrivilege\0".encode_utf16().collect();
        assert_eq!(
            LookupPrivilegeValueW(std::ptr::null(), name.as_ptr(), luid.as_mut_ptr()),
            1
        );
        assert_eq!(luid, [19, 0]);
    }
}

/// SteamService.exe (#1915) : un programme x86 passe des EXPLICIT_ACCESS
/// de 32 octets (TRUSTEE à 12, nom à 28).
#[test]
fn explicit_access_x86_de_32_octets() {
    assert_eq!(
        access_layout(4),
        AccessLayout {
            size: 32,
            form: 20,
            kind: 24,
            name: 28
        }
    );
    assert_eq!(
        access_layout(8),
        AccessLayout {
            size: 48,
            form: 28,
            kind: 32,
            name: 40
        }
    );
    let users = sid_bytes("S-1-5-32-545").unwrap();
    let system = sid_bytes("S-1-5-18").unwrap();
    let mut entries = [0u8; 64];
    for (i, sid) in [&users, &system].iter().enumerate() {
        let e = i * 32;
        entries[e..e + 4].copy_from_slice(&0x1F_01FFu32.to_le_bytes());
        entries[e + 4..e + 8].copy_from_slice(&2u32.to_le_bytes()); // SET_ACCESS
        entries[e + 8..e + 12].copy_from_slice(&3u32.to_le_bytes()); // héritage
                                                                     // forme TRUSTEE_IS_SID (0) ; adresse du SID sur 4 octets.
        let low = (sid.as_ptr() as usize as u32).to_le_bytes();
        entries[e + 28..e + 32].copy_from_slice(&low);
    }
    if users.as_ptr() as usize > u32::MAX as usize {
        return; // tas de test au-dessus de 4 Go : pas d'adresse x86 possible
    }
    // La passerelle wow32 prête une case de 8 octets pour `out` (type `p`).
    let mut acl: *mut u8 = std::ptr::null_mut();
    unsafe {
        assert_eq!(
            set_entries_in_acl_for(2, entries.as_ptr(), std::ptr::null(), &mut acl, true, 4),
            0
        );
        assert_eq!(std::ptr::read_unaligned(acl.add(4) as *const u16), 2);
    }
    let names = trustee_sid("Users").unwrap();
    assert_eq!(names, users);
    assert_eq!(trustee_sid("SYSTEM").unwrap(), system);
}

#[test]
fn absolute_descriptor_and_explicit_acl() {
    unsafe {
        let mut sd = [0u8; 40];
        assert_eq!(InitializeSecurityDescriptor(sd.as_mut_ptr(), 1), 1);
        let owner = sid_bytes(&uid_sid(1000)).unwrap();
        // EXPLICIT_ACCESS_W : GENERIC_ALL accordé au SID du propriétaire.
        let mut entry = [0u8; 48];
        entry[0..4].copy_from_slice(&0x1000_0000u32.to_le_bytes());
        entry[4..8].copy_from_slice(&1u32.to_le_bytes()); // GRANT_ACCESS
        entry[40..48].copy_from_slice(&(owner.as_ptr() as usize).to_le_bytes());
        let mut acl: *mut u8 = std::ptr::null_mut();
        assert_eq!(
            SetEntriesInAclW(1, entry.as_ptr(), std::ptr::null(), &mut acl),
            0
        );
        assert_eq!(std::ptr::read_unaligned(acl.add(4) as *const u16), 1);
        assert_eq!(SetSecurityDescriptorDacl(sd.as_mut_ptr(), 1, acl, 0), 1);
        assert_eq!(
            SetSecurityDescriptorOwner(sd.as_mut_ptr(), owner.as_ptr() as *mut u8, 0),
            1
        );
        let (mut present, mut dacl, mut defaulted) = (0, std::ptr::null_mut(), 1);
        assert_eq!(
            GetSecurityDescriptorDacl(sd.as_ptr(), &mut present, &mut dacl, &mut defaulted),
            1
        );
        assert_eq!((present, dacl), (1, acl));
        let mut got: *mut u8 = std::ptr::null_mut();
        assert_eq!(
            GetSecurityDescriptorOwner(sd.as_ptr(), &mut got, std::ptr::null_mut()),
            1
        );
        assert_eq!(EqualSid(got, owner.as_ptr()), 1);
    }
}

/// Le courtier du bac à sable de Chromium pose un jeton sur le thread de
/// l'enfant puis le relit avec OpenThreadToken ; sans jeton, il tue
/// l'enfant (#767).
#[test]
fn jeton_pose_sur_un_thread_puis_relu() {
    let _teb = crate::process::test_teb();
    let thread = 0x7a5e_0001usize;
    let mut t = 0usize;
    unsafe {
        assert_eq!(open_thread_token(thread, &mut t), 0);
        assert_eq!(crate::process::last_error(), 1008);
        assert_eq!(SetThreadToken(&thread, TOKEN_HANDLE), 1);
        assert_eq!(open_thread_token(thread, &mut t), 1);
        assert_eq!(t, TOKEN_HANDLE);
        assert_eq!(SetThreadToken(&thread, 0), 1);
        assert_eq!(open_thread_token(thread, &mut t), 0);
        // Thread courant : ImpersonateSelf puis RevertToSelf.
        assert_eq!(ImpersonateSelf(2), 1);
        assert_eq!(open_thread_token(CURRENT_THREAD_PSEUDO, &mut t), 1);
        assert_eq!(RevertToSelf(), 1);
        assert_eq!(open_thread_token(CURRENT_THREAD_PSEUDO, &mut t), 0);
    }
}

/// Chromium ferme l'objet Job de chaque enfant et vérifie que CloseHandle
/// réussit (#767).
#[test]
fn objet_job_se_ferme_une_fois() {
    let _teb = crate::process::test_teb();
    let job = unsafe { crate::dlls::jobs::create_job_object_w(0, std::ptr::null()) };
    assert_eq!(crate::dlls::kernel32::close_handle(job), 1);
    assert_eq!(crate::dlls::kernel32::close_handle(job), 0);
}

/// Lancement d'un renderer en bac à sable (#1352) : TokenPrivileges tient
/// dans plus de 16 octets et AddMandatoryAce ajoute une ACE d'étiquette.
#[test]
fn privileges_du_jeton_et_ace_obligatoire() {
    let _teb = crate::process::test_teb();
    unsafe {
        let mut tok = 0usize;
        assert_eq!(OpenProcessToken(usize::MAX, 8, &mut tok), 1);
        let mut need = 0u32;
        assert_eq!(
            GetTokenInformation(tok, 3, std::ptr::null_mut(), 0, &mut need),
            0
        );
        assert!(need >= 0x10, "TOKEN_PRIVILEGES de {need} octets");
        let mut buf = vec![0u8; need as usize];
        assert_eq!(
            GetTokenInformation(tok, 3, buf.as_mut_ptr(), need, &mut need),
            1
        );
        let count = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
        assert_eq!(count, 5);
        let privs: Vec<(u32, u32)> = (0..count)
            .map(|i| {
                let at = 4 + i * 12;
                (
                    u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()),
                    u32::from_le_bytes(buf[at + 8..at + 12].try_into().unwrap()),
                )
            })
            .collect();
        assert!(privs.contains(&(23, 3)), "SeChangeNotifyPrivilege actif");

        let label = [0u8, 0, 0, 0, 0, 16];
        let mut low = std::ptr::null_mut();
        assert_eq!(
            AllocateAndInitializeSid(label.as_ptr(), 1, 4096, 0, 0, 0, 0, 0, 0, 0, &mut low),
            1
        );
        let mut acl = [0u8; 64];
        assert_eq!(InitializeAcl(acl.as_mut_ptr(), 64, 2), 1);
        assert_eq!(AddMandatoryAce(acl.as_mut_ptr(), 2, 0, 1, low), 1);
        assert_eq!(u16::from_le_bytes([acl[4], acl[5]]), 1);
        assert_eq!(acl[8], 0x11, "SYSTEM_MANDATORY_LABEL_ACE_TYPE");
        assert_eq!(u32::from_le_bytes(acl[12..16].try_into().unwrap()), 1);
        FreeSid(low.cast());
    }
}

/// Comptes bien connus résolus comme sous Windows (#1639) : WiX
/// (WixQueryOsWellKnownSID) les cherche avant d'écrire des ACL.
#[test]
fn comptes_bien_connus_resolus() {
    for (kind, name, domain, use_) in [
        (23u32, "LOCAL SERVICE", "NT AUTHORITY", 5u32),
        (24, "NETWORK SERVICE", "NT AUTHORITY", 5),
        (28, "Guests", "BUILTIN", 4),
        (58, "Performance Log Users", "BUILTIN", 4),
    ] {
        let mut sid = [0u8; 68];
        let mut size = sid.len() as u32;
        assert_eq!(
            unsafe { CreateWellKnownSid(kind, std::ptr::null(), sid.as_mut_ptr(), &mut size) },
            1,
            "{kind}"
        );
        let (mut n, mut d) = ([0u16; 64], [0u16; 64]);
        let (mut nl, mut dl, mut u) = (64u32, 64u32, 0u32);
        let ok = unsafe {
            LookupAccountSidW(
                std::ptr::null(),
                sid.as_ptr(),
                n.as_mut_ptr(),
                &mut nl,
                d.as_mut_ptr(),
                &mut dl,
                &mut u,
            )
        };
        assert_eq!(ok, 1, "{kind}");
        assert_eq!(String::from_utf16_lossy(&n[..nl as usize]), name);
        assert_eq!(String::from_utf16_lossy(&d[..dl as usize]), domain);
        assert_eq!(u, use_);
    }
}

/// #2792 : une seule variable pour les deux tailles (Creative Cloud) : les
/// tailles d'entrée (257) suffisent, l'appel réussit.
#[test]
fn tailles_partagees_de_lookup_account_sid_2792() {
    let mut sid = [0u8; 68];
    let mut size = sid.len() as u32;
    // WinLocalSystemSid (22) : S-1-5-18, « NT AUTHORITY\SYSTEM ».
    assert_eq!(
        unsafe { CreateWellKnownSid(22, std::ptr::null(), sid.as_mut_ptr(), &mut size) },
        1
    );
    let (mut n, mut d) = ([0u16; 257], [0u16; 257]);
    let (mut len, mut u) = (257u32, 0u32);
    let p: *mut u32 = &mut len;
    let ok = unsafe {
        LookupAccountSidW(
            std::ptr::null(),
            sid.as_ptr(),
            n.as_mut_ptr(),
            p,
            d.as_mut_ptr(),
            p,
            &mut u,
        )
    };
    assert_eq!(ok, 1);
    assert_eq!(String::from_utf16_lossy(&n[..6]), "SYSTEM");
    assert_eq!(String::from_utf16_lossy(&d[..12]), "NT AUTHORITY");
}

/// SECURITY_DESCRIPTOR absolu d'un programme x86 : 20 octets, pointeurs sur
/// 4 octets aux décalages 4, 8, 12, 16. Rien n'est écrit au-delà
/// (SteamService.exe, #1881).
#[test]
fn descripteur_absolu_x86_tient_dans_20_octets() {
    assert_eq!((absolute_sd_size(4), absolute_sd_size(8)), (20, 40));
    assert_eq!(
        [4, 8, 12, 16].map(|f| abs_slot(f, 4)),
        [4, 8, 12, 16],
        "x86 : même place que l'auto-relatif"
    );
    assert_eq!([4, 8, 12, 16].map(|f| abs_slot(f, 8)), [8, 16, 24, 32]);
    let mut buf = [0xAAu8; 28];
    unsafe {
        write_abs_slot_for(buf.as_mut_ptr(), 16, 0x1234_5678usize as *mut u8, 4);
    }
    assert_eq!(&buf[16..20], &0x1234_5678u32.to_le_bytes());
    assert!(
        buf[20..].iter().all(|&b| b == 0xAA),
        "rien après la DACL x86"
    );
}

/// Acrobat (#1828) : le descripteur d'un jeton demandé avec
/// LABEL_SECURITY_INFORMATION porte une SACL et son étiquette d'intégrité.
#[test]
fn descripteur_du_jeton_porte_l_etiquette_d_integrite() {
    unsafe {
        let mut needed = 0u32;
        assert_eq!(
            GetKernelObjectSecurity(0, 0x10, std::ptr::null_mut(), 0, &mut needed),
            0
        );
        let mut buf = vec![0u8; needed as usize];
        assert_eq!(
            GetKernelObjectSecurity(0, 0x10, buf.as_mut_ptr(), needed, &mut needed),
            1
        );
        let (mut present, mut defaulted) = (0i32, 0i32);
        let mut sacl: *mut u8 = std::ptr::null_mut();
        assert_eq!(
            crate::dlls::chromium_win32::GetSecurityDescriptorSacl(
                buf.as_ptr(),
                &mut present,
                &mut sacl,
                &mut defaulted
            ),
            1
        );
        assert_eq!(present, 1);
        assert!(!sacl.is_null());
        assert_eq!(std::ptr::read_unaligned(sacl.add(4) as *const u16), 1); // AceCount
        assert_eq!(*sacl.add(8), 0x11); // SYSTEM_MANDATORY_LABEL_ACE_TYPE
        let sid = std::slice::from_raw_parts(sacl.add(16), 12);
        let text = sid_text(sid).unwrap();
        assert!(text == "S-1-16-8192" || text == "S-1-16-12288", "{text}");
        let mut buf = vec![0u8; 256];
        assert_eq!(
            GetKernelObjectSecurity(0, 4, buf.as_mut_ptr(), 256, &mut needed),
            1
        );
        assert_eq!(u16::from_le_bytes([buf[2], buf[3]]) & 0x10, 0);
    }
}

/// Descripteur absolu (SetSecurityDescriptorDacl) recopié en auto-relatif
/// pour SetServiceObjectSecurity, puis relu partie par partie (#1993).
#[test]
fn descripteur_absolu_recopie_en_auto_relatif() {
    unsafe {
        let mut abs = [0u8; 40];
        assert_eq!(InitializeSecurityDescriptor(abs.as_mut_ptr(), 1), 1);
        // ACL vide : révision 2, taille 8, aucune ACE.
        let mut acl = [2u8, 0, 8, 0, 0, 0, 0, 0];
        assert_eq!(
            SetSecurityDescriptorDacl(abs.as_mut_ptr(), 1, acl.as_mut_ptr(), 0),
            1
        );
        let parts = sd_parts(abs.as_ptr());
        assert_eq!(parts[3].as_deref(), Some(&acl[..]));
        assert!(parts[0].is_none());
        let rel = self_relative_sd(&parts, 0);
        assert_eq!(rel.len(), 28);
        assert_eq!(GetSecurityDescriptorLength(rel.as_ptr()), 28);
        let mut present = 0;
        let mut dacl: *mut u8 = std::ptr::null_mut();
        assert_eq!(
            GetSecurityDescriptorDacl(rel.as_ptr(), &mut present, &mut dacl, std::ptr::null_mut()),
            1
        );
        assert_eq!(present, 1);
        assert_eq!(std::slice::from_raw_parts(dacl, 8), &acl[..]);
    }
}

/// CreateAppContainerToken : servi par KernelBase seulement, il rend le
/// jeton du compte et refuse un SECURITY_CAPABILITIES absent (#2496).
#[test]
fn jeton_de_conteneur_par_kernelbase_seulement() {
    assert!(crate::dlls::kernel32_proc("CreateAppContainerToken", true).is_some());
    assert!(crate::dlls::kernel32_proc("CreateAppContainerToken", false).is_none());
    let caps = [0u8; 24];
    let mut out = 0usize;
    unsafe {
        assert_eq!(
            CreateAppContainerToken(TOKEN_HANDLE, caps.as_ptr(), &mut out),
            1
        );
        assert_eq!(out, TOKEN_HANDLE);
        assert_eq!(
            CreateAppContainerToken(TOKEN_HANDLE, std::ptr::null(), &mut out),
            0
        );
        assert_eq!(out, 0);
    }
}

/// #2517 : WinCreatorOwnerRightsSid et les SID de capacité d'AppContainer,
/// valeurs de WELL_KNOWN_SID_TYPE et des RID de winnt.h (en-têtes mingw-w64).
#[test]
fn sid_bien_connus_des_conteneurs() {
    for (kind, text) in [
        (71u32, "S-1-3-4"),
        (84, "S-1-15-2-1"),
        (85, "S-1-15-3-1"),
        (92, "S-1-15-3-9"),
        (93, "S-1-15-3-8"),
        (94, "S-1-15-3-10"),
    ] {
        let mut sid = [0u8; 68];
        let mut size = sid.len() as u32;
        assert_eq!(
            unsafe { CreateWellKnownSid(kind, std::ptr::null(), sid.as_mut_ptr(), &mut size) },
            1,
            "{kind}"
        );
        assert_eq!(
            sid_text(&sid[..size as usize]).as_deref(),
            Some(text),
            "{kind}"
        );
    }
}

/// Les tests qui écrivent le SID d'AppContainer retenu passent l'un après l'autre.
static CONTENEUR: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// #2527 : GetAppContainerNamedObjectPath, servie par kernel32, rend le chemin
/// (forme choisie par Winlux) d'un SID donné ou du jeton d'AppContainer.
#[test]
fn chemin_des_objets_nommes_d_un_conteneur() {
    let _seul = CONTENEUR.lock().unwrap_or_else(|e| e.into_inner());
    let _teb = crate::process::test_teb();
    assert!(crate::dlls::kernel32_proc("GetAppContainerNamedObjectPath", false).is_some());
    let sid = sid_bytes("S-1-15-2-1-2-3-4-5-6-7").unwrap();
    let attendu = "AppContainerNamedObjects\\S-1-15-2-1-2-3-4-5-6-7";
    let mut buf = [0u16; 128];
    let mut n = 0u32;
    unsafe {
        // Taille seule : FALSE, ERROR_INSUFFICIENT_BUFFER et la longueur zéro compris.
        assert_eq!(
            GetAppContainerNamedObjectPath(0, sid.as_ptr(), 0, std::ptr::null_mut(), &mut n),
            0
        );
        assert_eq!(crate::process::last_error(), 122);
        assert_eq!(n as usize, attendu.len() + 1);
        assert_eq!(
            GetAppContainerNamedObjectPath(0, sid.as_ptr(), 128, buf.as_mut_ptr(), &mut n),
            1
        );
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize - 1]), attendu);
        // Le jeton de CreateAppContainerToken désigne le SID de SECURITY_CAPABILITIES.
        let caps: [usize; 3] = [sid.as_ptr() as usize, 0, 0];
        let mut jeton = 0usize;
        assert_eq!(
            CreateAppContainerToken(0, caps.as_ptr().cast(), &mut jeton),
            1
        );
        buf.fill(0);
        assert_eq!(
            GetAppContainerNamedObjectPath(jeton, std::ptr::null(), 128, buf.as_mut_ptr(), &mut n),
            1
        );
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize - 1]), attendu);
        // Le jeton du processus n'est pas un AppContainer.
        assert_eq!(
            GetAppContainerNamedObjectPath(0, std::ptr::null(), 128, buf.as_mut_ptr(), &mut n),
            0
        );
        assert_eq!(crate::process::last_error(), 87);
    }
}

/// #2540 : NtCreateLowBoxToken, exportée par ntdll, rend le jeton du compte et
/// retient le SID de paquet pour GetAppContainerNamedObjectPath.
#[test]
fn jeton_lowbox_par_ntdll() {
    let _seul = CONTENEUR.lock().unwrap_or_else(|e| e.into_inner());
    let _teb = crate::process::test_teb();
    assert!(crate::dlls::lookup("ntdll", "NtCreateLowBoxToken").is_some());
    let paquet = sid_bytes("S-1-15-2-9-8-7-6-5-4-3").unwrap();
    let mut jeton = 0usize;
    let mut buf = [0u16; 128];
    let mut n = 0u32;
    let z = std::ptr::null_mut::<usize>() as usize;
    unsafe {
        let creer = |sid: *const u8, out: *mut usize, existant: usize| {
            nt_create_low_box_token(out, existant, 0xF01FF, 0, sid, 0, 0, 0, 0)
        };
        assert_eq!(creer(paquet.as_ptr(), &mut jeton, TOKEN_HANDLE), 0);
        assert_eq!(jeton, TOKEN_HANDLE);
        assert_eq!(
            GetAppContainerNamedObjectPath(jeton, std::ptr::null(), 128, buf.as_mut_ptr(), &mut n),
            1
        );
        assert_eq!(
            String::from_utf16_lossy(&buf[..n as usize - 1]),
            "AppContainerNamedObjects\\S-1-15-2-9-8-7-6-5-4-3"
        );
        // Un SID hors du groupe des paquets LowBox, ou pas de sortie : STATUS_INVALID_PARAMETER.
        let autre = sid_bytes("S-1-5-32-545").unwrap();
        assert_eq!(
            creer(autre.as_ptr(), &mut jeton, TOKEN_HANDLE) as u32,
            0xC000_000D
        );
        assert_eq!(
            creer(paquet.as_ptr(), z as *mut usize, TOKEN_HANDLE) as u32,
            0xC000_000D
        );
        assert_eq!(
            creer(paquet.as_ptr(), &mut jeton, 0x1234) as u32,
            0xC000_0008
        );
    }
}

#[test]
fn taille_requise_d_un_sid() {
    // #2533 : même taille que GetLengthSid sur le SID construit.
    let nt = [0u8, 0, 0, 0, 0, 5];
    for count in 0u8..=8 {
        let mut sid = std::ptr::null_mut();
        unsafe {
            assert_eq!(
                AllocateAndInitializeSid(nt.as_ptr(), count, 32, 544, 1, 2, 3, 4, 5, 6, &mut sid),
                1
            );
            assert_eq!(GetSidLengthRequired(count), GetLengthSid(sid), "{count}");
            FreeSid(sid as *mut c_void);
        }
    }
    unsafe {
        assert_eq!(GetSidLengthRequired(2), 16);
        assert_eq!(GetSidLengthRequired(15), 68);
    }
}

/// #1887 : un descripteur absolu mesure la structure (40 octets en x64)
/// plus le SID et l'ACL qu'il désigne ; ses pointeurs ne sont pas lus
/// comme des décalages.
#[test]
fn longueur_d_un_descripteur_absolu() {
    unsafe {
        let mut sd = [0u8; 40];
        assert_eq!(InitializeSecurityDescriptor(sd.as_mut_ptr(), 1), 1);
        assert_eq!(GetSecurityDescriptorLength(sd.as_ptr()), 40);
        let owner = sid_bytes(&uid_sid(1000)).unwrap();
        let mut acl = [2u8, 0, 8, 0, 0, 0, 0, 0];
        assert_eq!(
            SetSecurityDescriptorOwner(sd.as_mut_ptr(), owner.as_ptr() as *mut u8, 0),
            1
        );
        assert_eq!(
            SetSecurityDescriptorDacl(sd.as_mut_ptr(), 1, acl.as_mut_ptr(), 0),
            1
        );
        assert_eq!(
            GetSecurityDescriptorLength(sd.as_ptr()) as usize,
            40 + owner.len() + acl.len()
        );
    }
}

/// Versions ANSI servies par api-ms-win-security-lsalookup-ansi-l2 (Refs #2902) :
/// mêmes noms que les versions W, taille requise nul compris si le tampon
/// est trop court.
#[test]
fn noms_de_privileges_ansi_2902() {
    unsafe {
        let mut luid = [0u32; 2];
        assert_ne!(
            LookupPrivilegeValueA(
                std::ptr::null(),
                c"SeShutdownPrivilege".as_ptr().cast(),
                luid.as_mut_ptr()
            ),
            0
        );
        let mut buf = [0u8; 64];
        let mut len = buf.len() as u32;
        assert_ne!(
            LookupPrivilegeNameA(std::ptr::null(), luid.as_ptr(), buf.as_mut_ptr(), &mut len),
            0
        );
        assert_eq!(&buf[..len as usize], b"SeShutdownPrivilege");
        assert_eq!(buf[len as usize], 0);
        let mut court = 4u32;
        assert_eq!(
            LookupPrivilegeNameA(
                std::ptr::null(),
                luid.as_ptr(),
                buf.as_mut_ptr(),
                &mut court
            ),
            0
        );
        assert_eq!(court, 20);

        let (mut wlen, mut lang) = (64u32, 0u32);
        let mut w = [0u16; 64];
        let nom_w: Vec<u16> = "SeShutdownPrivilege\0".encode_utf16().collect();
        assert_ne!(
            LookupPrivilegeDisplayNameW(
                std::ptr::null(),
                nom_w.as_ptr(),
                w.as_mut_ptr(),
                &mut wlen,
                &mut lang
            ),
            0
        );
        let mut alen = buf.len() as u32;
        assert_ne!(
            LookupPrivilegeDisplayNameA(
                std::ptr::null(),
                c"SeShutdownPrivilege".as_ptr().cast(),
                buf.as_mut_ptr(),
                &mut alen,
                &mut lang
            ),
            0
        );
        assert_eq!(alen, wlen);
        assert_eq!(
            String::from_utf8_lossy(&buf[..alen as usize]),
            String::from_utf16_lossy(&w[..wlen as usize])
        );
        assert_eq!(
            LookupPrivilegeDisplayNameA(
                std::ptr::null(),
                c"Inconnu".as_ptr().cast(),
                buf.as_mut_ptr(),
                &mut alen,
                &mut lang
            ),
            0
        );
    }
}

/// #3465 : IsWellKnownSid reconnaît le SID de CreateWellKnownSid et lui seul.
#[test]
fn sid_bien_connu_reconnu() {
    let mut sid = [0u8; 68];
    let mut size = sid.len() as u32;
    // WinBuiltinAdministratorsSid (26).
    assert_eq!(
        unsafe { CreateWellKnownSid(26, std::ptr::null(), sid.as_mut_ptr(), &mut size) },
        1
    );
    unsafe {
        assert_eq!(IsWellKnownSid(sid.as_ptr(), 26), 1);
        assert_eq!(IsWellKnownSid(sid.as_ptr(), 27), 0);
        assert_eq!(IsWellKnownSid(sid.as_ptr(), 9999), 0);
        assert_eq!(IsWellKnownSid(std::ptr::null(), 26), 0);
    }
    assert!(crate::dlls::lookup("advapi32", "IsWellKnownSid").is_some());
    assert!(crate::dlls::lookup("shell32", "SHLoadNonloadedIconOverlayIdentifiers").is_some());
    assert_eq!(
        crate::dlls::shell32::sh_load_nonloaded_icon_overlay_identifiers(),
        0
    );
}
