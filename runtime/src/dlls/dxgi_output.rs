//! IDXGIOutput (les écrans d'un adaptateur) et IDXGIOutputDuplication
//! (copie de l'image du bureau).
//!
//! `IDXGIAdapter::EnumOutputs` ne rendait aucun écran : la capture
//! d'écran d'OBS Studio (méthode DXGI) restait noire, faute de sortie à
//! dupliquer. Chaque moniteur de `monitors::list()` devient une sortie,
//! dans le même ordre et avec le même HMONITOR qu'EnumDisplayMonitors ;
//! `DuplicateOutput` rend un objet dont `AcquireNextFrame` lit la fenêtre
//! racine du serveur X (GetImage) et la livre dans une texture BGRA.
//!
//! Dispositions et codes de retour : documentation publique de DXGI
//! (Microsoft Learn) et dxgi.h / dxgi1_2.h de MinGW-w64 (domaine public).

use crate::dlls::ole32::Guid;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

const S_OK: i32 = 0;
const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
const DXGI_ERROR_INVALID_CALL: i32 = 0x887A_0001u32 as i32;
const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002u32 as i32;
const DXGI_ERROR_MORE_DATA: i32 = 0x887A_0003u32 as i32;
const DXGI_ERROR_UNSUPPORTED: i32 = 0x887A_0004u32 as i32;
const DXGI_ERROR_WAIT_TIMEOUT: i32 = 0x887A_0027u32 as i32;

const DXGI_FORMAT_B8G8R8A8_UNORM: u32 = 87;
const DXGI_MODE_ROTATION_IDENTITY: u32 = 1;

const IID_IUNKNOWN: Guid = Guid {
    data1: 0,
    data2: 0,
    data3: 0,
    data4: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
};
/// IDXGIObject {aec22fb8-76f3-4639-9be0-28eb43a67a2e}.
const IID_DXGI_OBJECT: Guid = Guid {
    data1: 0xaec2_2fb8,
    data2: 0x76f3,
    data3: 0x4639,
    data4: [0x9b, 0xe0, 0x28, 0xeb, 0x43, 0xa6, 0x7a, 0x2e],
};
/// IDXGIOutput {ae02eedb-c735-4690-8d52-5a8dc20213aa}.
const IID_DXGI_OUTPUT: Guid = Guid {
    data1: 0xae02_eedb,
    data2: 0xc735,
    data3: 0x4690,
    data4: [0x8d, 0x52, 0x5a, 0x8d, 0xc2, 0x02, 0x13, 0xaa],
};
/// IDXGIOutput1 {00cddea8-939b-4b83-a340-a685226666cc}.
const IID_DXGI_OUTPUT1: Guid = Guid {
    data1: 0x00cd_dea8,
    data2: 0x939b,
    data3: 0x4b83,
    data4: [0xa3, 0x40, 0xa6, 0x85, 0x22, 0x66, 0x66, 0xcc],
};
/// IDXGIOutputDuplication {191cfac3-a341-470d-b26e-a864f428319c}.
const IID_DXGI_OUTPUT_DUPLICATION: Guid = Guid {
    data1: 0x191c_fac3,
    data2: 0xa341,
    data3: 0x470d,
    data4: [0xb2, 0x6e, 0xa8, 0x64, 0xf4, 0x28, 0x31, 0x9c],
};

/// RECT Win32.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Rect32 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// DXGI_OUTPUT_DESC (96 octets).
#[repr(C)]
pub(crate) struct DxgiOutputDesc {
    pub device_name: [u16; 32],
    pub desktop_coordinates: Rect32,
    pub attached_to_desktop: i32,
    pub rotation: u32,
    pub monitor: usize,
}

/// DXGI_MODE_DESC (28 octets).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct DxgiModeDesc {
    pub width: u32,
    pub height: u32,
    pub refresh_num: u32,
    pub refresh_den: u32,
    pub format: u32,
    pub scanline_ordering: u32,
    pub scaling: u32,
}

/// DXGI_OUTDUPL_DESC (36 octets).
#[repr(C)]
pub(crate) struct DxgiOutduplDesc {
    pub mode: DxgiModeDesc,
    pub rotation: u32,
    pub desktop_image_in_system_memory: i32,
}

