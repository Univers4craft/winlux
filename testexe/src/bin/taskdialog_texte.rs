//! Boîte TaskDialog à instruction et contenu de deux lignes chacun, icône
//! d'erreur et bouton Fermer : la rangée du bouton doit rester visible
//! (Forgejo #53, boîte de OneDrive lancée en administrateur).
#![no_std]
#![no_main]

use winlux_testexe::*;

#[link(name = "comctl32", kind = "raw-dylib")]
extern "system" {
    fn TaskDialog(
        parent: usize,
        instance: usize,
        title: *const u16,
        main: *const u16,
        content: *const u16,
        buttons: u32,
        icon: usize,
        pressed: *mut i32,
    ) -> i32;
}

fn w<const N: usize>(s: &str, buf: &mut [u16; N]) -> *const u16 {
    let mut i = 0;
    for u in s.encode_utf16() {
        buf[i] = u;
        i += 1;
    }
    buf[i] = 0;
    buf.as_ptr()
}

#[no_mangle]
pub extern "C" fn mainCRTStartup() -> ! {
    let (mut t, mut m, mut c) = ([0u16; 64], [0u16; 128], [0u16; 128]);
    let mut pressed = 0;
    unsafe {
        TaskDialog(
            0,
            0,
            w("Programme d'essai", &mut t),
            w("Ce programme ne peut pas tourner avec les droits complets d'administrateur", &mut m),
            w("Relancez-le sans les droits d'administrateur, depuis une session ordinaire.", &mut c),
            0x20,
            0xFFFE,
            &mut pressed,
        );
        ExitProcess(pressed as u32)
    }
}
