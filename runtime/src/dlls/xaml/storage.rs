//! Fichiers, tampons et opérations asynchrones servis par le moteur XAML :
//! ce qu'il faut à React Native pour lire son paquet de scripts
//! (`StorageFile.GetFileFromPathAsync`, `FileIO.ReadBufferAsync`,
//! `DataReader.FromBuffer`…). Comportement décrit par la documentation
//! publique (Learn) de Windows.Storage et Windows.Foundation.
//!
//! Les opérations sont faites tout de suite : l'objet rendu est déjà
//! terminé (ou en erreur), et le gestionnaire `Completed` part dès qu'il
//! est posé.

use super::{new_object, table, Call, Obj, Val};
use crate::dlls::comobj::{Guid, E_NOTIMPL, S_OK};

/// AsyncStatus (Learn) : Completed, Error.
const COMPLETED: u32 = 1;
const ERROR: u32 = 3;
/// HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND).
const E_FILE_NOT_FOUND: i32 = 0x8007_0002u32 as i32;
/// E_BOUNDS : lecture au-delà du tampon.
const E_BOUNDS: i32 = 0x8000_000Bu32 as i32;

/// IBufferByteAccess (robuffer.h) : Buffer(byte**).
pub const IID_BUFFER_BYTE_ACCESS: Guid = crate::dlls::comobj::guid(
    0x905A_0FEF,
    0xBC53,
    0x11DF,
    [0x8C, 0x49, 0x00, 0x1E, 0x4F, 0xC6, 0x86, 0xDA],
);

fn u32_val(n: u32) -> Val {
    Val::Raw(n.to_le_bytes().to_vec())
}

/// Opération terminée de type `iface` (IAsyncOperation`1<T> ou
/// IAsyncAction) : résultat `result`, ou erreur `error`. Rend un pointeur
/// avec une référence.
fn finished(iface: &str, result: Option<Val>, error: i32) -> usize {
    let t = table::get();
    let mut ifaces = Vec::new();
    if let Some(&i) = t.iface_by_name.get(iface) {
        ifaces.push(i);
    }
    if let Some(&i) = t.iface_by_name.get("Windows.Foundation.IAsyncInfo") {
        ifaces.push(i);
    }
    if ifaces.len() < 2 {
        crate::log_warn!(
            "xaml",
            "opération asynchrone : interface {iface} absente de la table"
        );
    }
    let o = new_object(iface, ifaces, 0);
    o.set_prop(
        "@status",
        u32_val(if error < 0 { ERROR } else { COMPLETED }),
    );
    o.set_prop("@error", Val::Raw(error.to_le_bytes().to_vec()));
    if let Some(r) = result {
        o.set_prop("@result", r);
    }
    o.default_ptr()
}

/// Rend dans le paramètre `i` une opération terminée.
fn out_finished(c: &Call, i: usize, result: Option<Val>, error: i32) -> i32 {
    let p = finished(c.param(i).ty, result, error);
    let r = c.out_obj(i, p);
    unsafe { super::release(p) };
    r
}

/// Chemin Linux d'un chemin Windows.
fn linux(path: &str) -> std::path::PathBuf {
    crate::paths::to_linux(path)
}

fn new_file(win_path: &str) -> &'static Obj {
    let o = super::new_instance("Windows.Storage.StorageFile", 0);
    let name = win_path.rsplit(['\\', '/']).next().unwrap_or(win_path);
    o.set_prop("Path", Val::Str(unsafe { super::new_hstring(win_path) }));
    o.set_prop("Name", Val::Str(unsafe { super::new_hstring(name) }));
    o
}

/// Chemin Windows d'un fichier rendu par `GetFileFrom…` (objet du moteur).
fn file_path(p: usize) -> Option<String> {
    let o = unsafe { super::obj_of(p) }?;
    Some(o.prop("Path")?.text())
}

