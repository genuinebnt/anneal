//! Sections 5 and 6: the BK-tree on random words, then the VP-tree on clustered 8-D vectors and on the same words.

use std::collections::HashSet;

use crate::bktree::BkTree;
use crate::metrics::{dist2, levenshtein};
use crate::rng::Rng;
use crate::vptree::VpTree;

/// The letters of the random words: ten, so words collide often enough to have neighbours.
const ALPHABET: &[u8; 10] = b"abcdefghij";

/// 30000 distinct random words of 5 to 8 letters, sorted. The BK-tree and the VP-tree both index them.
pub fn random_words(rng: &mut Rng) -> Vec<String> {
    // ---- 5. BK-tree
    let alphabet = ALPHABET;
    let mut set = HashSet::new();
    while set.len() < 30_000 {
        let len = 5 + rng.below(4) as usize;
        let w: String = (0..len)
            .map(|_| alphabet[rng.below(10) as usize] as char)
            .collect();
        set.insert(w);
    }
    let mut words: Vec<String> = set.into_iter().collect();
    words.sort();
    words
}

pub fn bk_tree(rng: &mut Rng, words: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let alphabet = ALPHABET;
    let mut bk = BkTree::new();
    for w in words {
        bk.insert(w);
    }
    assert_eq!(bk.words.len(), words.len());
    let (mut calls, mut matches) = (0u64, 0usize);
    for qn in 0..100 {
        let mut q = words[rng.below(words.len() as u64) as usize]
            .clone()
            .into_bytes();
        if qn % 2 == 1 {
            let p = rng.below(q.len() as u64) as usize; // a typo: substitute one letter
            q[p] = alphabet[rng.below(10) as usize];
        }
        let q = String::from_utf8(q).unwrap();
        let (mut got, c) = bk.query(&q, 2);
        got.sort();
        let want: Vec<String> = words
            .iter()
            .filter(|w| levenshtein(q.as_bytes(), w.as_bytes()) <= 2)
            .cloned()
            .collect();
        assert_eq!(got, want, "query {q}");
        calls += c;
        matches += got.len();
    }
    out.push(format!(
        "== BK-tree: {} words, radius 2: {:.0} distance evals per query vs {} brute force ({:.1} matches avg)",
        words.len(),
        calls as f64 / 100.0,
        words.len(),
        matches as f64 / 100.0
    ));
    assert!((calls as f64 / 100.0) < words.len() as f64 * 0.8);
    assert_eq!(levenshtein(b"kitten", b"sitting"), 3);
    out
}

pub fn vp_tree(rng: &mut Rng, words: &[String]) -> Vec<String> {
    let mut out = Vec::new();

    // ---- 6. VP-tree: Euclidean clusters in 8-D, and words under edit distance
    let dim = 8;
    let centers: Vec<Vec<f64>> = (0..12)
        .map(|_| (0..dim).map(|_| rng.unit() * 10.0).collect())
        .collect();
    let mut vecs = vec![];
    for i in 0..15_000 {
        let c = &centers[i % 12];
        for &cc in c.iter() {
            vecs.push(cc + (rng.unit() + rng.unit() + rng.unit() - 1.5) * 0.7);
        }
    }
    let vn_items = vecs.len() / dim;
    let ed = |a: usize, b: usize| {
        dist2(&vecs[a * dim..(a + 1) * dim], &vecs[b * dim..(b + 1) * dim]).sqrt()
    };
    let vp = VpTree::build((0..vn_items).collect(), &ed, rng);
    let mut calls = 0;
    for _ in 0..100 {
        let q: Vec<f64> = centers[rng.below(12) as usize]
            .iter()
            .map(|&c| c + (rng.unit() - 0.5) * 2.0)
            .collect();
        let qd = |i: usize| dist2(&vecs[i * dim..(i + 1) * dim], &q).sqrt();
        let (got, c) = vp.knn(&qd, 5);
        let mut all: Vec<(f64, usize)> = (0..vn_items).map(|i| (qd(i), i)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(got.iter().zip(&all).all(|(a, b)| (a.0 - b.0).abs() < 1e-12));
        calls += c;
    }
    out.push(format!(
        "== VP-tree (8-D clustered vectors, n = {vn_items}): 5-NN uses {:.0} distance evals vs {vn_items} brute force",
        calls as f64 / 100.0
    ));
    assert!((calls as f64 / 100.0) < vn_items as f64 * 0.5);
    let sub: Vec<&String> = words.iter().take(5000).collect();
    let wd = |a: usize, b: usize| levenshtein(sub[a].as_bytes(), sub[b].as_bytes()) as f64;
    let vpw = VpTree::build((0..sub.len()).collect(), &wd, rng);
    let mut wcalls = 0;
    for _ in 0..50 {
        let q = sub[rng.below(5000) as usize].as_bytes();
        let qd = |i: usize| levenshtein(q, sub[i].as_bytes()) as f64;
        let (got, c) = vpw.knn(&qd, 3);
        let mut all: Vec<f64> = (0..sub.len()).map(qd).collect();
        all.sort_by(|a, b| a.total_cmp(b));
        assert!(got.iter().zip(&all).all(|(a, b)| a.0 == *b));
        wcalls += c;
    }
    out.push(format!(
        "   same VP-tree code over strings (edit distance, n = 5000): 3-NN {:.0} distance evals per query",
        wcalls as f64 / 50.0
    ));
    out
}
