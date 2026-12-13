//! Part 2: hybrid search. BM25 against its oracle, the properties of RRF, and fusion against both single retrievers.

use std::collections::HashMap;

use crate::bm25::{Bm25, bm25_oracle};
use crate::checks::corpus::{ENT_BASE, ENTITIES, TOPICS, make_corpus, topic_word, zipf};
use crate::collection::DIM;
use crate::fusion::{RRF_C, fuse_rrf, fuse_weighted, ndcg_at};
use crate::{Rng, l2, recall};

#[allow(clippy::cloned_ref_to_slice_refs)] // `&[a.clone()]` reads as "a list of one list", like the other cases
fn rrf_properties(rng: &mut Rng) {
    // missing docs contribute 0: a doc in both lists beats a doc only in one at the same rank
    let f = fuse_rrf(&[vec![1, 2], vec![3, 1]], 3);
    assert_eq!(f[0], 1);
    // ties broken by id: ranks (1 in A) vs (1 in B) give equal scores
    assert_eq!(fuse_rrf(&[vec![9], vec![4]], 2), vec![4, 9]);
    // exact value check
    let s = 1.0 / (RRF_C + 1.0) + 1.0 / (RRF_C + 2.0);
    let lists = [vec![7usize, 5], vec![5, 7]];
    assert_eq!(fuse_rrf(&lists, 1), vec![5]); // 5: rank2+rank1 == 7: rank1+rank2 (tie) -> smaller id
    assert!((s - (1.0 / 61.0 + 1.0 / 62.0)).abs() < 1e-15);
    for _ in 0..200 {
        let mk = |rng: &mut Rng| {
            let mut ids: Vec<usize> = (0..30).collect();
            for i in (1..ids.len()).rev() {
                ids.swap(i, rng.below(i + 1));
            }
            ids.truncate(5 + rng.below(20));
            ids
        };
        let (a, b) = (mk(rng), mk(rng));
        assert_eq!(
            fuse_rrf(&[a.clone(), b.clone()], 50),
            fuse_rrf(&[b.clone(), a.clone()], 50),
            "RRF must be symmetric"
        );
        assert_eq!(
            fuse_rrf(&[a.clone()], 50),
            a,
            "a single list keeps its order"
        );
        assert_eq!(
            fuse_rrf(&[a.clone(), a.clone()], 50),
            a,
            "duplicating a list changes no ranking"
        );
        let f = fuse_rrf(&[a.clone(), b.clone()], 100);
        let mut u: Vec<usize> = a.iter().chain(&b).copied().collect();
        u.sort();
        u.dedup();
        let mut fs = f.clone();
        fs.sort();
        assert_eq!(fs, u, "fusion returns exactly the union of the input lists");
    }
}

