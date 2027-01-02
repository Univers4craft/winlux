//! Image PE minimale pour une DLL intégrée (#851).
//!
//! Le HMODULE d'une DLL intégrée n'était qu'une page commençant par « MZ ».
//! Certains programmes ne passent pas par GetProcAddress mais lisent eux-mêmes
//! la table d'exports de l'image : le bac à sable de Chromium (claude.exe,
//! Electron) résout ainsi NtQueryInformationProcess et les autres fonctions de
//! ntdll. Sans en-têtes PE, tous ses pointeurs restaient nuls et le courtier
//! sautait à l'adresse 0 juste après avoir créé l'enfant.
//!
//! L'image construite ici a de vrais en-têtes DOS et PE32+, une section et un
//! répertoire d'exports trié. Chaque fonction exportée y a un relais de 16
//! octets (`jmp [rip+2]` vers la fonction Rust) : une RVA ne peut désigner
//! qu'une adresse de l'image. Les exports de données, hors du code de Winlux,
//! ne sont pas publiés dans cette table (GetProcAddress les rend toujours).
//!
//! Bac à sable de Chromium (#767) : avant de reprendre un enfant suspendu, le
//! courtier intercepte des fonctions Nt* de sa ntdll. Il vérifie que chacune
//! a la forme d'un relais d'appel système de Windows x64, recopie ce relais
//! dans l'enfant et écrit un saut par-dessus, à la même adresse que chez lui.
//! D'où deux règles :
//! - les images intégrées sont placées à des adresses fixes, identiques dans
//!   tous les processus, comme les DLL système de Windows ;
//! - les fonctions Nt* et Zw* de ntdll ont un relais au format Windows,
//!   variante « int 2e » : `mov r10, rcx ; mov eax, N ; test byte ptr
//!   [7FFE0308h], 1 ; jne ; syscall ; ret ; int 2Eh ; ret`. L'octet
//!   SharedUserData!SystemCall vaut 1, donc le relais exécute `int 2Eh` (et
//!   jamais `syscall`, qui irait au noyau Linux). Le `int 2Eh` lève une faute
//!   que [`redirect_service`] reprend : RIP passe à la fonction Rust du
//!   service N, sans toucher à la pile, comme un saut direct depuis
//!   l'appelant. La copie du relais faite par Chromium marche de même.

const PAGE: usize = 0x1000;
const STUB: usize = 32;

/// Région des images intégrées (sous le PEB fixe, `process::PEB_FIXED`) :
/// une case de `SLOT` octets par DLL intégrée, à son rang dans la liste,
/// donc la même adresse dans chaque processus quel que soit l'ordre dans
/// lequel les images sont construites à la demande (Gain #3050).
const IMAGES_FIXED: usize = 0x5FF0_0000_0000;
const GRANULARITY: usize = 0x10000;
const SLOT: usize = 0x40_0000;
const SLOTS: usize = 0x1000;
/// Image plus grande que sa case : à la suite des cases, dans l'ordre.
static NEXT_IMAGE: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(IMAGES_FIXED + SLOT * SLOTS);

/// KUSER_SHARED_DATA : adresse publique de la page partagée de Windows.
pub const SHARED_USER_DATA: usize = super::kuser::ADRESSE;
/// SharedUserData!SystemCall : 1 = les relais de ntdll passent par `int 2Eh`.
const SYSTEM_CALL: usize = super::kuser::SYSTEM_CALL;

/// Service N → fonction Rust de ntdll, rempli à la construction de ntdll.
static SERVICES: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();

/// Relais d'appel système de Windows x64 (variante « int 2e »), 32 octets.
fn service_stub(id: u32) -> [u8; STUB] {
    let mut s = [0u8; STUB];
    s[..4].copy_from_slice(&[0x4C, 0x8B, 0xD1, 0xB8]); // mov r10, rcx ; mov eax,
    s[4..8].copy_from_slice(&id.to_le_bytes());
    // test byte ptr [7FFE0308h], 1
    s[8..16].copy_from_slice(&[0xF6, 0x04, 0x25, 0x08, 0x03, 0xFE, 0x7F, 0x01]);
    s[16..18].copy_from_slice(&[0x75, 0x03]); // jne +3
    s[18..20].copy_from_slice(&[0x0F, 0x05]); // syscall
    s[20] = 0xC3; // ret
    s[21..23].copy_from_slice(&[0xCD, 0x2E]); // int 2Eh
    s[23] = 0xC3; // ret
    s[24..32].copy_from_slice(&[0x0F, 0x1F, 0x84, 0, 0, 0, 0, 0]); // nop
    s
}

fn is_service(dll: &str, name: &str) -> bool {
    dll == "ntdll" && (name.starts_with("Nt") || name.starts_with("Zw"))
}

/// Pose la page SharedUserData (KUSER_SHARED_DATA, `kuser`) avec
/// SystemCall = 1 et ses horloges tenues à jour, une fois par processus,
/// avant tout code du programme.
pub fn map_shared_user_data() {
    super::kuser::installe();
}

