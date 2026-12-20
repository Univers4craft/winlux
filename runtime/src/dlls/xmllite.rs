//! XmlLite intégrée (`xmllite.dll`, #3483) : lecteur au fil `IXmlReader`
//! et rédacteur `IXmlWriter`, sur un IStream.
//!
//! OneDrive en a besoin dès le démarrage (FileSyncClient, SyncEngine,
//! OneDrive.App… importent CreateXmlReader et CreateXmlWriter) : sans elle,
//! la DLL n'est pas trouvée et OneDrive.exe s'arrête (0xc02500e3).
//!
//! Sources : documentation publique de XmlLite sur Microsoft Learn
//! (CreateXmlReader, CreateXmlWriter, CreateXmlReaderInputWith…,
//! CreateXmlWriterOutputWith…, IXmlReader, IXmlWriter, XmlNodeType,
//! XmlReaderProperty, XmlWriterProperty) ; identifiants d'interface,
//! ordre des méthodes et codes d'erreur tels que les publie windows-rs
//! (licence MIT, crates/libs/windows/src/Windows/Win32/Data/Xml/XmlLite/
//! mod.rs). L'analyse et l'écriture sont dans xmllite/lecture.rs et
//! xmllite/ecriture.rs.
//!
//! Servis : tout IXmlReader ; tout IXmlWriter, avec WriteNode,
//! WriteNodeShallow et WriteAttributes depuis notre propre lecteur ;
//! encodages UTF-8 et UTF-16 en sortie. Pas servis : IXmlWriterLite et
//! IXmlResolver (E_NOINTERFACE, journalisé), les entités d'une DTD.

mod ecriture;
mod lecture;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use super::audio_com::VTable;
use super::comobj::{
    guid, log_no_interface, Guid, E_INVALIDARG, E_NOINTERFACE, E_POINTER, IID_IUNKNOWN, S_FALSE,
    S_OK,
};
use ecriture::Writer;
use lecture::{Node, Options};

const E_UNEXPECTED: i32 = 0x8000_FFFFu32 as i32;

pub const IID_IXMLREADER: Guid = guid(
    0x7279_FC81,
    0x709D,
    0x4095,
    [0xB6, 0x3D, 0x69, 0xFE, 0x4B, 0x0D, 0x90, 0x30],
);
pub const IID_IXMLWRITER: Guid = guid(
    0x7279_FC88,
    0x709D,
    0x4095,
    [0xB6, 0x3D, 0x69, 0xFE, 0x4B, 0x0D, 0x90, 0x30],
);
const IID_ISTREAM: Guid = guid(0x0000_000C, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_ISEQUENTIALSTREAM: Guid = guid(
    0x0C73_3A30,
    0x2A1C,
    0x11CE,
    [0xAD, 0xE5, 0x00, 0xAA, 0x00, 0x44, 0x77, 0x3D],
);

// ── Appels COM sur les objets du programme ─────────────────────────

unsafe fn method(p: usize, index: usize) -> usize {
    *(*(p as *const *const usize)).add(index)
}

unsafe fn add_ref(p: usize) {
    let f: unsafe extern "win64" fn(usize) -> u32 = std::mem::transmute(method(p, 1));
    f(p);
}

unsafe fn release(p: usize) {
    if p != 0 {
        let f: unsafe extern "win64" fn(usize) -> u32 = std::mem::transmute(method(p, 2));
        f(p);
    }
}

/// IStream ou ISequentialStream de `p`, avec une référence.
unsafe fn stream_of(p: usize) -> Option<usize> {
    let qi: unsafe extern "win64" fn(usize, *const Guid, *mut usize) -> i32 =
        std::mem::transmute(method(p, 0));
    for iid in [IID_ISTREAM, IID_ISEQUENTIALSTREAM] {
        let mut s = 0usize;
        if qi(p, &iid, &mut s) >= 0 && s != 0 {
            return Some(s);
        }
    }
    None
}

/// Lit tout le flux (ISequentialStream::Read).
unsafe fn read_all(stream: usize) -> Result<Vec<u8>, i32> {
    let read: unsafe extern "win64" fn(usize, *mut u8, u32, *mut u32) -> i32 =
        std::mem::transmute(method(stream, 3));
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let mut n = 0u32;
        let hr = read(stream, buf.as_mut_ptr(), buf.len() as u32, &mut n);
        if hr < 0 {
            return Err(hr);
        }
        out.extend_from_slice(&buf[..(n as usize).min(buf.len())]);
        if n == 0 || hr == S_FALSE {
            return Ok(out);
        }
    }
}

/// ISequentialStream::Write de tout `data`.
unsafe fn write_all(stream: usize, data: &[u8]) -> i32 {
    let write: unsafe extern "win64" fn(usize, *const u8, u32, *mut u32) -> i32 =
        std::mem::transmute(method(stream, 4));
    let mut done = 0usize;
    while done < data.len() {
        let mut n = 0u32;
        let chunk = (data.len() - done).min(u32::MAX as usize) as u32;
        let hr = write(stream, data[done..].as_ptr(), chunk, &mut n);
        if hr < 0 {
            return hr;
        }
        if n == 0 {
            break;
        }
        done += n as usize;
    }
    S_OK
}

unsafe fn wstr(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
}

