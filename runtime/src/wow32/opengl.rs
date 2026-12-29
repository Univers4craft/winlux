//! opengl32.dll des programmes x86 (#198, #497).
//!
//! Chaque fonction gl* a une passerelle x86 `__stdcall` (WINGDIAPI et
//! APIENTRY valent __stdcall en Win32, gl.h du SDK public) vers le pont
//! 64 bits de `dlls/hostcall.rs`, qui appelle le libGL de l'hôte. La forme
//! x86 des arguments vient de `gl32.txt`, notre table tirée des en-têtes
//! publics de Khronos (`scripts/gen-x86-gl-signatures.py`) : un `double`
//! ou un entier 64 bits occupe deux cases de pile, un pointeur une seule,
//! passé tel quel puisque les données du programme sont sous 4 Go.
//!
//! Quelques fonctions ne se traduisent pas case par case et sont écrites
//! ici :
//! - les chaînes rendues par l'hôte (glGetString, glGetStringi,
//!   wglGetExtensionsString*) : copie sous 4 Go, gardée à vie ;
//! - les tableaux de pointeurs (glShaderSource…) : élargis en 64 bits ;
//! - les GLsync : pointeurs de l'hôte, remplacés par un numéro ;
//! - les tampons projetés (glMapBuffer*) : l'hôte les place au-delà de
//!   4 Go ; le programme reçoit une copie sous 4 Go, recopiée vers l'hôte
//!   à glFlushMappedBufferRange et glUnmapBuffer ;
//! - glGet*Pointerv : l'hôte écrit 8 octets là où le programme en a 4 ;
//! - glDebugMessageCallback : refusé sans bruit (sortie de débogage
//!   facultative).
//!
//! `wglGetProcAddress` rend ces passerelles, jamais une adresse 64 bits.

use super::crt::{Fix, Override};
use crate::dlls::hostcall::gl_proc;
use std::collections::HashMap;
use std::sync::Mutex;

fn host(name: &[u8]) -> usize {
    gl_proc(name)
}

/// Copie sous 4 Go d'une chaîne C, une seule fois par texte.
pub(super) fn low_copy(text: &[u8]) -> u32 {
    static COPIES: Mutex<Option<HashMap<Vec<u8>, u32>>> = Mutex::new(None);
    let mut map = COPIES.lock().unwrap_or_else(|e| e.into_inner());
    let map = map.get_or_insert_with(HashMap::new);
    if let Some(&p) = map.get(text) {
        return p;
    }
    let at = super::alloc_low(text.len() + 1, false);
    unsafe {
        std::ptr::copy_nonoverlapping(text.as_ptr(), at as *mut u8, text.len());
        *((at + text.len()) as *mut u8) = 0;
    }
    map.insert(text.to_vec(), at as u32);
    at as u32
}

extern "win64" fn get_string(name: u32) -> u32 {
    let f = host(b"glGetString\0");
    if f == 0 {
        return 0;
    }
    let f: unsafe extern "C" fn(u32) -> *const u8 = unsafe { std::mem::transmute(f) };
    let p = unsafe { f(name) };
    if p.is_null() {
        return 0;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_bytes();
    if name == GL_EXTENSIONS {
        let kept: Vec<&[u8]> = text
            .split(|&c| c == b' ')
            .filter(|e| !e.is_empty() && !HIDDEN.contains(e))
            .collect();
        return low_copy(&kept.join(&b' '));
    }
    low_copy(text)
}

const GL_EXTENSIONS: u32 = 0x1F03;

/// Extensions cachées aux programmes 32 bits. ARB_buffer_storage permet
/// une projection persistante et cohérente d'un tampon : le programme y
/// écrit sans jamais rien signaler, ce qu'une copie sous 4 Go ne peut pas
/// suivre (#497). Sans elle, les programmes reviennent à glBufferSubData
/// ou à glMapBufferRange ordinaire.
const HIDDEN: [&[u8]; 1] = [b"GL_ARB_buffer_storage"];

extern "win64" fn get_error() -> u32 {
    let f = host(b"glGetError\0");
    if f == 0 {
        return 0x0502; // GL_INVALID_OPERATION : pas de libGL
    }
    let f: unsafe extern "C" fn() -> u32 = unsafe { std::mem::transmute(f) };
    unsafe { f() }
}

/// glGetIntegerv, glGetFloatv, glGetBooleanv : valeurs écrites par l'hôte
/// dans le tableau du programme (sous 4 Go, mêmes tailles en x86).
fn get_v(name: &[u8], pname: u32, out: u32) {
    let f = host(name);
    if f == 0 || out == 0 {
        return;
    }
    let f: unsafe extern "C" fn(u32, *mut u8) = unsafe { std::mem::transmute(f) };
    unsafe { f(pname, out as usize as *mut u8) }
}

extern "win64" fn get_integerv(pname: u32, out: u32) {
    get_v(b"glGetIntegerv\0", pname, out)
}
extern "win64" fn get_floatv(pname: u32, out: u32) {
    get_v(b"glGetFloatv\0", pname, out)
}
extern "win64" fn get_booleanv(pname: u32, out: u32) {
    get_v(b"glGetBooleanv\0", pname, out)
}

// ---------- Table x86 ----------

/// nom → « arguments>retour » (codes décrits dans le script générateur).
fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: std::sync::OnceLock<HashMap<&'static str, &'static str>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        include_str!("gl32.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once(' '))
            .collect()
    })
}

