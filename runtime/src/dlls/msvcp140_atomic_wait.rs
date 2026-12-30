//! msvcp140_atomic_wait.dll : attentes atomiques (std::atomic::wait /
//! notify_one / notify_all), pool de threads et attentes de <execution> du
//! runtime Visual C++ 2015-2022. DuckStation la charge à côté de
//! msvcp140.dll et était refusée au chargement (Forgejo #448).
//!
//! Prototypes : en-têtes publics du SDK Visual C++ (`__std_atomic_wait_*`,
//! `__std_*_threadpool_work`, `__std_execution_*`). Les attentes directes
//! (1, 2, 4 ou 8 octets) passent par notre WaitOnAddress ; les attentes
//! indirectes (objets plus grands, comparés par le rappel du programme)
//! par un compteur de génération et une variable de condition communs.
//! Le fuseau horaire (`__std_tzdb_*`) n'est pas servi : la vraie DLL, si le
//! programme la livre, passe avant (`prefers_real_file`).

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// `_Atomic_wait_no_timeout` et `_Atomic_wait_no_deadline` des en-têtes.
const NO_TIMEOUT: u32 = u32::MAX;
const NO_DEADLINE: u64 = u64::MAX;
const ERROR_TIMEOUT: u32 = 1460;

pub unsafe extern "win64" fn atomic_wait_direct(
    storage: usize,
    comparand: usize,
    size: usize,
    timeout: u32,
) -> i32 {
    super::kernel32_node::WaitOnAddress(storage, comparand, size, timeout)
}

pub unsafe extern "win64" fn atomic_notify_one_direct(storage: usize) {
    super::kernel32_node::WakeByAddressSingle(storage)
}

pub unsafe extern "win64" fn atomic_notify_all_direct(storage: usize) {
    super::kernel32_node::WakeByAddressAll(storage)
}

/// Rappel de comparaison des attentes indirectes : vrai tant que l'objet
/// vaut encore la valeur attendue.
type AreEqual = unsafe extern "win64" fn(usize, usize, usize, usize) -> u8;

fn indirect() -> &'static (Mutex<u64>, Condvar) {
    static I: std::sync::OnceLock<(Mutex<u64>, Condvar)> = std::sync::OnceLock::new();
    I.get_or_init(|| (Mutex::new(0), Condvar::new()))
}

pub unsafe extern "win64" fn atomic_wait_indirect(
    storage: usize,
    comparand: usize,
    size: usize,
    param: usize,
    are_equal: Option<AreEqual>,
    timeout: u32,
) -> i32 {
    let Some(are_equal) = are_equal else {
        crate::process::set_last_error(87);
        return 0;
    };
    let (lock, cv) = indirect();
    // La génération est lue avant la comparaison : une notification qui
    // arrive entre les deux réveille l'attente au lieu d'être perdue.
    let generation = *lock.lock().unwrap();
    if are_equal(storage, comparand, size, param) == 0 {
        return 1;
    }
    let g = lock.lock().unwrap();
    if timeout == NO_TIMEOUT {
        drop(cv.wait_while(g, |n| *n == generation).unwrap());
        return 1;
    }
    let (_g, r) = cv
        .wait_timeout_while(g, Duration::from_millis(timeout as u64), |n| {
            *n == generation
        })
        .unwrap();
    if r.timed_out() {
        crate::process::set_last_error(ERROR_TIMEOUT);
        return 0;
    }
    1
}

pub unsafe extern "win64" fn atomic_notify_indirect(_storage: usize) {
    let (lock, cv) = indirect();
    *lock.lock().unwrap() += 1;
    cv.notify_all();
}

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// Échéance d'une attente de `timeout` millisecondes (sans échéance pour
/// l'attente infinie).
pub extern "win64" fn atomic_wait_get_deadline(timeout: u64) -> u64 {
    if timeout == NO_DEADLINE {
        return NO_DEADLINE;
    }
    now_ms().saturating_add(timeout).min(NO_DEADLINE - 1)
}

/// Délai restant jusqu'à l'échéance, borné sous `_Atomic_wait_no_timeout`.
pub extern "win64" fn atomic_wait_get_remaining_timeout(deadline: u64) -> u32 {
    if deadline == NO_DEADLINE {
        return NO_TIMEOUT;
    }
    deadline
        .saturating_sub(now_ms())
        .min((NO_TIMEOUT - 1) as u64) as u32
}

/// `__std_atomic_set_api_level` : Winlux a WaitOnAddress
/// (`__has_wait_on_address`, 3), le plus haut niveau connu.
pub extern "win64" fn atomic_set_api_level(requested: u32) -> u32 {
    requested.min(3)
}

/// `__std_atomic_get_mutex` : un SRWLOCK par groupe d'adresses. Nos SRW
/// gardent leur état dans le mot : un mot nul est un verrou libre.
pub extern "win64" fn atomic_get_mutex(key: usize) -> usize {
    static LOCKS: [std::sync::atomic::AtomicUsize; 64] =
        [const { std::sync::atomic::AtomicUsize::new(0) }; 64];
    let i = (key >> 4) ^ (key >> 10);
    &LOCKS[i % 64] as *const _ as usize
}

type WorkCallback = unsafe extern "win64" fn(
    *mut super::threadpool::Instance,
    usize,
    *const super::threadpool::Work,
);

pub unsafe extern "win64" fn create_threadpool_work(
    callback: Option<WorkCallback>,
    context: usize,
    env: usize,
) -> *const super::threadpool::Work {
    super::threadpool::create_threadpool_work(callback, context, env)
}

