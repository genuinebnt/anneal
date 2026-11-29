//! robots.txt, after the main rules of RFC 9309. The reader keeps the groups that name this crawler, or else the `*`
//! groups. A pattern matches a beginning of the path, with `*` for any bytes and a final `$` for the end. The longest
//! matching pattern wins, and Allow wins a tie. Anything unexpected (a cut file, an error answer) blocks everything.

pub(crate) const MAX_ROBOTS_BYTES: usize = 500 * 1024; // RFC 9309 asks for at least this much
const MAX_LINE: usize = 2048;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Rule {
    allow: bool,
    pattern: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Robots {
    AllowAll,
    DisallowAll,
    Rules(Vec<Rule>),
}

/// Rewrites a path or a pattern so that two spellings of the same thing compare equal. Escapes of letters, digits
/// and `-._~` are decoded. Other escapes keep their meaning and get capital hex digits. Bytes outside ASCII are escaped.
fn normalise(text: &[u8], is_pattern: bool) -> Vec<u8> {
    let hex = |b: u8| (b as char).to_digit(16);
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let b = text[i];
        let escape = match (
            b,
            text.get(i + 1).and_then(|c| hex(*c)),
            text.get(i + 2).and_then(|c| hex(*c)),
        ) {
            (b'%', Some(high), Some(low)) => Some((high * 16 + low) as u8),
            _ => None,
        };
        match escape {
            Some(v) if v.is_ascii_alphanumeric() || b"-._~".contains(&v) => out.push(v),
            Some(v) => out.extend_from_slice(format!("%{v:02X}").as_bytes()),
            // in a path, `*` and `$` are ordinary bytes; a rule names them as %2A and %24
            None if !is_pattern && (b == b'*' || b == b'$') => {
                out.extend_from_slice(format!("%{b:02X}").as_bytes())
            }
            // in a rule, only a final `$` is the end mark; an earlier one means the byte itself
            None if is_pattern && b == b'$' && i + 1 < text.len() => out.extend_from_slice(b"%24"),
            None if !b.is_ascii_graphic() => out.extend_from_slice(format!("%{b:02X}").as_bytes()),
            None => out.push(b),
        }
        i += if escape.is_some() { 3 } else { 1 };
    }
    out
}

/// Reads the groups that apply to `token`. If no group names it, reads the `*` groups.
pub(crate) fn parse_robots(file: &[u8], token: &str) -> Robots {
    if file.len() > MAX_ROBOTS_BYTES {
        // rules past the cut are unknown, so a cut file is never treated as the whole one
        return Robots::DisallowAll;
    }
    let file = file.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(file);
    let (mut ours, mut anyone) = (Vec::new(), Vec::new());
    let mut named = false;
    // Disallow rules from groups whose name only might be ours
    let mut doubtful = Vec::new();
    // which lists the current group feeds
    let (mut for_us, mut for_anyone, mut for_maybe) = (false, false, false);
    let mut group_has_rules = true;
    for line in file.split(|b| *b == b'\n' || *b == b'\r') {
        let line = line.split(|b| *b == b'#').next().unwrap_or_default();
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            continue;
        };
        let key = line[..colon].trim_ascii().to_ascii_lowercase();
        let value = line[colon + 1..].trim_ascii();
        match key.as_slice() {
            b"user-agent" => {
                if group_has_rules {
                    (for_us, for_anyone, for_maybe) = (false, false, false);
                    group_has_rules = false;
                }
                // `docbot/1.0` names docbot; `bot` and `docbot-images` do not
                let name = value
                    .split(|b| *b == b'/' || b.is_ascii_whitespace())
                    .next()
                    .unwrap_or_default();
                // RFC 9309 allows only letters, `_` and `-` in a name. `docbot*` and `docbot2.0` begin with ours
                // and go on with something else, so their Disallow rules are obeyed and their Allow rules are not
                let start = value
                    .split(|b| !(b.is_ascii_alphabetic() || *b == b'_' || *b == b'-'))
                    .next()
                    .unwrap_or_default();
                if name.eq_ignore_ascii_case(token.as_bytes()) {
                    for_us = true;
                    named = true;
                } else if start.eq_ignore_ascii_case(token.as_bytes()) {
                    for_maybe = true;
                }
                for_anyone |= name == b"*";
            }
            b"allow" | b"disallow" => {
                group_has_rules = true;
                if value.is_empty() || !(for_us || for_anyone || for_maybe) {
                    continue;
                }
                let allow = key == b"allow";
                if value.len() > MAX_LINE {
                    if allow {
                        continue; // dropping an Allow only makes us ask for less
                    }
                    return Robots::DisallowAll;
                }
                let rule = Rule {
                    allow,
                    pattern: normalise(value, true),
                };
                if for_us {
                    ours.push(rule.clone());
                }
                if for_maybe && !allow {
                    doubtful.push(rule.clone());
                }
                if for_anyone {
                    anyone.push(rule);
                }
            }
            _ => {} // other records, such as Sitemap, do not end a group
        }
    }
    let mut rules = if named { ours } else { anyone };
    // an extra Disallow can only block more
    rules.append(&mut doubtful);
    Robots::Rules(rules)
}

