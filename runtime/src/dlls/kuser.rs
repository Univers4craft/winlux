//! KUSER_SHARED_DATA (0x7FFE0000) : la page que Windows projette en lecture
//! seule dans chaque processus et que des programmes lisent directement,
//! sans appel d'API. Le runtime Go, par exemple, prend son horloge
//! monotone dans InterruptTime (0x7FFE0008) et son heure dans SystemTime
//! (0x7FFE0014) : une page nulle le fait s'arrêter au démarrage sur
//! « nanotime returning zero » (#418).
//!
//! Disposition : structure KUSER_SHARED_DATA de l'en-tête public ntddk.h
//! du WDK (ses vérifications de position fixent les décalages ci-dessous).
//!
//! La page vient d'un memfd projeté deux fois : en lecture seule à
//! 0x7FFE0000 pour le programme, en écriture ailleurs pour le fil qui tient
//! les horloges à jour, comme le noyau de Windows à chaque interruption
//! d'horloge.

use std::sync::atomic::{fence, AtomicU32, Ordering};

pub const ADRESSE: usize = 0x7FFE_0000;
const PAGE: usize = 0x1000;

const TICK_COUNT_LOW_DEPRECATED: usize = 0x000;
const TICK_COUNT_MULTIPLIER: usize = 0x004;
const INTERRUPT_TIME: usize = 0x008;
const SYSTEM_TIME: usize = 0x014;
const TIME_ZONE_BIAS: usize = 0x020;
const IMAGE_NUMBER_LOW: usize = 0x02C;
const IMAGE_NUMBER_HIGH: usize = 0x02E;
const NT_SYSTEM_ROOT: usize = 0x030;
const TIME_ZONE_ID: usize = 0x240;
const NT_BUILD_NUMBER: usize = 0x260;
const NT_PRODUCT_TYPE: usize = 0x264;
const PRODUCT_TYPE_IS_VALID: usize = 0x268;
const NATIVE_PROCESSOR_ARCHITECTURE: usize = 0x26A;
const NT_MAJOR_VERSION: usize = 0x26C;
const NT_MINOR_VERSION: usize = 0x270;
const PROCESSOR_FEATURES: usize = 0x274;
const NUMBER_OF_PHYSICAL_PAGES: usize = 0x2E8;
pub const SYSTEM_CALL: usize = 0x308;
const TICK_COUNT: usize = 0x320;

/// GetTickCount = (TickCount × TickCountMultiplier) >> 24 : 15,625 ms par
/// tic, la période d'horloge par défaut.
const MULTIPLICATEUR: u32 = 0x0FA0_0000;
const TIC_100NS: u64 = 156_250;
/// 1601-01-01 → 1970-01-01, en centaines de nanosecondes.
const EPOQUE_1601: u64 = 116_444_736_000_000_000;

fn horloge_100ns(id: libc::clockid_t) -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe { libc::clock_gettime(id, &mut ts) };
    ts.tv_sec as u64 * 10_000_000 + ts.tv_nsec as u64 / 100
}

/// Écart UTC − heure locale en centaines de nanosecondes (positif à l'ouest)
/// et TimeZoneId (1 heure normale, 2 heure d'été).
fn fuseau() -> (i64, u32) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return (0, 0);
        }
        (
            -(tm.tm_gmtoff * 10_000_000),
            if tm.tm_isdst > 0 { 2 } else { 1 },
        )
    }
}

/// Écrit un KSYSTEM_TIME comme le noyau : High2Time, puis LowPart, puis
/// High1Time. Le lecteur lit High1Time, LowPart, High2Time et recommence
/// tant que les deux moitiés hautes diffèrent.
///
/// # Safety
/// `p` désigne 12 octets écrivables, alignés sur 4.
unsafe fn ecrit_temps(p: *mut u8, v: u64) {
    let (bas, haut) = (v as u32, (v >> 32) as u32);
    std::ptr::write_volatile(p.add(8) as *mut u32, haut);
    fence(Ordering::Release);
    std::ptr::write_volatile(p as *mut u32, bas);
    fence(Ordering::Release);
    std::ptr::write_volatile(p.add(4) as *mut u32, haut);
}

