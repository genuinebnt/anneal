//! Phase 2, the scan: one left-to-right pass over a block's text. It pushes text, code spans, autolinks and breaks,
//! puts delimiter runs on the stack, and on each `]` looks for an inline link or a reference.

use std::collections::HashMap;

use crate::ast::{Inline, Refs};
use crate::inline::nodes::{Bracket, Delim, IK, Inl, convert};
use crate::links::{entity, is_punct, link_dest, link_label, link_title, normalize_label, skip_ws};
use crate::tick;

pub(crate) fn autolink(c: &[char], i: usize) -> Option<(String, String, usize)> {
    let mut j = i + 1;
    while j < c.len() && c[j] != '>' && c[j] != '<' && !c[j].is_whitespace() && !c[j].is_control() {
        j += 1;
    }
    tick(j - i);
    if c.get(j) != Some(&'>') {
        return None;
    }
    let body: String = c[i + 1..j].iter().collect();
    if let Some((scheme, _)) = body.split_once(':')
        && (2..=32).contains(&scheme.len())
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    {
        return Some((body.clone(), body, j + 1));
    }
    let (local, domain) = body.split_once('@')?;
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    let local_ok = !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".!#$%&'*+/=?^_`{|}~-".contains(c));
    (local_ok && domain.split('.').all(label_ok)).then(|| (format!("mailto:{body}"), body, j + 1))
}

