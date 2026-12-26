//! Display order for GDI text: Arabic joining and right-to-left reordering,
//! applied just before Xft draws or measures a line (#1364).
//!
//! Xft draws code points in the order it gets them, each in its stand-alone
//! form. A line holding Hebrew or Arabic is therefore turned into its visual
//! form here:
//!
//! 1. Arabic letters take their isolated, initial, medial or final
//!    presentation form (Unicode Arabic joining types, Presentation Forms-A
//!    and -B), lam + alef becoming the ligature.
//! 2. The line is reordered with a reduced Unicode bidirectional algorithm
//!    (UAX #9): strong L/R/AL, numbers EN/AN, rules W2, W4, W5, W7, N1, N2,
//!    I1, L1, L2 and L4 (bracket mirroring). Explicit embeddings and isolates
//!    are not handled; the paragraph is left to right, as GDI draws by
//!    default.
//!
//! Text without any right-to-left letter comes back untouched.

use std::borrow::Cow;

use super::usp10::is_rtl;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Class {
    L,
    R,
    /// Arabic letter.
    Al,
    En,
    An,
    /// Separators that can sit inside a number (W4).
    Cs,
    /// Terminators that stick to a number (W5).
    Et,
    /// Combining mark: takes the class of the character before (W1).
    Nsm,
    Ws,
    On,
}

fn class(c: char) -> Class {
    let u = c as u32;
    match u {
        0x30..=0x39 => Class::En,
        0x0660..=0x0669 | 0x066B | 0x066C => Class::An,
        0x06F0..=0x06F9 => Class::En,
        0x0591..=0x05BD | 0x05BF | 0x05C1 | 0x05C2 | 0x05C4 | 0x05C5 | 0x05C7 => Class::Nsm,
        0x064B..=0x065F
        | 0x0670
        | 0x06D6..=0x06DC
        | 0x06DF..=0x06E4
        | 0x06E7
        | 0x06E8
        | 0x06EA..=0x06ED => Class::Nsm,
        0x0300..=0x036F => Class::Nsm,
        0x0600..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Class::Al,
        _ if is_rtl(u) => Class::R,
        0x2C | 0x2E | 0x2F | 0x3A | 0xA0 | 0x2B | 0x2D => Class::Cs,
        0x23..=0x25 | 0xA2..=0xA5 | 0xB0 | 0xB1 | 0x20AC | 0x2030 => Class::Et,
        0x20 | 0x09 | 0x2000..=0x200A => Class::Ws,
        0x200E => Class::L,
        0x200F => Class::R,
        _ if c.is_alphabetic() => Class::L,
        _ => Class::On,
    }
}

/// Joining type and first presentation form (isolated; then final, initial,
/// medial follow). `dual` letters join on both sides, the others only to
/// the letter before them.
fn arabic_forms(c: char) -> Option<(u32, bool)> {
    let u = c as u32;
    let r = |base| Some((base, false));
    let d = |base| Some((base, true));
    match u {
        0x0622 => r(0xFE81),
        0x0623 => r(0xFE83),
        0x0624 => r(0xFE85),
        0x0625 => r(0xFE87),
        0x0626 => d(0xFE89),
        0x0627 => r(0xFE8D),
        0x0628 => d(0xFE8F),
        0x0629 => r(0xFE93),
        0x062A..=0x062E => d(0xFE95 + (u - 0x062A) * 4),
        0x062F..=0x0632 => r(0xFEA9 + (u - 0x062F) * 2),
        0x0633..=0x063A => d(0xFEB1 + (u - 0x0633) * 4),
        0x0641..=0x0647 => d(0xFED1 + (u - 0x0641) * 4),
        0x0648 => r(0xFEED),
        0x0649 => r(0xFEEF),
        0x064A => d(0xFEF1),
        0x067E => d(0xFB56),
        0x0686 => d(0xFB7A),
        0x0698 => r(0xFB8A),
        0x06A9 => d(0xFB8E),
        0x06AF => d(0xFB92),
        0x06CC => d(0xFBFC),
        _ => None,
    }
}

fn transparent(c: char) -> bool {
    class(c) == Class::Nsm
}

/// Tatweel (and ZWJ) join on both sides without changing shape.
fn join_causing(c: char) -> bool {
    matches!(c as u32, 0x0640 | 0x200D)
}

fn lam_alef(alef: char) -> Option<u32> {
    match alef as u32 {
        0x0622 => Some(0xFEF5),
        0x0623 => Some(0xFEF7),
        0x0625 => Some(0xFEF9),
        0x0627 => Some(0xFEFB),
        _ => None,
    }
}

