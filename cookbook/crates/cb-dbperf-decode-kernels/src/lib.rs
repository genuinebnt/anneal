//! # Decoding at memory speed
//!
//! Use case: a column store keeps integers bit-packed (frame of reference, dictionary codes, deltas) because a scan is limited by
//! memory bandwidth and fewer bytes means a faster scan, *if decoding is not the new bottleneck*. At 3 bits a value, the decoder
//! must emit values faster than memory delivers them. Three ideas, each measured:
//!
//! - **Unroll per width** (`horizontal`): the shift and mask of every value in a 32-value block are known at compile time, so
//!   no branches and no division. A generic loop recomputes them for each value.
//! - **An interleaved layout** (`vertical`, the FastLanes idea): store 8 independent lanes word by word so that one shift
//!   extracts the next value of all 8 lanes at once. The compiler turns the lane loop into vector instructions with no
//!   intrinsics. Delta decoding becomes 8 independent chains instead of one long dependency. On AArch64 the same layout is
//!   also decoded with hand-written NEON, to see what the intrinsics add.
//! - **Compressed execution** (`dict`): test `col == 'x'` on the dictionary codes, never decoding the strings.
//!
//! Every width from 1 to 32 is checked against the plain values.

pub mod delta;
pub mod dict;
pub mod horizontal;
pub mod vertical;

/// A mask of the low `w` bits (`w` in 1..=32).
#[inline(always)]
pub const fn mask(w: u32) -> u32 {
    if w >= 32 { u32::MAX } else { (1u32 << w) - 1 }
}

/// The smallest width that holds `max`.
pub fn width_for(max: u32) -> u32 {
    (32 - max.leading_zeros()).max(1)
}

#[cfg(test)]
mod tests {
    use super::dict::DictColumn;
    use super::*;
    use perf_measure::rng::Rng;

    fn values(n: usize, w: u32, seed: u64) -> Vec<u32> {
        let mut rng = Rng(seed);
        (0..n).map(|_| (rng.next_u64() as u32) & mask(w)).collect()
    }

    #[test]
    fn horizontal_roundtrips_for_every_width_and_length() {
        let mut out = vec![];
        for w in 1..=32u32 {
            for n in [0usize, 1, 31, 32, 33, 100, 1000, 4096 + 7] {
                let v = values(n, w, w as u64 * 31 + n as u64);
                let p = horizontal::pack(&v, w);
                horizontal::unpack_naive(&p, n, w, &mut out);
                assert_eq!(out, v, "naive w={w} n={n}");
                horizontal::unpack_unrolled(&p, n, w, &mut out);
                assert_eq!(out, v, "unrolled w={w} n={n}");
            }
        }
    }

    #[test]
    fn extreme_values_survive_every_width() {
        let mut out = vec![];
        for w in 1..=32u32 {
            let v = vec![0, mask(w), mask(w), 0, 1, mask(w) / 2, mask(w)];
            let p = horizontal::pack(&v, w);
            horizontal::unpack_unrolled(&p, v.len(), w, &mut out);
            assert_eq!(out, v, "w={w}");
            let q = vertical::pack(&v, w);
            vertical::unpack(&q, 0, &mut out);
            assert_eq!(out, v, "vertical w={w}");
        }
    }

    #[test]
    fn vertical_roundtrips_and_adds_the_base() {
        let mut out = vec![];
        for w in 1..=32u32 {
            for n in [0usize, 1, 7, 255, 256, 257, 1000, 4096] {
                let v = values(n, w, 7 * w as u64 + n as u64);
                let p = vertical::pack(&v, w);
                vertical::unpack(&p, 0, &mut out);
                assert_eq!(out, v, "w={w} n={n}");
                vertical::unpack(&p, 1000, &mut out);
                let want: Vec<u32> = v.iter().map(|x| x.wrapping_add(1000)).collect();
                assert_eq!(out, want, "base w={w} n={n}");
            }
        }
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn neon_decodes_what_the_scalar_layout_decodes() {
        let (mut scalar, mut neon) = (vec![], vec![]);
        for w in 1..=32u32 {
            for n in [0usize, 1, 7, 255, 256, 257, 1000, 4096] {
                let v = values(n, w, 11 * w as u64 + n as u64);
                let p = vertical::pack(&v, w);
                for base in [0u32, 1000, u32::MAX] {
                    vertical::unpack(&p, base, &mut scalar);
                    vertical::unpack_neon(&p, base, &mut neon);
                    assert_eq!(neon, scalar, "w={w} n={n} base={base}");
                }
            }
            let extremes = vec![0, mask(w), mask(w), 0, 1, mask(w) / 2, mask(w)];
            vertical::unpack_neon(&vertical::pack(&extremes, w), 0, &mut neon);
            assert_eq!(neon, extremes, "w={w}");
        }
    }

    #[test]
    fn delta_roundtrips_for_both_strides() {
        let mut out = vec![];
        for n in [0usize, 1, 5, 8, 9, 100, 1000] {
            let v = values(n, 32, n as u64 + 1);
            for stride in [1usize, 2, 8] {
                let d = delta::encode(&v, stride);
                delta::decode(&d, stride, &mut out);
                assert_eq!(out, v, "stride {stride} n={n}");
            }
            let d = delta::encode(&v, 8);
            delta::decode_stride8(&d, &mut out);
            assert_eq!(out, v, "stride8 fast n={n}");
        }
    }

    #[test]
    fn dictionary_scans_agree_with_the_oracle() {
        let mut rng = Rng(4);
        let words: Vec<Vec<u8>> = (0..37).map(|i| format!("region-{i:03}").into_bytes()).collect();
        let values: Vec<Vec<u8>> = (0..5000).map(|_| words[rng.below(37) as usize].clone()).collect();
        let col = DictColumn::build(&values);
        assert_eq!(col.w, 6);
        for t in [&b"region-000"[..], b"region-036", b"region-020", b"nope", b"", b"region-037"] {
            let want = DictColumn::count_eq_oracle(&values, t);
            assert_eq!(col.count_eq_decoding(t), want);
            assert_eq!(col.count_eq_codes(t), want);
        }
        let single = DictColumn::build(&[b"a".to_vec(), b"a".to_vec()]);
        assert_eq!(single.count_eq_codes(b"a"), 2);
        let empty = DictColumn::build(&[]);
        assert_eq!(empty.count_eq_codes(b"a"), 0);
    }

    /// Direction only, with a wide margin: scanning codes beats decoding strings.
    #[test]
    fn code_scan_beats_string_decoding() {
        use perf_measure::harness::{bench, Config};
        use perf_measure::stats::summarize;
        let words: Vec<Vec<u8>> = (0..64).map(|i| format!("customer-segment-{i:03}").into_bytes()).collect();
        let mut rng = Rng(9);
        let values: Vec<Vec<u8>> = (0..200_000).map(|_| words[rng.below(64) as usize].clone()).collect();
        let col = DictColumn::build(&values);
        let t = b"customer-segment-007";
        let cfg = Config::quick();
        let slow = summarize(&bench(&cfg, || col.count_eq_decoding(t)).ns_per_iter).median;
        let fast = summarize(&bench(&cfg, || col.count_eq_codes(t)).ns_per_iter).median;
        assert!(slow > fast * 1.5, "decoding {slow} ns, codes {fast} ns");
    }
}