/// Whether `pattern` matches a beginning of `path`. `*` stands for any bytes. A final `$` pins the end.
pub(crate) fn rule_matches(pattern: &[u8], path: &[u8]) -> bool {
    let (pattern, to_end) = match pattern.strip_suffix(b"$") {
        Some(rest) => (rest, true),
        None => (pattern, false),
    };
    let mut pieces = pattern.split(|b| *b == b'*');
    let first = pieces.next().unwrap_or_default();
    let Some(mut rest) = path.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&[u8]> = pieces.collect();
    if pieces.is_empty() {
        return !to_end || rest.is_empty();
    }
    let last = if to_end { pieces.pop() } else { None };
    // taking each middle piece at its first place leaves the most room for the pieces after it
    for piece in pieces.into_iter().filter(|p| !p.is_empty()) {
        let Some(at) = rest.windows(piece.len()).position(|w| w == piece) else {
            return false;
        };
        rest = &rest[at + piece.len()..];
    }
    last.is_none_or(|last| rest.ends_with(last))
}

impl Robots {
    /// `path` is the path and query of the address, such as `/search?q=1`.
    pub(crate) fn allows(&self, path: &str) -> bool {
        if path == "/robots.txt" {
            return true;
        }
        match self {
            Robots::AllowAll => true,
            Robots::DisallowAll => false,
            Robots::Rules(rules) => {
                if path.len() > MAX_LINE {
                    return false;
                }
                let path = normalise(path.as_bytes(), false);
                // the longest matching pattern wins; between equals, Allow wins
                rules
                    .iter()
                    .filter(|r| rule_matches(&r.pattern, &path))
                    .max_by_key(|r| (r.pattern.len(), r.allow))
                    .is_none_or(|r| r.allow)
            }
        }
    }

    /// What to assume from the answer to the `/robots.txt` request, after the fetcher followed its redirects.
    /// `None` means no answer at all.
    pub(crate) fn from_answer(answer: Option<(u16, &[u8])>, token: &str) -> Robots {
        match answer {
            Some((200..=299, file)) => parse_robots(file, token),
            // the RFC lets a crawler go ahead on any 4xx; 401, 403 and 429 are refusals, so this one does not
            Some((401 | 403 | 429, _)) => Robots::DisallowAll,
            Some((400..=499, _)) => Robots::AllowAll,
            _ => Robots::DisallowAll,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_disallow_blocks_nothing() {
        let robots = parse_robots(b"User-agent: *\nDisallow:\n", "docbot");
        assert!(robots.allows("/anything"));
    }

    #[test]
    fn lines_it_does_not_read_do_not_end_a_group() {
        let file = b"User-agent: *\nCrawl-delay: 5\nDisallow: /x\n";
        assert!(!parse_robots(file, "docbot").allows("/x/y"));
    }

    #[test]
    fn a_middle_star_and_a_final_dollar_together() {
        assert!(rule_matches(b"/a*/b$", b"/a/x/b"));
        assert!(!rule_matches(b"/a*/b$", b"/a/x/b/c"));
    }
}