/// Signature x86 traduisible case par case : pas de tableau de pointeurs,
/// de GLsync, de rappel ni de pointeur rendu.
fn plain(sig: &str) -> bool {
    let (args, ret) = sig.split_once('>').unwrap_or(("", "v"));
    !args.contains(['A', 'Y', 'C']) && !matches!(ret, "P" | "Y")
}

/// Signature x86 de wow32 : `q` rendu comme `q` (edx:eax, sans le contrôle
/// des pointeurs), le reste tel quel.
fn generic(func: &str) -> Option<(usize, &'static str)> {
    let sig = *table().get(func)?;
    if !plain(sig) {
        return None;
    }
    let kinds = crate::dlls::hostcall::gl_signatures().get(func)?;
    let target =
        crate::dlls::hostcall::lazy_bridge(func, kinds, crate::dlls::hostcall::Resolver::Gl);
    Some((target, sig))
}

// ---------- Appels directs à l'hôte ----------

macro_rules! host_fn {
    ($name:literal, fn($($t:ty),*) $(-> $r:ty)?) => {{
        let f = host(concat!($name, "\0").as_bytes());
        if f == 0 {
            None
        } else {
            Some(unsafe {
                std::mem::transmute::<usize, unsafe extern "C" fn($($t),*) $(-> $r)?>(f)
            })
        }
    }};
}

extern "win64" fn get_stringi(name: u32, index: u32) -> u32 {
    let Some(f) = host_fn!("glGetStringi", fn(u32, u32) -> *const u8) else {
        return 0;
    };
    let p = unsafe { f(name, index) };
    if p.is_null() {
        return 0;
    }
    let text = unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_bytes();
    if name == GL_EXTENSIONS && HIDDEN.contains(&text) {
        // Le nombre d'extensions (GL_NUM_EXTENSIONS) ne change pas : un
        // nom qu'aucun programme ne cherche prend la place.
        return low_copy(b"GL_WINLUX_hidden_for_32_bit");
    }
    low_copy(text)
}

/// Tableau x86 de `n` pointeurs (ou décalages) 32 bits, élargi.
fn widen_array(arr: u32, n: i32) -> Vec<usize> {
    if arr == 0 || n <= 0 {
        return Vec::new();
    }
    (0..n as usize)
        .map(|i| unsafe { ((arr as usize + 4 * i) as *const u32).read_unaligned() } as usize)
        .collect()
}

fn array_ptr(arr: u32, v: &[usize]) -> *const usize {
    if arr == 0 {
        std::ptr::null()
    } else {
        v.as_ptr()
    }
}

fn shader_source(name: &'static [u8], shader: u32, count: i32, strings: u32, lengths: u32) {
    let f = host(name);
    if f == 0 {
        return;
    }
    let f: unsafe extern "C" fn(u32, i32, *const usize, usize) = unsafe { std::mem::transmute(f) };
    let v = widen_array(strings, count);
    unsafe { f(shader, count, array_ptr(strings, &v), lengths as usize) }
}
extern "win64" fn gl_shader_source(shader: u32, count: i32, strings: u32, lengths: u32) {
    shader_source(b"glShaderSource\0", shader, count, strings, lengths)
}
extern "win64" fn gl_shader_source_arb(shader: u32, count: i32, strings: u32, lengths: u32) {
    shader_source(b"glShaderSourceARB\0", shader, count, strings, lengths)
}
extern "win64" fn gl_compile_shader_include(shader: u32, count: i32, paths: u32, lengths: u32) {
    shader_source(
        b"glCompileShaderIncludeARB\0",
        shader,
        count,
        paths,
        lengths,
    )
}

extern "win64" fn gl_transform_feedback_varyings(program: u32, count: i32, names: u32, mode: u32) {
    let Some(f) = host_fn!(
        "glTransformFeedbackVaryings",
        fn(u32, i32, *const usize, u32)
    ) else {
        return;
    };
    let v = widen_array(names, count);
    unsafe { f(program, count, array_ptr(names, &v), mode) }
}

