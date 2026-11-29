//! Checks of whole searches against the oracle: boolean queries, phrases, substrings and wildcards, and ranking
//! that does not change when the corpus is split into segments or merged back. Also the demo the binary prints.

use std::collections::{BTreeMap, BTreeSet};

use crate::checks::corpus::{Rng, VOCAB, gen_query};
use crate::checks::oracle::{oracle_scan, oracle_wildcard};
use crate::index::Index;
use crate::query::{QueryError, parse};
use crate::text::{fold, tokenize};

/// Five fixed and 400 random boolean queries give the same doc sets as the oracle. Returns how many matched something.
pub fn check_queries(idx: &Index, docs: &[String], rng: &mut Rng) -> usize {
    let mut non_empty = 0;
    let fixed = [
        "rust AND async",
        "rust OR tokio",
        "rust NOT async",
        "(rust OR tokio) AND NOT (lock OR pin)",
        "NOT NOT rust",
    ];
    let random: Vec<String> = (0..400).map(|_| gen_query(rng, 3)).collect();
    for q in fixed.iter().map(|s| s.to_string()).chain(random) {
        let expr = parse(&q).unwrap_or_else(|e| panic!("query {q:?} failed to parse: {e}"));
        let got = idx.eval(&expr);
        assert_eq!(got, oracle_scan(docs, &expr), "boolean mismatch for {q}");
        non_empty += usize::from(!got.is_empty());
    }
    non_empty
}

/// 300 phrases, half lifted from real documents, match exactly the documents that hold them. Returns how many matched.
pub fn check_phrases(idx: &Index, docs: &[String], rng: &mut Rng) -> usize {
    let mut hits = 0;
    for i in 0..300 {
        // Half the phrases are lifted from a real document (guaranteed hits), half are random word pairs.
        let words: Vec<String> = if i % 2 == 0 {
            let toks = tokenize(&docs[rng.below(docs.len())]);
            let start = rng.below(toks.len().saturating_sub(2).max(1));
            toks[start..(start + 2 + rng.below(2)).min(toks.len())].to_vec()
        } else {
            (0..2)
                .map(|_| VOCAB[rng.below(VOCAB.len())].to_string())
                .collect()
        };
        let got = idx.phrase_docs(&words);
        let naive: BTreeSet<u32> = (0..docs.len() as u32)
            .filter(|&d| {
                tokenize(&docs[d as usize])
                    .windows(words.len())
                    .any(|w| w == words.as_slice())
            })
            .collect();
        assert_eq!(got, naive, "phrase mismatch for {words:?}");
        hits += usize::from(!got.is_empty());
    }
    hits
}

/// Substrings and multi-piece wildcards against a scan and the oracle's own matcher. Returns the trigram filter's
/// precision: verified matches over candidates.
pub fn check_substrings(idx: &Index, docs: &[String], rng: &mut Rng) -> f64 {
    let lower: Vec<String> = docs.iter().map(|d| fold(d)).collect();
    let mut needles: Vec<String> = [
        "cast", "ast", "ord rin", "ing", "rust a", "xy", "é", "zzz", ", ",
    ]
    .map(String::from)
    .to_vec();
    for _ in 0..300 {
        let d = &lower[rng.below(lower.len())];
        let bounds: Vec<usize> = d.char_indices().map(|(i, _)| i).chain([d.len()]).collect();
        let (a, b) = (rng.below(bounds.len()), rng.below(bounds.len()));
        needles.push(d[bounds[a.min(b)]..bounds[a.max(b)]].to_string());
    }
    // two or three pieces cut from one text, in either order, against the independent matcher
    for _ in 0..300 {
        let d: Vec<char> = lower[rng.below(lower.len())].chars().collect();
        let pieces: Vec<String> = (0..2 + rng.below(2))
            .map(|_| {
                let a = rng.below(d.len());
                d[a..(a + 1 + rng.below(6)).min(d.len())].iter().collect()
            })
            .collect();
        let pattern = pieces.join("*");
        let want: BTreeSet<u32> = (0..lower.len() as u32)
            .filter(|&i| oracle_wildcard(&lower[i as usize], &pattern))
            .collect();
        assert_eq!(
            idx.wildcard(&pattern).1,
            want,
            "wildcard mismatch for {pattern:?}"
        );
    }
    let (mut cands, mut hits) = (0, 0);
    for n in &needles {
        let (c, got) = idx.wildcard(n);
        let want: BTreeSet<u32> = (0..lower.len() as u32)
            .filter(|&i| lower[i as usize].contains(n.as_str()))
            .collect();
        assert_eq!(got, want, "substring mismatch for {n:?}");
        assert!(c >= got.len(), "filter must never drop true matches");
        (cands, hits) = (cands + c, hits + got.len());
    }
    hits as f64 / cands.max(1) as f64 // precision of the trigram filter before verification
}

