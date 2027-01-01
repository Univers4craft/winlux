//! Exceptions C++ MSVC des programmes x86 (#232, étape 7) : 7-Zip,
//! installeurs Burn, tout programme MSVC 32 bits lié à msvcrt.dll ou à
//! vcruntime140.dll.
//!
//! En x86, chaque fonction qui contient des objets à détruire ou des blocs
//! `try` pose un cadre dans la chaîne `fs:[0]` : `[ebp-0x10]` pile
//! sauvegardée, `[ebp-0xC]` cadre suivant, `[ebp-8]` gestionnaire (un
//! petit morceau de code qui charge l'adresse de la FuncInfo dans eax puis
//! saute à `__CxxFrameHandler`), `[ebp-4]` état courant. Les tables
//! (FuncInfo, table des états, blocs `try`, gestionnaires `catch`,
//! ThrowInfo, types capturables) ont la même forme qu'en x64, avec des
//! adresses au lieu de déplacements ; elles sont décrites publiquement
//! (article « Reversing Microsoft Visual C++ Part I: Exception Handling »,
//! OpenRCE) et lues ici comme le fait `dlls/cxx_eh.rs` pour le x64.
//!
//! Un `catch` s'exécute comme sous Windows : déroulement global des cadres
//! au-dessus (`RtlUnwind`), destructeurs du cadre jusqu'au bloc `try`,
//! appel du bloc `catch` (qui rend l'adresse de reprise), destruction de
//! l'objet lancé, puis reprise dans la fonction avec sa pile.

use super::seh;
use super::{call32, rd, wr};
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::OnceLock;

const CXX_EXCEPTION: u32 = 0xE06D_7363;
const MAGIC: u32 = 0x1993_0520;
const EXCEPTION_UNWINDING: u32 = 2;
const EXCEPTION_EXIT_UNWIND: u32 = 4;
const HT_REFERENCE: u32 = 8;
const HT_ALL: u32 = 0x40;
const CT_SIMPLE: u32 = 1;
const CT_BY_REF_ONLY: u32 = 2;
const CT_VIRTUAL_BASE: u32 = 4;
/// EHFlags : compilé avec /EHs, catch(...) ne prend pas les exceptions SEH.
const FI_EHS: u32 = 1;

fn rdi(p: u32) -> i32 {
    rd(p) as i32
}

struct FuncInfo {
    magic: u32,
    unwind_map: u32,
    try_count: u32,
    try_map: u32,
    flags: u32,
}

impl FuncInfo {
    fn read(p: u32) -> Option<FuncInfo> {
        if p == 0 {
            return None;
        }
        let magic = rd(p) & 0x1FFF_FFFF;
        if !(MAGIC..=MAGIC + 2).contains(&magic) {
            return None;
        }
        Some(FuncInfo {
            magic,
            unwind_map: rd(p + 8),
            try_count: rd(p + 12),
            try_map: rd(p + 16),
            flags: if magic >= MAGIC + 2 { rd(p + 32) } else { 0 },
        })
    }
}

/// Le cadre `fs:[0]` d'une fonction C++ : ebp = cadre + 12.
fn state(frame: u32) -> i32 {
    rdi(frame + 8)
}

/// Destructeurs des états de `from` jusqu'à `to` (exclu).
fn local_unwind(fi: &FuncInfo, frame: u32, to: i32) {
    let ebp = frame + 12;
    loop {
        let s = state(frame);
        if s <= to || s < 0 {
            break;
        }
        let e = fi.unwind_map + s as u32 * 8;
        let next = rdi(e);
        let action = rd(e + 4);
        // État mis à jour avant l'appel : un destructeur qui lève ne
        // relance pas le même déroulement.
        wr(frame + 8, next as u32);
        if action != 0 {
            seh::call_with_ebp(action, ebp);
        }
    }
}

fn type_name(td: u32) -> &'static [u8] {
    unsafe { std::ffi::CStr::from_ptr((td as usize + 8) as *const std::ffi::c_char).to_bytes() }
}