extern "win64" fn gl_get_uniform_indices(program: u32, count: i32, names: u32, out: u32) {
    let Some(f) = host_fn!("glGetUniformIndices", fn(u32, i32, *const usize, usize)) else {
        return;
    };
    let v = widen_array(names, count);
    unsafe { f(program, count, array_ptr(names, &v), out as usize) }
}

extern "win64" fn gl_create_shader_programv(kind: u32, count: i32, strings: u32) -> u32 {
    let Some(f) = host_fn!("glCreateShaderProgramv", fn(u32, i32, *const usize) -> u32) else {
        return 0;
    };
    let v = widen_array(strings, count);
    unsafe { f(kind, count, array_ptr(strings, &v)) }
}

extern "win64" fn gl_multi_draw_elements(mode: u32, counts: u32, kind: u32, indices: u32, n: i32) {
    let Some(f) = host_fn!(
        "glMultiDrawElements",
        fn(u32, usize, u32, *const usize, i32)
    ) else {
        return;
    };
    let v = widen_array(indices, n);
    unsafe { f(mode, counts as usize, kind, array_ptr(indices, &v), n) }
}

extern "win64" fn gl_multi_draw_elements_base_vertex(
    mode: u32,
    counts: u32,
    kind: u32,
    indices: u32,
    n: i32,
    base: u32,
) {
    let Some(f) = host_fn!(
        "glMultiDrawElementsBaseVertex",
        fn(u32, usize, u32, *const usize, i32, usize)
    ) else {
        return;
    };
    let v = widen_array(indices, n);
    unsafe {
        f(
            mode,
            counts as usize,
            kind,
            array_ptr(indices, &v),
            n,
            base as usize,
        )
    }
}

// ---------- GLsync ----------

/// GLsync de l'hôte, par numéro x86 (rang + 1).
static SYNCS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn sync_in(h: u32) -> usize {
    let s = SYNCS.lock().unwrap_or_else(|e| e.into_inner());
    s.get((h as usize).wrapping_sub(1)).copied().unwrap_or(0)
}

fn sync_out(p: usize) -> u32 {
    if p == 0 {
        return 0;
    }
    let mut s = SYNCS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = s.iter().position(|&v| v == 0) {
        s[i] = p;
        return i as u32 + 1;
    }
    s.push(p);
    s.len() as u32
}

extern "win64" fn gl_fence_sync(condition: u32, flags: u32) -> u32 {
    let Some(f) = host_fn!("glFenceSync", fn(u32, u32) -> usize) else {
        return 0;
    };
    sync_out(unsafe { f(condition, flags) })
}

extern "win64" fn gl_is_sync(h: u32) -> u32 {
    let s = sync_in(h);
    let Some(f) = host_fn!("glIsSync", fn(usize) -> u8) else {
        return 0;
    };
    if s == 0 {
        return 0;
    }
    unsafe { f(s) as u32 }
}

extern "win64" fn gl_delete_sync(h: u32) {
    let s = sync_in(h);
    if s == 0 {
        return;
    }
    if let Some(f) = host_fn!("glDeleteSync", fn(usize)) {
        unsafe { f(s) }
    }
    let mut v = SYNCS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = v.get_mut(h as usize - 1) {
        *slot = 0;
    }
}

extern "win64" fn gl_client_wait_sync(h: u32, flags: u32, timeout: u64) -> u32 {
    let Some(f) = host_fn!("glClientWaitSync", fn(usize, u32, u64) -> u32) else {
        return 0x911D; // GL_WAIT_FAILED
    };
    unsafe { f(sync_in(h), flags, timeout) }
}

extern "win64" fn gl_wait_sync(h: u32, flags: u32, timeout: u64) {
    if let Some(f) = host_fn!("glWaitSync", fn(usize, u32, u64)) {
        unsafe { f(sync_in(h), flags, timeout) }
    }
}

extern "win64" fn gl_get_synciv(h: u32, pname: u32, size: i32, len: u32, values: u32) {
    if let Some(f) = host_fn!("glGetSynciv", fn(usize, u32, i32, usize, usize)) {
        unsafe { f(sync_in(h), pname, size, len as usize, values as usize) }
    }
}

// ---------- Tampons projetés ----------

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Target(u32),
    Named(u32),
}

/// Copie sous 4 Go d'un tampon projeté par l'hôte.
struct Shadow {
    host: usize,
    low: usize,
    len: usize,
}

static SHADOWS: Mutex<Option<HashMap<Key, Shadow>>> = Mutex::new(None);

const GL_BUFFER_SIZE: u32 = 0x8764;
const GL_BUFFER_MAP_POINTER: u32 = 0x88BD;
const GL_MAP_PERSISTENT_BIT: u32 = 0x40;

