//! A segment: an immutable index over a contiguous range of doc ids. It holds compressed positional postings per
//! term, a trigram index for substring search, and each document's length. Two adjacent segments merge into one
//! that is equal to a segment built from scratch.

use std::collections::{BTreeSet, HashMap};

use crate::codec::{Posting, decode_postings, encode_postings};
use crate::text::{fold, intersect_sorted, pieces, tokenize, wildcard_match};

// ---------- segment: immutable index over a contiguous range of doc ids ----------

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Segment {
    pub(crate) base: u32,                       // global id of the first doc
    pub(crate) doc_len: Vec<u32>,               // tokens per doc (for BM25 length normalisation)
    texts: Vec<String>, // lowercase text, needed to verify trigram candidates
    pub(crate) terms: HashMap<String, Vec<u8>>, // term -> compressed positional postings
    trigrams: HashMap<[u8; 3], Vec<u32>>, // byte trigram -> sorted global doc ids
}

impl Segment {
    pub(crate) fn build(base: u32, docs: &[String]) -> Segment {
        let mut seg = Segment {
            base,
            doc_len: Vec::new(),
            texts: Vec::new(),
            terms: HashMap::new(),
            trigrams: HashMap::new(),
        };
        let mut acc: HashMap<String, Vec<Posting>> = HashMap::new();
        for (i, text) in docs.iter().enumerate() {
            let id = base + i as u32;
            let tokens = tokenize(text);
            let mut by_term: HashMap<&str, Vec<u32>> = HashMap::new();
            for (pos, tok) in tokens.iter().enumerate() {
                by_term.entry(tok).or_default().push(pos as u32);
            }
            for (term, positions) in by_term {
                acc.entry(term.to_string())
                    .or_default()
                    .push(Posting { doc: id, positions });
            }
            let lower = fold(text);
            let tris: BTreeSet<[u8; 3]> = lower
                .as_bytes()
                .windows(3)
                .map(|w| [w[0], w[1], w[2]])
                .collect();
            for t in tris {
                seg.trigrams.entry(t).or_default().push(id); // ids arrive ascending
            }
            seg.doc_len.push(tokens.len() as u32);
            seg.texts.push(lower);
        }
        seg.terms = acc
            .into_iter()
            .map(|(t, l)| (t, encode_postings(&l)))
            .collect();
        seg
    }

    pub(crate) fn end(&self) -> u32 {
        self.base + self.doc_len.len() as u32
    }

    pub(crate) fn postings(&self, term: &str) -> Vec<Posting> {
        self.terms
            .get(term)
            .map(|b| decode_postings(b).expect("segment postings are self-produced"))
            .unwrap_or_default()
    }

    /// Merge two ADJACENT segments. Doc ranges are disjoint and ordered, so postings simply concatenate;
    /// we re-encode because the first delta of the second list must now be relative to the previous doc.
    pub(crate) fn merge(a: &Segment, b: &Segment) -> Segment {
        assert_eq!(a.end(), b.base, "only adjacent segments can merge");
        let mut m = a.clone();
        m.doc_len.extend(&b.doc_len);
        m.texts.extend(b.texts.iter().cloned());
        for (term, bytes) in &b.terms {
            let mut list = m.postings(term);
            list.extend(decode_postings(bytes).expect("valid postings"));
            m.terms.insert(term.clone(), encode_postings(&list));
        }
        for (tri, ids) in &b.trigrams {
            m.trigrams.entry(*tri).or_default().extend(ids);
        }
        m
    }

    /// Trigram filter then verify. Returns (#candidates after filtering, verified matches).
    pub(crate) fn wildcard(&self, pattern: &str) -> (usize, Vec<u32>) {
        let mut lists: Vec<Option<&Vec<u32>>> = Vec::new();
        for piece in pieces(pattern) {
            for w in piece.as_bytes().windows(3) {
                lists.push(self.trigrams.get(&[w[0], w[1], w[2]]));
            }
        }
        let mut cands: Vec<u32> = if lists.is_empty() {
            (self.base..self.end()).collect() // pieces shorter than 3 bytes: the index cannot help
        } else if lists.iter().any(Option::is_none) {
            Vec::new() // a required trigram occurs nowhere
        } else {
            let mut ls: Vec<&Vec<u32>> = lists.into_iter().flatten().collect();
            ls.sort_by_key(|l| l.len()); // start from the rarest trigram: smallest intermediate sets
            let mut acc = ls[0].clone();
            for l in &ls[1..] {
                acc = intersect_sorted(&acc, l);
            }
            acc
        };
        let n = cands.len();
        cands.retain(|&id| wildcard_match(&self.texts[(id - self.base) as usize], pattern));
        (n, cands)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn merging_adjacent_segments_equals_building_one() {
        let all = docs(&["rust async", "tokio rust", "pin rust rust", "broadcast"]);
        let (a, b) = (Segment::build(0, &all[..2]), Segment::build(2, &all[2..]));
        assert_eq!(Segment::merge(&a, &b), Segment::build(0, &all));
    }

    #[test]
    #[should_panic(expected = "only adjacent segments can merge")]
    fn segments_with_a_gap_between_them_do_not_merge() {
        let a = Segment::build(0, &docs(&["one"]));
        let b = Segment::build(5, &docs(&["two"]));
        Segment::merge(&a, &b);
    }

    #[test]
    fn postings_hold_every_position_of_a_term() {
        let s = Segment::build(10, &docs(&["rust is rust", "no match"]));
        let p = s.postings("rust");
        assert_eq!(
            p,
            [Posting {
                doc: 10,
                positions: vec![0, 2]
            }]
        );
        assert!(s.postings("missing").is_empty());
        assert_eq!(s.end(), 12);
    }

    #[test]
    fn the_trigram_filter_then_verify_finds_substrings_across_words() {
        let s = Segment::build(0, &docs(&["broad cast", "broadcast", "forecast"]));
        let (cands, hits) = s.wildcard("dcas");
        assert_eq!(hits, [1]);
        assert!(cands >= hits.len());
        // pieces shorter than three bytes: every document is a candidate, verification decides
        assert_eq!(s.wildcard("t").0, 3);
        assert_eq!(s.wildcard("zz*q").1, Vec::<u32>::new());
    }
}
