//! Appel d'une méthode `[DllImport]` : préparation des arguments selon la
//! signature (ECMA-335 §II.15.5 ; disposition Win64 des structures),
//! appel natif, puis conversion du résultat.

use super::bcl;
use super::callbacks;
use super::exceptions::ClrException;
use super::gc;
use super::il::{Gen, Interpreter, Value};
use super::metadata::{ElementType, MethodSig};
use super::pinvoke::{self, Arg, Import};
use super::tables::{TableId, Token};
use super::types::{self, Kind, TypeId};

/// Une structure de 1, 2, 4 ou 8 octets voyage dans un registre ; les
/// autres par adresse (convention Win64).
fn in_register(size: usize) -> bool {
    matches!(size, 1 | 2 | 4 | 8)
}

fn read_small(ptr: *const u8, size: usize) -> u64 {
    let mut bytes = [0u8; 8];
    unsafe { std::ptr::copy_nonoverlapping(ptr, bytes.as_mut_ptr(), size) };
    u64::from_le_bytes(bytes)
}

impl Interpreter {
    pub(super) fn call_pinvoke(
        &mut self,
        method_row: u32,
        args: Vec<Value>,
        sig: &MethodSig,
        gen: &Gen,
    ) -> Result<Value, ClrException> {
        let token = Token::new(TableId::MethodDef, method_row);
        let Some(imp) = self.assembly.find_impl_map(token) else {
            return Err(ClrException::new(
                "System",
                "EntryPointNotFoundException",
                "P/Invoke sans ImplMap",
            ));
        };
        let module = self
            .assembly
            .get_string(self.assembly.get_module_ref(imp.import_scope).name)
            .to_string();
        let name = self.assembly.get_string(imp.import_name).to_string();
        // CharSet.Unicode (4) et Auto (6) : UTF-16 ; SupportsLastError (0x40).
        let unicode = imp.mapping_flags & 0x0004 != 0;
        let last_error = imp.mapping_flags & 0x0040 != 0;
        let addr = pinvoke::resolve(&Import {
            module: &module,
            name: &name,
            unicode,
        })
        .map_err(|(kind, msg)| ClrException::new("System", kind, &msg))?;

        let asm = self.current;
        let pinned = self.pins.len();
        self.pins.extend(args.iter().copied());
        let mut out = Vec::with_capacity(args.len() + 1);

        // Structure rendue par valeur : dans RAX si elle tient dans un
        // registre, sinon par une adresse cachée en premier argument.
        let ret_kind = match sig.ret_type {
            ElementType::Void => None,
            ref et => Some(self.kind_of_sig(asm, et, gen)),
        };
        let ret_struct = match ret_kind {
            Some(Kind::Struct(id)) => {
                let obj = self.new_struct(id);
                self.pins.push(Value::Ref(obj));
                let size = Kind::Struct(id).elem_size();
                if !in_register(size) {
                    out.push(Arg::Word(obj as u64));
                }
                Some((obj, size))
            }
            _ => None,
        };

        let mut failure = None;
        // StringBuilder (#748) : le code natif écrit dans un tampon de la
        // capacité de l'objet, recopié dans l'objet après l'appel.
        let mut builders: Vec<(*mut u8, Vec<u8>)> = Vec::new();
        // Structures et classes formatées non blittables (#749) : une copie
        // native (chaînes, délégués, booléens…) remplace l'objet géré.
        let mut copies: Vec<super::marshal::NativeCopy> = Vec::new();
        for (i, v) in args.iter().enumerate() {
            let arg = match sig.param_types.get(i) {
                Some(ElementType::R4) => Arg::F32(v.as_f64() as f32),
                Some(ElementType::R8) => Arg::F64(v.as_f64()),
                Some(ElementType::String) => match v {
                    Value::Ref(p) if !p.is_null() => Arg::Str(bcl::read_managed_string(*p)),
                    _ => Arg::Word(0),
                },
                // Tableau blittable : adresse du premier élément.
                Some(ElementType::SzArray(_)) => match v {
                    Value::Ref(p) if !p.is_null() => Arg::Word(*p as u64 + 8),
                    _ => Arg::Word(0),
                },
                Some(ElementType::ByRef(inner))
                    if matches!(self.kind_of_sig(asm, inner, gen), Kind::Struct(_))
                        && v.as_i64() != 0 =>
                {
                    let Kind::Struct(id) = self.kind_of_sig(asm, inner, gen) else {
                        unreachable!()
                    };
                    let p = v.as_i64() as *mut u8;
                    match self.native_copy(p, id, false) {
                        Some(mut c) => {
                            let a = c.ptr() as u64;
                            copies.push(c);
                            Arg::Word(a)
                        }
                        None => Arg::Word(p as u64),
                    }
                }
                Some(et) => match (self.kind_of_sig(asm, et, gen), v) {
                    (Kind::Struct(id), Value::Ref(p)) if !p.is_null() => {
                        if let Some(mut c) = self.native_copy(*p, id, false) {
                            let size = c.size();
                            let a = c.ptr();
                            let w = if in_register(size) {
                                Arg::Word(read_small(a, size))
                            } else {
                                Arg::Word(a as u64)
                            };
                            copies.push(c);
                            w
                        } else {
                            let size = Kind::Struct(id).elem_size();
                            if in_register(size) {
                                Arg::Word(read_small(*p, size))
                            } else {
                                Arg::Word(*p as u64)
                            }
                        }
                    }
                    (Kind::Ref, Value::Ref(p)) if gc::is_delegate(*p) => {
                        match self.callback_for(*p, unicode) {
                            Some(f) => Arg::Word(f as u64),
                            None => {
                                failure = Some(ClrException::new(
                                    "System",
                                    "NotSupportedException",
                                    &format!(
                                        "plus de {} délégués confiés au code natif",
                                        callbacks::CAPACITY
                                    ),
                                ));
                                break;
                            }
                        }
                    }
                    (Kind::Ref, Value::Ref(p))
                        if !p.is_null()
                            && gc::type_of(*p).is_some_and(|id| {
                                id != types::TYPE_STRING
                                    && id != types::TYPE_ARRAY
                                    && self.is_formatted_class(id)
                            }) =>
                    {
                        let id = gc::type_of(*p).expect("type");
                        match self.native_copy(*p, id, true) {
                            Some(mut c) => {
                                let a = c.ptr() as u64;
                                copies.push(c);
                                Arg::Word(a)
                            }
                            None => Arg::Word(*p as u64),
                        }
                    }
                    (Kind::Ref, Value::Ref(p))
                        if !p.is_null() && self.builder_fields(*p).is_some() =>
                    {
                        let buf = self.builder_buffer(*p, unicode);
                        let addr = buf.as_ptr() as u64;
                        builders.push((*p, buf));
                        Arg::Word(addr)
                    }
                    // SafeHandle : le code natif reçoit le handle qu'il
                    // contient, pas l'objet géré (#2019).
                    (Kind::Ref, Value::Ref(p)) if !p.is_null() => match self.safe_handle_slot(*p) {
                        Some(slot) => Arg::Word(unsafe { *(slot as *const u64) }),
                        None => Arg::Word(*p as u64),
                    },
                    (_, v) => Arg::Word(v.as_i64() as u64),
                },
                None => Arg::Word(v.as_i64() as u64),
            };
            out.push(arg);
        }
        if let Some(e) = failure {
            self.pins.truncate(pinned);
            return Err(e);
        }

        let raw = callbacks::with_interpreter(self, || {
            // Le code natif peut bloquer (boucle de messages, attente) : les
            // autres fils managés continuent pendant ce temps.
            let depth = super::threads::gil_release_all();
            let raw = pinvoke::call(addr, &out, unicode, last_error);
            super::threads::gil_restore(depth);
            raw
        });
        for (obj, buf) in &builders {
            self.builder_read_back(*obj, buf, unicode);
        }
        for c in &mut copies {
            self.native_copy_back(c);
        }
        drop(copies);
        drop(builders);
        self.pins.truncate(pinned);

        Ok(match (&sig.ret_type, ret_kind) {
            (ElementType::Void, _) | (_, None) => Value::Null,
            (ElementType::String, _) => {
                if raw.int == 0 {
                    Value::Null
                } else {
                    bcl::alloc_managed_string(&pinvoke::read_native_string(raw.int, unicode))
                }
            }
            (ElementType::R4, _) => Value::F32(f32::from_bits(raw.float as u32)),
            (ElementType::R8, _) => Value::F64(f64::from_bits(raw.float)),
            (_, Some(Kind::Struct(_))) => {
                let (obj, size) = ret_struct.expect("structure de retour");
                if in_register(size) {
                    let bytes = raw.int.to_le_bytes();
                    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), obj, size) };
                }
                Value::Ref(obj)
            }
            // bool .NET = BOOL Win32 sur 4 octets.
            (_, Some(Kind::Bool)) => Value::I32((raw.int as u32 != 0) as i32),
            (ret, Some(Kind::Ref)) => match self.wrap_safe_handle(asm, ret, gen, raw.int)? {
                Some(obj) => obj,
                None => Value::I64(raw.int as i64),
            },
            (_, Some(kind)) => super::il::load(&raw.int as *const u64 as *const u8, kind),
        })
    }
}

