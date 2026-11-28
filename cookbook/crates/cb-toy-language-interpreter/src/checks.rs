//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the demo binary runs them all before it
//! prints its report. Each panics with a message that names the program when something is wrong.

use crate::corpus::{compile_error_cases, gen_program, suite};
use crate::driver::{Backend, front_end, run_source};
use crate::{DEFAULT_FUEL, MAX_CALL_DEPTH, MAX_DIAGS};

/// Runs every hand-written case on the tree-walker and, unless it uses classes, on the VM, comparing exact output
/// and errors. Returns how many ran on each.
pub fn run_suite() -> (usize, usize) {
    let (mut tree_runs, mut vm_runs) = (0, 0);
    for c in suite() {
        let t = run_source(c.src, Backend::Tree, DEFAULT_FUEL);
        assert!(
            t.compile_errors.is_empty(),
            "{}: unexpected compile errors {:?}",
            c.name,
            t.compile_errors
        );
        assert_eq!(t.out, c.out, "{} (tree-walk): output", c.name);
        assert_eq!(t.error.as_deref(), c.err, "{} (tree-walk): error", c.name);
        tree_runs += 1;
        if c.vm {
            let v = run_source(c.src, Backend::Vm, DEFAULT_FUEL);
            assert!(!v.unsupported, "{}: VM should support this program", c.name);
            assert_eq!(v.out, c.out, "{} (bytecode): output", c.name);
            assert_eq!(v.error.as_deref(), c.err, "{} (bytecode): error", c.name);
            vm_runs += 1;
        } else {
            assert!(
                run_source(c.src, Backend::Vm, DEFAULT_FUEL).unsupported,
                "{}: classes must be reported as unsupported by the VM",
                c.name
            );
        }
    }
    (tree_runs, vm_runs)
}

/// Compile-time diagnostics: exact messages, nothing runs when there is an error, and warnings do not stop a run.
pub fn check_static_errors() {
    for (src, want) in compile_error_cases() {
        let got = run_source(src, Backend::Tree, DEFAULT_FUEL);
        assert_eq!(got.compile_errors, want, "diagnostics for {src:?}");
        assert!(
            got.out.is_empty() && got.error.is_none(),
            "nothing may run when there are compile errors: {src:?}"
        );
    }
    // unterminated string: the scanner error comes first (a follow-on parse error is allowed)
    let o = run_source("print(\"abc);", Backend::Tree, DEFAULT_FUEL);
    assert_eq!(
        o.compile_errors[0],
        "[line 1:7] Error: Unterminated string."
    );
    // warnings do not stop execution
    let o = run_source(
        "{ var unused = 1; var used = 2; print(used); }",
        Backend::Tree,
        DEFAULT_FUEL,
    );
    assert_eq!(
        o.warnings,
        ["[line 1:7] Warning at 'unused': Local variable is never used."]
    );
    assert_eq!(o.out, "2\n");
    let o = run_source(
        "fun f(a) { var x = 1; return a; }\nprint(f(1));",
        Backend::Vm,
        DEFAULT_FUEL,
    );
    assert_eq!(
        o.warnings,
        ["[line 1:16] Warning at 'x': Local variable is never used."]
    );
    assert_eq!(o.out, "1\n");
}

/// The call-depth limit (`Stack overflow.` with every frame in the trace) and the fuel limit, on both back ends.
pub fn check_limits() {
    for be in [Backend::Tree, Backend::Vm] {
        let o = run_source("fun f() { return f(); }\nf();", be, DEFAULT_FUEL);
        let e = o.error.unwrap_or_default();
        assert!(
            e.starts_with("Stack overflow.\n[line 1] in f()"),
            "{be:?}: {}",
            e.lines().next().unwrap_or("")
        );
        assert_eq!(
            e.lines().count(),
            MAX_CALL_DEPTH + 2,
            "{be:?}: trace has every frame"
        );
        let o = run_source("var n = 0;\nwhile (true) { n = n + 1; }", be, 10_000);
        assert!(
            o.error
                .unwrap_or_default()
                .starts_with("Fuel exhausted: step limit (10000) exceeded."),
            "{be:?}"
        );
        // a program that fits in the budget is untouched
        let o = run_source(
            "var n = 0; while (n < 100) n = n + 1; print(n);",
            be,
            100_000,
        );
        assert_eq!((o.out.as_str(), o.error), ("100\n", None));
    }
}