/// Faute levée par un relais de service de ntdll (ou sa copie) : reprend
/// à la fonction du service, avec la pile et les registres de l'appelant.
/// Appelée depuis le gestionnaire de SIGSEGV.
pub unsafe fn redirect_service(info: *const libc::siginfo_t, uc: *mut libc::ucontext_t) -> bool {
    let Some(table) = SERVICES.get() else {
        return false;
    };
    let g = &mut (*uc).uc_mcontext.gregs;
    let rip = g[libc::REG_RIP as usize] as usize;
    let at = |o: usize| *((rip + o) as *const u8);
    let hit = match g[libc::REG_TRAPNO as usize] {
        // int 2Eh : faute de protection générale, RIP sur l'instruction.
        13 => at(0) == 0xCD && at(1) == 0x2E && at(2) == 0xC3,
        // Page SharedUserData absente : faute sur le `test` lui-même.
        14 => {
            (*info).si_addr() as usize == SHARED_USER_DATA + SYSTEM_CALL
                && rip != SHARED_USER_DATA + SYSTEM_CALL
                && (0..8).all(|i| at(i) == service_stub(0)[8 + i])
        }
        _ => false,
    };
    if !hit {
        return false;
    }
    let id = g[libc::REG_RAX as usize] as u32 as usize;
    match table.get(id) {
        Some(&f) if f != 0 => {
            g[libc::REG_RIP as usize] = f as i64;
            true
        }
        _ => false,
    }
}

/// Réserve `size` octets à la prochaine adresse fixe de la région, ou
/// ailleurs si elle est prise.
fn map_image(size: usize, slot: usize) -> *mut libc::c_void {
    // Programme x86 : tout l'espace au-dessus de 4 Go est réservé, la région
    // fixe n'y est jamais libre et l'image doit de toute façon rester sous
    // 4 Go. Chaque image donnait sinon un avertissement (224 pour un
    // programme PyInstaller 32 bits, #1383).
    if crate::wow32::active() {
        return unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
    }
    let span = size.div_ceil(GRANULARITY) * GRANULARITY;
    let want = if span <= SLOT && slot < SLOTS {
        IMAGES_FIXED + SLOT * slot
    } else {
        NEXT_IMAGE.fetch_add(span, std::sync::atomic::Ordering::Relaxed)
    };
    unsafe {
        let p = libc::mmap(
            want as *mut libc::c_void,
            size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED_NOREPLACE,
            -1,
            0,
        );
        if p != libc::MAP_FAILED && p as usize == want {
            return p;
        }
        if p != libc::MAP_FAILED {
            libc::munmap(p, size);
        }
        // Le bac à sable de Chromium suppose la même adresse dans l'enfant.
        crate::log_warn!(
            "pe",
            "image intégrée hors de sa région fixe ({want:#x} occupée)"
        );
        libc::mmap(
            std::ptr::null_mut(),
            size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    }
}

/// Plages exécutables du binaire Winlux, pour distinguer fonctions et données.
fn code_ranges() -> &'static [(usize, usize)] {
    static R: std::sync::OnceLock<Vec<(usize, usize)>> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        let me = std::fs::read_link("/proc/self/exe").ok();
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
        maps.lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                let range = f.next()?;
                let perms = f.next()?;
                let path = l.split_whitespace().nth(5).map(std::path::Path::new);
                if !perms.contains('x') || me.as_deref().is_some_and(|m| path != Some(m)) {
                    return None;
                }
                let (a, b) = range.split_once('-')?;
                Some((
                    usize::from_str_radix(a, 16).ok()?,
                    usize::from_str_radix(b, 16).ok()?,
                ))
            })
            .collect()
    })
}

/// Relais exécutables construits à l'exécution hors du binaire (pages de
/// `seh::code_stub`, comme celui de RaiseException) : ce sont des fonctions,
/// leur nom doit figurer dans la table d'exports (#3348).
static RUNTIME_CODE: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());

/// Déclare `[start, start + len)` comme code construit à l'exécution.
pub(crate) fn register_runtime_code(start: usize, len: usize) {
    super::lock(&RUNTIME_CODE).push((start, start + len));
}

fn is_code(addr: usize) -> bool {
    code_ranges().iter().any(|&(a, b)| addr >= a && addr < b)
        || super::lock(&RUNTIME_CODE)
            .iter()
            .any(|&(a, b)| addr >= a && addr < b)
}