fn buffer_size(key: Key) -> usize {
    let mut n: i64 = 0;
    match key {
        Key::Target(t) => {
            if let Some(f) = host_fn!("glGetBufferParameteri64v", fn(u32, u32, *mut i64)) {
                unsafe { f(t, GL_BUFFER_SIZE, &mut n) }
            } else if let Some(f) = host_fn!("glGetBufferParameteriv", fn(u32, u32, *mut i32)) {
                let mut m = 0;
                unsafe { f(t, GL_BUFFER_SIZE, &mut m) };
                n = m as i64;
            }
        }
        Key::Named(b) => {
            if let Some(f) = host_fn!("glGetNamedBufferParameteri64v", fn(u32, u32, *mut i64)) {
                unsafe { f(b, GL_BUFFER_SIZE, &mut n) }
            }
        }
    }
    n.max(0) as usize
}

/// Remplace la projection `host` (de `len` octets, ou de tout le tampon si
/// `None`) par sa copie sous 4 Go.
fn shadow_map(key: Key, host: usize, len: Option<usize>, access: u32) -> u32 {
    if host == 0 {
        return 0;
    }
    let len = len.unwrap_or_else(|| buffer_size(key));
    if access & GL_MAP_PERSISTENT_BIT != 0 {
        crate::log_warn!(
            "opengl32",
            "programme 32 bits : projection persistante d'un tampon copiée sous 4 Go, \
             synchronisée seulement à glFlushMappedBufferRange et glUnmapBuffer"
        );
    }
    let low = super::alloc_low(len.max(1), false);
    unsafe { std::ptr::copy_nonoverlapping(host as *const u8, low as *mut u8, len) };
    let mut m = SHADOWS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = m
        .get_or_insert_with(HashMap::new)
        .insert(key, Shadow { host, low, len })
    {
        unsafe { libc::munmap(old.low as *mut libc::c_void, old.len.max(1)) };
    }
    low as u32
}

/// Recopie vers l'hôte une partie de la copie (décalage relatif au début
/// de la projection).
fn shadow_flush(key: Key, offset: usize, len: usize) {
    let m = SHADOWS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = m.as_ref().and_then(|m| m.get(&key)) {
        let end = offset.saturating_add(len).min(s.len);
        if offset < end {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    (s.low + offset) as *const u8,
                    (s.host + offset) as *mut u8,
                    end - offset,
                )
            };
        }
    }
}

/// Recopie toute la copie vers l'hôte et la libère.
fn shadow_unmap(key: Key) {
    let s = SHADOWS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|m| m.remove(&key));
    if let Some(s) = s {
        unsafe {
            std::ptr::copy_nonoverlapping(s.low as *const u8, s.host as *mut u8, s.len);
            libc::munmap(s.low as *mut libc::c_void, s.len.max(1));
        }
    }
}

fn shadow_ptr(key: Key) -> Option<u32> {
    let m = SHADOWS.lock().unwrap_or_else(|e| e.into_inner());
    m.as_ref().and_then(|m| m.get(&key)).map(|s| s.low as u32)
}

/// GLintptr et GLsizeiptr x86 : 32 bits signés.
fn iptr(v: u32) -> isize {
    v as i32 as isize
}

/// GL_*_BUFFER → GL_*_BUFFER_BINDING (tableau 23.x de la spécification).
fn binding_of(target: u32) -> Option<u32> {
    Some(match target {
        0x8892 => 0x8894, // ARRAY
        0x8893 => 0x8895, // ELEMENT_ARRAY
        0x88EB => 0x88ED, // PIXEL_PACK
        0x88EC => 0x88EF, // PIXEL_UNPACK
        0x8A11 => 0x8A28, // UNIFORM
        0x8C2A => 0x8C2A, // TEXTURE_BUFFER
        0x8C8E => 0x8C8F, // TRANSFORM_FEEDBACK
        0x8F36 => 0x8F36, // COPY_READ
        0x8F37 => 0x8F37, // COPY_WRITE
        0x8F3F => 0x8F43, // DRAW_INDIRECT
        0x90D2 => 0x90D3, // SHADER_STORAGE
        0x90EE => 0x90EF, // DISPATCH_INDIRECT
        0x92C0 => 0x92C1, // ATOMIC_COUNTER
        0x9192 => 0x9193, // QUERY
        _ => return None,
    })
}

/// Le tampon lié à `target` : plusieurs tampons peuvent être projetés en
/// même temps par la même cible, liés tour à tour.
fn key_of(target: u32) -> Key {
    let mut id: i32 = 0;
    if let (Some(b), Some(f)) = (
        binding_of(target),
        host_fn!("glGetIntegerv", fn(u32, *mut i32)),
    ) {
        unsafe { f(b, &mut id) };
    }
    if id > 0 {
        Key::Named(id as u32)
    } else {
        Key::Target(target)
    }
}