/// DXGI_OUTDUPL_FRAME_INFO (48 octets).
#[repr(C)]
#[derive(Default)]
pub(crate) struct DxgiOutduplFrameInfo {
    pub last_present_time: i64,
    pub last_mouse_update_time: i64,
    pub accumulated_frames: u32,
    pub rects_coalesced: i32,
    pub protected_content_masked_out: i32,
    pub pointer_x: i32,
    pub pointer_y: i32,
    pub pointer_visible: i32,
    pub total_metadata_buffer_size: u32,
    pub pointer_shape_buffer_size: u32,
}

/// Écran `index` (0 = principal) : rectangle et HMONITOR (index + 1).
fn monitor_rect(index: u32) -> Option<Rect32> {
    let list = crate::dlls::monitors::list();
    let m = list.get(index as usize)?;
    Some(Rect32 {
        left: m.rect.left,
        top: m.rect.top,
        right: m.rect.right,
        bottom: m.rect.bottom,
    })
}

fn output_desc(index: u32, r: Rect32) -> DxgiOutputDesc {
    let mut name = [0u16; 32];
    for (d, c) in name
        .iter_mut()
        .zip(format!("\\\\.\\DISPLAY{}", index + 1).encode_utf16())
    {
        *d = c;
    }
    DxgiOutputDesc {
        device_name: name,
        desktop_coordinates: r,
        attached_to_desktop: 1,
        rotation: DXGI_MODE_ROTATION_IDENTITY,
        monitor: index as usize + 1,
    }
}

fn current_mode(r: Rect32, format: u32) -> DxgiModeDesc {
    DxgiModeDesc {
        width: (r.right - r.left).max(1) as u32,
        height: (r.bottom - r.top).max(1) as u32,
        refresh_num: 60,
        refresh_den: 1,
        format: if format == 0 {
            DXGI_FORMAT_B8G8R8A8_UNORM
        } else {
            format
        },
        // DXGI_MODE_SCANLINE_ORDER_PROGRESSIVE, DXGI_MODE_SCALING_UNSPECIFIED.
        scanline_ordering: 1,
        scaling: 0,
    }
}

unsafe fn guid_in(riid: *const Guid, list: &[Guid]) -> bool {
    !riid.is_null() && list.contains(&*riid)
}

// ────────────────────── IDXGIOutput / IDXGIOutput1 ──────────────────────

#[repr(C)]
struct DxgiOutputVTable {
    query_interface:
        unsafe extern "win64" fn(*mut DxgiOutput, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "win64" fn(*mut DxgiOutput) -> u32,
    release: unsafe extern "win64" fn(*mut DxgiOutput) -> u32,
    set_private_data:
        unsafe extern "win64" fn(*mut DxgiOutput, *const Guid, u32, *const c_void) -> i32,
    set_private_data_interface:
        unsafe extern "win64" fn(*mut DxgiOutput, *const Guid, *const c_void) -> i32,
    get_private_data:
        unsafe extern "win64" fn(*mut DxgiOutput, *const Guid, *mut u32, *mut c_void) -> i32,
    get_parent: unsafe extern "win64" fn(*mut DxgiOutput, *const Guid, *mut *mut c_void) -> i32,
    get_desc: unsafe extern "win64" fn(*mut DxgiOutput, *mut DxgiOutputDesc) -> i32,
    get_display_mode_list:
        unsafe extern "win64" fn(*mut DxgiOutput, u32, u32, *mut u32, *mut DxgiModeDesc) -> i32,
    find_closest_matching_mode: unsafe extern "win64" fn(
        *mut DxgiOutput,
        *const DxgiModeDesc,
        *mut DxgiModeDesc,
        *mut c_void,
    ) -> i32,
    wait_for_vblank: unsafe extern "win64" fn(*mut DxgiOutput) -> i32,
    take_ownership: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void, i32) -> i32,
    release_ownership: unsafe extern "win64" fn(*mut DxgiOutput),
    get_gamma_control_capabilities: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void) -> i32,
    set_gamma_control: unsafe extern "win64" fn(*mut DxgiOutput, *const c_void) -> i32,
    get_gamma_control: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void) -> i32,
    set_display_surface: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void) -> i32,
    get_display_surface_data: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void) -> i32,
    get_frame_statistics: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void) -> i32,
    // IDXGIOutput1
    get_display_mode_list1:
        unsafe extern "win64" fn(*mut DxgiOutput, u32, u32, *mut u32, *mut c_void) -> i32,
    find_closest_matching_mode1:
        unsafe extern "win64" fn(*mut DxgiOutput, *const c_void, *mut c_void, *mut c_void) -> i32,
    get_display_surface_data1: unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void) -> i32,
    duplicate_output:
        unsafe extern "win64" fn(*mut DxgiOutput, *mut c_void, *mut *mut c_void) -> i32,
}