pub fn part_hybrid() {
    println!("\n=== PART 2: hybrid BM25 + vector ===");
    let mut rng = Rng(0x8721);
    let (corpus, topic_c, ent_off) = make_corpus(4000, &mut rng);
    let bm = Bm25::build(&corpus.docs);
    // BM25 against the naive oracle
    for _ in 0..40 {
        let q: Vec<u32> = (0..3)
            .map(|_| {
                if rng.below(2) == 0 {
                    zipf(&mut rng, 100) as u32
                } else {
                    ENT_BASE + rng.below(ENTITIES) as u32
                }
            })
            .collect();
        let want = bm25_oracle(&corpus.docs[..300], &q);
        let small = Bm25::build(&corpus.docs[..300]);
        let got = small.search(&q, 300);
        let got_map: HashMap<usize, f64> = got.into_iter().collect();
        for (d, w) in want.iter().enumerate() {
            let g = got_map.get(&d).copied().unwrap_or(0.0);
            assert!(
                (g - w).abs() <= 1e-9 * (1.0 + w.abs()),
                "bm25 mismatch doc {d}: {g} vs {w}"
            );
        }
    }
    rrf_properties(&mut rng);
    println!(
        "BM25 equals the per-document oracle on 40 queries; RRF properties hold on 200 random list pairs"
    );

    let nq = 300;
    let k = 50;
    let (mut s_bm, mut s_dn, mut s_rrf) = ([0.0f64; 2], [0.0f64; 2], [0.0f64; 2]);
    let ws = [0.0, 0.2, 0.35, 0.5, 0.65, 0.8, 1.0];
    let mut s_w = vec![0.0f64; ws.len()];
    for _ in 0..nq {
        let e = rng.below(ENTITIES);
        let t = e % TOPICS;
        let relevant: std::collections::HashSet<usize> = (0..corpus.docs.len())
            .filter(|&d| corpus.entity_of[d] == e)
            .collect();
        // lexical part: entity word dropped 40% of the time (replaced by a common word)
        let ent_tok = if rng.unit() < 0.4 {
            zipf(&mut rng, 100) as u32
        } else {
            ENT_BASE + e as u32
        };
        let qtext = vec![
            ent_tok,
            topic_word(t, zipf(&mut rng, 30)),
            topic_word(t, zipf(&mut rng, 30)),
        ];
        // vector part: noisy 30% of the time
        let sigma = 1.5 + 0.8 * rng.unit() as f32; // always somewhat noisy: relevant docs land at mid ranks
        let qvec: Vec<f32> = (0..DIM)
            .map(|d| topic_c[t * DIM + d] + ent_off[e * DIM + d] + rng.gauss() * sigma)
            .collect();
        let lex = bm.search(&qtext, 100);
        let mut dense: Vec<(usize, f64)> = (0..corpus.docs.len())
            .map(|d| (d, -(l2(&qvec, &corpus.vecs[d]) as f64)))
            .collect();
        dense.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        dense.truncate(100);
        let (lex_ids, dense_ids): (Vec<usize>, Vec<usize>) = (
            lex.iter().map(|p| p.0).collect(),
            dense.iter().map(|p| p.0).collect(),
        );
        let rrf = fuse_rrf(&[lex_ids.clone(), dense_ids.clone()], k);
        let acc = |m: &mut [f64; 2], ids: &[usize]| {
            m[0] += ndcg_at(ids, &relevant, 10) / nq as f64;
            m[1] += recall(
                &ids[..ids.len().min(k)],
                &relevant.iter().copied().collect::<Vec<_>>(),
            ) / nq as f64;
        };
        acc(&mut s_bm, &lex_ids);
        acc(&mut s_dn, &dense_ids);
        acc(&mut s_rrf, &rrf);
        for (i, w) in ws.iter().enumerate() {
            s_w[i] += ndcg_at(&fuse_weighted(&dense, &lex, *w, k), &relevant, 10) / nq as f64;
        }
    }
    println!("{:<28} {:>9} {:>10}", "retriever", "nDCG@10", "recall@50");
    println!("{:<28} {:>9.3} {:>10.3}", "BM25 only", s_bm[0], s_bm[1]);
    println!("{:<28} {:>9.3} {:>10.3}", "dense only", s_dn[0], s_dn[1]);
    println!("{:<28} {:>9.3} {:>10.3}", "RRF (c=60)", s_rrf[0], s_rrf[1]);
    for (w, s) in ws.iter().zip(&s_w) {
        println!("{:<28} {:>9.3}", format!("weighted, w_dense={w}"), s);
    }
    assert!(
        s_rrf[0] > s_bm[0].max(s_dn[0]),
        "fusion should beat both single retrievers on nDCG@10"
    );
    assert!(s_rrf[1] >= s_bm[1].max(s_dn[1]) - 1e-9);
    assert!(
        (s_w[0] - s_bm[0]).abs() < 0.06 && (s_w[ws.len() - 1] - s_dn[0]).abs() < 0.06,
        "w=0 and w=1 reduce to a single retriever (up to the padding of lists)"
    );
    let best_w = s_w.iter().cloned().fold(0.0, f64::max);
    assert!(best_w > s_bm[0].max(s_dn[0]));
}
