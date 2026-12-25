//! SSPI (secur32.dll, sspicli.dll) des programmes x86 : Schannel en 32 bits.
//!
//! `InitSecurityInterfaceA/W` rendait aux programmes x86 la table
//! `SecurityFunctionTable` du runtime 64 bits : des pointeurs de 8 octets
//! lus par paires de 4. Le premier appel par la table (libcurl en Schannel,
//! lanceur de Minecraft) sautait à la moitié haute d'une adresse et le
//! programme plantait (EIP = 0x56f3…).
//!
//! Ici, la table rendue est faite de passerelles x86, et chaque fonction
//! recopie les structures à la disposition x86 (sspi.h, minschannel.h et
//! schannel.h du SDK Windows public) avant d'appeler Schannel :
//!
//! | structure | x86 | x64 |
//! |---|---|---|
//! | SecHandle (CredHandle, CtxtHandle) | 2 × 4 | 2 × 8 |
//! | SecBuffer | cbBuffer, BufferType, pvBuffer : 12 | 16 |
//! | SecBufferDesc | ulVersion, cBuffers, pBuffers : 12 | 16 |
//! | SecPkgInfo | 20 (Name à +12, Comment à +16) | 32 |
//! | SCHANNEL_CRED (v4) | dwFlags à +48 | dwFlags à +72 |
//! | SCH_CREDENTIALS (v5) | dwFlags à +32 | dwFlags à +52 |
//!
//! Tout ce que Schannel alloue (jetons ISC_REQ_ALLOCATE_MEMORY, SecPkgInfo)
//! vient de malloc, sous la limite des programmes x86 (`reserve_high`).
//! Le contexte de certificat distant (SECPKG_ATTR_REMOTE_CERT_CONTEXT) est
//! un CERT_CONTEXT 64 bits : il n'est pas rendu en 32 bits
//! (SEC_E_UNSUPPORTED_FUNCTION), et les certificats clients d'un programme
//! x86 sont ignorés. La vérification du serveur par Schannel reste faite.

use super::crt::{Fix, Override};
use super::{rd, wr};
use crate::dlls::schannel::{SecBuffer, SecBufferDesc, SecHandle};
use crate::dlls::secur32 as s;

const SEC_E_UNSUPPORTED_FUNCTION: u32 = 0x8009_0302;
const SEC_E_INVALID_HANDLE: u32 = 0x8009_0301;
const SEC_E_SECPKG_NOT_FOUND: u32 = 0x8009_0305;
const SEC_E_INSUFFICIENT_MEMORY: u32 = 0x8009_0300;
const SEC_E_INTERNAL_ERROR: u32 = 0x8009_0304;
const SECPKG_ATTR_REMOTE_CERT_CONTEXT: u32 = 0x53;

/// Poignée x86 (deux mots) lue en SecHandle 64 bits ; nulle reste nulle.
unsafe fn handle_in(p: u32, h: &mut SecHandle) -> *mut SecHandle {
    if p == 0 {
        return std::ptr::null_mut();
    }
    h.lower = rd(p) as usize;
    h.upper = rd(p + 4) as usize;
    h
}

unsafe fn handle_out(p: u32, h: &SecHandle) {
    if p != 0 {
        wr(p, h.lower as u32);
        wr(p + 4, h.upper as u32);
    }
}

/// Copie 64 bits d'un SecBufferDesc x86 ; `bufs` garde les SecBuffer.
struct Desc {
    x86: u32,
    desc: SecBufferDesc,
    bufs: Vec<SecBuffer>,
}