/// Gestionnaire `catch` : adjectifs, type, objet capturé (déplacement
/// depuis ebp), code du bloc.
struct Handler {
    adjectives: u32,
    type_desc: u32,
    catch_obj: i32,
    code: u32,
}

/// Type capturable du ThrowInfo `ti` qui correspond à `h`.
fn find_catchable(ti: u32, h: &Handler) -> Option<u32> {
    if ti == 0 {
        return None;
    }
    let cta = rd(ti + 12);
    let n = rdi(cta).clamp(0, 256) as u32;
    (0..n).map(|i| rd(cta + 4 + i * 4)).find(|&ct| {
        let props = rd(ct);
        let td = rd(ct + 4);
        if props & CT_BY_REF_ONLY != 0 && h.adjectives & HT_REFERENCE == 0 {
            return false;
        }
        td == h.type_desc || type_name(td) == type_name(h.type_desc)
    })
}

/// Déplacement `this` (PMD) d'un type capturable.
fn adjust(obj: u32, ct: u32) -> u32 {
    let mdisp = rdi(ct + 8);
    let pdisp = rdi(ct + 12);
    let vdisp = rdi(ct + 16);
    let mut p = obj as i32;
    if pdisp >= 0 {
        let vbtable = rdi((p + pdisp) as u32);
        p += pdisp + rdi((vbtable + vdisp) as u32);
    }
    (p + mdisp) as u32
}

/// Assistants x86 pour les appels `thiscall` (this dans ecx) avec 0, 1 ou
/// 2 arguments sur la pile : `helper(cible, this, arg…)`.
fn thiscall_helper(args: usize) -> usize {
    static CODE: OnceLock<[usize; 3]> = OnceLock::new();
    CODE.get_or_init(|| {
        let head = [0x8B, 0x44, 0x24, 0x04, 0x8B, 0x4C, 0x24, 0x08]; // eax = cible, ecx = this
        let tail = [0xFF, 0xD0, 0xC3]; // call eax ; ret
        let make = |pushes: &[u8]| {
            let mut c = head.to_vec();
            c.extend_from_slice(pushes);
            c.extend_from_slice(&tail);
            super::alloc_code(&c) as usize
        };
        [
            make(&[]),
            make(&[0xFF, 0x74, 0x24, 0x0C]), // push [esp+12]
            make(&[0xFF, 0x74, 0x24, 0x10, 0xFF, 0x74, 0x24, 0x10]), // push [esp+16] ×2
        ]
    })[args]
}

fn thiscall(target: u32, this: u32, args: &[u32]) {
    let mut a = vec![target, this];
    a.extend_from_slice(args);
    call32(thiscall_helper(args.len()), &a);
}

/// Copie l'objet lancé dans la variable du `catch`.
fn copy_object(obj: u32, ct: u32, h: &Handler, ebp: u32) {
    if h.catch_obj == 0 || h.type_desc == 0 {
        return;
    }
    let dest = (ebp as i32 + h.catch_obj) as u32;
    let src = adjust(obj, ct);
    if h.adjectives & HT_REFERENCE != 0 {
        wr(dest, src);
        return;
    }
    let props = rd(ct);
    let size = rdi(ct + 20).max(0) as usize;
    let copy = rd(ct + 24);
    if props & CT_SIMPLE != 0 || copy == 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(src as usize as *const u8, dest as usize as *mut u8, size)
        };
    } else if props & CT_VIRTUAL_BASE != 0 {
        thiscall(copy, dest, &[src, 1]);
    } else {
        thiscall(copy, dest, &[src]);
    }
}

/// Copie de l'objet lancé `obj` (type capturable `ct`) vers `dest`, avec
/// le constructeur de copie du type : pour `exception_ptr` (`eptr`).
pub(super) fn copy_thrown(obj: u32, ct: u32, dest: u32) {
    let src = adjust(obj, ct);
    let props = rd(ct);
    let size = rdi(ct + 20).max(0) as usize;
    let copy = rd(ct + 24);
    if props & CT_SIMPLE != 0 || copy == 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(src as usize as *const u8, dest as usize as *mut u8, size)
        };
    } else if props & CT_VIRTUAL_BASE != 0 {
        thiscall(copy, dest, &[src, 1]);
    } else {
        thiscall(copy, dest, &[src]);
    }
}

