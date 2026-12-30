//! UUID generation used by native Windows libraries. RPC transport and service
//! management are not implemented by this module.
use super::ole32::{co_create_guid, Guid};

pub unsafe extern "win64" fn uuid_create(out: *mut Guid) -> u32 {
    if out.is_null() {
        return 87; // RPC_S_INVALID_ARG / ERROR_INVALID_PARAMETER
    }
    // CoCreateGuid already supplies cryptographically random RFC 4122 v4 GUIDs
    // in the Windows GUID memory layout. RPC returns status codes, not HRESULT.
    if co_create_guid(out) == 0 {
        0
    } else {
        14
    }
}

/// RpcExceptionFilter / I_RpcExceptionFilter : filtre des blocs RpcExcept.
/// Learn, « RpcExceptionFilter function (rpcdce.h) » : les exceptions graves
/// (violation d'accès, instruction illégale, point d'arrêt, débordement de
/// pile, erreur de page, cookie de pile…) continuent leur recherche
/// (EXCEPTION_CONTINUE_SEARCH, 0), les autres sont prises par le bloc
/// (EXCEPTION_EXECUTE_HANDLER, 1). GIMP 3.2.8 s'arrêtait sur
/// I_RpcExceptionFilter absente (Forgejo #933).
pub extern "win64" fn rpc_exception_filter(code: u32) -> i32 {
    const GRAVES: [u32; 14] = [
        0xC000_0005, // STATUS_ACCESS_VIOLATION
        0xC000_0194, // STATUS_POSSIBLE_DEADLOCK
        0xC000_00AA, // STATUS_INSTRUCTION_MISALIGNMENT
        0x8000_0002, // STATUS_DATATYPE_MISALIGNMENT
        0xC000_0096, // STATUS_PRIVILEGED_INSTRUCTION
        0xC000_001D, // STATUS_ILLEGAL_INSTRUCTION
        0x8000_0003, // STATUS_BREAKPOINT
        0xC000_00FD, // STATUS_STACK_OVERFLOW
        0xC000_0235, // STATUS_HANDLE_NOT_CLOSABLE
        0xC000_0006, // STATUS_IN_PAGE_ERROR
        0xC000_0420, // STATUS_ASSERTION_FAILURE
        0xC000_0409, // STATUS_STACK_BUFFER_OVERRUN
        0x8000_0001, // STATUS_GUARD_PAGE_VIOLATION
        0xC000_02C9, // STATUS_REG_NAT_CONSUMPTION
    ];
    i32::from(!GRAVES.contains(&code))
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "UuidCreate" => fn uuid_create,
        "RpcExceptionFilter" => fn rpc_exception_filter,
        "I_RpcExceptionFilter" => fn rpc_exception_filter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #933 : I_RpcExceptionFilter laisse passer les exceptions graves.
    #[test]
    fn filtre_rpc_des_exceptions() {
        assert_eq!(rpc_exception_filter(0xC000_0005), 0);
        assert_eq!(rpc_exception_filter(0x8000_0003), 0);
        assert_eq!(rpc_exception_filter(0x0000_06BA), 1);
        assert_eq!(rpc_exception_filter(0xE06D_7363), 1);
        assert!(crate::dlls::lookup("rpcrt4", "I_RpcExceptionFilter").is_some());
    }

    #[test]
    fn uuid_is_random_v4_in_windows_layout() {
        let mut first = Guid::default();
        let mut second = Guid::default();
        unsafe {
            assert_eq!(uuid_create(&mut first), 0);
            assert_eq!(uuid_create(&mut second), 0);
            assert_eq!(uuid_create(std::ptr::null_mut()), 87);
        }
        assert_eq!(first.data3 >> 12, 4);
        assert_eq!(first.data4[0] >> 6, 2);
        assert_ne!(first, second);
    }
}