fn not_served(what: &str) {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.iter().any(|m| m == what) {
        seen.push(what.to_string());
        crate::log_warn!("xmllite", "XmlLite : {what} pas encore servi");
    }
}

/// Encodage demandé par nom (`utf-8`, `utf-16`, `unicode`…) : UTF-16 ?
fn utf16_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    if !matches!(
        n.as_str(),
        "utf-8" | "utf8" | "utf-16" | "utf-16le" | "unicode" | "ucs-2"
    ) {
        not_served(&format!("l'encodage {name} (UTF-8 utilisé)"));
    }
    matches!(n.as_str(), "utf-16" | "utf-16le" | "unicode" | "ucs-2")
}

// ── Entrée et sortie avec encodage ─────────────────────────────────

/// Objet rendu par CreateXmlReaderInputWith… et CreateXmlWriterOutputWith… :
/// le flux, l'encodage et l'URI de base, à passer à SetInput ou SetOutput.
#[repr(C)]
struct Wrap {
    vt: *const (),
    refs: AtomicU32,
    stream: usize,
    utf16: bool,
    base: String,
}

static WRAP_VT: VTable<3> = VTable([
    wrap_qi as *const (),
    wrap_add_ref as *const (),
    wrap_release as *const (),
]);

unsafe extern "win64" fn wrap_qi(this: *mut Wrap, iid: *const Guid, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    if !iid.is_null() && *iid == IID_IUNKNOWN {
        wrap_add_ref(this);
        *out = this as usize;
        return S_OK;
    }
    E_NOINTERFACE
}

unsafe extern "win64" fn wrap_add_ref(this: *mut Wrap) -> u32 {
    (*this).refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "win64" fn wrap_release(this: *mut Wrap) -> u32 {
    let n = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        let b = Box::from_raw(this);
        release(b.stream);
    }
    n
}

unsafe fn wrap_of(p: usize) -> Option<&'static Wrap> {
    if p != 0 && *(p as *const *const ()) == WRAP_VT.ptr() {
        Some(&*(p as *const Wrap))
    } else {
        None
    }
}

unsafe fn new_wrap(stream: usize, utf16: bool, base: String, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    if stream == 0 {
        return E_INVALIDARG;
    }
    let Some(s) = stream_of(stream) else {
        return E_NOINTERFACE;
    };
    let w = Box::new(Wrap {
        vt: WRAP_VT.ptr(),
        refs: AtomicU32::new(1),
        stream: s,
        utf16,
        base,
    });
    *out = Box::into_raw(w) as usize;
    S_OK
}

pub unsafe extern "win64" fn create_xml_reader_input_with_encoding_code_page(
    stream: usize,
    _malloc: usize,
    code_page: u32,
    _hint: i32,
    base: *const u16,
    out: *mut usize,
) -> i32 {
    new_wrap(
        stream,
        code_page == 1200,
        wstr(base).unwrap_or_default(),
        out,
    )
}

pub unsafe extern "win64" fn create_xml_reader_input_with_encoding_name(
    stream: usize,
    _malloc: usize,
    name: *const u16,
    _hint: i32,
    base: *const u16,
    out: *mut usize,
) -> i32 {
    let utf16 = wstr(name).is_some_and(|n| utf16_name(&n));
    new_wrap(stream, utf16, wstr(base).unwrap_or_default(), out)
}

pub unsafe extern "win64" fn create_xml_writer_output_with_encoding_code_page(
    stream: usize,
    _malloc: usize,
    code_page: u32,
    out: *mut usize,
) -> i32 {
    if code_page != 1200 && code_page != 65001 {
        not_served(&format!("la page de code {code_page} (UTF-8 utilisé)"));
    }
    new_wrap(stream, code_page == 1200, String::new(), out)
}

pub unsafe extern "win64" fn create_xml_writer_output_with_encoding_name(
    stream: usize,
    _malloc: usize,
    name: *const u16,
    out: *mut usize,
) -> i32 {
    let utf16 = wstr(name).is_some_and(|n| utf16_name(&n));
    new_wrap(stream, utf16, String::new(), out)
}

// ── IXmlReader ──────────────────────────────────────────────────────

#[derive(Default)]
struct ReaderState {
    stream: usize,
    utf16: bool,
    base: String,
    opts: Options,
    loaded: bool,
    nodes: Vec<Node>,
    fault: Option<lecture::Fault>,
    /// Nœud courant ; `nodes.len()` une fois la fin atteinte.
    cur: Option<usize>,
    attr: Option<usize>,
    /// XmlReadState : 0 initial, 1 en cours, 2 erreur, 3 fin, 4 fermé.
    read_state: isize,
    /// Partie de la valeur déjà rendue par ReadValueChunk (unités UTF-16).
    chunk: usize,
    /// Chaînes rendues au programme, valables jusqu'au Read suivant.
    held: Vec<Vec<u16>>,
}

impl ReaderState {
    fn node(&self) -> Option<&Node> {
        self.cur.and_then(|c| self.nodes.get(c))
    }

    fn attr(&self) -> Option<&lecture::Attr> {
        self.node()
            .and_then(|n| self.attr.and_then(|a| n.attrs.get(a)))
    }