/// Destructeur du ThrowInfo `ti` sur `obj` : pour `exception_ptr`.
pub(super) fn destroy_thrown(obj: u32, ti: u32) {
    destroy_object(obj, ti);
}

/// Exception du `catch` en cours sur ce thread : (objet, ThrowInfo,
/// record SEH), pour `__ExceptionPtrCurrentException`.
pub(super) fn current() -> Option<(u32, u32, Option<(u32, u32, Vec<u32>)>)> {
    let (stack, chain) = (stack_now(), chain_now());
    ACTIVE.with(|a| {
        a.borrow()
            .iter()
            .rev()
            .find(|e| e.stack == stack && chain.contains(&e.frame))
            .map(|e| (e.obj, e.ti, e.seh.clone()))
    })
}

fn destroy_object(obj: u32, ti: u32) {
    if obj != 0 && ti != 0 {
        let dtor = rd(ti + 4);
        if dtor != 0 {
            thiscall(dtor, obj, &[]);
        }
    }
}

// ---------------------------------------------------------------------
// Exceptions en cours : qui possède l'objet, qui le détruit
// ---------------------------------------------------------------------
//
// L'objet d'une exception C++ x86 vit sur la pile du code qui l'a levée
// (ou, relancé par `exception_ptr`, dans un bloc du tas, #1738). Les
// blocs `catch` s'exécutent au-dessus de cette pile : elle n'est rendue
// qu'au saut vers la suite du `catch`. Chaque `catch` en cours est une
// entrée de ACTIVE, marquée de la pile où il tourne (la fibre, TEB
// StackBase) et de son cadre SEH. Règle, la même dans tous les cas :
//
// 1. Une entrée disparaît exactement une fois, de l'une de trois façons :
//    a. son bloc `catch` se termine (rend l'adresse de reprise) : on
//       retire *cette* entrée (par son numéro) ;
//    b. son cadre est déroulé (`frame_handler` appelé en déroulement pour
//       ce cadre ou un cadre plus haut : RtlUnwind d'un autre `catch`, d'un
//       `__except`, de longjmp) : le `catch` est abandonné ;
//    c. un nouveau `catch` du même cadre, dont le `try` n'est pas écrit
//       dans son bloc, rattrape une exception : le `catch` est abandonné
//       (#1741). Une entrée dont le cadre n'est plus dans la chaîne SEH
//       (pile rendue sans déroulement) est périmée : retirée sans rien
//       détruire, son objet n'existe plus.
// 2. Quand une entrée disparaît par a, b ou c, son objet C++ est détruit
//    (et son bloc de tas rendu) sauf s'il est encore tenu : par une autre
//    entrée de la même pile (`throw;` rattrapé dans le bloc, #1740), ou
//    parce que c'est l'objet qui se propage (`throw;` qui quitte le bloc :
//    le `catch` qui le rattrape en devient le seul détenteur). Une
//    exception SEH prise par `catch(...)` n'a pas d'objet à détruire.
// 3. `throw;` et `current_exception` lisent la dernière entrée de la pile
//    courante dont le cadre est dans la chaîne SEH ; aucune : `terminate`.
// 4. Seules les entrées de la pile courante sont lues ou retirées : une
//    autre fibre du thread garde les siennes.
//
// Les cinq situations : catch normal (1a) ; `throw;` rattrapé dans le bloc
// (1a pour le `catch` intérieur, l'objet reste tenu par l'extérieur) ;
// `throw;` hors de tout catch (3 : terminate) ; catch quitté par une
// nouvelle exception (1b ou 1c, objet détruit à ce moment) ; copie levée
// par `Rethrow` (comme un objet levé, son bloc rendu avec lui).