/// The same corpus in many small segments ranks exactly like one segment; after `merge_all` the one segment
/// left equals a freshly built one.
pub fn check_segments(docs: &[String], single: &Index, rng: &mut Rng) {
    let mut multi = Index::new(single.bm25);
    for chunk in docs.chunks(37) {
        multi.add_segment(chunk); // incremental: one small segment per batch
    }
    assert!(multi.segments.len() > 3);
    let queries = [
        "rust AND async",
        "\"memory ordering\"",
        "*cast* OR token",
        "NOT (rust OR tokio) AND lock",
        "future",
    ];
    let random: Vec<String> = (0..100).map(|_| gen_query(rng, 2)).collect();
    let all = queries
        .iter()
        .map(|s| s.to_string())
        .chain(random)
        .collect::<Vec<_>>();
    let compare = |a: &Index, b: &Index| {
        for q in &all {
            let (ra, rb) = (a.search(q, 10).unwrap(), b.search(q, 10).unwrap());
            assert_eq!(ra.len(), rb.len(), "{q}");
            for (x, y) in ra.iter().zip(&rb) {
                assert!(
                    x.doc == y.doc && (x.score - y.score).abs() < 1e-9,
                    "ranking differs for {q}"
                );
            }
        }
    };
    compare(single, &multi); // global statistics make segmentation invisible to ranking
    multi.merge_all();
    assert_eq!(multi.segments.len(), 1);
    assert_eq!(
        multi.segments[0], single.segments[0],
        "merged segment must equal a freshly built one"
    );
    compare(single, &multi);
}

/// The demo the binary prints: four queries with their match counts and top 3, and one parse error.
pub fn demo(idx: &Index, docs: &[String]) -> Vec<String> {
    let mut lines = vec![format!(
        "--- demo (BM25 k1={}, b={}) ---",
        idx.bm25.k1, idx.bm25.b
    )];
    for q in [
        "rust AND async",
        "\"memory ordering\" OR atomic",
        "*cast* AND NOT broadcast",
        "(tokio OR thread) NOT lock",
    ] {
        let total = idx.eval(&parse(q).unwrap()).len();
        lines.push(format!("query {q:?}: {total} matches, top 3:"));
        for h in idx.search(q, 3).unwrap() {
            let text: String = docs[h.doc as usize].chars().take(48).collect();
            lines.push(format!(
                "  doc {:>3}  score {:.3}  {text}...",
                h.doc, h.score
            ));
        }
    }
    lines.push(format!(
        "parse error example: {}",
        parse("(rust AND").unwrap_err()
    ));
    lines
}

/// The last checks of the run: a word in the corpus matches, one that is not matches nothing, and an unclosed
/// parenthesis is an unexpected end.
pub fn check_final(single: &Index) {
    let counts: BTreeMap<bool, usize> = [("rust", true), ("zzz", false)]
        .iter()
        .map(|(q, want)| (*want, single.eval(&parse(q).unwrap()).len()))
        .collect();
    assert!(counts[&true] > 0 && counts[&false] == 0);
    assert_eq!(
        parse("rust AND (async").unwrap_err(),
        QueryError::UnexpectedEnd
    );
}
