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
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
const SE_OWNER_DEFAULTED: u16 = 0x0001;
const SE_GROUP_DEFAULTED: u16 = 0x0002;
const SE_SELF_RELATIVE: u16 = 0x8000;

/// Traduit l'échec d'une fonction Win32 de `security.rs` (dernière erreur)
/// en NTSTATUS.
fn status_from_last_error() -> i32 {
    match crate::process::last_error() {
        1337 => STATUS_INVALID_SID,
        1338 | 1340 => STATUS_INVALID_SECURITY_DESCR,
        1344 => STATUS_ALLOTTED_SPACE_EXCEEDED,
        122 => STATUS_BUFFER_TOO_SMALL,
        1305 => STATUS_UNKNOWN_REVISION,
        1361 => STATUS_INVALID_SECURITY_DESCR,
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

// ---------------------------------------------------------------------
// SID (Learn, ntifs.h et wdm.h : RtlIdentifierAuthoritySid, RtlInitializeSid,
// RtlLengthSid, RtlCopySid, RtlEqualSid, RtlEqualPrefixSid,
// RtlSubAuthoritySid, RtlSubAuthorityCountSid, RtlValidSid,
// RtlLengthRequiredSid, RtlAllocateAndInitializeSid, RtlFreeSid). Un SID :
// révision (1), nombre de sous-autorités, autorité sur 6 octets, puis les
// sous-autorités sur 4 octets chacune.

/// Adresse de l'autorité du SID (6 octets après révision et nombre).
pub unsafe extern "win64" fn rtl_identifier_authority_sid(sid: *mut u8) -> *mut u8 {
    sid.add(2)
}

/// Adresse du nombre de sous-autorités.
pub unsafe extern "win64" fn rtl_sub_authority_count_sid(sid: *mut u8) -> *mut u8 {
    sid.add(1)
}

/// Adresse de la sous-autorité `index` ; comme sous Windows, l'indice
/// n'est pas vérifié.
pub unsafe extern "win64" fn rtl_sub_authority_sid(sid: *mut u8, index: u32) -> *mut u32 {
    sid.add(8 + 4 * index as usize) as *mut u32
}

pub extern "win64" fn rtl_length_required_sid(count: u32) -> u32 {
    8 + 4 * count
}

/// Longueur déduite du nombre de sous-autorités, sans autre vérification.
pub unsafe extern "win64" fn rtl_length_sid(sid: *const u8) -> u32 {
    if sid.is_null() {
        return 0;
    }
    8 + 4 * *sid.add(1) as u32
}

pub unsafe extern "win64" fn rtl_valid_sid(sid: *const u8) -> u8 {
    sid_valid(sid) as u8
}

/// Révision 1, nombre et autorité posés ; les sous-autorités sont laissées
/// à l'appelant.
pub unsafe extern "win64" fn rtl_initialize_sid(sid: *mut u8, auth: *const u8, count: u8) -> i32 {
    if sid.is_null() || auth.is_null() || count > 15 {
        return STATUS_INVALID_PARAMETER;
    }
    *sid = 1;
    *sid.add(1) = count;
    std::ptr::copy_nonoverlapping(auth, sid.add(2), 6);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_copy_sid(len: u32, dst: *mut u8, src: *const u8) -> i32 {
    if dst.is_null() || src.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let n = rtl_length_sid(src);
    if len < n {
        return STATUS_BUFFER_TOO_SMALL;
    }
    std::ptr::copy(src, dst, n as usize);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_equal_sid(a: *const u8, b: *const u8) -> u8 {
    if !sid_valid(a) || !sid_valid(b) {
        return 0;
    }
    let n = rtl_length_sid(a) as usize;
    (n == rtl_length_sid(b) as usize
        && std::slice::from_raw_parts(a, n) == std::slice::from_raw_parts(b, n)) as u8
}

/// Même révision, même nombre de sous-autorités, même autorité, et les
/// mêmes sous-autorités sauf la dernière.
pub unsafe extern "win64" fn rtl_equal_prefix_sid(a: *const u8, b: *const u8) -> u8 {
    if !sid_valid(a) || !sid_valid(b) || *a.add(1) != *b.add(1) {
        return 0;
    }
    let count = *a.add(1) as usize;
    let n = 8 + 4 * count.saturating_sub(1);
    (std::slice::from_raw_parts(a, n) == std::slice::from_raw_parts(b, n)) as u8
}

pub unsafe extern "win64" fn rtl_allocate_and_initialize_sid(
    auth: *const u8,
    count: u8,
    s0: u32,
    s1: u32,
    s2: u32,
    s3: u32,
    s4: u32,
    s5: u32,
    s6: u32,
    s7: u32,
    out: *mut *mut u8,
) -> i32 {
    if auth.is_null() || out.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if count > 8 {
        return STATUS_INVALID_SID;
    }
    if security::AllocateAndInitializeSid(auth, count, s0, s1, s2, s3, s4, s5, s6, s7, out) == 0 {
        return STATUS_NO_MEMORY;
    }
    STATUS_SUCCESS
}

/// NULL une fois libéré, comme FreeSid.
pub unsafe extern "win64" fn rtl_free_sid(sid: *mut c_void) -> *mut c_void {
    security::FreeSid(sid)
}

// ---------------------------------------------------------------------
// ACE et descripteurs (Learn, ntifs.h et wdm.h : RtlGetAce,
// RtlAddAccessDeniedAce, RtlAddAccessAllowedAceEx, RtlAddAccessDeniedAceEx,
// Rtl{Get,Set}{Owner,Group}SecurityDescriptor, RtlLengthSecurityDescriptor,
// RtlValidSecurityDescriptor, RtlGetControlSecurityDescriptor,
// RtlAbsoluteToSelfRelativeSD).

pub unsafe extern "win64" fn rtl_get_ace(acl: *const u8, index: u32, ace: *mut *mut u8) -> i32 {
    if acl.is_null() || ace.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    status(security::GetAce(acl, index, ace))
}

pub unsafe extern "win64" fn rtl_add_access_denied_ace(
    acl: *mut u8,
    revision: u32,
    mask: u32,
    sid: *const u8,
) -> i32 {
    rtl_add_access_denied_ace_ex(acl, revision, 0, mask, sid)
}

pub unsafe extern "win64" fn rtl_add_access_allowed_ace_ex(
    acl: *mut u8,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: *const u8,
) -> i32 {
    if let Err(e) = ace_fits(acl, sid) {
        return e;
    }
    status(security::AddAccessAllowedAceEx(
        acl, revision, flags, mask, sid,
    ))
}

pub unsafe extern "win64" fn rtl_add_access_denied_ace_ex(
    acl: *mut u8,
    revision: u32,
    flags: u32,
    mask: u32,
    sid: *const u8,
) -> i32 {
    if let Err(e) = ace_fits(acl, sid) {
        return e;
    }
    status(security::AddAccessDeniedAceEx(
        acl, revision, flags, mask, sid,
    ))
}

/// ACL et SID valables, et place pour une ACE de plus (en-tête de 8
/// octets, SID compris).
unsafe fn ace_fits(acl: *mut u8, sid: *const u8) -> Result<(), i32> {
    if acl.is_null() {
        return Err(STATUS_INVALID_ACL);
    }
    if !sid_valid(sid) {
        return Err(STATUS_INVALID_SID);
    }
    let mut free = std::ptr::null_mut();
    if rtl_first_free_ace(acl, &mut free) == 0 {
        return Err(STATUS_INVALID_ACL);
    }
    let size = std::ptr::read_unaligned(acl.add(2) as *const u16) as usize;
    if free.is_null() || free as usize + 8 + rtl_length_sid(sid) as usize > acl as usize + size {
        return Err(STATUS_ALLOTTED_SPACE_EXCEEDED);
    }
    Ok(())
}

unsafe fn sd_control(sd: *const u8) -> u16 {
    std::ptr::read_unaligned(sd.add(2) as *const u16)
}

/// Descripteur de révision 1 ; `writable` exige en plus la forme absolue.
unsafe fn sd_check(sd: *const u8, writable: bool) -> Result<(), i32> {
    if sd.is_null() {
        return Err(STATUS_INVALID_PARAMETER);
    }
    if *sd != 1 {
        return Err(STATUS_UNKNOWN_REVISION);
    }
    if writable && sd_control(sd) & SE_SELF_RELATIVE != 0 {
        return Err(STATUS_INVALID_SECURITY_DESCR);
    }
    Ok(())
}

unsafe fn set_sd_flag(sd: *mut u8, flag: u16, on: bool) {
    let c = sd_control(sd) & !flag | if on { flag } else { 0 };
    std::ptr::write_unaligned(sd.add(2) as *mut u16, c);
}

pub unsafe extern "win64" fn rtl_get_owner_security_descriptor(
    sd: *const u8,
    owner: *mut *mut u8,
    defaulted: *mut u8,
) -> i32 {
    if let Err(e) = sd_check(sd, false) {
        return e;
    }
    if owner.is_null() || defaulted.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if security::GetSecurityDescriptorOwner(sd, owner, std::ptr::null_mut()) == 0 {
        return status_from_last_error();
    }
    *defaulted = (sd_control(sd) & SE_OWNER_DEFAULTED != 0) as u8;
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_get_group_security_descriptor(
    sd: *const u8,
    group: *mut *mut u8,
    defaulted: *mut u8,
) -> i32 {
    if let Err(e) = sd_check(sd, false) {
        return e;
    }
    if group.is_null() || defaulted.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    if security::GetSecurityDescriptorGroup(sd, group, std::ptr::null_mut()) == 0 {
        return status_from_last_error();
    }
    *defaulted = (sd_control(sd) & SE_GROUP_DEFAULTED != 0) as u8;
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_set_owner_security_descriptor(
    sd: *mut u8,
    owner: *mut u8,
    defaulted: u8,
) -> i32 {
    if let Err(e) = sd_check(sd, true) {
        return e;
    }
    if security::SetSecurityDescriptorOwner(sd, owner, 0) == 0 {
        return status_from_last_error();
    }
    set_sd_flag(sd, SE_OWNER_DEFAULTED, defaulted != 0);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_set_group_security_descriptor(
    sd: *mut u8,
    group: *mut u8,
    defaulted: u8,
) -> i32 {
    if let Err(e) = sd_check(sd, true) {
        return e;
    }
    if security::SetSecurityDescriptorGroup(sd, group, 0) == 0 {
        return status_from_last_error();
    }
    set_sd_flag(sd, SE_GROUP_DEFAULTED, defaulted != 0);
    STATUS_SUCCESS
}

pub unsafe extern "win64" fn rtl_length_security_descriptor(sd: *const u8) -> u32 {
    security::GetSecurityDescriptorLength(sd)
}

pub unsafe extern "win64" fn rtl_valid_security_descriptor(sd: *const u8) -> u8 {
    (security::IsValidSecurityDescriptor(sd) != 0) as u8
}

pub unsafe extern "win64" fn rtl_get_control_security_descriptor(
    sd: *const u8,
    control: *mut u16,
    revision: *mut u32,
) -> i32 {
    if let Err(e) = sd_check(sd, false) {
        return e;
    }
    if control.is_null() || revision.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    *control = sd_control(sd);
    *revision = *sd as u32;
    STATUS_SUCCESS
}

/// Copie autonome d'un descripteur absolu ; STATUS_BUFFER_TOO_SMALL avec
/// la taille nécessaire dans `*len` quand le tampon ne suffit pas.
pub unsafe extern "win64" fn rtl_absolute_to_self_relative_sd(
    abs: *const u8,
    rel: *mut u8,
    len: *mut u32,
) -> i32 {
    if let Err(e) = sd_check(abs, true) {
        return e;
    }
    if len.is_null() {
        return STATUS_INVALID_PARAMETER;
    }
    let given = *len;
    if crate::dlls::chromium_win32::MakeSelfRelativeSD(abs, rel, len) != 0 {
        return STATUS_SUCCESS;
    }
    // Taille rendue dans `*len` : le tampon manquait (sans passer par la
    // dernière erreur, absente hors d'un fil Windows).
    if rel.is_null() || *len > given {
        return STATUS_BUFFER_TOO_SMALL;
    }
    status_from_last_error()
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "NtAdjustPrivilegesToken" => fn nt_adjust_privileges_token,
        "ZwAdjustPrivilegesToken" => fn nt_adjust_privileges_token,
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
        "NtOpenSymbolicLinkObject" => fn crate::dlls::object_directory::nt_open_symbolic_link_object,
        "NtQuerySymbolicLinkObject" => fn crate::dlls::object_directory::nt_query_symbolic_link_object,
        "NtAllocateLocallyUniqueId" => fn nt_allocate_locally_unique_id,
        "RtlConvertSidToUnicodeString" => fn rtl_convert_sid_to_unicode_string,
        "RtlIdentifierAuthoritySid" => fn rtl_identifier_authority_sid,
        "RtlSubAuthorityCountSid" => fn rtl_sub_authority_count_sid,
        "RtlSubAuthoritySid" => fn rtl_sub_authority_sid,
        "RtlLengthRequiredSid" => fn rtl_length_required_sid,
        "RtlLengthSid" => fn rtl_length_sid,
        "RtlValidSid" => fn rtl_valid_sid,
        "RtlInitializeSid" => fn rtl_initialize_sid,
        "RtlCopySid" => fn rtl_copy_sid,
        "RtlEqualSid" => fn rtl_equal_sid,
        "RtlEqualPrefixSid" => fn rtl_equal_prefix_sid,
        "RtlAllocateAndInitializeSid" => fn rtl_allocate_and_initialize_sid,
        "RtlFreeSid" => fn rtl_free_sid,
        "RtlGetAce" => fn rtl_get_ace,
        "RtlAddAccessDeniedAce" => fn rtl_add_access_denied_ace,
        "RtlAddAccessAllowedAceEx" => fn rtl_add_access_allowed_ace_ex,
        "RtlAddAccessDeniedAceEx" => fn rtl_add_access_denied_ace_ex,
        "RtlGetOwnerSecurityDescriptor" => fn rtl_get_owner_security_descriptor,
        "RtlGetGroupSecurityDescriptor" => fn rtl_get_group_security_descriptor,
        "RtlSetOwnerSecurityDescriptor" => fn rtl_set_owner_security_descriptor,
        "RtlSetGroupSecurityDescriptor" => fn rtl_set_group_security_descriptor,
        "RtlLengthSecurityDescriptor" => fn rtl_length_security_descriptor,
        "RtlValidSecurityDescriptor" => fn rtl_valid_security_descriptor,
        "RtlGetControlSecurityDescriptor" => fn rtl_get_control_security_descriptor,
        "RtlAbsoluteToSelfRelativeSD" => fn rtl_absolute_to_self_relative_sd,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034u32 as i32;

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
            let nom: Vec<u16> = "\\Inconnu".encode_utf16().collect();
            let mut us = [0u8; 16];
            us[0..2].copy_from_slice(&((nom.len() * 2) as u16).to_le_bytes());
            us[8..16].copy_from_slice(&(nom.as_ptr() as usize).to_le_bytes());
            let mut oa = [0u8; 48];
            oa[16..24].copy_from_slice(&(us.as_ptr() as usize).to_le_bytes());
            assert_eq!(
                crate::dlls::object_directory::nt_open_symbolic_link_object(&mut h, 1, oa.as_ptr()),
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
            "NtQuerySymbolicLinkObject",
            "NtAllocateLocallyUniqueId",
            "RtlConvertSidToUnicodeString",
        ] {
            assert!(e.contains_key(nom), "{nom}");
        }
    }

    /// Le groupe SID : autorité, nombre, sous-autorités, longueur, copie,
    /// égalité et préfixe, allocation, avec des BOOLEAN d'un octet.
    #[test]
    fn groupe_sid() {
        unsafe {
            let mut sid = ADMINS;
            let p = sid.as_mut_ptr();
            assert_eq!(rtl_identifier_authority_sid(p), p.add(2));
            assert_eq!(*rtl_identifier_authority_sid(p).add(5), 5);
            assert_eq!(*rtl_sub_authority_count_sid(p), 2);
            assert_eq!(std::ptr::read_unaligned(rtl_sub_authority_sid(p, 1)), 544);
            assert_eq!(rtl_length_sid(p), 16);
            assert_eq!(rtl_length_required_sid(2), 16);
            assert_eq!(rtl_valid_sid(p), 1);

            let mut built = [0u8; 16];
            let nt = [0u8, 0, 0, 0, 0, 5];
            assert_eq!(
                rtl_initialize_sid(built.as_mut_ptr(), nt.as_ptr(), 2),
                STATUS_SUCCESS
            );
            std::ptr::write_unaligned(rtl_sub_authority_sid(built.as_mut_ptr(), 0), 32);
            std::ptr::write_unaligned(rtl_sub_authority_sid(built.as_mut_ptr(), 1), 544);
            assert_eq!(built, ADMINS);
            assert_eq!(
                rtl_initialize_sid(built.as_mut_ptr(), nt.as_ptr(), 16),
                STATUS_INVALID_PARAMETER
            );

            let mut copy = [0u8; 16];
            assert_eq!(
                rtl_copy_sid(15, copy.as_mut_ptr(), p),
                STATUS_BUFFER_TOO_SMALL
            );
            assert_eq!(rtl_copy_sid(16, copy.as_mut_ptr(), p), STATUS_SUCCESS);
            assert_eq!(rtl_equal_sid(copy.as_ptr(), p), 1);
            // S-1-5-32-545 : même préfixe, SID différent.
            copy[12] = 0x21;
            assert_eq!(rtl_equal_sid(copy.as_ptr(), p), 0);
            assert_eq!(rtl_equal_prefix_sid(copy.as_ptr(), p), 1);
            copy[8] = 33;
            assert_eq!(rtl_equal_prefix_sid(copy.as_ptr(), p), 0);

            let mut alloc = std::ptr::null_mut();
            assert_eq!(
                rtl_allocate_and_initialize_sid(
                    nt.as_ptr(),
                    2,
                    32,
                    544,
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    &mut alloc
                ),
                STATUS_SUCCESS
            );
            assert_eq!(rtl_equal_sid(alloc, p), 1);
            assert!(rtl_free_sid(alloc as *mut c_void).is_null());
            assert_eq!(
                rtl_allocate_and_initialize_sid(nt.as_ptr(), 9, 0, 0, 0, 0, 0, 0, 0, 0, &mut alloc),
                STATUS_INVALID_SID
            );
        }
    }

    /// RtlGetAce et propriétaire/groupe d'un descripteur absolu, avec leurs
    /// indicateurs « par défaut », puis la forme autonome.
    #[test]
    fn ace_proprietaire_et_groupe() {
        unsafe {
            let mut sid = ADMINS;
            let mut acl = [0u8; 64];
            assert_eq!(rtl_create_acl(acl.as_mut_ptr(), 64, 2), STATUS_SUCCESS);
            assert_eq!(
                rtl_add_access_allowed_ace(acl.as_mut_ptr(), 2, 0x1F_0FFF, sid.as_ptr()),
                STATUS_SUCCESS
            );
            assert_eq!(
                rtl_add_access_denied_ace(acl.as_mut_ptr(), 2, 0x1, sid.as_ptr()),
                STATUS_SUCCESS
            );
            let mut ace = std::ptr::null_mut();
            assert_eq!(rtl_get_ace(acl.as_ptr(), 1, &mut ace), STATUS_SUCCESS);
            assert_eq!(ace, acl.as_mut_ptr().add(8 + 24));
            assert_eq!(*ace, 1); // ACCESS_DENIED_ACE_TYPE
            assert_eq!(
                rtl_get_ace(acl.as_ptr(), 2, &mut ace),
                STATUS_INVALID_PARAMETER
            );
            assert_eq!(
                rtl_add_access_allowed_ace_ex(acl.as_mut_ptr(), 2, 0, 1, sid.as_ptr()),
                STATUS_ALLOTTED_SPACE_EXCEEDED
            );

            let mut sd = [0u64; 5];
            let d = sd.as_mut_ptr() as *mut u8;
            assert_eq!(rtl_create_security_descriptor(d, 1), STATUS_SUCCESS);
            let mut owner = std::ptr::null_mut();
            let mut defaulted = 7u8;
            assert_eq!(
                rtl_get_owner_security_descriptor(d, &mut owner, &mut defaulted),
                STATUS_SUCCESS
            );
            assert!(owner.is_null());
            assert_eq!(defaulted, 0);
            assert_eq!(
                rtl_set_owner_security_descriptor(d, sid.as_mut_ptr(), 1),
                STATUS_SUCCESS
            );
            assert_eq!(
                rtl_set_group_security_descriptor(d, sid.as_mut_ptr(), 0),
                STATUS_SUCCESS
            );
            assert_eq!(
                rtl_get_owner_security_descriptor(d, &mut owner, &mut defaulted),
                STATUS_SUCCESS
            );
            assert_eq!((owner, defaulted), (sid.as_mut_ptr(), 1));
            let mut group = std::ptr::null_mut();
            assert_eq!(
                rtl_get_group_security_descriptor(d, &mut group, &mut defaulted),
                STATUS_SUCCESS
            );
            assert_eq!((group, defaulted), (sid.as_mut_ptr(), 0));
            let (mut control, mut revision) = (0u16, 0u32);
            assert_eq!(
                rtl_get_control_security_descriptor(d, &mut control, &mut revision),
                STATUS_SUCCESS
            );
            assert_eq!(
                (control & SE_OWNER_DEFAULTED, revision),
                (SE_OWNER_DEFAULTED, 1)
            );
            assert_eq!(rtl_valid_security_descriptor(d), 1);

            let mut len = 0u32;
            assert_eq!(
                rtl_absolute_to_self_relative_sd(d, std::ptr::null_mut(), &mut len),
                STATUS_BUFFER_TOO_SMALL
            );
            assert_eq!(len, 20 + 16 + 16);
            let mut rel = vec![0u8; len as usize];
            assert_eq!(
                rtl_absolute_to_self_relative_sd(d, rel.as_mut_ptr(), &mut len),
                STATUS_SUCCESS
            );
            assert_eq!(rtl_length_security_descriptor(rel.as_ptr()), len);
            assert_eq!(
                rtl_set_owner_security_descriptor(rel.as_mut_ptr(), sid.as_mut_ptr(), 0),
                STATUS_INVALID_SECURITY_DESCR
            );
            assert_eq!(
                rtl_get_owner_security_descriptor(rel.as_ptr(), &mut owner, &mut defaulted),
                STATUS_SUCCESS
            );
            assert_eq!(rtl_equal_sid(owner, sid.as_ptr()), 1);
            assert_eq!(
                rtl_get_owner_security_descriptor(d.add(1), &mut owner, &mut defaulted),
                STATUS_UNKNOWN_REVISION
            );
        }
    }
}
