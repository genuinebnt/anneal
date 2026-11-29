//! Stage 3, the glob matcher behind KEYS, SCAN MATCH and PSUBSCRIBE. The pattern is compiled once into tokens,
//! then matched with the greedy-star two-pointer algorithm. A pattern like `*a*a*a*b` stays polynomial.

#[derive(Debug, Clone)]
enum Tok {
    Star,
    Any,
    Lit(u8),
    Class(bool, Vec<(u8, u8)>),
}

impl Tok {
    fn matches(&self, c: u8) -> bool {
        match self {
            Tok::Star => false,
            Tok::Any => true,
            Tok::Lit(x) => *x == c,
            Tok::Class(neg, ranges) => ranges.iter().any(|&(lo, hi)| lo <= c && c <= hi) != *neg,
        }
    }
}

/// Redis-style glob: `*  ?  [abc]  [a-z]  [^x]  \x`. Compiled once, matched with the classic greedy-star
/// two-pointer algorithm (O(n*m) worst case, never exponential).
pub(crate) struct Glob(Vec<Tok>);

impl Glob {
    pub(crate) fn new(p: &[u8]) -> Glob {
        let (mut toks, mut i) = (Vec::new(), 0);
        while i < p.len() {
            match p[i] {
                b'*' => {
                    if !matches!(toks.last(), Some(Tok::Star)) {
                        toks.push(Tok::Star)
                    }
                }
                b'?' => toks.push(Tok::Any),
                b'\\' if i + 1 < p.len() => {
                    i += 1;
                    toks.push(Tok::Lit(p[i]));
                }
                b'[' => {
                    i += 1;
                    let neg = p.get(i) == Some(&b'^');
                    if neg {
                        i += 1;
                    }
                    let mut ranges = Vec::new();
                    while i < p.len() && p[i] != b']' {
                        let mut lo = p[i];
                        if lo == b'\\' && i + 1 < p.len() {
                            i += 1;
                            lo = p[i];
                        }
                        if p.get(i + 1) == Some(&b'-') && i + 2 < p.len() && p[i + 2] != b']' {
                            ranges.push((lo.min(p[i + 2]), lo.max(p[i + 2])));
                            i += 3;
                        } else {
                            ranges.push((lo, lo));
                            i += 1;
                        }
                    }
                    toks.push(Tok::Class(neg, ranges));
                }
                c => toks.push(Tok::Lit(c)),
            }
            i += 1;
        }
        Glob(toks)
    }

    pub(crate) fn is_match(&self, s: &[u8]) -> bool {
        let t = &self.0;
        let (mut ti, mut si, mut star): (usize, usize, Option<(usize, usize)>) = (0, 0, None);
        while si < s.len() {
            match t.get(ti) {
                Some(Tok::Star) => {
                    star = Some((ti, si));
                    ti += 1;
                    continue;
                }
                Some(tok) if tok.matches(s[si]) => {
                    ti += 1;
                    si += 1;
                    continue;
                }
                _ => {}
            }
            match star {
                Some((st, ss)) => {
                    ti = st + 1;
                    si = ss + 1;
                    star = Some((st, ss + 1));
                }
                None => return false,
            }
        }
        t[ti.min(t.len())..].iter().all(|x| matches!(x, Tok::Star))
    }

    /// Exponential-time reference matcher, used only by the tests to cross-check `is_match`.
    pub(crate) fn is_match_slow(&self, s: &[u8]) -> bool {
        fn rec(t: &[Tok], s: &[u8]) -> bool {
            match t.first() {
                None => s.is_empty(),
                Some(Tok::Star) => (0..=s.len()).any(|i| rec(&t[1..], &s[i..])),
                Some(tok) => !s.is_empty() && tok.matches(s[0]) && rec(&t[1..], &s[1..]),
            }
        }
        rec(&self.0, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_negation_and_escapes() {
        let m = |p: &str, s: &str| Glob::new(p.as_bytes()).is_match(s.as_bytes());
        assert!(m("h[ae]llo", "hallo") && !m("h[ae]llo", "hillo"));
        assert!(m("h[^e]llo", "hallo") && !m("h[^e]llo", "hello"));
        assert!(m("user:[0-9]*", "user:42") && !m("user:[0-9]*", "user:x"));
        assert!(m("a\\*b", "a*b") && !m("a\\*b", "axb"));
        assert!(m("*", "") && !m("?", ""));
    }
}