impl Interpreter {
    /// Classe à disposition séquentielle ou explicite (pas un délégué ni
    /// un SafeHandle) : passée au code natif comme une structure (#749).
    fn is_formatted_class(&self, id: TypeId) -> bool {
        if let Some(base) = self.safe_handle_type() {
            if types::with_types(|reg| reg.is_subclass_of(id, base)) {
                return false;
            }
        }
        let Some((asm, row)) = types::with_types(|reg| {
            reg.get(id)
                .and_then(|t| if t.is_value { None } else { t.def })
        }) else {
            return false;
        };
        let flags = self.assembly_at(asm).get_type_def(row).flags;
        flags & 0x18 != 0
    }

    /// Champs `_chars` (char[]) et `_length` (int) d'un objet de type
    /// System.Text.StringBuilder de notre mscorlib, ou `None`.
    fn builder_fields(&mut self, obj: *mut u8) -> Option<(*mut u8, *mut u8)> {
        let id = gc::type_of(obj)?;
        let sb = types::with_types(|reg| reg.find_by_name("System.Text", "StringBuilder"))?;
        if id != sb {
            return None;
        }
        self.ensure_layout(sb);
        let (fields, (asm, _)) = types::with_types(|reg| {
            let t = reg.get(sb)?;
            Some((t.fields.clone(), t.def?))
        })?;
        let a = self.assembly_at(asm);
        let offset = |n: &str| {
            fields.iter().find_map(|f| {
                (a.get_string(a.get_field(f.metadata_row).name) == n).then_some(f.offset)
            })
        };
        let (chars, length) = (offset("_chars")?, offset("_length")?);
        Some(unsafe { (obj.add(chars), obj.add(length)) })
    }

