//! Fonctions de sécurité de ntdll appelées par le runtime msys2 de Git pour
//! Windows (mintty, cygpath, bash) dès son démarrage : jeton, ACL,
//! descripteurs de sécurité, LUID, SID en texte, majuscule d'un caractère.
//!
//! Sources : Microsoft Learn (ntifs.h, ntddk.h, wdm.h pour les routines Rtl
//! et Zw de même nom, et leurs équivalents Win32 FindFirstFreeAce,
//! AdjustTokenPrivileges). Les routines Rtl rendent un NTSTATUS là où leurs
//! équivalents Win32 rendent un BOOL : elles s'appuient sur les mêmes
//! fonctions de `security.rs` et traduisent l'erreur. Les paramètres
//! BOOLEAN font un octet (`u8`), dans un registre comme en mémoire.

use std::ffi::c_void;

use crate::dlls::security;

const STATUS_SUCCESS: i32 = 0;
const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;
const STATUS_NO_MEMORY: i32 = 0xC000_0017u32 as i32;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;
const STATUS_UNKNOWN_REVISION: i32 = 0xC000_0058u32 as i32;
const STATUS_INVALID_SID: i32 = 0xC000_0078u32 as i32;
const STATUS_ALLOTTED_SPACE_EXCEEDED: i32 = 0xC000_0099u32 as i32;
const STATUS_INVALID_SECURITY_DESCR: i32 = 0xC000_0079u32 as i32;
const STATUS_INVALID_ACL: i32 = 0xC000_0077u32 as i32;
const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;

/// Traduit l'échec d'une fonction Win32 de `security.rs` (dernière erreur)
/// en NTSTATUS.
fn status_from_last_error() -> i32 {
    match crate::process::last_error() {
        1337 => STATUS_INVALID_SID,
        1338 | 1340 => STATUS_INVALID_SECURITY_DESCR,
        1344 => STATUS_ALLOTTED_SPACE_EXCEEDED,
        _ => STATUS_INVALID_PARAMETER,
    }
}

fn status(ok: i32) -> i32 {
    if ok != 0 {
        STATUS_SUCCESS
    } else {
        status_from_last_error()
    }
}

/// Le SID est-il bien formé (révision 1, au plus 15 sous-autorités) ?
unsafe fn sid_valid(sid: *const u8) -> bool {
    !sid.is_null() && *sid == 1 && *sid.add(1) <= 15
}

/// NtAdjustPrivilegesToken (Learn, ZwAdjustPrivilegesToken) : Winlux ne
/// restreint aucun privilège, l'ajustement réussit toujours, comme
/// AdjustTokenPrivileges.
pub unsafe extern "win64" fn nt_adjust_privileges_token(
    token: usize,
    disable_all: u8,
    new: *const c_void,
    len: u32,
    prev: *mut c_void,
    ret: *mut u32,
) -> i32 {
    security::AdjustTokenPrivileges(token, disable_all as i32, new, len, prev, ret);
    STATUS_SUCCESS
}

/// NtSetInformationToken (Learn, ZwSetInformationToken) : accepté, comme
/// SetTokenInformation ; le jeton Winlux est unique et ne change pas.
pub unsafe extern "win64" fn nt_set_information_token(
    token: usize,
    class: u32,
    info: usize,
    len: u32,
) -> i32 {
    security::SetTokenInformation(token, class, info, len);
    STATUS_SUCCESS
}

/// NtSetSecurityObject (Learn, ZwSetSecurityObject) : accepté, comme
/// SetKernelObjectSecurity. Winlux ne garde pas de descripteur par objet.
/// Le runtime msys2 en pose un sur son propre processus au démarrage.
pub unsafe extern "win64" fn nt_set_security_object(handle: usize, info: u32, sd: usize) -> i32 {
    if sd == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    security::SetKernelObjectSecurity(handle, info, sd);
    STATUS_SUCCESS
}

/// RtlCreateAcl(Acl, AclLength, AclRevision) : ACL vide (Learn, ntifs.h).
pub unsafe extern "win64" fn rtl_create_acl(acl: *mut u8, len: u32, revision: u32) -> i32 {
    if acl.is_null() || len < 8 {
        return STATUS_INVALID_PARAMETER;
    }
    if !(2..=4).contains(&revision) {
        return STATUS_INVALID_PARAMETER;
    }
    status(security::InitializeAcl(acl, len, revision))
}

