//! Runtime de concurrence (ConcRT) de msvcr110 et msvcr120 pour les
//! programmes x86 (#1742) : ce que le vrai msvcp110 de Worms W.M.D en
//! importe pour ses mutex, variables de condition et `std::async`.
//!
//! En x64, la même surface vit dans notre concrt140 (`dlls/redist_dlls.rs`),
//! où le premier mot de l'objet pointe vers un état alloué. Ici l'état tient
//! **dans l'objet lui-même**, dans ses premiers mots de 32 bits : rien à
//! allouer ni à rendre, et les verrous dont le destructeur est en ligne
//! (`_NonReentrantPPLLock`, `_ReentrantPPLLock`) ne fuient pas.
//!
//! Inférence, dite : les objets font au moins la place utilisée ici
//! (`critical_section`, `_Condition_variable`, `event` : un mot ;
//! `_ReentrantPPLLock` : trois mots ; `_Scoped_lock`, `_SpinLock` : un
//! mot). concrt.h (public) leur donne des tampons internes bien plus grands.
//!
//! Méthodes thiscall (`this` dans ecx, l'appelé dépile ses arguments) :
//! un petit code x86 les passe à une fonction win64 `(this, a, b)`. Les
//! fonctions statiques et libres sont cdecl.

use super::{callback64, rd, wr};
use crate::dlls::msvcp140::{futex_wait, futex_wake};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// `COOPERATIVE_WAIT_TIMEOUT` (concrt.h) : délai d'`event::wait` expiré.
const COOPERATIVE_WAIT_TIMEOUT: u32 = u32::MAX;
/// `COOPERATIVE_TIMEOUT_INFINITE` (concrt.h).
const INFINITE: u32 = u32::MAX;

fn word<'a>(addr: u32) -> &'a AtomicU32 {
    unsafe { &*(addr as usize as *const AtomicU32) }
}

fn deadline(ms: u32) -> Option<Instant> {
    (ms != INFINITE).then(|| Instant::now() + Duration::from_millis(ms as u64))
}

// ---------- Verrou à futex : 0 libre, 1 pris, 2 pris avec attente ----------

fn lock_until(w: &AtomicU32, until: Option<Instant>) -> bool {
    if w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
        .is_ok()
    {
        return true;
    }
    loop {
        if w.swap(2, Ordering::Acquire) == 0 {
            return true;
        }
        let left = match until {
            Some(d) => match d.checked_duration_since(Instant::now()) {
                Some(l) if !l.is_zero() => Some(l),
                _ => return false,
            },
            None => None,
        };
        unsafe { futex_wait(w, 2, left) };
    }
}

fn unlock(w: &AtomicU32) {
    if w.swap(0, Ordering::Release) == 2 {
        unsafe { futex_wake(w, 1) };
    }
}

// ---------- critical_section ----------

extern "win64" fn cs_ctor(this: u64, _: u64, _: u64) -> u64 {
    wr(this as u32, 0);
    this as u32 as u64
}
extern "win64" fn nothing(_: u64, _: u64, _: u64) -> u64 {
    0
}
extern "win64" fn cs_lock(this: u64, _: u64, _: u64) -> u64 {
    lock_until(word(this as u32), None);
    0
}
extern "win64" fn cs_try_lock(this: u64, _: u64, _: u64) -> u64 {
    word(this as u32)
        .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
        .is_ok() as u64
}
extern "win64" fn cs_try_lock_for(this: u64, ms: u64, _: u64) -> u64 {
    lock_until(word(this as u32), deadline(ms as u32)) as u64
}
extern "win64" fn cs_unlock(this: u64, _: u64, _: u64) -> u64 {
    unlock(word(this as u32));
    0
}

// ---------- details::_Condition_variable : compteur de signaux ----------

/// Attend un signal, la section `cs` relâchée pendant l'attente et reprise
/// avant de rendre ; faux si le délai a expiré sans signal.
fn cv_wait_until(this: u32, cs: u32, ms: u32) -> bool {
    let seq = word(this);
    let seen = seq.load(Ordering::Acquire);
    unlock(word(cs));
    let timeout = (ms != INFINITE).then(|| Duration::from_millis(ms as u64));
    let signaled = unsafe { futex_wait(seq, seen, timeout) };
    lock_until(word(cs), None);
    signaled || seq.load(Ordering::Acquire) != seen
}
extern "win64" fn cv_wait(this: u64, cs: u64, _: u64) -> u64 {
    cv_wait_until(this as u32, cs as u32, INFINITE);
    0
}
extern "win64" fn cv_wait_for(this: u64, cs: u64, ms: u64) -> u64 {
    cv_wait_until(this as u32, cs as u32, ms as u32) as u64
}
fn cv_notify(this: u32, n: i32) {
    let seq = word(this);
    seq.fetch_add(1, Ordering::Release);
    unsafe { futex_wake(seq, n) };
}
extern "win64" fn cv_notify_one(this: u64, _: u64, _: u64) -> u64 {
    cv_notify(this as u32, 1);
    0
}
extern "win64" fn cv_notify_all(this: u64, _: u64, _: u64) -> u64 {
    cv_notify(this as u32, i32::MAX);
    0
}

