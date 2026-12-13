//! Phase 1, one line at a time: the cursor and the recognisers. `Cur` is a position in a line that knows about tab
//! stops, because a container prefix can consume part of a tab. The functions below it each recognise the start of
//! one kind of block: a fence, an ATX heading, a thematic break, a setext underline, an HTML block, a list marker.

use crate::tick;

/// A position in one line, aware of tab stops: a tab can be only PARTLY consumed by a container prefix.
#[derive(Clone, Copy)]
pub(crate) struct Cur<'a> {
    pub(crate) s: &'a str,
    pub(crate) off: usize,
    pub(crate) col: usize,
    pub(crate) partial_tab: bool,
}
impl<'a> Cur<'a> {
    pub(crate) fn byte(&self, i: usize) -> u8 {
        self.s.as_bytes().get(i).copied().unwrap_or(0)
    }
    /// (byte offset, column) of the next char that is not a space or tab.
    pub(crate) fn nonspace(&self) -> (usize, usize) {
        let (mut i, mut c) = (self.off, self.col);
        loop {
            match self.byte(i) {
                b' ' => c += 1,
                b'\t' => c += 4 - c % 4,
                _ => break,
            }
            i += 1;
        }
        tick(i - self.off);
        (i, c)
    }
    pub(crate) fn indent(&self) -> usize {
        self.nonspace().1 - self.col
    }
    pub(crate) fn blank(&self) -> bool {
        self.nonspace().0 == self.s.len()
    }
    pub(crate) fn advance_cols(&mut self, mut n: usize) {
        while n > 0 && self.off < self.s.len() {
            if self.byte(self.off) == b'\t' {
                let to_stop = 4 - self.col % 4;
                if to_stop > n {
                    self.col += n;
                    self.partial_tab = true;
                    return;
                }
                n -= to_stop;
                self.col += to_stop;
            } else {
                n -= 1;
                self.col += 1;
            }
            self.partial_tab = false;
            self.off += 1;
        }
    }
    pub(crate) fn skip_to_nonspace(&mut self) {
        let (i, c) = self.nonspace();
        self.off = i;
        self.col = c;
        self.partial_tab = false;
    }
    /// Skip `n` bytes of non-tab text (a marker).
    pub(crate) fn bump(&mut self, n: usize) {
        self.off += n;
        self.col += n;
    }
    pub(crate) fn optional_space(&mut self) {
        if matches!(self.byte(self.off), b' ' | b'\t') {
            self.advance_cols(1);
        }
    }
    pub(crate) fn rest(&self) -> String {
        if self.partial_tab {
            " ".repeat(4 - self.col % 4) + &self.s[self.off + 1..]
        } else {
            self.s[self.off..].to_string()
        }
    }
}

