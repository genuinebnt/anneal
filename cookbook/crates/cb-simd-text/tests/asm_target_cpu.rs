//! Compiles the portable kernels for x86-64 under four `-C target-cpu` settings and checks which instructions appear.
//! These checks name x86 instructions, so they run only when the host is x86-64 (`rustc` is called with the host target).

use perf_measure::asm::{compile, function, Options};

const SOURCE: &str = r#"
#[no_mangle]
pub fn popcount(a: &[u64]) -> u64 { a.iter().map(|x| x.count_ones() as u64).sum() }
#[no_mangle]
pub fn axpy_fma(alpha: f32, x: &[f32], y: &mut [f32]) { for (yi, &xi) in y.iter_mut().zip(x) { *yi = xi.mul_add(alpha, *yi); } }
#[no_mangle]
pub fn sat_add(a: &[u8], b: &[u8], out: &mut [u8]) { for ((o, &x), &y) in out.iter_mut().zip(a).zip(b) { *o = x.saturating_add(y); } }
"#;

fn asm(cpu: Option<&str>) -> Option<String> {
    if !cfg!(target_arch = "x86_64") {
        return None;
    }
    Some(compile(SOURCE, &Options { opt_level: "3", target_cpu: cpu }).expect("rustc runs"))
}

fn body(asm: &str, name: &str) -> String {
    function(asm, name).expect("the function is in the output")
}

#[test]
fn popcnt_appears_at_x86_64_v2_and_not_at_the_baseline() {
    let (Some(base), Some(v2)) = (asm(None), asm(Some("x86-64-v2"))) else { return };
    let (b, v) = (body(&base, "popcount"), body(&v2, "popcount"));
    assert!(!b.contains("popcnt"), "the baseline has no popcnt instruction:\n{b}");
    assert!(v.contains("popcnt"), "x86-64-v2 has popcnt:\n{v}");
}

#[test]
fn fma_is_a_library_call_at_the_baseline_and_one_instruction_at_v3() {
    let (Some(base), Some(v3)) = (asm(None), asm(Some("x86-64-v3"))) else { return };
    let (b, v) = (body(&base, "axpy_fma"), body(&v3, "axpy_fma"));
    assert!(b.contains("fmaf"), "the baseline calls fmaf once per element:\n{b}");
    assert!(!b.contains("vfmadd"), "{b}");
    assert!(v.contains("vfmadd"), "x86-64-v3 has FMA:\n{v}");
    assert!(!v.contains("fmaf"), "{v}");
}

#[test]
fn the_vector_width_of_the_byte_sum_grows_with_the_target() {
    let (Some(base), Some(v3)) = (asm(None), asm(Some("x86-64-v3"))) else { return };
    let (b, v) = (body(&base, "sat_add"), body(&v3, "sat_add"));
    assert!(b.contains("xmm") && !b.contains("ymm"), "the baseline uses 128-bit registers only:\n{b}");
    assert!(v.contains("ymm"), "x86-64-v3 uses 256-bit registers:\n{v}");
}
