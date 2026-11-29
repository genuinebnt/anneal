//! The public API, used the way a reader would use it: index some documents, search, read the hits.

use search_engine::{Bm25, Index, MAX_TOKENS, QueryError};

fn docs(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|s| s.to_string()).collect()
}

#[test]
fn search_ranks_the_best_match_first() {
    let mut idx = Index::new(Bm25::new(1.2, 0.75));
    idx.add_segment(&docs(&[
        "tokio is an async runtime",
        "rust async rust async",
        "a book about cooking",
    ]));
    let hits = idx.search("rust AND async", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].doc(), 1);
    assert!(hits[0].score() > 0.0);
    let either: Vec<u32> = idx
        .search("async", 10)
        .unwrap()
        .iter()
        .map(|h| h.doc())
        .collect();
    assert_eq!(either, [1, 0], "more occurrences rank higher");
}

#[test]
fn segments_added_later_are_searched_too() {
    let mut idx = Index::new(Bm25::new(1.2, 0.75));
    idx.add_segment(&docs(&["first batch"]));
    idx.add_segment(&docs(&["second batch", "third"]));
    assert_eq!(idx.num_docs(), 3);
    let before = idx.search("batch", 10).unwrap();
    idx.merge_all();
    assert_eq!(
        idx.search("batch", 10).unwrap(),
        before,
        "merging changes nothing a search sees"
    );
}

#[test]
fn a_bad_query_is_an_error() {
    let idx = Index::new(Bm25::new(1.2, 0.75));
    assert_eq!(
        idx.search("\"open", 5).unwrap_err(),
        QueryError::UnterminatedQuote
    );
    assert_eq!(idx.search("(a", 5).unwrap_err(), QueryError::UnexpectedEnd);
    let long = "a ".repeat(MAX_TOKENS + 1);
    assert_eq!(
        idx.search(&long, 5).unwrap_err().to_string(),
        "query has more than 256 tokens"
    );
}

#[test]
fn wildcards_match_inside_words_but_add_no_score() {
    let mut idx = Index::new(Bm25::new(1.2, 0.75));
    idx.add_segment(&docs(&["broadcast", "forecast", "cast"]));
    let hits = idx.search("*cast*", 10).unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().all(|h| h.score() == 0.0));
}
