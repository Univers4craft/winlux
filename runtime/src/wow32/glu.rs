//! glu32.dll des programmes x86 (#1167).
//!
//! GLU est __stdcall en Win32 (APIENTRY). Les objets GLU (quadrique,
//! tesselateur, NURBS) sont des pointeurs de libGLU, souvent au-delà de
//! 4 Go : le programme reçoit un numéro, traduit à chaque appel. Les
//! chaînes rendues (gluErrorString, gluGetString) sont copiées sous 4 Go.
//! Les données du programme sont sous 4 Go : ses pointeurs passent tels
//! quels. Les rappels sont refusés comme en 64 bits (`dlls/glu32.rs`).

use super::crt::{Fix, Override};
use crate::dlls::hostcall::glu_sym;
use std::sync::Mutex;

/// Objets GLU de l'hôte ; le numéro rendu au programme est le rang + 1.
static OBJECTS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn register(host: usize) -> u32 {
    if host == 0 {
        return 0;
    }
    let mut t = OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = t.iter().position(|&h| h == 0) {
        t[i] = host;
        return i as u32 + 1;
    }
    t.push(host);
    t.len() as u32
}

fn object(id: u32) -> usize {
    let t = OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
    id.checked_sub(1)
        .and_then(|i| t.get(i as usize).copied())
        .unwrap_or(0)
}

fn forget(id: u32) {
    let mut t = OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(h) = id.checked_sub(1).and_then(|i| t.get_mut(i as usize)) {
        *h = 0;
    }
}

/// Numéro d'objet GLU du programme.
#[repr(transparent)]
#[derive(Clone, Copy)]
struct Obj(u32);
/// Pointeur du programme (sous 4 Go).
#[repr(transparent)]
#[derive(Clone, Copy)]
struct Ptr(u32);

trait Host {
    type H;
    fn host(self) -> Self::H;
}
impl Host for Obj {
    type H = usize;
    fn host(self) -> usize {
        object(self.0)
    }
}
impl Host for Ptr {
    type H = usize;
    fn host(self) -> usize {
        self.0 as usize
    }
}
macro_rules! same {
    ($($t:ty),*) => {$(impl Host for $t {
        type H = $t;
        fn host(self) -> $t {
            self
        }
    })*};
}
same!(i32, f32, f64);

macro_rules! glu {
    (@k i32) => { "i" };
    (@k Obj) => { "i" };
    (@k Ptr) => { "i" };
    (@k f32) => { "f" };
    (@k f64) => { "d" };
    (@r) => { "v" };
    (@r i32) => { "i" };
    ($($f:ident $name:literal ($($a:ident : $t:ident),*) $(-> $r:ident)?;)*) => {
        $(
            extern "win64" fn $f($($a: $t),*) $(-> $r)? {
                let host_fn = glu_sym(concat!($name, "\0").as_bytes());
                if host_fn == 0 {
                    return Default::default();
                }
                let host_fn: unsafe extern "C" fn($(<$t as Host>::H),*) $(-> $r)? =
                    unsafe { std::mem::transmute(host_fn) };
                unsafe { host_fn($($a.host()),*) }
            }
        )*
        /// (nom, passerelle, forme x86) des fonctions traduites case par case.
        fn plain() -> Vec<(&'static str, usize, &'static str)> {
            vec![$((
                $name,
                $f as *const () as usize,
                concat!($(glu!(@k $t)),*, ">", glu!(@r $($r)?)),
            )),*]
        }
    };
}

