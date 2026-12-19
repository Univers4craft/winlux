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
        finish()
    }
}