    fn reset_input(&mut self) {
        unsafe { release(self.stream) };
        let opts = self.opts;
        *self = ReaderState {
            opts,
            ..ReaderState::default()
        };
    }

    fn load(&mut self) -> Result<(), i32> {
        if self.loaded {
            return Ok(());
        }
        if self.stream == 0 {
            return Err(E_UNEXPECTED);
        }
        let bytes = unsafe { read_all(self.stream)? };
        let text = lecture::decode(&bytes, self.utf16);
        let (nodes, fault) = lecture::parse(&text, self.opts);
        self.nodes = nodes;
        self.fault = fault;
        self.loaded = true;
        Ok(())
    }

    /// Avance d'un nœud : type rendu, ou erreur d'analyse.
    fn read(&mut self) -> Result<u32, i32> {
        self.load()?;
        self.held.clear();
        self.attr = None;
        self.chunk = 0;
        let next = self.cur.map_or(0, |c| (c + 1).min(self.nodes.len()));
        self.cur = Some(next);
        if let Some(n) = self.nodes.get(next) {
            self.read_state = 1;
            return Ok(n.kind);
        }
        if let Some(f) = self.fault {
            self.read_state = 2;
            return Err(f.hr);
        }
        self.read_state = 3;
        Ok(lecture::NONE)
    }

    fn node_type(&self) -> u32 {
        if self.attr().is_some() {
            lecture::ATTRIBUTE
        } else {
            self.node().map_or(lecture::NONE, |n| n.kind)
        }
    }

    /// Préfixe, local, espace, valeur du nœud ou de l'attribut courant.
    fn names(&self) -> (String, String, String, String) {
        if let Some(a) = self.attr() {
            return (
                a.prefix.clone(),
                a.local.clone(),
                a.ns.clone(),
                a.value.clone(),
            );
        }
        match self.node() {
            Some(n) => (
                n.prefix.clone(),
                n.local.clone(),
                n.ns.clone(),
                n.value.clone(),
            ),
            None => Default::default(),
        }
    }

    unsafe fn give(&mut self, s: &str, out: *mut *const u16, len: *mut u32) -> i32 {
        self.give_units(s.encode_utf16().collect(), out, len)
    }

    unsafe fn give_units(&mut self, mut u: Vec<u16>, out: *mut *const u16, len: *mut u32) -> i32 {
        if out.is_null() {
            return E_INVALIDARG;
        }
        let n = u.len();
        u.push(0);
        *out = u.as_ptr();
        self.held.push(u);
        if !len.is_null() {
            *len = n as u32;
        }
        S_OK
    }
}

#[repr(C)]
struct Reader {
    vt: *const (),
    refs: AtomicU32,
    st: Mutex<ReaderState>,
}

impl Reader {
    fn lock(&self) -> std::sync::MutexGuard<'_, ReaderState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
}

static READER_VT: VTable<26> = VTable([
    r_qi as *const (),
    r_add_ref as *const (),
    r_release as *const (),
    r_set_input as *const (),
    r_get_property as *const (),
    r_set_property as *const (),
    r_read as *const (),
    r_get_node_type as *const (),
    r_move_to_first_attribute as *const (),
    r_move_to_next_attribute as *const (),
    r_move_to_attribute_by_name as *const (),
    r_move_to_element as *const (),
    r_get_qualified_name as *const (),
    r_get_namespace_uri as *const (),
    r_get_local_name as *const (),
    r_get_prefix as *const (),
    r_get_value as *const (),
    r_read_value_chunk as *const (),
    r_get_base_uri as *const (),
    r_is_default as *const (),
    r_is_empty_element as *const (),
    r_get_line_number as *const (),
    r_get_line_position as *const (),
    r_get_attribute_count as *const (),
    r_get_depth as *const (),
    r_is_eof as *const (),
]);

unsafe fn reader_of(p: usize) -> Option<&'static Reader> {
    if p != 0 && *(p as *const *const ()) == READER_VT.ptr() {
        Some(&*(p as *const Reader))
    } else {
        None
    }
}

unsafe extern "win64" fn r_qi(this: *mut Reader, iid: *const Guid, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    if !iid.is_null() && (*iid == IID_IUNKNOWN || *iid == IID_IXMLREADER) {
        r_add_ref(this);
        *out = this as usize;
        return S_OK;
    }
    log_no_interface("IXmlReader", iid);
    E_NOINTERFACE
}

unsafe extern "win64" fn r_add_ref(this: *mut Reader) -> u32 {
    (*this).refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "win64" fn r_release(this: *mut Reader) -> u32 {
    let n = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        let b = Box::from_raw(this);
        b.lock().reset_input();
    }
    n
}

unsafe extern "win64" fn r_set_input(this: *mut Reader, input: usize) -> i32 {
    let mut st = (*this).lock();
    st.reset_input();
    if input == 0 {
        st.read_state = 4;
        return S_OK;
    }
    if let Some(w) = wrap_of(input) {
        add_ref(w.stream);
        st.stream = w.stream;
        st.utf16 = w.utf16;
        st.base = w.base.clone();
        return S_OK;
    }
    match stream_of(input) {
        Some(s) => {
            st.stream = s;
            S_OK
        }
        None => {
            not_served("une entrée qui n'est pas un flux");
            E_NOINTERFACE
        }
    }
}

