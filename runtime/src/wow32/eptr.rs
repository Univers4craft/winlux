//! `std::exception_ptr` des programmes x86 : les dix fonctions
//! `__ExceptionPtr*` que msvcr100 à msvcr120 exportent (msvcp110 de
//! Worms W.M.D en importe Copy, Destroy et Rethrow, #1738).
//!
//! Même contrat que la version x64 (`dlls/msvcp140_eptr.rs`, d'après la
//! MS STL publique, `stl/src/excptptr.cpp`), avec la disposition x86 :
//!
//! - `exception_ptr` fait 8 octets : `_Ptr` (le record) à +0, `_Rep` (le
//!   bloc qui compte les références) à +4. Vide = deux zéros ; `ToBool` et
//!   `Compare` ne regardent que `_Ptr`.
//! - Capturer une exception C++ copie son objet, avec le constructeur de
//!   copie du premier type capturable de son ThrowInfo, dans le bloc ; le
//!   record capturé (EXCEPTION_RECORD 32 bits) désigne cette copie. Le
//!   dernier `exception_ptr` qui lâche le bloc appelle le destructeur du
//!   ThrowInfo.
//! - Une exception SEH prise par `catch(...)` est capturée par copie de son
//!   code, de ses drapeaux et de ses paramètres.
//! - `Rethrow` lève une **nouvelle copie** de l'objet, que le `catch` qui la
//!   reçoit détruit à sa fin ; `cxx` rend alors sa mémoire
//!   (`release_rethrown`).
//!
//! Nos choix : le bloc est le nôtre (pas un `_Ref_count_base`) ; les
//! programmes n'y touchent qu'à travers ces fonctions.

use super::{cxx, rd, seh, wr};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

const CXX_EXCEPTION: u32 = 0xE06D_7363;
const MAGIC: u32 = 0x1993_0520;
/// Disposition du bloc : compteur, nature, ThrowInfo, objet, puis le
/// record (80 octets) et la copie de l'objet.
const B_COUNT: u32 = 0;
const B_KIND: u32 = 4;
const B_TI: u32 = 8;
const B_OBJ: u32 = 12;
const B_RECORD: u32 = 16;
const RECORD_SIZE: u32 = 80;
const B_DATA: u32 = B_RECORD + RECORD_SIZE;
const KIND_CXX: u32 = 1;
const KIND_SEH: u32 = 2;

/// Mémoire sous 4 Go, remplie de zéros.
fn alloc32(size: u32) -> u32 {
    super::malloc32(size as usize)
}

fn free32(p: u32) {
    super::free32(p);
}

fn counter(block: u32) -> &'static AtomicU32 {
    unsafe { &*((block + B_COUNT) as usize as *const AtomicU32) }
}

fn retain(block: u32) {
    if block != 0 {
        counter(block).fetch_add(1, Ordering::AcqRel);
    }
}

fn release(block: u32) {
    if block == 0 || counter(block).fetch_sub(1, Ordering::AcqRel) != 1 {
        return;
    }
    if rd(block + B_KIND) == KIND_CXX {
        cxx::destroy_thrown(rd(block + B_OBJ), rd(block + B_TI));
    }
    free32(block);
}

/// Premier type capturable du ThrowInfo `ti` : le type exact de l'objet.
fn first_catchable(ti: u32) -> Option<u32> {
    if ti == 0 {
        return None;
    }
    let cta = rd(ti + 12);
    if cta == 0 || rd(cta) == 0 {
        return None;
    }
    Some(rd(cta + 4)).filter(|&ct| ct != 0)
}

/// Bloc d'une exception C++ : copie de `obj` (type de `ti`) et son record.
fn capture_cxx(obj: u32, ti: u32) -> u32 {
    let Some(ct) = first_catchable(ti) else {
        return 0;
    };
    let size = rd(ct + 20).min(1 << 20);
    let block = alloc32(B_DATA + size);
    if block == 0 {
        return 0;
    }
    let copy = block + B_DATA;
    cxx::copy_thrown(obj, ct, copy);
    wr(block + B_COUNT, 1);
    wr(block + B_KIND, KIND_CXX);
    wr(block + B_TI, ti);
    wr(block + B_OBJ, copy);
    let rec = block + B_RECORD;
    wr(rec, CXX_EXCEPTION);
    wr(rec + 4, 1); // EXCEPTION_NONCONTINUABLE
    wr(rec + 16, 3);
    wr(rec + 20, MAGIC);
    wr(rec + 24, copy);
    wr(rec + 28, ti);
    block
}

