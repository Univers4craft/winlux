//! Exceptions C++ MSVC et blocs `__try` maison (vcruntime140) :
//! `_CxxThrowException`, `__CxxFrameHandler3`, `__C_specific_handler`,
//! `__current_exception(_context)`, `__std_terminate`.
//!
//! Les tables lues sont celles que le compilateur MSVC (ou clang en mode
//! MSVC) place dans le programme : FuncInfo (magie 0x19930520 à 0x19930522),
//! table des états, blocs `try`, gestionnaires `catch`, ThrowInfo et types
//! capturables. Un `catch` s'exécute pendant la consolidation du
//! déroulement (`RtlUnwindEx` avec STATUS_UNWIND_CONSOLIDATE), comme sous
//! Windows, à travers le SEH de `seh.rs`.
//!
//! L'état du cadre est tenu dans la zone « UnwindHelp » que le compilateur
//! réserve et initialise à -2 : mot bas = état courant une fois un `catch`
//! engagé (-2 sinon). Une exception relancée depuis ce `catch` ne peut donc
//! plus être reprise par le même bloc `try`.

use super::seh::{
    self, Context, DispatcherContext, ExceptionRecord, EXCEPTION_EXIT_UNWIND,
    EXCEPTION_NONCONTINUABLE, EXCEPTION_TARGET_UNWIND, EXCEPTION_UNWINDING,
};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;

pub const CXX_EXCEPTION: u32 = 0xE06D_7363;
const CXX_MAGIC: usize = 0x1993_0520;
const STATUS_UNWIND_CONSOLIDATE: u32 = 0x8000_0029;
const CONTINUE_SEARCH: i32 = 1;
const CONTINUE_EXECUTION: i32 = 0;

const HT_REFERENCE: u32 = 8;
const HT_ALL: u32 = 0x40;
const CT_SIMPLE: u32 = 1;
const CT_BY_REF_ONLY: u32 = 2;
const CT_VIRTUAL_BASE: u32 = 4;

unsafe fn rd32(p: usize) -> u32 {
    (p as *const u32).read_unaligned()
}
unsafe fn rdi(p: usize) -> i32 {
    (p as *const i32).read_unaligned()
}

/// FuncInfo (FH3, x64 : déplacements relatifs à l'image).
#[derive(Clone, Copy, Debug)]
struct FuncInfo {
    base: usize,
    unwind_map: usize,
    try_count: u32,
    try_map: usize,
    ip_count: u32,
    ip_map: usize,
    unwind_help: i32,
}

impl FuncInfo {
    unsafe fn read(base: usize, p: usize) -> Option<FuncInfo> {
        let magic = rd32(p) & 0x1FFF_FFFF;
        if !(0x1993_0520..=0x1993_0522).contains(&magic) {
            return None;
        }
        Some(FuncInfo {
            base,
            unwind_map: base + rd32(p + 8) as usize,
            try_count: rd32(p + 12),
            try_map: base + rd32(p + 16) as usize,
            ip_count: rd32(p + 20),
            ip_map: base + rd32(p + 24) as usize,
            unwind_help: rdi(p + 28),
        })
    }

    /// État du programme à l'adresse `pc`.
    unsafe fn state_at(&self, pc: u64) -> i32 {
        let rva = (pc as usize).wrapping_sub(self.base) as u32;
        let mut state = -1;
        for i in 0..self.ip_count as usize {
            let e = self.ip_map + i * 8;
            if rd32(e) > rva {
                break;
            }
            state = rdi(e + 4);
        }
        state
    }