pub unsafe extern "win64" fn submit_threadpool_work(work: *const super::threadpool::Work) {
    super::threadpool::submit_threadpool_work(work)
}

pub unsafe extern "win64" fn bulk_submit_threadpool_work(
    work: *const super::threadpool::Work,
    count: usize,
) {
    for _ in 0..count {
        super::threadpool::submit_threadpool_work(work);
    }
}

pub unsafe extern "win64" fn close_threadpool_work(work: *const super::threadpool::Work) {
    super::threadpool::close_threadpool_work(work)
}

pub unsafe extern "win64" fn wait_for_threadpool_work_callbacks(
    work: *const super::threadpool::Work,
    cancel: i32,
) {
    super::threadpool::wait_for_threadpool_work_callbacks(work, cancel)
}

/// `__std_execution_wait_on_uchar` : attend que l'octet change de `old`.
pub unsafe extern "win64" fn execution_wait_on_uchar(addr: usize, old: u8) {
    super::kernel32_node::WaitOnAddress(addr, &old as *const u8 as usize, 1, NO_TIMEOUT);
}

pub unsafe extern "win64" fn execution_wake_by_address_all(addr: usize) {
    super::kernel32_node::WakeByAddressAll(addr)
}

pub extern "win64" fn parallel_algorithms_hw_threads() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get()) as u32
}

pub fn exports() -> crate::dlls::Exports {
    crate::exports! {
        "__std_atomic_wait_direct" => fn atomic_wait_direct,
        "__std_atomic_notify_one_direct" => fn atomic_notify_one_direct,
        "__std_atomic_notify_all_direct" => fn atomic_notify_all_direct,
        "__std_atomic_wait_indirect" => fn atomic_wait_indirect,
        "__std_atomic_notify_one_indirect" => fn atomic_notify_indirect,
        "__std_atomic_notify_all_indirect" => fn atomic_notify_indirect,
        "__std_atomic_wait_get_deadline" => fn atomic_wait_get_deadline,
        "__std_atomic_wait_get_remaining_timeout" => fn atomic_wait_get_remaining_timeout,
        "__std_atomic_set_api_level" => fn atomic_set_api_level,
        "__std_atomic_get_mutex" => fn atomic_get_mutex,
        "__std_create_threadpool_work" => fn create_threadpool_work,
        "__std_submit_threadpool_work" => fn submit_threadpool_work,
        "__std_bulk_submit_threadpool_work" => fn bulk_submit_threadpool_work,
        "__std_close_threadpool_work" => fn close_threadpool_work,
        "__std_wait_for_threadpool_work_callbacks" => fn wait_for_threadpool_work_callbacks,
        "__std_execution_wait_on_uchar" => fn execution_wait_on_uchar,
        "__std_execution_wake_by_address_all" => fn execution_wake_by_address_all,
        "__std_parallel_algorithms_hw_threads" => fn parallel_algorithms_hw_threads,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    /// #448 : attente directe réveillée par notify_all, attente bornée qui
    /// expire, valeur déjà changée.
    #[test]
    fn attente_directe_et_notification() {
        let v = Arc::new(AtomicU32::new(0));
        let v2 = v.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            v2.store(1, Ordering::SeqCst);
            unsafe { atomic_notify_all_direct(v2.as_ptr() as usize) };
        });
        let zero = 0u32;
        unsafe {
            while v.load(Ordering::SeqCst) == 0 {
                atomic_wait_direct(
                    v.as_ptr() as usize,
                    &zero as *const u32 as usize,
                    4,
                    NO_TIMEOUT,
                );
            }
            t.join().unwrap();
            let un = 1u32;
            assert_eq!(
                atomic_wait_direct(v.as_ptr() as usize, &un as *const u32 as usize, 4, 20),
                0
            );
            assert_eq!(
                atomic_wait_direct(v.as_ptr() as usize, &zero as *const u32 as usize, 4, 20),
                1
            );
        }
    }

    unsafe extern "win64" fn egal(s: usize, c: usize, n: usize, _p: usize) -> u8 {
        u8::from(
            std::slice::from_raw_parts(s as *const u8, n)
                == std::slice::from_raw_parts(c as *const u8, n),
        )
    }

    #[test]
    fn attente_indirecte_et_echeances() {
        let mut obj = [0u8; 16];
        let cmp = [0u8; 16];
        unsafe {
            assert_eq!(
                atomic_wait_indirect(
                    obj.as_ptr() as usize,
                    cmp.as_ptr() as usize,
                    16,
                    0,
                    Some(egal),
                    20
                ),
                0
            );
            obj[15] = 1;
            assert_eq!(
                atomic_wait_indirect(
                    obj.as_ptr() as usize,
                    cmp.as_ptr() as usize,
                    16,
                    0,
                    Some(egal),
                    20
                ),
                1
            );
        }
        assert_eq!(atomic_wait_get_deadline(NO_DEADLINE), NO_DEADLINE);
        assert_eq!(atomic_wait_get_remaining_timeout(NO_DEADLINE), NO_TIMEOUT);
        let d = atomic_wait_get_deadline(60_000);
        assert!(atomic_wait_get_remaining_timeout(d) <= 60_000);
        assert_eq!(atomic_set_api_level(3), 3);
        assert_eq!(atomic_get_mutex(0x1000), atomic_get_mutex(0x1000));
        assert!(parallel_algorithms_hw_threads() >= 1);
        let h = crate::dlls::normalize("MSVCP140_ATOMIC_WAIT.dll");
        assert!(crate::dlls::lookup(&h, "__std_atomic_notify_all_direct").is_some());
    }
}