impl Desc {
    unsafe fn new(p: u32) -> Option<Box<Desc>> {
        if p == 0 {
            return None;
        }
        let count = rd(p + 4) as usize;
        let arr = rd(p + 8);
        let bufs: Vec<SecBuffer> = (0..count)
            .map(|i| {
                let b = arr + 12 * i as u32;
                SecBuffer {
                    cb: rd(b),
                    ty: rd(b + 4),
                    pv: rd(b + 8) as usize as *mut u8,
                }
            })
            .collect();
        let mut d = Box::new(Desc {
            x86: p,
            desc: SecBufferDesc {
                version: rd(p),
                count: count as u32,
                buffers: std::ptr::null_mut(),
            },
            bufs,
        });
        d.desc.buffers = if arr == 0 {
            std::ptr::null_mut()
        } else {
            d.bufs.as_mut_ptr()
        };
        Some(d)
    }

    fn ptr(d: &mut Option<Box<Desc>>) -> *mut SecBufferDesc {
        d.as_mut()
            .map_or(std::ptr::null_mut(), |d| &mut d.desc as *mut SecBufferDesc)
    }

    /// Recopie cbBuffer, BufferType et pvBuffer dans les SecBuffer x86.
    /// Faux si un pointeur rendu dépasse 4 Go (il ne peut pas être rendu).
    unsafe fn back(d: &Option<Box<Desc>>) -> bool {
        let Some(d) = d else { return true };
        let arr = rd(d.x86 + 8);
        if arr == 0 {
            return true;
        }
        let mut ok = true;
        for (i, b) in d.bufs.iter().enumerate() {
            let at = arr + 12 * i as u32;
            let pv = b.pv as usize;
            if pv > u32::MAX as usize {
                ok = false;
            }
            wr(at, b.cb);
            wr(at + 4, b.ty);
            wr(at + 8, pv as u32);
        }
        ok
    }
}

fn wide_arg(p: u32) -> *const u16 {
    p as usize as *const u16
}

fn ansi_arg(p: u32) -> *const u8 {
    p as usize as *const u8
}

/// SCHANNEL_CRED / SCH_CREDENTIALS x86 recopié à la disposition x64
/// (version, drapeaux). Les certificats clients x86 ne sont pas repris.
unsafe fn auth_to64(p: u32, out: &mut [u8; 80]) -> *const u8 {
    if p == 0 {
        return std::ptr::null();
    }
    let version = rd(p);
    let (flags, count) = match version {
        4 => (rd(p + 48), rd(p + 4)),
        5 => (rd(p + 32), rd(p + 8)),
        _ => (0, 0),
    };
    if count > 0 {
        crate::log_warn!(
            "schannel",
            "programme 32 bits : certificat client ignoré ({count})"
        );
    }
    out.fill(0);
    out[..4].copy_from_slice(&version.to_le_bytes());
    match version {
        4 => out[72..76].copy_from_slice(&flags.to_le_bytes()),
        5 => out[52..56].copy_from_slice(&flags.to_le_bytes()),
        _ => {}
    }
    out.as_ptr()
}