/// Un `catch` en cours (par thread).
struct Active {
    /// Numéro unique, pour retirer cette entrée-là à la fin du `catch`.
    id: u64,
    /// TEB StackBase au moment du `catch` : la pile (fibre) où il tourne.
    stack: u32,
    frame: u32,
    obj: u32,
    ti: u32,
    /// Exception SEH prise par `catch(...)` : code, drapeaux et paramètres,
    /// relancés tels quels par `throw;` (7-Zip, #1413).
    seh: Option<(u32, u32, Vec<u32>)>,
    /// États du bloc `try` rattrapé : dernier état du `try` et dernier
    /// état de ses `catch` (TryBlockMapEntry : tryHigh, catchHigh).
    try_high: i32,
    catch_high: i32,
}

/// Sort d'une entrée lors d'un balayage (règle 1).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Fate {
    Keep,
    /// Abandonnée (1b, 1c) : son objet est détruit s'il n'est plus tenu.
    Abandon,
    /// Périmée : retirée sans rien détruire.
    Discard,
}

/// Même cadre : le `try` d'états `low..=high` est écrit dans le bloc du
/// `catch` `e`, qui continue donc (sinon 1c).
fn nested_in(e: &Active, low: i32, high: i32) -> bool {
    e.try_high < low && high <= e.catch_high
}

/// Retire de `a` les entrées de la pile `stack` que `fate` ne garde pas,
/// et rend les objets à détruire (règle 2) : chacun une fois, ni `spare`
/// (l'objet qui se propage), ni un objet encore tenu par une entrée restée.
fn sweep(
    a: &mut Vec<Active>,
    stack: u32,
    fate: impl Fn(&Active) -> Fate,
    spare: u32,
) -> Vec<(u32, u32)> {
    let mut gone: Vec<(u32, u32)> = Vec::new();
    a.retain(|e| {
        if e.stack != stack {
            return true;
        }
        let f = fate(e);
        if f == Fate::Abandon
            && e.seh.is_none()
            && e.obj != 0
            && e.obj != spare
            && !gone.iter().any(|&(o, _)| o == e.obj)
        {
            gone.push((e.obj, e.ti));
        }
        f == Fate::Keep
    });
    let left: &[Active] = a;
    gone.retain(|&(o, _)| !held(left, stack, o));
    gone
}

/// Vrai si une entrée de la pile `stack` tient l'objet C++ `obj`.
fn held(a: &[Active], stack: u32, obj: u32) -> bool {
    a.iter()
        .any(|e| e.stack == stack && e.obj == obj && e.seh.is_none())
}

/// Détruit les objets rendus par `sweep`, hors de tout emprunt de ACTIVE
/// (un destructeur x86 peut lui-même lever et rattraper).
fn release(gone: Vec<(u32, u32)>) {
    for (o, ti) in gone {
        destroy_object(o, ti);
        super::eptr::release_rethrown(o);
    }
}

/// TEB StackBase de la pile courante (change avec la fibre).
fn stack_now() -> u32 {
    let t = super::teb32_addr();
    if t == 0 {
        0
    } else {
        rd(t as u32 + 4)
    }
}

/// Cadres de la chaîne SEH courante (fs:[0]), du plus récent au plus ancien.
fn chain_now() -> Vec<u32> {
    let t = super::teb32_addr();
    let mut v = Vec::new();
    if t == 0 {
        return v;
    }
    let mut f = rd(t as u32);
    while f != 0 && f != u32::MAX && v.len() < 4096 {
        v.push(f);
        f = rd(f);
    }
    v
}

/// Objet C++ porté par l'enregistrement d'exception `rec`, sinon 0.
fn thrown_object(rec: u32) -> u32 {
    if rd(rec) == CXX_EXCEPTION && rd(rec + 16) >= 3 && (MAGIC..=MAGIC + 2).contains(&rd(rec + 20))
    {
        rd(rec + 24)
    } else {
        0
    }
}

static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

thread_local! {
    static ACTIVE: RefCell<Vec<Active>> = const { RefCell::new(Vec::new()) };
}