fn map_buffer(name: &'static [u8], target: u32, access: u32) -> u32 {
    let f = host(name);
    if f == 0 {
        return 0;
    }
    let f: unsafe extern "C" fn(u32, u32) -> usize = unsafe { std::mem::transmute(f) };
    let p = unsafe { f(target, access) };
    let key = key_of(target);
    let len = buffer_size(Key::Target(target));
    shadow_map(key, p, Some(len), 0)
}
extern "win64" fn gl_map_buffer(target: u32, access: u32) -> u32 {
    map_buffer(b"glMapBuffer\0", target, access)
}
extern "win64" fn gl_map_buffer_arb(target: u32, access: u32) -> u32 {
    map_buffer(b"glMapBufferARB\0", target, access)
}

extern "win64" fn gl_map_buffer_range(target: u32, offset: u32, len: u32, access: u32) -> u32 {
    let Some(f) = host_fn!("glMapBufferRange", fn(u32, isize, isize, u32) -> usize) else {
        return 0;
    };
    let p = unsafe { f(target, iptr(offset), iptr(len), access) };
    shadow_map(key_of(target), p, Some(iptr(len).max(0) as usize), access)
}

extern "win64" fn gl_map_named_buffer(buffer: u32, access: u32) -> u32 {
    let Some(f) = host_fn!("glMapNamedBuffer", fn(u32, u32) -> usize) else {
        return 0;
    };
    shadow_map(Key::Named(buffer), unsafe { f(buffer, access) }, None, 0)
}

extern "win64" fn gl_map_named_buffer_range(
    buffer: u32,
    offset: u32,
    len: u32,
    access: u32,
) -> u32 {
    let Some(f) = host_fn!("glMapNamedBufferRange", fn(u32, isize, isize, u32) -> usize) else {
        return 0;
    };
    let p = unsafe { f(buffer, iptr(offset), iptr(len), access) };
    shadow_map(
        Key::Named(buffer),
        p,
        Some(iptr(len).max(0) as usize),
        access,
    )
}

fn unmap(name: &'static [u8], key: Key, id: u32) -> u32 {
    shadow_unmap(key);
    let f = host(name);
    if f == 0 {
        return 0;
    }
    let f: unsafe extern "C" fn(u32) -> u8 = unsafe { std::mem::transmute(f) };
    unsafe { f(id) as u32 }
}
extern "win64" fn gl_unmap_buffer(target: u32) -> u32 {
    unmap(b"glUnmapBuffer\0", key_of(target), target)
}
extern "win64" fn gl_unmap_buffer_arb(target: u32) -> u32 {
    unmap(b"glUnmapBufferARB\0", key_of(target), target)
}
extern "win64" fn gl_unmap_named_buffer(buffer: u32) -> u32 {
    unmap(b"glUnmapNamedBuffer\0", Key::Named(buffer), buffer)
}

extern "win64" fn gl_flush_mapped_buffer_range(target: u32, offset: u32, len: u32) {
    shadow_flush(
        key_of(target),
        iptr(offset).max(0) as usize,
        iptr(len).max(0) as usize,
    );
    if let Some(f) = host_fn!("glFlushMappedBufferRange", fn(u32, isize, isize)) {
        unsafe { f(target, iptr(offset), iptr(len)) }
    }
}
extern "win64" fn gl_flush_mapped_named_buffer_range(buffer: u32, offset: u32, len: u32) {
    shadow_flush(
        Key::Named(buffer),
        iptr(offset).max(0) as usize,
        iptr(len).max(0) as usize,
    );
    if let Some(f) = host_fn!("glFlushMappedNamedBufferRange", fn(u32, isize, isize)) {
        unsafe { f(buffer, iptr(offset), iptr(len)) }
    }
}

// ---------- glGet*Pointerv ----------

fn put_ptr(out: u32, v: u64) {
    if out != 0 {
        super::wr(out, v as u32);
    }
}

extern "win64" fn gl_get_pointerv(pname: u32, out: u32) {
    let mut v = 0u64;
    if let Some(f) = host_fn!("glGetPointerv", fn(u32, *mut u64)) {
        unsafe { f(pname, &mut v) }
    }
    put_ptr(out, v)
}

fn vertex_attrib_pointerv(name: &'static [u8], index: u32, pname: u32, out: u32) {
    let mut v = 0u64;
    let f = host(name);
    if f != 0 {
        let f: unsafe extern "C" fn(u32, u32, *mut u64) = unsafe { std::mem::transmute(f) };
        unsafe { f(index, pname, &mut v) }
    }
    put_ptr(out, v)
}
extern "win64" fn gl_get_vertex_attrib_pointerv(index: u32, pname: u32, out: u32) {
    vertex_attrib_pointerv(b"glGetVertexAttribPointerv\0", index, pname, out)
}
extern "win64" fn gl_get_vertex_attrib_pointerv_arb(index: u32, pname: u32, out: u32) {
    vertex_attrib_pointerv(b"glGetVertexAttribPointervARB\0", index, pname, out)
}