unsafe fn acquire(package_ok: bool, use_: u32, auth: u32, cred: u32, expiry: u32) -> u32 {
    if !package_ok {
        return SEC_E_SECPKG_NOT_FOUND;
    }
    if cred == 0 {
        return SEC_E_INTERNAL_ERROR;
    }
    let mut a = [0u8; 80];
    let auth64 = auth_to64(auth, &mut a);
    let mut h = SecHandle { lower: 0, upper: 0 };
    let r = crate::dlls::schannel::acquire_credentials(
        use_,
        auth64,
        &mut h,
        expiry as usize as *mut i64,
    );
    if r == 0 {
        handle_out(cred, &h);
    }
    r as u32
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn acquire_w(
    _principal: u32,
    package: u32,
    use_: u32,
    _logon: u32,
    auth: u32,
    _get_key: u32,
    _arg: u32,
    cred: u32,
    expiry: u32,
) -> u32 {
    unsafe {
        let ok = crate::dlls::schannel::is_package(&crate::dlls::wstr(wide_arg(package)));
        acquire(ok, use_, auth, cred, expiry)
    }
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn acquire_a(
    _principal: u32,
    package: u32,
    use_: u32,
    _logon: u32,
    auth: u32,
    _get_key: u32,
    _arg: u32,
    cred: u32,
    expiry: u32,
) -> u32 {
    unsafe {
        let ok = crate::dlls::schannel::is_package(&crate::dlls::cstr(ansi_arg(package)));
        acquire(ok, use_, auth, cred, expiry)
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn initialize(
    wide: bool,
    cred: u32,
    ctx: u32,
    target: u32,
    req: u32,
    input: u32,
    new_ctx: u32,
    output: u32,
    attrs: u32,
    expiry: u32,
) -> u32 {
    let mut c = SecHandle { lower: 0, upper: 0 };
    let mut x = SecHandle { lower: 0, upper: 0 };
    let cp = handle_in(cred, &mut c);
    let xp = handle_in(ctx, &mut x);
    let mut inp = Desc::new(input);
    let mut out = Desc::new(output);
    let mut n = SecHandle { lower: 0, upper: 0 };
    if new_ctx != 0 {
        handle_in(new_ctx, &mut n);
    }
    let np: *mut SecHandle = if new_ctx == 0 {
        std::ptr::null_mut()
    } else {
        &mut n
    };
    let r = if wide {
        s::initialize_security_context_w(
            cp,
            xp,
            wide_arg(target),
            req,
            0,
            0,
            Desc::ptr(&mut inp),
            0,
            np,
            Desc::ptr(&mut out),
            attrs as usize as *mut u32,
            expiry as usize as *mut i64,
        )
    } else {
        s::initialize_security_context_a(
            cp,
            xp,
            ansi_arg(target),
            req,
            0,
            0,
            Desc::ptr(&mut inp),
            0,
            np,
            Desc::ptr(&mut out),
            attrs as usize as *mut u32,
            expiry as usize as *mut i64,
        )
    };
    handle_out(new_ctx, &n);
    let ok = Desc::back(&inp) & Desc::back(&out);
    if !ok {
        crate::log_warn!(
            "schannel",
            "programme 32 bits : tampon rendu au-delà de 4 Go"
        );
        return SEC_E_INSUFFICIENT_MEMORY;
    }
    r as u32
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn initialize_w(
    cred: u32,
    ctx: u32,
    target: u32,
    req: u32,
    _r1: u32,
    _rep: u32,
    input: u32,
    _r2: u32,
    new_ctx: u32,
    output: u32,
    attrs: u32,
    expiry: u32,
) -> u32 {
    unsafe {
        initialize(
            true, cred, ctx, target, req, input, new_ctx, output, attrs, expiry,
        )
    }
}

#[allow(clippy::too_many_arguments)]
extern "win64" fn initialize_a(
    cred: u32,
    ctx: u32,
    target: u32,
    req: u32,
    _r1: u32,
    _rep: u32,
    input: u32,
    _r2: u32,
    new_ctx: u32,
    output: u32,
    attrs: u32,
    expiry: u32,
) -> u32 {
    unsafe {
        initialize(
            false, cred, ctx, target, req, input, new_ctx, output, attrs, expiry,
        )
    }
}

extern "win64" fn free_credentials(cred: u32) -> u32 {
    let mut h = SecHandle { lower: 0, upper: 0 };
    unsafe { s::free_credentials_handle(handle_in(cred, &mut h)) as u32 }
}

extern "win64" fn delete_context(ctx: u32) -> u32 {
    let mut h = SecHandle { lower: 0, upper: 0 };
    unsafe { s::delete_security_context(handle_in(ctx, &mut h)) as u32 }
}

extern "win64" fn apply_control_token(ctx: u32, input: u32) -> u32 {
    let mut h = SecHandle { lower: 0, upper: 0 };
    unsafe {
        let mut d = Desc::new(input);
        let r = s::apply_control_token(handle_in(ctx, &mut h), Desc::ptr(&mut d));
        Desc::back(&d);
        r as u32
    }
}

/// Attributs sans pointeur (tailles, ALPN, connexion) : même disposition
/// en x86. Le contexte de certificat distant n'existe qu'en 64 bits.
extern "win64" fn query_attributes(ctx: u32, attr: u32, out: u32) -> u32 {
    if attr == SECPKG_ATTR_REMOTE_CERT_CONTEXT {
        crate::log_info!(
            "schannel",
            "programme 32 bits : SECPKG_ATTR_REMOTE_CERT_CONTEXT non fourni"
        );
        return SEC_E_UNSUPPORTED_FUNCTION;
    }
    let mut h = SecHandle { lower: 0, upper: 0 };
    unsafe {
        s::query_context_attributes(handle_in(ctx, &mut h), attr, out as usize as *mut u8) as u32
    }
}

extern "win64" fn query_attributes_ex(ctx: u32, attr: u32, out: u32, _size: u32) -> u32 {
    query_attributes(ctx, attr, out)
}

extern "win64" fn encrypt(ctx: u32, qop: u32, msg: u32, seq: u32) -> u32 {
    let mut h = SecHandle { lower: 0, upper: 0 };
    unsafe {
        let mut d = Desc::new(msg);
        let r = s::encrypt_message(handle_in(ctx, &mut h), qop, Desc::ptr(&mut d), seq);
        Desc::back(&d);
        r as u32
    }
}

extern "win64" fn decrypt(ctx: u32, msg: u32, seq: u32, qop: u32) -> u32 {
    let mut h = SecHandle { lower: 0, upper: 0 };
    unsafe {
        let mut d = Desc::new(msg);
        let r = s::decrypt_message(
            handle_in(ctx, &mut h),
            Desc::ptr(&mut d),
            seq,
            qop as usize as *mut u32,
        );
        Desc::back(&d);
        r as u32
    }
}

extern "win64" fn free_context_buffer(p: u32) -> u32 {
    unsafe { s::free_context_buffer(p as usize as *mut u8) as u32 }
}

const PKG_NAME: &str = "Microsoft Unified Security Protocol Provider";
const PKG_COMMENT: &str = "Schannel Security Package";

/// SecPkgInfo x86 (20 octets par paquet), chaînes à la suite, d'un bloc
/// malloc libéré par FreeContextBuffer.
unsafe fn pkg_info32(count: usize, wide: bool) -> u32 {
    let enc = |t: &str| -> Vec<u8> {
        if wide {
            t.encode_utf16()
                .chain([0])
                .flat_map(|c| c.to_le_bytes())
                .collect()
        } else {
            t.bytes().chain([0]).collect()
        }
    };
    let names: Vec<(Vec<u8>, Vec<u8>)> = [PKG_NAME, "Schannel"]
        .iter()
        .take(count)
        .map(|n| (enc(n), enc(PKG_COMMENT)))
        .collect();
    let strings: usize = names.iter().map(|(a, b)| a.len() + b.len()).sum();
    let p = libc::calloc(1, 20 * count + strings) as usize;
    if p == 0 || p > u32::MAX as usize {
        if p != 0 {
            libc::free(p as *mut libc::c_void);
        }
        return 0;
    }
    let mut at = p + 20 * count;
    for (i, (n, c)) in names.iter().enumerate() {
        let e = (p + 20 * i) as u32;
        // fCapabilities, wVersion = 1, wRPCID = 14 (GSS_SCHANNEL), cbMaxToken.
        wr(e, 0x0001_07b3);
        wr(e + 4, 1 | (14 << 16));
        wr(e + 8, 0x6000);
        std::ptr::copy_nonoverlapping(n.as_ptr(), at as *mut u8, n.len());
        wr(e + 12, at as u32);
        at += n.len();
        std::ptr::copy_nonoverlapping(c.as_ptr(), at as *mut u8, c.len());
        wr(e + 16, at as u32);
        at += c.len();
    }
    p as u32
}

unsafe fn enumerate(count: u32, info: u32, wide: bool) -> u32 {
    let p = pkg_info32(2, wide);
    if count != 0 {
        wr(count, if p == 0 { 0 } else { 2 });
    }
    if info != 0 {
        wr(info, p);
    }
    if p == 0 {
        SEC_E_INSUFFICIENT_MEMORY
    } else {
        0
    }
}

extern "win64" fn enumerate_w(count: u32, info: u32) -> u32 {
    unsafe { enumerate(count, info, true) }
}

extern "win64" fn enumerate_a(count: u32, info: u32) -> u32 {
    unsafe { enumerate(count, info, false) }
}

extern "win64" fn query_package_w(name: u32, info: u32) -> u32 {
    unsafe {
        if name == 0
            || info == 0
            || !crate::dlls::schannel::is_package(&crate::dlls::wstr(wide_arg(name)))
        {
            return SEC_E_SECPKG_NOT_FOUND;
        }
        let p = pkg_info32(1, true);
        wr(info, p);
        if p == 0 {
            SEC_E_INSUFFICIENT_MEMORY
        } else {
            0
        }
    }
}

extern "win64" fn query_package_a(name: u32, info: u32) -> u32 {
    unsafe {
        if name == 0
            || info == 0
            || !crate::dlls::schannel::is_package(&crate::dlls::cstr(ansi_arg(name)))
        {
            return SEC_E_SECPKG_NOT_FOUND;
        }
        let p = pkg_info32(1, false);
        wr(info, p);
        if p == 0 {
            SEC_E_INSUFFICIENT_MEMORY
        } else {
            0
        }
    }
}

extern "win64" fn invalid_handle() -> u32 {
    SEC_E_INVALID_HANDLE
}

extern "win64" fn package_not_found() -> u32 {
    SEC_E_SECPKG_NOT_FOUND
}

extern "win64" fn unsupported() -> u32 {
    SEC_E_UNSUPPORTED_FUNCTION
}

/// Emplacements de SecurityFunctionTable (version 4) : nom d'export servi
/// par `override_for`, ou rien pour un emplacement réservé (nul).
fn slots(wide: bool) -> [Option<&'static str>; 32] {
    let aw = |a: &'static str, w: &'static str| Some(if wide { w } else { a });
    [
        None, // dwVersion
        aw("EnumerateSecurityPackagesA", "EnumerateSecurityPackagesW"),
        aw("QueryCredentialsAttributesA", "QueryCredentialsAttributesW"),
        aw("AcquireCredentialsHandleA", "AcquireCredentialsHandleW"),
        Some("FreeCredentialsHandle"),
        None, // Reserved2
        aw("InitializeSecurityContextA", "InitializeSecurityContextW"),
        Some("AcceptSecurityContext"),
        Some("CompleteAuthToken"),
        Some("DeleteSecurityContext"),
        Some("ApplyControlToken"),
        aw("QueryContextAttributesA", "QueryContextAttributesW"),
        Some("ImpersonateSecurityContext"),
        Some("RevertSecurityContext"),
        Some("MakeSignature"),
        Some("VerifySignature"),
        Some("FreeContextBuffer"),
        aw("QuerySecurityPackageInfoA", "QuerySecurityPackageInfoW"),
        None, // Reserved3
        None, // Reserved4
        Some("ExportSecurityContext"),
        aw("ImportSecurityContextA", "ImportSecurityContextW"),
        aw("AddCredentialsA", "AddCredentialsW"),
        None, // Reserved8
        Some("QuerySecurityContextToken"),
        Some("EncryptMessage"),
        Some("DecryptMessage"),
        aw("SetContextAttributesA", "SetContextAttributesW"),
        aw("SetCredentialsAttributesA", "SetCredentialsAttributesW"),
        aw("ChangeAccountPasswordA", "ChangeAccountPasswordW"),
        aw("QueryContextAttributesExA", "QueryContextAttributesExW"),
        aw(
            "QueryCredentialsAttributesExA",
            "QueryCredentialsAttributesExW",
        ),
    ]
}

/// SecurityFunctionTableA/W x86 : 32 mots sous 4 Go, construite une fois.
fn table(wide: bool) -> u32 {
    use std::sync::OnceLock;
    static A: OnceLock<u32> = OnceLock::new();
    static W: OnceLock<u32> = OnceLock::new();
    let build = || {
        let t = super::alloc_low(4096, false) as u32;
        wr(t, 4);
        for (i, name) in slots(wide).iter().enumerate().skip(1) {
            let stub = name
                .and_then(|n| super::override_stub("secur32.dll", n))
                .unwrap_or(0);
            wr(t + 4 * i as u32, stub as u32);
        }
        t
    };
    *if wide {
        W.get_or_init(build)
    } else {
        A.get_or_init(build)
    }
}

extern "win64" fn init_interface_w() -> u32 {
    table(true)
}

extern "win64" fn init_interface_a() -> u32 {
    table(false)
}

pub(super) fn override_for(dll: &str, func: &str) -> Option<Override> {
    if !matches!(dll, "secur32" | "sspicli" | "security") {
        return None;
    }
    let f = |x: *const ()| x as usize;
    let (target, sig): (usize, &'static str) = match func {
        "InitSecurityInterfaceA" => (f(init_interface_a as *const ()), ">i"),
        "InitSecurityInterfaceW" => (f(init_interface_w as *const ()), ">i"),
        "EnumerateSecurityPackagesA" => (f(enumerate_a as *const ()), "ii>i"),
        "EnumerateSecurityPackagesW" => (f(enumerate_w as *const ()), "ii>i"),
        "QuerySecurityPackageInfoA" => (f(query_package_a as *const ()), "ii>i"),
        "QuerySecurityPackageInfoW" => (f(query_package_w as *const ()), "ii>i"),
        "AcquireCredentialsHandleA" => (f(acquire_a as *const ()), "iiiiiiiii>i"),
        "AcquireCredentialsHandleW" => (f(acquire_w as *const ()), "iiiiiiiii>i"),
        "FreeCredentialsHandle" => (f(free_credentials as *const ()), "i>i"),
        "InitializeSecurityContextA" => (f(initialize_a as *const ()), "iiiiiiiiiiii>i"),
        "InitializeSecurityContextW" => (f(initialize_w as *const ()), "iiiiiiiiiiii>i"),
        "DeleteSecurityContext" => (f(delete_context as *const ()), "i>i"),
        "ApplyControlToken" => (f(apply_control_token as *const ()), "ii>i"),
        "QueryContextAttributesA" | "QueryContextAttributesW" => {
            (f(query_attributes as *const ()), "iii>i")
        }
        "QueryContextAttributesExA" | "QueryContextAttributesExW" => {
            (f(query_attributes_ex as *const ()), "iiii>i")
        }
        "EncryptMessage" => (f(encrypt as *const ()), "iiii>i"),
        "DecryptMessage" => (f(decrypt as *const ()), "iiii>i"),
        "FreeContextBuffer" => (f(free_context_buffer as *const ()), "i>i"),
        // Rôle serveur, signatures, jetons : Schannel client seulement.
        "AcceptSecurityContext" => (f(package_not_found as *const ()), "iiiiiiiii>i"),
        "CompleteAuthToken" => (f(invalid_handle as *const ()), "ii>i"),
        "ImpersonateSecurityContext" | "RevertSecurityContext" => {
            (f(invalid_handle as *const ()), "i>i")
        }
        "MakeSignature" | "VerifySignature" => (f(invalid_handle as *const ()), "iiii>i"),
        "QueryCredentialsAttributesA" | "QueryCredentialsAttributesW" => {
            (f(unsupported as *const ()), "iii>i")
        }
        "ExportSecurityContext" | "ImportSecurityContextA" | "ImportSecurityContextW" => {
            (f(unsupported as *const ()), "iiii>i")
        }
        "AddCredentialsA" | "AddCredentialsW" => (f(package_not_found as *const ()), "iiiiiiii>i"),
        "QuerySecurityContextToken" => (f(invalid_handle as *const ()), "ii>i"),
        "SetContextAttributesA"
        | "SetContextAttributesW"
        | "SetCredentialsAttributesA"
        | "SetCredentialsAttributesW"
        | "QueryCredentialsAttributesExA"
        | "QueryCredentialsAttributesExW" => (f(unsupported as *const ()), "iiii>i"),
        "ChangeAccountPasswordA" | "ChangeAccountPasswordW" => {
            (f(package_not_found as *const ()), "iiiiiiii>i")
        }
        _ => return None,
    };
    Some(Override::Native {
        target,
        sig,
        fix: Fix::None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chaque_emplacement_de_la_table_est_servi() {
        for wide in [false, true] {
            for name in slots(wide).iter().flatten() {
                assert!(override_for("secur32", name).is_some(), "{name}");
                assert!(override_for("sspicli", name).is_some(), "{name}");
            }
        }
        assert!(override_for("kernel32", "InitSecurityInterfaceW").is_none());
    }

    /// Les signatures donnent le nombre d'octets dépilés (stdcall) : il doit
    /// être celui de sspi.h, relevé dans stdcall.tsv.
    #[test]
    fn signatures_conformes_a_stdcall_tsv() {
        let tsv = include_str!("stdcall.tsv");
        let section: Vec<&str> = tsv
            .split("[secur32]")
            .nth(1)
            .unwrap()
            .lines()
            .take_while(|l| !l.starts_with('['))
            .collect();
        for wide in [false, true] {
            for name in slots(wide).iter().flatten() {
                let Some(Override::Native { sig, .. }) = override_for("secur32", name) else {
                    panic!("{name}");
                };
                let args = sig.split_once('>').unwrap().0.len() * 4;
                if let Some(l) = section.iter().find(|l| l.split(' ').next() == Some(name)) {
                    let pop: usize = l.split(' ').nth(1).unwrap().trim().parse().unwrap();
                    assert_eq!(args, pop, "{name}");
                }
            }
        }
    }

    #[test]
    fn desc_x86_aller_retour() {
        // SecBufferDesc x86 et deux SecBuffer, dans de la mémoire basse.
        let m = super::super::alloc_low(4096, false) as u32;
        let arr = m + 64;
        wr(m, 0);
        wr(m + 4, 2);
        wr(m + 8, arr);
        for (i, (cb, ty, pv)) in [(5u32, 2u32, m + 512), (0, 0, 0)].iter().enumerate() {
            let b = arr + 12 * i as u32;
            wr(b, *cb);
            wr(b + 4, *ty);
            wr(b + 8, *pv);
        }
        unsafe {
            let mut d = Desc::new(m);
            let p = Desc::ptr(&mut d);
            assert_eq!((*p).count, 2);
            let b = std::slice::from_raw_parts_mut((*p).buffers, 2);
            assert_eq!(
                (b[0].cb, b[0].ty, b[0].pv as usize),
                (5, 2, (m + 512) as usize)
            );
            b[1].ty = 5;
            b[1].cb = 3;
            b[1].pv = (m + 600) as usize as *mut u8;
            assert!(Desc::back(&d));
        }
        assert_eq!((rd(arr + 12), rd(arr + 16), rd(arr + 20)), (3, 5, m + 600));
    }

    #[test]
    fn auth_v4_et_v5_vers_x64() {
        let m = super::super::alloc_low(4096, false) as u32;
        wr(m, 4);
        wr(m + 48, 0x8);
        let mut out = [0u8; 80];
        unsafe { auth_to64(m, &mut out) };
        assert_eq!(u32::from_le_bytes(out[72..76].try_into().unwrap()), 0x8);
        wr(m, 5);
        wr(m + 32, 0x4);
        unsafe { auth_to64(m, &mut out) };
        assert_eq!(u32::from_le_bytes(out[52..56].try_into().unwrap()), 0x4);
        assert_eq!(u32::from_le_bytes(out[..4].try_into().unwrap()), 5);
    }
}