/// `_CxxThrowException(objet, ThrowInfo)` ; (0, 0) relance l'exception du
/// `catch` en cours.
pub extern "win64" fn cxx_throw_exception(obj: u32, ti: u32) {
    let (obj, ti) = if ti == 0 {
        match current() {
            Some((_, _, Some((code, flags, args)))) => {
                // Sur la pile du thread, donc sous 4 Go.
                let mut params = [0u32; 15];
                let n = args.len().min(15);
                params[..n].copy_from_slice(&args[..n]);
                seh::raise_exception(code, flags, n as u32, params.as_ptr() as usize as u32);
                return;
            }
            Some((obj, ti, None)) => (obj, ti),
            None => terminate(),
        }
    } else {
        (obj, ti)
    };
    // Sur la pile du thread, donc sous 4 Go.
    let params = [MAGIC, obj, ti];
    seh::raise_exception(CXX_EXCEPTION, 1, 3, params.as_ptr() as usize as u32);
}

/// `__CxxFrameHandler(rec, cadre, ctx, dc)` avec la FuncInfo dans eax,
/// reçue ici en cinquième argument par le petit code de `frame_handler_code`.
extern "win64" fn frame_handler(rec: u32, frame: u32, ctx: u32, _dc: u32, fi: u32) -> u32 {
    let Some(fi) = FuncInfo::read(fi) else {
        return 1;
    };
    let flags = rd(rec + 4);
    if flags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND) != 0 {
        // Règle 1b : les `catch` de ce cadre sont abandonnés, l'objet qui
        // se propage excepté. Pendant cet appel le cadre est en tête de la
        // chaîne (RtlUnwind ne l'en retire qu'après) ; une entrée plus haut
        // sur la pile et hors de la chaîne est périmée.
        let (stack, spare, chain) = (stack_now(), thrown_object(rec), chain_now());
        let gone = ACTIVE.with(|a| {
            let fate = |e: &Active| {
                if e.frame > frame {
                    Fate::Keep
                } else if chain.contains(&e.frame) {
                    Fate::Abandon
                } else {
                    Fate::Discard
                }
            };
            sweep(&mut a.borrow_mut(), stack, fate, spare)
        });
        // Les destructeurs du cadre d'abord (un local du bloc `catch` peut
        // encore désigner l'objet), l'objet ensuite, comme le chemin du
        // `catch`. Pendant ces destructeurs, une exception C++ qui se
        // propage compte pour `std::uncaught_exceptions` (#1747).
        {
            let _in_flight = crate::dlls::cxx_eh::InFlight::new(spare != 0);
            local_unwind(&fi, frame, -1);
        }
        release(gone);
        return 1;
    }
    if fi.try_count == 0 {
        return 1;
    }
    let code = rd(rec);
    let cxx =
        code == CXX_EXCEPTION && rd(rec + 16) >= 3 && (MAGIC..=MAGIC + 2).contains(&rd(rec + 20));
    let (obj, ti) = if cxx {
        (rd(rec + 24), rd(rec + 28))
    } else {
        (0, 0)
    };
    // Exception SEH : seul catch(...) la prend, et pas avec /EHs.
    let seh_catchable = !cxx && (fi.magic == MAGIC || fi.flags & FI_EHS == 0);
    if !cxx && !seh_catchable {
        return 1;
    }
    let seh_record = (!cxx).then(|| {
        let n = rd(rec + 16).min(15);
        (
            rd(rec),
            rd(rec + 4),
            (0..n).map(|i| rd(rec + 20 + i * 4)).collect(),
        )
    });
    let ebp = frame + 12;
    let level = state(frame);
    for i in 0..fi.try_count {
        let t = fi.try_map + i * 20;
        let (low, high) = (rdi(t), rdi(t + 4));
        if level < low || level > high {
            continue;
        }
        let count = rd(t + 12);
        let handlers = rd(t + 16);
        for j in 0..count {
            let p = handlers + j * 16;
            let h = Handler {
                adjectives: rd(p),
                type_desc: rd(p + 4),
                catch_obj: rdi(p + 8),
                code: rd(p + 12),
            };
            let all = h.type_desc == 0 || h.adjectives & HT_ALL != 0;
            let ct = if all {
                0
            } else if cxx {
                match find_catchable(ti, &h) {
                    Some(ct) => ct,
                    None => continue,
                }
            } else {
                continue;
            };
            crate::trace!("wow32 : catch C++ trouvé (cadre 0x{frame:x}, état {level})");
            if ct != 0 {
                copy_object(obj, ct, &h, ebp);
            }
            // Cadres posés au-dessus : déroulés et retirés de la chaîne.
            seh::rtl_unwind(frame, 0, rec, 0);
            {
                // Locaux du `try` rattrapé : l'exception n'est pas encore
                // rattrapée pendant leurs destructeurs (#1747).
                let _in_flight = crate::dlls::cxx_eh::InFlight::new(cxx);
                local_unwind(&fi, frame, low - 1);
            }
            wr(frame + 8, (low - 1) as u32);
            // Règle 1c : un `catch` de ce cadre que ce `try` ne contient pas
            // est abandonné ; une entrée hors de la chaîne SEH est périmée.
            let stack = stack_now();
            let chain = chain_now();
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let gone = ACTIVE.with(|a| {
                let mut a = a.borrow_mut();
                let fate = |e: &Active| {
                    if !chain.contains(&e.frame) {
                        Fate::Discard
                    } else if e.frame == frame && !nested_in(e, low, high) {
                        Fate::Abandon
                    } else {
                        Fate::Keep
                    }
                };
                let gone = sweep(&mut a, stack, fate, if cxx { obj } else { 0 });
                a.push(Active {
                    id,
                    stack,
                    frame,
                    obj,
                    ti,
                    seh: seh_record.clone(),
                    try_high: high,
                    catch_high: rdi(t + 8),
                });
                gone
            });
            release(gone);
            // Pile de reprise : celle que le cadre a enregistrée avant le
            // bloc `catch` (le code d'un `catch` peut y mettre la sienne,
            // pour un `try` écrit dans ce `catch`).
            let saved_esp = rd(frame - 4);
            let resume_at = seh::call_with_ebp(h.code, ebp);
            wr(frame - 4, saved_esp);
            // Règle 1a : ce `catch` est fini ; son objet est détruit sauf
            // si un `catch` englobant le tient encore (#1740).
            let still_held = ACTIVE.with(|a| {
                let mut a = a.borrow_mut();
                a.retain(|e| e.id != id);
                held(&a, stack, obj)
            });
            if cxx && !still_held {
                release(vec![(obj, ti)]);
            }
            let mut target = [0u8; seh::CONTEXT32_SIZE];
            let put = |buf: &mut [u8], off: usize, v: u32| {
                buf[off..off + 4].copy_from_slice(&v.to_le_bytes())
            };
            put(&mut target, seh::CTX_FLAGS, 0x0001_0007);
            put(&mut target, seh::CTX_EIP, resume_at);
            put(&mut target, seh::CTX_EBP, ebp);
            put(&mut target, seh::CTX_ESP, saved_esp);
            put(&mut target, seh::CTX_EBX, rd(ctx + seh::CTX_EBX as u32));
            put(&mut target, seh::CTX_ESI, rd(ctx + seh::CTX_ESI as u32));
            put(&mut target, seh::CTX_EDI, rd(ctx + seh::CTX_EDI as u32));
            put(&mut target, seh::CTX_EFLAGS, 0x202);
            seh::transfer(target.as_ptr() as usize as u32)
        }
    }
    1
}

