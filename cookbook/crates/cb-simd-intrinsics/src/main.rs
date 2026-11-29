//! The demo binary: prints the CPU features and the variants, a tiny demo of the kernels, then runs every check and
//! the benchmark, exactly as the single file did. A failed check panics, so the binary exits with an error.

#[cfg(target_arch = "aarch64")]
use simd_intrinsics::nibble_mask;
use simd_intrinsics::{bench::bench, best, checks::run_tests, variants};
fn main() {
    println!("arch = {}", std::env::consts::ARCH);
    #[cfg(target_arch = "x86_64")]
    println!(
        "avx2={} fma={} sse4.2={} popcnt={}",
        is_x86_feature_detected!("avx2"),
        is_x86_feature_detected!("fma"),
        is_x86_feature_detected!("sse4.2"),
        is_x86_feature_detected!("popcnt")
    );
    #[cfg(target_arch = "aarch64")]
    println!(
        "neon={} (baseline on AArch64) dotprod={}",
        std::arch::is_aarch64_feature_detected!("neon"),
        std::arch::is_aarch64_feature_detected!("dotprod")
    );
    let vars = variants();
    println!(
        "variants: {:?}; dispatch table picked: {}",
        vars.iter().map(|k| k.name).collect::<Vec<_>>(),
        best().name
    );

    // tiny demo of the horizontal-reduction / movemask ideas
    let demo = b"hello, simd world! find the X here";
    println!(
        "demo: find 'X' in {:?} -> {:?}; sum = {}; max = {}; popcount = {}",
        std::str::from_utf8(demo).unwrap(),
        (best().find_byte)(demo, b'X'),
        (best().sum_u8)(demo),
        (best().max_u8)(demo) as char,
        (best().popcount)(demo)
    );
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::aarch64::*;
        let mut bytes = [0u8; 16];
        bytes[3] = 9;
        bytes[10] = 9;
        // SAFETY: `bytes` is 16 readable bytes; vld1q_u8 has no alignment requirement.
        let v = unsafe { vld1q_u8(bytes.as_ptr()) };
        // SAFETY: NEON is mandatory on AArch64.
        let mask = unsafe { nibble_mask(vceqq_u8(v, vdupq_n_u8(9))) };
        println!(
            "NEON movemask emulation: matches at bytes 3 and 10 -> mask {mask:#018x}; first = tz/4 = {}",
            mask.trailing_zeros() / 4
        );
        assert_eq!(mask, 0x0000_0f00_0000_f000);
    }

    run_tests(&vars);
    bench(&vars);
    println!(
        "\nstd::simd is unstable on stable rustc 1.98 (E0658 portable_simd); use std::arch (above), `wide`, `pulp` or `memchr`."
    );
}