pub(crate) fn inlines(src: &str, refs: &Refs) -> Vec<Inline> {
    let c: Vec<char> = src.chars().collect();
    tick(c.len());
    // start positions of every backtick run, by length: finding a closing run is then a binary search, not a rescan
    let mut ticks: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '`' {
            let n = c[i..].iter().take_while(|x| **x == '`').count();
            ticks.entry(n).or_default().push(i);
            i += n;
        } else {
            i += 1;
        }
    }
    let mut s = Inl {
        n: vec![],
        d: vec![],
        d_tail: None,
    };
    s.new_node(IK::Root);
    let mut brackets: Vec<Bracket> = vec![];
    let mut link_floor = 0; // non-image brackets below this stack index are inactive (links cannot contain links)
    let mut text = String::new();
    let flush = |s: &mut Inl, text: &mut String| {
        if !text.is_empty() {
            s.push(0, IK::Text(std::mem::take(text)));
        }
    };
    let mut i = 0;
    while i < c.len() {
        tick(1);
        match c[i] {
            '\\' if c.get(i + 1) == Some(&'\n') => {
                flush(&mut s, &mut text);
                s.push(0, IK::Hard);
                i = skip_ws(&c, i + 2);
            }
            '\\' if c.get(i + 1).is_some_and(char::is_ascii_punctuation) => {
                text.push(c[i + 1]);
                i += 2;
            }
            '\n' => {
                let hard = text.ends_with("  ");
                text.truncate(text.trim_end_matches(' ').len());
                flush(&mut s, &mut text);
                s.push(0, if hard { IK::Hard } else { IK::Soft });
                i = skip_ws(&c, i + 1);
            }
            '`' => {
                let n = c[i..].iter().take_while(|x| **x == '`').count();
                let runs = ticks.get(&n).map_or(&[][..], Vec::as_slice);
                match runs.get(runs.partition_point(|p| *p < i + n)) {
                    Some(&end) => {
                        tick(end - i);
                        let mut code: String = c[i + n..end]
                            .iter()
                            .map(|x| if *x == '\n' { ' ' } else { *x })
                            .collect();
                        if code.len() >= 2
                            && code.starts_with(' ')
                            && code.ends_with(' ')
                            && code.chars().any(|x| x != ' ')
                        {
                            code = code[1..code.len() - 1].to_string();
                        }
                        flush(&mut s, &mut text);
                        s.push(0, IK::Code(code));
                        i = end + n;
                    }
                    None => {
                        text.extend(&c[i..i + n]);
                        i += n;
                    }
                }
            }
            '<' => match autolink(&c, i) {
                Some((dest, shown, next)) => {
                    flush(&mut s, &mut text);
                    let link = s.push(
                        0,
                        IK::Link {
                            dest,
                            title: String::new(),
                            image: false,
                        },
                    );
                    s.push(link, IK::Text(shown));
                    i = next;
                }
                None => {
                    text.push('<');
                    i += 1;
                }
            },
            '&' => match entity(&c[i..]) {
                Some((d, n)) => {
                    text += &d;
                    i += n;
                }
                None => {
                    text.push('&');
                    i += 1;
                }
            },
            ch @ ('*' | '_') => {
                let n = c[i..].iter().take_while(|x| **x == ch).count();
                tick(n);
                let before = if i == 0 { ' ' } else { c[i - 1] };
                let after = c.get(i + n).copied().unwrap_or(' ');
                let left = !after.is_whitespace()
                    && (!is_punct(after) || before.is_whitespace() || is_punct(before));
                let right = !before.is_whitespace()
                    && (!is_punct(before) || after.is_whitespace() || is_punct(after));
                let (can_open, can_close) = if ch == '*' {
                    (left, right)
                } else {
                    (
                        left && (!right || is_punct(before)),
                        right && (!left || is_punct(after)),
                    )
                };
                flush(&mut s, &mut text);
                let node = s.push(0, IK::Text(ch.to_string().repeat(n)));
                if can_open || can_close {
                    let id = s.d.len();
                    s.d.push(Delim {
                        node,
                        ch,
                        len: n,
                        orig: n,
                        can_open,
                        can_close,
                        prev: s.d_tail,
                        next: None,
                    });
                    if let Some(t) = s.d_tail {
                        s.d[t].next = Some(id);
                    }
                    s.d_tail = Some(id);
                }
                i += n;
            }
            '[' | '!' if c[i] == '[' || c.get(i + 1) == Some(&'[') => {
                let image = c[i] == '!';
                flush(&mut s, &mut text);
                let node = s.push(0, IK::Text(if image { "![".into() } else { "[".into() }));
                if let Some(b) = brackets.last_mut() {
                    b.has_inner_bracket = true;
                }
                i += 1 + image as usize;
                brackets.push(Bracket {
                    node,
                    image,
                    delim_bottom: s.d_tail,
                    text_start: i,
                    has_inner_bracket: false,
                });
            }
            ']' => {
                let close = i;
                i += 1;
                let Some(b) = brackets.pop() else {
                    text.push(']');
                    continue;
                };
                let active = b.image || brackets.len() >= link_floor;
                link_floor = link_floor.min(brackets.len());
                let target = if active {
                    link_target(&c, i, &b, close, refs)
                } else {
                    None
                };
                let Some((dest, title, next)) = target else {
                    text.push(']');
                    continue;
                };
                flush(&mut s, &mut text);
                // emphasis inside the link text is resolved first, so it cannot reach across the link boundary
                s.process_emphasis(b.delim_bottom);
                s.wrap(
                    b.node,
                    None,
                    IK::Link {
                        dest,
                        title,
                        image: b.image,
                    },
                );
                s.unlink(b.node);
                if !b.image {
                    link_floor = brackets.len();
                }
                i = next;
            }
            ch => {
                text.push(ch);
                i += 1;
            }
        }
    }
    flush(&mut s, &mut text);
    s.process_emphasis(None);
    convert(&s, 0, 0)
}
/// What follows a closing bracket: an inline `(dest "title")`, a full or collapsed reference, or a shortcut reference.
fn link_target(
    c: &[char],
    i: usize,
    b: &Bracket,
    close: usize,
    refs: &Refs,
) -> Option<(String, String, usize)> {
    if c.get(i) == Some(&'(') {
        let inline = || {
            let j = skip_ws(c, i + 1);
            let (dest, j) = if c.get(j) == Some(&')') {
                (String::new(), j)
            } else {
                link_dest(c, j)?
            };
            let k = skip_ws(c, j);
            let (title, k) = match link_title(c, k).filter(|_| k > j) {
                Some((t, after)) => (t, skip_ws(c, after)),
                None => (String::new(), k),
            };
            (c.get(k) == Some(&')')).then_some((dest, title, k + 1))
        };
        if let Some(r) = inline() {
            return Some(r);
        }
    }
    let own_label = || {
        (!b.has_inner_bracket && close - b.text_start <= 999)
            .then(|| c[b.text_start..close].iter().collect::<String>())
    };
    let (label, next) = match link_label(c, i) {
        Some((l, after)) if !l.trim().is_empty() => (l, after),
        Some((l, after)) if l.is_empty() => (own_label()?, after),
        _ => (own_label()?, i),
    };
    let (d, t) = refs.get(&normalize_label(&label))?;
    Some((d.clone(), t.clone(), next))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_of_three_and_intraword_underscores() {
        let refs = Refs::new();
        assert_eq!(
            inlines("*a **b** c*", &refs),
            [Inline::Emph(
                '*',
                vec![
                    Inline::Text("a ".into()),
                    Inline::Strong('*', vec![Inline::Text("b".into())]),
                    Inline::Text(" c".into()),
                ]
            )]
        );
        assert_eq!(
            inlines("snake_case_name", &refs),
            [Inline::Text("snake_case_name".into())]
        );
    }

    #[test]
    fn a_code_span_wins_over_emphasis_and_links() {
        let refs = Refs::new();
        assert_eq!(
            inlines("`*a* [b](c)`", &refs),
            [Inline::Code("*a* [b](c)".into())]
        );
    }
}
