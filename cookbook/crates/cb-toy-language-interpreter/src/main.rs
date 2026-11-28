//! The demo: runs every check (the same ones `cargo test` runs), then shows three sample scripts and times fib(27) on
//! both back ends.   Run: cargo run --release -p cb-toy-language-interpreter

use std::time::Instant;

use toy_language_interpreter::checks::{
    check_differential, check_hostile, check_limits, check_static_errors, run_suite,
};
use toy_language_interpreter::corpus::compile_error_cases;
use toy_language_interpreter::{
    Backend, DEFAULT_FUEL, INTERPRETER_STACK, MAX_CALL_DEPTH, diagnose, run_source,
};

fn show_script(title: &str, src: &str, be: Backend) {
    println!("--- {title} ---");
    for (i, l) in src.lines().enumerate() {
        println!("{:>3} | {l}", i + 1);
    }
    let o = run_source(src, be, DEFAULT_FUEL);
    print!(
        "{}",
        o.out
            .lines()
            .map(|l| format!("  => {l}\n"))
            .collect::<String>()
    );
    if let Some(e) = &o.error {
        println!(
            "  runtime error: {}",
            e.replace('\n', "\n                 ")
        );
    }
}

fn timing() {
    let src =
        "fun fib(n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }\nprint(fib(27));";
    let mut times = vec![];
    for be in [Backend::Tree, Backend::Vm] {
        let t0 = Instant::now();
        let o = run_source(src, be, DEFAULT_FUEL);
        assert_eq!((o.out.as_str(), o.error), ("196418\n", None), "{be:?}");
        times.push(t0.elapsed());
    }
    println!(
        "fib(27) = 196418: tree-walk {:.0?}, bytecode VM {:.0?} ({:.1}x)   [printed only, not asserted]",
        times[0],
        times[1],
        times[0].as_secs_f64() / times[1].as_secs_f64().max(1e-9)
    );
}

fn run_all() {
    let t0 = Instant::now();
    let (tree_runs, vm_runs) = run_suite();
    println!(
        "hand-written suite: {tree_runs} programs on the tree-walker, {vm_runs} on the bytecode VM, exact output and exact errors/stack traces"
    );
    check_static_errors();
    println!(
        "static diagnostics: {} cases (resolver rules, panic-mode recovery reports 3 syntax errors at once, warnings)",
        compile_error_cases().len() + 4
    );
    check_limits();
    println!(
        "limits: call depth {MAX_CALL_DEPTH} -> 'Stack overflow.' with a {}-frame trace, fuel limit stops runaway loops (both back ends)",
        MAX_CALL_DEPTH + 1
    );
    println!(
        "hostile input: {} groups of checks (bad escapes, deep source, many errors, huge values and chains)",
        check_hostile()
    );
    let (ok_n, err_n, lines) = check_differential(300);
    println!(
        "differential: 300 generated programs ({lines} lines) give identical output and errors on both back ends ({ok_n} printed output, {err_n} ended in the same runtime error)"
    );

    println!();
    show_script(
        "sample 1: closures and recursion (tree-walk)",
        "fun makeCounter() {\n  var n = 0;\n  fun tick() { n = n + 1; return n; }\n  return tick;\n}\nvar c = makeCounter();\nprint(\"count: \" + str(c()) + \", \" + str(c()) + \", \" + str(c()));\nfun fib(n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }\nprint(\"fib(15) = \" + str(fib(15)));",
        Backend::Tree,
    );
    let class_src = "class Account {\n  init(owner, balance) { this.owner = owner; this.balance = balance; }\n  withdraw(n) {\n    if (n > this.balance) return this.fail(n);\n    this.balance = this.balance - n;\n    return this.balance;\n  }\n}\nvar a = Account(\"ann\", 100);\nprint(a.withdraw(30));\nprint(a.withdraw(500));";
    show_script(
        "sample 2: classes and a runtime error with a stack trace (tree-walk)",
        class_src,
        Backend::Tree,
    );
    let o = run_source(class_src, Backend::Tree, DEFAULT_FUEL);
    assert_eq!(o.out, "70\n");
    assert_eq!(
        o.error.as_deref(),
        Some("Undefined property 'fail'.\n[line 4] in withdraw()\n[line 11] in script")
    );
    let bad = "var greeting = \"hi\";\nprint(greeting + );\nfun 42() {}\nvar ok = 1;";
    println!("--- sample 3: syntax errors with carets (panic-mode recovery reports both) ---");
    if let Err(diags) = diagnose(bad) {
        assert_eq!(diags.len(), 2);
        for d in &diags {
            println!("{}", d.render(bad));
        }
    }
    println!();
    timing();
    println!("all checks passed in {:.2?}", t0.elapsed());
}

fn main() {
    // Tree-walking recursion uses several Rust frames per script call, so give the interpreter a roomy stack.
    let h = std::thread::Builder::new()
        .stack_size(INTERPRETER_STACK)
        .spawn(run_all)
        .expect("spawn interpreter thread");
    if h.join().is_err() {
        std::process::exit(1);
    }
}
