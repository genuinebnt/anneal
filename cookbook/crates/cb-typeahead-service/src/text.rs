//! Text: Unicode folding (case, accents, combining marks, whitespace), Damerau-Levenshtein (OSA) edit distance with
//! an early exit, padded character trigrams, and `class_of`, the one rule that says whether and how a term matches
//! a query (prefix, infix or typo, with its distance).

pub(crate) fn fold(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ě' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' | 'ń' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'ý' | 'ÿ' => "y",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ł' => "l",
        'š' | 'ś' => "s",
        'ž' | 'ź' | 'ż' => "z",
        _ => return None,
    })
}

fn is_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Lowercase, strip accents via the table, drop combining marks (decomposed accents), collapse whitespace.
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if c.is_control() {
            continue; // never let input forge the '\u{1}' padding of the trigram index
        }
        // marks are dropped AFTER lowercasing: lowercasing a dotted capital I produces one
        for lc in c.to_lowercase().filter(|&l| !is_mark(l)) {
            last_space = false;
            match fold(lc) {
                Some(r) => out.push_str(r),
                None => out.push(lc),
            }
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Optimal-string-alignment (restricted Damerau-Levenshtein): insert, delete, substitute, swap adjacent = 1 edit each.
pub(crate) fn osa(a: &[char], b: &[char]) -> usize {
    osa_max(a, b, usize::MAX / 2)
}

/// Same, but gives up early: any result > `max` only means "more than max". Row minima cannot shrink (a swap reaches
/// back two rows at +1), so once the last two rows are all above the budget the answer is decided.
fn osa_max(a: &[char], b: &[char], max: usize) -> usize {
    let (n, m) = (a.len(), b.len());
    let w = m + 1;
    let mut buf = vec![0usize; 3 * w]; // rows i-2, i-1, i
    for j in 0..w {
        buf[w + j] = j;
    }
    let mut prev_min = 0;
    for i in 1..=n {
        let (r0, r1, r2) = (0, w, 2 * w);
        buf[r2] = i;
        let mut row_min = i;
        for j in 1..=m {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (buf[r1 + j] + 1)
                .min(buf[r2 + j - 1] + 1)
                .min(buf[r1 + j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(buf[r0 + j - 2] + 1);
            }
            buf[r2 + j] = v;
            row_min = row_min.min(v);
        }
        if row_min > max && prev_min >= max {
            return max + 1;
        }
        prev_min = row_min;
        buf.rotate_left(w); // (i-1, i, scratch) becomes (i-2, i-1, i)
    }
    buf[w + m]
}

/// Typo distance of query `q` to term `t`: the better of "whole term" and "the first |q| chars of the term" (so a typo in a
/// half-typed word can match, if enough trigrams survive: see `class_of`). Only values <= `max` are meaningful (the other variant may be skipped when it cannot fit).
pub(crate) fn fuzzy_within(q: &[char], t: &str, max: usize) -> Option<usize> {
    let tc: Vec<char> = t.chars().collect();
    let mut best = usize::MAX;
    if tc.len().abs_diff(q.len()) <= max {
        best = osa_max(q, &tc, max);
    }
    if tc.len() > q.len() {
        best = best.min(osa_max(q, &tc[..q.len()], max));
    }
    (best <= max).then_some(best)
}

/// Typo budget by query length. Queries shorter than 3 chars are prefix-only (no trigram to work with).
pub(crate) fn budget(len: usize) -> usize {
    match len {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    }
}

fn gram_key(a: char, b: char, c: char) -> u64 {
    ((a as u64) << 42) | ((b as u64) << 21) | c as u64
}

/// Distinct trigrams of `s`: `padded` adds two sentinel chars on each side so word starts/ends count too.
pub(crate) fn gram_set(s: &[char], padded: bool) -> Vec<u64> {
    let mut v: Vec<char> = Vec::with_capacity(s.len() + 4);
    if padded {
        v.extend(['\u{1}', '\u{1}']);
    }
    v.extend_from_slice(s);
    if padded {
        v.extend(['\u{1}', '\u{1}']);
    }
    let mut g: Vec<u64> = v.windows(3).map(|w| gram_key(w[0], w[1], w[2])).collect();
    g.sort_unstable();
    g.dedup();
    g
}

/// Minimum number of shared padded trigrams for a typo candidate (the q-gram lemma, floored at 2 to keep candidate sets small).
pub(crate) fn need_of(q: &[char]) -> usize {
    gram_set(q, true)
        .len()
        .saturating_sub(4 * budget(q.len()))
        .max(2)
}

/// How a term matched a query.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Prefix,
    Infix,
    Typo,
}

impl Kind {
    /// The name the HTTP answer uses: `prefix`, `infix` or `typo`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Prefix => "prefix",
            Kind::Infix => "infix",
            Kind::Typo => "typo",
        }
    }
}

/// THE matching predicate, written naively (no index). The trigram index is an accelerator for exactly this function,
/// the brute-force oracle calls it for every term, and cache invalidation uses it to ask "can term t affect query q?".
pub(crate) fn class_of(qn: &str, tnorm: &str) -> Option<(Kind, u8)> {
    if tnorm.starts_with(qn) {
        return Some((Kind::Prefix, 0));
    }
    let qc: Vec<char> = qn.chars().collect();
    if qc.len() < 3 {
        return None;
    }
    if tnorm.contains(qn) {
        return Some((Kind::Infix, 0));
    }
    let d = budget(qc.len());
    let dist = fuzzy_within(&qc, tnorm, d)?;
    let tc: Vec<char> = tnorm.chars().collect();
    let (gq, gt) = (gram_set(&qc, true), gram_set(&tc, true));
    let overlap = gq.iter().filter(|g| gt.binary_search(g).is_ok()).count();
    (overlap >= need_of(&qc)).then_some((Kind::Typo, dist as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_queries_match_by_prefix_only() {
        assert_eq!(class_of("ru", "rust"), Some((Kind::Prefix, 0)));
        assert_eq!(class_of("us", "rust"), None, "no infix under 3 chars");
        assert_eq!(class_of("ust", "rust"), Some((Kind::Infix, 0)));
    }

    #[test]
    fn the_typo_budget_grows_with_the_query() {
        assert_eq!((budget(2), budget(3), budget(5), budget(6)), (0, 1, 1, 2));
        assert_eq!(
            class_of("rsut", "rust"),
            Some((Kind::Typo, 1)),
            "a swap is one edit"
        );
        assert_eq!(
            class_of("rxyt", "rust"),
            None,
            "two edits is over the budget of a 4-char query"
        );
        assert_eq!(class_of("pythxn", "python"), Some((Kind::Typo, 1)));
    }

    #[test]
    fn folding_makes_one_key_of_every_spelling() {
        let keys = ["CAFE", "Café", "cafe\u{301}", "  cafe "].map(normalize);
        assert!(keys.iter().all(|k| k == "cafe"), "{keys:?}");
        assert_eq!(normalize("a \t\n b"), "a b", "whitespace collapses");
    }
}
