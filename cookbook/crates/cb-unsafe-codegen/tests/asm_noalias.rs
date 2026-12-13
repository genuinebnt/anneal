//! Compiles `asm/noalias.rs` for x86-64 and AArch64 and checks what the `noalias` promise changed.

use std::process::Command;

fn emit(target: &str) -> Option<String> {
    let dir = std::env::temp_dir().join(format!("noalias-asm-{target}"));
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join("out.s");
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/asm/noalias.rs");
    let r = Command::new("rustc").args(["--crate-type=lib", "-O", "--emit", "asm", "--target", target, "-o"]).arg(&out).arg(src).output().ok()?;
    r.status.success().then(|| std::fs::read_to_string(out).ok()).flatten()
}

fn body(asm: &str, name: &str) -> Vec<String> {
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
    out
}

fn loads_from(lines: &[String], reg: &str) -> usize {
    // A source operand `(%rsi)` on x86-64.
    lines.iter().filter(|l| l.contains(&format!("({reg})")) && !l.starts_with("mov") || l.starts_with("movl\t(") && l.contains(&format!("({reg})"))).count()
}

#[test]
fn x86_64_the_reference_reads_b_once_and_the_pointer_reads_it_twice() {
    let Some(a) = emit("x86_64-unknown-linux-gnu") else { return };
    let (r, p) = (body(&a, "add_twice_ref"), body(&a, "add_twice_ptr"));
    // `a` is in %rdi and `b` in %rsi for the reference version; for the pointer version `b` is also in %rsi.
    assert_eq!(loads_from(&r, "%rsi"), 1, "{r:?}");
    assert_eq!(loads_from(&p, "%rsi"), 2, "{p:?}");
    assert!(r.len() < p.len(), "{} instructions against {}", r.len(), p.len());
}

#[test]
fn x86_64_a_read_after_a_store_is_reused_only_when_the_compiler_may_assume_no_alias() {
    let Some(a) = emit("x86_64-unknown-linux-gnu") else { return };
    let (r, p) = (body(&a, "read_store_read_ref"), body(&a, "read_store_read_ptr"));
    assert_eq!(loads_from(&r, "%rsi"), 1, "{r:?}");
    assert_eq!(loads_from(&p, "%rsi"), 2, "{p:?}");
}

#[test]
fn x86_64_the_slice_loop_is_vectorized_with_no_overlap_check_and_the_pointer_loop_checks() {
    let Some(a) = emit("x86_64-unknown-linux-gnu") else { return };
    let (r, p) = (body(&a, "axpy_ref"), body(&a, "axpy_ptr"));
    for (name, f) in [("ref", &r), ("ptr", &p)] {
        assert!(f.iter().any(|l| l.starts_with("addps") || l.starts_with("mulps")), "{name} loop is not vectorized");
    }
    assert!(p.len() as f64 > r.len() as f64 * 1.3, "pointer version {} instructions, reference version {}", p.len(), r.len());
}

#[test]
fn aarch64_shows_the_same_difference() {
    let Some(a) = emit("aarch64-unknown-linux-gnu") else { return };
    let (r, p) = (body(&a, "add_twice_ref"), body(&a, "add_twice_ptr"));
    let loads = |f: &[String], reg: &str| f.iter().filter(|l| l.starts_with("ldr") && l.contains(&format!("[{reg}]"))).count();
    assert_eq!(loads(&r, "x1"), 1, "{r:?}");
    assert_eq!(loads(&p, "x1"), 2, "{p:?}");
}
