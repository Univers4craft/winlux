//! `cldapi.dll` intégrée (Forgejo #16) : API des fichiers dans le nuage
//! (Cloud Files, fichiers à la demande).
//!
//! FileSyncFALWB.dll (OneDrive) l'importe ; sans elle, la DLL n'est pas
//! trouvée et OneDrive.exe s'arrête. Winlux n'a pas de filtre de fichiers
//! dans le nuage : chaque fonction répond comme un système où ce filtre
//! n'est pas disponible (HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED),
//! journalisé une fois), ce qui laisse le programme choisir son mode sans
//! fichiers à la demande s'il en a un.
//!
//! Source : documentation publique de l'API Cloud Files (Microsoft Learn :
//! CfGetPlatformInfo, CfRegisterSyncRoot, CfGetPlaceholderStateFromAttributeTag,
//! CfCloseHandle…).

/// HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED).
pub const NOT_SUPPORTED: i32 = 0x8007_0032u32 as i32;
const INVALID_HANDLE_VALUE: usize = usize::MAX;

fn not_served(what: &str) -> i32 {
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.iter().any(|m| m == what) {
        seen.push(what.to_string());
        crate::log_warn!(
            "cldapi",
            "Cloud Files : {what} non disponible (pas de filtre de fichiers dans le nuage)"
        );
    }
    NOT_SUPPORTED
}

macro_rules! unsupported {
    ($($f:ident => $name:literal),* $(,)?) => {
        $(
            pub unsafe extern "win64" fn $f() -> i32 {
                not_served($name)
            }
        )*
    };
}

unsupported! {
    cf_get_platform_info => "CfGetPlatformInfo",
    cf_register_sync_root => "CfRegisterSyncRoot",
    cf_unregister_sync_root => "CfUnregisterSyncRoot",
    cf_connect_sync_root => "CfConnectSyncRoot",
    cf_disconnect_sync_root => "CfDisconnectSyncRoot",
    cf_get_placeholder_info => "CfGetPlaceholderInfo",
    cf_get_placeholder_range_info => "CfGetPlaceholderRangeInfo",
    cf_convert_to_placeholder => "CfConvertToPlaceholder",
    cf_revert_placeholder => "CfRevertPlaceholder",
    cf_hydrate_placeholder => "CfHydratePlaceholder",
    cf_dehydrate_placeholder => "CfDehydratePlaceholder",
    cf_create_placeholders => "CfCreatePlaceholders",
    cf_update_placeholder => "CfUpdatePlaceholder",
    cf_get_transfer_key => "CfGetTransferKey",
    cf_release_transfer_key => "CfReleaseTransferKey",
    cf_execute => "CfExecute",
    cf_report_provider_progress => "CfReportProviderProgress",
    cf_report_provider_progress2 => "CfReportProviderProgress2",
    cf_set_pin_state => "CfSetPinState",
    cf_set_in_sync_state => "CfSetInSyncState",
    cf_open_file_with_oplock => "CfOpenFileWithOplock",
    cf_get_sync_root_info_by_path => "CfGetSyncRootInfoByPath",
    cf_get_sync_root_info_by_handle => "CfGetSyncRootInfoByHandle",
    cf_update_sync_provider_status => "CfUpdateSyncProviderStatus",
    cf_query_sync_provider_status => "CfQuerySyncProviderStatus",
    cf_report_sync_status => "CfReportSyncStatus",
    cf_get_correlation_vector => "CfGetCorrelationVector",
    cf_set_correlation_vector => "CfSetCorrelationVector",
}

/// IO_REPARSE_TAG_CLOUD et ses variantes IO_REPARSE_TAG_CLOUD_1 à _F.
fn is_cloud_tag(tag: u32) -> bool {
    tag & !0x0000_F000 == 0x9000_001A
}

/// CfGetPlaceholderStateFromAttributeTag : sans filtre, aucun fichier
/// n'est un fichier fictif ; CF_PLACEHOLDER_STATE_NO_STATES (0), ou
/// CF_PLACEHOLDER_STATE_INVALID pour une étiquette du nuage.
pub unsafe extern "win64" fn cf_get_placeholder_state_from_attribute_tag(
    _attributes: u32,
    tag: u32,
) -> u32 {
    if is_cloud_tag(tag) {
        0xFFFF_FFFF
    } else {
        0
    }
}