fn put16(img: &mut [u8], at: usize, v: u16) {
    img[at..at + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(img: &mut [u8], at: usize, v: u32) {
    img[at..at + 4].copy_from_slice(&v.to_le_bytes());
}
fn put64(img: &mut [u8], at: usize, v: u64) {
    img[at..at + 8].copy_from_slice(&v.to_le_bytes());
}

/// Noms exportés triés, ordinal de chacun, et ordinaux occupés
/// (ordinal → adresse, rang du premier nom qui y mène).
///
/// Une clé « #N » est l'ordinal publié N (#3424) : elle n'entre pas dans la
/// table des noms, et le nom qui mène à la même fonction (SHCreateMemStream
/// pour « #12 » de shlwapi) reçoit cet ordinal. Les autres noms prennent, par
/// ordre alphabétique, les ordinaux qui suivent le plus grand ordinal publié ;
/// sans ordinal publié, l'ordinal d'un nom reste son rang plus 1.
type Slots = std::collections::BTreeMap<u16, (usize, Option<usize>)>;
fn layout(exports: &super::Exports) -> (Vec<(&'static str, usize)>, Vec<u16>, Slots) {
    let mut names: Vec<(&'static str, usize)> = Vec::new();
    let mut published: std::collections::BTreeMap<u16, usize> = Default::default();
    for (&k, &a) in exports.iter().filter(|(_, &a)| is_code(a)) {
        match k.strip_prefix('#').map(str::parse::<u16>) {
            Some(Ok(o)) if o > 0 => {
                published.insert(o, a);
            }
            _ => names.push((k, a)),
        }
    }
    names.sort_unstable_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut next = published.keys().next_back().map_or(1, |&o| o + 1);
    let mut slots = Slots::new();
    let mut name_slots = Vec::with_capacity(names.len());
    for (i, &(_, a)) in names.iter().enumerate() {
        let ord = match published.iter().find(|&(_, &pa)| pa == a) {
            Some((&o, _)) => o,
            None => {
                let o = next;
                next = next.saturating_add(1);
                o
            }
        };
        slots.entry(ord).or_insert((a, Some(i)));
        name_slots.push(ord);
    }
    for (&o, &a) in &published {
        slots.entry(o).or_insert((a, None));
    }
    (names, name_slots, slots)
}

/// Construit l'image de `dll` (nom sans « .dll ») et renvoie son adresse.
/// `slot` : rang de la DLL parmi les DLL intégrées (case d'adresse fixe).
pub fn build(dll: &str, exports: &super::Exports, slot: usize) -> usize {
    build_for(dll, exports, slot, crate::wow32::active(), None)
}

/// Passerelle x86 d'un export, d'après son nom (ou `#n`) et son adresse
/// 64 bits : `None` laisse le relais 64 bits.
pub type X86Target<'a> = &'a dyn Fn(&str, usize) -> Option<u32>;

/// Image PE32 dont chaque relais de la table d'exports est du code x86 :
/// `jmp dword ptr [case]`, la case portant la passerelle rendue par
/// `target`. Pour un programme 32 bits qui lit lui-même les exports d'un
/// module au lieu d'appeler GetProcAddress (le chargeur de la couche
/// Unicode lié dans l'install.exe de Visual C++ 2008, #1111) : un relais
/// 64 bits exécuté en x86 faute aussitôt.
pub fn build_x86_jumps(
    dll: &str,
    exports: &super::Exports,
    slot: usize,
    target: X86Target,
) -> usize {
    build_for(dll, exports, slot, true, Some(target))
}

/// En-têtes PE de l'image : PE32+ pour un programme 64 bits, PE32 (x86)
/// pour un programme 32 bits. Un programme x86 qui examine lui-même un
/// HMODULE attend IMAGE_NT_HEADERS32 : le moteur Chromium 32 bits du
/// lanceur Minecraft vérifie Machine, SizeOfOptionalHeader (0xE0) et Magic
/// (0x10B) avant de parcourir les imports d'une DLL qu'il vient de charger,
/// et finissait sur un NOTREACHED au démarrage de son service réseau.
/// Les relais de la table d'exports restent du code 64 bits : un programme
/// x86 obtient ses passerelles par GetProcAddress.
fn build_for(
    dll: &str,
    exports: &super::Exports,
    slot: usize,
    x86: bool,
    target: Option<X86Target>,
) -> usize {
    let (names, name_slots, slots) = layout(exports);
    let n = names.len();
    // Base des ordinaux 1 : la case k de AddressOfFunctions est l'ordinal k + 1.
    let nf = slots.keys().next_back().map_or(0, |&o| o as usize);
    let dll_name = format!("{dll}.dll");

    // Disposition : en-têtes (1 page), puis répertoire d'exports et tables,
    // puis noms, puis relais alignés sur 16 octets.
    let dir = PAGE;
    let funcs = dir + 40;
    let name_ptrs = funcs + 4 * nf;
    let ords = name_ptrs + 4 * n;
    let mut strings = ords + 2 * n;
    let dll_name_rva = strings;
    strings += dll_name.len() + 1;
    let mut name_rvas = Vec::with_capacity(n);
    for (name, _) in &names {
        name_rvas.push(strings);
        strings += name.len() + 1;
    }
    let export_end = strings;
    let stubs = (export_end + 15) & !15;
    let size = (stubs + STUB * slots.len()).div_ceil(PAGE) * PAGE;

    let base = map_image(size, slot);
    if base == libc::MAP_FAILED {
        // Repli quand la mémoire manque : une page « MZ » seule, sans table.
        let page = Box::leak(Box::new([0u8; 4096]));
        page[0] = b'M';
        page[1] = b'Z';
        return page.as_ptr() as usize;
    }
    let img = unsafe { std::slice::from_raw_parts_mut(base as *mut u8, size) };

    // En-tête DOS.
    img[0] = b'M';
    img[1] = b'Z';
    put32(img, 0x3c, 0x40);
    // En-tête PE.
    img[0x40..0x44].copy_from_slice(b"PE\0\0");
    let fh = 0x44;
    let sh = if x86 {
        put16(img, fh, 0x14c); // i386
        put16(img, fh + 2, 1); // une section
        put16(img, fh + 16, 0xE0);
        put16(img, fh + 18, 0x2102); // EXECUTABLE | 32BIT_MACHINE | DLL
        let oh = fh + 20;
        put16(img, oh, 0x10b);
        put32(img, oh + 4, (size - PAGE) as u32); // SizeOfCode
        put32(img, oh + 20, PAGE as u32); // BaseOfCode
        put32(img, oh + 28, base as u32); // ImageBase (sous 4 Go)
        put32(img, oh + 32, PAGE as u32);
        put32(img, oh + 36, 0x200);
        put16(img, oh + 40, 10); // MajorOperatingSystemVersion
        put16(img, oh + 48, 10); // MajorSubsystemVersion
        put32(img, oh + 56, size as u32); // SizeOfImage
        put32(img, oh + 60, PAGE as u32); // SizeOfHeaders
        put16(img, oh + 68, 3); // console
        put16(img, oh + 70, 0x140); // DYNAMIC_BASE | NX_COMPAT
        put32(img, oh + 72, 0x40000);
        put32(img, oh + 76, 0x1000);
        put32(img, oh + 80, 0x100000);
        put32(img, oh + 84, 0x1000);
        put32(img, oh + 92, 16);
        put32(img, oh + 96, dir as u32); // exports
        put32(img, oh + 100, (export_end - dir) as u32);
        oh + 0xE0
    } else {
        put16(img, fh, 0x8664);
        put16(img, fh + 2, 1); // une section
        put16(img, fh + 16, 0xF0);
        put16(img, fh + 18, 0x2022); // EXECUTABLE | LARGE_ADDRESS_AWARE | DLL
        let oh = fh + 20;
        put16(img, oh, 0x20b);
        put32(img, oh + 4, (size - PAGE) as u32); // SizeOfCode
        put32(img, oh + 20, PAGE as u32); // BaseOfCode
        put64(img, oh + 24, base as u64); // ImageBase
        put32(img, oh + 32, PAGE as u32);
        put32(img, oh + 36, 0x200);
        put16(img, oh + 40, 10); // MajorOperatingSystemVersion
        put16(img, oh + 48, 10); // MajorSubsystemVersion
        put32(img, oh + 56, size as u32); // SizeOfImage
        put32(img, oh + 60, PAGE as u32); // SizeOfHeaders
        put16(img, oh + 68, 3); // console
        put16(img, oh + 70, 0x160); // HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT
        put64(img, oh + 72, 0x40000);
        put64(img, oh + 80, 0x1000);
        put64(img, oh + 88, 0x100000);
        put64(img, oh + 96, 0x1000);
        put32(img, oh + 108, 16);
        put32(img, oh + 112, dir as u32); // exports
        put32(img, oh + 116, (export_end - dir) as u32);
        oh + 0xF0
    };
    // Section unique.
    img[sh..sh + 5].copy_from_slice(b".text");
    put32(img, sh + 8, (size - PAGE) as u32);
    put32(img, sh + 12, PAGE as u32);
    put32(img, sh + 16, (size - PAGE) as u32);
    put32(img, sh + 20, PAGE as u32);
    put32(img, sh + 36, 0x6000_0020); // CODE | EXECUTE | READ

    // Répertoire d'exports.
    put32(img, dir + 12, dll_name_rva as u32);
    put32(img, dir + 16, 1); // Base des ordinaux
    put32(img, dir + 20, nf as u32);
    put32(img, dir + 24, n as u32);
    put32(img, dir + 28, funcs as u32);
    put32(img, dir + 32, name_ptrs as u32);
    put32(img, dir + 36, ords as u32);
    img[dll_name_rva..dll_name_rva + dll_name.len()].copy_from_slice(dll_name.as_bytes());
    for (i, ((name, _), name_rva)) in names.iter().zip(&name_rvas).enumerate() {
        put32(img, name_ptrs + 4 * i, *name_rva as u32);
        put16(img, ords + 2 * i, name_slots[i] - 1);
        img[*name_rva..*name_rva + name.len()].copy_from_slice(name.as_bytes());
    }
    let mut services = Vec::new();
    for (k, (&ord, &(addr, rank))) in slots.iter().enumerate() {
        let stub = stubs + STUB * k;
        put32(img, funcs + 4 * (ord as usize - 1), stub as u32);
        if let Some(i) = rank.filter(|&i| is_service(dll, names[i].0)) {
            // Service N = rang alphabétique de l'export : identique dans
            // chaque processus.
            if services.len() <= i {
                services.resize(i + 1, 0);
            }
            services[i] = addr;
            img[stub..stub + STUB].copy_from_slice(&service_stub(i as u32));
            continue;
        }
        let name = rank.map_or_else(|| format!("#{ord}"), |i| names[i].0.to_string());
        if let Some(t) = target.and_then(|f| f(&name, addr)) {
            // jmp dword ptr [base+stub+8] ; ud2 ; .long passerelle x86
            let case = (base as usize + stub + 8) as u32;
            img[stub..stub + 2].copy_from_slice(&[0xFF, 0x25]);
            img[stub + 2..stub + 6].copy_from_slice(&case.to_le_bytes());
            img[stub + 6..stub + 8].copy_from_slice(&[0x0F, 0x0B]);
            put32(img, stub + 8, t);
            continue;
        }
        // jmp qword ptr [rip+2] ; ud2 ; .quad addr
        img[stub..stub + 6].copy_from_slice(&[0xFF, 0x25, 0x02, 0, 0, 0]);
        img[stub + 6..stub + 8].copy_from_slice(&[0x0F, 0x0B]);
        put64(img, stub + 8, addr as u64);
    }
    if !services.is_empty() {
        let _ = SERVICES.set(services);
    }
    unsafe {
        libc::mprotect(base, PAGE, libc::PROT_READ);
        libc::mprotect(
            (base as usize + PAGE) as *mut libc::c_void,
            size - PAGE,
            libc::PROT_READ | libc::PROT_EXEC,
        );
    }
    base as usize
}

#[cfg(test)]
mod tests {
    /// Images des DLL intégrées construites à la demande (Gain #3050) :
    /// ntdll et kernel32 dès la première consultation de la liste (le bac à
    /// sable de Chromium écrit dans l'image ntdll d'un enfant suspendu),
    /// chaque autre image dans la case fixe de son rang, donc à la même
    /// adresse dans chaque processus quel que soit l'ordre des demandes, et
    /// toutes tiennent dans leur case. Le HMODULE rendu est retrouvé par
    /// `builtin_by_handle` et `builtin_file_path`.
    #[test]
    fn images_a_la_demande_dans_leur_case_fixe() {
        let dlls = super::super::builtins();
        let images = super::super::builtin_images();
        for core in ["ntdll", "kernel32"] {
            let i = dlls
                .iter()
                .position(|b| b.name == core)
                .expect("DLL de base intégrée");
            assert!(images[i].get().is_some(), "{core} construite d'avance");
        }
        for (i, b) in dlls.iter().enumerate() {
            if dlls.iter().position(|x| x.name == b.name) != Some(i) {
                continue; // nom en double : la première entrée sert
            }
            let h = super::super::module_handle(b.name).expect("HMODULE");
            assert_eq!(
                super::super::builtin_by_handle(h),
                Some(b.name),
                "{}",
                b.name
            );
            assert!(super::super::builtin_file_path(h).is_some(), "{}", b.name);
            if b.handle == 0 {
                assert_eq!(
                    h,
                    super::IMAGES_FIXED + super::SLOT * i,
                    "{} hors de sa case",
                    b.name
                );
                assert_eq!(unsafe { *(h as *const u16) }, 0x5A4D, "{}", b.name);
            }
        }
        assert!(dlls.len() <= super::SLOTS);
    }

    /// #3337 : KernelBase est une vraie image PE, et sa table d'exports
    /// porte ce que GetProcAddress y rend : noms de kernel32, d'advapi32
    /// (#3207) et du registre. Lu comme un programme lit l'image, pas par
    /// GetProcAddress.
    #[test]
    fn kernelbase_image_pe_avec_sa_table_3337() {
        let h = super::super::kernelbase_handle();
        assert_eq!(super::super::module_handle("kernelbase.dll"), Some(h));
        assert_eq!(
            super::super::module_handle("api-ms-win-core-synch-l1-2-0.dll"),
            Some(h)
        );
        unsafe {
            for name in [
                "CreateFileW",
                "GetTokenInformation",
                "RegOpenKeyExW",
                "RtlFillMemory",
                "CheckTokenMembership",
            ] {
                assert!(
                    manual_lookup(h, name).is_some(),
                    "KernelBase!{name} absent de la table"
                );
            }
            for &name in super::super::KERNELBASE_FROM_ADVAPI32
                .iter()
                .chain(super::super::KERNEL32_REGISTRY)
            {
                let served = super::super::kernel32_proc(name, true).is_some();
                assert_eq!(
                    manual_lookup(h, name).is_some(),
                    served,
                    "KernelBase!{name} : table et GetProcAddress divergent"
                );
            }
        }
    }

    /// #3337 : plus aucune DLL intégrée n'est une page « MZ » sans en-tête
    /// NT ; chacune a une table d'exports lisible.
    #[test]
    fn aucune_dll_integree_sans_en_tete_pe_3337() {
        for name in [
            "normaliz",
            "wintab32",
            "mshwgst",
            "dpnet",
            "dpnaddr",
            "msacm32",
            "webview2loader",
            "authz",
            "avicap32",
            "avifil32",
        ] {
            let h = super::super::module_handle(name).expect(name);
            let b = super::super::builtins()
                .iter()
                .find(|b| b.name == name)
                .unwrap();
            unsafe {
                let pe = h + (*((h + 0x3c) as *const u32)) as usize;
                assert_eq!(*(pe as *const u32), 0x4550, "{name} : pas de signature PE");
                let un = b
                    .exports
                    .iter()
                    .filter(|(_, &a)| super::is_code(a))
                    .map(|(&n, _)| n)
                    .next();
                if let Some(n) = un {
                    assert!(
                        manual_lookup(h, n).is_some(),
                        "{name}!{n} absent de la table"
                    );
                }
            }
        }
    }

    /// #3338 : la table d'exports de l'image kernel32 porte aussi les noms
    /// que GetProcAddress(kernel32, …) fait suivre vers advapi32 (Reg*) et
    /// ntdll (RtlFillMemory) : un programme qui lit la table les trouve.
    #[test]
    fn kernel32_table_avec_registre_et_rtl_3338() {
        let h = super::super::module_handle("kernel32").expect("kernel32");
        unsafe {
            for name in ["RegOpenKeyExW", "RegQueryValueExW", "RtlFillMemory"] {
                assert!(
                    manual_lookup(h, name).is_some(),
                    "kernel32!{name} absent de la table"
                );
            }
            for &name in super::super::KERNEL32_REGISTRY {
                assert_eq!(
                    manual_lookup(h, name).is_some(),
                    super::super::kernel32_proc(name, false).is_some(),
                    "kernel32!{name} : table et GetProcAddress divergent"
                );
            }
            // Tout ce que GetProcAddress rend, RaiseException compris, dont
            // le relais vit hors du binaire (#3348).
            for name in super::super::kernel32_surface() {
                assert!(
                    manual_lookup(h, name).is_some(),
                    "kernel32!{name} : GetProcAddress le rend, la table non"
                );
            }
        }
    }

    /// #3348 : RaiseException, dont le relais est construit hors du
    /// binaire, figure dans la table de kernel32 et y mène à ce relais.
    #[test]
    fn raise_exception_dans_la_table_3348() {
        let h = super::super::module_handle("kernel32").expect("kernel32");
        let relais = crate::dlls::seh::raise_exception_export();
        assert_eq!(
            super::super::kernel32_proc("RaiseException", false),
            Some(relais)
        );
        unsafe {
            let stub = manual_lookup(h, "RaiseException").expect("RaiseException dans la table");
            // jmp qword ptr [rip+2] ; ud2 ; .quad cible
            assert_eq!(
                std::ptr::read_unaligned((stub + 8) as *const u64),
                relais as u64
            );
        }
    }

    /// Lecture de la table d'exports comme le fait le bac à sable de
    /// Chromium : en-têtes PE, répertoire, recherche par nom.
    unsafe fn manual_lookup(base: usize, wanted: &str) -> Option<usize> {
        let rd32 = |a: usize| (a as *const u32).read_unaligned() as usize;
        let rd16 = |a: usize| (a as *const u16).read_unaligned() as usize;
        if rd16(base) != 0x5A4D {
            return None;
        }
        let pe = base + rd32(base + 0x3c);
        if rd32(pe) != 0x4550 {
            return None;
        }
        let oh = pe + 24;
        let dir = base + rd32(oh + 112);
        let n = rd32(dir + 24);
        for i in 0..n {
            let name_ptr = base + rd32(base + rd32(dir + 32) + 4 * i);
            let name = std::ffi::CStr::from_ptr(name_ptr as *const std::ffi::c_char);
            if name.to_bytes() == wanted.as_bytes() {
                let ord = rd16(base + rd32(dir + 36) + 2 * i);
                return Some(base + rd32(base + rd32(dir + 28) + 4 * ord));
            }
        }
        None
    }

    extern "win64" fn add(a: u32, b: u32) -> u32 {
        a + b
    }

    /// Lecture par ordinal, comme un programme qui parcourt la table :
    /// case (ordinal - Base) de AddressOfFunctions, puis cible du relais
    /// `jmp [rip+2]` (0 pour une case vide).
    unsafe fn by_ordinal(base: usize, ord: usize) -> Option<usize> {
        let rd32 = |a: usize| (a as *const u32).read_unaligned() as usize;
        let dir = base + rd32(base + rd32(base + 0x3c) + 24 + 112);
        let idx = ord.checked_sub(rd32(dir + 16))?;
        if idx >= rd32(dir + 20) {
            return None;
        }
        let rva = rd32(base + rd32(dir + 28) + 4 * idx);
        if rva == 0 {
            return None;
        }
        Some(((base + rva + 8) as *const usize).read_unaligned())
    }

    unsafe fn names_of(base: usize) -> Vec<String> {
        let rd32 = |a: usize| (a as *const u32).read_unaligned() as usize;
        let dir = base + rd32(base + rd32(base + 0x3c) + 24 + 112);
        (0..rd32(dir + 24))
            .map(|i| {
                let p = base + rd32(base + rd32(dir + 32) + 4 * i);
                std::ffi::CStr::from_ptr(p as *const std::ffi::c_char)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    extern "win64" fn un() -> u32 {
        1
    }
    extern "win64" fn deux() -> u32 {
        2
    }
    extern "win64" fn trois() -> u32 {
        3
    }

    /// Les exports par ordinal sont à leur numéro dans la table de l'image,
    /// le nom qui mène à la même fonction reçoit cet ordinal, et aucun
    /// « #N » n'apparaît parmi les noms (#3424).
    #[test]
    fn ordinaux_publies_a_leur_numero_dans_la_table_3424() {
        let (f1, f2, f3, f4) = (
            add as *const () as usize,
            un as *const () as usize,
            deux as *const () as usize,
            trois as *const () as usize,
        );
        let mut e: super::super::Exports = std::collections::HashMap::new();
        e.insert("Alpha", f1);
        e.insert("SHCreateMemStream", f2);
        e.insert("#12", f2);
        e.insert("#5", f3);
        e.insert("Zeta", f4);
        let base = super::build("winluxord", &e, usize::MAX);
        unsafe {
            assert_eq!(by_ordinal(base, 12), Some(f2));
            assert_eq!(by_ordinal(base, 5), Some(f3));
            assert_eq!(by_ordinal(base, 6), None);
            assert_eq!(names_of(base), ["Alpha", "SHCreateMemStream", "Zeta"]);
            // Le nom renvoie à l'ordinal publié, par la table des ordinaux.
            let stub = manual_lookup(base, "SHCreateMemStream").unwrap();
            assert_eq!(((stub + 8) as *const usize).read_unaligned(), f2);
            assert_eq!(by_ordinal(base, 13), Some(f1));
            assert_eq!(by_ordinal(base, 14), Some(f4));
        }
        // Sans ordinal publié, l'ordinal d'un nom reste son rang plus 1.
        let mut e: super::super::Exports = std::collections::HashMap::new();
        e.insert("B", f2);
        e.insert("A", f1);
        let base = super::build("winluxord2", &e, usize::MAX);
        unsafe {
            assert_eq!(by_ordinal(base, 1), Some(f1));
            assert_eq!(by_ordinal(base, 2), Some(f2));
        }
    }

    /// L'image intégrée de shlwapi sert SHCreateMemStream à l'ordinal 12 de
    /// sa table, comme GetProcAddress (#3424).
    #[test]
    fn shlwapi_ordinal_12_lu_dans_l_image_3424() {
        let h = super::super::module_handle("shlwapi").expect("HMODULE");
        let want = super::super::lookup("shlwapi", "SHCreateMemStream").expect("servie");
        unsafe {
            assert_eq!(by_ordinal(h, 12), Some(want));
            assert!(names_of(h).iter().all(|n| !n.starts_with('#')));
        }
    }

    /// Image pour un programme x86 : en-têtes PE32 tels que les vérifie le
    /// moteur Chromium 32 bits (MZ, PE, SizeOfOptionalHeader 0xE0, Magic
    /// 0x10B), répertoire d'exports à sa place PE32.
    #[test]
    fn image_x86_en_tetes_pe32() {
        let mut e: super::super::Exports = std::collections::HashMap::new();
        e.insert("WinluxAdd", add as *const () as usize);
        let base = super::build_for("winluxx86", &e, usize::MAX, true, None);
        let rd32 = |a: usize| unsafe { (a as *const u32).read_unaligned() } as usize;
        let rd16 = |a: usize| unsafe { (a as *const u16).read_unaligned() } as usize;
        assert_eq!(rd16(base), 0x5A4D);
        let pe = base + rd32(base + 0x3c);
        assert_eq!(rd32(pe), 0x4550);
        assert_eq!(rd16(pe + 4), 0x14c);
        assert_eq!(rd16(pe + 0x14), 0xE0);
        assert_eq!(rd16(pe + 0x18), 0x10b);
        assert_eq!(rd32(pe + 24 + 92), 16);
        let dir = base + rd32(pe + 24 + 96);
        assert_eq!(rd32(dir + 24), 1);
        let name = base + rd32(base + rd32(dir + 32));
        let name = unsafe { std::ffi::CStr::from_ptr(name as *const std::ffi::c_char) };
        assert_eq!(name.to_bytes(), b"WinluxAdd");
        // Section juste après l'en-tête optionnel de 0xE0 octets.
        assert_eq!(
            &unsafe { std::slice::from_raw_parts((pe + 24 + 0xE0) as *const u8, 5) },
            b".text"
        );
    }

    /// Relais x86 d'une image dont le programme lit lui-même les exports
    /// (unicows, #1111) : `jmp dword ptr [case]`, la case juste après
    /// portant la passerelle donnée.
    #[test]
    fn relais_x86_sautent_a_la_passerelle_1111() {
        let mut e: super::super::Exports = std::collections::HashMap::new();
        e.insert("WinluxAdd", add as *const () as usize);
        let t = |name: &str, _a: usize| (name == "WinluxAdd").then_some(0x1234_5678u32);
        let base = super::build_x86_jumps("winluxjmp", &e, usize::MAX, &t);
        let rd32 = |a: usize| unsafe { (a as *const u32).read_unaligned() } as usize;
        let pe = base + rd32(base + 0x3c);
        let dir = base + rd32(pe + 24 + 96);
        let stub = base + rd32(base + rd32(dir + 28));
        let code = unsafe { std::slice::from_raw_parts(stub as *const u8, 12) };
        assert_eq!(&code[..2], &[0xFF, 0x25]);
        assert_eq!(rd32(stub + 2), (stub + 8) as u32 as usize);
        assert_eq!(&code[6..8], &[0x0F, 0x0B]);
        assert_eq!(rd32(stub + 8), 0x1234_5678);
    }

    /// unicows.dll (#1111) : un HMODULE à part, reconnu comme kernel32 par
    /// GetProcAddress, et une table d'exports qui porte les fonctions
    /// qu'une CRT demande au démarrage.
    #[test]
    fn unicows_servie_par_kernel32_1111() {
        let h = super::super::module_handle("UNICOWS.DLL").expect("HMODULE");
        assert_eq!(h, super::super::unicows_handle());
        assert_ne!(Some(h), super::super::module_handle("kernel32"));
        assert_eq!(super::super::builtin_by_handle(h), Some("kernel32"));
        let names = unsafe { names_of(h) };
        for want in [
            "GetEnvironmentStringsW",
            "GetModuleFileNameW",
            "GetCommandLineW",
        ] {
            assert!(names.iter().any(|n| n == want), "{want}");
        }
    }

    #[test]
    fn table_d_exports_lisible_et_relais_appelable() {
        let mut e: super::super::Exports = std::collections::HashMap::new();
        e.insert("WinluxAdd", add as *const () as usize);
        static DATA: u32 = 7;
        e.insert("WinluxData", std::ptr::addr_of!(DATA) as usize);
        // Hors des cases des DLL intégrées : à la suite.
        let base = super::build("winluxtest", &e, usize::MAX);
        unsafe {
            let f = manual_lookup(base, "WinluxAdd").expect("export trouvé");
            assert!(f > base);
            let f: extern "win64" fn(u32, u32) -> u32 = std::mem::transmute(f);
            assert_eq!(f(40, 2), 42);
            assert!(manual_lookup(base, "WinluxData").is_none());
            assert!(manual_lookup(base, "Absent").is_none());
        }
    }

    /// Relais Nt* de ntdll (#767) : forme vérifiée par le bac à sable de
    /// Chromium, adresse fixe, et appel réel par `int 2Eh`, depuis l'image
    /// comme depuis une copie du relais.
    #[test]
    fn relais_de_service_au_format_windows() {
        let ntdll = super::super::module_handle("ntdll").expect("ntdll intégrée");
        assert!(ntdll >= super::IMAGES_FIXED && ntdll < crate::process::PEB_FIXED);
        let stub = unsafe { manual_lookup(ntdll, "NtClose") }.expect("NtClose exporté");
        let bytes = unsafe { std::slice::from_raw_parts(stub as *const u8, super::STUB) };
        assert_eq!(&bytes[..4], &[0x4C, 0x8B, 0xD1, 0xB8]);
        assert_eq!(
            &bytes[8..16],
            &[0xF6, 0x04, 0x25, 0x08, 0x03, 0xFE, 0x7F, 0x01]
        );
        assert_eq!(
            &bytes[16..24],
            &[0x75, 0x03, 0x0F, 0x05, 0xC3, 0xCD, 0x2E, 0xC3]
        );
        let id = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(
            super::SERVICES.get().and_then(|t| t.get(id)).copied(),
            Some(super::super::ntdll::nt_close as *const () as usize)
        );
        // Les autres fonctions gardent le relais par saut.
        let rtl = unsafe { manual_lookup(ntdll, "RtlInitializeSRWLock") }.expect("export Rtl");
        assert_eq!(unsafe { *(rtl as *const u16) }, 0x25FF);

        // Appel réel dans un processus neuf, seul à poser son gestionnaire :
        // le binaire de test relancé sur ce seul test (#1984). Un fork de
        // l'exécuteur multithread pouvait hériter d'un verrou tenu par un
        // autre test (tables de handles de NtClose) et rester bloqué.
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "dlls::pe_image::tests::relais_de_service_enfant",
                "--test-threads=1",
            ])
            .env(RELAIS_ENFANT, "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break st;
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("processus enfant bloqué plus de 60 s");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(status.code(), Some(0), "processus enfant : {status:?}");
    }

    /// Variable qui fait de `relais_de_service_enfant` le processus enfant.
    const RELAIS_ENFANT: &str = "WINLUX_TEST_RELAIS_ENFANT";

    /// Partie enfant de `relais_de_service_au_format_windows` : ne fait
    /// rien dans l'exécuteur ordinaire, appelle le relais dans le processus
    /// neuf lancé par ce test, et sort avec 0 si tout est conforme.
    #[test]
    fn relais_de_service_enfant() {
        if std::env::var_os(RELAIS_ENFANT).is_none() {
            return;
        }
        let ntdll = super::super::module_handle("ntdll").expect("ntdll intégrée");
        let stub = unsafe { manual_lookup(ntdll, "NtClose") }.expect("NtClose exporté");
        extern "C" fn on_segv(_: i32, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
            unsafe {
                if !super::redirect_service(info, ctx.cast()) {
                    libc::_exit(90);
                }
            }
        }
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_segv as *const () as usize;
            sa.sa_flags = libc::SA_SIGINFO;
            libc::sigaction(libc::SIGSEGV, &sa, std::ptr::null_mut());
            // Sans la page SharedUserData, la faute tombe sur le `test`.
            let f: extern "win64" fn(usize) -> u32 = std::mem::transmute(stub);
            let absent = f(0xDEAD_0000);
            super::map_shared_user_data();
            let present = f(0xDEAD_0000);
            // Copie du relais ailleurs, comme le fait le courtier.
            let copy = libc::mmap(
                std::ptr::null_mut(),
                0x1000,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            std::ptr::copy_nonoverlapping(stub as *const u8, copy as *mut u8, super::STUB);
            let g: extern "win64" fn(usize) -> u32 = std::mem::transmute(copy);
            let copied = g(0xDEAD_0000);
            let invalid = 0xC000_0008; // STATUS_INVALID_HANDLE
            let ok = absent == invalid && present == invalid && copied == invalid;
            libc::_exit(if ok { 0 } else { 1 });
        }
    }
}