// ---------- event : à réarmement manuel, 0 baissé, 1 levé ----------

extern "win64" fn event_set(this: u64, _: u64, _: u64) -> u64 {
    let w = word(this as u32);
    w.store(1, Ordering::Release);
    unsafe { futex_wake(w, i32::MAX) };
    0
}
extern "win64" fn event_reset(this: u64, _: u64, _: u64) -> u64 {
    word(this as u32).store(0, Ordering::Release);
    0
}
/// `event::wait(timeout)` : 0 si l'événement est levé, sinon
/// `COOPERATIVE_WAIT_TIMEOUT` une fois le délai passé.
extern "win64" fn event_wait(this: u64, ms: u64, _: u64) -> u64 {
    let w = word(this as u32);
    let until = deadline(ms as u32);
    loop {
        if w.load(Ordering::Acquire) != 0 {
            return 0;
        }
        let left = match until {
            Some(d) => match d.checked_duration_since(Instant::now()) {
                Some(l) if !l.is_zero() => Some(l),
                _ => return COOPERATIVE_WAIT_TIMEOUT as u64,
            },
            None => None,
        };
        unsafe { futex_wait(w, 0, left) };
    }
}

// ---------- details::_ReentrantPPLLock : verrou, propriétaire, profondeur ----------

fn tid() -> u32 {
    crate::dlls::kernel32::get_current_thread_id()
}

extern "win64" fn rlock_ctor(this: u64, _: u64, _: u64) -> u64 {
    let t = this as u32;
    wr(t, 0);
    wr(t + 4, 0);
    wr(t + 8, 0);
    t as u64
}
fn rlock_acquire(lock: u32) {
    let me = tid();
    if word(lock + 4).load(Ordering::Acquire) == me {
        word(lock + 8).fetch_add(1, Ordering::Relaxed);
        return;
    }
    lock_until(word(lock), None);
    word(lock + 4).store(me, Ordering::Release);
    word(lock + 8).store(1, Ordering::Relaxed);
}
fn rlock_release(lock: u32) {
    if word(lock + 8).fetch_sub(1, Ordering::Relaxed) == 1 {
        word(lock + 4).store(0, Ordering::Release);
        unlock(word(lock));
    }
}

// ---------- _Scoped_lock (retient le verrou dans son premier mot) ----------

extern "win64" fn nr_scoped_ctor(this: u64, lock: u64, _: u64) -> u64 {
    wr(this as u32, lock as u32);
    lock_until(word(lock as u32), None);
    this as u32 as u64
}
extern "win64" fn nr_scoped_dtor(this: u64, _: u64, _: u64) -> u64 {
    unlock(word(rd(this as u32)));
    0
}
extern "win64" fn r_scoped_ctor(this: u64, lock: u64, _: u64) -> u64 {
    wr(this as u32, lock as u32);
    rlock_acquire(lock as u32);
    this as u32 as u64
}
extern "win64" fn r_scoped_dtor(this: u64, _: u64, _: u64) -> u64 {
    rlock_release(rd(this as u32));
    0
}

// ---------- details::_SpinLock(volatile long& flag) ----------

extern "win64" fn spin_ctor(this: u64, flag: u64, _: u64) -> u64 {
    wr(this as u32, flag as u32);
    let f = word(flag as u32);
    while f
        .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        std::thread::yield_now();
    }
    this as u32 as u64
}
extern "win64" fn spin_dtor(this: u64, _: u64, _: u64) -> u64 {
    word(rd(this as u32)).store(0, Ordering::Release);
    0
}
/// `_SpinWait<1>::_SpinOnce` : cède le processeur et dit de continuer ;
/// l'appelant reteste sa condition à chaque tour.
extern "win64" fn spin_once(_: u64, _: u64, _: u64) -> u64 {
    std::thread::yield_now();
    1
}