/// RtlAddAccessAllowedAce(Acl, AceRevision, AccessMask, Sid) (Learn,
/// ntifs.h) : ajoute l'ACE à la fin de l'ACL.
pub unsafe extern "win64" fn rtl_add_access_allowed_ace(
    acl: *mut u8,
    revision: u32,
    mask: u32,
    sid: *const u8,
) -> i32 {
    if !sid_valid(sid) {
        return STATUS_INVALID_SID;
    }
    if acl.is_null() {
        return STATUS_INVALID_ACL;
    }
    let mut libre = std::ptr::null_mut();
    if rtl_first_free_ace(acl, &mut libre) == 0 {
        return STATUS_INVALID_ACL;
    }
    let size = std::ptr::read_unaligned(acl.add(2) as *const u16) as usize;
    let besoin = 8 + 8 + 4 * *sid.add(1) as usize;
    if libre.is_null() || libre as usize - acl as usize + besoin > size {
        return STATUS_ALLOTTED_SPACE_EXCEEDED;
    }
    status(security::AddAccessAllowedAce(acl, revision, mask, sid))
}

/// RtlFirstFreeAce(Acl, FirstFree) : comme FindFirstFreeAce (Learn,
/// securitybaseapi.h), donne l'adresse du premier octet libre de l'ACL,
/// juste après la dernière ACE, et NULL s'il n'en reste aucun. Rend FALSE
/// si l'ACL est invalide.
pub unsafe extern "win64" fn rtl_first_free_ace(acl: *const u8, first: *mut *mut u8) -> u8 {
    if acl.is_null() || first.is_null() || !(2..=4).contains(&*acl) {
        return 0;
    }
    let size = std::ptr::read_unaligned(acl.add(2) as *const u16) as usize;
    let count = std::ptr::read_unaligned(acl.add(4) as *const u16) as usize;
    let mut end = 8usize;
    for _ in 0..count {
        if end + 4 > size {
            return 0;
        }
        let len = std::ptr::read_unaligned(acl.add(end + 2) as *const u16) as usize;
        if len < 4 {
            return 0;
        }
        end += len;
    }
    if end > size {
        return 0;
    }
    *first = if end < size {
        acl.add(end) as *mut u8
    } else {
        std::ptr::null_mut()
    };
    1
}

/// RtlCreateSecurityDescriptor(SecurityDescriptor, Revision) (Learn,
/// wdm.h) : descripteur absolu vide ; révision 1 seulement.
pub unsafe extern "win64" fn rtl_create_security_descriptor(sd: *mut u8, revision: u32) -> i32 {
    if revision != 1 {
        return STATUS_UNKNOWN_REVISION;
    }
    if sd.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    status(security::InitializeSecurityDescriptor(sd, revision))
}

/// RtlSetDaclSecurityDescriptor(SecurityDescriptor, DaclPresent, Dacl,
/// DaclDefaulted) (Learn, wdm.h).
pub unsafe extern "win64" fn rtl_set_dacl_security_descriptor(
    sd: *mut u8,
    present: u8,
    dacl: *mut u8,
    defaulted: u8,
) -> i32 {
    if sd.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if *sd != 1 {
        return STATUS_UNKNOWN_REVISION;
    }
    status(security::SetSecurityDescriptorDacl(
        sd,
        present as i32,
        dacl,
        defaulted as i32,
    ))
}

/// RtlGetDaclSecurityDescriptor(SecurityDescriptor, DaclPresent, Dacl,
/// DaclDefaulted) (Learn, ntifs.h) : les deux indicateurs sont des BOOLEAN
/// d'un octet.
pub unsafe extern "win64" fn rtl_get_dacl_security_descriptor(
    sd: *const u8,
    present: *mut u8,
    dacl: *mut *mut u8,
    defaulted: *mut u8,
) -> i32 {
    if sd.is_null() || present.is_null() || dacl.is_null() || defaulted.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if *sd != 1 {
        return STATUS_UNKNOWN_REVISION;
    }
    let (mut p, mut d) = (0i32, 0i32);
    let ok = security::GetSecurityDescriptorDacl(sd, &mut p, dacl, &mut d);
    if ok == 0 {
        return status_from_last_error();
    }
    *present = (p != 0) as u8;
    *defaulted = (d != 0) as u8;
    if p == 0 {
        *dacl = std::ptr::null_mut();
    }
    STATUS_SUCCESS
}