/// Bloc d'une exception SEH : son record recopié.
fn capture_seh(code: u32, flags: u32, args: &[u32]) -> u32 {
    let block = alloc32(B_DATA);
    if block == 0 {
        return 0;
    }
    wr(block + B_COUNT, 1);
    wr(block + B_KIND, KIND_SEH);
    let rec = block + B_RECORD;
    wr(rec, code);
    wr(rec + 4, flags);
    let n = args.len().min(15);
    wr(rec + 16, n as u32);
    for (i, a) in args[..n].iter().enumerate() {
        wr(rec + 20 + 4 * i as u32, *a);
    }
    block
}

fn set(p: u32, block: u32) {
    wr(p, if block == 0 { 0 } else { block + B_RECORD });
    wr(p + 4, block);
}

pub extern "win64" fn create(p: u32) {
    if p != 0 {
        set(p, 0);
    }
}

pub extern "win64" fn destroy(p: u32) {
    if p != 0 {
        release(rd(p + 4));
        set(p, 0);
    }
}

pub extern "win64" fn copy(dst: u32, src: u32) {
    if dst == 0 {
        return;
    }
    let block = if src == 0 { 0 } else { rd(src + 4) };
    retain(block);
    set(dst, block);
}

pub extern "win64" fn assign(dst: u32, src: u32) {
    if dst == 0 {
        return;
    }
    let block = if src == 0 { 0 } else { rd(src + 4) };
    retain(block);
    release(rd(dst + 4));
    set(dst, block);
}

pub extern "win64" fn compare(a: u32, b: u32) -> u32 {
    let pa = if a == 0 { 0 } else { rd(a) };
    let pb = if b == 0 { 0 } else { rd(b) };
    (pa == pb) as u32
}

pub extern "win64" fn to_bool(p: u32) -> u32 {
    (p != 0 && rd(p) != 0) as u32
}

pub extern "win64" fn swap(a: u32, b: u32) {
    if a == 0 || b == 0 {
        return;
    }
    let (pa, ra) = (rd(a), rd(a + 4));
    wr(a, rd(b));
    wr(a + 4, rd(b + 4));
    wr(b, pa);
    wr(b + 4, ra);
}

/// Exception du `catch` en cours (ou vide s'il n'y en a pas).
pub extern "win64" fn current_exception(p: u32) {
    if p == 0 {
        return;
    }
    let block = match cxx::current() {
        Some((_, _, Some((code, flags, args)))) => capture_seh(code, flags, &args),
        Some((obj, ti, None)) => capture_cxx(obj, ti),
        None => 0,
    };
    set(p, block);
}

/// `make_exception_ptr` : `obj` du type de `ti`, copié.
pub extern "win64" fn copy_exception(p: u32, obj: u32, ti: u32) {
    if p == 0 {
        return;
    }
    let block = if obj == 0 { 0 } else { capture_cxx(obj, ti) };
    set(p, block);
}

/// Copies levées par `rethrow`, rendues quand le `catch` les a détruites.
static RETHROWN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Appelé par `cxx` après la destruction de l'objet d'un `catch` : rend la
/// mémoire de la copie si `rethrow` l'avait faite.
pub fn release_rethrown(obj: u32) {
    let mut r = RETHROWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(i) = r.iter().position(|&o| o == obj) {
        r.swap_remove(i);
        free32(obj);
    }
}

pub extern "win64" fn rethrow(p: u32) {
    let block = if p == 0 { 0 } else { rd(p + 4) };
    if block == 0 {
        // Rethrow d'un exception_ptr vide : comportement indéfini, on finit
        // comme une exception non rattrapée.
        cxx::terminate();
    }
    let rec = block + B_RECORD;
    if rd(block + B_KIND) == KIND_SEH {
        let n = rd(rec + 16).min(15);
        // Sur la pile du thread, donc sous 4 Go.
        let mut params = [0u32; 15];
        for (i, v) in params.iter_mut().enumerate().take(n as usize) {
            *v = rd(rec + 20 + 4 * i as u32);
        }
        seh::raise_exception(rd(rec), rd(rec + 4), n, params.as_ptr() as usize as u32);
        return;
    }
    let ti = rd(block + B_TI);
    let Some(ct) = first_catchable(ti) else {
        cxx::terminate();
    };
    let fresh = alloc32(rd(ct + 20).min(1 << 20));
    if fresh == 0 {
        cxx::terminate();
    }
    cxx::copy_thrown(rd(block + B_OBJ), ct, fresh);
    RETHROWN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(fresh);
    cxx::cxx_throw_exception(fresh, ti);
}

