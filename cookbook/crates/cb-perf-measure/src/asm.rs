//! Compile a small piece of Rust to assembly and ask questions about one function.
//!
//! This is the check behind "I changed the source, did the machine code change?". It runs `rustc --emit asm -O` on the
//! source text, finds the function, and reports facts: how many instructions, whether a bounds check survived, whether
//! the loop uses vector registers, and what it calls. Facts are read per architecture, because the same source gives
//! different assembly on x86-64 and AArch64 (see `cb-asm-reading` for the side-by-side).
//!
//! The function under test must be `#[no_mangle] pub fn name` so its label is exactly `name`. The assembly is the
//! output of the compiler this crate runs under (`RUSTC` if set, else `rustc` on `PATH`).

use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub instructions: usize,
    /// Calls `core::panicking::panic_bounds_check` (an indexing check that was not removed).
    pub bounds_check: bool,
    /// Uses packed vector instructions (SSE/AVX on x86-64, NEON on AArch64).
    pub simd: bool,
    /// Symbols the function calls or jumps to outside itself.
    pub calls: Vec<String>,
    pub body: String,
}

pub struct Options<'a> {
    pub opt_level: &'a str,
    /// `-C target-cpu=...`, such as `native` or `x86-64-v3`.
    pub target_cpu: Option<&'a str>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options { opt_level: "3", target_cpu: None }
    }
}

