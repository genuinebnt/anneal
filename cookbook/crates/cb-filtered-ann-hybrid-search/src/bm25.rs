//! BM25: an inverted index scored term-at-a-time, and a naive per-document oracle to check it against.

use std::collections::HashMap;
pub(crate) struct Bm25 {
    postings: HashMap<u32, Vec<(u32, u32)>>, // term -> [(doc, tf)] sorted by doc
    doc_len: Vec<u32>,
    avg_len: f64,
    n: usize,
}

const K1: f64 = 1.2;
const B: f64 = 0.75;
impl Bm25 {
    pub(crate) fn build(docs: &[Vec<u32>]) -> Self {
        let mut postings: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        for (d, toks) in docs.iter().enumerate() {
            let mut tf: HashMap<u32, u32> = HashMap::new();
            for t in toks {
                *tf.entry(*t).or_default() += 1;
            }
            for (t, c) in tf {
                postings.entry(t).or_default().push((d as u32, c));
            }
        }
        for p in postings.values_mut() {
            p.sort();
        }
        let doc_len: Vec<u32> = docs.iter().map(|d| d.len() as u32).collect();
        Bm25 {
            postings,
            avg_len: doc_len.iter().sum::<u32>() as f64 / docs.len() as f64,
            doc_len,
            n: docs.len(),
        }
    }
    fn idf(&self, df: usize) -> f64 {
        (1.0 + (self.n as f64 - df as f64 + 0.5) / (df as f64 + 0.5)).ln()
    }
    fn term_score(&self, tf: u32, df: usize, len: u32) -> f64 {
        let tf = tf as f64;
        self.idf(df) * tf * (K1 + 1.0) / (tf + K1 * (1.0 - B + B * len as f64 / self.avg_len))
    }
    /// Term-at-a-time scoring into an accumulator array; returns (doc, score) for docs with score > 0, best first.
    pub(crate) fn search(&self, query: &[u32], k: usize) -> Vec<(usize, f64)> {
        let mut acc = vec![0.0f64; self.n];
        let mut uniq = query.to_vec();
        uniq.sort();
        uniq.dedup();
        for t in uniq {
            if let Some(p) = self.postings.get(&t) {
                for &(d, tf) in p {
                    acc[d as usize] += self.term_score(tf, p.len(), self.doc_len[d as usize]);
                }
            }
        }
        let mut v: Vec<(usize, f64)> = acc.into_iter().enumerate().filter(|x| x.1 > 0.0).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(k);
        v
    }
}
pub(crate) fn bm25_oracle(docs: &[Vec<u32>], query: &[u32]) -> Vec<f64> {
    // recomputes everything from raw token lists: no postings, no shared helper except the formula's definition
    let n = docs.len() as f64;
    let avg = docs.iter().map(|d| d.len()).sum::<usize>() as f64 / n;
    let mut uniq = query.to_vec();
    uniq.sort();
    uniq.dedup();
    docs.iter()
        .map(|d| {
            uniq.iter()
                .map(|t| {
                    let tf = d.iter().filter(|x| *x == t).count() as f64;
                    let df = docs.iter().filter(|dd| dd.contains(t)).count() as f64;
                    if tf == 0.0 {
                        0.0
                    } else {
                        (1.0 + (n - df + 0.5) / (df + 0.5)).ln() * tf * (K1 + 1.0)
                            / (tf + K1 * (1.0 - B + B * d.len() as f64 / avg))
                    }
                })
                .sum()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_scores_equal_the_oracle_and_skip_docs_without_the_terms() {
        let docs = vec![
            vec![1, 2, 2, 3],
            vec![2, 4],
            vec![5, 5, 5],
            vec![1, 1, 6, 7, 8],
        ];
        let bm = Bm25::build(&docs);
        let q = [1, 2];
        let want = bm25_oracle(&docs, &q);
        let got = bm.search(&q, 10);
        assert_eq!(got.len(), 3, "doc 2 has neither term");
        for (d, s) in got {
            assert!((s - want[d]).abs() < 1e-12, "doc {d}");
        }
    }

    #[test]
    fn term_frequency_saturates() {
        let bm = Bm25::build(&[vec![1; 10], vec![2; 10]]);
        let (one, two, many) = (
            bm.term_score(1, 1, 10),
            bm.term_score(2, 1, 10),
            bm.term_score(100, 1, 10),
        );
        assert!(two > one && many > two);
        assert!(
            many < one * (K1 + 1.0),
            "a score never exceeds idf * (k1 + 1)"
        );
    }
}
