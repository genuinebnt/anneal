//! Text in, words out. `tokenize` makes the words the inverted index stores; `fold` lowercases text for substring
//! search. The wildcard helpers split a `*pattern*` into pieces and check a text against it, and
//! `intersect_sorted` is the merge step the trigram filter uses.

use std::cmp::Ordering;

// ---------- tokenizer ----------

/// Lowercase one char at a time, for substring search. `str::to_lowercase` looks at neighbours (a Greek capital sigma
/// becomes a different letter at the end of a word), so a lowercased needle could stop being part of the lowercased text.
pub(crate) fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Lowercase and split on every non-alphanumeric char. Working on `char`s (not bytes) keeps "café" one token.
pub(crate) fn tokenize(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

// ---------- wildcard / substring helpers ----------

/// `*` splits a pattern into literal pieces that must occur in order ("contains" semantics at both ends).
pub(crate) fn pieces(pattern: &str) -> Vec<&str> {
    pattern.split('*').filter(|p| !p.is_empty()).collect()
}

/// Verification step: the ground truth the trigram filter must never contradict.
pub(crate) fn wildcard_match(text: &str, pattern: &str) -> bool {
    let mut rest = text;
    for piece in pieces(pattern) {
        match rest.find(piece) {
            Some(i) => rest = &rest[i + piece.len()..],
            None => return false,
        }
    }
    true
}

pub(crate) fn intersect_sorted(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenize_lowercases_and_keeps_accented_words_whole() {
        assert_eq!(tokenize("Café, RUST-async!"), ["café", "rust", "async"]);
        assert!(tokenize(" ,.; ").is_empty());
    }

    #[test]
    fn fold_lowercases_one_char_at_a_time() {
        // str::to_lowercase turns a final capital sigma into the final form; fold keeps the plain one.
        assert_eq!("ΟΔΟΣ".to_lowercase(), "οδος");
        assert_eq!(fold("ΟΔΟΣ"), "οδοσ");
    }

    #[test]
    fn wildcard_pieces_must_occur_in_order() {
        assert!(wildcard_match("broadcast tokio", "cast*tok"));
        assert!(!wildcard_match("tokio broadcast", "cast*tok"));
        assert!(
            wildcard_match("anything", "**"),
            "no pieces matches every text"
        );
    }

    #[test]
    fn intersect_sorted_keeps_the_common_ids() {
        assert_eq!(intersect_sorted(&[1, 3, 5, 9], &[2, 3, 9, 10]), [3, 9]);
        assert!(intersect_sorted(&[], &[1]).is_empty());
    }
}