/// The assembly for `source` (a library crate's text).
pub fn compile(source: &str, opts: &Options) -> Result<String, String> {
    let dir: PathBuf = std::env::temp_dir().join(format!("pm-asm-{}-{}", std::process::id(), next_id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (src, out) = (dir.join("lib.rs"), dir.join("lib.s"));
    std::fs::write(&src, source).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()));
    cmd.args(["--edition", "2021", "--crate-type", "lib", "--emit", "asm", "-C"]).arg(format!("opt-level={}", opts.opt_level));
    cmd.args(["-C", "codegen-units=1", "-C", "debuginfo=0", "-C", "panic=abort"]);
    if let Some(cpu) = opts.target_cpu {
        cmd.arg("-C").arg(format!("target-cpu={cpu}"));
    }
    cmd.arg("-o").arg(&out).arg(&src);
    let run = cmd.output().map_err(|e| format!("cannot run rustc: {e}"))?;
    let result = if run.status.success() {
        std::fs::read_to_string(&out).map_err(|e| e.to_string())
    } else {
        Err(String::from_utf8_lossy(&run.stderr).into_owned())
    };
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn next_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

/// The instruction lines of function `name` in `asm`, without labels, directives and comments.
pub fn function(asm: &str, name: &str) -> Option<String> {
    // Mach-O (macOS) puts an underscore before every C symbol and follows the label with a comment on the same line.
    let (elf, macho) = (format!("{name}:"), format!("_{name}:"));
    let mut lines = asm.lines().skip_while(|l| {
        let label = l.split(';').next().unwrap_or("").trim_end();
        label != elf && label != macho
    });
    lines.next()?;
    let mut body = Vec::new();
    for l in lines {
        let t = l.trim();
        if t.starts_with(".cfi_endproc") || t.starts_with(".Lfunc_end") || t.starts_with("Lfunc_end") || t.starts_with(".size") {
            break;
        }
        // Mach-O has no end marker when there is no unwind table (`panic=abort`): the function ends where the next
        // section or symbol starts.
        if t.starts_with(".section") || t.starts_with(".globl") || t.starts_with(".subsections_via_symbols") || l.starts_with('_') && is_label(t) {
            break;
        }
        // A local label such as `.LBB0_2:` (`LBB0_2:` on Mach-O) is a jump target inside the function; the instructions
        // after it belong to it. Directives start with a dot; comments with `#`, `//` or `;`.
        if t.is_empty() || t.starts_with('.') || t.starts_with('#') || t.starts_with("//") || t.starts_with(';') || is_local_label(t) {
            continue;
        }
        body.push(t.to_string());
    }
    Some(body.join("\n"))
}

/// A label line local to the function in Mach-O assembly, which has no leading dot: `LBB0_2:  ; =>This Inner Loop`.
fn is_local_label(line: &str) -> bool {
    line.starts_with('L') && is_label(line)
}

fn is_label(line: &str) -> bool {
    line.split(';').next().unwrap_or("").trim_end().ends_with(':')
}

/// A branch target inside the function: ELF `.LBB..`, Mach-O `LBB..`. Mach-O symbols start with an underscore.
fn is_local_target(target: &str) -> bool {
    target.starts_with(".L") || ["LBB", "Ltmp", "LJTI"].iter().any(|p| target.starts_with(p))
}

fn is_simd(line: &str) -> bool {
    let mnemonic = line.split_whitespace().next().unwrap_or("");
    if cfg!(target_arch = "aarch64") {
        // NEON operands name a lane arrangement: v0.4s, v1.16b, v2.2d ...
        [".16b", ".8b", ".8h", ".4h", ".4s", ".2s", ".2d", ".1d"].iter().any(|a| line.contains(a))
    } else {
        // Packed integer and float ops on vector registers: paddd, pcmpeqb, pmovmskb, addps, vpaddd, vfmadd ...
        let vector_reg = line.contains("xmm") || line.contains("ymm") || line.contains("zmm");
        let packed = mnemonic.starts_with('p') && mnemonic != "pushq" && mnemonic != "popq" && mnemonic != "push" && mnemonic != "pop"
            || mnemonic.starts_with("vp")
            || mnemonic.ends_with("ps")
            || mnemonic.ends_with("pd")
            || mnemonic.starts_with("vfmadd");
        vector_reg && packed
    }
}

pub fn facts(asm: &str, name: &str) -> Option<Facts> {
    let body = function(asm, name)?;
    let lines: Vec<&str> = body.lines().collect();
    let call_op = if cfg!(target_arch = "aarch64") { ["bl\t", "b\t"] } else { ["call", "jmp"] };
    let mut calls: Vec<String> = lines
        .iter()
        .filter(|l| call_op.iter().any(|c| l.starts_with(c)))
        .filter_map(|l| l.split_whitespace().last())
        .map(|t| t.trim_start_matches('*').split('@').next().unwrap_or("").to_string())
        .filter(|t| !t.is_empty() && !is_local_target(t) && !t.starts_with('[') && !t.starts_with('%'))
        .collect();
    calls.sort();
    calls.dedup();
    Some(Facts {
        instructions: lines.len(),
        bounds_check: body.contains("panic_bounds_check"),
        simd: lines.iter().any(|l| is_simd(l)),
        calls,
        body,
    })
}

/// Compile and get the facts in one step.
pub fn facts_of(source: &str, name: &str, opts: &Options) -> Result<Facts, String> {
    let asm = compile(source, opts)?;
    facts(&asm, name).ok_or_else(|| format!("function `{name}` not found; is it `#[no_mangle] pub fn`?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEXED: &str = r#"
        #[no_mangle]
        pub fn sum_indexed(v: &[u32], n: usize) -> u32 {
            let mut s = 0u32;
            for i in 0..n {
                s = s.wrapping_add(v[i]); // n is not tied to v.len(): the compiler must check each index
            }
            s
        }
        #[no_mangle]
        pub fn sum_iter(v: &[u32]) -> u32 {
            v.iter().fold(0u32, |a, &b| a.wrapping_add(b))
        }
        #[no_mangle]
        pub fn sum_gather(v: &[u32], idx: &[u32]) -> u32 {
            let mut s = 0u32;
            for &i in idx {
                s = s.wrapping_add(v[i as usize]); // the index comes from data: every element needs its own check
            }
            s
        }
        #[no_mangle]
        pub fn sum_prefix_checked(v: &[u32], n: usize) -> u32 {
            let v = &v[..n]; // one check up front, then the loop bound is v.len()
            let mut s = 0u32;
            for i in 0..v.len() {
                s = s.wrapping_add(v[i]);
            }
            s
        }
    "#;

    #[test]
    fn indexing_with_an_unrelated_bound_keeps_a_check() {
        let f = facts_of(INDEXED, "sum_indexed", &Options::default()).unwrap();
        assert!(f.bounds_check, "{}", f.body);
        assert!(f.calls.iter().any(|c| c.contains("panic_bounds_check")), "{:?}", f.calls);
        // The check is still there, but LLVM hoists it: the loop only has to stop at the first bad index, so one
        // comparison before the loop is enough and the loop itself can be vectorized. "Check present" and "check in
        // the loop" are different facts; `sum_gather` below is the case where it really is in the loop.
    }

    #[test]
    fn a_data_dependent_index_keeps_the_check_in_the_loop_and_blocks_vectorizing() {
        let f = facts_of(INDEXED, "sum_gather", &Options::default()).unwrap();
        assert!(f.bounds_check, "{}", f.body);
        assert!(!f.simd, "a gather cannot use plain vector loads:\n{}", f.body);
    }

    #[test]
    fn iterating_removes_the_check_and_vectorizes() {
        let f = facts_of(INDEXED, "sum_iter", &Options::default()).unwrap();
        assert!(!f.bounds_check, "{}", f.body);
        assert!(f.simd, "no vector instructions:\n{}", f.body);
    }

    #[test]
    fn one_check_before_the_loop_removes_the_per_element_check() {
        let f = facts_of(INDEXED, "sum_prefix_checked", &Options::default()).unwrap();
        // The slice `v[..n]` still has one check, but it panics through `slice_end_index_len_fail`, not per element.
        assert!(!f.bounds_check, "{}", f.body);
        assert!(f.simd, "{}", f.body);
    }

    #[test]
    fn opt_level_zero_calls_out_where_opt_level_three_inlines_and_vectorizes() {
        let slow = facts_of(INDEXED, "sum_iter", &Options { opt_level: "0", target_cpu: None }).unwrap();
        let fast = facts_of(INDEXED, "sum_iter", &Options::default()).unwrap();
        // At opt-level 0 the iterator chain stays a chain of calls into `core`; the function itself is a few lines.
        assert!(!slow.calls.is_empty() && !slow.simd, "{:?}", slow.calls);
        assert!(fast.calls.is_empty() && fast.simd, "{:?}", fast.calls);
    }

    #[test]
    fn missing_function_and_bad_source_are_errors() {
        assert!(facts_of(INDEXED, "nope", &Options::default()).unwrap_err().contains("not found"));
        assert!(facts_of("fn broken(", "x", &Options::default()).is_err());
    }

    #[test]
    fn mach_o_labels_and_comments_are_understood() {
        let asm = "_a:                  ; @a\n\t.cfi_startproc\n\tcbz\tx1, LBB0_2\nLBB0_1:          ; =>This Inner Loop\n\tbl\t_callee\n\tb\tLBB0_1\nLBB0_2:\n\tret\n\t.cfi_endproc\n\t; -- End function\n_b:\n\tnop\n";
        assert_eq!(function(asm, "a").unwrap(), "cbz\tx1, LBB0_2\nbl\t_callee\nb\tLBB0_1\nret");
        if cfg!(target_arch = "aarch64") {
            assert_eq!(facts(asm, "a").unwrap().calls, ["_callee"]);
        }
        // Without unwind tables nothing marks the end: the next symbol or section does.
        assert_eq!(function("_a:\n\tret\n_b:\n\tnop\n", "a").unwrap(), "ret");
        assert_eq!(function("_a:\n\tret\n\t.section\t__TEXT,__cstring\nl_anon.0:\n\t.asciz\t\"x\"\n", "a").unwrap(), "ret");
    }

    #[test]
    fn function_extraction_stops_at_the_end_of_the_function() {
        let asm = "a:\n\tmovl\t$1, %eax\n\tretq\n.Lfunc_end0:\n\t.size\ta, .-a\nb:\n\tnop\n.Lfunc_end1:\n";
        assert_eq!(function(asm, "a").unwrap(), "movl\t$1, %eax\nretq");
        assert_eq!(function(asm, "b").unwrap(), "nop");
        assert!(function(asm, "c").is_none());
    }
}