/// Point d'entrée x86 de `__CxxFrameHandler` : pousse eax (FuncInfo)
/// comme cinquième argument et appelle `frame_handler` en cdecl.
pub fn frame_handler_code() -> usize {
    static CODE: OnceLock<usize> = OnceLock::new();
    *CODE.get_or_init(|| {
        let stub = super::native_stub(
            frame_handler as *const () as usize,
            "iiiii>i",
            "msvcrt!__CxxFrameHandler",
        ) as u32;
        let mut c = vec![0x50]; // push eax
        for _ in 0..4 {
            c.extend_from_slice(&[0xFF, 0x74, 0x24, 0x14]); // push [esp+20]
        }
        c.push(0xB9); // mov ecx, stub
        c.extend_from_slice(&stub.to_le_bytes());
        c.extend_from_slice(&[0xFF, 0xD1]); // call ecx
        c.extend_from_slice(&[0x83, 0xC4, 0x14]); // add esp, 20
        c.push(0xC3); // ret
        super::alloc_code(&c) as usize
    })
}

/// `std::terminate` : fin du programme, comme abort().
pub extern "win64" fn terminate() -> ! {
    eprintln!("winlux: exception C++ non rattrapée dans le programme 32 bits (terminate).");
    crate::dlls::kernel32::flush_and_exit(3)
}