unsafe extern "win64" fn r_get_property(this: *mut Reader, prop: u32, value: *mut isize) -> i32 {
    if value.is_null() {
        return E_INVALIDARG;
    }
    let st = (*this).lock();
    *value = match prop {
        1 => {
            if st.opts.fragment {
                1
            } else {
                2
            }
        }
        4 => st.opts.dtd as isize,
        5 => st.read_state,
        6 => 0,
        7 => 100_000,
        _ => 0,
    };
    S_OK
}

unsafe extern "win64" fn r_set_property(this: *mut Reader, prop: u32, value: isize) -> i32 {
    let mut st = (*this).lock();
    match prop {
        // XmlConformanceLevel : Fragment (1) ; Auto (0) se comporte en document.
        1 => st.opts.fragment = value == 1,
        4 => st.opts.dtd = value == 1,
        0 | 2 | 3 | 6 | 7 => {}
        5 => return E_INVALIDARG,
        _ => return E_INVALIDARG,
    }
    S_OK
}

unsafe extern "win64" fn r_read(this: *mut Reader, kind: *mut u32) -> i32 {
    let mut st = (*this).lock();
    let r = st.read();
    let k = r.unwrap_or(lecture::NONE);
    if !kind.is_null() {
        *kind = k;
    }
    match r {
        Err(hr) => hr,
        Ok(lecture::NONE) => S_FALSE,
        Ok(_) => S_OK,
    }
}

unsafe extern "win64" fn r_get_node_type(this: *mut Reader, kind: *mut u32) -> i32 {
    if kind.is_null() {
        return E_INVALIDARG;
    }
    *kind = (*this).lock().node_type();
    S_OK
}

unsafe extern "win64" fn r_move_to_first_attribute(this: *mut Reader) -> i32 {
    let mut st = (*this).lock();
    if st.node().is_some_and(|n| !n.attrs.is_empty()) {
        st.attr = Some(0);
        st.chunk = 0;
        S_OK
    } else {
        S_FALSE
    }
}

unsafe extern "win64" fn r_move_to_next_attribute(this: *mut Reader) -> i32 {
    let mut st = (*this).lock();
    let count = st.node().map_or(0, |n| n.attrs.len());
    let next = st.attr.map_or(0, |a| a + 1);
    if next < count {
        st.attr = Some(next);
        st.chunk = 0;
        S_OK
    } else {
        S_FALSE
    }
}

unsafe extern "win64" fn r_move_to_attribute_by_name(
    this: *mut Reader,
    local: *const u16,
    ns: *const u16,
) -> i32 {
    let Some(local) = wstr(local) else {
        return E_INVALIDARG;
    };
    let ns = wstr(ns).unwrap_or_default();
    let mut st = (*this).lock();
    let found = st
        .node()
        .and_then(|n| n.attrs.iter().position(|a| a.local == local && a.ns == ns));
    match found {
        Some(k) => {
            st.attr = Some(k);
            st.chunk = 0;
            S_OK
        }
        None => S_FALSE,
    }
}

unsafe extern "win64" fn r_move_to_element(this: *mut Reader) -> i32 {
    let mut st = (*this).lock();
    if st.attr.take().is_some() {
        st.chunk = 0;
        S_OK
    } else {
        S_FALSE
    }
}

unsafe extern "win64" fn r_get_qualified_name(
    this: *mut Reader,
    out: *mut *const u16,
    len: *mut u32,
) -> i32 {
    let mut st = (*this).lock();
    let (p, l, _, _) = st.names();
    st.give(&lecture::qualified(&p, &l), out, len)
}

unsafe extern "win64" fn r_get_namespace_uri(
    this: *mut Reader,
    out: *mut *const u16,
    len: *mut u32,
) -> i32 {
    let mut st = (*this).lock();
    let (_, _, ns, _) = st.names();
    st.give(&ns, out, len)
}

unsafe extern "win64" fn r_get_local_name(
    this: *mut Reader,
    out: *mut *const u16,
    len: *mut u32,
) -> i32 {
    let mut st = (*this).lock();
    let (_, l, _, _) = st.names();
    st.give(&l, out, len)
}

unsafe extern "win64" fn r_get_prefix(
    this: *mut Reader,
    out: *mut *const u16,
    len: *mut u32,
) -> i32 {
    let mut st = (*this).lock();
    let (p, _, _, _) = st.names();
    st.give(&p, out, len)
}

unsafe extern "win64" fn r_get_value(
    this: *mut Reader,
    out: *mut *const u16,
    len: *mut u32,
) -> i32 {
    let mut st = (*this).lock();
    let (_, _, _, v) = st.names();
    let u: Vec<u16> = v.encode_utf16().collect();
    let from = st.chunk.min(u.len());
    st.give_units(u[from..].to_vec(), out, len)
}

unsafe extern "win64" fn r_read_value_chunk(
    this: *mut Reader,
    buf: *mut u16,
    size: u32,
    read: *mut u32,
) -> i32 {
    if buf.is_null() || read.is_null() {
        return E_INVALIDARG;
    }
    let mut st = (*this).lock();
    let (_, _, _, v) = st.names();
    let u: Vec<u16> = v.encode_utf16().collect();
    let from = st.chunk.min(u.len());
    let n = (u.len() - from).min(size as usize);
    std::ptr::copy_nonoverlapping(u[from..].as_ptr(), buf, n);
    st.chunk = from + n;
    *read = n as u32;
    if n == 0 {
        S_FALSE
    } else {
        S_OK
    }
}