/// RtlUpcaseUnicodeChar(SourceCharacter) (Learn, wdm.h) : la majuscule du
/// caractère quand elle tient en un seul caractère UTF-16, le caractère
/// lui-même sinon.
pub extern "win64" fn rtl_upcase_unicode_char(c: u16) -> u16 {
    let Some(ch) = char::from_u32(c as u32) else {
        return c;
    };
    let mut up = ch.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) if (u as u32) <= 0xFFFF => u as u32 as u16,
        _ => c,
    }
}

/// NtAllocateLocallyUniqueId(Luid) (Learn, ZwAllocateLocallyUniqueId).
pub unsafe extern "win64" fn nt_allocate_locally_unique_id(luid: *mut u64) -> i32 {
    if luid.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    crate::dlls::wpf_native::allocate_locally_unique_id(luid);
    STATUS_SUCCESS
}

/// RtlConvertSidToUnicodeString(UnicodeString, Sid,
/// AllocateDestinationString) (Learn, ntifs.h) : forme « S-1-… » du SID.
/// Alloué, le tampon se libère par RtlFreeUnicodeString ; fourni, il doit
/// pouvoir contenir le texte et son zéro final.
pub unsafe extern "win64" fn rtl_convert_sid_to_unicode_string(
    dst: *mut u8,
    sid: *const u8,
    alloc: u8,
) -> i32 {
    if dst.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if !sid_valid(sid) {
        return STATUS_INVALID_SID;
    }
    let bytes = std::slice::from_raw_parts(sid, 8 + 4 * *sid.add(1) as usize);
    let Some(text) = security::sid_text(bytes) else {
        return STATUS_INVALID_SID;
    };
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let len = ((wide.len() - 1) * 2) as u16;
    let max = (wide.len() * 2) as u16;
    let buf = if alloc != 0 {
        let p = crate::dlls::kernel32::heap_alloc(0, 0, max as usize) as *mut u16;
        if p.is_null() {
            return STATUS_NO_MEMORY;
        }
        std::ptr::write_unaligned(dst.add(2) as *mut u16, max);
        std::ptr::write_unaligned(dst.add(8) as *mut *mut u16, p);
        p
    } else {
        let have = std::ptr::read_unaligned(dst.add(2) as *const u16);
        let p = std::ptr::read_unaligned(dst.add(8) as *const *mut u16);
        if p.is_null() || have < max {
            return STATUS_BUFFER_OVERFLOW;
        }
        p
    };
    std::ptr::copy_nonoverlapping(wide.as_ptr(), buf, wide.len());
    std::ptr::write_unaligned(dst as *mut u16, len);
    STATUS_SUCCESS
}

