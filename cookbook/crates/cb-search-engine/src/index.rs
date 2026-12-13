//! The index: a list of segments plus the global statistics BM25 needs. Evaluation turns a query tree into a
//! sorted doc set; scoring uses statistics over ALL segments, so how the corpus is split never changes a score.

use std::collections::{BTreeSet, HashMap};

use crate::codec::{Posting, plain_size};
use crate::query::{Expr, QueryError, parse, positive_terms};
use crate::rank::{Bm25, Ranked, top_k};
use crate::segment::Segment;

pub struct Index {
    pub(crate) segments: Vec<Segment>,
    pub(crate) bm25: Bm25,
}

impl Index {
    pub fn new(bm25: Bm25) -> Index {
        Index {
            segments: Vec::new(),
            bm25,
        }
    }

    pub fn num_docs(&self) -> u32 {
        self.segments.last().map_or(0, Segment::end)
    }

    /// Incremental indexing: new documents become a new immutable segment.
    pub fn add_segment(&mut self, docs: &[String]) {
        let seg = Segment::build(self.num_docs(), docs);
        self.segments.push(seg);
    }

    /// Fold all segments into one (a real engine merges a few similar-sized ones at a time).
    pub fn merge_all(&mut self) {
        let mut it = std::mem::take(&mut self.segments).into_iter();
        if let Some(first) = it.next() {
            self.segments
                .push(it.fold(first, |acc, s| Segment::merge(&acc, &s)));
        }
    }

    fn doc_len(&self, id: u32) -> u32 {
        let seg = self
            .segments
            .iter()
            .find(|s| id >= s.base && id < s.end())
            .expect("doc id in range");
        seg.doc_len[(id - seg.base) as usize]
    }

    fn postings(&self, term: &str) -> Vec<Posting> {
        self.segments
            .iter()
            .flat_map(|s| s.postings(term))
            .collect()
    }

    fn all_docs(&self) -> BTreeSet<u32> {
        (0..self.num_docs()).collect()
    }

    pub(crate) fn phrase_docs(&self, terms: &[String]) -> BTreeSet<u32> {
        let lists: Vec<HashMap<u32, Vec<u32>>> = terms
            .iter()
            .map(|t| {
                self.postings(t)
                    .into_iter()
                    .map(|p| (p.doc, p.positions))
                    .collect()
            })
            .collect();
        let Some(first) = lists.first() else {
            return BTreeSet::new();
        };
        // A phrase matches where term i sits at position p + i; binary_search works because positions are sorted.
        first
            .iter()
            .filter(|(doc, starts)| {
                starts.iter().any(|&p| {
                    lists[1..].iter().zip(1u32..).all(|(l, i)| {
                        l.get(doc)
                            .is_some_and(|ps| ps.binary_search(&(p + i)).is_ok())
                    })
                })
            })
            .map(|(&doc, _)| doc)
            .collect()
    }

    /// Wildcard over all segments; also reports how many candidates the trigram filter let through.
    pub(crate) fn wildcard(&self, pattern: &str) -> (usize, BTreeSet<u32>) {
        let (mut cands, mut hits) = (0, BTreeSet::new());
        for s in &self.segments {
            let (c, h) = s.wildcard(pattern);
            cands += c;
            hits.extend(h);
        }
        (cands, hits)
    }

    pub(crate) fn eval(&self, e: &Expr) -> BTreeSet<u32> {
        match e {
            Expr::Empty => BTreeSet::new(),
            Expr::Term(t) => self.postings(t).iter().map(|p| p.doc).collect(),
            Expr::Phrase(ts) => self.phrase_docs(ts),
            Expr::Wild(p) => self.wildcard(p).1,
            Expr::And(a, b) => self.eval(a).intersection(&self.eval(b)).copied().collect(),
            Expr::Or(a, b) => self.eval(a).union(&self.eval(b)).copied().collect(),
            Expr::Not(a) => self.all_docs().difference(&self.eval(a)).copied().collect(),
        }
    }