unsafe extern "win64" fn r_get_base_uri(
    this: *mut Reader,
    out: *mut *const u16,
    len: *mut u32,
) -> i32 {
    let mut st = (*this).lock();
    let base = st.base.clone();
    st.give(&base, out, len)
}

unsafe extern "win64" fn r_is_default(_this: *mut Reader) -> i32 {
    0
}

unsafe extern "win64" fn r_is_empty_element(this: *mut Reader) -> i32 {
    let st = (*this).lock();
    st.node()
        .is_some_and(|n| n.kind == lecture::ELEMENT && n.empty && st.attr.is_none()) as i32
}

unsafe fn position(this: *mut Reader, out: *mut u32, line: bool) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    let st = (*this).lock();
    let (l, c) = if let Some(a) = st.attr() {
        (a.line, a.col)
    } else if let Some(n) = st.node() {
        (n.line, n.col)
    } else if let (Some(f), 2) = (st.fault, st.read_state) {
        (f.line, f.col)
    } else {
        (0, 0)
    };
    *out = if line { l } else { c };
    S_OK
}

unsafe extern "win64" fn r_get_line_number(this: *mut Reader, out: *mut u32) -> i32 {
    position(this, out, true)
}

unsafe extern "win64" fn r_get_line_position(this: *mut Reader, out: *mut u32) -> i32 {
    position(this, out, false)
}

unsafe extern "win64" fn r_get_attribute_count(this: *mut Reader, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    *out = (*this).lock().node().map_or(0, |n| n.attrs.len() as u32);
    S_OK
}

unsafe extern "win64" fn r_get_depth(this: *mut Reader, out: *mut u32) -> i32 {
    if out.is_null() {
        return E_INVALIDARG;
    }
    let st = (*this).lock();
    *out = st.node().map_or(0, |n| n.depth) + st.attr.is_some() as u32;
    S_OK
}

unsafe extern "win64" fn r_is_eof(this: *mut Reader) -> i32 {
    ((*this).lock().read_state == 3) as i32
}

pub unsafe extern "win64" fn create_xml_reader(
    iid: *const Guid,
    out: *mut usize,
    _malloc: usize,
) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    if iid.is_null() || !(*iid == IID_IXMLREADER || *iid == IID_IUNKNOWN) {
        log_no_interface("CreateXmlReader", iid);
        return E_NOINTERFACE;
    }
    let r = Box::new(Reader {
        vt: READER_VT.ptr(),
        refs: AtomicU32::new(1),
        st: Mutex::new(ReaderState::default()),
    });
    *out = Box::into_raw(r) as usize;
    S_OK
}

// ── IXmlWriter ──────────────────────────────────────────────────────

#[derive(Default)]
struct WriterState {
    w: Writer,
    stream: usize,
    utf16: bool,
    bom: bool,
    wrote_bom: bool,
    conformance: isize,
}

impl WriterState {
    fn flush(&mut self) -> i32 {
        if self.stream == 0 {
            return S_OK;
        }
        let text = std::mem::take(&mut self.w.out);
        let mut bytes = Vec::new();
        if self.bom && !self.wrote_bom && !text.is_empty() {
            bytes.extend_from_slice(if self.utf16 {
                &[0xFF, 0xFE][..]
            } else {
                &[0xEF, 0xBB, 0xBF][..]
            });
            self.wrote_bom = true;
        }
        if self.utf16 {
            bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        } else {
            bytes.extend_from_slice(text.as_bytes());
        }
        if bytes.is_empty() {
            return S_OK;
        }
        unsafe { write_all(self.stream, &bytes) }
    }

    fn reset_output(&mut self) {
        self.flush();
        unsafe { release(self.stream) };
        let keep = (
            self.w.indent,
            self.w.omit_declaration,
            self.w.compact_empty,
            self.bom,
            self.conformance,
        );
        *self = WriterState::default();
        self.w.indent = keep.0;
        self.w.omit_declaration = keep.1;
        self.w.compact_empty = keep.2;
        self.bom = keep.3;
        self.conformance = keep.4;
    }
}

#[repr(C)]
struct XmlWriter {
    vt: *const (),
    refs: AtomicU32,
    st: Mutex<WriterState>,
}

impl XmlWriter {
    fn lock(&self) -> std::sync::MutexGuard<'_, WriterState> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
}

static WRITER_VT: VTable<32> = VTable([
    w_qi as *const (),
    w_add_ref as *const (),
    w_release as *const (),
    w_set_output as *const (),
    w_get_property as *const (),
    w_set_property as *const (),
    w_write_attributes as *const (),
    w_write_attribute_string as *const (),
    w_write_cdata as *const (),
    w_write_char_entity as *const (),
    w_write_chars as *const (),
    w_write_comment as *const (),
    w_write_doc_type as *const (),
    w_write_element_string as *const (),
    w_write_end_document as *const (),
    w_write_end_element as *const (),
    w_write_entity_ref as *const (),
    w_write_full_end_element as *const (),
    w_write_name as *const (),
    w_write_nm_token as *const (),
    w_write_node as *const (),
    w_write_node_shallow as *const (),
    w_write_processing_instruction as *const (),
    w_write_qualified_name as *const (),
    w_write_raw as *const (),
    w_write_raw_chars as *const (),
    w_write_start_document as *const (),
    w_write_start_element as *const (),
    w_write_string as *const (),
    w_write_surrogate_char_entity as *const (),
    w_write_whitespace as *const (),
    w_flush as *const (),
]);

