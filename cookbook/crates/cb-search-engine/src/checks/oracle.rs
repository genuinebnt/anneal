//! The oracle: a brute-force matcher that shares no code with the index. The checks compare the index with it.

use std::collections::BTreeSet;

use crate::query::Expr;
use crate::text::{fold, tokenize};

// ---------- oracle (brute force, shares no index code) ----------

fn oracle_match(e: &Expr, tokens: &[String], text: &str) -> bool {
    match e {
        Expr::Empty => false,
        Expr::Term(t) => tokens.contains(t),
        Expr::Phrase(ts) => tokens.windows(ts.len()).any(|w| w == ts.as_slice()),
        Expr::Wild(p) => oracle_wildcard(&fold(text), p),
        Expr::And(a, b) => oracle_match(a, tokens, text) && oracle_match(b, tokens, text),
        Expr::Or(a, b) => oracle_match(a, tokens, text) || oracle_match(b, tokens, text),
        Expr::Not(a) => !oracle_match(a, tokens, text),
    }
}

/// A second wildcard matcher (a table over chars, with a `*` added at both ends), so the oracle does not call the code
/// that the index uses to verify candidates.
pub(crate) fn oracle_wildcard(text: &str, pattern: &str) -> bool {
    let pattern: Vec<char> = format!("*{pattern}*").chars().collect();
    // reach[i]: the first i pattern chars can match the text read so far
    let mut reach = vec![false; pattern.len() + 1];
    reach[0] = true;
    for i in 0..pattern.len() {
        reach[i + 1] = reach[i] && pattern[i] == '*';
    }
    for c in text.chars() {
        let mut next = vec![false; pattern.len() + 1];
        for (i, &p) in pattern.iter().enumerate() {
            next[i + 1] = if p == '*' {
                next[i] || reach[i + 1]
            } else {
                p == c && reach[i]
            };
        }
        reach = next;
    }
    reach[pattern.len()]
}

pub(crate) fn oracle_scan(docs: &[String], e: &Expr) -> BTreeSet<u32> {
    (0..docs.len() as u32)
        .filter(|&i| oracle_match(e, &tokenize(&docs[i as usize]), &docs[i as usize]))
        .collect()
}