#[repr(C)]
pub(crate) struct DxgiOutput {
    vtable: *const DxgiOutputVTable,
    ref_count: AtomicU32,
    index: u32,
    /// Adaptateur parent (GetParent), référencé.
    adapter: *mut c_void,
}

/// Sortie `index` de l'adaptateur, ou `DXGI_ERROR_NOT_FOUND` au-delà du
/// dernier écran. `adapter` est l'adaptateur appelant (GetParent).
pub(crate) unsafe fn enum_output(adapter: *mut c_void, index: u32, out: *mut *mut c_void) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    if monitor_rect(index).is_none() {
        *out = std::ptr::null_mut();
        return DXGI_ERROR_NOT_FOUND;
    }
    if !adapter.is_null() {
        crate::dlls::dxgi::adapter_add_ref(adapter);
    }
    let o = Box::into_raw(Box::new(DxgiOutput {
        vtable: crate::dlls::dx11_x86::abi(&OUTPUT_VTABLE, "dlls::dxgi_output", "DxgiOutputVTable"),
        ref_count: AtomicU32::new(1),
        index,
        adapter,
    }));
    *out = o.cast();
    S_OK
}

unsafe extern "win64" fn out_qi(
    this: *mut DxgiOutput,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    if guid_in(
        riid,
        &[
            IID_IUNKNOWN,
            IID_DXGI_OBJECT,
            IID_DXGI_OUTPUT,
            IID_DXGI_OUTPUT1,
        ],
    ) {
        out_add_ref(this);
        *out = this.cast();
        return S_OK;
    }
    // IDXGIOutput2..6 : refusées, OBS Studio retombe alors sur
    // IDXGIOutput1::DuplicateOutput.
    if !riid.is_null() {
        crate::dlls::comobj::log_no_interface("dxgi (sortie)", riid);
    }
    *out = std::ptr::null_mut();
    E_NOINTERFACE
}

unsafe extern "win64" fn out_add_ref(this: *mut DxgiOutput) -> u32 {
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn out_release(this: *mut DxgiOutput) -> u32 {
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        crate::dlls::dxgi_private::forget(this as *const c_void);
        let o = Box::from_raw(this);
        if !o.adapter.is_null() {
            crate::dlls::dxgi::adapter_release(o.adapter);
        }
        return 0;
    }
    prev - 1
}

unsafe extern "win64" fn out_set_priv(
    this: *mut DxgiOutput,
    g: *const Guid,
    size: u32,
    data: *const c_void,
) -> i32 {
    crate::dlls::dxgi_private::set(this as *const c_void, g, size, data)
}

unsafe extern "win64" fn out_set_priv_iface(
    this: *mut DxgiOutput,
    g: *const Guid,
    iface: *const c_void,
) -> i32 {
    crate::dlls::dxgi_private::set_iface(this as *const c_void, g, iface)
}

unsafe extern "win64" fn out_get_priv(
    this: *mut DxgiOutput,
    g: *const Guid,
    size: *mut u32,
    data: *mut c_void,
) -> i32 {
    crate::dlls::dxgi_private::get(this as *const c_void, g, size, data)
}

unsafe extern "win64" fn out_get_parent(
    this: *mut DxgiOutput,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    let a = (*this).adapter;
    if a.is_null() {
        *out = std::ptr::null_mut();
        return E_NOINTERFACE;
    }
    crate::dlls::dxgi::adapter_query_interface(a, riid, out)
}

unsafe extern "win64" fn out_get_desc(this: *mut DxgiOutput, out: *mut DxgiOutputDesc) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    let i = (*this).index;
    let r = monitor_rect(i).unwrap_or_default();
    std::ptr::write(out, output_desc(i, r));
    S_OK
}