    /// BM25 per term: idf * tf*(k1+1) / (tf + k1*(1 - b + b*len/avglen)). Statistics are GLOBAL (all segments),
    /// otherwise the same document would score differently depending on how the corpus was segmented.
    fn bm25_scores(&self, terms: &BTreeSet<String>, matched: &BTreeSet<u32>) -> HashMap<u32, f64> {
        let n = f64::from(self.num_docs());
        let total_len: u32 = self.segments.iter().flat_map(|s| s.doc_len.iter()).sum();
        let avg_len = f64::from(total_len) / n.max(1.0);
        let Bm25 { k1, b } = self.bm25;
        let mut scores: HashMap<u32, f64> = matched.iter().map(|&d| (d, 0.0)).collect();
        for term in terms {
            let list = self.postings(term);
            let idf = (1.0 + (n - list.len() as f64 + 0.5) / (list.len() as f64 + 0.5)).ln();
            for p in list {
                if let Some(s) = scores.get_mut(&p.doc) {
                    let tf = p.positions.len() as f64;
                    let norm = 1.0 - b + b * f64::from(self.doc_len(p.doc)) / avg_len;
                    *s += idf * tf * (k1 + 1.0) / (tf + k1 * norm);
                }
            }
        }
        scores
    }

    pub fn search(&self, query: &str, k: usize) -> Result<Vec<Ranked>, QueryError> {
        let expr = parse(query)?;
        let matched = self.eval(&expr);
        let mut terms = BTreeSet::new();
        positive_terms(&expr, false, &mut terms);
        let scores = self.bm25_scores(&terms, &matched);
        Ok(top_k(scores.into_iter(), k))
    }

    /// (compressed bytes, plain Vec<u32> bytes) over every posting list.
    pub fn posting_sizes(&self) -> (usize, usize) {
        let mut sizes = (0, 0);
        for s in &self.segments {
            for (term, bytes) in &s.terms {
                sizes.0 += bytes.len();
                sizes.1 += plain_size(&s.postings(term));
            }
        }
        sizes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(segments: &[&[&str]]) -> Index {
        let mut idx = Index::new(Bm25::new(1.2, 0.75));
        for docs in segments {
            idx.add_segment(&docs.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        }
        idx
    }

    #[test]
    fn doc_ids_continue_across_segments() {
        let idx = index(&[&["a b", "b c"], &["c d"]]);
        assert_eq!(idx.num_docs(), 3);
        assert_eq!(idx.eval(&parse("c").unwrap()), BTreeSet::from([1, 2]));
        assert_eq!(idx.eval(&parse("NOT c").unwrap()), BTreeSet::from([0]));
    }

    #[test]
    fn a_phrase_needs_consecutive_positions() {
        let idx = index(&[&["memory ordering", "ordering memory", "memory x ordering"]]);
        let words = ["memory".to_string(), "ordering".to_string()];
        assert_eq!(idx.phrase_docs(&words), BTreeSet::from([0]));
    }

    #[test]
    fn scores_do_not_depend_on_how_the_corpus_is_split() {
        let one = index(&[&["rust rust", "rust async", "tokio", "async"]]);
        let two = index(&[&["rust rust", "rust async"], &["tokio", "async"]]);
        let (a, b) = (
            one.search("rust OR async", 4).unwrap(),
            two.search("rust OR async", 4).unwrap(),
        );
        assert_eq!(a, b);
    }

    #[test]
    fn merge_all_leaves_one_segment() {
        let mut idx = index(&[&["a"], &["b"], &["c"]]);
        idx.merge_all();
        assert_eq!(idx.segments.len(), 1);
        assert_eq!(idx.num_docs(), 3);
        let mut empty = Index::new(Bm25::new(1.2, 0.75));
        empty.merge_all();
        assert_eq!(empty.num_docs(), 0);
    }
}
