//! Series identity and selection. A series is a sorted label set; a [`Matcher`] is `=`, `!=`, `=~` or `!~` on one
//! label, with a tiny fully-anchored regex. A missing label has the value "", as in Prometheus.

pub(crate) type Labels = Vec<(String, String)>; // sorted by key, includes ("__name__", measurement)
pub(crate) fn labels(name: &str, tags: &[(&str, &str)]) -> Labels {
    let mut l: Labels = tags
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    l.push(("__name__".into(), name.into()));
    l.sort();
    l
}
pub(crate) fn label_value<'a>(l: &'a Labels, name: &str) -> &'a str {
    l.iter()
        .find(|(k, _)| k == name)
        .map_or("", |(_, v)| v.as_str())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Quant {
    One,
    Star,
    Plus,
    Opt,
}
/// A tiny fully-anchored regex: literals, `.`, `*` `+` `?` on one atom, top-level `|`, `\` escapes. No groups or classes
/// (a real engine uses the `regex` crate; the point here is the label-matcher semantics, not regex theory).
#[derive(Clone, Debug)]
pub(crate) struct Regex {
    alts: Vec<Vec<(Option<char>, Quant)>>,
}
impl Regex {
    pub(crate) fn new(pat: &str) -> Result<Regex, String> {
        let mut alts = vec![vec![]];
        let mut it = pat.chars();
        while let Some(c) = it.next() {
            let cur = alts.last_mut().unwrap();
            match c {
                '|' => alts.push(vec![]),
                '.' => cur.push((None, Quant::One)),
                '\\' => cur.push((Some(it.next().ok_or("dangling backslash")?), Quant::One)),
                '*' | '+' | '?' => {
                    let last = cur.last_mut().ok_or("quantifier without atom")?;
                    if last.1 != Quant::One {
                        return Err("stacked quantifier".into());
                    }
                    last.1 = match c {
                        '*' => Quant::Star,
                        '+' => Quant::Plus,
                        _ => Quant::Opt,
                    };
                }
                '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' => {
                    return Err(format!("unsupported {c:?}"));
                }
                c => cur.push((Some(c), Quant::One)),
            }
        }
        Ok(Regex { alts })
    }
    pub(crate) fn is_match(&self, s: &str) -> bool {
        let chars: Vec<char> = s.chars().collect();
        self.alts.iter().any(|a| Self::m(a, &chars))
    }
    fn m(seq: &[(Option<char>, Quant)], s: &[char]) -> bool {
        let Some(&(atom, q)) = seq.first() else {
            return s.is_empty();
        };
        let hit = !s.is_empty() && atom.is_none_or(|a| a == s[0]);
        match q {
            Quant::One => hit && Self::m(&seq[1..], &s[1..]),
            Quant::Opt => (hit && Self::m(&seq[1..], &s[1..])) || Self::m(&seq[1..], s),
            Quant::Star => Self::m(&seq[1..], s) || (hit && Self::m(seq, &s[1..])),
            Quant::Plus => hit && (Self::m(&seq[1..], &s[1..]) || Self::m(seq, &s[1..])),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    Eq,
    Neq,
    Re,
    Nre,
}
#[derive(Clone, Debug)]
pub(crate) struct Matcher {
    pub(crate) name: String,
    op: Op,
    value: String,
    re: Option<Regex>,
}
impl Matcher {
    pub(crate) fn new(name: &str, op: Op, value: &str) -> Result<Matcher, String> {
        let re = matches!(op, Op::Re | Op::Nre)
            .then(|| Regex::new(value))
            .transpose()?;
        Ok(Matcher {
            name: name.into(),
            op,
            value: value.into(),
            re,
        })
    }
    /// A missing label has the value "" (so `dc!="a"` also selects series without `dc`), as in Prometheus.
    pub(crate) fn matches(&self, v: &str) -> bool {
        match self.op {
            Op::Eq => v == self.value,
            Op::Neq => v != self.value,
            Op::Re => self.re.as_ref().unwrap().is_match(v),
            Op::Nre => !self.re.as_ref().unwrap().is_match(v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_sets_are_sorted_and_carry_the_name() {
        let l = labels("cpu", &[("zone", "z1"), ("host", "h0")]);
        let keys: Vec<&str> = l.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["__name__", "host", "zone"]);
        assert_eq!(label_value(&l, "__name__"), "cpu");
        assert_eq!(label_value(&l, "dc"), "", "a missing label reads as empty");
    }

    #[test]
    fn a_negative_regex_matcher_selects_series_without_the_label() {
        let m = Matcher::new("dc", Op::Nre, "a|b").unwrap();
        assert!(m.matches("") && m.matches("c") && !m.matches("a"));
        assert!(
            Matcher::new("dc", Op::Re, "[ab]").is_err(),
            "classes are unsupported"
        );
    }
}
