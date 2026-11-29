//! Dispatch: a table of plain `fn` pointers, one row per variant that exists on this machine, picked once. Then the
//! distances built on top of a kernel: negative inner product, cosine, and L2 through precomputed norms.

use std::sync::OnceLock;

#[cfg(target_arch = "aarch64")]
use crate::arm;
use crate::portable::{
    dot_chunked, dot_scalar, dot_unroll4, hamming_scalar, hamming_u64, l2_chunked, l2_scalar,
    l2_unroll4,
};
#[cfg(target_arch = "x86_64")]
use crate::x86;

/// A kernel over two f32 vectors of equal length.
type F32Kernel = fn(&[f32], &[f32]) -> f32;
type HamKernel = fn(&[u8], &[u8]) -> u32;
#[derive(Clone, Copy)]
pub(crate) struct Kernels {
    pub(crate) name: &'static str,
    pub(crate) dot: F32Kernel,
    pub(crate) l2: F32Kernel,
}
pub(crate) fn variants() -> Vec<Kernels> {
    let mut v = vec![
        Kernels {
            name: "scalar",
            dot: dot_scalar,
            l2: l2_scalar,
        },
        Kernels {
            name: "unroll4",
            dot: dot_unroll4,
            l2: l2_unroll4,
        },
        Kernels {
            name: "chunked",
            dot: dot_chunked,
            l2: l2_chunked,
        },
    ];
    #[cfg(target_arch = "x86_64")]
    if x86::available() {
        v.push(Kernels {
            name: "avx2_fma",
            dot: x86::dot,
            l2: x86::l2,
        });
    }
    #[cfg(target_arch = "aarch64")]
    v.push(Kernels {
        name: "neon",
        dot: arm::dot,
        l2: arm::l2,
    });
    v
}

/// The names of the variants that exist on this machine, slowest first.
pub fn variant_names() -> Vec<&'static str> {
    variants().iter().map(|k| k.name).collect()
}

/// The variant dispatch picks: the last one, the fastest this machine has.
pub fn best_name() -> &'static str {
    best().name
}

pub(crate) fn best() -> &'static Kernels {
    static BEST: OnceLock<Kernels> = OnceLock::new();
    BEST.get_or_init(|| *variants().last().unwrap())
}
pub(crate) fn hamming_variants() -> Vec<(&'static str, HamKernel)> {
    let mut v: Vec<(&'static str, HamKernel)> =
        vec![("scalar", hamming_scalar), ("u64_words", hamming_u64)];
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("popcnt") {
        v.push(("popcnt", x86::hamming));
    }
    #[cfg(target_arch = "aarch64")]
    v.push(("neon_cnt", arm::hamming));
    v
}

// ---------- derived distances ----------
/// Negative inner product: smaller is better, so every metric is "minimise a distance".
pub(crate) fn neg_ip(k: &Kernels, a: &[f32], b: &[f32]) -> f32 {
    -(k.dot)(a, b)
}

/// Cosine distance; a zero vector has no direction, so by convention distance 1 (similarity 0) instead of NaN.
pub(crate) fn cosine(k: &Kernels, a: &[f32], b: &[f32]) -> f32 {
    let (d, na, nb) = ((k.dot)(a, b), (k.dot)(a, a), (k.dot)(b, b));
    if na == 0.0 || nb == 0.0 {
        1.0
    } else {
        1.0 - d / (na.sqrt() * nb.sqrt())
    }
}

/// L2 through the dot product with precomputed squared norms; clamped because cancellation can make it slightly negative.
pub(crate) fn l2_via_norms(k: &Kernels, a: &[f32], na: f32, b: &[f32], nb: f32) -> f32 {
    (na + nb - 2.0 * (k.dot)(a, b)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_picks_the_last_variant_and_scalar_always_exists() {
        let names = variant_names();
        assert_eq!(names[0], "scalar");
        assert_eq!(names.last(), Some(&best_name()));
        assert_eq!(hamming_variants()[0].0, "scalar");
    }

    #[test]
    fn derived_distances_follow_their_conventions() {
        let k = best();
        let (a, b) = ([3.0f32, 4.0], [6.0f32, 8.0]);
        assert_eq!(
            neg_ip(k, &a, &b),
            -50.0,
            "smaller is better, so the inner product is negated"
        );
        assert!(cosine(k, &a, &b).abs() < 1e-6, "same direction: distance 0");
        assert_eq!(
            cosine(k, &[0.0, 0.0], &b),
            1.0,
            "a zero vector has no direction: distance 1, not NaN"
        );
        assert_eq!(l2_via_norms(k, &a, 25.0, &b, 100.0), 25.0);
        assert_eq!(
            l2_via_norms(k, &a, 24.0, &a, 24.0),
            0.0,
            "clamped at 0 when cancellation goes negative"
        );
    }
}