/// `_XcptFilter(code, pointeurs)` : filtre du `main` de la CRT msvcrt, qui
/// passe la main au filtre de dernier recours.
pub extern "win64" fn xcpt_filter(_code: u32, pointers: u32) -> i32 {
    seh::unhandled_exception_filter(pointers)
}

/// `__setusermatherr` : gestionnaire des erreurs mathématiques, jamais appelé.
pub extern "win64" fn set_user_matherr(_f: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(stack: u32, frame: u32, obj: u32, try_high: i32, catch_high: i32) -> Active {
        Active {
            id: 0,
            stack,
            frame,
            obj,
            ti: 0x77,
            seh: None,
            try_high,
            catch_high,
        }
    }

    /// Règle 1c : un try imbriqué dans le bloc du catch le laisse courir,
    /// un try qui l'englobe l'abandonne.
    #[test]
    fn catch_imbrique_ou_abandonne() {
        let e = entry(1, 0x2000, 0x5000, 1, 4);
        assert!(nested_in(&e, 2, 3));
        assert!(!nested_in(&e, 0, 5));
        assert!(!nested_in(&e, 0, 1));
    }

    /// Règle 2 : un objet n'est rendu qu'une fois, jamais s'il se propage
    /// ou reste tenu ; une entrée périmée ou SEH ne rend rien ; la règle 4
    /// garde les entrées d'une autre fibre.
    #[test]
    fn balayage_rend_chaque_objet_une_fois() {
        let mut a = vec![
            entry(1, 0x3000, 0x9000, 1, 8), // cadre plus bas : gardée
            entry(1, 0x2000, 0x5000, 1, 8),
            entry(1, 0x2000, 0x5000, 3, 6), // throw; rattrapé dans le bloc
            entry(1, 0x2000, 0x6000, 1, 8), // objet qui se propage
            entry(1, 0x1000, 0x7000, 1, 8), // périmée
            entry(2, 0x2000, 0x5000, 1, 8), // autre fibre
        ];
        let mut seh = entry(1, 0x2000, 0, 1, 8);
        seh.seh = Some((0xC000_0005, 0, Vec::new()));
        a.push(seh);
        let gone = sweep(
            &mut a,
            1,
            |e| match e.frame {
                0x3000 => Fate::Keep,
                0x1000 => Fate::Discard,
                _ => Fate::Abandon,
            },
            0x6000,
        );
        assert_eq!(gone, vec![(0x5000, 0x77)]);
        assert_eq!(a.len(), 2);
        assert!(held(&a, 1, 0x9000));
        assert!(!held(&a, 1, 0x5000));
        assert!(held(&a, 2, 0x5000));
    }

    /// Règle 2 : l'objet d'une entrée abandonnée qu'une entrée restée
    /// tient encore n'est pas rendu.
    #[test]
    fn objet_tenu_par_une_entree_restee() {
        let mut a = vec![
            entry(1, 0x3000, 0x5000, 1, 8),
            entry(1, 0x2000, 0x5000, 1, 8),
        ];
        let gone = sweep(
            &mut a,
            1,
            |e| {
                if e.frame == 0x2000 {
                    Fate::Abandon
                } else {
                    Fate::Keep
                }
            },
            0,
        );
        assert!(gone.is_empty());
        assert_eq!(a.len(), 1);
    }
}
