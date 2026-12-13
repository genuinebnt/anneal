//! Checks of the parts on their own: BM25 on a hand-built corpus, the posting codec, and hostile input that an
//! earlier version accepted wrongly, panicked on or crashed on.

use std::collections::BTreeSet;

use crate::checks::corpus::Rng;
use crate::codec::{Posting, decode_postings, encode_postings, get_varint};
use crate::index::Index;
use crate::query::{MAX_TOKENS, QueryError, parse};
use crate::rank::{Bm25, Ranked};

// ---------- verification ----------

/// BM25 on four hand-written documents: more occurrences and a shorter document rank higher, and `b = 0`
/// turns the length effect off.
pub fn hand_built_bm25() {
    let docs: Vec<String> = [
        "rust rust cat",
        "rust dog cat",
        "rust dog cat bird fish",
        "dog cat",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut idx = Index::new(Bm25 { k1: 1.2, b: 0.75 });
    idx.add_segment(&docs);
    let hits = idx.search("rust", 10).unwrap();
    let order: Vec<u32> = hits.iter().map(|h| h.doc).collect();
    // doc0: tf=2, short; doc1: tf=1, short; doc2: tf=1 but longer => strictly decreasing scores.
    assert_eq!(
        order,
        vec![0, 1, 2],
        "more occurrences and shorter length must rank higher"
    );
    assert!(hits[0].score > hits[1].score && hits[1].score > hits[2].score);
    // b = 0 disables length normalisation: equal tf then ties, proving b controls the length effect.
    let mut flat = Index::new(Bm25 { k1: 1.2, b: 0.0 });
    flat.add_segment(&docs);
    let h = flat.search("rust", 10).unwrap();
    assert!((h[1].score - h[2].score).abs() < 1e-12);
}

/// 200 random posting lists round-trip exactly through the codec, and a list cut short is an error.
pub fn check_codec(rng: &mut Rng) {
    for _ in 0..200 {
        let (mut doc, mut list) = (rng.below(3) as u32, Vec::new());
        for _ in 0..rng.below(40) {
            let (mut p, mut positions) = (rng.below(5) as u32, Vec::new());
            for _ in 0..1 + rng.below(8) {
                positions.push(p);
                let span = if rng.below(10) == 0 { 100_000 } else { 30 };
                p += 1 + rng.below(span) as u32;
            }
            list.push(Posting { doc, positions });
            doc += 1 + rng.below(1000) as u32;
        }
        let bytes = encode_postings(&list);
        assert_eq!(
            decode_postings(&bytes).unwrap(),
            list,
            "postings must round-trip exactly"
        );
        if !bytes.is_empty() {
            assert!(decode_postings(&bytes[..bytes.len() - 1]).is_err() || list.is_empty());
        }
    }
}

/// Input that an earlier version accepted wrongly, panicked on or crashed on.
pub fn check_hostile_input() {
    for q in ["rust \"", "\"a\" \"", "\"", "\"a"] {
        assert_eq!(parse(q), Err(QueryError::UnterminatedQuote), "{q:?}");
    }
    let mut at = 0;
    assert!(
        get_varint(&[0xff, 0xff, 0xff, 0xff, 0x7f], &mut at).is_err(),
        "bits above 31 must not vanish"
    );
    let mut at = 0;
    assert_eq!(
        get_varint(&[0xff, 0xff, 0xff, 0xff, 0x0f], &mut at),
        Ok(u32::MAX)
    );
    assert!(
        decode_postings(&[2, 0xff, 0xff, 0xff, 0xff, 0x0f, 1, 0, 5, 1, 0]).is_err(),
        "doc overflow"
    );
    assert!(
        decode_postings(&[1, 0, 2, 0xff, 0xff, 0xff, 0xff, 0x0f, 5]).is_err(),
        "position overflow"
    );
    assert!(
        decode_postings(&[2, 3, 1, 0, 0, 1, 0]).is_err(),
        "the same doc twice"
    );
    assert!(
        decode_postings(&[1, 3, 2, 4, 0]).is_err(),
        "the same position twice"
    );
    assert!(
        decode_postings(&[1, 3, 0]).is_err(),
        "a posting without positions"
    );
    // each of these once overflowed the stack (which aborts the process)
    for q in [
        "(".repeat(200_000),
        "NOT ".repeat(200_000) + "a",
        "a ".repeat(200_000),
    ] {
        assert_eq!(parse(&q), Err(QueryError::TooLong));
    }
    let widest = "a ".repeat(MAX_TOKENS);
    let deepest = "NOT ".repeat(MAX_TOKENS - 1) + "a";
    let mut idx = Index::new(Bm25 { k1: 1.2, b: 0.75 });
    idx.add_segment(&[
        "rust a b c".to_string(),
        "rust rust".to_string(),
        "ΟΔΟΣΤΡΩΜΑ".to_string(),
    ]);
    assert!(idx.search(&widest, 3).is_ok() && idx.search(&deepest, 3).is_ok());
    assert_eq!(
        parse(&"a ".repeat(MAX_TOKENS + 1)),
        Err(QueryError::TooLong)
    );
    let twice = idx.search("NOT NOT rust", 3).unwrap();
    assert_eq!(
        twice,
        idx.search("rust", 3).unwrap(),
        "two NOTs cancel, in the scores too"
    );
    assert!(twice[0].score > 0.0);
    let found: Vec<u32> = idx
        .search("*ΟΔΟΣ*", 3)
        .unwrap()
        .iter()
        .map(|h| h.doc)
        .collect();
    assert_eq!(found, vec![2], "a capital sigma at the end of a needle");
    // a segment folds its pages one char at a time too: lowercased as a string, this page would end in the other sigma
    idx.add_segment(&["ΟΔΟΣ".to_string()]);
    assert_eq!(
        idx.wildcard("οδοσ").1,
        BTreeSet::from([2, 3]),
        "a page that ends in a capital sigma"
    );
    let nan = Ranked {
        score: f64::NAN,
        doc: 1,
    };
    assert!(
        nan == Ranked {
            score: f64::NAN,
            doc: 1
        }
    );
    assert!(
        Ranked { score: 0.0, doc: 1 }
            != Ranked {
                score: -0.0,
                doc: 1
            }
    );
}