/// GL_BUFFER_MAP_POINTER : la copie sous 4 Go, pas la projection de l'hôte.
fn buffer_pointerv(name: &'static [u8], key: Key, id: u32, pname: u32, out: u32) {
    if pname == GL_BUFFER_MAP_POINTER {
        put_ptr(out, shadow_ptr(key).unwrap_or(0) as u64);
        return;
    }
    vertex_attrib_pointerv(name, id, pname, out)
}
extern "win64" fn gl_get_buffer_pointerv(target: u32, pname: u32, out: u32) {
    buffer_pointerv(b"glGetBufferPointerv\0", key_of(target), target, pname, out)
}
extern "win64" fn gl_get_buffer_pointerv_arb(target: u32, pname: u32, out: u32) {
    buffer_pointerv(
        b"glGetBufferPointervARB\0",
        key_of(target),
        target,
        pname,
        out,
    )
}
extern "win64" fn gl_get_named_buffer_pointerv(buffer: u32, pname: u32, out: u32) {
    buffer_pointerv(
        b"glGetNamedBufferPointerv\0",
        Key::Named(buffer),
        buffer,
        pname,
        out,
    )
}

/// Les rappels de débogage restent sans effet en 32 bits : un rappel x86
/// demanderait une passerelle 64 → 32 appelée depuis les fils du pilote.
extern "win64" fn gl_debug_message_callback(_callback: u32, _user: u32) {
    crate::log_info!(
        "opengl32",
        "programme 32 bits : glDebugMessageCallback ignoré (pas de sortie de débogage)"
    );
}

// ---------- WGL ----------

fn wgl(name: &str) -> usize {
    crate::dlls::opengl32::wgl_extension(name).unwrap_or(0)
}

extern "win64" fn wgl_get_extensions_string_arb(hdc: u32) -> u32 {
    let f = wgl("wglGetExtensionsStringARB");
    if f == 0 {
        return 0;
    }
    let f: extern "win64" fn(usize) -> *const u8 = unsafe { std::mem::transmute(f) };
    let p = f(super::widen(hdc) as usize);
    if p.is_null() {
        return 0;
    }
    low_copy(unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_bytes())
}

extern "win64" fn wgl_get_extensions_string_ext() -> u32 {
    wgl_get_extensions_string_arb(0)
}

/// Extensions WGL à arguments entiers ou pointeurs : la fonction 64 bits
/// convient telle quelle.
fn wgl_direct(func: &str) -> Option<(usize, &'static str)> {
    let sig = match func {
        "wglCreateContextAttribsARB" | "wglMakeContextCurrentARB" => "iii>i",
        "wglChoosePixelFormatARB"
        | "wglChoosePixelFormatEXT"
        | "wglGetPixelFormatAttribivARB"
        | "wglGetPixelFormatAttribivEXT"
        | "wglGetPixelFormatAttribfvARB"
        | "wglGetPixelFormatAttribfvEXT" => "iiiiii>i",
        "wglSwapIntervalEXT" => "i>i",
        "wglGetSwapIntervalEXT" | "wglGetCurrentReadDCARB" => ">i",
        _ => return None,
    };
    let f = wgl(func);
    (f != 0).then_some((f, sig))
}

/// Passerelles déjà rendues par wglGetProcAddress, par nom.
static PROCS: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None);

/// Passerelle x86 d'une fonction OpenGL ou WGL, ou 0 si l'hôte ne l'a pas.
fn proc_address(name: &str) -> u32 {
    if let Some(&p) = PROCS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .get(name)
    {
        return p;
    }
    let present = if name.starts_with("wgl") {
        wgl(name) != 0
    } else {
        table().contains_key(name) && host(&[name.as_bytes(), b"\0"].concat()) != 0
    };
    let p = if present {
        super::override_stub("opengl32.dll", name).unwrap_or(0) as u32
    } else {
        0
    };
    if p == 0 {
        crate::log_warn!(
            "opengl32",
            "wglGetProcAddress({name}) : absente (programme 32 bits)"
        );
    } else {
        PROCS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(name.to_string(), p);
    }
    p
}

extern "win64" fn wgl_get_proc_address(name: u32) -> u32 {
    if name < 0x10000 {
        return 0;
    }
    proc_address(&unsafe { crate::dlls::cstr(name as usize as *const u8) })
}