    /// Tampon natif d'un StringBuilder : sa capacité plus le zéro final,
    /// en UTF-16 ou en ANSI, avec le texte qu'il contient déjà.
    fn builder_buffer(&mut self, obj: *mut u8, unicode: bool) -> Vec<u8> {
        let Some((chars_slot, len_slot)) = self.builder_fields(obj) else {
            return Vec::new();
        };
        let arr = unsafe { *(chars_slot as *const *mut u8) };
        let cap = if arr.is_null() {
            0
        } else {
            unsafe { *(arr as *const u64) as usize }
        };
        let len = (unsafe { *(len_slot as *const i32) }.max(0) as usize).min(cap);
        let units: &[u16] = if arr.is_null() {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(arr.add(8) as *const u16, len) }
        };
        if unicode {
            let mut buf = vec![0u8; (cap + 1) * 2];
            for (i, u) in units.iter().enumerate() {
                buf[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
            }
            buf
        } else {
            // ANSI : jusqu'à deux octets par caractère en multioctet.
            let mut buf = vec![0u8; 2 * cap + 1];
            let text = String::from_utf16_lossy(units);
            let bytes = crate::dlls::encode_ansi(&text);
            let n = bytes.len().min(2 * cap);
            buf[..n].copy_from_slice(&bytes[..n]);
            buf
        }
    }