glu! {
    begin_curve "gluBeginCurve"(o: Obj);
    begin_polygon "gluBeginPolygon"(o: Obj);
    begin_surface "gluBeginSurface"(o: Obj);
    begin_trim "gluBeginTrim"(o: Obj);
    build1d_mipmaps "gluBuild1DMipmaps"(t: i32, i: i32, w: i32, f: i32, k: i32, d: Ptr) -> i32;
    build2d_mipmaps "gluBuild2DMipmaps"(t: i32, i: i32, w: i32, h: i32, f: i32, k: i32, d: Ptr) -> i32;
    cylinder "gluCylinder"(o: Obj, b: f64, t: f64, h: f64, sl: i32, st: i32);
    disk "gluDisk"(o: Obj, i: f64, out: f64, sl: i32, lo: i32);
    end_curve "gluEndCurve"(o: Obj);
    end_polygon "gluEndPolygon"(o: Obj);
    end_surface "gluEndSurface"(o: Obj);
    end_trim "gluEndTrim"(o: Obj);
    get_nurbs_property "gluGetNurbsProperty"(o: Obj, p: i32, d: Ptr);
    get_tess_property "gluGetTessProperty"(o: Obj, p: i32, d: Ptr);
    load_sampling_matrices "gluLoadSamplingMatrices"(o: Obj, m: Ptr, p: Ptr, v: Ptr);
    look_at "gluLookAt"(ex: f64, ey: f64, ez: f64, cx: f64, cy: f64, cz: f64, ux: f64, uy: f64, uz: f64);
    next_contour "gluNextContour"(o: Obj, k: i32);
    nurbs_curve "gluNurbsCurve"(o: Obj, n: i32, k: Ptr, s: i32, c: Ptr, r: i32, t: i32);
    nurbs_property "gluNurbsProperty"(o: Obj, p: i32, v: f32);
    nurbs_surface "gluNurbsSurface"(o: Obj, sn: i32, sk: Ptr, tn: i32, tk: Ptr, ss: i32, ts: i32, c: Ptr, so: i32, to: i32, t: i32);
    ortho2d "gluOrtho2D"(l: f64, r: f64, b: f64, t: f64);
    partial_disk "gluPartialDisk"(o: Obj, i: f64, out: f64, sl: i32, lo: i32, st: f64, sw: f64);
    perspective "gluPerspective"(fov: f64, asp: f64, n: f64, f: f64);
    pick_matrix "gluPickMatrix"(x: f64, y: f64, dx: f64, dy: f64, v: Ptr);
    project "gluProject"(x: f64, y: f64, z: f64, m: Ptr, p: Ptr, v: Ptr, wx: Ptr, wy: Ptr, wz: Ptr) -> i32;
    pwl_curve "gluPwlCurve"(o: Obj, n: i32, d: Ptr, s: i32, t: i32);
    quadric_draw_style "gluQuadricDrawStyle"(o: Obj, v: i32);
    quadric_normals "gluQuadricNormals"(o: Obj, v: i32);
    quadric_orientation "gluQuadricOrientation"(o: Obj, v: i32);
    quadric_texture "gluQuadricTexture"(o: Obj, v: i32);
    scale_image "gluScaleImage"(f: i32, wi: i32, hi: i32, ti: i32, di: Ptr, wo: i32, ho: i32, to: i32, out: Ptr) -> i32;
    sphere "gluSphere"(o: Obj, r: f64, sl: i32, st: i32);
    tess_begin_contour "gluTessBeginContour"(o: Obj);
    tess_begin_polygon "gluTessBeginPolygon"(o: Obj, d: Ptr);
    tess_end_contour "gluTessEndContour"(o: Obj);
    tess_end_polygon "gluTessEndPolygon"(o: Obj);
    tess_normal "gluTessNormal"(o: Obj, x: f64, y: f64, z: f64);
    tess_property "gluTessProperty"(o: Obj, p: i32, v: f64);
    tess_vertex "gluTessVertex"(o: Obj, l: Ptr, d: Ptr);
    un_project "gluUnProject"(x: f64, y: f64, z: f64, m: Ptr, p: Ptr, v: Ptr, ox: Ptr, oy: Ptr, oz: Ptr) -> i32;
}

fn new_object(name: &[u8]) -> u32 {
    let f = glu_sym(name);
    if f == 0 {
        return 0;
    }
    let f: unsafe extern "C" fn() -> usize = unsafe { std::mem::transmute(f) };
    register(unsafe { f() })
}

fn delete_object(name: &[u8], id: u32) {
    let h = object(id);
    forget(id);
    let f = glu_sym(name);
    if f == 0 || h == 0 {
        return;
    }
    let f: unsafe extern "C" fn(usize) = unsafe { std::mem::transmute(f) };
    unsafe { f(h) }
}

extern "win64" fn new_quadric() -> u32 {
    new_object(b"gluNewQuadric\0")
}
extern "win64" fn new_tess() -> u32 {
    new_object(b"gluNewTess\0")
}
extern "win64" fn new_nurbs_renderer() -> u32 {
    new_object(b"gluNewNurbsRenderer\0")
}
extern "win64" fn delete_quadric(id: u32) {
    delete_object(b"gluDeleteQuadric\0", id)
}
extern "win64" fn delete_tess(id: u32) {
    delete_object(b"gluDeleteTess\0", id)
}
extern "win64" fn delete_nurbs_renderer(id: u32) {
    delete_object(b"gluDeleteNurbsRenderer\0", id)
}