unsafe extern "win64" fn w_qi(this: *mut XmlWriter, iid: *const Guid, out: *mut usize) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    if !iid.is_null() && (*iid == IID_IUNKNOWN || *iid == IID_IXMLWRITER) {
        w_add_ref(this);
        *out = this as usize;
        return S_OK;
    }
    log_no_interface("IXmlWriter", iid);
    E_NOINTERFACE
}

unsafe extern "win64" fn w_add_ref(this: *mut XmlWriter) -> u32 {
    (*this).refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "win64" fn w_release(this: *mut XmlWriter) -> u32 {
    let n = (*this).refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if n == 0 {
        let b = Box::from_raw(this);
        b.lock().reset_output();
    }
    n
}

unsafe extern "win64" fn w_set_output(this: *mut XmlWriter, output: usize) -> i32 {
    let mut st = (*this).lock();
    st.reset_output();
    if output == 0 {
        return S_OK;
    }
    if let Some(w) = wrap_of(output) {
        add_ref(w.stream);
        st.stream = w.stream;
        st.utf16 = w.utf16;
    } else {
        match stream_of(output) {
            Some(s) => st.stream = s,
            None => {
                not_served("une sortie qui n'est pas un flux");
                return E_NOINTERFACE;
            }
        }
    }
    st.w.encoding = if st.utf16 { "UTF-16" } else { "UTF-8" };
    S_OK
}

unsafe extern "win64" fn w_get_property(this: *mut XmlWriter, prop: u32, value: *mut isize) -> i32 {
    if value.is_null() {
        return E_INVALIDARG;
    }
    let st = (*this).lock();
    *value = match prop {
        0 => 0,
        1 => st.w.indent as isize,
        2 => st.bom as isize,
        3 => st.w.omit_declaration as isize,
        4 => st.conformance,
        5 => st.w.compact_empty as isize,
        _ => return E_INVALIDARG,
    };
    S_OK
}

unsafe extern "win64" fn w_set_property(this: *mut XmlWriter, prop: u32, value: isize) -> i32 {
    let mut st = (*this).lock();
    match prop {
        0 => {}
        1 => st.w.indent = value != 0,
        2 => st.bom = value != 0,
        3 => st.w.omit_declaration = value != 0,
        4 => st.conformance = value,
        5 => st.w.compact_empty = value != 0,
        _ => return E_INVALIDARG,
    }
    S_OK
}

/// Applique `f` au rédacteur, s'il a une sortie.
unsafe fn with(this: *mut XmlWriter, f: impl FnOnce(&mut Writer) -> ecriture::W) -> i32 {
    let mut st = (*this).lock();
    if st.stream == 0 {
        return E_UNEXPECTED;
    }
    match f(&mut st.w) {
        Ok(()) => S_OK,
        Err(hr) => hr,
    }
}

unsafe extern "win64" fn w_write_attribute_string(
    this: *mut XmlWriter,
    prefix: *const u16,
    local: *const u16,
    ns: *const u16,
    value: *const u16,
) -> i32 {
    let (p, n) = (wstr(prefix), wstr(ns));
    let Some(l) = wstr(local) else {
        return E_INVALIDARG;
    };
    let v = wstr(value).unwrap_or_default();
    with(this, |w| w.attribute(p.as_deref(), &l, n.as_deref(), &v))
}

unsafe extern "win64" fn w_write_cdata(this: *mut XmlWriter, text: *const u16) -> i32 {
    let t = wstr(text).unwrap_or_default();
    with(this, |w| w.cdata(&t))
}

unsafe extern "win64" fn w_write_char_entity(this: *mut XmlWriter, c: u16) -> i32 {
    with(this, |w| w.char_entity(c as u32))
}

unsafe extern "win64" fn w_write_chars(this: *mut XmlWriter, text: *const u16, n: u32) -> i32 {
    if text.is_null() && n > 0 {
        return E_INVALIDARG;
    }
    let t = if n == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(text, n as usize))
    };
    with(this, |w| w.string(&t))
}

unsafe extern "win64" fn w_write_comment(this: *mut XmlWriter, text: *const u16) -> i32 {
    let t = wstr(text).unwrap_or_default();
    with(this, |w| w.comment(&t))
}

unsafe extern "win64" fn w_write_doc_type(
    this: *mut XmlWriter,
    name: *const u16,
    pubid: *const u16,
    sysid: *const u16,
    subset: *const u16,
) -> i32 {
    let n = wstr(name).unwrap_or_default();
    let (p, s, sub) = (wstr(pubid), wstr(sysid), wstr(subset));
    with(this, |w| {
        w.doc_type(&n, p.as_deref(), s.as_deref(), sub.as_deref())
    })
}