pub unsafe extern "win64" fn cf_get_placeholder_state_from_file_info(
    _info: usize,
    _class: u32,
) -> u32 {
    0
}

pub unsafe extern "win64" fn cf_get_placeholder_state_from_find_data(_data: usize) -> u32 {
    0
}

/// Aucune poignée protégée n'est jamais rendue : rien à fermer.
pub unsafe extern "win64" fn cf_close_handle(_handle: usize) {}

pub unsafe extern "win64" fn cf_release_protected_handle(_handle: usize) {}

pub unsafe extern "win64" fn cf_reference_protected_handle(_handle: usize) -> u8 {
    0
}

pub unsafe extern "win64" fn cf_get_win32_handle_from_protected_handle(_handle: usize) -> usize {
    INVALID_HANDLE_VALUE
}

pub fn exports() -> super::Exports {
    crate::exports! {
        "CfGetPlatformInfo" => fn cf_get_platform_info,
        "CfRegisterSyncRoot" => fn cf_register_sync_root,
        "CfUnregisterSyncRoot" => fn cf_unregister_sync_root,
        "CfConnectSyncRoot" => fn cf_connect_sync_root,
        "CfDisconnectSyncRoot" => fn cf_disconnect_sync_root,
        "CfGetPlaceholderInfo" => fn cf_get_placeholder_info,
        "CfGetPlaceholderRangeInfo" => fn cf_get_placeholder_range_info,
        "CfConvertToPlaceholder" => fn cf_convert_to_placeholder,
        "CfRevertPlaceholder" => fn cf_revert_placeholder,
        "CfHydratePlaceholder" => fn cf_hydrate_placeholder,
        "CfDehydratePlaceholder" => fn cf_dehydrate_placeholder,
        "CfCreatePlaceholders" => fn cf_create_placeholders,
        "CfUpdatePlaceholder" => fn cf_update_placeholder,
        "CfGetTransferKey" => fn cf_get_transfer_key,
        "CfReleaseTransferKey" => fn cf_release_transfer_key,
        "CfExecute" => fn cf_execute,
        "CfReportProviderProgress" => fn cf_report_provider_progress,
        "CfReportProviderProgress2" => fn cf_report_provider_progress2,
        "CfSetPinState" => fn cf_set_pin_state,
        "CfSetInSyncState" => fn cf_set_in_sync_state,
        "CfOpenFileWithOplock" => fn cf_open_file_with_oplock,
        "CfGetSyncRootInfoByPath" => fn cf_get_sync_root_info_by_path,
        "CfGetSyncRootInfoByHandle" => fn cf_get_sync_root_info_by_handle,
        "CfUpdateSyncProviderStatus" => fn cf_update_sync_provider_status,
        "CfQuerySyncProviderStatus" => fn cf_query_sync_provider_status,
        "CfReportSyncStatus" => fn cf_report_sync_status,
        "CfGetCorrelationVector" => fn cf_get_correlation_vector,
        "CfSetCorrelationVector" => fn cf_set_correlation_vector,
        "CfGetPlaceholderStateFromAttributeTag" => fn cf_get_placeholder_state_from_attribute_tag,
        "CfGetPlaceholderStateFromFileInfo" => fn cf_get_placeholder_state_from_file_info,
        "CfGetPlaceholderStateFromFindData" => fn cf_get_placeholder_state_from_find_data,
        "CfCloseHandle" => fn cf_close_handle,
        "CfReleaseProtectedHandle" => fn cf_release_protected_handle,
        "CfReferenceProtectedHandle" => fn cf_reference_protected_handle,
        "CfGetWin32HandleFromProtectedHandle" => fn cf_get_win32_handle_from_protected_handle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cldapi_repond_sans_filtre_de_fichiers_dans_le_nuage() {
        unsafe {
            assert_eq!(cf_get_platform_info(), NOT_SUPPORTED);
            assert_eq!(cf_register_sync_root(), NOT_SUPPORTED);
            assert_eq!(cf_get_placeholder_state_from_attribute_tag(0x20, 0), 0);
            assert_eq!(
                cf_get_placeholder_state_from_attribute_tag(0x20, 0x9000_301A),
                0xFFFF_FFFF
            );
            assert_eq!(cf_get_win32_handle_from_protected_handle(5), usize::MAX);
        }
        assert_eq!(exports().len(), 35);
    }
}