// ---------- Fonctions statiques et libres (cdecl) ----------

extern "win64" fn conc_alloc(size: u32) -> u32 {
    super::malloc32(size as usize)
}
extern "win64" fn conc_free(p: u32) {
    super::free32(p);
}
/// `details::Log2(n)` : rang du bit de poids fort (0 pour 0 et 1).
extern "win64" fn log2(n: u32) -> u32 {
    if n == 0 {
        0
    } else {
        31 - n.leading_zeros()
    }
}
extern "win64" fn yield_now() {
    std::thread::yield_now();
}
extern "win64" fn virtual_processors() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}
/// `CurrentScheduler::ScheduleTask(proc, data)` : `proc(data)` s'exécute
/// sur un nouveau thread. Inférence, dite : la vraie ConcRT le range dans
/// sa réserve de threads ; un thread par tâche donne le même résultat
/// observable (exécution asynchrone, une fois).
extern "win64" fn schedule_task(proc: u32, data: u32) {
    if proc == 0 {
        return;
    }
    let start = callback64(proc);
    let h = unsafe {
        crate::dlls::kernel32::create_thread(0, 0, start, data as usize, 0, std::ptr::null_mut())
    };
    if h != 0 {
        crate::dlls::kernel32::close_handle(h);
    }
}
/// Aucune collection de tâches n'est annulée par Winlux.
extern "win64" fn not_canceling() -> u32 {
    0
}
/// Traces ETW des agents : pas de session de trace sous Winlux.
extern "win64" fn trace_agents(_: u32) {}

/// Fonctions cdecl servies, avec leur signature de passerelle.
pub fn override_for(func: &str) -> Option<(usize, &'static str)> {
    Some(match func {
        "?Alloc@Concurrency@@YAPAXI@Z" => (conc_alloc as *const () as usize, "i>i"),
        "?Free@Concurrency@@YAXPAX@Z" => (conc_free as *const () as usize, "i>v"),
        "?Log2@details@Concurrency@@YAKI@Z" => (log2 as *const () as usize, "i>i"),
        "?_Yield@_Context@details@Concurrency@@SAXXZ"
        | "?_UnderlyingYield@details@Concurrency@@YAXXZ" => (yield_now as *const () as usize, ">v"),
        "?GetNumberOfVirtualProcessors@CurrentScheduler@Concurrency@@SAIXZ" => {
            (virtual_processors as *const () as usize, ">i")
        }
        "?ScheduleTask@CurrentScheduler@Concurrency@@SAXP6AXPAX@Z0@Z"
        | "?_ScheduleTask@_CurrentScheduler@details@Concurrency@@SAXP6AXPAX@Z0@Z" => {
            (schedule_task as *const () as usize, "ii>v")
        }
        "?IsCurrentTaskCollectionCanceling@Context@Concurrency@@SA_NXZ" => {
            (not_canceling as *const () as usize, ">i")
        }
        "?_Trace_agents@Concurrency@@YAXW4Agents_EventType@1@_JZZ" => {
            (trace_agents as *const () as usize, "i>v")
        }
        _ => return None,
    })
}

type Method = extern "win64" fn(u64, u64, u64) -> u64;