pub(crate) fn fence_start(s: &str) -> Option<(u8, usize, &str)> {
    let ch = *s.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = s.bytes().take_while(|b| *b == ch).count();
    let info = s[len..].trim();
    (len >= 3 && !(ch == b'`' && info.contains('`'))).then_some((ch, len, info))
}
pub(crate) fn atx(s: &str) -> Option<(u8, String)> {
    let n = s.bytes().take_while(|b| *b == b'#').count();
    if !(1..=6).contains(&n) || !matches!(s.as_bytes().get(n), None | Some(b' ' | b'\t')) {
        return None;
    }
    let mut body = s[n..].trim_matches([' ', '\t']);
    let stripped = body.trim_end_matches('#');
    if stripped.is_empty() || stripped.ends_with([' ', '\t']) {
        body = stripped.trim_end_matches([' ', '\t']);
    }
    Some((n as u8, body.to_string()))
}
pub(crate) fn thematic(s: &str) -> bool {
    let ch = s.bytes().next().unwrap_or(0);
    if !matches!(ch, b'*' | b'-' | b'_') {
        return false;
    }
    tick(s.len());
    s.bytes().all(|b| b == ch || b == b' ' || b == b'\t')
        && s.bytes().filter(|b| *b == ch).count() >= 3
}
pub(crate) fn setext(s: &str) -> Option<u8> {
    let t = s.trim_end_matches([' ', '\t']);
    let ch = t.bytes().next()?;
    ((ch == b'=' || ch == b'-') && t.bytes().all(|b| b == ch)).then_some(if ch == b'=' {
        1
    } else {
        2
    })
}
const BLOCK_TAGS: &str = " address article aside base basefont blockquote body caption center col colgroup dd details dialog dir div dl dt fieldset figcaption figure footer form frame frameset h1 h2 h3 h4 h5 h6 head header hr html iframe legend li link main menu menuitem nav noframes ol optgroup option p param search section summary table tbody td tfoot th thead title tr track ul ";
/// HTML-block-lite: start conditions 1 (raw text elements), 2 (comment) and 6 (known block tags).
pub(crate) fn html_start(s: &str) -> Option<u8> {
    let rest = s.strip_prefix('<')?;
    if rest.starts_with("!--") {
        return Some(2);
    }
    let closing = rest.starts_with('/');
    let name: String = rest
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .take(11)
        .collect::<String>()
        .to_ascii_lowercase();
    let after = &rest[(closing as usize + name.len()).min(rest.len())..];
    let ends = after.is_empty() || after.starts_with([' ', '\t', '>']);
    if !closing && ["script", "pre", "style", "textarea"].contains(&name.as_str()) && ends {
        return Some(1);
    }
    (!name.is_empty()
        && BLOCK_TAGS.contains(&format!(" {name} "))
        && (ends || after.starts_with("/>")))
    .then_some(6)
}
pub(crate) fn html_ends(kind: u8, line: &str) -> bool {
    match kind {
        1 => {
            let l = line.to_ascii_lowercase();
            ["</script>", "</pre>", "</style>", "</textarea>"]
                .iter()
                .any(|e| l.contains(e))
        }
        2 => line.contains("-->"),
        _ => false,
    }
}
/// (ordered, delimiter, start number, marker length)
pub(crate) fn list_marker(s: &str) -> Option<(bool, u8, u32, usize)> {
    let b = s.as_bytes();
    let (ordered, delim, start, len) = match b.first()? {
        c @ (b'-' | b'+' | b'*') => (false, *c, 1, 1),
        _ => {
            let n = b.iter().take(10).take_while(|c| c.is_ascii_digit()).count();
            if !(1..=9).contains(&n) || !matches!(b.get(n), Some(b'.' | b')')) {
                return None;
            }
            (true, b[n], s[..n].parse().ok()?, n + 1)
        }
    };
    matches!(b.get(len), None | Some(b' ' | b'\t')).then_some((ordered, delim, start, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atx_headings_drop_a_closing_run_of_hashes() {
        assert_eq!(atx("## Title ##"), Some((2, "Title".into())));
        assert_eq!(
            atx("# a#"),
            Some((1, "a#".into())),
            "a # glued to text stays"
        );
        assert_eq!(atx("####### seven"), None);
        assert_eq!(atx("#nospace"), None);
    }

    #[test]
    fn list_markers_need_a_space_and_at_most_nine_digits() {
        assert_eq!(list_marker("- a"), Some((false, b'-', 1, 1)));
        assert_eq!(list_marker("7) a"), Some((true, b')', 7, 2)));
        assert_eq!(list_marker("-a"), None);
        assert_eq!(list_marker("1234567890. a"), None);
    }

    #[test]
    fn a_container_prefix_can_consume_part_of_a_tab() {
        let mut cur = Cur {
            s: ">\tcode",
            off: 1,
            col: 1,
            partial_tab: false,
        };
        cur.advance_cols(1); // the optional space after `>` takes one column of the tab
        assert_eq!(
            cur.rest(),
            "  code",
            "the two columns left of the tab become spaces"
        );
    }
}