/// Hostile source and hostile scripts: each of these once panicked, aborted, hung or made the back ends disagree.
/// Returns the number of groups of checks.
pub fn check_hostile() -> usize {
    // an unknown escape before a multi-byte character used to give a span that split it, and `render` panicked
    let src = "print(\"a\\é\");";
    let diags = front_end(src).expect_err("a bad escape is an error");
    assert_eq!(diags.len(), 1);
    assert!(diags[0].render(src).ends_with("^^"));
    // assigning to a local inside its own initialiser used to run differently on the two back ends
    for be in [Backend::Tree, Backend::Vm] {
        let o = run_source("{ var a = (a = 1); print(a); }", be, 1000);
        assert_eq!(
            o.compile_errors,
            ["[line 1:12] Error at 'a': Can't assign to local variable in its own initializer."]
        );
    }
    // deep or long source is a diagnostic, not a stack overflow
    let n = 100_000;
    for src in [
        format!("print({}1{});", "(".repeat(n), ")".repeat(n)),
        format!("print(1{});", "+1".repeat(n)),
        format!("print({}true);", "!".repeat(n)),
        format!("{}{}", "{".repeat(n), "}".repeat(n)),
        format!("{}{}", "fun f() {".repeat(n), "}".repeat(n)),
        format!("{};", "a = ".repeat(n) + "1"),
        format!("f{};", "()".repeat(n)),
        format!("{}print(1);", "if (true) ".repeat(n)),
    ] {
        let o = run_source(&src, Backend::Tree, 1000);
        assert!(
            o.compile_errors[0].ends_with("Too deeply nested."),
            "{:?}",
            o.compile_errors.first()
        );
        assert!(o.compile_errors.len() <= MAX_DIAGS);
    }
    // the deepest accepted tree, at the deepest call depth, fits the interpreter thread
    let deep = format!(
        "fun f(n) {{ if (n == 0) return 0; return {}f(n - 1){}; }} print(f(399));",
        "(1 + ".repeat(60),
        ")".repeat(60)
    );
    assert_eq!(
        run_source(&deep, Backend::Tree, DEFAULT_FUEL).out,
        "23940\n"
    );
    // many mistakes: only the first MAX_DIAGS are located and reported
    let o = run_source(&"var = 1;\n".repeat(5_000), Backend::Tree, 1000);
    assert_eq!(o.compile_errors.len(), MAX_DIAGS);
    for be in [Backend::Tree, Backend::Vm] {
        let fails = |src: &str, want: &str| {
            // enough fuel to reach each limit, so that a missing limit ends in a different error, not a hang
            let e = run_source(src, be, 2_000_000).error.unwrap_or_default();
            assert!(e.starts_with(want), "{be:?} {src}: {e:.80}");
        };
        // a list holding itself seven times has an exponentially long text
        fails(
            "var l = list(); for (var i = 0; i < 7; i = i + 1) push(l, l); print(l);",
            "String too long.",
        );
        fails(
            "var s = \"x\"; for (var i = 0; i < 40; i = i + 1) s = s + s;",
            "String too long.",
        );
        fails("var l = list(); while (true) push(l, 1);", "List too long.");
        fails(
            "var s = \"x\"; for (var i = 0; i < 19; i = i + 1) s = s + s; for (var i = 0; i < 12; i = i + 1) print(s);",
            "Output limit exceeded.",
        );
        // freeing a chain of millions of values used to overflow the stack
        fails(
            "var l = list(); while (true) { var m = list(); push(m, l); l = m; }",
            "Out of memory: too many live objects.",
        );
        fails(
            "fun wrap(f) { fun g() { return f; } return g; } var h = nil; while (true) h = wrap(h);",
            "Out of memory: too many live objects.",
        );
        // temporaries are given back
        let o = run_source(
            "for (var i = 0; i < 150000; i = i + 1) { var t = list(); } print(1);",
            be,
            DEFAULT_FUEL,
        );
        assert_eq!((o.out.as_str(), o.error), ("1\n", None), "{be:?}");
    }
    // every instruction has a source line, so a VM trace never says line 0
    for fuel in 1..40 {
        let e = run_source(
            "var n = 0;\nwhile (true) {\n  n = n + 1;\n}",
            Backend::Vm,
            fuel,
        )
        .error
        .unwrap_or_default();
        assert!(!e.contains("[line 0]"), "fuel {fuel}: {e}");
    }
    8
}

/// Runs `n` generated programs on both back ends: the output and the errors must be identical. Returns how many printed
/// output, how many ended in a run-time error, and their total lines.
pub fn check_differential(n: u64) -> (usize, usize, usize) {
    let (mut with_output, mut with_error, mut lines) = (0, 0, 0);
    for seed in 1..=n {
        let src = gen_program(seed);
        let t = run_source(&src, Backend::Tree, 50_000_000);
        assert!(
            t.compile_errors.is_empty(),
            "generated program {seed} must be valid: {:?}\n{src}",
            t.compile_errors
        );
        let v = run_source(&src, Backend::Vm, 50_000_000);
        assert!(!v.unsupported, "program {seed} uses no classes");
        assert_eq!(
            t.out, v.out,
            "output differs for generated program {seed}:\n{src}"
        );
        assert_eq!(
            t.error, v.error,
            "error differs for generated program {seed}:\n{src}"
        );
        lines += src.lines().count();
        if v.error.is_some() {
            with_error += 1
        } else if !v.out.is_empty() {
            with_output += 1
        }
    }
    (with_output, with_error, lines)
}