/// Un seul mode : la définition actuelle de l'écran, à 60 Hz.
unsafe fn mode_list(
    this: *mut DxgiOutput,
    format: u32,
    num: *mut u32,
    desc: *mut u8,
    size: usize,
) -> i32 {
    if num.is_null() {
        return E_INVALIDARG;
    }
    if desc.is_null() {
        *num = 1;
        return S_OK;
    }
    if *num < 1 {
        return DXGI_ERROR_MORE_DATA;
    }
    let r = monitor_rect((*this).index).unwrap_or_default();
    std::ptr::write_bytes(desc, 0, size);
    std::ptr::write(desc.cast::<DxgiModeDesc>(), current_mode(r, format));
    *num = 1;
    S_OK
}

unsafe extern "win64" fn out_mode_list(
    this: *mut DxgiOutput,
    format: u32,
    _flags: u32,
    num: *mut u32,
    desc: *mut DxgiModeDesc,
) -> i32 {
    mode_list(this, format, num, desc.cast(), 28)
}

unsafe extern "win64" fn out_mode_list1(
    this: *mut DxgiOutput,
    format: u32,
    _flags: u32,
    num: *mut u32,
    desc: *mut c_void,
) -> i32 {
    // DXGI_MODE_DESC1 : DXGI_MODE_DESC suivi de Stereo (BOOL).
    mode_list(this, format, num, desc.cast(), 32)
}

unsafe fn closest(this: *mut DxgiOutput, wanted: *const u8, out: *mut u8, size: usize) -> i32 {
    if wanted.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    let format = (*wanted.cast::<DxgiModeDesc>()).format;
    let r = monitor_rect((*this).index).unwrap_or_default();
    std::ptr::write_bytes(out, 0, size);
    std::ptr::write(out.cast::<DxgiModeDesc>(), current_mode(r, format));
    S_OK
}

unsafe extern "win64" fn out_closest(
    this: *mut DxgiOutput,
    wanted: *const DxgiModeDesc,
    out: *mut DxgiModeDesc,
    _device: *mut c_void,
) -> i32 {
    closest(this, wanted.cast(), out.cast(), 28)
}

unsafe extern "win64" fn out_closest1(
    this: *mut DxgiOutput,
    wanted: *const c_void,
    out: *mut c_void,
    _device: *mut c_void,
) -> i32 {
    closest(this, wanted.cast(), out.cast(), 32)
}

unsafe extern "win64" fn out_wait_vblank(_: *mut DxgiOutput) -> i32 {
    std::thread::sleep(std::time::Duration::from_millis(16));
    S_OK
}

unsafe extern "win64" fn out_take_ownership(_: *mut DxgiOutput, _: *mut c_void, _: i32) -> i32 {
    S_OK
}

unsafe extern "win64" fn out_release_ownership(_: *mut DxgiOutput) {}

unsafe extern "win64" fn out_notimpl_ptr(_: *mut DxgiOutput, _: *mut c_void) -> i32 {
    E_NOTIMPL
}

unsafe extern "win64" fn out_notimpl_cptr(_: *mut DxgiOutput, _: *const c_void) -> i32 {
    E_NOTIMPL
}

unsafe extern "win64" fn out_duplicate(
    this: *mut DxgiOutput,
    device: *mut c_void,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() || device.is_null() {
        return E_INVALIDARG;
    }
    let d = Box::into_raw(Box::new(Duplication {
        vtable: crate::dlls::dx11_x86::abi(
            &DUPLICATION_VTABLE,
            "dlls::dxgi_output",
            "DuplicationVTable",
        ),
        ref_count: AtomicU32::new(1),
        index: (*this).index,
        state: Mutex::new(DupState::default()),
    }));
    *out = d.cast();
    S_OK
}

static OUTPUT_VTABLE: DxgiOutputVTable = DxgiOutputVTable {
    query_interface: out_qi,
    add_ref: out_add_ref,
    release: out_release,
    set_private_data: out_set_priv,
    set_private_data_interface: out_set_priv_iface,
    get_private_data: out_get_priv,
    get_parent: out_get_parent,
    get_desc: out_get_desc,
    get_display_mode_list: out_mode_list,
    find_closest_matching_mode: out_closest,
    wait_for_vblank: out_wait_vblank,
    take_ownership: out_take_ownership,
    release_ownership: out_release_ownership,
    get_gamma_control_capabilities: out_notimpl_ptr,
    set_gamma_control: out_notimpl_cptr,
    get_gamma_control: out_notimpl_ptr,
    set_display_surface: out_notimpl_ptr,
    get_display_surface_data: out_notimpl_ptr,
    get_frame_statistics: out_notimpl_ptr,
    get_display_mode_list1: out_mode_list1,
    find_closest_matching_mode1: out_closest1,
    get_display_surface_data1: out_notimpl_ptr,
    duplicate_output: out_duplicate,
};

