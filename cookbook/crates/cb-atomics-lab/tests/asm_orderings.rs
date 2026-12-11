//! Compiles `asm/orderings.rs` for x86-64 and AArch64 and checks the instruction behind each ordering.
//! Skips a target the installed compiler does not have. Nothing here runs AArch64 code; it only reads what was generated.

use std::process::Command;

fn emit(target: &str, extra: &[&str]) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("atomics-asm-{}-{}", target, extra.join("")));
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join("out.s");
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/asm/orderings.rs");
    let status = Command::new("rustc")
        .args(["--crate-type=lib", "-O", "--emit", "asm", "--target", target, "-o"])
        .arg(&out)
        .arg(src)
        .args(extra)
        .output()
        .ok()?;
    if !status.status.success() {
        return None;
    }
    std::fs::read_to_string(out).ok()
}

/// The instructions of one function, with directives removed.
fn body(asm: &str, name: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    for line in asm.lines() {
        let t = line.trim();
        if t == format!("{name}:") {
            inside = true;
        } else if inside && t.starts_with(".cfi_endproc") {
            break;
        } else if inside && !t.starts_with('.') && !t.is_empty() {
            out.push(t.to_string());
        }
    }
    out.join("\n")
}

#[test]
fn x86_64_only_the_sequentially_consistent_store_and_fence_cost_extra() {
    let Some(a) = emit("x86_64-unknown-linux-gnu", &[]) else { return };
    // Loads and Release stores are plain moves: x86 already orders them.
    for f in ["load_relaxed", "load_acquire", "load_seqcst"] {
        assert!(body(&a, f).contains("mov") && !body(&a, f).contains("lock") && !body(&a, f).contains("xchg"), "{f}");
    }
    assert!(!body(&a, "store_release").contains("xchg"));
    // A SeqCst store is an exchange, which drains the store buffer.
    assert!(body(&a, "store_seqcst").contains("xchg"));
    // Read-modify-writes are locked instructions whatever the ordering, so Relaxed saves nothing.
    assert_eq!(body(&a, "fetch_add_relaxed"), body(&a, "fetch_add_seqcst"));
    assert!(body(&a, "fetch_add_seqcst").contains("lock"));
    assert!(body(&a, "cas_seqcst").contains("cmpxchg"));
    // An acquire fence is free; a SeqCst fence is a locked instruction.
    assert!(!body(&a, "fence_acquire").contains("lock"));
    assert!(body(&a, "fence_seqcst").contains("lock"));
}

#[test]
fn aarch64_has_a_different_instruction_for_each_ordering() {
    let Some(a) = emit("aarch64-unknown-linux-gnu", &[]) else { return };
    assert!(body(&a, "load_relaxed").contains("ldr") && !body(&a, "load_relaxed").contains("ldar"));
    assert!(body(&a, "load_acquire").contains("ldar"));
    assert!(body(&a, "store_relaxed").contains("str") && !body(&a, "store_relaxed").contains("stlr"));
    assert!(body(&a, "store_release").contains("stlr"));
    // Without the LSE extension the compiler calls a helper whose name carries the ordering.
    assert!(body(&a, "fetch_add_relaxed").contains("ldadd8_relax"));
    assert!(body(&a, "fetch_add_seqcst").contains("ldadd8_acq_rel"));
    assert!(body(&a, "fence_acquire").contains("dmb\tishld"));
    assert!(body(&a, "fence_seqcst").contains("dmb\tish"));
}

#[test]
fn aarch64_with_lse_uses_single_instructions_that_carry_the_ordering() {
    let Some(a) = emit("aarch64-unknown-linux-gnu", &["-C", "target-feature=+lse"]) else { return };
    assert!(body(&a, "fetch_add_relaxed").contains("ldadd\t"));
    assert!(body(&a, "fetch_add_seqcst").contains("ldaddal"));
    assert!(body(&a, "cas_seqcst").contains("casal"));
}