/// Arabic letters in their contextual forms (logical order kept).
fn shape_arabic(text: &[char]) -> Vec<char> {
    let joins_next = |c: char| join_causing(c) || arabic_forms(c).is_some_and(|(_, dual)| dual);
    let joins_prev = |c: char| join_causing(c) || arabic_forms(c).is_some();
    let neighbour = |from: usize, step: isize| -> Option<char> {
        let mut i = from as isize + step;
        while i >= 0 && (i as usize) < text.len() {
            let c = text[i as usize];
            if !transparent(c) {
                return Some(c);
            }
            i += step;
        }
        None
    };
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let Some((base, dual)) = arabic_forms(c) else {
            out.push(c);
            i += 1;
            continue;
        };
        let prev = neighbour(i, -1).is_some_and(joins_next);
        // Lam then alef (marks between them are dropped from the ligature
        // pair but kept after it).
        if c == '\u{0644}' {
            let mut j = i + 1;
            while j < text.len() && transparent(text[j]) {
                j += 1;
            }
            if let Some(lig) = text.get(j).copied().and_then(lam_alef) {
                let form = lig + prev as u32;
                out.push(char::from_u32(form).unwrap_or(c));
                out.extend_from_slice(&text[i + 1..j]);
                i = j + 1;
                continue;
            }
        }
        let next = dual && neighbour(i, 1).is_some_and(joins_prev);
        let offset = match (prev, next) {
            (true, true) => 3,
            (false, true) => 2,
            (true, false) => 1,
            (false, false) => 0,
        };
        out.push(char::from_u32(base + offset).unwrap_or(c));
        i += 1;
    }
    out
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        _ => c,
    }
}

/// Embedding levels of one line, left-to-right paragraph (level 0).
fn levels(text: &[char]) -> Vec<u8> {
    let n = text.len();
    let mut cls: Vec<Class> = text.iter().map(|&c| class(c)).collect();
    // W1: marks take the class before them (ON at the start).
    for i in 0..n {
        if cls[i] == Class::Nsm {
            cls[i] = if i == 0 { Class::On } else { cls[i - 1] };
        }
    }
    // W2: EN after an Arabic letter is AN. W3: AL is R.
    let mut last_strong = Class::L;
    for c in cls.iter_mut() {
        match *c {
            Class::L | Class::R | Class::Al => last_strong = *c,
            Class::En if last_strong == Class::Al => *c = Class::An,
            _ => {}
        }
    }
    for c in cls.iter_mut() {
        if *c == Class::Al {
            *c = Class::R;
        }
    }
    // W4: one separator between two numbers of the same kind.
    for i in 1..n.saturating_sub(1) {
        if cls[i] == Class::Cs
            && cls[i - 1] == cls[i + 1]
            && matches!(cls[i - 1], Class::En | Class::An)
        {
            if cls[i - 1] == Class::En || text[i] == ',' || text[i] == '.' || text[i] == ':' {
                cls[i] = cls[i - 1];
            }
        }
    }
    // W5: terminators next to European numbers.
    for i in 0..n {
        if cls[i] == Class::Et {
            let mut j = i;
            while j < n && cls[j] == Class::Et {
                j += 1;
            }
            let near = (i > 0 && cls[i - 1] == Class::En) || (j < n && cls[j] == Class::En);
            if near {
                for c in &mut cls[i..j] {
                    *c = Class::En;
                }
            }
        }
    }
    // W6: what is left of separators and terminators is neutral.
    for c in cls.iter_mut() {
        if matches!(*c, Class::Cs | Class::Et) {
            *c = Class::On;
        }
    }
    // W7: EN after L (or at the start, the paragraph being L) is L.
    let mut last_strong = Class::L;
    for c in cls.iter_mut() {
        match *c {
            Class::L | Class::R => last_strong = *c,
            Class::En if last_strong == Class::L => *c = Class::L,
            _ => {}
        }
    }
    // N1/N2: neutrals between two strong sides of the same direction take
    // it (numbers count as R), otherwise the paragraph direction (L).
    let strong = |c: Class| match c {
        Class::L => Some(false),
        Class::R | Class::En | Class::An => Some(true),
        _ => None,
    };
    let mut i = 0;
    while i < n {
        if strong(cls[i]).is_some() {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && strong(cls[i]).is_none() {
            i += 1;
        }
        let before = if start == 0 {
            false
        } else {
            strong(cls[start - 1]).unwrap_or(false)
        };
        let after = if i == n {
            false
        } else {
            strong(cls[i]).unwrap_or(false)
        };
        let rtl = before && after;
        for c in &mut cls[start..i] {
            *c = if rtl { Class::R } else { Class::L };
        }
    }
    // I1.
    let mut lv: Vec<u8> = cls
        .iter()
        .map(|c| match c {
            Class::R => 1,
            Class::En | Class::An => 2,
            _ => 0,
        })
        .collect();
    // L1: trailing whitespace goes back to the paragraph level.
    for i in (0..n).rev() {
        if matches!(text[i], ' ' | '\t') {
            lv[i] = 0;
        } else {
            break;
        }
    }
    lv
}

/// One line in display order.
fn visual_line(text: &[char]) -> Vec<char> {
    let shaped = shape_arabic(text);
    let lv = levels(&shaped);
    // Clusters: a base character and the marks after it move together.
    let mut clusters: Vec<(usize, usize)> = Vec::new();
    for (i, &c) in shaped.iter().enumerate() {
        match clusters.last_mut() {
            Some((_, end)) if transparent(c) && i > 0 => *end = i + 1,
            _ => clusters.push((i, i + 1)),
        }
    }
    let cl: Vec<u8> = clusters.iter().map(|&(s, _)| lv[s]).collect();
    let order = super::usp10::visual_order(&cl);
    let mut out = Vec::with_capacity(shaped.len());
    for k in order {
        let (s, e) = clusters[k];
        for &c in &shaped[s..e] {
            out.push(if cl[k] % 2 == 1 { mirror(c) } else { c });
        }
    }
    out
}

/// The string as it must be drawn left to right.
pub fn visual(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| is_rtl(c as u32)) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for (k, line) in text.split('\n').enumerate() {
        if k > 0 {
            out.push('\n');
        }
        let chars: Vec<char> = line.chars().collect();
        out.extend(visual_line(&chars));
    }
    Cow::Owned(out)
}

