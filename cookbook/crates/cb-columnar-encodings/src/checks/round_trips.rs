//! Exactness: bit-packing edge cases, every encoding round-trips and its estimate equals its size, segments round-trip
//! under every policy, and every encoded scan equals a plain scan (zone maps never lose a match).

use crate::bitpack::{Packed, unzigzag, zigzag};
use crate::checks::random::{Rng, gen_dense, gen_nullable, random_pred};
use crate::chooser::{Stats, choose};
use crate::encodings::{ALL, Encoded};
use crate::segment::{BLOCK, Policy, Segment, plain_scan};

/// Bit packing edge cases first: widths 0, 1, 63, 64 and straddling word boundaries.
pub fn bit_packing_edge_cases() {
    for vals in [
        vec![],
        vec![0u64; 10],
        vec![1, 0, 1, 1],
        vec![u64::MAX, 0, u64::MAX],
        vec![(1 << 63) - 1, 5, 1 << 62],
    ] {
        let p = Packed::pack(&vals);
        assert!(
            (0..vals.len()).all(|i| p.get(i) == vals[i]),
            "pack/get {vals:?} width {}",
            p.width
        );
    }
    assert!(
        (-5i64..5)
            .chain([i64::MIN, i64::MAX])
            .all(|x| unzigzag(zigzag(x)) == x)
    );
    println!("zigzag(0,-1,1,-2) = {:?}", [0, -1, 1, -2].map(zigzag));
}

pub fn test_round_trips(rng: &mut Rng) {
    let mut checked = 0;
    for _ in 0..2000 {
        let n = [0, 1, 2, 3][rng.below(4) as usize].max(if rng.chance(70) {
            rng.below(3000) as usize
        } else {
            0
        });
        let vals = {
            let s = rng.below(9);
            gen_dense(rng, n, s)
        };
        let st = Stats::of(&vals);
        for kind in ALL {
            let enc = Encoded::encode(kind, &vals);
            assert_eq!(enc.decode(), vals, "{kind:?} round trip, n={n}");
            assert_eq!(enc.len(), n);
            assert_eq!(
                enc.bytes(),
                st.estimate(kind),
                "{kind:?} estimate must equal real size"
            );
        }
        let best = ALL
            .iter()
            .map(|&k| Encoded::encode(k, &vals).bytes())
            .min()
            .unwrap();
        assert_eq!(
            st.estimate(choose(&st)),
            best,
            "chooser picks a minimal encoding"
        );
        checked += 1;
    }
    // Segments with nulls and blocks, under every policy.
    for _ in 0..600 {
        let col = gen_nullable(rng);
        for policy in std::iter::once(Policy::Auto).chain(ALL.iter().map(|&k| Policy::Force(k))) {
            assert_eq!(
                Segment::build(&col, policy).decode(),
                col,
                "segment round trip"
            );
        }
    }
    println!(
        "round trips: {checked} random dense columns x 6 encodings, 600 nullable segments x 7 policies: exact"
    );
}

pub fn test_scans(rng: &mut Rng) {
    let (mut preds, mut skipped, mut whole, mut scanned, mut hits) = (0u64, 0, 0, 0, 0usize);
    for _ in 0..2000 {
        let col = gen_nullable(rng);
        let policy = if rng.chance(50) {
            Policy::Auto
        } else {
            Policy::Force(ALL[rng.below(6) as usize])
        };
        let seg = Segment::build(&col, policy);
        for _ in 0..4 {
            let (lo, hi) = if col.is_empty() {
                (0, 0)
            } else {
                random_pred(rng, &col)
            };
            let expect = plain_scan(&col, lo, hi);
            let (got, st) = seg.scan(lo, hi);
            assert_eq!(
                got, expect,
                "encoded scan must equal plain scan ({policy:?}-ish, {lo}..={hi})"
            );
            // Block skipping never loses a match: a skipped block has no matching row in the oracle.
            for (bi, b) in seg.blocks.iter().enumerate() {
                if !b.may_match(lo, hi) {
                    let range = bi * BLOCK..bi * BLOCK + b.n;
                    assert!(
                        expect.iter().all(|&r| !range.contains(&(r as usize))),
                        "zone map lost a match"
                    );
                }
            }
            (preds, skipped, whole, scanned, hits) = (
                preds + 1,
                skipped + st.skipped,
                whole + st.accepted_whole,
                scanned + st.scanned,
                hits + got.len(),
            );
        }
    }
    println!(
        "scans: {preds} predicates match the plain scan ({hits} rows selected); blocks skipped {skipped}, accepted whole {whole}, scanned {scanned}"
    );
}