/// Dossier du programme principal (pour `ms-appx:///`).
fn app_dir() -> String {
    let Some(f) = crate::dlls::lookup("kernel32", "GetModuleFileNameW") else {
        return String::new();
    };
    let f: unsafe extern "win64" fn(usize, *mut u16, u32) -> u32 =
        unsafe { std::mem::transmute(f) };
    let mut buf = [0u16; 1024];
    let n = unsafe { f(0, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let s = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
    match s.rfind('\\') {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// Chemin Windows d'une adresse `ms-appx:///…` ou `file:///…`.
fn uri_path(uri: &str) -> Option<String> {
    let lower = uri.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("ms-appx:///").map(|_| &uri[11..]) {
        return Some(format!("{}\\{}", app_dir(), rest.replace('/', "\\")));
    }
    if lower.starts_with("file:///") {
        return Some(uri[8..].replace('/', "\\"));
    }
    None
}

/// Texte d'un objet Windows.Foundation.Uri (IUriRuntimeClass.AbsoluteUri,
/// première méthode après IInspectable).
fn uri_text(uri: usize) -> String {
    if uri == 0 {
        return String::new();
    }
    unsafe {
        let f: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(super::vfn(uri, 6));
        let mut h = 0usize;
        if f(uri, &mut h) < 0 {
            return String::new();
        }
        let s = Val::Str(h).text();
        s
    }
}

fn read(win_path: &str) -> Result<Vec<u8>, i32> {
    std::fs::read(linux(win_path)).map_err(|_| E_FILE_NOT_FOUND)
}

fn new_buffer(data: Vec<u8>) -> &'static Obj {
    let o = super::new_instance("Windows.Storage.Streams.Buffer", 0);
    let n = data.len() as u32;
    o.set_prop("Length", u32_val(n));
    o.set_prop("Capacity", u32_val(n));
    o.set_prop("@data", Val::Raw(data));
    o
}

/// Octets d'un IBuffer : objet du moteur, ou tampon étranger lu par
/// IBufferByteAccess.
fn buffer_bytes(p: usize) -> Vec<u8> {
    if p == 0 {
        return Vec::new();
    }
    unsafe {
        if let Some(o) = super::obj_of(p) {
            let len = o.prop("Length").and_then(|v| v.as_raw_u64()).unwrap_or(0) as usize;
            let s = o.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(Val::Raw(b)) = s.props.get("@data") {
                return b[..len.min(b.len())].to_vec();
            }
            return Vec::new();
        }
        let Some(ba) = super::query(p, &IID_BUFFER_BYTE_ACCESS) else {
            return Vec::new();
        };
        let get: unsafe extern "win64" fn(usize, *mut *const u8) -> i32 =
            std::mem::transmute(super::vfn(ba, 3));
        let mut ptr = std::ptr::null();
        let ok = get(ba, &mut ptr) >= 0;
        super::release(ba);
        // IBuffer.get_Length : sixième entrée (après IInspectable :
        // Capacity, Length).
        let len_f: unsafe extern "win64" fn(usize, *mut u32) -> i32 =
            std::mem::transmute(super::vfn(p, 7));
        let mut len = 0u32;
        len_f(p, &mut len);
        if !ok || ptr.is_null() {
            return Vec::new();
        }
        std::slice::from_raw_parts(ptr, len as usize).to_vec()
    }
}

fn utf8_text(mut b: &[u8]) -> String {
    if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        b = &b[3..];
    }
    String::from_utf8_lossy(b).into_owned()
}

fn trace(what: &str) {
    if super::trace_on() {
        eprintln!("winlux[xaml] {what}");
    }
}

/// Élément qui a le focus clavier (une référence), ou 0.
static FOCUSED: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

pub(super) fn set_focused(p: usize) {
    if p != 0 {
        unsafe { super::add_ref(p) };
    }
    let old = std::mem::replace(&mut *FOCUSED.lock().unwrap_or_else(|e| e.into_inner()), p);
    if old != 0 {
        unsafe { super::release(old) };
    }
}

/// Élément qui a le focus, s'il y en a un.
pub(super) fn focused() -> Option<usize> {
    Some(*FOCUSED.lock().unwrap_or_else(|e| e.into_inner())).filter(|p| *p != 0)
}

/// `p` (n'importe quelle interface) est-il l'élément focalisé ?
pub(super) fn is_focused(p: usize) -> bool {
    let f = *FOCUSED.lock().unwrap_or_else(|e| e.into_inner());
    f != 0 && unsafe { super::identity(f) == super::identity(p) }
}

/// Statiques de Windows.Storage.
pub fn statics(c: &Call, class: &str) -> Option<i32> {
    let name = c.method.name;
    let n = c.method.params.len();
    match (class, name) {
        // Focus clavier : l'élément demandé devient l'élément focalisé, et
        // l'opération se termine tout de suite avec Succeeded (Forgejo #489).
        ("Windows.UI.Xaml.Input.FocusManager", "TryFocusAsync") => {
            set_focused(c.raw(0) as usize);
            let r = super::new_instance("Windows.UI.Xaml.Input.FocusMovementResult", 0);
            r.set_prop("Succeeded", Val::Raw(vec![1]));
            Some(out_finished(c, n - 1, Some(Val::Obj(r.default_ptr())), 0))
        }
        ("Windows.UI.Xaml.Input.FocusManager", "TryMoveFocusAsync") => {
            let r = super::new_instance("Windows.UI.Xaml.Input.FocusMovementResult", 0);
            r.set_prop("Succeeded", Val::Raw(vec![0]));
            Some(out_finished(c, n - 1, Some(Val::Obj(r.default_ptr())), 0))
        }
        ("Windows.UI.Xaml.Input.FocusManager", "GetFocusedElement") => {
            let f = *FOCUSED.lock().unwrap_or_else(|e| e.into_inner());
            // Val prêté : la référence gardée ici reste à FOCUSED.
            let v = Val::Obj(f);
            // GetFocusedElement() ou GetFocusedElement(xamlRoot) : la sortie
            // est le dernier paramètre.
            let r = c.out(n - 1, Some(&v));
            std::mem::forget(v);
            Some(r)
        }
        (
            "Windows.Storage.StorageFile",
            "GetFileFromPathAsync" | "GetFileFromApplicationUriAsync",
        ) => {
            let path = if name == "GetFileFromPathAsync" {
                // React Native passe « file:///C:\… » : le préfixe est
                // retiré, le reste est un chemin Windows.
                let p = c.value(0).text();
                uri_path(&p)
                    .filter(|_| p.to_ascii_lowercase().starts_with("file:"))
                    .unwrap_or(p)
            } else {
                let u = uri_text(c.raw(0) as usize);
                match uri_path(&u) {
                    Some(p) => p,
                    None => {
                        crate::log_warn!("xaml", "StorageFile.{name} : adresse « {u} » non servie");
                        return Some(out_finished(c, n - 1, None, E_FILE_NOT_FOUND));
                    }
                }
            };
            let exists = linux(&path).is_file();
            trace(&format!(
                "StorageFile.{name}(« {path} ») : {}",
                if exists { "trouvé" } else { "absent" }
            ));
            if !exists {
                return Some(out_finished(c, n - 1, None, E_FILE_NOT_FOUND));
            }
            let f = new_file(&path);
            // La référence de création passe au résultat de l'opération.
            Some(out_finished(
                c,
                n - 1,
                Some(Val::Obj(f.default_ptr())),
                S_OK,
            ))
        }
        (
            "Windows.Storage.FileIO" | "Windows.Storage.PathIO",
            "ReadBufferAsync" | "ReadTextAsync",
        ) => {
            let path = if class == "Windows.Storage.PathIO" {
                Some(c.value(0).text())
            } else {
                file_path(c.raw(0) as usize)
            };
            let Some(path) = path else {
                crate::log_warn!(
                    "xaml",
                    "{class}.{name} : fichier venu d'ailleurs, non servi"
                );
                return Some(out_finished(c, n - 1, None, E_NOTIMPL));
            };
            let data = match read(&path) {
                Ok(d) => d,
                Err(e) => return Some(out_finished(c, n - 1, None, e)),
            };
            trace(&format!(
                "{class}.{name}(« {path} ») : {} octets",
                data.len()
            ));
            if name == "ReadTextAsync" {
                let h = unsafe { super::new_hstring(&utf8_text(&data)) };
                return Some(out_finished(c, n - 1, Some(Val::Str(h)), S_OK));
            }
            let b = new_buffer(data);
            // La référence de création passe au résultat de l'opération.
            Some(out_finished(
                c,
                n - 1,
                Some(Val::Obj(b.default_ptr())),
                S_OK,
            ))
        }
        ("Windows.Storage.Streams.DataReader", "FromBuffer") => {
            let data = buffer_bytes(c.raw(0) as usize);
            let r = new_data_reader(data);
            let out = c.out_obj(1, r.default_ptr());
            r.release_self();
            Some(out)
        }
        _ => None,
    }
}

fn new_data_reader(data: Vec<u8>) -> &'static Obj {
    let o = super::new_instance("Windows.Storage.Streams.DataReader", 0);
    o.set_prop("@data", Val::Raw(data));
    o.set_prop("@pos", Val::Raw(0u64.to_le_bytes().to_vec()));
    o
}

/// Lit `want` octets d'un DataReader et avance.
fn take(o: &Obj, want: usize) -> Result<Vec<u8>, i32> {
    let mut s = o.state.lock().unwrap_or_else(|e| e.into_inner());
    let pos = s
        .props
        .get("@pos")
        .and_then(|v| v.as_raw_u64())
        .unwrap_or(0) as usize;
    let out = match s.props.get("@data") {
        Some(Val::Raw(b)) if pos + want <= b.len() => b[pos..pos + want].to_vec(),
        _ => return Err(E_BOUNDS),
    };
    s.props.insert(
        "@pos".into(),
        Val::Raw(((pos + want) as u64).to_le_bytes().to_vec()),
    );
    Ok(out)
}

fn unconsumed(o: &Obj) -> usize {
    let s = o.state.lock().unwrap_or_else(|e| e.into_inner());
    let pos = s
        .props
        .get("@pos")
        .and_then(|v| v.as_raw_u64())
        .unwrap_or(0) as usize;
    match s.props.get("@data") {
        Some(Val::Raw(b)) => b.len().saturating_sub(pos),
        _ => 0,
    }
}

/// Méthodes d'instance : opérations, tampons, lecteurs, fichiers.
pub fn instance(c: &Call) -> Option<i32> {
    let o = c.obj;
    let iface = c.iface.name;
    let name = c.method.name;
    if iface == "Windows.Foundation.IDeferral" && name == "Complete" {
        let h = o
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .props
            .remove("@handler");
        if let Some(Val::Obj(h)) = &h {
            // Invoke() : quatrième entrée du délégué.
            unsafe {
                let f: unsafe extern "win64" fn(usize) -> i32 =
                    std::mem::transmute(super::vfn(*h, 3));
                f(*h);
            }
        }
        return Some(S_OK);
    }
    if iface.starts_with("Windows.Foundation.IAsyncOperation`1<")
        || iface == "Windows.Foundation.IAsyncAction"
    {
        return Some(match name {
            "put_Completed" => {
                let h = c.raw(0) as usize;
                if h == 0 {
                    return Some(S_OK);
                }
                unsafe { super::add_ref(h) };
                o.set_prop("@handler", Val::Obj(h));
                let status = o.prop("@status").and_then(|v| v.as_raw_u64()).unwrap_or(1) as u32;
                // Invoke(asyncInfo, status) : quatrième entrée du délégué.
                unsafe {
                    let f: unsafe extern "win64" fn(usize, usize, u32) -> i32 =
                        std::mem::transmute(super::vfn(h, 3));
                    f(h, c.this, status);
                }
                S_OK
            }
            "get_Completed" => c.out(0, o.prop("@handler").as_ref()),
            "GetResults" => {
                let err = o.prop("@error").and_then(|v| v.as_raw_u64()).unwrap_or(0) as u32 as i32;
                if err < 0 {
                    if !c.method.params.is_empty() {
                        c.out(0, None);
                    }
                    return Some(err);
                }
                if c.method.params.is_empty() {
                    S_OK
                } else {
                    c.out(0, o.prop("@result").as_ref())
                }
            }
            _ => return None,
        });
    }
    if iface == "Windows.Foundation.IAsyncInfo" {
        return Some(match name {
            "get_Id" => c.out_raw(0, &1u32.to_le_bytes()),
            "get_Status" => c.out(0, o.prop("@status").as_ref()),
            "get_ErrorCode" => c.out(0, o.prop("@error").as_ref()),
            _ => S_OK, // Cancel, Close
        });
    }
    match (o.class.as_str(), name) {
        ("Windows.Storage.StorageFile", "GetBasicPropertiesAsync") => {
            let path = o.prop("Path")?.text();
            let meta = std::fs::metadata(linux(&path)).ok();
            let p = super::new_instance("Windows.Storage.FileProperties.BasicProperties", 0);
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            // DateTime : unités de 100 ns depuis le 1er janvier 1601.
            let modified = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as i64 / 100 + 116_444_736_000_000_000)
                .unwrap_or(0);
            p.set_prop("Size", Val::Raw(size.to_le_bytes().to_vec()));
            p.set_prop("DateModified", Val::Raw(modified.to_le_bytes().to_vec()));
            p.set_prop("ItemDate", Val::Raw(modified.to_le_bytes().to_vec()));
            let n = c.method.params.len();
            // La référence de création passe au résultat de l'opération.
            Some(out_finished(
                c,
                n - 1,
                Some(Val::Obj(p.default_ptr())),
                S_OK,
            ))
        }
        ("Windows.Storage.Streams.DataReader", "get_UnconsumedBufferLength") => {
            Some(c.out_raw(0, &(unconsumed(o) as u32).to_le_bytes()))
        }
        ("Windows.Storage.Streams.DataReader", "ReadBytes") => {
            // Tableau à remplir : (nombre, pointeur).
            let count = c.raw(0) as u32 as usize;
            let dst = c.raw2(0) as *mut u8;
            Some(match take(o, count) {
                Ok(b) => {
                    if !dst.is_null() {
                        unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), dst, b.len()) };
                    }
                    S_OK
                }
                Err(e) => e,
            })
        }
        ("Windows.Storage.Streams.DataReader", "ReadByte") => Some(match take(o, 1) {
            Ok(b) => c.out_raw(0, &b),
            Err(e) => e,
        }),
        ("Windows.Storage.Streams.DataReader", "ReadString") => {
            let count = c.raw(0) as u32 as usize;
            Some(match take(o, count) {
                Ok(b) => {
                    let h = unsafe { super::new_hstring(&String::from_utf8_lossy(&b)) };
                    let v = Val::Str(h);
                    c.out(1, Some(&v))
                }
                Err(e) => e,
            })
        }
        ("Windows.Storage.Streams.DataReader", "ReadBuffer") => {
            let count = c.raw(0) as u32 as usize;
            Some(match take(o, count) {
                Ok(b) => {
                    let buf = new_buffer(b);
                    let r = c.out_obj(1, buf.default_ptr());
                    buf.release_self();
                    r
                }
                Err(e) => e,
            })
        }
        _ => None,
    }
}

/// IBufferByteAccess::Buffer(byte**) d'un tampon du moteur.
pub fn byte_access(obj: &Obj, slot: usize, f: &super::Frame) -> Option<i32> {
    if slot != 3 {
        return None;
    }
    let out = f.int(1) as *mut *mut u8;
    if out.is_null() {
        return Some(crate::dlls::comobj::E_POINTER);
    }
    let mut s = obj.state.lock().unwrap_or_else(|e| e.into_inner());
    let cap = s
        .props
        .get("Capacity")
        .and_then(|v| v.as_raw_u64())
        .unwrap_or(0) as usize;
    let data = s
        .props
        .entry("@data".into())
        .or_insert_with(|| Val::Raw(vec![0; cap]));
    unsafe {
        *out = match data {
            Val::Raw(b) => {
                if b.len() < cap {
                    b.resize(cap, 0);
                }
                b.as_mut_ptr()
            }
            _ => std::ptr::null_mut(),
        };
    }
    Some(S_OK)
}