    unsafe fn try_block(&self, i: u32) -> TryBlock {
        let e = self.try_map + i as usize * 20;
        TryBlock {
            low: rdi(e),
            high: rdi(e + 4),
            catch_high: rdi(e + 8),
            count: rdi(e + 12).max(0) as u32,
            handlers: self.base + rd32(e + 16) as usize,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct TryBlock {
    low: i32,
    high: i32,
    catch_high: i32,
    count: u32,
    handlers: usize,
}

#[derive(Clone, Copy, Debug)]
struct Handler {
    adjectives: u32,
    type_desc: usize,
    catch_obj: i32,
    funclet: usize,
    frame_disp: u32,
}

unsafe fn handler(base: usize, t: &TryBlock, j: u32) -> Handler {
    let e = t.handlers + j as usize * 20;
    let ty = rd32(e + 4);
    Handler {
        adjectives: rd32(e),
        type_desc: if ty == 0 { 0 } else { base + ty as usize },
        catch_obj: rdi(e + 8),
        funclet: base + rd32(e + 12) as usize,
        frame_disp: rd32(e + 16),
    }
}

/// Cadre parent : pour un funclet de `catch`, le cadre de la fonction qui
/// le contient (sauvegardé par le funclet), sinon le cadre lui-même.
unsafe fn parent_frame(
    fi: &FuncInfo,
    dc: &DispatcherContext,
    frame: u64,
) -> (u64, Option<(i32, i32)>) {
    if dc.function_entry.is_null() {
        return (frame, None);
    }
    let begin = fi.base + rd32(dc.function_entry as usize) as usize;
    for i in 0..fi.try_count {
        let t = fi.try_block(i);
        for j in 0..t.count {
            let h = handler(fi.base, &t, j);
            if h.funclet == begin {
                let parent =
                    ((frame as usize + h.frame_disp as usize) as *const u64).read_unaligned();
                return (parent, Some((t.high, t.catch_high)));
            }
        }
    }
    (frame, None)
}

/// Sur x64, `dispUnwindHelp` existe dès la version 0x19930520 : le
/// prologue de la fonction y écrit -2 (7-Zip 25.01 l'utilise).
unsafe fn help_slot(fi: &FuncInfo, frame: u64) -> Option<*mut i32> {
    (fi.unwind_help != 0).then(|| (frame as i64 + fi.unwind_help as i64) as *mut i32)
}

/// Exécute les destructeurs des états de `from` jusqu'à `to` (exclu).
unsafe fn local_unwind(fi: &FuncInfo, frame: u64, from: i32, to: i32) {
    let mut s = from;
    while s > to && s >= 0 {
        let e = fi.unwind_map + s as usize * 8;
        let next = rdi(e);
        let action = rd32(e + 4);
        if action != 0 {
            let f: unsafe extern "win64" fn(u64, u64) =
                std::mem::transmute(fi.base + action as usize);
            f(0, frame);
        }
        s = next;
    }
}

// --- Types et objets lancés -------------------------------------------------------

/// Paramètres d'une exception C++ : (objet, ThrowInfo, base de ThrowInfo).
unsafe fn cxx_params(rec: &ExceptionRecord) -> Option<(usize, usize, usize)> {
    if rec.code != CXX_EXCEPTION
        || rec.nparams < 3
        || !(0x1993_0520..=0x1993_0522).contains(&rec.info[0])
    {
        return None;
    }
    let ti = rec.info[2];
    if ti == 0 {
        return None;
    }
    let base = if rec.nparams >= 4 && rec.info[3] != 0 {
        rec.info[3]
    } else {
        seh::module_base(ti).unwrap_or(0)
    };
    Some((rec.info[1], ti, base))
}

/// Noms décorés des types capturables d'une exception C++, tels que
/// RaiseException les reçoit (journal `WINLUX_SEH_TRACE`, #1659).
pub(crate) unsafe fn thrown_type_names(rec: &ExceptionRecord) -> Vec<String> {
    let Some((_, ti, base)) = cxx_params(rec) else {
        return Vec::new();
    };
    if base == 0 {
        return Vec::new();
    }
    let cta = base + rd32(ti + 12) as usize;
    let n = rdi(cta).clamp(0, 16) as usize;
    (0..n)
        .map(|i| {
            let ct = base + rd32(cta + 4 + i * 4) as usize;
            let td = base + rd32(ct + 4) as usize;
            String::from_utf8_lossy(type_name(td)).into_owned()
        })
        .collect()
}

unsafe fn type_name(td: usize) -> &'static [u8] {
    std::ffi::CStr::from_ptr((td + 16) as *const std::ffi::c_char).to_bytes()
}

/// Type capturable du ThrowInfo qui correspond au gestionnaire `h`.
unsafe fn find_catchable(ti: usize, base: usize, h: &Handler) -> Option<usize> {
    let cta = base + rd32(ti + 12) as usize;
    let n = rdi(cta).max(0) as usize;
    for i in 0..n {
        let ct = base + rd32(cta + 4 + i * 4) as usize;
        let props = rd32(ct);
        let td = base + rd32(ct + 4) as usize;
        if props & CT_BY_REF_ONLY != 0 && h.adjectives & HT_REFERENCE == 0 {
            continue;
        }
        if td == h.type_desc || type_name(td) == type_name(h.type_desc) {
            return Some(ct);
        }
    }
    None
}

/// Applique le déplacement `this` d'un type capturable (PMD).
unsafe fn adjust(obj: usize, ct: usize) -> usize {
    let mdisp = rdi(ct + 8) as isize;
    let pdisp = rdi(ct + 12);
    let vdisp = rdi(ct + 16) as isize;
    let mut p = obj as isize;
    if pdisp >= 0 {
        let vbtable = ((p + pdisp as isize) as *const isize).read_unaligned();
        p += pdisp as isize + ((vbtable + vdisp) as *const i32).read_unaligned() as isize;
    }
    (p + mdisp) as usize
}

/// Copie l'objet lancé dans la variable du `catch` (case `catch_obj` du
/// cadre `frame`) ; `by_ref` pour un `catch (T&)`, qui n'y met qu'un pointeur.
unsafe fn copy_object(
    obj: usize,
    ct: usize,
    base: usize,
    catch_obj: i32,
    by_ref: bool,
    frame: u64,
) {
    if catch_obj == 0 || ct == 0 {
        return;
    }
    let dest = (frame as i64 + catch_obj as i64) as usize;
    let src = adjust(obj, ct);
    if by_ref {
        eh_trace(format_args!(
            "catch par référence : objet {obj:#x} (ajusté {src:#x}) rangé en {dest:#x}"
        ));
        (dest as *mut usize).write_unaligned(src);
        return;
    }
    let props = rd32(ct);
    let size = rdi(ct + 20).max(0) as usize;
    let copy = rd32(ct + 24);
    eh_trace(format_args!(
        "catch par valeur : objet {obj:#x} (ajusté {src:#x}) copié en {dest:#x}, {size} octets, {}",
        if props & CT_SIMPLE != 0 || copy == 0 {
            "octet par octet".to_string()
        } else {
            format!("constructeur {}", site(base + copy as usize))
        }
    ));
    if props & CT_SIMPLE != 0 || copy == 0 {
        std::ptr::copy_nonoverlapping(src as *const u8, dest as *mut u8, size);
    } else if props & CT_VIRTUAL_BASE != 0 {
        let f: unsafe extern "win64" fn(usize, usize, i32) =
            std::mem::transmute(base + copy as usize);
        f(dest, src, 1);
    } else {
        let f: unsafe extern "win64" fn(usize, usize) = std::mem::transmute(base + copy as usize);
        f(dest, src);
    }
}

/// Ligne de diagnostic des exceptions C++ (`WINLUX_SEH_TRACE=1`, #1774).
fn eh_trace(line: std::fmt::Arguments) {
    if seh::seh_trace() {
        let line = format!("c++ : {line}");
        eprintln!("winlux[seh] {line}");
        crate::log::copy_to_file(crate::log::Level::Debug, "seh", &line);
    }
}

fn site(addr: usize) -> String {
    if addr == 0 {
        "-".into()
    } else {
        crate::thunks::describe_site(addr)
    }
}

unsafe fn destroy_object(obj: usize, ti: usize, base: usize) {
    destroy_thrown(obj, ti, base);
    // Une copie levée par std::rethrow_exception est rendue avec son objet.
    super::msvcp140_eptr::liberer_copie_relancee(obj);
}

/// Destructeur du ThrowInfo appliqué à `obj` (aussi pour `exception_ptr`).
pub(crate) unsafe fn destroy_thrown(obj: usize, ti: usize, base: usize) {
    let dtor = rd32(ti + 4);
    eh_trace(format_args!(
        "détruit l'objet {obj:#x} (ThrowInfo {}, destructeur {})",
        site(ti),
        site(if dtor == 0 { 0 } else { base + dtor as usize })
    ));
    if obj != 0 && dtor != 0 {
        let f: unsafe extern "win64" fn(usize) = std::mem::transmute(base + dtor as usize);
        f(obj);
    }
}

/// Premier type capturable d'un ThrowInfo : le type exact de l'objet lancé.
unsafe fn exact_catchable(ti: usize, base: usize) -> Option<usize> {
    let cta = base + rd32(ti + 12) as usize;
    if rdi(cta) <= 0 {
        return None;
    }
    Some(base + rd32(cta + 4) as usize)
}

/// Taille de l'objet lancé, d'après son type exact (0 si inconnue).
pub(crate) unsafe fn thrown_size(ti: usize, base: usize) -> usize {
    exact_catchable(ti, base).map_or(0, |ct| rdi(ct + 20).max(0) as usize)
}

/// Copie l'objet lancé `obj` dans `dest` avec le constructeur de copie de
/// son type exact (`_CopyExceptionObject` de la MS STL), ou octet par
/// octet pour un type simple.
pub(crate) unsafe fn copy_thrown(dest: usize, obj: usize, ti: usize, base: usize) {
    let Some(ct) = exact_catchable(ti, base) else {
        return;
    };
    let props = rd32(ct);
    let size = rdi(ct + 20).max(0) as usize;
    let copy = rd32(ct + 24);
    if props & CT_SIMPLE != 0 || copy == 0 {
        std::ptr::copy_nonoverlapping(obj as *const u8, dest as *mut u8, size);
        return;
    }
    let src = adjust(obj, ct);
    if props & CT_VIRTUAL_BASE != 0 {
        let f: unsafe extern "win64" fn(usize, usize, i32) =
            std::mem::transmute(base + copy as usize);
        f(dest, src, 1);
    } else {
        let f: unsafe extern "win64" fn(usize, usize) = std::mem::transmute(base + copy as usize);
        f(dest, src);
    }
}

// --- Exceptions en cours de traitement (par thread) ------------------------------

struct Active {
    rec: Box<ExceptionRecord>,
    ctx: Box<Context>,
    /// Position de pile de l'appel du funclet : un déroulement qui remonte
    /// au-dessus abandonne ce `catch`.
    mark: u64,
    /// Cadre (établi) du `try` qui a capturé, et état d'avant ce `try` :
    /// tant que le `catch` s'exécute, ce cadre est hors du `try`.
    frame: u64,
    state: i32,
}

/// État engagé du cadre `frame` par un `catch` en cours : un `throw;` qui
/// remonte dans ce cadre ne doit plus retomber dans le `try` qui l'a
/// capturé (#436), même sans case `UnwindHelp` (FH4 n'en a pas).
fn engaged_state(frame: u64) -> Option<i32> {
    ACTIVE.with(|a| {
        a.borrow()
            .iter()
            .filter(|e| e.frame == frame)
            .map(|e| e.state)
            .min()
    })
}

/// Niveau d'état courant du cadre `frame` : l'état d'après l'adresse,
/// borné par un `catch` engagé (case `UnwindHelp`, sinon liste des `catch`
/// en cours).
unsafe fn current_level(slot: Option<*mut i32>, frame: u64, ip_state: i32) -> i32 {
    match slot {
        Some(s) if *s != -2 => (*s).min(ip_state),
        Some(_) => ip_state,
        None => engaged_state(frame).map_or(ip_state, |e| e.min(ip_state)),
    }
}

thread_local! {
    static ACTIVE: RefCell<Vec<Active>> = const { RefCell::new(Vec::new()) };
    static CURRENT: RefCell<(usize, usize)> = const { RefCell::new((0, 0)) };
    static CURRENT_SLOTS: RefCell<Box<[usize; 2]>> = RefCell::new(Box::new([0, 0]));
}

fn refresh_current() {
    let (r, c) = ACTIVE.with(|a| {
        a.borrow().last().map_or((0, 0), |e| {
            (&*e.rec as *const _ as usize, &*e.ctx as *const _ as usize)
        })
    });
    CURRENT_SLOTS.with(|s| {
        let mut s = s.borrow_mut();
        s[0] = r;
        s[1] = c;
    });
    CURRENT.with(|c| *c.borrow_mut() = (r, 0));
}

/// Les `catch` actifs appelés sous le cadre `frame`, qui capture une
/// nouvelle exception, sont abandonnés : ils sortent de la liste, et leurs
/// objets à détruire sont rendus (du plus profond au moins profond), sauf
/// celui qui est relancé, un objet encore tenu par un `catch` qui reste, et
/// les doublons (un objet relancé tenu par deux `catch` abandonnés ensemble).
fn leave_below(frame: u64, keep_obj: usize) -> Vec<(usize, usize, usize)> {
    let (gone, left): (Vec<Active>, Vec<usize>) = ACTIVE.with(|a| {
        let mut a = a.borrow_mut();
        let k = a.iter().position(|e| e.mark < frame).unwrap_or(a.len());
        let gone = a.split_off(k);
        (gone, a.iter().map(|e| e.rec.info[1]).collect())
    });
    if !gone.is_empty() {
        refresh_current();
    }
    let mut out: Vec<(usize, usize, usize)> = Vec::new();
    for e in gone.iter().rev() {
        if let Some((obj, ti, base)) = unsafe { cxx_params(&e.rec) } {
            if obj != keep_obj && !left.contains(&obj) && !out.iter().any(|o| o.0 == obj) {
                out.push((obj, ti, base));
            }
        }
    }
    out
}

/// Abandon immédiat (un `__except` qui prend l'exception : pas de rappel
/// de consolidation où le reporter).
unsafe fn abandon_below(frame: u64, keep_obj: usize) {
    for (obj, ti, base) in leave_below(frame, keep_obj) {
        destroy_object(obj, ti, base);
    }
}

thread_local! {
    /// Captures en attente, par record de consolidation : cadre qui capture
    /// et objet relancé. Les `catch` qu'elles abandonnent restent dans la
    /// liste jusqu'à la fin du déroulement (Forgejo #1774).
    static ABANDONED: RefCell<Vec<(usize, u64, usize)>> = const { RefCell::new(Vec::new()) };
}

/// Abandon d'une capture C++, fait par `call_catch` une fois le déroulement
/// fini. Jusque-là, les `catch` abandonnés restent engagés : le déroulement
/// traverse les cadres parents de ces `catch`, et sans case `UnwindHelp`
/// (FH4), seul leur état engagé dit que ces cadres sont déjà sortis de leur
/// `try`. Les retirer avant faisait détruire une seconde fois les objets
/// locaux du `try` (LibreOffice : `free(): invalid pointer` depuis
/// libcurl, #1774). Leurs objets sont détruits au même moment.
fn abandon_below_later(frame: u64, keep_obj: usize, cr: *const ExceptionRecord) {
    ABANDONED.with(|a| {
        let mut a = a.borrow_mut();
        a.retain(|(k, _, _)| *k != cr as usize);
        a.push((cr as usize, frame, keep_obj));
    });
}

/// Fait l'abandon en attente pour le record `cr` : retire de la liste les
/// `catch` abandonnés et détruit leurs objets.
unsafe fn destroy_abandoned(cr: *const ExceptionRecord) {
    let pending = ABANDONED.with(|a| {
        let mut a = a.borrow_mut();
        a.iter()
            .position(|(k, _, _)| *k == cr as usize)
            .map(|i| a.remove(i))
    });
    let Some((_, frame, keep_obj)) = pending else {
        return;
    };
    let objs = leave_below(frame, keep_obj);
    if !objs.is_empty() {
        eh_trace(format_args!(
            "catch abandonnés sous le cadre {frame:#x} : objets {:x?} détruits après le déroulement",
            objs.iter().map(|o| o.0).collect::<Vec<_>>()
        ));
    }
    for (obj, ti, base) in objs {
        destroy_object(obj, ti, base);
    }
}

/// `info[11]` du record de consolidation : nombre d'adresses de reprise FH4
/// (bits 0-7), `catch` par référence (bit 8), `catch_obj` (bits 32-63).
fn pack_catch(conts: usize, h: &Handler) -> usize {
    conts.min(3)
        | (((h.adjectives & HT_REFERENCE != 0) as usize) << 8)
        | ((h.catch_obj as u32 as usize) << 32)
}

// --- Lancer --------------------------------------------------------------------

thread_local! {
    static THROW_ARGS: RefCell<[usize; 4]> = const { RefCell::new([0; 4]) };
}

/// Prépare les arguments de RaiseException ; `throw;` reprend l'exception
/// en cours de traitement.
unsafe extern "win64" fn prepare_throw(obj: usize, ti: usize) -> *const usize {
    let args = if obj == 0 && ti == 0 {
        let a = ACTIVE
            .with(|a| {
                a.borrow()
                    .last()
                    .map(|e| [e.rec.info[0], e.rec.info[1], e.rec.info[2], e.rec.info[3]])
            })
            .unwrap_or([CXX_MAGIC, 0, 0, 0]);
        eh_trace(format_args!(
            "throw; reprend l'objet {:#x} ({} catch en cours)",
            a[1],
            ACTIVE.with(|x| x.borrow().len())
        ));
        a
    } else {
        [CXX_MAGIC, obj, ti, seh::module_base(ti).unwrap_or(0)]
    };
    THROW_ARGS.with(|a| {
        *a.borrow_mut() = args;
        a.as_ptr() as *const usize
    })
}

/// `_CxxThrowException(objet, ThrowInfo)` : lève 0xE06D7363 depuis le
/// cadre de l'appelant.
#[unsafe(naked)]
pub unsafe extern "win64" fn cxx_throw_exception(_obj: usize, _ti: usize) {
    core::arch::naked_asm!(
        "sub rsp, 0x28",
        "call {prepare}",
        "add rsp, 0x28",
        "mov ecx, 0xE06D7363",
        "mov edx, 1",
        "mov r8d, 4",
        "mov r9, rax",
        "jmp {raise}",
        prepare = sym prepare_throw,
        raise = sym seh::raise_exception,
    )
}

// --- __CxxFrameHandler3 ------------------------------------------------------------

/// Rappel de consolidation : exécute le `catch`, renvoie l'adresse de reprise.
/// info : [1] cadre parent, [2] funclet, [3] état cible, [4] record d'origine,
/// [5] CONTEXT d'origine, [6] type capturable, [7] FuncInfo (adresse),
/// [8] base de l'image, [9] 1 si le `try` est dans un funclet de `catch`,
/// [10] cadre établi du `try`, [11] `pack_catch` (nombre d'adresses de
/// reprise FH4, variable du `catch`) et [12..15] ces adresses (le funclet
/// renvoie alors un indice).
///
/// Le déroulement est fini quand ce rappel s'exécute : les objets locaux du
/// `try` et des cadres traversés sont détruits. C'est seulement maintenant
/// que les objets des `catch` abandonnés sont détruits et que la variable du
/// `catch` est construite, comme le fait Windows : le compilateur peut
/// donner à cette variable la case d'un objet local du `try`, et une copie
/// faite avant le déroulement était écrasée par son destructeur (#1774).
unsafe extern "win64" fn call_catch(rec: *mut ExceptionRecord) -> u64 {
    let r = &*rec;
    let frame = r.info[1] as u64;
    let funclet = r.info[2];
    let orig = *(r.info[4] as *const ExceptionRecord);
    eh_trace(format_args!(
        "catch engagé : objet {:#x}, funclet {}, cadre {frame:#x}, {} catch déjà en cours",
        orig.info[1],
        site(funclet),
        ACTIVE.with(|a| a.borrow().len())
    ));
    destroy_abandoned(rec);
    if let Some((obj, _, tbase)) = cxx_params(&orig) {
        let packed = r.info[11];
        let catch_obj = (packed >> 32) as u32 as i32;
        copy_object(obj, r.info[6], tbase, catch_obj, packed & 0x100 != 0, frame);
    }
    let mut octx = Context::zeroed();
    std::ptr::copy_nonoverlapping(r.info[5] as *const u8, octx.ptr(), seh::CONTEXT_SIZE);
    let target = seh::consolidate_target().unwrap_or(octx);
    let here = 0u8;
    let mark = &here as *const u8 as u64;
    ACTIVE.with(|a| {
        a.borrow_mut().push(Active {
            rec: Box::new(orig),
            ctx: Box::new(octx),
            mark,
            frame: r.info[10] as u64,
            state: r.info[3] as i32,
        })
    });
    refresh_current();
    let ret = seh::call_funclet(funclet, frame, target);
    // FH4 : le funclet renvoie l'indice de l'adresse de reprise.
    let conts = &r.info[12..12 + (r.info[11] & 0xff).min(3)];
    let cont = conts.get(ret as usize).map_or(ret, |&c| c as u64);
    // Fin normale du `catch` : l'objet n'est plus utilisé.
    let done = ACTIVE.with(|a| a.borrow_mut().pop());
    refresh_current();
    if let Some(e) = done {
        if let Some((obj, ti, base)) = cxx_params(&e.rec) {
            let still_used = ACTIVE.with(|a| a.borrow().iter().any(|x| x.rec.info[1] == obj));
            eh_trace(format_args!(
                "fin du catch de l'objet {obj:#x} (funclet {}, reprise {}){}",
                site(funclet),
                site(cont as usize),
                if still_used {
                    ", objet encore tenu"
                } else {
                    ""
                }
            ));
            if !still_used {
                destroy_object(obj, ti, base);
            }
        }
    }
    // Un `catch` du cadre parent (pas d'un `try` imbriqué dans un `catch`)
    // est terminé : le cadre retrouve son état d'après l'adresse.
    let fi = if r.info[7] != 0 {
        FuncInfo::read(r.info[8], r.info[7])
    } else {
        None
    };
    if let (Some(fi), 0) = (fi, r.info[9]) {
        if let Some(slot) = help_slot(&fi, frame) {
            *slot = -2;
        }
    }
    cont
}

pub unsafe extern "win64" fn cxx_frame_handler3(
    rec: *mut ExceptionRecord,
    frame: u64,
    ctx: *mut u8,
    dc: *mut DispatcherContext,
) -> i32 {
    let (Some(r), Some(d)) = (rec.as_mut(), dc.as_mut()) else {
        return CONTINUE_SEARCH;
    };
    if d.handler_data.is_null() {
        return CONTINUE_SEARCH;
    }
    let base = d.image_base as usize;
    let Some(fi) = FuncInfo::read(base, base + rd32(d.handler_data as usize) as usize) else {
        return CONTINUE_SEARCH;
    };
    let (orig_frame, funclet) = parent_frame(&fi, d, frame);
    let slot = help_slot(&fi, orig_frame);
    let ip_state = fi.state_at(d.control_pc);

    if r.flags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND) != 0 {
        let _in_flight = InFlight::new(unwinding_cxx(r));
        let target = r.flags & EXCEPTION_TARGET_UNWIND != 0
            && r.code == STATUS_UNWIND_CONSOLIDATE
            && r.info[0] == call_catch as *const () as usize;
        if let Some((high, _)) = funclet {
            // Funclet de `catch` : objets locaux du corps du `catch`.
            let to = if target { r.info[3] as i32 } else { high };
            let from = current_level(None, frame, ip_state);
            local_unwind(&fi, orig_frame, from, to);
            return CONTINUE_SEARCH;
        }
        let cur = current_level(slot, frame, ip_state);
        let to = if target { r.info[3] as i32 } else { -1 };
        local_unwind(&fi, frame, cur, to);
        if let Some(s) = slot {
            *s = to;
        }
        return CONTINUE_SEARCH;
    }
    // FH3 /EHs : les exceptions non C++ ne sont pas capturées par catch(...).
    let Some((obj, ti, tbase)) = cxx_params(r) else {
        return CONTINUE_SEARCH;
    };
    if fi.try_count == 0 {
        return CONTINUE_SEARCH;
    }
    let level = current_level(if funclet.is_none() { slot } else { None }, frame, ip_state);
    for i in 0..fi.try_count {
        let t = fi.try_block(i);
        if level < t.low || level > t.high {
            continue;
        }
        // Dans un funclet de `catch`, seuls les `try` écrits dans ce `catch`
        // le concernent ; les autres sont traités dans le cadre parent.
        if let Some((high, catch_high)) = funclet {
            if t.low <= high || t.high > catch_high {
                continue;
            }
        }
        for j in 0..t.count {
            let h = handler(base, &t, j);
            let ct = if h.type_desc == 0 || h.adjectives & HT_ALL != 0 {
                Some(0)
            } else {
                find_catchable(ti, tbase, &h)
            };
            let Some(ct) = ct else { continue };
            let mut cr =
                ExceptionRecord::new(STATUS_UNWIND_CONSOLIDATE, EXCEPTION_NONCONTINUABLE, 0);
            abandon_below_later(frame, obj, &cr);
            cr.nparams = 12;
            cr.info[0] = call_catch as *const () as usize;
            cr.info[1] = orig_frame as usize;
            cr.info[2] = h.funclet;
            cr.info[3] = (t.low - 1) as usize;
            cr.info[4] = rec as usize;
            cr.info[5] = ctx as usize;
            cr.info[6] = ct;
            cr.info[7] = base + rd32(d.handler_data as usize) as usize;
            cr.info[8] = base;
            cr.info[9] = funclet.is_some() as usize;
            cr.info[10] = frame as usize;
            cr.info[11] = pack_catch(0, &h);
            // Le cadre cible est celui qui capture (un funclet pour un `try`
            // imbriqué dans un `catch`) ; le funclet reçoit le cadre parent.
            seh::unwind_from(frame, d.control_pc, &mut cr, 0, ctx);
        }
    }
    CONTINUE_SEARCH
}

// --- __CxxFrameHandler4 ------------------------------------------------------------
//
// Tables compactes des compilateurs MSVC récents (/d2FH4, par défaut depuis
// 2019). Sources : l'article public de l'équipe C++ de Microsoft « Making
// C++ Exception Handling Smaller On x64 » (en-tête d'un octet, entiers à
// longueur variable, tables sans compteur dans l'en-tête, funclets de
// `catch` avec leurs propres tables) et l'observation des tables placées
// dans des programmes tiers testés (Audacity, wxWidgets) :
//
// - entier compressé : les bits bas du premier octet donnent la longueur
//   (x0 : 1 octet, 01 : 2, 011 : 3, 0111 : 4, 1111 : 4 octets qui suivent),
//   la valeur est le reste, petit-boutiste ;
// - en-tête : 0x01 funclet de `catch` (suivi du déplacement vers le cadre
//   parent), 0x02 code séparé, 0x04 drapeaux BBT, 0x08 table des états,
//   0x10 table des `try`, puis les RVA (32 bits) des tables présentes et
//   celle de la table adresse → état ;
// - table des états : compteur puis, par état, `(retour << 2) | genre`, où
//   `retour` remonte en octets jusqu'à l'entrée de l'état suivant (avant la
//   première entrée : -1) ; genre 1 : destructeur(cadre + déplacement),
//   2 : destructeur(*(cadre + déplacement)), 3 : funclet de déroulement ;
// - adresse → état : compteur puis couples (écart d'adresse cumulé depuis
//   le début de la fonction, état + 1) ;
// - `try` : bas, haut, haut des `catch`, RVA des gestionnaires ; chaque
//   gestionnaire a un octet de drapeaux (0x01 adjectifs, 0x02 type,
//   0x04 objet capturé, 0x08 reprises en RVA, bits 4-5 nombre de reprises),
//   puis le funclet. Le funclet renvoie l'indice de la reprise.

const FH4_IS_CATCH: u8 = 0x01;
const FH4_SEPARATED: u8 = 0x02;
const FH4_BBT: u8 = 0x04;
const FH4_UNWIND_MAP: u8 = 0x08;
const FH4_TRY_MAP: u8 = 0x10;

struct Reader(usize);

impl Reader {
    unsafe fn byte(&mut self) -> u8 {
        let b = *(self.0 as *const u8);
        self.0 += 1;
        b
    }

