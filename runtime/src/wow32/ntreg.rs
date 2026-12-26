//! Versions x86 des fonctions ntdll qui lisent ou remplissent un
//! UNICODE_STRING ou un OBJECT_ATTRIBUTES (chrome_elf.dll, #198).
//!
//! Disposition x86 (en-têtes publics winternl.h et ntdef.h) :
//! UNICODE_STRING = Length (u16), MaximumLength (u16), Buffer (4 octets) ;
//! OBJECT_ATTRIBUTES = Length, RootDirectory, ObjectName, Attributes,
//! SecurityDescriptor, SecurityQualityOfService, 4 octets chacun (24).
//! La version 64 bits écrit le tampon à +8 (8 octets) : pour un programme
//! x86 elle débordait de la structure et laissait Buffer indéfini, et un
//! handle de clé rendu sur 8 octets écrasait la variable voisine.
//!
//! Chaque fonction recopie à la disposition 64 bits, appelle
//! l'implémentation de `dlls::ntdll`, puis recopie le résultat en x86.

use crate::dlls::ntdll as nt;

const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;

/// UNICODE_STRING 64 bits (16 octets).
#[repr(C)]
#[derive(Default)]
struct Ustr64 {
    len: u16,
    max: u16,
    _pad: u32,
    buf: usize,
}

/// OBJECT_ATTRIBUTES 64 bits (48 octets).
#[repr(C)]
#[derive(Default)]
struct Attrs64 {
    len: u32,
    _pad: u32,
    root: usize,
    name: usize,
    attributes: u32,
    _pad2: u32,
    sd: usize,
    sqos: usize,
}

unsafe fn get16(base: u32, off: u32) -> u16 {
    ((base + off) as usize as *const u16).read_unaligned()
}
unsafe fn get(base: u32, off: u32) -> u32 {
    ((base + off) as usize as *const u32).read_unaligned()
}
unsafe fn put16(base: u32, off: u32, v: u16) {
    ((base + off) as usize as *mut u16).write_unaligned(v)
}
unsafe fn put(base: u32, off: u32, v: u32) {
    ((base + off) as usize as *mut u32).write_unaligned(v)
}

/// Handle x86 : -1, -2… et les clés prédéfinies (0x8000000x) gardent leur
/// valeur 64 bits signée, comme un argument.
fn widen(v: u32) -> usize {
    if v >= 0x8000_0000 {
        v as i32 as isize as usize
    } else {
        v as usize
    }
}

unsafe fn ustr64(p: u32) -> Ustr64 {
    Ustr64 {
        len: get16(p, 0),
        max: get16(p, 2),
        _pad: 0,
        buf: get(p, 4) as usize,
    }
}

unsafe fn put_ustr32(p: u32, s: &Ustr64) {
    put16(p, 0, s.len);
    put16(p, 2, s.max);
    put(p, 4, s.buf as u32);
}

/// OBJECT_ATTRIBUTES x86 → 64 bits ; `name` reçoit la copie du nom.
unsafe fn attrs64(p: u32, name: &mut Ustr64) -> Option<Attrs64> {
    if p == 0 || get(p, 0) < 24 {
        return None;
    }
    let name32 = get(p, 8);
    if name32 != 0 {
        *name = ustr64(name32);
    }
    Some(Attrs64 {
        len: 48,
        root: widen(get(p, 4)),
        name: if name32 == 0 {
            0
        } else {
            name as *mut Ustr64 as usize
        },
        attributes: get(p, 12),
        sd: get(p, 16) as usize,
        sqos: get(p, 20) as usize,
        ..Default::default()
    })
}

extern "win64" fn rtl_init_unicode_string(dst: u32, src: u32) {
    if dst == 0 {
        return;
    }
    let mut s = Ustr64::default();
    unsafe {
        nt::rtl_init_unicode_string((&mut s as *mut Ustr64).cast(), src as usize as *const u16);
        put_ustr32(dst, &s);
    }
}

extern "win64" fn rtl_free_unicode_string(p: u32) {
    if p == 0 {
        return;
    }
    unsafe {
        let mut s = ustr64(p);
        nt::rtl_free_unicode_string((&mut s as *mut Ustr64).cast());
        put_ustr32(p, &s);
    }
}

