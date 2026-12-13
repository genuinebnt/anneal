//! Link syntax that both phases need: entities, backslash escapes, link labels, destinations and titles, and the link
//! reference definition that phase 1 takes out of a paragraph.

use crate::tick;

pub(crate) fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation() || "¡¿·«»–—‘’‚“”„†‡•…‰′″‹›€£¥¢§¶©®°±×÷→←".contains(c)
}
/// `&name;`, `&#123;` or `&#x1F;` at the start of `s`: (decoded, length in chars).
pub(crate) fn entity(s: &[char]) -> Option<(String, usize)> {
    if s.first() != Some(&'&') {
        return None;
    }
    let semi = s.iter().take(34).position(|c| *c == ';')?;
    let body: String = s[1..semi].iter().collect();
    let decoded = if let Some(num) = body.strip_prefix('#') {
        let (digits, radix, max) = match num.strip_prefix(['x', 'X']) {
            Some(h) => (h, 16, 6),
            None => (num, 10, 7),
        };
        if digits.is_empty() || digits.len() > max || !digits.chars().all(|c| c.is_digit(radix)) {
            return None;
        }
        let v = u32::from_str_radix(digits, radix).ok()?;
        char::from_u32(v)
            .filter(|c| *c != '\0')
            .unwrap_or('\u{FFFD}')
            .to_string()
    } else {
        let table = [
            ("amp", "&"),
            ("lt", "<"),
            ("gt", ">"),
            ("quot", "\""),
            ("apos", "'"),
            ("nbsp", "\u{a0}"),
            ("copy", "©"),
            ("reg", "®"),
            ("AElig", "Æ"),
            ("Dcaron", "Ď"),
            ("frac34", "¾"),
            ("HilbertSpace", "ℋ"),
            ("DifferentialD", "ⅆ"),
            ("ClockwiseContourIntegral", "∲"),
            ("ngE", "≧̸"),
            ("auml", "ä"),
            ("ouml", "ö"),
            ("uuml", "ü"),
            ("mdash", "—"),
            ("ndash", "–"),
            ("hellip", "…"),
            ("trade", "™"),
            ("times", "×"),
        ];
        table.iter().find(|(n, _)| *n == body)?.1.to_string()
    };
    Some((decoded, semi + 1))
}
/// Resolve backslash escapes and entities (used for destinations, titles and info strings).
pub(crate) fn unescape(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        if c[i] == '\\' && c.get(i + 1).is_some_and(char::is_ascii_punctuation) {
            out.push(c[i + 1]);
            i += 2;
        } else if let Some((d, n)) = entity(&c[i..]) {
            out += &d;
            i += n;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}
pub(crate) fn skip_ws(c: &[char], mut i: usize) -> usize {
    let from = i;
    while matches!(c.get(i), Some(' ' | '\t' | '\n')) {
        i += 1;
    }
    tick(i - from);
    i
}
/// `[label]` at `i`: (raw inner text, index after `]`). At most 999 chars, no unescaped brackets.
pub(crate) fn link_label(c: &[char], i: usize) -> Option<(String, usize)> {
    if c.get(i) != Some(&'[') {
        return None;
    }
    let mut j = i + 1;
    while j < c.len() && j - i <= 1000 {
        tick(1);
        match c[j] {
            '\\' => j += 2,
            '[' => return None,
            ']' => return Some((c[i + 1..j].iter().collect(), j + 1)),
            _ => j += 1,
        }
    }
    None
}
pub(crate) fn normalize_label(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .to_uppercase()
}
pub(crate) fn link_dest(c: &[char], i: usize) -> Option<(String, usize)> {
    let mut j = i;
    if c.get(i) == Some(&'<') {
        j += 1;
        while j < c.len() {
            tick(1);
            match c[j] {
                '\\' => j += 2,
                '\n' | '<' => return None,
                '>' => return Some((unescape(&c[i + 1..j].iter().collect::<String>()), j + 1)),
                _ => j += 1,
            }
        }
        return None;
    }
    let mut open = 0;
    // only ASCII space and control characters end a bare destination (a non-breaking space is part of it)
    while j < c.len() && c[j] != ' ' && !c[j].is_ascii_control() {
        tick(1);
        match c[j] {
            '\\' if c.get(j + 1).is_some_and(char::is_ascii_punctuation) => j += 1,
            '(' => {
                open += 1;
                if open > 32 {
                    return None;
                }
            }
            ')' if open == 0 => break,
            ')' => open -= 1,
            _ => {}
        }
        j += 1;
    }
    (open == 0).then(|| (unescape(&c[i..j].iter().collect::<String>()), j))
}
pub(crate) fn link_title(c: &[char], i: usize) -> Option<(String, usize)> {
    let close = match c.get(i)? {
        '"' => '"',
        '\'' => '\'',
        '(' => ')',
        _ => return None,
    };
    let mut j = i + 1;
    while j < c.len() {
        tick(1);
        match c[j] {
            '\\' => j += 2,
            x if x == close => {
                return Some((unescape(&c[i + 1..j].iter().collect::<String>()), j + 1));
            }
            '(' if close == ')' => return None,
            _ => j += 1,
        }
    }
    None
}
/// Index just past the end of line if only spaces remain on it.
fn line_end(c: &[char], mut i: usize) -> Option<usize> {
    while matches!(c.get(i), Some(' ' | '\t')) {
        i += 1;
    }
    match c.get(i) {
        None => Some(i),
        Some('\n') => Some(i + 1),
        _ => None,
    }
}
pub(crate) fn ref_def(c: &[char], at: usize) -> Option<(String, String, String, usize)> {
    let (label, i) = link_label(c, at)?;
    if label.trim().is_empty() || c.get(i) != Some(&':') {
        return None;
    }
    let i = skip_ws(c, i + 1);
    if i >= c.len() {
        return None;
    }
    let (dest, after_dest) = link_dest(c, i)?;
    if dest.is_empty() && c[i] != '<' {
        return None;
    }
    let t = skip_ws(c, after_dest);
    if t > after_dest
        && let Some((title, after)) = link_title(c, t)
        && let Some(end) = line_end(c, after)
    {
        return Some((normalize_label(&label), dest, title, end));
    }
    // no (valid) title: the definition must end on the destination's line
    line_end(c, after_dest).map(|end| (normalize_label(&label), dest, String::new(), end))
}