    unsafe fn i32(&mut self) -> i32 {
        let v = rdi(self.0);
        self.0 += 4;
        v
    }

    /// Entier compressé (voir plus haut).
    unsafe fn uint(&mut self) -> u32 {
        let b = *(self.0 as *const u8);
        let (len, shift) = match b {
            _ if b & 1 == 0 => (1, 1),
            _ if b & 3 == 1 => (2, 2),
            _ if b & 7 == 3 => (3, 3),
            _ if b & 15 == 7 => (4, 4),
            _ => {
                let v = rd32(self.0 + 1);
                self.0 += 5;
                return v;
            }
        };
        let mut raw = 0u32;
        for i in 0..len {
            raw |= (*((self.0 + i) as *const u8) as u32) << (8 * i);
        }
        self.0 += len;
        raw >> shift
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Unwind4 {
    next: i32,
    kind: u8,
    action: usize,
    offset: u32,
}

#[derive(Clone, Debug)]
struct Handler4 {
    h: Handler,
    conts: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Try4 {
    low: i32,
    high: i32,
    handlers: Vec<Handler4>,
}

#[derive(Clone, Debug)]
struct FuncInfo4 {
    begin: usize,
    disp_frame: Option<u32>,
    unwind: Vec<Unwind4>,
    tries: Vec<Try4>,
    ips: Vec<(u32, i32)>,
}

/// Bornes de lecture : une table abîmée ne doit pas faire lire sans fin.
const FH4_MAX_ENTRIES: u32 = 1 << 16;

impl FuncInfo4 {
    /// `begin` : adresse de début de la fonction (ou du funclet).
    unsafe fn read(base: usize, p: usize, begin: usize) -> Option<FuncInfo4> {
        let mut r = Reader(p);
        let hdr = r.byte();
        if hdr & FH4_SEPARATED != 0 {
            crate::log_warn!("cxx", "FH4 : code séparé non pris en charge ({begin:#x})");
            return None;
        }
        if hdr & FH4_BBT != 0 {
            r.uint();
        }
        let um = (hdr & FH4_UNWIND_MAP != 0).then(|| r.i32());
        let tm = (hdr & FH4_TRY_MAP != 0).then(|| r.i32());
        let ip = r.i32();
        let disp_frame = (hdr & FH4_IS_CATCH != 0).then(|| r.uint());
        let unwind = match um {
            Some(rva) => read_unwind4(base, base + rva as usize)?,
            None => Vec::new(),
        };
        let tries = match tm {
            Some(rva) => read_tries4(base, base + rva as usize, begin)?,
            None => Vec::new(),
        };
        let mut r = Reader(base + ip as usize);
        let n = r.uint();
        if n > FH4_MAX_ENTRIES {
            return None;
        }
        let mut ips = Vec::with_capacity(n as usize);
        let mut at = 0u32;
        for _ in 0..n {
            at = at.wrapping_add(r.uint());
            ips.push((at, r.uint() as i32 - 1));
        }
        Some(FuncInfo4 {
            begin,
            disp_frame,
            unwind,
            tries,
            ips,
        })
    }

    /// État du cadre hors du `try` `t`, pendant son `catch` et après : le
    /// parent de `t.low` dans l'arbre des états. FH4 ne numérote pas les
    /// états à la suite comme FH3 : `t.low - 1` peut être un état d'une
    /// autre branche, par exemple une région `noexcept` dont l'action appelle
    /// std::terminate (LibreOffice hors ligne, Forgejo #1774).
    fn state_before(&self, t: &Try4) -> i32 {
        usize::try_from(t.low)
            .ok()
            .and_then(|i| self.unwind.get(i))
            .map_or(t.low - 1, |e| e.next)
    }

    fn state_at(&self, pc: u64) -> i32 {
        let off = (pc as usize).wrapping_sub(self.begin) as u32;
        let mut state = -1;
        for &(at, s) in &self.ips {
            if at > off {
                break;
            }
            state = s;
        }
        state
    }
}

unsafe fn read_unwind4(base: usize, map: usize) -> Option<Vec<Unwind4>> {
    let mut r = Reader(map);
    let n = r.uint();
    if n > FH4_MAX_ENTRIES {
        return None;
    }
    let mut starts = Vec::with_capacity(n as usize);
    let mut back = Vec::with_capacity(n as usize);
    let mut out = Vec::with_capacity(n as usize);
    for _ in 0..n {
        starts.push(r.0 - map);
        let x = r.uint();
        let kind = (x & 3) as u8;
        let action = if kind != 0 {
            base.wrapping_add(r.i32() as usize)
        } else {
            0
        };
        let offset = if kind == 1 || kind == 2 { r.uint() } else { 0 };
        back.push((x >> 2) as usize);
        out.push(Unwind4 {
            next: -1,
            kind,
            action,
            offset,
        });
    }
    for i in 0..out.len() {
        let target = starts[i].checked_sub(back[i]);
        out[i].next = match target {
            Some(t) if t >= starts[0] => starts[..i].iter().position(|&s| s == t)? as i32,
            _ => -1,
        };
    }
    Some(out)
}

unsafe fn read_tries4(base: usize, map: usize, begin: usize) -> Option<Vec<Try4>> {
    let mut r = Reader(map);
    let n = r.uint();
    if n > FH4_MAX_ENTRIES {
        return None;
    }
    let mut tries = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let low = r.uint() as i32;
        let high = r.uint() as i32;
        let _catch_high = r.uint();
        let mut hr = Reader(base + r.i32() as usize);
        let hn = hr.uint();
        if hn > FH4_MAX_ENTRIES {
            return None;
        }
        let mut handlers = Vec::with_capacity(hn as usize);
        for _ in 0..hn {
            let flags = hr.byte();
            let adjectives = if flags & 1 != 0 { hr.uint() } else { 0 };
            let ty = if flags & 2 != 0 { hr.i32() } else { 0 };
            let catch_obj = if flags & 4 != 0 { hr.uint() as i32 } else { 0 };
            let funclet = base.wrapping_add(hr.i32() as usize);
            let conts = (0..(flags >> 4) & 3)
                .map(|_| {
                    if flags & 8 != 0 {
                        base.wrapping_add(hr.i32() as usize)
                    } else {
                        begin + hr.uint() as usize
                    }
                })
                .collect();
            handlers.push(Handler4 {
                h: Handler {
                    adjectives,
                    type_desc: if ty == 0 {
                        0
                    } else {
                        base.wrapping_add(ty as usize)
                    },
                    catch_obj,
                    funclet,
                    frame_disp: 0,
                },
                conts,
            });
        }
        tries.push(Try4 {
            low,
            high,
            handlers,
        });
    }
    Some(tries)
}

/// Exécute les destructeurs des états de `from` jusqu'à `to` (exclu).
unsafe fn local_unwind4(fi: &FuncInfo4, frame: u64, from: i32, to: i32) {
    let mut s = from;
    while s > to && s >= 0 {
        let Some(e) = fi.unwind.get(s as usize) else {
            break;
        };
        let at = (frame as i64 + e.offset as i64) as usize;
        match e.kind {
            1 => {
                let f: unsafe extern "win64" fn(usize) = std::mem::transmute(e.action);
                f(at);
            }
            2 => {
                let f: unsafe extern "win64" fn(usize) = std::mem::transmute(e.action);
                f((at as *const usize).read_unaligned());
            }
            3 => {
                let f: unsafe extern "win64" fn(u64, u64) = std::mem::transmute(e.action);
                f(0, frame);
            }
            _ => {}
        }
        if e.next >= s {
            break;
        }
        s = e.next;
    }
}

pub unsafe extern "win64" fn cxx_frame_handler4(
    rec: *mut ExceptionRecord,
    frame: u64,
    ctx: *mut u8,
    dc: *mut DispatcherContext,
) -> i32 {
    let (Some(r), Some(d)) = (rec.as_mut(), dc.as_mut()) else {
        return CONTINUE_SEARCH;
    };
    if d.handler_data.is_null() || d.function_entry.is_null() {
        return CONTINUE_SEARCH;
    }
    let base = d.image_base as usize;
    let info = base + rd32(d.handler_data as usize) as usize;
    let begin = base + rd32(d.function_entry as usize) as usize;
    let Some(fi) = FuncInfo4::read(base, info, begin) else {
        return CONTINUE_SEARCH;
    };
    // Un funclet de `catch` travaille dans le cadre de sa fonction parente.
    let orig_frame = match fi.disp_frame {
        Some(disp) => ((frame + disp as u64) as *const u64).read_unaligned(),
        None => frame,
    };
    let ip_state = fi.state_at(d.control_pc);
    let level = current_level(None, frame, ip_state);

    if r.flags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND) != 0 {
        let _in_flight = InFlight::new(unwinding_cxx(r));
        let target = r.flags & EXCEPTION_TARGET_UNWIND != 0
            && r.code == STATUS_UNWIND_CONSOLIDATE
            && r.info[0] == call_catch as *const () as usize;
        let to = if target { r.info[3] as i32 } else { -1 };
        local_unwind4(&fi, orig_frame, level, to);
        return CONTINUE_SEARCH;
    }
    let Some((obj, ti, tbase)) = cxx_params(r) else {
        return CONTINUE_SEARCH;
    };
    for t in &fi.tries {
        if level < t.low || level > t.high {
            continue;
        }
        for h4 in &t.handlers {
            let h = &h4.h;
            let ct = if h.type_desc == 0 || h.adjectives & HT_ALL != 0 {
                Some(0)
            } else {
                find_catchable(ti, tbase, h)
            };
            let Some(ct) = ct else { continue };
            let mut cr =
                ExceptionRecord::new(STATUS_UNWIND_CONSOLIDATE, EXCEPTION_NONCONTINUABLE, 0);
            abandon_below_later(frame, obj, &cr);
            cr.nparams = 15;
            cr.info[0] = call_catch as *const () as usize;
            cr.info[1] = orig_frame as usize;
            cr.info[2] = h.funclet;
            cr.info[3] = fi.state_before(t) as usize;
            cr.info[4] = rec as usize;
            cr.info[5] = ctx as usize;
            cr.info[6] = ct;
            cr.info[7] = 0;
            cr.info[8] = base;
            cr.info[9] = fi.disp_frame.is_some() as usize;
            cr.info[10] = frame as usize;
            cr.info[11] = pack_catch(h4.conts.len(), h);
            for (i, &c) in h4.conts.iter().take(3).enumerate() {
                cr.info[12 + i] = c;
            }
            seh::unwind_from(frame, d.control_pc, &mut cr, 0, ctx);
        }
    }
    CONTINUE_SEARCH
}

// --- __C_specific_handler ------------------------------------------------------------

#[repr(C)]
struct ExceptionPointers {
    rec: *mut ExceptionRecord,
    ctx: *mut u8,
}

/// `__C_specific_handler_noexcept` : même gestionnaire pour une fonction
/// `noexcept` qui contient des blocs `__try` (OneDrive, Forgejo #111).
/// Les blocs sont traités de la même façon ; une exception qui sortirait de
/// la fonction continue sa recherche au lieu d'arrêter le programme.
unsafe extern "win64" fn c_specific_handler_noexcept(
    rec: *mut ExceptionRecord,
    frame: u64,
    ctx: *mut u8,
    dc: *mut DispatcherContext,
) -> i32 {
    c_specific_handler(rec, frame, ctx, dc)
}

/// `__C_specific_handler` : blocs `__try/__except` et `__try/__finally`.
pub unsafe extern "win64" fn c_specific_handler(
    rec: *mut ExceptionRecord,
    frame: u64,
    ctx: *mut u8,
    dc: *mut DispatcherContext,
) -> i32 {
    let (Some(r), Some(d)) = (rec.as_mut(), dc.as_mut()) else {
        return CONTINUE_SEARCH;
    };
    if d.handler_data.is_null() {
        return CONTINUE_SEARCH;
    }
    let base = d.image_base;
    let table = d.handler_data as usize;
    let count = rd32(table);
    let pc = d.control_pc.wrapping_sub(base) as u32;
    let entry = |i: u32| {
        let e = table + 4 + i as usize * 16;
        (rd32(e), rd32(e + 4), rd32(e + 8), rd32(e + 12))
    };
    if r.flags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND) == 0 {
        for i in d.scope_index..count {
            let (begin, end, filter, target) = entry(i);
            if pc < begin || pc >= end || target == 0 {
                continue;
            }
            let verdict = if filter == 1 {
                1
            } else {
                let mut ep = ExceptionPointers { rec, ctx };
                let f: unsafe extern "win64" fn(*mut ExceptionPointers, u64) -> i32 =
                    std::mem::transmute(base as usize + filter as usize);
                f(&mut ep, frame)
            };
            if verdict < 0 {
                return CONTINUE_EXECUTION;
            }
            if verdict > 0 {
                abandon_below(frame, 0);
                seh::unwind_from(frame, base + target as u64, rec, r.code as u64, ctx);
            }
        }
    } else {
        let target_pc = d.target_ip.wrapping_sub(base) as u32;
        for i in d.scope_index..count {
            let (begin, end, handler, target) = entry(i);
            if pc < begin || pc >= end {
                continue;
            }
            if r.flags & EXCEPTION_TARGET_UNWIND != 0 && target == target_pc {
                return CONTINUE_SEARCH;
            }
            if target == 0 {
                d.scope_index = i + 1;
                let f: unsafe extern "win64" fn(u8, u64) =
                    std::mem::transmute(base as usize + handler as usize);
                f(1, frame);
            }
        }
    }
    CONTINUE_SEARCH
}

// --- Divers vcruntime ------------------------------------------------------------------

/// `__current_exception()` : adresse du pointeur vers le record en cours.
pub unsafe extern "win64" fn current_exception() -> *mut usize {
    CURRENT_SLOTS.with(|s| s.borrow_mut().as_mut_ptr())
}
/// `__current_exception_context()` : adresse du pointeur vers son CONTEXT.
pub unsafe extern "win64" fn current_exception_context() -> *mut usize {
    CURRENT_SLOTS.with(|s| s.borrow_mut().as_mut_ptr().add(1))
}
thread_local! {
    /// Déroulements dus à une exception C++ en cours sur ce thread (#1747).
    static IN_FLIGHT: Cell<i32> = const { Cell::new(0) };
}

/// Garde posée autour des destructeurs qu'un déroulement appelle : tant
/// qu'elle vit, une exception C++ est lancée et pas encore rattrapée, et
/// `std::uncaught_exceptions()` la compte (#1747). Un déroulement de
/// longjmp ou d'une exception SEH ne compte pas, comme sous Windows où
/// seul un lancer C++ incrémente ce compteur. Servie aussi au code x86
/// (`wow32/cxx.rs`) : même thread, même compteur.
pub(crate) struct InFlight(bool);

impl InFlight {
    pub(crate) fn new(cxx: bool) -> Self {
        if cxx {
            IN_FLIGHT.with(|c| c.set(c.get() + 1));
        }
        InFlight(cxx)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if self.0 {
            IN_FLIGHT.with(|c| c.set((c.get() - 1).max(0)));
        }
    }
}

/// Vrai si le déroulement x64 décrit par `r` vient d'une exception C++ :
/// l'exception elle-même (vers un `__except`), ou la consolidation vers un
/// `catch` dont l'exception d'origine est C++.
unsafe fn unwinding_cxx(r: &ExceptionRecord) -> bool {
    r.code == CXX_EXCEPTION
        || (r.code == STATUS_UNWIND_CONSOLIDATE
            && r.info[0] == call_catch as *const () as usize
            && r.info[4] != 0
            && (*(r.info[4] as *const ExceptionRecord)).code == CXX_EXCEPTION)
}

/// Exceptions C++ lancées et pas encore rattrapées sur ce thread.
pub(crate) fn in_flight() -> i32 {
    IN_FLIGHT.with(Cell::get)
}

/// `__uncaught_exceptions()` et `std::uncaught_exceptions()`.
pub unsafe extern "win64" fn uncaught_exceptions() -> i32 {
    in_flight()
}

/// `__uncaught_exception()` et `std::uncaught_exception()` : un booléen.
pub unsafe extern "win64" fn uncaught_exception() -> i32 {
    (in_flight() > 0) as i32
}
pub unsafe extern "win64" fn std_terminate() {
    eprintln!("winlux: std::terminate() appelé par le programme (exception C++ non capturée)");
    crate::dlls::kernel32::exit_with(3);
}
pub unsafe extern "win64" fn is_exception_typeof(
    _type_desc: *const c_void,
    _ep: *const c_void,
) -> i32 {
    0
}

thread_local! {
    static SE_TRANSLATOR: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `_set_se_translator` : traducteur des exceptions SEH en exceptions C++,
/// propre au thread ; rend le précédent. Winlux le retient mais ne l'appelle
/// pas encore : les exceptions matérielles restent des exceptions SEH.
unsafe extern "win64" fn set_se_translator(f: usize) -> usize {
    SE_TRANSLATOR.with(|t| t.replace(f))
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "_set_se_translator" => fn set_se_translator,
        "_CxxThrowException" => fn cxx_throw_exception,
        "__CxxFrameHandler3" => fn cxx_frame_handler3,
        "__CxxFrameHandler" => fn cxx_frame_handler3,
        "__CxxFrameHandler4" => fn cxx_frame_handler4,
        "__C_specific_handler" => fn c_specific_handler,
        "__C_specific_handler_noexcept" => fn c_specific_handler_noexcept,
        "__current_exception" => fn current_exception,
        "__current_exception_context" => fn current_exception_context,
        "__uncaught_exceptions" => fn uncaught_exceptions,
        "__uncaught_exception" => fn uncaught_exception,
        "__std_terminate" => fn std_terminate,
        "_is_exception_typeof" => fn is_exception_typeof,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1747 : le compteur suit les gardes C++ seulement, imbriquées.
    #[test]
    fn exceptions_non_rattrapees_comptees() {
        assert_eq!(in_flight(), 0);
        {
            let _seh = InFlight::new(false);
            assert_eq!(unsafe { uncaught_exception() }, 0);
            let _a = InFlight::new(true);
            assert_eq!(
                unsafe { (uncaught_exception(), uncaught_exceptions()) },
                (1, 1)
            );
            let _b = InFlight::new(true);
            assert_eq!(in_flight(), 2);
        }
        assert_eq!(in_flight(), 0);
        let mut r = ExceptionRecord::new(CXX_EXCEPTION, 0, 0);
        assert!(unsafe { unwinding_cxx(&r) });
        r.code = 0xC000_0005;
        assert!(!unsafe { unwinding_cxx(&r) });
        let mut c = ExceptionRecord::new(STATUS_UNWIND_CONSOLIDATE, 0, 0);
        c.info[0] = call_catch as *const () as usize;
        c.info[4] = &r as *const ExceptionRecord as usize;
        assert!(!unsafe { unwinding_cxx(&c) });
        r.code = CXX_EXCEPTION;
        c.info[4] = &r as *const ExceptionRecord as usize;
        assert!(unsafe { unwinding_cxx(&c) });
    }

    // --- #1774 : variable du `catch` et objets abandonnés après le déroulement ---

    thread_local! {
        static DETRUITS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        static VU: RefCell<Option<(u64, Vec<usize>)>> = const { RefCell::new(None) };
    }

    /// Destructeur du faux ThrowInfo : note l'objet détruit.
    unsafe extern "win64" fn faux_destructeur(obj: usize) {
        DETRUITS.with(|d| d.borrow_mut().push(obj));
    }

    /// Faux funclet de `catch` : note la case du `catch` (cadre + 8) et les
    /// objets déjà détruits au moment où il s'exécute.
    unsafe extern "win64" fn faux_funclet(frame: u64, _: u64) -> u64 {
        let case = ((frame + 8) as *const u64).read();
        VU.with(|v| *v.borrow_mut() = Some((case, DETRUITS.with(|d| d.borrow().clone()))));
        0x1234
    }

    /// Record C++ de l'objet `obj`, lancé avec le faux ThrowInfo `ti`.
    fn record_cxx(obj: usize, ti: usize) -> ExceptionRecord {
        let mut r = ExceptionRecord::new(CXX_EXCEPTION, 1, 0);
        r.nparams = 4;
        r.info[0] = CXX_MAGIC;
        r.info[1] = obj;
        r.info[2] = ti;
        // Le destructeur est au RVA 0x10 (ThrowInfo + 4).
        r.info[3] = (faux_destructeur as *const () as usize).wrapping_sub(0x10);
        r
    }

    fn engage_obj(rec: &ExceptionRecord, mark: u64) {
        ACTIVE.with(|a| {
            a.borrow_mut().push(Active {
                rec: Box::new(*rec),
                ctx: Box::new(Context::zeroed()),
                mark,
                frame: 0,
                state: -1,
            })
        });
    }

    /// Joue une capture comme le font les gestionnaires : abandon des
    /// `catch` sous le cadre, puis (le déroulement fait) rappel de
    /// consolidation. Rend la case du `catch` vue par le funclet, les objets
    /// détruits avant le funclet, et ceux détruits en tout.
    fn capture(
        x: &ExceptionRecord,
        by_ref: bool,
        slot_local: u64,
    ) -> (u64, Vec<usize>, Vec<usize>) {
        // Cadre qui capture : la case du `catch` (+8) est aussi celle d'une
        // variable locale du `try`, qui vaut encore `slot_local`.
        let mut cadre = [0u64; 4];
        cadre[1] = slot_local;
        let frame = cadre.as_mut_ptr() as u64;
        // Type capturable simple de 8 octets, sans constructeur de copie.
        let ct: [u32; 7] = [CT_SIMPLE, 0, 0, u32::MAX, 0, 8, 0];
        let ctx = vec![0u8; seh::CONTEXT_SIZE];
        let h = Handler {
            adjectives: if by_ref { HT_REFERENCE } else { 0 },
            type_desc: 1,
            catch_obj: 8,
            funclet: faux_funclet as *const () as usize,
            frame_disp: 0,
        };
        let mut cr = ExceptionRecord::new(STATUS_UNWIND_CONSOLIDATE, EXCEPTION_NONCONTINUABLE, 0);
        let engages = ACTIVE.with(|a| a.borrow().len());
        abandon_below_later(u64::MAX, x.info[1], &cr);
        // Les `catch` abandonnés restent engagés pendant le déroulement.
        assert_eq!(ACTIVE.with(|a| a.borrow().len()), engages);
        // Le déroulement (destructeur de la variable locale du `try`) passe
        // ici : rien ne doit encore être écrit dans la case, ni détruit.
        assert_eq!(
            cadre[1], slot_local,
            "variable du catch construite avant le déroulement"
        );
        assert!(
            DETRUITS.with(|d| d.borrow().is_empty()),
            "objet abandonné détruit avant le déroulement"
        );
        cr.nparams = 12;
        cr.info[0] = call_catch as *const () as usize;
        cr.info[1] = frame as usize;
        cr.info[2] = h.funclet;
        cr.info[3] = usize::MAX;
        cr.info[4] = x as *const ExceptionRecord as usize;
        cr.info[5] = ctx.as_ptr() as usize;
        cr.info[6] = ct.as_ptr() as usize;
        cr.info[9] = 1;
        cr.info[10] = frame as usize;
        cr.info[11] = pack_catch(0, &h);
        let cont = unsafe { call_catch(&mut cr) };
        assert_eq!(cont, 0x1234);
        let (case, avant) = VU.with(|v| v.borrow_mut().take()).expect("funclet appelé");
        let tout = DETRUITS.with(|d| std::mem::take(&mut *d.borrow_mut()));
        (case, avant, tout)
    }

    #[test]
    fn variable_du_catch_construite_apres_le_deroulement_1774() {
        let ti = [0u32, 0x10, 0, 0];
        let ti = ti.as_ptr() as usize;
        let x_obj = [0x5858_5858_5858_5858u64];
        let x = record_cxx(x_obj.as_ptr() as usize, ti);
        ACTIVE.with(|a| a.borrow_mut().clear());

        // Par valeur : le funclet voit la copie de l'objet, faite après le
        // déroulement ; l'objet lancé est détruit une fois, à la fin du catch.
        let (case, avant, tout) = capture(&x, false, 0xAAAA);
        assert_eq!(case, 0x5858_5858_5858_5858);
        assert!(avant.is_empty());
        assert_eq!(tout, vec![x.info[1]]);

        // Par référence : la case reçoit l'adresse de l'objet.
        let (case, _, tout) = capture(&x, true, 0xAAAA);
        assert_eq!(case as usize, x.info[1]);
        assert_eq!(tout, vec![x.info[1]]);
        assert_eq!(ACTIVE.with(|a| a.borrow().len()), 0);
    }

    #[test]
    fn cadre_parent_d_un_catch_abandonne_reste_hors_du_try_pendant_le_deroulement_1774() {
        // LibreOffice : catch (DAVException&) { appel qui lève
        // InteractiveNetworkConnectException }, rattrapée plus haut. Le
        // déroulement repasse par le cadre parent du catch quitté (FH4, sans
        // case UnwindHelp) : son état doit rester celui d'avant le `try`,
        // sinon les objets locaux du `try`, déjà détruits, le sont deux fois.
        ACTIVE.with(|a| a.borrow_mut().clear());
        let ti = [0u32, 0, 0, 0];
        let z_obj = [3u64];
        let mut z = record_cxx(z_obj.as_ptr() as usize, ti.as_ptr() as usize);
        z.info[3] = 0x1000;
        ACTIVE.with(|a| {
            a.borrow_mut().push(Active {
                rec: Box::new(z),
                ctx: Box::new(Context::zeroed()),
                mark: 1,
                frame: 0x7000,
                state: 2,
            })
        });
        let cr = ExceptionRecord::new(STATUS_UNWIND_CONSOLIDATE, EXCEPTION_NONCONTINUABLE, 0);
        abandon_below_later(0x9000, 0, &cr);
        unsafe {
            // L'adresse dans le cadre est encore celle du `try` (état 7).
            assert_eq!(current_level(None, 0x7000, 7), 2);
            destroy_abandoned(&cr);
            assert_eq!(current_level(None, 0x7000, 7), 7);
        }
        assert_eq!(ACTIVE.with(|a| a.borrow().len()), 0);
        assert!(ABANDONED.with(|a| a.borrow().is_empty()));
    }

    #[test]
    fn catch_abandonne_detruit_apres_le_deroulement_et_une_fois_1774() {
        let ti = [0u32, 0x10, 0, 0];
        let ti = ti.as_ptr() as usize;
        let (x_obj, z_obj) = ([1u64], [2u64]);
        let x = record_cxx(x_obj.as_ptr() as usize, ti);
        let z = record_cxx(z_obj.as_ptr() as usize, ti);
        ACTIVE.with(|a| a.borrow_mut().clear());
        // Deux `catch` imbriqués tiennent Z (un `throw;` rattrapé dans un
        // `catch`), et le `catch` de l'un d'eux est quitté par une nouvelle
        // exception X : Z est détruit une seule fois, après le déroulement
        // (vérifié dans `capture`) et avant le funclet qui capture X.
        engage_obj(&z, 1);
        engage_obj(&z, 2);
        let (_, avant, tout) = capture(&x, false, 0);
        assert_eq!(avant, vec![z.info[1]]);
        assert_eq!(tout, vec![z.info[1], x.info[1]]);

        // L'objet relancé (`throw;`) n'est pas détruit par l'abandon du
        // `catch` qui le tenait, seulement à la fin du `catch` qui le reprend.
        engage_obj(&x, 1);
        let (_, avant, tout) = capture(&x, false, 0);
        assert!(avant.is_empty());
        assert_eq!(tout, vec![x.info[1]]);
        assert_eq!(ACTIVE.with(|a| a.borrow().len()), 0);
        assert!(ABANDONED.with(|a| a.borrow().is_empty()));
    }

    fn engage(frame: u64, state: i32) {
        ACTIVE.with(|a| {
            a.borrow_mut().push(Active {
                rec: Box::new(ExceptionRecord::new(CXX_EXCEPTION, 0, 0)),
                ctx: Box::new(Context::zeroed()),
                mark: 0,
                frame,
                state,
            })
        });
    }

    #[test]
    fn relance_sans_case_unwind_help_sort_du_try_engage() {
        // 7-Zip (#436) : try 1-105 { } catch (...) { throw; } dans try 0-106.
        engage(0x5000, 0);
        // Un `catch` d'un autre cadre ne compte pas.
        engage(0x6000, -1);
        unsafe {
            assert_eq!(current_level(None, 0x5000, 42), 0);
            assert_eq!(current_level(None, 0x7000, 42), 42);
            let mut slot = -2i32;
            assert_eq!(current_level(Some(&mut slot), 0x5000, 42), 42);
            slot = 1;
            assert_eq!(current_level(Some(&mut slot), 0x5000, 42), 1);
        }
        ACTIVE.with(|a| a.borrow_mut().clear());
        unsafe { assert_eq!(current_level(None, 0x5000, 42), 42) };
    }

    #[test]
    fn la_case_unwind_help_existe_des_la_version_0x19930520() {
        let fi = FuncInfo {
            base: 0,
            unwind_map: 0,
            try_count: 0,
            try_map: 0,
            ip_count: 0,
            ip_map: 0,
            unwind_help: 0x278,
        };
        assert_eq!(unsafe { help_slot(&fi, 0x1000) }, Some(0x1278 as *mut i32));
        let none = FuncInfo {
            unwind_help: 0,
            ..fi
        };
        assert_eq!(unsafe { help_slot(&none, 0x1000) }, None);
    }

    #[test]
    fn fh4_entiers_compresses() {
        let buf: Vec<u8> = vec![
            0x32, // 1 octet : 0x19
            0x4d, 0x02, // 2 octets : 0x93
            0x0b, 0x00, 0x01, // 3 octets : 0x2001
            0x17, 0x00, 0x00, 0x10, // 4 octets : 0x0100_0001
            0x0f, 0x78, 0x56, 0x34, 0x12, // 5 octets : 0x1234_5678
        ];
        let mut r = Reader(buf.as_ptr() as usize);
        unsafe {
            assert_eq!(r.uint(), 0x19);
            assert_eq!(r.uint(), 0x93);
            assert_eq!(r.uint(), 0x2001);
            assert_eq!(r.uint(), 0x0100_0001);
            assert_eq!(r.uint(), 0x1234_5678);
        }
        assert_eq!(r.0, buf.as_ptr() as usize + buf.len());
    }

    #[test]
    fn fh4_table_des_etats_et_retours_en_octets() {
        // Relevé dans une bibliothèque tierce : 7 états, funclets de
        // déroulement (genre 3) ; les états 4 à 6 reviennent à -1.
        let map: Vec<u8> = vec![
            0x0e, 0x0e, 0x20, 0x13, 0x48, 0x00, 0x2e, 0x40, 0x13, 0x48, 0x00, 0x2e, 0x60, 0x13,
            0x48, 0x00, 0x2e, 0x80, 0x13, 0x48, 0x00, 0xae, 0x10, 0x13, 0x48, 0x00, 0xd6, 0x00,
            0x13, 0x48, 0x00, 0xfe, 0xf0, 0x12, 0x48, 0x00,
        ];
        let u = unsafe { read_unwind4(0x1000, map.as_ptr() as usize) }.unwrap();
        let next: Vec<i32> = u.iter().map(|e| e.next).collect();
        assert_eq!(next, [-1, 0, 1, 2, -1, -1, -1]);
        assert!(u.iter().all(|e| e.kind == 3));
        assert_eq!(u[0].action, 0x1000 + 0x0048_1320);
        // Genres 1 et 2 : destructeur et déplacement dans le cadre.
        let map: Vec<u8> = vec![
            0x04, 0x0a, 0xdb, 0x11, 0, 0, 0xb0, 0x34, 0x1c, 0x2b, 0, 0, 0x81, 0x03,
        ];
        let u = unsafe { read_unwind4(0, map.as_ptr() as usize) }.unwrap();
        assert_eq!(
            u,
            [
                Unwind4 {
                    next: -1,
                    kind: 1,
                    action: 0x11db,
                    offset: 0x58
                },
                Unwind4 {
                    next: 0,
                    kind: 2,
                    action: 0x2b1c,
                    offset: 0xe0
                },
            ]
        );
    }

    #[test]
    fn fh4_funclet_de_catch_avec_try_et_reprises() {
        // En-tête, tables et gestionnaires construits dans un tampon qui
        // tient lieu d'image (RVA = position dans le tampon).
        let mut img = vec![0u8; 0x100];
        let put = |img: &mut Vec<u8>, at: usize, b: &[u8]| img[at..at + b.len()].copy_from_slice(b);
        // FuncInfo4 : funclet de `catch` + états + try ; déplacement 0x38.
        put(
            &mut img,
            0x00,
            &[0x39, 0x40, 0, 0, 0, 0x50, 0, 0, 0, 0x70, 0, 0, 0, 0x70],
        );
        // États : 0 (-1), 1 (0), 2 (0), sans action.
        put(&mut img, 0x40, &[0x06, 0x08, 0x08, 0x10]);
        // try 1-1, catch jusqu'à 2, gestionnaires en 0x60.
        put(&mut img, 0x50, &[0x02, 0x02, 0x02, 0x04, 0x60, 0, 0, 0]);
        // catch (...) : adjectifs 0x40, funclet 0x90, deux reprises.
        put(
            &mut img,
            0x60,
            &[0x02, 0x21, 0x80, 0x90, 0, 0, 0, 0x66, 0x7a],
        );
        // Adresse → état : (0x1c, 1), (0x3d, 0).
        put(&mut img, 0x70, &[0x04, 0x38, 0x04, 0x42, 0x02]);
        let base = img.as_ptr() as usize;
        let fi = unsafe { FuncInfo4::read(base, base, base + 0x20) }.unwrap();
        assert_eq!(fi.disp_frame, Some(0x38));
        let next: Vec<i32> = fi.unwind.iter().map(|e| e.next).collect();
        assert_eq!(next, [-1, 0, 0]);
        assert_eq!(fi.tries.len(), 1);
        let t = &fi.tries[0];
        assert_eq!((t.low, t.high), (1, 1));
        let h = &t.handlers[0];
        assert_eq!(h.h.adjectives, HT_ALL);
        assert_eq!(h.h.funclet, base + 0x90);
        assert_eq!(h.conts, [base + 0x20 + 0x33, base + 0x20 + 0x3d]);
        assert_eq!(fi.ips, [(0x1c, 1), (0x3d, 0)]);
        assert_eq!(fi.state_at((base + 0x20 + 0x10) as u64), -1);
        assert_eq!(fi.state_at((base + 0x20 + 0x30) as u64), 1);
        assert_eq!(fi.state_at((base + 0x20 + 0x40) as u64), 0);
        assert_eq!(fi.state_before(t), 0);
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    static DEROULES_1774: AtomicUsize = AtomicUsize::new(0);
    static TERMINATE_1774: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "win64" fn etat_1774(_: u64, _: u64) {
        DEROULES_1774.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "win64" fn noexcept_1774(_: u64, _: u64) {
        TERMINATE_1774.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn fh4_etat_hors_du_try_suit_l_arbre_des_etats_1774() {
        // Forme relevée dans mergedlo.dll (LibreOffice 26.8.4) : l'état 2
        // est une région `noexcept` (son action appelle std::terminate), le
        // try couvre 3-4 et son parent est l'état 1. Le cadre dont le catch
        // est engagé doit se dérouler depuis 1, jamais depuis 2 (= low - 1).
        let e = |next: i32, f: unsafe extern "win64" fn(u64, u64)| Unwind4 {
            next,
            kind: 3,
            action: f as *const () as usize,
            offset: 0,
        };
        let fi = FuncInfo4 {
            begin: 0,
            disp_frame: None,
            unwind: vec![
                e(-1, etat_1774),
                e(0, etat_1774),
                e(1, noexcept_1774),
                e(1, etat_1774),
                e(3, etat_1774),
            ],
            tries: vec![Try4 {
                low: 3,
                high: 4,
                handlers: Vec::new(),
            }],
            ips: Vec::new(),
        };
        let t = &fi.tries[0];
        let leave = fi.state_before(t);
        assert_eq!(leave, 1);
        // Consolidation vers le catch : le try (4 puis 3) est déroulé.
        unsafe { local_unwind4(&fi, 0, 4, leave) };
        assert_eq!(DEROULES_1774.swap(0, Ordering::SeqCst), 2);
        // Puis le `throw;` du catch sort du cadre : depuis l'état engagé,
        // 1 puis 0, sans passer par la région noexcept.
        unsafe { local_unwind4(&fi, 0, leave, -1) };
        assert_eq!(DEROULES_1774.swap(0, Ordering::SeqCst), 2);
        assert_eq!(TERMINATE_1774.load(Ordering::SeqCst), 0);
        // L'ancien calcul (low - 1 = 2) passait par elle.
        unsafe { local_unwind4(&fi, 0, t.low - 1, -1) };
        assert_eq!(TERMINATE_1774.load(Ordering::SeqCst), 1);
        // Sans table d'états, l'ancien calcul reste.
        let vide = FuncInfo4 {
            begin: 0,
            disp_frame: None,
            unwind: Vec::new(),
            tries: Vec::new(),
            ips: Vec::new(),
        };
        assert_eq!(vide.state_before(t), 2);
    }
}