extern "win64" fn rtl_format_current_user_key_path(out: u32) -> i32 {
    if out == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut s = Ustr64::default();
    unsafe {
        let status = nt::rtl_format_current_user_key_path((&mut s as *mut Ustr64).cast());
        if status >= 0 {
            put_ustr32(out, &s);
        }
        status
    }
}

/// Appel d'une fonction 64 bits qui rend un handle par `*out` : handle
/// reçu sur 8 octets, rendu sur 4.
unsafe fn with_key_out(out: u32, f: impl FnOnce(*mut usize) -> i32) -> i32 {
    if out == 0 {
        return STATUS_INVALID_PARAMETER;
    }
    let mut key = 0usize;
    let status = f(&mut key);
    if status >= 0 {
        put(out, 0, key as u32);
    }
    status
}

extern "win64" fn nt_open_key(out: u32, access: u32, attrs: u32) -> i32 {
    let mut name = Ustr64::default();
    unsafe {
        let Some(a) = attrs64(attrs, &mut name) else {
            return STATUS_INVALID_PARAMETER;
        };
        with_key_out(out, |k| {
            nt::nt_open_key(k, access, (&a as *const Attrs64).cast())
        })
    }
}

extern "win64" fn nt_open_key_ex(out: u32, access: u32, attrs: u32, options: u32) -> i32 {
    let mut name = Ustr64::default();
    unsafe {
        let Some(a) = attrs64(attrs, &mut name) else {
            return STATUS_INVALID_PARAMETER;
        };
        with_key_out(out, |k| {
            nt::nt_open_key_ex(k, access, (&a as *const Attrs64).cast(), options)
        })
    }
}

extern "win64" fn nt_create_key(
    out: u32,
    access: u32,
    attrs: u32,
    title: u32,
    class: u32,
    options: u32,
    disposition: u32,
) -> i32 {
    let mut name = Ustr64::default();
    unsafe {
        let Some(a) = attrs64(attrs, &mut name) else {
            return STATUS_INVALID_PARAMETER;
        };
        let class64 = if class == 0 {
            None
        } else {
            Some(ustr64(class))
        };
        let class_ptr = class64
            .as_ref()
            .map_or(std::ptr::null(), |c| (c as *const Ustr64).cast());
        with_key_out(out, |k| {
            nt::nt_create_key(
                k,
                access,
                (&a as *const Attrs64).cast(),
                title,
                class_ptr,
                options,
                disposition as usize as *mut u32,
            )
        })
    }
}

/// Nom de valeur x86 → 64 bits (pointeur nul gardé nul).
unsafe fn value_name(p: u32, slot: &mut Ustr64) -> *const u8 {
    if p == 0 {
        return std::ptr::null();
    }
    *slot = ustr64(p);
    (slot as *const Ustr64).cast()
}

// KEY_VALUE_*_INFORMATION ne contient que des ULONG : même disposition.
extern "win64" fn nt_query_value_key(
    key: u32,
    name: u32,
    class: u32,
    info: u32,
    length: u32,
    result: u32,
) -> i32 {
    let mut slot = Ustr64::default();
    unsafe {
        nt::nt_query_value_key(
            widen(key),
            value_name(name, &mut slot),
            class,
            info as usize as *mut u8,
            length,
            result as usize as *mut u32,
        )
    }
}

extern "win64" fn nt_set_value_key(
    key: u32,
    name: u32,
    title: u32,
    kind: u32,
    data: u32,
    size: u32,
) -> i32 {
    let mut slot = Ustr64::default();
    unsafe {
        nt::nt_set_value_key(
            widen(key),
            value_name(name, &mut slot),
            title,
            kind,
            data as usize as *const u8,
            size,
        )
    }
}

extern "win64" fn nt_delete_value_key(key: u32, name: u32) -> i32 {
    let mut slot = Ustr64::default();
    unsafe { nt::nt_delete_value_key(widen(key), value_name(name, &mut slot)) }
}

