//! Pile agrandie par sa page de garde, comme le fait Windows : un programme
//! se réserve une pile, en engage le haut, pose une page PAGE_GUARD dessous
//! et la décrit dans son TEB (StackBase, StackLimit, DeallocationStack).
//! Toucher la garde ne lève rien : la page devient ordinaire, la garde
//! descend d'une page et TEB.StackLimit suit. Le runtime msys2 de Git pour
//! Windows fait ainsi pour son fil principal.
#![no_std]
#![no_main]

use core::ffi::c_void;
use core::ptr::null_mut;
use winlux_testexe::*;

const PAGE: usize = 4096;
const PAGES: usize = 64;
const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_GUARD: u32 = 0x100;

const TEB_STACK_BASE: usize = 0x08;
const TEB_STACK_LIMIT: usize = 0x10;
const TEB_DEALLOCATION_STACK: usize = 0x1478;

unsafe fn teb() -> usize {
    let t: usize;
    core::arch::asm!("mov {}, gs:[0x30]", out(reg) t);
    t
}

#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buf: *mut u16) -> u32;
    fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, size: u32) -> u32;
}

static mut RESULT: u32 = 0;

/// Appelée sur la pile réduite : des API intégrées dont le code Rust
/// consomme plus que la page engagée.
extern "C" fn sur_la_petite_pile() {
    unsafe {
        let mut buf = [0u16; 260];
        let a = GetTempPathW(260, buf.as_mut_ptr());
        let b = GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), 260);
        RESULT = (a != 0 && b != 0) as u32;
    }
}

/// Bascule sur `top` (aligné sur 16), appelle `f`, revient.
unsafe fn call_on_stack(top: usize, f: extern "C" fn()) {
    core::arch::asm!(
        "mov r12, rsp",
        "mov rsp, {top}",
        "sub rsp, 32",
        "call {f}",
        "mov rsp, r12",
        top = in(reg) top,
        f = in(reg) f,
        out("r12") _,
        clobber_abi("C"),
    );
}

unsafe fn protect_of(addr: usize) -> u32 {
    let mut info: MemoryBasicInformation = core::mem::zeroed();
    VirtualQuery(
        addr as *const c_void,
        &mut info,
        core::mem::size_of::<MemoryBasicInformation>(),
    );
    info.protect
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    unsafe {
        let bottom = VirtualAlloc(null_mut(), PAGES * PAGE, MEM_RESERVE, PAGE_READWRITE) as usize;
        check!(bottom != 0, "réservation de la pile");
        let top = bottom + PAGES * PAGE;
        let committed = top - 4 * PAGE;
        let guard = committed - PAGE;
        check!(
            !VirtualAlloc(committed as *mut c_void, 4 * PAGE, MEM_COMMIT, PAGE_READWRITE).is_null(),
            "haut de la pile engagé"
        );
        check!(
            !VirtualAlloc(guard as *mut c_void, PAGE, MEM_COMMIT, PAGE_READWRITE | PAGE_GUARD)
                .is_null(),
            "page de garde posée"
        );

        let t = teb();
        let field = |off: usize| (t + off) as *mut usize;
        let saved = [
            field(TEB_STACK_BASE).read(),
            field(TEB_STACK_LIMIT).read(),
            field(TEB_DEALLOCATION_STACK).read(),
        ];
        field(TEB_STACK_BASE).write(top);
        field(TEB_STACK_LIMIT).write(committed);
        field(TEB_DEALLOCATION_STACK).write(bottom);

        // Deux sondes successives, comme une fonction qui descend sa pile.
        core::ptr::write_volatile((guard + 16) as *mut u64, 0x5a5a);
        let limit_1 = field(TEB_STACK_LIMIT).read();
        core::ptr::write_volatile((guard - PAGE + 8) as *mut u64, 0xa5a5);
        let limit_2 = field(TEB_STACK_LIMIT).read();

        field(TEB_STACK_BASE).write(saved[0]);
        field(TEB_STACK_LIMIT).write(saved[1]);
        field(TEB_DEALLOCATION_STACK).write(saved[2]);

        check!(limit_1 == guard, "TEB.StackLimit descend sur l'ancienne garde");
        check!(limit_2 == guard - PAGE, "TEB.StackLimit suit la deuxième sonde");
        check!(protect_of(guard) == PAGE_READWRITE, "ancienne garde devenue ordinaire");
        check!(
            protect_of(guard - PAGE) == PAGE_READWRITE,
            "deuxième page devenue ordinaire"
        );
        check!(
            protect_of(guard - 2 * PAGE) == PAGE_READWRITE | PAGE_GUARD,
            "la garde est descendue de deux pages"
        );
        check!(
            core::ptr::read_volatile((guard + 16) as *const u64) == 0x5a5a,
            "l'écriture sondée a bien eu lieu"
        );
        VirtualFree(bottom as *mut c_void, 0, MEM_RELEASE);

        // Une pile de 1 Mio dont seule la page du haut est engagée, avec sa
        // garde : le code des API intégrées doit pouvoir s'y exécuter.
        const BIG: usize = 256;
        let bottom = VirtualAlloc(null_mut(), BIG * PAGE, MEM_RESERVE, PAGE_READWRITE) as usize;
        let top = bottom + BIG * PAGE;
        VirtualAlloc((top - PAGE) as *mut c_void, PAGE, MEM_COMMIT, PAGE_READWRITE);
        VirtualAlloc(
            (top - 2 * PAGE) as *mut c_void,
            PAGE,
            MEM_COMMIT,
            PAGE_READWRITE | PAGE_GUARD,
        );
        field(TEB_STACK_BASE).write(top);
        field(TEB_STACK_LIMIT).write(top - PAGE);
        field(TEB_DEALLOCATION_STACK).write(bottom);
        call_on_stack(top - 64, sur_la_petite_pile);
        let limit = field(TEB_STACK_LIMIT).read();
        field(TEB_STACK_BASE).write(saved[0]);
        field(TEB_STACK_LIMIT).write(saved[1]);
        field(TEB_DEALLOCATION_STACK).write(saved[2]);
        check!(RESULT == 1, "API intégrées exécutées sur une pile à peine engagée");
        check!(limit < top - PAGE, "TEB.StackLimit a suivi la pile");
        check!(
            protect_of(limit - PAGE) == PAGE_READWRITE | PAGE_GUARD,
            "une garde reste sous la pile agrandie"
        );
        finish()
    }
}
