//! glu32.dll : les fonctions GLU 1.3 sont passées au libGLU de l'hôte
//! (#1167).
//!
//! Formes des arguments tirées de la spécification publique GLU 1.3 (SGI)
//! et de la page Learn « OpenGL Utility (GLU) functions ». Chaque fonction
//! passe par un pont win64 → System V de `hostcall`, résolu au premier
//! appel : sans libGLU, l'appel rend 0 (NULL, aucun objet) sans planter.
//!
//! Les rappels (gluTessCallback, gluNurbsCallback, gluQuadricCallback)
//! sont refusés sans bruit : libGLU appellerait l'adresse du programme
//! avec la convention System V. Sans rappel, un tesselateur ne produit
//! rien, et une surface NURBS se dessine directement en OpenGL comme le
//! veut GLU.

use super::hostcall::{self, Resolver};
use super::Exports;

/// Nom → forme des arguments (`i` entier ou énumération, `p` pointeur ou
/// objet GLU, `f` float, `d` double). Le retour passe par rax.
pub const SIGNATURES: &[(&str, &str)] = &[
    ("gluBeginCurve", "p"),
    ("gluBeginPolygon", "p"),
    ("gluBeginSurface", "p"),
    ("gluBeginTrim", "p"),
    ("gluBuild1DMipmaps", "iiiiip"),
    ("gluBuild2DMipmaps", "iiiiiip"),
    ("gluCylinder", "pdddii"),
    ("gluDeleteNurbsRenderer", "p"),
    ("gluDeleteQuadric", "p"),
    ("gluDeleteTess", "p"),
    ("gluDisk", "pddii"),
    ("gluEndCurve", "p"),
    ("gluEndPolygon", "p"),
    ("gluEndSurface", "p"),
    ("gluEndTrim", "p"),
    ("gluErrorString", "i"),
    ("gluGetNurbsProperty", "pip"),
    ("gluGetString", "i"),
    ("gluGetTessProperty", "pip"),
    ("gluLoadSamplingMatrices", "pppp"),
    ("gluLookAt", "ddddddddd"),
    ("gluNewNurbsRenderer", ""),
    ("gluNewQuadric", ""),
    ("gluNewTess", ""),
    ("gluNextContour", "pi"),
    ("gluNurbsCurve", "pipipii"),
    ("gluNurbsProperty", "pif"),
    ("gluNurbsSurface", "pipipiipiii"),
    ("gluOrtho2D", "dddd"),
    ("gluPartialDisk", "pddiidd"),
    ("gluPerspective", "dddd"),
    ("gluPickMatrix", "ddddp"),
    ("gluProject", "dddpppppp"),
    ("gluPwlCurve", "pipii"),
    ("gluQuadricDrawStyle", "pi"),
    ("gluQuadricNormals", "pi"),
    ("gluQuadricOrientation", "pi"),
    ("gluQuadricTexture", "pi"),
    ("gluScaleImage", "iiiipiiip"),
    ("gluSphere", "pdii"),
    ("gluTessBeginContour", "p"),
    ("gluTessBeginPolygon", "pp"),
    ("gluTessEndContour", "p"),
    ("gluTessEndPolygon", "p"),
    ("gluTessNormal", "pddd"),
    ("gluTessProperty", "pid"),
    ("gluTessVertex", "ppp"),
    ("gluUnProject", "dddpppppp"),
];

/// Fonctions à rappel, servies sans effet.
pub const CALLBACKS: [&str; 3] = ["gluTessCallback", "gluNurbsCallback", "gluQuadricCallback"];

extern "win64" fn callback_refused(_obj: usize, which: u32, _f: usize) {
    crate::log_warn!(
        "glu32",
        "rappel GLU {which:#x} ignoré : non pris en charge (#1167)"
    );
}

/// gluErrorUnicodeStringEXT : gluErrorString en UTF-16, copie gardée à vie.
extern "win64" fn error_unicode_string(code: u32) -> *const u16 {
    utf16_of(error_text(code).as_deref())
}

/// Texte de gluErrorString chez l'hôte, s'il y en a un.
pub fn error_text(code: u32) -> Option<Vec<u8>> {
    let f = hostcall::glu_sym(b"gluErrorString\0");
    if f == 0 {
        return None;
    }
    let f: unsafe extern "C" fn(u32) -> *const u8 = unsafe { std::mem::transmute(f) };
    let p = unsafe { f(code) };
    if p.is_null() {
        return None;
    }
    Some(
        unsafe { std::ffi::CStr::from_ptr(p.cast()) }
            .to_bytes()
            .to_vec(),
    )
}

fn utf16_of(text: Option<&[u8]>) -> *const u16 {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static COPIES: Mutex<Option<HashMap<Vec<u8>, usize>>> = Mutex::new(None);
    let Some(text) = text else {
        return std::ptr::null();
    };
    let mut map = COPIES.lock().unwrap_or_else(|e| e.into_inner());
    let map = map.get_or_insert_with(HashMap::new);
    let at = *map.entry(text.to_vec()).or_insert_with(|| {
        let mut w: Vec<u16> = String::from_utf8_lossy(text).encode_utf16().collect();
        w.push(0);
        Box::leak(w.into_boxed_slice()).as_ptr() as usize
    });
    at as *const u16
}

pub fn exports() -> Exports {
    let mut e = crate::exports! {
        "gluErrorUnicodeStringEXT" => fn error_unicode_string,
    };
    for name in CALLBACKS {
        e.insert(
            name,
            callback_refused as extern "win64" fn(usize, u32, usize) as usize,
        );
    }
    for &(name, kinds) in SIGNATURES {
        e.insert(name, hostcall::lazy_bridge(name, kinds, Resolver::Glu));
    }
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1167 : glu32 est intégrée et sert toutes les fonctions GLU 1.3 ;
    /// avec libGLU, un quadrique se crée et un texte d'erreur se lit.
    #[test]
    fn glu32_integree_1167() {
        let e = exports();
        for &(name, _) in SIGNATURES {
            assert!(e.get(name).is_some(), "{name}");
        }
        for name in CALLBACKS {
            assert!(e.get(name).is_some(), "{name}");
        }
        assert_eq!(crate::dlls::normalize("GLU32.dll"), "glu32");
        assert!(crate::dlls::lookup("glu32", "gluSphere").is_some());
        assert!(crate::dlls::lookup("glu32", "gluNewQuadric").is_some());
        if hostcall::libglu() == 0 {
            eprintln!("libGLU absente : seule la table est vérifiée");
            return;
        }
        let new_quadric: extern "win64" fn() -> usize =
            unsafe { std::mem::transmute(*e.get("gluNewQuadric").unwrap()) };
        let delete_quadric: extern "win64" fn(usize) =
            unsafe { std::mem::transmute(*e.get("gluDeleteQuadric").unwrap()) };
        let q = new_quadric();
        assert_ne!(q, 0);
        delete_quadric(q);
        // GLU_INVALID_ENUM
        let text = error_text(100900).unwrap();
        assert!(!text.is_empty());
        let w = error_unicode_string(100900);
        assert!(!w.is_null());
        assert_eq!(unsafe { *w } as u8, text[0]);
    }
}