/// Lit un KSYSTEM_TIME comme un programme Windows.
///
/// # Safety
/// `p` désigne 12 octets lisibles, alignés sur 4.
#[cfg(test)]
pub unsafe fn lit_temps(p: *const u8) -> u64 {
    loop {
        let haut1 = std::ptr::read_volatile(p.add(4) as *const u32);
        fence(Ordering::Acquire);
        let bas = std::ptr::read_volatile(p as *const u32);
        fence(Ordering::Acquire);
        let haut2 = std::ptr::read_volatile(p.add(8) as *const u32);
        if haut1 == haut2 {
            return (haut1 as u64) << 32 | bas as u64;
        }
    }
}

/// Met à jour les horloges de la page : InterruptTime (depuis le démarrage,
/// veille comprise, comme GetTickCount), SystemTime, tics et fuseau.
///
/// # Safety
/// `page` désigne une page écrivable de 4 Kio.
pub unsafe fn met_a_jour(page: *mut u8) {
    let depuis_demarrage = horloge_100ns(libc::CLOCK_BOOTTIME);
    let maintenant = horloge_100ns(libc::CLOCK_REALTIME) + EPOQUE_1601;
    let tics = depuis_demarrage / TIC_100NS;
    ecrit_temps(page.add(INTERRUPT_TIME), depuis_demarrage);
    ecrit_temps(page.add(SYSTEM_TIME), maintenant);
    ecrit_temps(page.add(TICK_COUNT), tics);
    std::ptr::write_volatile(page.add(TICK_COUNT_LOW_DEPRECATED) as *mut u32, tics as u32);
}

/// Champs fixes : version, architecture, dossier système, fonctions du
/// processeur, mémoire, et SystemCall = 1 pour les relais de ntdll.
///
/// # Safety
/// `page` désigne une page écrivable de 4 Kio, nulle.
pub unsafe fn remplit(page: *mut u8) {
    let w32 = |o: usize, v: u32| (page.add(o) as *mut u32).write_unaligned(v);
    let w16 = |o: usize, v: u16| (page.add(o) as *mut u16).write_unaligned(v);
    w32(TICK_COUNT_MULTIPLIER, MULTIPLICATEUR);
    w16(IMAGE_NUMBER_LOW, 0x8664);
    w16(IMAGE_NUMBER_HIGH, 0x8664);
    for (i, c) in "C:\\Windows".encode_utf16().enumerate() {
        w16(NT_SYSTEM_ROOT + 2 * i, c);
    }
    // Version, architecture, fonctions du processeur et mémoire : les
    // mêmes valeurs que GetVersion, GetNativeSystemInfo,
    // IsProcessorFeaturePresent et GlobalMemoryStatusEx.
    let version = super::kernel32::get_version();
    w32(NT_BUILD_NUMBER, version >> 16);
    w32(NT_PRODUCT_TYPE, 1); // NtProductWinNt : poste de travail
    *page.add(PRODUCT_TYPE_IS_VALID) = 1;
    w16(NATIVE_PROCESSOR_ARCHITECTURE, 9); // PROCESSOR_ARCHITECTURE_AMD64
    w32(NT_MAJOR_VERSION, version & 0xff);
    w32(NT_MINOR_VERSION, (version >> 8) & 0xff);
    for i in 0..64 {
        *page.add(PROCESSOR_FEATURES + i) =
            (super::kernel32_misc::is_processor_feature_present(i as u32) != 0) as u8;
    }
    let pages = super::kernel32_ext::meminfo().0 / PAGE as u64;
    w32(NUMBER_OF_PHYSICAL_PAGES, pages.min(u32::MAX as u64) as u32);
    w32(SYSTEM_CALL, 1);
    met_a_jour_fuseau(page);
    met_a_jour(page);
}

/// TimeZoneBias et TimeZoneId (le passage à l'heure d'été les change).
///
/// # Safety
/// `page` désigne une page écrivable de 4 Kio.
unsafe fn met_a_jour_fuseau(page: *mut u8) {
    let (ecart, id) = fuseau();
    ecrit_temps(page.add(TIME_ZONE_BIAS), ecart as u64);
    (page.add(TIME_ZONE_ID) as *mut u32).write_unaligned(id);
}

/// Résolutions demandées par timeBeginPeriod, par milliseconde (1 à 15).
static DEMANDES: [AtomicU32; 16] = [const { AtomicU32::new(0) }; 16];

