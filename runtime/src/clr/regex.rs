//! Primitives d'expressions régulières de la mscorlib Winlux (#733) : la
//! classe interne `System.Text.RegularExpressions.RegexNatif` compile et
//! cherche ici avec le moteur des scripts (`msi::script::regex`, dialecte
//! .NET). Toute l'API publique (`Regex`, `Match`, `Group`, remplacements,
//! découpage) est en C#.
//!
//! Les chaînes .NET sont en UTF-16 : chaque unité devient un caractère du
//! moteur (une demi-paire de substitution devient un caractère privé du
//! plan 15), si bien que les indices rendus sont ceux de la chaîne managée.

use std::collections::HashMap;
use std::sync::Mutex;

use super::bcl::{alloc_managed_string, alloc_string_array, managed_utf16};
use super::exceptions::ClrException;
use super::gc;
use super::il::{Interpreter, Value};
use super::types;
use crate::msi::script::regex::{Abort, Regex, DEFAULT_DEPTH};

/// Pile du fil qui mène une recherche : la profondeur permise
/// (DEFAULT_DEPTH) y tient, quelle que soit la pile du fil .NET appelant.
const SEARCH_STACK: usize = 256 << 20;

/// Le tableau managé : longueur à +0, données à +8.
const DATA: usize = 8;

struct Table {
    regexes: Vec<Regex>,
    /// Motif et options déjà compilés : même poignée.
    cache: HashMap<(Vec<char>, u32), usize>,
    last_error: String,
}

fn table() -> &'static Mutex<Table> {
    static T: std::sync::OnceLock<Mutex<Table>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        Mutex::new(Table {
            regexes: Vec::new(),
            cache: HashMap::new(),
            last_error: String::new(),
        })
    })
}

/// Unités UTF-16 → caractères du moteur, un pour un.
fn units_to_chars(units: &[u16]) -> Vec<char> {
    units
        .iter()
        .map(|&u| match char::from_u32(u32::from(u)) {
            Some(c) => c,
            None => char::from_u32(0xF0000 + u32::from(u) - 0xD800).unwrap(),
        })
        .collect()
}

fn arg_ref(args: &[Value], i: usize) -> *mut u8 {
    match args.get(i) {
        Some(Value::Ref(p)) => *p,
        _ => std::ptr::null_mut(),
    }
}

fn arg_i64(args: &[Value], i: usize) -> i64 {
    args.get(i).map_or(0, |v| v.as_i64())
}

fn int_array(values: &[i32]) -> Value {
    let arr = gc::with_gc(|gc| gc.alloc_array_of(types::TYPE_INT32, 4, values.len()));
    for (i, v) in values.iter().enumerate() {
        unsafe { *(arr.add(DATA + i * 4) as *mut i32) = *v };
    }
    Value::Ref(arr)
}

impl Interpreter {
    pub(super) fn regex_call(
        &mut self,
        namespace: &str,
        class: &str,
        name: &str,
        args: &[Value],
    ) -> Option<Result<Value, ClrException>> {
        if (namespace, class) != ("System.Text.RegularExpressions", "RegexNatif") {
            return None;
        }
        let mut t = table().lock().unwrap_or_else(|e| e.into_inner());
        Some(Ok(match name {
            // Compiler(motif, options) : poignée, ou -1 (voir Erreur()).
            "Compiler" => {
                let pattern = units_to_chars(&managed_utf16(arg_ref(args, 0)));
                let options = arg_i64(args, 1) as u32;
                let key = (pattern, options);
                if let Some(&h) = t.cache.get(&key) {
                    return Some(Ok(Value::I64(h as i64)));
                }
                match Regex::new_dotnet(&key.0, options) {
                    Ok(re) => {
                        t.regexes.push(re);
                        let h = t.regexes.len() - 1;
                        t.cache.insert(key, h);
                        Value::I64(h as i64)
                    }
                    Err(e) => {
                        t.last_error = e;
                        Value::I64(-1)
                    }
                }
            }
            "Erreur" => alloc_managed_string(&t.last_error),
            // Noms(h) : noms des groupes par numéro (« 0 », « 1 », « nom »…).
            "Noms" => match t.regexes.get(arg_i64(args, 0) as usize) {
                Some(re) => alloc_string_array(&re.names),
                None => Value::Null,
            },
            // Chercher(h, texte, debut, délai en ms ou -1) : [début,
            // longueur] par groupe (-1, 0 pour un groupe non capturé), ou
            // null sans correspondance.
            "Chercher" => {
                let Some(re) = t.regexes.get(arg_i64(args, 0) as usize) else {
                    return Some(Ok(Value::Null));
                };
                let text = units_to_chars(&managed_utf16(arg_ref(args, 1)));
                let from = (arg_i64(args, 2).max(0) as usize).min(text.len());
                let timeout = arg_i64(args, 3);
                let deadline = (timeout >= 0).then(|| {
                    std::time::Instant::now() + std::time::Duration::from_millis(timeout as u64)
                });
                // Sur un fil à part, à la pile connue : une recherche
                // profonde s'arrête à la garde au lieu de déborder.
                let re = re.clone();
                let text = &text;
                let found = std::thread::scope(|scope| {
                    std::thread::Builder::new()
                        .name("winlux-regex".into())
                        .stack_size(SEARCH_STACK)
                        .spawn_scoped(scope, move || {
                            re.find_guarded(text, from, DEFAULT_DEPTH, deadline)
                        })
                        .ok()
                        .and_then(|h| h.join().ok())
                });
                let found = match found {
                    Some(Ok(f)) => f,
                    Some(Err(Abort::Timeout)) => {
                        return Some(Err(ClrException::new(
                            "System.Text.RegularExpressions",
                            "RegexMatchTimeoutException",
                            "The regular expression search went over its time limit.",
                        )))
                    }
                    Some(Err(Abort::Depth)) | None => {
                        return Some(Err(ClrException::new(
                            "System",
                            "InsufficientExecutionStackException",
                            "The regular expression needs more backtracking than Winlux allows for one search.",
                        )))
                    }
                };
                match found {
                    None => Value::Null,
                    Some(caps) => {
                        let mut flat = Vec::with_capacity(caps.len() * 2);
                        for c in &caps {
                            match c {
                                Some((a, b)) => {
                                    flat.push(*a as i32);
                                    flat.push((*b - *a) as i32);
                                }
                                None => {
                                    flat.push(-1);
                                    flat.push(0);
                                }
                            }
                        }
                        int_array(&flat)
                    }
                }
            }
            _ => return None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::units_to_chars;

    #[test]
    fn regex_utf16_indices() {
        // Une paire de substitution garde ses deux indices.
        let units: Vec<u16> = "a😀b".encode_utf16().collect();
        let chars = units_to_chars(&units);
        assert_eq!(chars.len(), units.len());
        let re = crate::msi::script::regex::Regex::new_dotnet(&['b'], 0).unwrap();
        assert_eq!(re.find_at(&chars, 0).unwrap()[0], Some((3, 4)));
    }
}
