//! opengl32.dll des programmes x86 : premières requêtes d'un contexte
//! (#198).
//!
//! wglCreateContext et wglMakeCurrent passent déjà par la passerelle
//! générique ; les fonctions gl* du pont 64 bits (`dlls/opengl32.rs`)
//! n'ont pas de signature connue de wow32. Un programme 32 bits qui sonde
//! la carte graphique (lanceur Minecraft : glGetString après
//! wglMakeCurrent) s'arrêtait donc au premier appel. Ces requêtes vont
//! directement au libGL de l'hôte ; glGetString rend une copie de la
//! chaîne sous 4 Go, gardée pour toute la vie du processus (la chaîne de
//! l'hôte est au-delà, illisible pour le programme).
//!
//! Conventions : WINGDIAPI/APIENTRY valent __stdcall en Win32 (gl.h du
//! SDK public), d'où le `ret N` pris dans stdcall.tsv.

use super::crt::{Fix, Override};
use crate::dlls::hostcall::gl_proc;
use std::collections::HashMap;
use std::sync::Mutex;

fn host(name: &[u8]) -> usize {
    gl_proc(name)
}

/// Copie sous 4 Go d'une chaîne C, une seule fois par texte.
fn low_copy(text: &[u8]) -> u32 {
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
    low_copy(unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_bytes())
}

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
    fn requetes_x86_servies() {
        for f in ["glGetString", "glGetError", "glGetIntegerv", "glGetFloatv", "glGetBooleanv"] {
            assert!(override_for("opengl32", f).is_some(), "{f}");
        }
        assert!(override_for("opengl32", "glDrawArrays").is_none());
        assert!(override_for("gdi32", "glGetString").is_none());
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
