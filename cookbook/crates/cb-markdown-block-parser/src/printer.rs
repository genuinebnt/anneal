//! The normalising Markdown printer. Indented code becomes fenced, setext headings become ATX when they fit, and
//! reference links become inline links. Its promise: `parse(print(parse(x))) == parse(x)`, and printing twice gives
//! the same text.

use std::fmt::Write as _;

use crate::ast::{Block, Inline, Kind};
use crate::inline::scan::autolink;
use crate::parse::parse;

/// Which literal `*` / `_` (numbered in printing order) to leave unescaped. See `printed_inlines`.
struct Bare<'a> {
    seen: usize,
    keep: &'a dyn Fn(usize) -> bool,
    /// How to write a hard break: `\` is punctuation and a space is not, so the choice can change how a neighbouring delimiter pairs.
    hard: &'static str,
}
/// Escape what could be read as syntax. `line_start` says whether `t` begins a line, where more characters are special.
fn escape_text(t: &str, line_start: bool, bare: &mut Bare, o: &mut String) {
    let digits = if line_start {
        t.bytes().take_while(u8::is_ascii_digit).count()
    } else {
        0
    };
    for (i, ch) in t.char_indices() {
        let special = "\\`*_[]<&!#".contains(ch)
            || (line_start && i == 0 && "-+=>~".contains(ch))
            || (digits > 0 && i == digits && (ch == '.' || ch == ')'));
        if ch == '\n' {
            o.push_str("&#10;");
            continue;
        }
        let mut leave = false;
        if ch == '*' || ch == '_' {
            leave = (bare.keep)(bare.seen);
            bare.seen += 1;
        }
        if special && !leave {
            o.push('\\');
        }
        o.push(ch);
    }
}
fn has_break(inl: &[Inline]) -> bool {
    inl.iter().any(|x| match x {
        Inline::Soft | Inline::Hard => true,
        Inline::Emph(_, k)
        | Inline::Strong(_, k)
        | Inline::Link { kids: k, .. }
        | Inline::Image { kids: k, .. } => has_break(k),
        Inline::Text(_) | Inline::Code(_) => false,
    })
}
/// Escaping is not always neutral: in `**o*.**` one literal `*` belongs to a delimiter run, and the pairing rules (flanking, rule of 3) depend on
/// the LENGTH of that run, so escaping it changes the meaning. No local rule gets this right, so the printer CHECKS its output by parsing it again
/// as a whole block (`wrap` turns the inline text into that block, which also catches a bare `*` that would start a list): first with everything
/// escaped, then with all literal delimiters bare, then with exactly one bare or exactly one escaped.
fn printed_block(want: &Kind, inl: &[Inline], wrap: impl Fn(String) -> String) -> String {
    let attempt = |keep: &dyn Fn(usize) -> bool, hard: &'static str| {
        let (mut text, mut bare) = (
            String::new(),
            Bare {
                seen: 0,
                keep,
                hard,
            },
        );
        print_inlines(inl, &mut bare, &mut text);
        (wrap(text), bare.seen)
    };
    let means_the_same = |s: &str| matches!(&parse(s).0[..], [b] if b.kind == *want);
    let (safe, literals) = attempt(&|_| false, "\\\n");
    if means_the_same(&safe) {
        return safe;
    }
    // bounded: at most 4 + 4 * MAX_SEARCH reparses of this one block
    const MAX_SEARCH: usize = 24;
    for hard in ["\\\n", "  \n"] {
        for all_bare in [false, true] {
            let candidate = attempt(&|_| all_bare, hard).0;
            if means_the_same(&candidate) {
                return candidate;
            }
        }
        for k in 0..literals.min(MAX_SEARCH) {
            for candidate in [attempt(&|n| n == k, hard).0, attempt(&|n| n != k, hard).0] {
                if means_the_same(&candidate) {
                    return candidate;
                }
            }
        }
    }
    safe
}
fn longest_run(s: &str, ch: char) -> usize {
    s.split(|c| c != ch).map(str::len).max().unwrap_or(0)
}
fn print_dest(dest: &str, title: &str, o: &mut String) {
    let quoted = |s: &str, special: &str, o: &mut String| {
        for ch in s.chars() {
            if ch == '\n' {
                o.push_str("&#10;");
                continue;
            }
            if special.contains(ch) {
                o.push('\\');
            }
            o.push(ch);
        }
    };
    o.push('(');
    if dest.is_empty() || dest.contains(|c: char| c.is_whitespace() || c.is_control()) {
        o.push('<');
        quoted(dest, "\\<>&", o);
        o.push('>');
    } else {
        quoted(dest, "\\()<>&", o);
    }
    if !title.is_empty() {
        o.push_str(" \"");
        quoted(title, "\\\"&", o);
        o.push('"');
    }
    o.push(')');
}
fn as_autolink(dest: &str, kids: &[Inline]) -> Option<String> {
    let [Inline::Text(shown)] = kids else {
        return None;
    };
    let source = format!("<{shown}>");
    let chars: Vec<char> = source.chars().collect();
    autolink(&chars, 0)
        .filter(|(d, _, next)| d == dest && *next == chars.len())
        .map(|_| source)
}
fn print_inlines(inl: &[Inline], bare: &mut Bare, o: &mut String) {
    for x in inl {
        match x {
            Inline::Text(t) => {
                let start = o.is_empty() || o.ends_with('\n');
                escape_text(t, start, bare, o);
            }
            Inline::Soft => o.push('\n'),
            Inline::Hard => o.push_str(bare.hard),
            Inline::Code(t) => {
                // the shortest backtick string that does not occur as a run inside (one pass: rescanning per candidate length is super-linear)
                let runs: std::collections::HashSet<usize> =
                    t.split(|c| c != '`').map(str::len).collect();
                let mut n = 1;
                while runs.contains(&n) {
                    n += 1;
                }
                let fence = "`".repeat(n);
                let pad = t.starts_with('`')
                    || t.ends_with('`')
                    || (t.starts_with(' ') && t.ends_with(' ') && t.chars().any(|c| c != ' '));
                let sp = if pad { " " } else { "" };
                write!(o, "{fence}{sp}{t}{sp}{fence}").unwrap();
            }
            Inline::Emph(d, k) | Inline::Strong(d, k) => {
                let m = d
                    .to_string()
                    .repeat(if matches!(x, Inline::Emph(..)) { 1 } else { 2 });
                o.push_str(&m);
                print_inlines(k, bare, o);
                o.push_str(&m);
            }
            Inline::Link { dest, title, kids }
                if title.is_empty() && as_autolink(dest, kids).is_some() =>
            {
                // `[x](x)` would be a bracket link, which may not sit inside another link; an autolink may
                o.push_str(&as_autolink(dest, kids).unwrap_or_default());
            }
            Inline::Link { dest, title, kids } | Inline::Image { dest, title, kids } => {
                o.push_str(if matches!(x, Inline::Image { .. }) {
                    "!["
                } else {
                    "["
                });
                print_inlines(kids, bare, o);
                o.push(']');
                print_dest(dest, title, o);
            }
        }
    }
}
/// `min_width`: a following HTML block keeps its own indentation, so list items must need MORE than that to continue, or they would absorb it.
fn print_block(b: &Block, min_width: usize, after_paragraph: bool) -> String {
    match &b.kind {
        Kind::Paragraph(i) => printed_block(&b.kind, i, |s| s),
        Kind::Heading(l, i) => printed_block(&b.kind, i, |s| {
            if has_break(i) {
                format!("{s}\n{}", if *l == 1 { "===" } else { "---" }) // only a setext heading can span lines
            } else {
                format!("{} {s}", "#".repeat(*l as usize))
                    .trim_end()
                    .to_string()
            }
        }),
        Kind::Break => "___".into(), // `---` could turn a paragraph into a heading, `***` after a `*` bullet changes meaning
        Kind::Code { info, text } => {
            let ch = if info.contains('`') { '~' } else { '`' };
            let fence = ch.to_string().repeat(3.max(longest_run(text, ch) + 1));
            let mut head = fence.clone();
            if info.starts_with(ch) {
                head.push(' ');
            }
            for c in info.chars() {
                if c == '\\' || c == '&' {
                    head.push('\\');
                }
                head.push(c);
            }
            format!("{head}\n{text}{fence}")
        }
        Kind::Html(t) => t.trim_end_matches('\n').to_string(),
        Kind::Quote(k) => prefix_lines(&print_blocks(k, false), "> ", "> "),
        Kind::List(l) => {
            let items: Vec<String> = l
                .items
                .iter()
                .enumerate()
                .map(|(n, it)| {
                    let marker = if l.meta.ordered {
                        format!("{}{}", l.meta.start as u64 + n as u64, l.meta.delim)
                    } else {
                        l.meta.delim.to_string()
                    };
                    let mut body = print_blocks(&it.blocks, l.meta.tight);
                    // A loose list normally shows it with a blank line. With ONE item holding fewer than two blocks there is nowhere to put
                    // one (the source got it from a definition that is gone by now), so write definitions that render as nothing.
                    if !l.meta.tight && l.items.len() == 1 && it.blocks.len() < 2 {
                        let invisible = "[//]: #";
                        body = if body.is_empty() {
                            format!("{invisible}\n\n{invisible}")
                        } else {
                            format!("{body}\n\n{invisible}")
                        };
                    }
                    if let Some(done) = it.task {
                        body = format!("[{}] {body}", if done { 'x' } else { ' ' });
                    }
                    // an empty item cannot interrupt a paragraph (it got here because definitions, now gone, were in it)
                    if body.is_empty() && n == 0 && after_paragraph {
                        body = "[//]: #".into();
                    }
                    let first = format!(
                        "{marker}{}",
                        " ".repeat(min_width.saturating_sub(marker.len()).clamp(1, 4))
                    );
                    prefix_lines(&body, &first, &" ".repeat(first.len()))
                })
                .collect();
            items.join(if l.meta.tight { "\n" } else { "\n\n" })
        }
    }
}
pub(crate) fn prefix_lines(body: &str, first: &str, rest: &str) -> String {
    if body.is_empty() {
        return first.trim_end().to_string();
    }
    body.split('\n')
        .enumerate()
        .map(|(i, line)| {
            let p = if i == 0 { first } else { rest };
            if line.is_empty() {
                p.trim_end().to_string()
            } else {
                format!("{p}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn print_blocks(blocks: &[Block], tight: bool) -> String {
    let mut out = String::new();
    for (i, b) in blocks.iter().enumerate() {
        let prev = i.checked_sub(1).map(|p| &blocks[p].kind);
        match (prev, &b.kind) {
            (None, _) => {}
            // Two lists of the same type were kept apart by something that printing drops (a definition): without it they would merge.
            (Some(Kind::List(x)), Kind::List(y))
                if (x.meta.ordered, x.meta.delim) == (y.meta.ordered, y.meta.delim) =>
            {
                out.push_str("\n\n[//]: #\n\n")
            }
            // a paragraph right after a quote would be read as its lazy continuation: end the quote's paragraph first
            (Some(Kind::Quote(_)), Kind::Paragraph(_)) if tight => out.push_str("\n>\n"),
            _ => out.push_str(if tight { "\n" } else { "\n\n" }),
        }
        let min_width = match blocks.get(i + 1).map(|n| &n.kind) {
            Some(Kind::Html(h)) => h.len() - h.trim_start_matches(' ').len() + 1,
            _ => 0,
        };
        out += &print_block(
            b,
            min_width,
            tight && matches!(prev, Some(Kind::Paragraph(_))),
        );
    }
    out
}
pub(crate) fn to_markdown(blocks: &[Block]) -> String {
    let s = print_blocks(blocks, false);
    if s.is_empty() { s } else { s + "\n" }
}

#[cfg(test)]
mod tests {
    use crate::{normalize, to_html};

    #[test]
    fn indented_code_becomes_fenced_and_setext_becomes_atx() {
        assert_eq!(normalize("    let x = 1;\n"), "```\nlet x = 1;\n```\n");
        assert_eq!(normalize("Title\n=====\n"), "# Title\n");
    }

    #[test]
    fn a_literal_star_is_escaped_so_it_stays_literal() {
        let printed = normalize("2 \\* 3 \\* 4\n");
        assert_eq!(to_html(&printed), "<p>2 * 3 * 4</p>\n");
    }
}