unsafe extern "win64" fn w_write_element_string(
    this: *mut XmlWriter,
    prefix: *const u16,
    local: *const u16,
    ns: *const u16,
    value: *const u16,
) -> i32 {
    let (p, n, v) = (wstr(prefix), wstr(ns), wstr(value));
    let Some(l) = wstr(local) else {
        return E_INVALIDARG;
    };
    with(this, |w| {
        w.element_string(p.as_deref(), &l, n.as_deref(), v.as_deref())
    })
}

unsafe extern "win64" fn w_write_end_document(this: *mut XmlWriter) -> i32 {
    let hr = with(this, |w| w.end_document());
    if hr < 0 {
        return hr;
    }
    (*this).lock().flush()
}

unsafe extern "win64" fn w_write_end_element(this: *mut XmlWriter) -> i32 {
    with(this, |w| w.end_element())
}

unsafe extern "win64" fn w_write_entity_ref(this: *mut XmlWriter, name: *const u16) -> i32 {
    let Some(n) = wstr(name).filter(|n| !n.is_empty()) else {
        return E_INVALIDARG;
    };
    with(this, |w| w.entity_ref(&n))
}

unsafe extern "win64" fn w_write_full_end_element(this: *mut XmlWriter) -> i32 {
    with(this, |w| w.full_end_element())
}

unsafe extern "win64" fn w_write_name(this: *mut XmlWriter, name: *const u16) -> i32 {
    let Some(n) = wstr(name).filter(|n| !n.is_empty()) else {
        return E_INVALIDARG;
    };
    with(this, |w| w.name(&n))
}

unsafe extern "win64" fn w_write_nm_token(this: *mut XmlWriter, token: *const u16) -> i32 {
    w_write_name(this, token)
}

