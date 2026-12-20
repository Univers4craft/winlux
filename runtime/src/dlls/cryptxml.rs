//! `cryptxml.dll` intégrée (Forgejo #12) : signatures numériques XML.
//!
//! FileSyncClient.dll (OneDrive) l'importe ; sans elle, la DLL n'est pas
//! trouvée et OneDrive.exe s'arrête. Winlux ne vérifie pas encore de
//! signature XML : CryptXmlOpenToDecode refuse honnêtement le document
//! (E_NOTIMPL, journalisé), si bien qu'aucune signature n'est jamais tenue
//! pour valide sans avoir été vérifiée. Le programme suit alors son propre
//! chemin d'échec de vérification.
//!
//! Sources : documentation publique de CryptXML (Microsoft Learn) ;
//! signatures et codes CRYPT_XML_E_* relevés dans windows-rs (licence
//! MIT), crates/libs/windows/src/Windows/Win32/Security/Cryptography/mod.rs.

const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
/// CRYPT_XML_E_HANDLE : poignée invalide.
pub const CRYPT_XML_E_HANDLE: i32 = 0x8009_2106u32 as i32;

fn not_served(what: &str) {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.iter().any(|m| m == what) {
        seen.push(what.to_string());
        crate::log_warn!(
            "cryptxml",
            "CryptXML : {what} pas encore servi (signature XML non vérifiée, document refusé)"
        );
    }
}

pub unsafe extern "win64" fn crypt_xml_open_to_decode(
    _config: usize,
    _flags: u32,
    _properties: usize,
    _count: u32,
    _encoded: usize,
    handle: *mut usize,
) -> i32 {
    if handle.is_null() {
        return E_INVALIDARG;
    }
    *handle = 0;
    not_served("CryptXmlOpenToDecode");
    E_NOTIMPL
}

/// Aucune poignée n'est jamais rendue : toute poignée reçue est invalide.
pub unsafe extern "win64" fn crypt_xml_close(handle: usize) -> i32 {
    if handle == 0 {
        E_INVALIDARG
    } else {
        CRYPT_XML_E_HANDLE
    }
}

pub unsafe extern "win64" fn crypt_xml_get_struct(_handle: usize, out: *mut usize) -> i32 {
    if !out.is_null() {
        *out = 0;
    }
    CRYPT_XML_E_HANDLE
}

pub unsafe extern "win64" fn crypt_xml_verify_signature(
    _signature: usize,
    _key: usize,
    _flags: u32,
) -> i32 {
    CRYPT_XML_E_HANDLE
}

pub fn exports() -> super::Exports {
    crate::exports! {
        "CryptXmlOpenToDecode" => fn crypt_xml_open_to_decode,
        "CryptXmlClose" => fn crypt_xml_close,
        "CryptXmlGetDocContext" => fn crypt_xml_get_struct,
        "CryptXmlGetSignature" => fn crypt_xml_get_struct,
        "CryptXmlGetReference" => fn crypt_xml_get_struct,
        "CryptXmlGetStatus" => fn crypt_xml_get_struct,
        "CryptXmlVerifySignature" => fn crypt_xml_verify_signature,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cryptxml_refuse_sans_jamais_valider() {
        unsafe {
            let mut h = 1usize;
            assert_eq!(crypt_xml_open_to_decode(0, 0, 0, 0, 0, &mut h), E_NOTIMPL);
            assert_eq!(h, 0);
            assert_eq!(crypt_xml_verify_signature(0, 0, 0), CRYPT_XML_E_HANDLE);
            let mut p = 1usize;
            assert_eq!(crypt_xml_get_struct(0, &mut p), CRYPT_XML_E_HANDLE);
            assert_eq!(p, 0);
        }
        assert!(exports().contains_key("CryptXmlGetStatus"));
    }
}