/// timeBeginPeriod(ms) (`plus`) ou timeEndPeriod(ms) : comme sous Windows,
/// la plus fine des résolutions demandées règle le rythme des horloges de
/// la page.
pub fn demande_resolution(ms: u32, plus: bool) {
    if let Some(c) = DEMANDES.get(ms as usize).filter(|_| ms > 0) {
        if plus {
            c.fetch_add(1, Ordering::Relaxed);
        } else {
            let _ = c.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
        }
    }
}

/// Période du fil de mise à jour, en microsecondes : 15,625 ms, la période
/// d'horloge par défaut de Windows (64 réveils par seconde au repos), ou la
/// plus fine résolution demandée par timeBeginPeriod. `WINLUX_KUSER_PERIODE_US`
/// impose une période (bornée de 500 µs à 15,625 ms).
fn periode_us() -> u64 {
    if let Some(p) = std::env::var("WINLUX_KUSER_PERIODE_US")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        return p.clamp(500, PERIODE_DEFAUT_US);
    }
    (1..16)
        .find(|&ms| DEMANDES[ms].load(Ordering::Relaxed) > 0)
        .map_or(PERIODE_DEFAUT_US, |ms| ms as u64 * 1000)
}

const PERIODE_DEFAUT_US: u64 = 15_625;