/// Méthodes thiscall : (nom, fonction, nombre d'arguments sur la pile).
const METHODS: [(&str, Method, u8); 25] = [
    ("??0critical_section@Concurrency@@QAE@XZ", cs_ctor, 0),
    ("??1critical_section@Concurrency@@QAE@XZ", nothing, 0),
    ("?lock@critical_section@Concurrency@@QAEXXZ", cs_lock, 0),
    (
        "?try_lock@critical_section@Concurrency@@QAE_NXZ",
        cs_try_lock,
        0,
    ),
    (
        "?try_lock_for@critical_section@Concurrency@@QAE_NI@Z",
        cs_try_lock_for,
        1,
    ),
    ("?unlock@critical_section@Concurrency@@QAEXXZ", cs_unlock, 0),
    (
        "??0_Condition_variable@details@Concurrency@@QAE@XZ",
        cs_ctor,
        0,
    ),
    (
        "??1_Condition_variable@details@Concurrency@@QAE@XZ",
        nothing,
        0,
    ),
    (
        "?wait@_Condition_variable@details@Concurrency@@QAEXAAVcritical_section@3@@Z",
        cv_wait,
        1,
    ),
    (
        "?wait_for@_Condition_variable@details@Concurrency@@QAE_NAAVcritical_section@3@I@Z",
        cv_wait_for,
        2,
    ),
    (
        "?notify_one@_Condition_variable@details@Concurrency@@QAEXXZ",
        cv_notify_one,
        0,
    ),
    (
        "?notify_all@_Condition_variable@details@Concurrency@@QAEXXZ",
        cv_notify_all,
        0,
    ),
    ("??0event@Concurrency@@QAE@XZ", cs_ctor, 0),
    ("??1event@Concurrency@@QAE@XZ", nothing, 0),
    ("?set@event@Concurrency@@QAEXXZ", event_set, 0),
    ("?reset@event@Concurrency@@QAEXXZ", event_reset, 0),
    ("?wait@event@Concurrency@@QAEII@Z", event_wait, 1),
    (
        "??0_NonReentrantPPLLock@details@Concurrency@@QAE@XZ",
        cs_ctor,
        0,
    ),
    (
        "??0_Scoped_lock@_NonReentrantPPLLock@details@Concurrency@@QAE@AAV123@@Z",
        nr_scoped_ctor,
        1,
    ),
    (
        "??1_Scoped_lock@_NonReentrantPPLLock@details@Concurrency@@QAE@XZ",
        nr_scoped_dtor,
        0,
    ),
    (
        "??0_ReentrantPPLLock@details@Concurrency@@QAE@XZ",
        rlock_ctor,
        0,
    ),
    (
        "??0_Scoped_lock@_ReentrantPPLLock@details@Concurrency@@QAE@AAV123@@Z",
        r_scoped_ctor,
        1,
    ),
    (
        "??1_Scoped_lock@_ReentrantPPLLock@details@Concurrency@@QAE@XZ",
        r_scoped_dtor,
        0,
    ),
    ("??0_SpinLock@details@Concurrency@@QAE@ACJ@Z", spin_ctor, 1),
    ("??1_SpinLock@details@Concurrency@@QAE@XZ", spin_dtor, 0),
];

/// `_SpinWait<1>::_SpinOnce` à part : c'est la seule méthode de
/// `_SpinWait` servie, l'objet n'est pas lu.
const SPIN_ONCE: &str = "?_SpinOnce@?$_SpinWait@$00@details@Concurrency@@QAE_NXZ";

/// Code x86 thiscall à `args` arguments (0 à 2) : les arguments manquants
/// valent 0, puis `push ecx`, appel de la passerelle cdecl « iii>i »,
/// `add esp, 12 ; ret 4*args`.
fn thiscall_code(target: Method, args: u8, label: &str) -> usize {
    let native = super::native_stub(target as *const () as usize, "iii>i", label) as u32;
    let mut c = Vec::new();
    for _ in args..2 {
        c.extend_from_slice(&[0x6A, 0x00]); // push 0
    }
    for _ in 0..args {
        c.extend_from_slice(&[0xFF, 0x74, 0x24, 0x08]); // push [esp+8]
    }
    c.push(0x51); // push ecx
    c.push(0xB8); // mov eax, passerelle
    c.extend_from_slice(&native.to_le_bytes());
    c.extend_from_slice(&[0xFF, 0xD0, 0x83, 0xC4, 0x0C]); // call eax ; add esp, 12
    if args == 0 {
        c.push(0xC3);
    } else {
        c.extend_from_slice(&[0xC2, 4 * args, 0x00]);
    }
    super::alloc_code(&c) as usize
}

/// Code x86 d'une méthode thiscall servie (une passerelle par nom).
pub fn code_for(crt: bool, func: &str) -> Option<usize> {
    if !crt {
        return None;
    }
    static CODES: OnceLock<Vec<usize>> = OnceLock::new();
    let codes = CODES.get_or_init(|| {
        let mut v: Vec<usize> = METHODS
            .iter()
            .map(|(n, f, a)| thiscall_code(*f, *a, n))
            .collect();
        v.push(thiscall_code(spin_once, 0, SPIN_ONCE));
        v
    });
    if func == SPIN_ONCE {
        return codes.last().copied();
    }
    let i = METHODS.iter().position(|(n, _, _)| *n == func)?;
    codes.get(i).copied()
}