// ────────────────────── IDXGIOutputDuplication ──────────────────────

#[repr(C)]
struct DuplicationVTable {
    query_interface:
        unsafe extern "win64" fn(*mut Duplication, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "win64" fn(*mut Duplication) -> u32,
    release: unsafe extern "win64" fn(*mut Duplication) -> u32,
    set_private_data:
        unsafe extern "win64" fn(*mut Duplication, *const Guid, u32, *const c_void) -> i32,
    set_private_data_interface:
        unsafe extern "win64" fn(*mut Duplication, *const Guid, *const c_void) -> i32,
    get_private_data:
        unsafe extern "win64" fn(*mut Duplication, *const Guid, *mut u32, *mut c_void) -> i32,
    get_parent: unsafe extern "win64" fn(*mut Duplication, *const Guid, *mut *mut c_void) -> i32,
    get_desc: unsafe extern "win64" fn(*mut Duplication, *mut DxgiOutduplDesc),
    acquire_next_frame: unsafe extern "win64" fn(
        *mut Duplication,
        u32,
        *mut DxgiOutduplFrameInfo,
        *mut *mut c_void,
    ) -> i32,
    get_frame_dirty_rects:
        unsafe extern "win64" fn(*mut Duplication, u32, *mut Rect32, *mut u32) -> i32,
    get_frame_move_rects:
        unsafe extern "win64" fn(*mut Duplication, u32, *mut c_void, *mut u32) -> i32,
    get_frame_pointer_shape:
        unsafe extern "win64" fn(*mut Duplication, u32, *mut c_void, *mut u32, *mut c_void) -> i32,
    map_desktop_surface: unsafe extern "win64" fn(*mut Duplication, *mut c_void) -> i32,
    unmap_desktop_surface: unsafe extern "win64" fn(*mut Duplication) -> i32,
    release_frame: unsafe extern "win64" fn(*mut Duplication) -> i32,
}

#[derive(Default)]
struct DupState {
    /// Texture BGRA gardée d'une image à l'autre.
    texture: usize,
    /// Une image est acquise et pas encore rendue (ReleaseFrame).
    acquired: bool,
    /// Taille de la dernière image (rectangle sale entier).
    size: (u32, u32),
}

#[repr(C)]
pub(crate) struct Duplication {
    vtable: *const DuplicationVTable,
    ref_count: AtomicU32,
    index: u32,
    state: Mutex<DupState>,
}

unsafe impl Send for Duplication {}
unsafe impl Sync for Duplication {}

unsafe extern "win64" fn dup_qi(
    this: *mut Duplication,
    riid: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    if guid_in(
        riid,
        &[IID_IUNKNOWN, IID_DXGI_OBJECT, IID_DXGI_OUTPUT_DUPLICATION],
    ) {
        dup_add_ref(this);
        *out = this.cast();
        return S_OK;
    }
    *out = std::ptr::null_mut();
    E_NOINTERFACE
}

unsafe extern "win64" fn dup_add_ref(this: *mut Duplication) -> u32 {
    (*this).ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "win64" fn dup_release(this: *mut Duplication) -> u32 {
    let prev = (*this).ref_count.fetch_sub(1, Ordering::AcqRel);
    if prev == 1 {
        crate::dlls::dxgi_private::forget(this as *const c_void);
        let d = Box::from_raw(this);
        let st = d.state.into_inner().unwrap_or_else(|e| e.into_inner());
        let mut t = st.texture as *mut crate::dlls::d3d11::Texture2D;
        crate::dlls::d3d11::desktop_frame_release(&mut t);
        return 0;
    }
    prev - 1
}

unsafe extern "win64" fn dup_set_priv(
    this: *mut Duplication,
    g: *const Guid,
    size: u32,
    data: *const c_void,
) -> i32 {
    crate::dlls::dxgi_private::set(this as *const c_void, g, size, data)
}

unsafe extern "win64" fn dup_set_priv_iface(
    this: *mut Duplication,
    g: *const Guid,
    iface: *const c_void,
) -> i32 {
    crate::dlls::dxgi_private::set_iface(this as *const c_void, g, iface)
}

unsafe extern "win64" fn dup_get_priv(
    this: *mut Duplication,
    g: *const Guid,
    size: *mut u32,
    data: *mut c_void,
) -> i32 {
    crate::dlls::dxgi_private::get(this as *const c_void, g, size, data)
}

unsafe extern "win64" fn dup_get_parent(
    _: *mut Duplication,
    _: *const Guid,
    out: *mut *mut c_void,
) -> i32 {
    if !out.is_null() {
        *out = std::ptr::null_mut();
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn dup_get_desc(this: *mut Duplication, out: *mut DxgiOutduplDesc) {
    if out.is_null() {
        return;
    }
    let r = monitor_rect((*this).index).unwrap_or_default();
    std::ptr::write(
        out,
        DxgiOutduplDesc {
            mode: current_mode(r, DXGI_FORMAT_B8G8R8A8_UNORM),
            rotation: DXGI_MODE_ROTATION_IDENTITY,
            desktop_image_in_system_memory: 0,
        },
    );
}

fn qpc_now() -> i64 {
    let mut v = 0i64;
    crate::dlls::kernel32::query_performance_counter(&mut v);
    v
}

unsafe extern "win64" fn dup_acquire(
    this: *mut Duplication,
    _timeout_ms: u32,
    info: *mut DxgiOutduplFrameInfo,
    res: *mut *mut c_void,
) -> i32 {
    if info.is_null() || res.is_null() {
        return E_INVALIDARG;
    }
    *res = std::ptr::null_mut();
    let mut st = (*this).state.lock().unwrap_or_else(|e| e.into_inner());
    if st.acquired {
        return DXGI_ERROR_INVALID_CALL;
    }
    let Some(r) = monitor_rect((*this).index) else {
        return DXGI_ERROR_WAIT_TIMEOUT;
    };
    let Some((w, h, pixels)) = capture_screen(r) else {
        return DXGI_ERROR_WAIT_TIMEOUT;
    };
    let mut t = st.texture as *mut crate::dlls::d3d11::Texture2D;
    let ok = crate::dlls::d3d11::desktop_frame_resource(&mut t, w, h, &pixels, res);
    st.texture = t as usize;
    if !ok {
        return DXGI_ERROR_WAIT_TIMEOUT;
    }
    st.acquired = true;
    st.size = (w, h);
    let now = qpc_now();
    let mut pt = [0i32; 2];
    crate::dlls::user32_ext::get_cursor_pos(&mut pt);
    let (px, py) = (pt[0], pt[1]);
    std::ptr::write(
        info,
        DxgiOutduplFrameInfo {
            last_present_time: now,
            last_mouse_update_time: now,
            accumulated_frames: 1,
            pointer_x: px - r.left,
            pointer_y: py - r.top,
            pointer_visible: 1,
            ..Default::default()
        },
    );
    S_OK
}

unsafe extern "win64" fn dup_dirty_rects(
    this: *mut Duplication,
    size: u32,
    rects: *mut Rect32,
    required: *mut u32,
) -> i32 {
    if required.is_null() {
        return E_INVALIDARG;
    }
    let st = (*this).state.lock().unwrap_or_else(|e| e.into_inner());
    if !st.acquired {
        return DXGI_ERROR_INVALID_CALL;
    }
    // Toute l'image change : un seul rectangle.
    *required = std::mem::size_of::<Rect32>() as u32;
    if (size as usize) < std::mem::size_of::<Rect32>() || rects.is_null() {
        return DXGI_ERROR_MORE_DATA;
    }
    *rects = Rect32 {
        left: 0,
        top: 0,
        right: st.size.0 as i32,
        bottom: st.size.1 as i32,
    };
    S_OK
}

unsafe extern "win64" fn dup_move_rects(
    this: *mut Duplication,
    _size: u32,
    _rects: *mut c_void,
    required: *mut u32,
) -> i32 {
    if required.is_null() {
        return E_INVALIDARG;
    }
    if !(*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .acquired
    {
        return DXGI_ERROR_INVALID_CALL;
    }
    *required = 0;
    S_OK
}

unsafe extern "win64" fn dup_pointer_shape(
    this: *mut Duplication,
    _size: u32,
    _buf: *mut c_void,
    required: *mut u32,
    shape_info: *mut c_void,
) -> i32 {
    if required.is_null() {
        return E_INVALIDARG;
    }
    if !(*this)
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .acquired
    {
        return DXGI_ERROR_INVALID_CALL;
    }
    // Pas de forme nouvelle : PointerShapeBufferSize valait 0.
    *required = 0;
    if !shape_info.is_null() {
        // DXGI_OUTDUPL_POINTER_SHAPE_INFO : 5 UINT + POINT = 28 octets.
        std::ptr::write_bytes(shape_info.cast::<u8>(), 0, 28);
    }
    S_OK
}

unsafe extern "win64" fn dup_map(_: *mut Duplication, _: *mut c_void) -> i32 {
    // L'image est dans une texture, pas en mémoire système.
    DXGI_ERROR_UNSUPPORTED
}

unsafe extern "win64" fn dup_unmap(_: *mut Duplication) -> i32 {
    DXGI_ERROR_INVALID_CALL
}

unsafe extern "win64" fn dup_release_frame(this: *mut Duplication) -> i32 {
    let mut st = (*this).state.lock().unwrap_or_else(|e| e.into_inner());
    if !st.acquired {
        return DXGI_ERROR_INVALID_CALL;
    }
    st.acquired = false;
    S_OK
}

static DUPLICATION_VTABLE: DuplicationVTable = DuplicationVTable {
    query_interface: dup_qi,
    add_ref: dup_add_ref,
    release: dup_release,
    set_private_data: dup_set_priv,
    set_private_data_interface: dup_set_priv_iface,
    get_private_data: dup_get_priv,
    get_parent: dup_get_parent,
    get_desc: dup_get_desc,
    acquire_next_frame: dup_acquire,
    get_frame_dirty_rects: dup_dirty_rects,
    get_frame_move_rects: dup_move_rects,
    get_frame_pointer_shape: dup_pointer_shape,
    map_desktop_surface: dup_map,
    unmap_desktop_surface: dup_unmap,
    release_frame: dup_release_frame,
};

// ────────────────────── Lecture de l'écran X ──────────────────────

struct XScreen {
    conn: x11rb::rust_connection::RustConnection,
    root: u32,
    /// Pixels 32 bits, rouge/vert/bleu en 16/8/0, octets de poids faible
    /// d'abord : une ligne de GetImage est déjà du BGRx.
    bgrx: bool,
}

static XSCREEN: Mutex<Option<XScreen>> = Mutex::new(None);

fn open_xscreen() -> Option<XScreen> {
    use x11rb::connection::Connection;
    let (conn, n) = x11rb::connect(None).ok()?;
    let setup = conn.setup();
    let screen = setup.roots.get(n)?;
    let root = screen.root;
    let bpp = setup
        .pixmap_formats
        .iter()
        .find(|f| f.depth == screen.root_depth)
        .map_or(0, |f| f.bits_per_pixel);
    let visual = screen
        .allowed_depths
        .iter()
        .flat_map(|d| d.visuals.iter())
        .find(|v| v.visual_id == screen.root_visual)?;
    let bgrx = bpp == 32
        && visual.red_mask == 0x00ff_0000
        && visual.green_mask == 0x0000_ff00
        && visual.blue_mask == 0x0000_00ff
        && setup.image_byte_order == x11rb::protocol::xproto::ImageOrder::LSB_FIRST;
    Some(XScreen { conn, root, bgrx })
}

/// Image BGRA (alpha opaque) du rectangle `r` de l'écran X.
fn capture_screen(r: Rect32) -> Option<(u32, u32, Vec<u8>)> {
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};
    let w = (r.right - r.left).clamp(1, 16384) as u16;
    let h = (r.bottom - r.top).clamp(1, 16384) as u16;
    let mut guard = XSCREEN.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = open_xscreen();
    }
    let xs = guard.as_ref()?;
    if !xs.bgrx {
        crate::log_warn!(
            "dxgi",
            "copie du bureau : format d'écran X non pris en charge"
        );
        return None;
    }
    let reply = match xs
        .conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            xs.root,
            r.left as i16,
            r.top as i16,
            w,
            h,
            !0,
        )
        .ok()
        .and_then(|c| c.reply().ok())
    {
        Some(reply) => reply,
        None => {
            // Connexion perdue : rouverte au prochain appel.
            *guard = None;
            return None;
        }
    };
    let mut data = reply.data;
    let need = w as usize * h as usize * 4;
    if data.len() < need {
        return None;
    }
    data.truncate(need);
    to_opaque_bgra(&mut data);
    Some((u32::from(w), u32::from(h), data))
}

/// BGRx → BGRA opaque (l'octet de remplissage du serveur X est quelconque).
fn to_opaque_bgra(data: &mut [u8]) {
    for p in data.as_chunks_mut::<4>().0 {
        p[3] = 0xff;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structures_have_their_windows_sizes() {
        assert_eq!(std::mem::size_of::<DxgiOutputDesc>(), 96);
        assert_eq!(std::mem::size_of::<DxgiModeDesc>(), 28);
        assert_eq!(std::mem::size_of::<DxgiOutduplDesc>(), 36);
        assert_eq!(std::mem::size_of::<DxgiOutduplFrameInfo>(), 48);
        assert_eq!(std::mem::size_of::<DxgiOutputVTable>() / 8, 23);
        assert_eq!(std::mem::size_of::<DuplicationVTable>() / 8, 15);
    }

    #[test]
    fn output_desc_names_the_display_and_its_monitor_handle() {
        let r = Rect32 {
            left: 0,
            top: 0,
            right: 1600,
            bottom: 900,
        };
        let d = output_desc(0, r);
        let name: String =
            char::decode_utf16(d.device_name.iter().copied().take_while(|&c| c != 0))
                .map(|c| c.unwrap())
                .collect();
        assert_eq!(name, "\\\\.\\DISPLAY1");
        assert_eq!(d.monitor, 1);
        assert_eq!(d.desktop_coordinates, r);
        assert_eq!(d.rotation, DXGI_MODE_ROTATION_IDENTITY);
        let m = current_mode(r, 0);
        assert_eq!(
            (m.width, m.height, m.format),
            (1600, 900, DXGI_FORMAT_B8G8R8A8_UNORM)
        );
    }

    #[test]
    fn enum_outputs_lists_the_monitors_then_stops() {
        let n = crate::dlls::monitors::list().len() as u32;
        let mut p = std::ptr::null_mut();
        unsafe {
            assert_eq!(enum_output(std::ptr::null_mut(), 0, &mut p), S_OK);
            let o = p as *mut DxgiOutput;
            let mut d = std::mem::zeroed::<DxgiOutputDesc>();
            assert_eq!(out_get_desc(o, &mut d), S_OK);
            assert_eq!(d.monitor, 1);
            let mut o1 = std::ptr::null_mut();
            assert_eq!(out_qi(o, &IID_DXGI_OUTPUT1, &mut o1), S_OK);
            out_release(o1.cast());
            let mut num = 0u32;
            assert_eq!(
                out_mode_list(o, 87, 0, &mut num, std::ptr::null_mut()),
                S_OK
            );
            assert_eq!(num, 1);
            assert_eq!(out_release(o), 0);
            assert_eq!(
                enum_output(std::ptr::null_mut(), n, &mut p),
                DXGI_ERROR_NOT_FOUND
            );
            assert!(p.is_null());
        }
    }

    #[test]
    fn duplication_needs_an_acquired_frame_before_release() {
        let mut p = std::ptr::null_mut();
        unsafe {
            assert_eq!(enum_output(std::ptr::null_mut(), 0, &mut p), S_OK);
            let o = p as *mut DxgiOutput;
            let mut dup = std::ptr::null_mut();
            let fake_device = 8usize as *mut c_void;
            assert_eq!(out_duplicate(o, fake_device, &mut dup), S_OK);
            let d = dup as *mut Duplication;
            assert_eq!(dup_release_frame(d), DXGI_ERROR_INVALID_CALL);
            let mut req = 0u32;
            assert_eq!(
                dup_dirty_rects(d, 0, std::ptr::null_mut(), &mut req),
                DXGI_ERROR_INVALID_CALL
            );
            let mut desc = std::mem::zeroed::<DxgiOutduplDesc>();
            dup_get_desc(d, &mut desc);
            assert_eq!(desc.mode.format, DXGI_FORMAT_B8G8R8A8_UNORM);
            assert_eq!(dup_release(d), 0);
            out_release(o);
        }
    }

    #[test]
    fn padding_byte_becomes_opaque_alpha() {
        let mut px = vec![1, 2, 3, 0, 4, 5, 6, 7];
        to_opaque_bgra(&mut px);
        assert_eq!(px, vec![1, 2, 3, 0xff, 4, 5, 6, 0xff]);
    }
}