/// Écrit un nœud lu (`node`, sans son contenu).
fn write_one(w: &mut Writer, n: &Node, attrs_from: usize) -> ecriture::W {
    use lecture::*;
    match n.kind {
        ELEMENT => {
            w.start_element(Some(&n.prefix), &n.local, Some(&n.ns))?;
            for a in &n.attrs[attrs_from.min(n.attrs.len())..] {
                w.attribute(Some(&a.prefix), &a.local, Some(&a.ns), &a.value)?;
            }
            if n.empty {
                w.end_element()?;
            }
            Ok(())
        }
        END_ELEMENT => w.full_end_element(),
        TEXT => w.string(&n.value),
        WHITESPACE => w.whitespace(&n.value),
        CDATA => w.cdata(&n.value),
        COMMENT => w.comment(&n.value),
        PROCESSING_INSTRUCTION => w.processing_instruction(&n.local, &n.value),
        DOCUMENT_TYPE => {
            let get = |k: &str| {
                n.attrs
                    .iter()
                    .find(|a| a.local == k)
                    .map(|a| a.value.as_str())
            };
            let sub = (!n.value.is_empty()).then_some(n.value.as_str());
            w.doc_type(&n.local, get("PUBLIC"), get("SYSTEM"), sub)
        }
        XML_DECLARATION => {
            let standalone = match n
                .attrs
                .iter()
                .find(|a| a.local == "standalone")
                .map(|a| a.value.as_str())
            {
                Some("yes") => 1,
                Some("no") => 2,
                _ => 0,
            };
            // Déjà commencé : la déclaration est simplement omise.
            let _ = w.start_document(standalone);
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Copie depuis notre lecteur : le nœud courant (et son contenu si
/// `deep`), puis avance le lecteur au nœud suivant quand `deep`.
unsafe fn copy_from(this: *mut XmlWriter, reader: usize, deep: bool) -> i32 {
    let Some(r) = reader_of(reader) else {
        not_served("WriteNode depuis un lecteur étranger");
        return E_INVALIDARG;
    };
    let mut nodes = Vec::new();
    {
        let mut st = r.lock();
        if st.cur.is_none() || st.read_state == 0 {
            if deep {
                // Lecteur au début : tout le document.
                loop {
                    match st.read() {
                        Err(hr) => return hr,
                        Ok(lecture::NONE) => break,
                        Ok(_) => nodes.push(st.node().cloned().unwrap_or_default()),
                    }
                }
            } else {
                return S_FALSE;
            }
        } else {
            let Some(first) = st.node().cloned() else {
                return S_FALSE;
            };
            let open = first.kind == lecture::ELEMENT && !first.empty;
            let depth = first.depth;
            nodes.push(first);
            if deep {
                if open {
                    loop {
                        match st.read() {
                            Err(hr) => return hr,
                            Ok(lecture::NONE) => break,
                            Ok(k) => {
                                let n = st.node().cloned().unwrap_or_default();
                                let done = k == lecture::END_ELEMENT && n.depth == depth;
                                nodes.push(n);
                                if done {
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Err(hr) = st.read() {
                    return hr;
                }
            }
        }
    }
    with(this, |w| {
        for n in &nodes {
            write_one(w, n, 0)?;
        }
        Ok(())
    })
}

unsafe extern "win64" fn w_write_node(
    this: *mut XmlWriter,
    reader: usize,
    _default_attrs: i32,
) -> i32 {
    copy_from(this, reader, true)
}

unsafe extern "win64" fn w_write_node_shallow(
    this: *mut XmlWriter,
    reader: usize,
    _default_attrs: i32,
) -> i32 {
    copy_from(this, reader, false)
}

unsafe extern "win64" fn w_write_attributes(
    this: *mut XmlWriter,
    reader: usize,
    _default_attrs: i32,
) -> i32 {
    let Some(r) = reader_of(reader) else {
        not_served("WriteAttributes depuis un lecteur étranger");
        return E_INVALIDARG;
    };
    let (attrs, kind) = {
        let st = r.lock();
        let Some(n) = st.node() else {
            return E_UNEXPECTED;
        };
        let from = st.attr.unwrap_or(0);
        (n.attrs[from.min(n.attrs.len())..].to_vec(), n.kind)
    };
    if kind != lecture::ELEMENT {
        return if kind == lecture::XML_DECLARATION {
            S_OK
        } else {
            E_UNEXPECTED
        };
    }
    with(this, |w| {
        for a in &attrs {
            w.attribute(Some(&a.prefix), &a.local, Some(&a.ns), &a.value)?;
        }
        Ok(())
    })
}

unsafe extern "win64" fn w_write_processing_instruction(
    this: *mut XmlWriter,
    name: *const u16,
    text: *const u16,
) -> i32 {
    let n = wstr(name).unwrap_or_default();
    let t = wstr(text).unwrap_or_default();
    with(this, |w| w.processing_instruction(&n, &t))
}

unsafe extern "win64" fn w_write_qualified_name(
    this: *mut XmlWriter,
    local: *const u16,
    ns: *const u16,
) -> i32 {
    let Some(l) = wstr(local).filter(|l| !l.is_empty()) else {
        return E_INVALIDARG;
    };
    let n = wstr(ns);
    with(this, |w| w.qualified_name(&l, n.as_deref()))
}

unsafe extern "win64" fn w_write_raw(this: *mut XmlWriter, text: *const u16) -> i32 {
    let t = wstr(text).unwrap_or_default();
    with(this, |w| w.raw(&t))
}

unsafe extern "win64" fn w_write_raw_chars(this: *mut XmlWriter, text: *const u16, n: u32) -> i32 {
    if text.is_null() && n > 0 {
        return E_INVALIDARG;
    }
    let t = if n == 0 {
        String::new()
    } else {
        String::from_utf16_lossy(std::slice::from_raw_parts(text, n as usize))
    };
    with(this, |w| w.raw(&t))
}

unsafe extern "win64" fn w_write_start_document(this: *mut XmlWriter, standalone: u32) -> i32 {
    with(this, |w| w.start_document(standalone))
}

unsafe extern "win64" fn w_write_start_element(
    this: *mut XmlWriter,
    prefix: *const u16,
    local: *const u16,
    ns: *const u16,
) -> i32 {
    let (p, n) = (wstr(prefix), wstr(ns));
    let Some(l) = wstr(local) else {
        return E_INVALIDARG;
    };
    with(this, |w| w.start_element(p.as_deref(), &l, n.as_deref()))
}

unsafe extern "win64" fn w_write_string(this: *mut XmlWriter, text: *const u16) -> i32 {
    let t = wstr(text).unwrap_or_default();
    with(this, |w| w.string(&t))
}

unsafe extern "win64" fn w_write_surrogate_char_entity(
    this: *mut XmlWriter,
    low: u16,
    high: u16,
) -> i32 {
    with(this, |w| w.surrogate_char_entity(low, high))
}

unsafe extern "win64" fn w_write_whitespace(this: *mut XmlWriter, text: *const u16) -> i32 {
    let t = wstr(text).unwrap_or_default();
    with(this, |w| w.whitespace(&t))
}

unsafe extern "win64" fn w_flush(this: *mut XmlWriter) -> i32 {
    let mut st = (*this).lock();
    if st.stream == 0 {
        return E_UNEXPECTED;
    }
    st.flush()
}

pub unsafe extern "win64" fn create_xml_writer(
    iid: *const Guid,
    out: *mut usize,
    _malloc: usize,
) -> i32 {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    if iid.is_null() || !(*iid == IID_IXMLWRITER || *iid == IID_IUNKNOWN) {
        log_no_interface("CreateXmlWriter", iid);
        return E_NOINTERFACE;
    }
    let w = Box::new(XmlWriter {
        vt: WRITER_VT.ptr(),
        refs: AtomicU32::new(1),
        st: Mutex::new(WriterState {
            bom: true,
            ..WriterState::default()
        }),
    });
    *out = Box::into_raw(w) as usize;
    S_OK
}

pub fn exports() -> super::Exports {
    crate::exports! {
        "CreateXmlReader" => fn create_xml_reader,
        "CreateXmlReaderInputWithEncodingCodePage" => fn create_xml_reader_input_with_encoding_code_page,
        "CreateXmlReaderInputWithEncodingName" => fn create_xml_reader_input_with_encoding_name,
        "CreateXmlWriter" => fn create_xml_writer,
        "CreateXmlWriterOutputWithEncodingCodePage" => fn create_xml_writer_output_with_encoding_code_page,
        "CreateXmlWriterOutputWithEncodingName" => fn create_xml_writer_output_with_encoding_name,
    }
}