/// NtOpenSymbolicLinkObject(LinkHandle, DesiredAccess, ObjectAttributes)
/// (Learn, ZwOpenSymbolicLinkObject). Winlux n'a pas d'espace de noms
/// d'objets ni de lien symbolique d'objet : le nom est introuvable, ce que
/// l'appelant sait traiter. Le refus est journalisé avec le nom.
pub unsafe extern "win64" fn nt_open_symbolic_link_object(
    handle: *mut usize,
    _access: u32,
    attrs: *const u8,
) -> i32 {
    if handle.is_null() || attrs.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let name = std::ptr::read_unaligned(attrs.add(0x10) as *const *const u8);
    let text = if name.is_null() {
        String::new()
    } else {
        let len = std::ptr::read_unaligned(name as *const u16) as usize / 2;
        let buf = std::ptr::read_unaligned(name.add(8) as *const *const u16);
        if buf.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(buf, len))
        }
    };
    crate::log_warn!(
        "process",
        "NtOpenSymbolicLinkObject : lien « {text} » inconnu de Winlux"
    );
    STATUS_OBJECT_NAME_NOT_FOUND
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "NtAdjustPrivilegesToken" => fn nt_adjust_privileges_token,
        "NtSetInformationToken" => fn nt_set_information_token,
        "NtSetSecurityObject" => fn nt_set_security_object,
        "RtlCreateAcl" => fn rtl_create_acl,
        "RtlAddAccessAllowedAce" => fn rtl_add_access_allowed_ace,
        "RtlFirstFreeAce" => fn rtl_first_free_ace,
        "RtlCreateSecurityDescriptor" => fn rtl_create_security_descriptor,
        "RtlSetDaclSecurityDescriptor" => fn rtl_set_dacl_security_descriptor,
        "RtlGetDaclSecurityDescriptor" => fn rtl_get_dacl_security_descriptor,
        "RtlUpcaseUnicodeChar" => fn rtl_upcase_unicode_char,
        "NtCreateDirectoryObject" => fn crate::dlls::object_directory::nt_create_directory_object,
        "NtOpenSymbolicLinkObject" => fn nt_open_symbolic_link_object,
        "NtAllocateLocallyUniqueId" => fn nt_allocate_locally_unique_id,
        "RtlConvertSidToUnicodeString" => fn rtl_convert_sid_to_unicode_string,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SID S-1-5-32-544 (Administrateurs).
    const ADMINS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];

    /// Le parcours de msys2 au démarrage : ACL, ACE, premier octet libre,
    /// descripteur, DACL posée puis relue, avec des BOOLEAN d'un octet.
    #[test]
    fn acl_et_descripteur_comme_msys2() {
        let mut acl = [0u8; 64];
        unsafe {
            assert_eq!(rtl_create_acl(acl.as_mut_ptr(), 64, 2), STATUS_SUCCESS);
            let mut libre = std::ptr::null_mut();
            assert_eq!(rtl_first_free_ace(acl.as_ptr(), &mut libre), 1);
            assert_eq!(libre, acl.as_mut_ptr().add(8));
            assert_eq!(
                rtl_add_access_allowed_ace(acl.as_mut_ptr(), 2, 0x1F_0FFF, ADMINS.as_ptr()),
                STATUS_SUCCESS
            );
            assert_eq!(rtl_first_free_ace(acl.as_ptr(), &mut libre), 1);
            assert_eq!(libre, acl.as_mut_ptr().add(8 + 8 + 16));
            assert_eq!(
                rtl_add_access_allowed_ace(acl.as_mut_ptr(), 2, 1, ADMINS.as_ptr()),
                STATUS_SUCCESS
            );
            // 64 octets : 8 d'en-tête + 2 × 24, plus de place pour une 3e.
            assert_eq!(
                rtl_add_access_allowed_ace(acl.as_mut_ptr(), 2, 1, ADMINS.as_ptr()),
                STATUS_ALLOTTED_SPACE_EXCEEDED
            );
            let mut pleine = [0u8; 32];
            rtl_create_acl(pleine.as_mut_ptr(), 32, 2);
            rtl_add_access_allowed_ace(pleine.as_mut_ptr(), 2, 1, ADMINS.as_ptr());
            assert_eq!(rtl_first_free_ace(pleine.as_ptr(), &mut libre), 1);
            assert!(libre.is_null());
            assert_eq!(rtl_first_free_ace([9u8; 8].as_ptr(), &mut libre), 0);
            assert_eq!(
                rtl_add_access_allowed_ace(acl.as_mut_ptr(), 2, 1, [7u8; 8].as_ptr()),
                STATUS_INVALID_SID
            );

            let mut sd = [0u8; 40];
            assert_eq!(
                rtl_create_security_descriptor(sd.as_mut_ptr(), 2),
                STATUS_UNKNOWN_REVISION
            );
            assert_eq!(
                rtl_create_security_descriptor(sd.as_mut_ptr(), 1),
                STATUS_SUCCESS
            );
            assert_eq!(
                rtl_set_dacl_security_descriptor(sd.as_mut_ptr(), 1, acl.as_mut_ptr(), 0),
                STATUS_SUCCESS
            );
            // Octets 0xFF autour des BOOLEAN : seul le premier doit changer.
            let mut present = [0xFFu8; 2];
            let mut defaut = [0xFFu8; 2];
            let mut dacl = std::ptr::null_mut();
            assert_eq!(
                rtl_get_dacl_security_descriptor(
                    sd.as_ptr(),
                    present.as_mut_ptr(),
                    &mut dacl,
                    defaut.as_mut_ptr()
                ),
                STATUS_SUCCESS
            );
            assert_eq!(present, [1, 0xFF]);
            assert_eq!(defaut, [0, 0xFF]);
            assert_eq!(dacl, acl.as_mut_ptr());
        }
    }

    #[test]
    fn sid_en_texte_et_luid() {
        unsafe {
            let mut us = [0u8; 16];
            assert_eq!(
                rtl_convert_sid_to_unicode_string(us.as_mut_ptr(), ADMINS.as_ptr(), 1),
                STATUS_SUCCESS
            );
            let len = u16::from_le_bytes([us[0], us[1]]) as usize / 2;
            let buf = std::ptr::read_unaligned(us.as_ptr().add(8) as *const *const u16);
            let texte = String::from_utf16_lossy(std::slice::from_raw_parts(buf, len));
            assert_eq!(texte, "S-1-5-32-544");
            crate::dlls::ntdll::rtl_free_unicode_string(us.as_mut_ptr());

            let mut petit = [0u16; 4];
            let mut us = [0u8; 16];
            us[2..4].copy_from_slice(&8u16.to_le_bytes());
            us[8..16].copy_from_slice(&(petit.as_mut_ptr() as usize).to_le_bytes());
            assert_eq!(
                rtl_convert_sid_to_unicode_string(us.as_mut_ptr(), ADMINS.as_ptr(), 0),
                STATUS_BUFFER_OVERFLOW
            );

            let (mut a, mut b) = (0u64, 0u64);
            assert_eq!(nt_allocate_locally_unique_id(&mut a), STATUS_SUCCESS);
            assert_eq!(nt_allocate_locally_unique_id(&mut b), STATUS_SUCCESS);
            assert_ne!(a, b);
        }
    }

    #[test]
    fn majuscule_jeton_et_objets() {
        assert_eq!(rtl_upcase_unicode_char('a' as u16), 'A' as u16);
        assert_eq!(rtl_upcase_unicode_char('é' as u16), 'É' as u16);
        assert_eq!(rtl_upcase_unicode_char('1' as u16), '1' as u16);
        // « ß » devient « SS » : deux caractères, il reste tel quel.
        assert_eq!(rtl_upcase_unicode_char('ß' as u16), 'ß' as u16);
        assert_eq!(rtl_upcase_unicode_char(0xD800), 0xD800);
        unsafe {
            let mut ret = 7u32;
            assert_eq!(
                nt_adjust_privileges_token(
                    1,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null_mut(),
                    &mut ret
                ),
                STATUS_SUCCESS
            );
            assert_eq!(nt_set_information_token(1, 1, 0, 0), STATUS_SUCCESS);
            let mut sd = [0u8; 40];
            rtl_create_security_descriptor(sd.as_mut_ptr(), 1);
            assert_eq!(
                nt_set_security_object(usize::MAX, 4, sd.as_ptr() as usize),
                STATUS_SUCCESS
            );
            let mut h = 0usize;
            let nom: Vec<u16> = "\\??\\C:".encode_utf16().collect();
            let mut us = [0u8; 16];
            us[0..2].copy_from_slice(&((nom.len() * 2) as u16).to_le_bytes());
            us[8..16].copy_from_slice(&(nom.as_ptr() as usize).to_le_bytes());
            let mut oa = [0u8; 48];
            oa[16..24].copy_from_slice(&(us.as_ptr() as usize).to_le_bytes());
            assert_eq!(
                nt_open_symbolic_link_object(&mut h, 1, oa.as_ptr()),
                STATUS_OBJECT_NAME_NOT_FOUND
            );
        }
        let e = exports();
        for nom in [
            "NtAdjustPrivilegesToken",
            "NtSetInformationToken",
            "RtlCreateAcl",
            "RtlAddAccessAllowedAce",
            "RtlFirstFreeAce",
            "RtlCreateSecurityDescriptor",
            "RtlSetDaclSecurityDescriptor",
            "RtlGetDaclSecurityDescriptor",
            "RtlUpcaseUnicodeChar",
            "NtCreateDirectoryObject",
            "NtOpenSymbolicLinkObject",
            "NtAllocateLocallyUniqueId",
            "RtlConvertSidToUnicodeString",
        ] {
            assert!(e.contains_key(nom), "{nom}");
        }
    }
}