/// Tous les noms servis, pour `x86_only_candidates`.
pub fn names() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = METHODS.iter().map(|(n, _, _)| *n).collect();
    v.push(SPIN_ONCE);
    v.extend([
        "?Alloc@Concurrency@@YAPAXI@Z",
        "?Free@Concurrency@@YAXPAX@Z",
        "?Log2@details@Concurrency@@YAKI@Z",
        "?_Yield@_Context@details@Concurrency@@SAXXZ",
        "?_UnderlyingYield@details@Concurrency@@YAXXZ",
        "?GetNumberOfVirtualProcessors@CurrentScheduler@Concurrency@@SAIXZ",
        "?ScheduleTask@CurrentScheduler@Concurrency@@SAXP6AXPAX@Z0@Z",
        "?_ScheduleTask@_CurrentScheduler@details@Concurrency@@SAXP6AXPAX@Z0@Z",
        "?IsCurrentTaskCollectionCanceling@Context@Concurrency@@SA_NXZ",
        "?_Trace_agents@Concurrency@@YAXW4Agents_EventType@1@_JZZ",
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn low(words: usize) -> u32 {
        super::super::alloc_low(words * 4, false) as u32
    }

    /// critical_section et _Condition_variable : verrou, essai, délai,
    /// attente d'un signal donné par un autre thread.
    #[test]
    fn section_critique_et_condition_x86() {
        let (cs, cv) = (low(1), low(1));
        cs_ctor(cs as u64, 0, 0);
        cs_ctor(cv as u64, 0, 0);
        cs_lock(cs as u64, 0, 0);
        assert_eq!(cs_try_lock(cs as u64, 0, 0), 0);
        assert_eq!(cs_try_lock_for(cs as u64, 10, 0), 0);
        // Attente bornée sans signal : faux, et la section est reprise.
        assert_eq!(cv_wait_for(cv as u64, cs as u64, 20), 0);
        assert_eq!(cs_try_lock(cs as u64, 0, 0), 0);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            cs_lock(cs as u64, 0, 0);
            cv_notify_one(cv as u64, 0, 0);
            cs_unlock(cs as u64, 0, 0);
        });
        assert_eq!(cv_wait_for(cv as u64, cs as u64, 5000), 1);
        cs_unlock(cs as u64, 0, 0);
        t.join().unwrap();
        assert_eq!(cs_try_lock(cs as u64, 0, 0), 1);
        cs_unlock(cs as u64, 0, 0);
    }

    /// event : délai expiré puis levée par un autre thread ; réarmement.
    #[test]
    fn evenement_x86() {
        let e = low(1);
        cs_ctor(e as u64, 0, 0);
        assert_eq!(event_wait(e as u64, 10, 0), COOPERATIVE_WAIT_TIMEOUT as u64);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            event_set(e as u64, 0, 0);
        });
        assert_eq!(event_wait(e as u64, INFINITE as u64, 0), 0);
        t.join().unwrap();
        assert_eq!(event_wait(e as u64, 0, 0), 0);
        event_reset(e as u64, 0, 0);
        assert_eq!(event_wait(e as u64, 0, 0), COOPERATIVE_WAIT_TIMEOUT as u64);
    }

    /// Verrous PPL par _Scoped_lock (réentrant : deux fois dans le même
    /// thread), _SpinLock, Log2 et tous les noms servis.
    #[test]
    fn verrous_ppl_et_noms_x86() {
        let (r, s1, s2, nr, s3, flag, sp) =
            (low(3), low(1), low(1), low(1), low(1), low(1), low(1));
        rlock_ctor(r as u64, 0, 0);
        r_scoped_ctor(s1 as u64, r as u64, 0);
        r_scoped_ctor(s2 as u64, r as u64, 0);
        assert_eq!(rd(r + 8), 2);
        r_scoped_dtor(s2 as u64, 0, 0);
        r_scoped_dtor(s1 as u64, 0, 0);
        assert_eq!((rd(r), rd(r + 4), rd(r + 8)), (0, 0, 0));
        cs_ctor(nr as u64, 0, 0);
        nr_scoped_ctor(s3 as u64, nr as u64, 0);
        assert_eq!(cs_try_lock(nr as u64, 0, 0), 0);
        nr_scoped_dtor(s3 as u64, 0, 0);
        assert_eq!(rd(nr), 0);
        wr(flag, 0);
        spin_ctor(sp as u64, flag as u64, 0);
        assert_eq!(rd(flag), 1);
        spin_dtor(sp as u64, 0, 0);
        assert_eq!(rd(flag), 0);
        assert_eq!((log2(0), log2(1), log2(2), log2(1000)), (0, 0, 1, 9));
        for n in names() {
            assert!(
                code_for(true, n).is_some() || override_for(n).is_some(),
                "{n}"
            );
        }
    }
}