extern "win64" fn error_string(code: u32) -> u32 {
    crate::dlls::glu32::error_text(code).map_or(0, |t| super::opengl::low_copy(&t))
}

extern "win64" fn get_string(name: u32) -> u32 {
    let f = glu_sym(b"gluGetString\0");
    if f == 0 {
        return 0;
    }
    let f: unsafe extern "C" fn(u32) -> *const u8 = unsafe { std::mem::transmute(f) };
    let p = unsafe { f(name) };
    if p.is_null() {
        return 0;
    }
    super::opengl::low_copy(unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_bytes())
}

extern "win64" fn error_unicode_string(code: u32) -> u32 {
    let Some(t) = crate::dlls::glu32::error_text(code) else {
        return 0;
    };
    let mut bytes = Vec::new();
    for u in String::from_utf8_lossy(&t).encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    // low_copy ajoute un zéro : le second octet du zéro UTF-16.
    bytes.push(0);
    super::opengl::low_copy(&bytes)
}

extern "win64" fn callback_refused(_obj: u32, which: u32, _f: u32) {
    crate::log_warn!(
        "glu32",
        "rappel GLU {which:#x} ignoré (32 bits) : non pris en charge (#1167)"
    );
}

pub fn override_for(dll: &str, func: &str) -> Option<Override> {
    if dll != "glu32" {
        return None;
    }
    let (target, sig): (usize, &'static str) = match func {
        "gluNewQuadric" => (new_quadric as *const () as usize, ">i"),
        "gluNewTess" => (new_tess as *const () as usize, ">i"),
        "gluNewNurbsRenderer" => (new_nurbs_renderer as *const () as usize, ">i"),
        "gluDeleteQuadric" => (delete_quadric as *const () as usize, "i>v"),
        "gluDeleteTess" => (delete_tess as *const () as usize, "i>v"),
        "gluDeleteNurbsRenderer" => (delete_nurbs_renderer as *const () as usize, "i>v"),
        "gluErrorString" => (error_string as *const () as usize, "i>i"),
        "gluGetString" => (get_string as *const () as usize, "i>i"),
        "gluErrorUnicodeStringEXT" => (error_unicode_string as *const () as usize, "i>i"),
        "gluTessCallback" | "gluNurbsCallback" | "gluQuadricCallback" => {
            (callback_refused as *const () as usize, "iii>v")
        }
        _ => plain()
            .into_iter()
            .find(|(n, _, _)| *n == func)
            .map(|(_, f, s)| (f, s))?,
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

    /// #1167 : toutes les fonctions de glu32 ont une passerelle x86, de la
    /// taille de pile de stdcall.tsv ; les objets de l'hôte passent par un
    /// numéro.
    #[test]
    fn glu32_x86_1167() {
        for &(name, _) in crate::dlls::glu32::SIGNATURES {
            assert!(override_for("glu32", name).is_some(), "{name}");
        }
        for name in crate::dlls::glu32::CALLBACKS {
            assert!(override_for("glu32", name).is_some(), "{name}");
        }
        assert!(override_for("opengl32", "gluSphere").is_none());
        let Some(Override::Native { sig, .. }) = override_for("glu32", "gluCylinder") else {
            panic!("gluCylinder");
        };
        assert_eq!(sig, "idddii>v");
        let Some(Override::Native { sig, .. }) = override_for("glu32", "gluProject") else {
            panic!("gluProject");
        };
        assert_eq!(sig, "dddiiiiii>i");

        let a = register(0x7f00_0000_1000);
        let b = register(0x7f00_0000_2000);
        assert_eq!(object(a), 0x7f00_0000_1000);
        assert_eq!(object(b), 0x7f00_0000_2000);
        forget(a);
        assert_eq!(object(a), 0);
        assert_eq!(object(0), 0);
        forget(b);

        if crate::dlls::hostcall::libglu() == 0 {
            return;
        }
        let q = new_quadric();
        assert_ne!(q, 0);
        assert_ne!(object(q), 0);
        delete_quadric(q);
        assert_eq!(object(q), 0);
    }
}
