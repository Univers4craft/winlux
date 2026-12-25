//! Invite interactive de `cmd.exe` (partie 6, #688), d'après la
//! documentation publique de `cmd` et de `prompt` : bannière, `%PROMPT%`
//! et ses codes `$`, suite de ligne `More? `, Ctrl+C.

/// Bannière affichée au démarrage sans `/c` ni `/k` (texte de Winlux).
pub const BANNER: &str = "Winlux cmd.exe [Version 10.0.19045]\n";

/// Invite par défaut.
pub const DEFAULT: &str = "$P$G";

/// Invite de suite d'une commande inachevée.
pub const MORE: &str = "More? ";

/// Texte de l'invite décrite par `spec` (valeur de `%PROMPT%`).
/// `cwd` : dossier courant au format Windows ; `depth` : profondeur de la
/// pile de `pushd`.
pub fn render(spec: &str, cwd: &str, depth: usize) -> String {
    let mut out = String::new();
    let mut chars = spec.chars();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        let Some(code) = chars.next() else {
            break;
        };
        match code.to_ascii_uppercase() {
            'A' => out.push('&'),
            'B' => out.push('|'),
            'C' => out.push('('),
            'F' => out.push(')'),
            'G' => out.push('>'),
            'L' => out.push('<'),
            'Q' => out.push('='),
            'S' => out.push(' '),
            '$' => out.push('$'),
            '_' => out.push('\n'),
            'E' => out.push('\x1b'),
            'H' => {
                out.pop();
            }
            'P' => out.push_str(cwd),
            'N' => out.push_str(cwd.get(..1).unwrap_or("")),
            'D' => out.push_str(&super::vars::dynamic("DATE", 0).unwrap_or_default()),
            'T' => out.push_str(&super::vars::dynamic("TIME", 0).unwrap_or_default()),
            'V' => out.push_str("Winlux cmd.exe [Version 10.0.19045]"),
            '+' => out.push_str(&"+".repeat(depth)),
            'M' => {}
            // Code inconnu : ignoré, comme les autres caractères après `$`.
            _ => {}
        }
    }
    out
}

/// La ligne lue demande-t-elle une suite (`^` final ou bloc ouvert) ?
/// Rend le texte accumulé à garder (sans le `^` final).
pub fn needs_more(text: &str) -> Option<String> {
    let trimmed = text.trim_end_matches(['\r', '\n']);
    let carets = trimmed.len() - trimmed.trim_end_matches('^').len();
    if carets % 2 == 1 {
        return Some(trimmed[..trimmed.len() - 1].to_string());
    }
    if super::batch::paren_depth(trimmed) > 0 {
        return Some(format!("{trimmed}\n"));
    }
    None
}

/// Ctrl+C : le signal arrête le programme lancé (même groupe de
/// processus), pas l'interpréteur. Un gestionnaire vide, et non
/// `SIG_IGN`, pour que les programmes lancés retrouvent le comportement
/// par défaut.
pub fn keep_alive_on_interrupt() {
    extern "C" fn nothing(_: libc::c_int) {}
    // SAFETY: sigaction avec une structure locale initialisée.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = nothing as extern "C" fn(libc::c_int) as usize;
        sa.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut sa.sa_mask);
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
    }
}