    /// Recopie dans le StringBuilder le texte que le code natif a écrit.
    fn builder_read_back(&mut self, obj: *mut u8, buf: &[u8], unicode: bool) {
        let Some((chars_slot, len_slot)) = self.builder_fields(obj) else {
            return;
        };
        let arr = unsafe { *(chars_slot as *const *mut u8) };
        if arr.is_null() {
            return;
        }
        let cap = unsafe { *(arr as *const u64) as usize };
        let units: Vec<u16> = if unicode {
            buf.as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .take_while(|&u| u != 0)
                .collect()
        } else {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            crate::dlls::decode_ansi(&buf[..end])
                .encode_utf16()
                .collect()
        };
        let n = units.len().min(cap);
        unsafe {
            std::ptr::copy_nonoverlapping(units.as_ptr(), arr.add(8) as *mut u16, n);
            *(len_slot as *mut i32) = n as i32;
        }
    }

    /// Type `System.Runtime.InteropServices.SafeHandle` de notre mscorlib.
    fn safe_handle_type(&self) -> Option<TypeId> {
        types::with_types(|reg| reg.find_by_name("System.Runtime.InteropServices", "SafeHandle"))
    }

    /// Adresse du champ `handle` d'un objet qui dérive de SafeHandle.
    fn safe_handle_slot(&mut self, obj: *mut u8) -> Option<*mut u8> {
        let base = self.safe_handle_type()?;
        let actual = gc::type_of(obj)?;
        if !types::with_types(|reg| reg.is_subclass_of(actual, base)) {
            return None;
        }
        self.ensure_layout(base);
        let (fields, def) = types::with_types(|reg| {
            let t = reg.get(base)?;
            Some((t.fields.clone(), t.def?))
        })?;
        let (asm, _) = def;
        let offset = fields.iter().find_map(|f| {
            let a = self.assembly_at(asm);
            (a.get_string(a.get_field(f.metadata_row).name) == "handle").then_some(f.offset)
        })?;
        Some(unsafe { obj.add(offset) })
    }

    /// Retour P/Invoke d'un type SafeHandle : l'objet est créé par son
    /// constructeur sans argument (qui fixe la propriété du handle), puis
    /// reçoit le handle natif (#2019). `None` pour tout autre type.
    fn wrap_safe_handle(
        &mut self,
        asm: usize,
        ret: &ElementType,
        gen: &Gen,
        raw: u64,
    ) -> Result<Option<Value>, ClrException> {
        if !matches!(ret, ElementType::Class(_)) {
            return Ok(None);
        }
        let Some(base) = self.safe_handle_type() else {
            return Ok(None);
        };
        let id = self.resolve_sig(asm, ret, gen);
        if !types::with_types(|reg| reg.is_subclass_of(id, base)) {
            return Ok(None);
        }
        self.ensure_layout(id);
        let (size, ctor) = types::with_types(|reg| {
            let t = reg.get(id);
            (
                t.map_or(types::EXTERNAL_OBJECT_SIZE, |t| t.instance_size),
                t.and_then(|t| {
                    t.methods
                        .iter()
                        .find(|m| m.name == ".ctor" && m.param_count == 0)
                        .map(|m| (m.assembly, Token(m.token).rid()))
                }),
            )
        });
        let obj = gc::with_gc(|gc| gc.alloc(id, size.max(16)));
        let pinned = self.pins.len();
        self.pins.push(Value::Ref(obj));
        if let Some((a, row)) = ctor {
            if let super::il::ExecResult::Exception(e) =
                self.execute_in(a, row, vec![Value::Ref(obj)], gen.clone())
            {
                self.pins.truncate(pinned);
                return Err(e);
            }
        }
        if let Some(slot) = self.safe_handle_slot(obj) {
            unsafe { *(slot as *mut u64) = raw };
        }
        self.pins.truncate(pinned);
        Ok(Some(Value::Ref(obj)))
    }
}