/// Fonctions écrites à la main (voir l'en-tête du module).
fn wrapped(func: &str) -> Option<(usize, &'static str)> {
    let (f, sig): (usize, &'static str) = match func {
        "glGetStringi" => (get_stringi as *const () as usize, "ii>i"),
        "glShaderSource" => (gl_shader_source as *const () as usize, "iiii>v"),
        "glShaderSourceARB" => (gl_shader_source_arb as *const () as usize, "iiii>v"),
        "glCompileShaderIncludeARB" => (gl_compile_shader_include as *const () as usize, "iiii>v"),
        "glTransformFeedbackVaryings" => (
            gl_transform_feedback_varyings as *const () as usize,
            "iiii>v",
        ),
        "glGetUniformIndices" => (gl_get_uniform_indices as *const () as usize, "iiii>v"),
        "glCreateShaderProgramv" => (gl_create_shader_programv as *const () as usize, "iii>i"),
        "glMultiDrawElements" => (gl_multi_draw_elements as *const () as usize, "iiiii>v"),
        "glMultiDrawElementsBaseVertex" => (
            gl_multi_draw_elements_base_vertex as *const () as usize,
            "iiiiii>v",
        ),
        "glFenceSync" => (gl_fence_sync as *const () as usize, "ii>i"),
        "glIsSync" => (gl_is_sync as *const () as usize, "i>i"),
        "glDeleteSync" => (gl_delete_sync as *const () as usize, "i>v"),
        "glClientWaitSync" => (gl_client_wait_sync as *const () as usize, "iiq>i"),
        "glWaitSync" => (gl_wait_sync as *const () as usize, "iiq>v"),
        "glGetSynciv" => (gl_get_synciv as *const () as usize, "iiiii>v"),
        "glMapBuffer" => (gl_map_buffer as *const () as usize, "ii>i"),
        "glMapBufferARB" => (gl_map_buffer_arb as *const () as usize, "ii>i"),
        "glMapBufferRange" => (gl_map_buffer_range as *const () as usize, "iiii>i"),
        "glMapNamedBuffer" => (gl_map_named_buffer as *const () as usize, "ii>i"),
        "glMapNamedBufferRange" => (gl_map_named_buffer_range as *const () as usize, "iiii>i"),
        "glUnmapBuffer" => (gl_unmap_buffer as *const () as usize, "i>i"),
        "glUnmapBufferARB" => (gl_unmap_buffer_arb as *const () as usize, "i>i"),
        "glUnmapNamedBuffer" => (gl_unmap_named_buffer as *const () as usize, "i>i"),
        "glFlushMappedBufferRange" => (gl_flush_mapped_buffer_range as *const () as usize, "iii>v"),
        "glFlushMappedNamedBufferRange" => (
            gl_flush_mapped_named_buffer_range as *const () as usize,
            "iii>v",
        ),
        "glGetPointerv" => (gl_get_pointerv as *const () as usize, "ii>v"),
        "glGetVertexAttribPointerv" => {
            (gl_get_vertex_attrib_pointerv as *const () as usize, "iii>v")
        }
        "glGetVertexAttribPointervARB" => (
            gl_get_vertex_attrib_pointerv_arb as *const () as usize,
            "iii>v",
        ),
        "glGetBufferPointerv" => (gl_get_buffer_pointerv as *const () as usize, "iii>v"),
        "glGetBufferPointervARB" => (gl_get_buffer_pointerv_arb as *const () as usize, "iii>v"),
        "glGetNamedBufferPointerv" => (gl_get_named_buffer_pointerv as *const () as usize, "iii>v"),
        "glDebugMessageCallback" | "glDebugMessageCallbackARB" | "glDebugMessageCallbackKHR" => {
            (gl_debug_message_callback as *const () as usize, "ii>v")
        }
        "wglGetProcAddress" | "wglGetDefaultProcAddress" => {
            (wgl_get_proc_address as *const () as usize, "i>i")
        }
        "wglGetExtensionsStringARB" => (wgl_get_extensions_string_arb as *const () as usize, "i>i"),
        "wglGetExtensionsStringEXT" => (wgl_get_extensions_string_ext as *const () as usize, ">i"),
        _ => return wgl_direct(func).or_else(|| generic(func)),
    };
    Some((f, sig))
}

