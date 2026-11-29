//! The f32 kernels and the Hamming kernels against their oracles, on 2000 random inputs each.

use crate::Rng;
use crate::checks::support::{EPS, Mag, assert_close, cos_f64, dot_f64, l2_f64, make_pair};
use crate::dispatch::{cosine, hamming_variants, l2_via_norms, neg_ip, variants};
use crate::portable::hamming_scalar;

pub fn test_float_kernels() {
    let dims = [
        1usize, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 100, 127, 128, 129, 255,
        300, 384, 513, 768, 1000,
    ];
    let mags = [
        Mag::Normal,
        Mag::Normal,
        Mag::Normal,
        Mag::Huge,
        Mag::Tiny,
        Mag::HugeTiny,
        Mag::Zero,
        Mag::OneHot,
        Mag::Antipodal,
    ];
    let mut rng = Rng(0x870_870_870);
    let ks = variants();
    let mut worst = 0.0f64;
    for _ in 0..2000 {
        let dim = dims[rng.below(dims.len())];
        let mag = mags[rng.below(mags.len())];
        let (a, b) = make_pair(&mut rng, dim, mag);
        let (d64, abs64) = dot_f64(&a, &b);
        let l64 = l2_f64(&a, &b);
        let c64 = cos_f64(&a, &b);
        let (na64, nb64) = (dot_f64(&a, &a).0, dot_f64(&b, &b).0);
        let n = dim as f64 + 8.0;
        for k in &ks {
            let d = (k.dot)(&a, &b) as f64;
            assert_close(
                &format!("{} dot {mag:?} dim {dim}", k.name),
                d,
                d64,
                n * EPS * abs64 + 1e-37,
            );
            worst = worst.max((d - d64).abs() / (n * EPS * abs64 + 1e-37));
            let l = (k.l2)(&a, &b) as f64;
            assert_close(
                &format!("{} l2 {mag:?} dim {dim}", k.name),
                l,
                l64,
                4.0 * n * EPS * l64 + 1e-37,
            );
            let c = cosine(k, &a, &b) as f64;
            assert_close(
                &format!("{} cosine {mag:?} dim {dim}", k.name),
                c,
                c64,
                8.0 * n * EPS + 1e-6,
            );
            assert_close(
                &format!("{} neg_ip", k.name),
                neg_ip(k, &a, &b) as f64,
                -d64,
                n * EPS * abs64 + 1e-37,
            );
            // norm trick: error is relative to the norms, not to the (possibly tiny) answer
            let v = l2_via_norms(k, &a, (k.dot)(&a, &a), &b, (k.dot)(&b, &b)) as f64;
            assert!(v >= 0.0);
            assert_close(
                &format!("{} l2_via_norms {mag:?} dim {dim}", k.name),
                v,
                l64,
                8.0 * n * EPS * (na64 + nb64) + 1e-37,
            );
        }
    }
    println!(
        "float kernels ({} variants): 2000 pairs OK; worst dot error = {:.3} of the proven bound",
        ks.len(),
        worst
    );
}

pub fn test_hamming() {
    let mut rng = Rng(0x1234_5678_9abc);
    let vs = hamming_variants();
    for _ in 0..2000 {
        let len = rng.below(200) + 1; // bytes: includes every remainder modulo 8 and 16
        let a: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        let b: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
        let oracle: u32 = (0..len * 8)
            .filter(|&i| (a[i / 8] >> (i % 8)) & 1 != (b[i / 8] >> (i % 8)) & 1)
            .count() as u32;
        for (name, f) in &vs {
            assert_eq!(f(&a, &b), oracle, "hamming {name} len {len}");
        }
    }
    assert_eq!(hamming_scalar(&[0xff; 5], &[0x00; 5]), 40);
    println!(
        "hamming variants {:?}: 2000 random byte strings OK",
        vs.iter().map(|v| v.0).collect::<Vec<_>>()
    );
}