/// Same as [`visual`] on UTF-8 bytes (Xft takes bytes); invalid UTF-8 is
/// left alone.
pub fn visual_bytes(text: &[u8]) -> Cow<'_, [u8]> {
    match std::str::from_utf8(text) {
        Ok(s) => match visual(s) {
            Cow::Borrowed(_) => Cow::Borrowed(text),
            Cow::Owned(o) => Cow::Owned(o.into_bytes()),
        },
        Err(_) => Cow::Borrowed(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_text_is_untouched() {
        assert!(matches!(visual("Bonjour 123 (été)"), Cow::Borrowed(_)));
    }

    #[test]
    fn hebrew_is_reversed_and_digits_stay_ltr() {
        // Hebrew word followed by a number: the number belongs to the
        // right-to-left run and sits on its left, digits still left to right.
        assert_eq!(visual("Hébreu : שלום עולם 123"), "Hébreu : 123 םלוע םולש");
        assert_eq!(visual("שלום"), "םולש");
        assert_eq!(visual("abc שלום def"), "abc םולש def");
    }

    #[test]
    fn brackets_are_mirrored_in_rtl_runs() {
        assert_eq!(visual("(שלום)"), "(םולש)");
    }

    #[test]
    fn arabic_letters_are_joined() {
        // مرحبا: meem initial, reh final, hah initial, beh medial, alef final;
        // then reversed for display.
        let v: Vec<u32> = visual("مرحبا").chars().map(|c| c as u32).collect();
        assert_eq!(v, vec![0xFE8E, 0xFE92, 0xFEA3, 0xFEAE, 0xFEE3]);
    }

    #[test]
    fn lam_alef_ligature() {
        // بالعالم: the « لا » pair is one glyph; no character is lost besides it.
        let v: Vec<u32> = visual("لا").chars().map(|c| c as u32).collect();
        assert_eq!(v, vec![0xFEFB]);
        let v: Vec<u32> = visual("بلا").chars().map(|c| c as u32).collect();
        assert_eq!(v, vec![0xFEFC, 0xFE91]);
    }

    #[test]
    fn marks_stay_after_their_letter() {
        // Beh with fatha then alef: the fatha stays right after the beh glyph.
        let v: Vec<u32> = visual("بَا").chars().map(|c| c as u32).collect();
        assert_eq!(v, vec![0xFE8E, 0xFE91, 0x064E]);
    }

    #[test]
    fn lines_are_reordered_one_by_one() {
        assert_eq!(visual("שלום\nab"), "םולש\nab");
    }

    #[test]
    fn number_with_separator_stays_whole() {
        assert_eq!(visual("שלום 1.5"), "1.5 םולש");
    }
}