pub fn override_for(func: &str) -> Option<(usize, &'static str)> {
    Some(match func {
        "RtlInitUnicodeString" => (rtl_init_unicode_string as *const () as usize, "ii>v"),
        "RtlFreeUnicodeString" => (rtl_free_unicode_string as *const () as usize, "i>v"),
        "RtlFormatCurrentUserKeyPath" => (
            rtl_format_current_user_key_path as *const () as usize,
            "i>i",
        ),
        "NtOpenKey" | "ZwOpenKey" => (nt_open_key as *const () as usize, "iii>i"),
        "NtOpenKeyEx" | "ZwOpenKeyEx" => (nt_open_key_ex as *const () as usize, "iiii>i"),
        "NtCreateKey" | "ZwCreateKey" => (nt_create_key as *const () as usize, "iiiiiii>i"),
        "NtQueryValueKey" | "ZwQueryValueKey" => {
            (nt_query_value_key as *const () as usize, "iiiiii>i")
        }
        "NtSetValueKey" | "ZwSetValueKey" => (nt_set_value_key as *const () as usize, "iiiiii>i"),
        "NtDeleteValueKey" | "ZwDeleteValueKey" => {
            (nt_delete_value_key as *const () as usize, "ii>i")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tampon sous 4 Go, comme la mémoire d'un programme x86.
    fn low(len: usize) -> u32 {
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                -1,
                0,
            )
        };
        assert_ne!(p, libc::MAP_FAILED);
        p as usize as u32
    }

    #[test]
    fn unicode_string_x86_sans_debordement() {
        let mem = low(4096);
        let text: Vec<u16> = "abc\0".encode_utf16().collect();
        unsafe {
            std::ptr::copy_nonoverlapping(text.as_ptr(), (mem + 64) as usize as *mut u16, 4);
            // Garde juste après la structure de 8 octets.
            put(mem, 8, 0xDEAD_BEEF);
            put(mem, 12, 0xDEAD_BEEF);
            rtl_init_unicode_string(mem, mem + 64);
            assert_eq!(get16(mem, 0), 6);
            assert_eq!(get16(mem, 2), 8);
            assert_eq!(get(mem, 4), mem + 64);
            assert_eq!(get(mem, 8), 0xDEAD_BEEF);
            assert_eq!(get(mem, 12), 0xDEAD_BEEF);

            put(mem + 16, 0, 0);
            put(mem + 16, 4, 0);
            assert_eq!(rtl_format_current_user_key_path(mem + 16), 0);
            // 8 octets écrits, pas 16 : la garde (mem + 24) est intacte.
            put(mem, 24, 0xDEAD_BEEF);
            assert_eq!(rtl_format_current_user_key_path(mem + 16), 0);
            assert_eq!(get(mem, 24), 0xDEAD_BEEF);
            let len = get16(mem + 16, 0);
            assert!(len > 0 && get16(mem + 16, 2) == len + 2);
            assert_ne!(get(mem + 16, 4), 0);
        }
    }

    #[test]
    fn attributs_objet_x86_convertis() {
        let mem = low(4096);
        let text: Vec<u16> = "\\Registry\\Machine\\Software".encode_utf16().collect();
        unsafe {
            std::ptr::copy_nonoverlapping(
                text.as_ptr(),
                (mem + 256) as usize as *mut u16,
                text.len(),
            );
            // UNICODE_STRING x86 à +64, OBJECT_ATTRIBUTES x86 à +0.
            put16(mem + 64, 0, (text.len() * 2) as u16);
            put16(mem + 64, 2, (text.len() * 2) as u16);
            put(mem + 64, 4, mem + 256);
            put(mem, 0, 24);
            put(mem, 4, 0);
            put(mem, 8, mem + 64);
            put(mem, 12, 0x40);
            let mut name = Ustr64::default();
            let a = attrs64(mem, &mut name).unwrap();
            assert_eq!(a.len, 48);
            assert_eq!(a.attributes, 0x40);
            let n = &*(a.name as *const Ustr64);
            assert_eq!(n.len as usize, text.len() * 2);
            assert_eq!(n.buf, (mem + 256) as usize);
            // Structure trop courte : refusée.
            put(mem, 0, 12);
            assert!(attrs64(mem, &mut name).is_none());
        }
    }
}