/// Noms x86 servis, avec leur fonction et leur signature de passerelle.
pub fn override_for(func: &str) -> Option<(usize, &'static str)> {
    Some(match func {
        "?__ExceptionPtrCreate@@YAXPAX@Z" => (create as *const () as usize, "i>v"),
        "?__ExceptionPtrDestroy@@YAXPAX@Z" => (destroy as *const () as usize, "i>v"),
        "?__ExceptionPtrCopy@@YAXPAXPBX@Z" => (copy as *const () as usize, "ii>v"),
        "?__ExceptionPtrAssign@@YAXPAXPBX@Z" => (assign as *const () as usize, "ii>v"),
        "?__ExceptionPtrCompare@@YA_NPBX0@Z" => (compare as *const () as usize, "ii>i"),
        "?__ExceptionPtrToBool@@YA_NPBX@Z" => (to_bool as *const () as usize, "i>i"),
        "?__ExceptionPtrSwap@@YAXPAX0@Z" => (swap as *const () as usize, "ii>v"),
        "?__ExceptionPtrCurrentException@@YAXPAX@Z" => {
            (current_exception as *const () as usize, "i>v")
        }
        "?__ExceptionPtrRethrow@@YAXPBX@Z" => (rethrow as *const () as usize, "i>v"),
        "?__ExceptionPtrCopyException@@YAXPAXPBX1@Z" => {
            (copy_exception as *const () as usize, "iii>v")
        }
        _ => return None,
    })
}

/// Les dix noms, pour `x86_only_candidates` et les tests.
pub const NAMES: [&str; 10] = [
    "?__ExceptionPtrCreate@@YAXPAX@Z",
    "?__ExceptionPtrDestroy@@YAXPAX@Z",
    "?__ExceptionPtrCopy@@YAXPAXPBX@Z",
    "?__ExceptionPtrAssign@@YAXPAXPBX@Z",
    "?__ExceptionPtrCompare@@YA_NPBX0@Z",
    "?__ExceptionPtrToBool@@YA_NPBX@Z",
    "?__ExceptionPtrSwap@@YAXPAX0@Z",
    "?__ExceptionPtrCurrentException@@YAXPAX@Z",
    "?__ExceptionPtrRethrow@@YAXPBX@Z",
    "?__ExceptionPtrCopyException@@YAXPAXPBX1@Z",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// ThrowInfo x86 d'un type simple de `size` octets (copie par memcpy,
    /// sans destructeur), en mémoire basse.
    fn simple_throw_info(size: u32) -> u32 {
        let t = super::super::alloc_low(64, false) as u32;
        let (ti, cta, ct) = (t, t + 16, t + 24);
        wr(ti + 12, cta);
        wr(cta, 1);
        wr(cta + 4, ct);
        wr(ct, 1); // CT_SIMPLE
        wr(ct + 12, u32::MAX); // pdisp = -1
        wr(ct + 20, size);
        ti
    }

    /// Capture d'un objet, copies et affectation comptées, vidage :
    /// l'objet capturé est une copie, le bloc est rendu au dernier.
    #[test]
    fn exception_ptr_x86_compte_et_copie() {
        let ti = simple_throw_info(8);
        let mem = super::super::alloc_low(64, false) as u32;
        let (obj, a, b, c) = (mem, mem + 16, mem + 24, mem + 32);
        wr(obj, 0x1234_5678);
        wr(obj + 4, 0x9abc_def0);
        create(a);
        create(b);
        assert_eq!(to_bool(a), 0);
        assert_eq!(compare(a, b), 1);
        copy_exception(a, obj, ti);
        assert_eq!(to_bool(a), 1);
        let block = rd(a + 4);
        let rec = rd(a);
        assert_eq!(rd(rec), CXX_EXCEPTION);
        let copy_addr = rd(rec + 24);
        assert_ne!(copy_addr, obj);
        assert_eq!(rd(copy_addr), 0x1234_5678);
        assert_eq!(rd(copy_addr + 4), 0x9abc_def0);
        assert_eq!(rd(rec + 28), ti);
        copy(b, a);
        assert_eq!(compare(a, b), 1);
        assert_eq!(rd(block), 2);
        create(c);
        assign(c, b);
        assert_eq!(rd(block), 3);
        swap(a, c);
        assert_eq!(compare(a, c), 1);
        destroy(a);
        destroy(b);
        assert_eq!(to_bool(a), 0);
        assert_eq!(rd(block), 1);
        assert_eq!(compare(a, b), 1);
        assert_eq!(compare(a, c), 0);
        destroy(c);
        assert_eq!(to_bool(c), 0);
        // Sans catch en cours : exception_ptr vide.
        current_exception(a);
        assert_eq!(to_bool(a), 0);
        for n in NAMES {
            assert!(override_for(n).is_some(), "{n}");
        }
    }
}