pub fn override_for(dll: &str, func: &str) -> Option<Override> {
    if dll != "opengl32" {
        return None;
    }
    let (target, sig): (usize, &'static str) = match func {
        "glGetString" => (get_string as *const () as usize, "i>i"),
        "glGetError" => (get_error as *const () as usize, ">i"),
        "glGetIntegerv" => (get_integerv as *const () as usize, "ii>v"),
        "glGetFloatv" => (get_floatv as *const () as usize, "ii>v"),
        "glGetBooleanv" => (get_booleanv as *const () as usize, "ii>v"),
        _ => wrapped(func)?,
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
    fn requetes_x86_servies() {
        for f in [
            "glGetString",
            "glGetError",
            "glGetIntegerv",
            "glGetFloatv",
            "glGetBooleanv",
        ] {
            assert!(override_for("opengl32", f).is_some(), "{f}");
        }
        assert!(override_for("gdi32", "glDrawArrays").is_none());
        assert!(override_for("gdi32", "glGetString").is_none());
    }

    /// #497 : formes x86 tirées des en-têtes publics.
    #[test]
    fn table_x86_des_arguments() {
        assert_eq!(table().get("glClearColor"), Some(&"ffff>v"));
        assert_eq!(table().get("glVertex3d"), Some(&"ddd>v"));
        assert_eq!(table().get("glClearDepth"), Some(&"d>v"));
        assert_eq!(table().get("glBufferData"), Some(&"iiii>v"));
        assert_eq!(table().get("glGetImageHandleARB"), Some(&"iiiii>q"));
        assert!(plain("iiq>v"));
        assert!(!plain("iiAi>v") && !plain("ii>P") && !plain("Y>v") && !plain("Ci>v"));
        assert!(table().len() > 2500);
    }

    /// Toute fonction du cœur ou ARB qui ne se traduit pas case par case a
    /// sa version écrite à la main.
    #[test]
    fn fonctions_non_triviales_toutes_servies() {
        const VENDORS: [&str; 18] = [
            "NV", "AMD", "INTEL", "SGIX", "SGIS", "SGI", "APPLE", "ATI", "SUN", "IBM", "MESA",
            "HP", "OES", "INGR", "EXT", "PGI", "GREMEDY", "OVR",
        ];
        for (name, sig) in table() {
            if plain(sig) || VENDORS.iter().any(|v| name.ends_with(v)) {
                continue;
            }
            if matches!(*name, "glGetString" | "glCreateSyncFromCLeventARB") {
                continue;
            }
            assert!(wrapped(name).is_some(), "{name} {sig}");
        }
        assert!(override_for("opengl32", "glGetString").is_some());
        assert!(override_for("opengl32", "wglGetProcAddress").is_some());
        assert!(override_for("opengl32", "glClientWaitSync")
            .is_some_and(|o| matches!(o, Override::Native { sig: "iiq>i", .. })));
    }

    #[test]
    fn sync_numerotes() {
        let a = sync_out(0x7f00_1234_5678);
        let b = sync_out(0x7f00_1234_9999);
        assert!(a != 0 && b != 0 && a != b);
        assert_eq!(sync_in(a), 0x7f00_1234_5678);
        assert_eq!(sync_in(b), 0x7f00_1234_9999);
        assert_eq!(sync_out(0), 0);
        assert_eq!(sync_in(0), 0);
    }

    #[test]
    fn tableau_de_pointeurs_elargi() {
        // Le tableau du programme est sous 4 Go.
        let at = crate::wow32::alloc_low(16, false);
        for (i, x) in [0x1000u32, 0, 0x7fff_fff0].iter().enumerate() {
            unsafe { ((at + 4 * i) as *mut u32).write(*x) };
        }
        let v = widen_array(at as u32, 3);
        assert_eq!(v, vec![0x1000, 0, 0x7fff_fff0]);
        assert!(widen_array(0, 3).is_empty());
    }

    /// Projection de l'hôte copiée sous 4 Go, recopiée en partie à la
    /// vidange puis en entier à la fin.
    #[test]
    fn tampon_projete_copie_sous_4_go() {
        let mut host = vec![1u8; 64];
        let key = Key::Named(0xdead);
        let low = shadow_map(key, host.as_mut_ptr() as usize, Some(64), 0);
        assert!(low != 0);
        assert_eq!(shadow_ptr(key), Some(low));
        let shadow = unsafe { std::slice::from_raw_parts_mut(low as usize as *mut u8, 64) };
        assert!(shadow.iter().all(|&b| b == 1));
        shadow.fill(7);
        shadow_flush(key, 8, 4);
        assert_eq!(&host[6..14], &[1, 1, 7, 7, 7, 7, 1, 1]);
        shadow_unmap(key);
        assert!(host.iter().all(|&b| b == 7));
        assert_eq!(shadow_ptr(key), None);
        assert_eq!(shadow_map(key, 0, Some(64), 0), 0);
    }

    #[test]
    fn cibles_de_tampon_et_extensions_cachees() {
        assert_eq!(binding_of(0x8892), Some(0x8894));
        assert_eq!(binding_of(0x8893), Some(0x8895));
        assert_eq!(binding_of(0x1234), None);
        assert!(HIDDEN.contains(&&b"GL_ARB_buffer_storage"[..]));
    }

    #[test]
    fn copie_basse_unique() {
        let a = low_copy(b"Mesa");
        assert_eq!(a, low_copy(b"Mesa"));
        assert_ne!(a, 0);
        let s = unsafe { std::ffi::CStr::from_ptr(a as usize as *const _) };
        assert_eq!(s.to_bytes(), b"Mesa");
    }
}