/// Projette la page à 0x7FFE0000, remplie, et lance le fil qui tient ses
/// horloges à jour. Rend faux si l'adresse est déjà prise ou refusée.
pub fn installe() -> bool {
    unsafe {
        let fd = libc::memfd_create(c"winlux-kuser".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 || libc::ftruncate(fd, PAGE as libc::off_t) != 0 {
            if fd >= 0 {
                libc::close(fd);
            }
            return installe_sans_alias();
        }
        let ecriture = libc::mmap(
            std::ptr::null_mut(),
            PAGE,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED,
            fd,
            0,
        );
        if ecriture == libc::MAP_FAILED {
            libc::close(fd);
            return installe_sans_alias();
        }
        remplit(ecriture as *mut u8);
        let lecture = libc::mmap(
            ADRESSE as *mut libc::c_void,
            PAGE,
            libc::PROT_READ,
            libc::MAP_SHARED | libc::MAP_FIXED_NOREPLACE,
            fd,
            0,
        );
        libc::close(fd);
        if lecture == libc::MAP_FAILED || lecture as usize != ADRESSE {
            if lecture != libc::MAP_FAILED {
                // Noyau ancien : l'adresse n'était qu'un indice.
                libc::munmap(lecture, PAGE);
            }
            libc::munmap(ecriture, PAGE);
            return false;
        }
        lance_le_fil(ecriture as usize);
        true
    }
}

/// Sans memfd : une seule projection, laissée écrivable pour le fil.
unsafe fn installe_sans_alias() -> bool {
    let p = libc::mmap(
        ADRESSE as *mut libc::c_void,
        PAGE,
        libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED_NOREPLACE,
        -1,
        0,
    );
    if p == libc::MAP_FAILED {
        return false;
    }
    if p as usize != ADRESSE {
        libc::munmap(p, PAGE);
        return false;
    }
    remplit(p as *mut u8);
    lance_le_fil(ADRESSE);
    true
}

fn lance_le_fil(page: usize) {
    let _ = std::thread::Builder::new()
        .name("winlux-kuser".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            let mut prochain = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut prochain) };
            let mut depuis_fuseau = 0u64;
            loop {
                let periode = periode_us();
                unsafe {
                    met_a_jour(page as *mut u8);
                    // Le fuseau change rarement : une fois par seconde.
                    depuis_fuseau += periode;
                    if depuis_fuseau >= 1_000_000 {
                        depuis_fuseau = 0;
                        met_a_jour_fuseau(page as *mut u8);
                    }
                }
                prochain.tv_nsec += (periode * 1000) as libc::c_long;
                while prochain.tv_nsec >= 1_000_000_000 {
                    prochain.tv_nsec -= 1_000_000_000;
                    prochain.tv_sec += 1;
                }
                unsafe {
                    libc::clock_nanosleep(
                        libc::CLOCK_MONOTONIC,
                        libc::TIMER_ABSTIME,
                        &prochain,
                        std::ptr::null_mut(),
                    );
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Page remplie hors de 0x7FFE0000 : champs fixes et horloges
    /// cohérentes avec GetTickCount et l'heure système.
    #[test]
    fn page_remplie_et_horloges_coherentes() {
        let mut page = vec![0u32; PAGE / 4];
        let p = page.as_mut_ptr() as *mut u8;
        unsafe {
            remplit(p);
            let interruption = lit_temps(p.add(INTERRUPT_TIME));
            assert_ne!(interruption, 0, "nanotime returning zero");
            let ms = super::super::kernel32::boot_millis();
            assert!((interruption / 10_000).abs_diff(ms) < 1000);
            let systeme = lit_temps(p.add(SYSTEM_TIME));
            let unix = (systeme - EPOQUE_1601) / 10_000_000;
            let maintenant = libc::time(std::ptr::null_mut()) as u64;
            assert!(unix.abs_diff(maintenant) <= 2);
            // GetTickCount tel que le calcule un programme depuis la page.
            let tics = lit_temps(p.add(TICK_COUNT));
            let tick_count = (tics as u128 * MULTIPLICATEUR as u128) >> 24;
            assert!((tick_count as u64).abs_diff(ms) < 100);
            assert_eq!(*(p.add(NT_MAJOR_VERSION) as *const u32), 10);
            assert_eq!(
                *(p.add(NT_BUILD_NUMBER) as *const u32),
                super::super::kernel32::get_version() >> 16
            );
            assert_eq!(*(p.add(NATIVE_PROCESSOR_ARCHITECTURE) as *const u16), 9);
            assert_eq!(*(p.add(SYSTEM_CALL) as *const u32), 1);
            assert_eq!(*p.add(PROCESSOR_FEATURES + 10), 1); // PF_XMMI64 (SSE2)
            let racine: Vec<u16> = (0..10)
                .map(|i| *(p.add(NT_SYSTEM_ROOT + 2 * i) as *const u16))
                .collect();
            assert_eq!(String::from_utf16_lossy(&racine), "C:\\Windows");
            assert_ne!(*(p.add(NUMBER_OF_PHYSICAL_PAGES) as *const u32), 0);
        }
    }

    /// Le fil fait avancer InterruptTime ; la vue du programme reste en
    /// lecture seule. Dans un processus à part : 0x7FFE0000 peut déjà être
    /// prise par un autre test.
    #[test]
    fn la_page_avance_et_reste_en_lecture_seule() {
        unsafe {
            let pid = libc::fork();
            if pid == 0 {
                let code = (|| {
                    if !installe() {
                        return 2;
                    }
                    let p = ADRESSE as *const u8;
                    let a = lit_temps(p.add(INTERRUPT_TIME));
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    let b = lit_temps(p.add(INTERRUPT_TIME));
                    // 100 ms, à 15,625 ms près.
                    if b.saturating_sub(a) < 600_000 {
                        return 3;
                    }
                    // Coût au repos : temps processeur du fil sur une seconde.
                    let cpu = || -> Option<u64> {
                        for t in std::fs::read_dir("/proc/self/task").ok()? {
                            let d = t.ok()?.path();
                            let comm = std::fs::read_to_string(d.join("comm")).ok()?;
                            if comm.trim() == "winlux-kuser" {
                                let stat = std::fs::read_to_string(d.join("schedstat")).ok()?;
                                return stat.split_whitespace().next()?.parse().ok();
                            }
                        }
                        None
                    };
                    let Some(avant) = cpu() else { return 5 };
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    let Some(apres) = cpu() else { return 5 };
                    // schedstat : nanosecondes passées sur le processeur.
                    eprintln!(
                        "fil winlux-kuser au repos : {} µs de processeur par seconde",
                        (apres - avant) / 1000
                    );
                    if apres - avant > 5_000_000 {
                        return 6;
                    }
                    // La vue du programme est en lecture seule (r--s).
                    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
                    let droits = maps
                        .lines()
                        .find(|l| l.starts_with("7ffe0000-"))
                        .and_then(|l| l.split_whitespace().nth(1).map(str::to_owned));
                    if droits.as_deref() != Some("r--s") {
                        return 4;
                    }
                    0
                })();
                libc::_exit(code);
            }
            let mut statut = 0;
            libc::waitpid(pid, &mut statut, 0);
            assert!(libc::WIFEXITED(statut), "statut {statut:#x}");
            assert_eq!(libc::WEXITSTATUS(statut), 0);
        }
    }
}
