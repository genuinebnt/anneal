//! The public API as a reader would use it: run a script on either back end, and read the diagnostics. These are the
//! samples the demo binary shows.

use toy_language_interpreter::{Backend, DEFAULT_FUEL, diagnose, on_interpreter_stack, run_source};

const ACCOUNT: &str = "class Account {\n  init(owner, balance) { this.owner = owner; this.balance = balance; }\n  withdraw(n) {\n    if (n > this.balance) return this.fail(n);\n    this.balance = this.balance - n;\n    return this.balance;\n  }\n}\nvar a = Account(\"ann\", 100);\nprint(a.withdraw(30));\nprint(a.withdraw(500));";

#[test]
fn closures_count_and_recursion_works_on_both_back_ends() {
    let src = "fun makeCounter() {\n  var n = 0;\n  fun tick() { n = n + 1; return n; }\n  return tick;\n}\nvar c = makeCounter();\nprint(\"count: \" + str(c()) + \", \" + str(c()) + \", \" + str(c()));\nfun fib(n) { if (n < 2) return n; return fib(n - 1) + fib(n - 2); }\nprint(\"fib(15) = \" + str(fib(15)));";
    for be in [Backend::Tree, Backend::Vm] {
        let o = on_interpreter_stack(move || run_source(src, be, DEFAULT_FUEL));
        assert_eq!(
            (o.out.as_str(), o.error),
            ("count: 1, 2, 3\nfib(15) = 610\n", None),
            "{be:?}"
        );
    }
}

#[test]
fn a_runtime_error_carries_a_stack_trace() {
    let o = on_interpreter_stack(|| run_source(ACCOUNT, Backend::Tree, DEFAULT_FUEL));
    assert_eq!(o.out, "70\n");
    assert_eq!(
        o.error.as_deref(),
        Some("Undefined property 'fail'.\n[line 4] in withdraw()\n[line 11] in script")
    );
}

#[test]
fn the_bytecode_back_end_reports_classes_as_unsupported() {
    let o = on_interpreter_stack(|| run_source(ACCOUNT, Backend::Vm, DEFAULT_FUEL));
    assert!(o.unsupported && o.out.is_empty() && o.error.is_none());
}

#[test]
fn syntax_errors_are_all_reported_with_carets() {
    let bad = "var greeting = \"hi\";\nprint(greeting + );\nfun 42() {}\nvar ok = 1;";
    let diags = diagnose(bad).expect_err("two syntax errors");
    let shown: Vec<String> = diags.iter().map(|d| d.render(bad)).collect();
    assert_eq!(
        shown,
        [
            "[line 2:18] Error at ')': Expect expression.\n   2 | print(greeting + );\n     |                  ^",
            "[line 3:5] Error at '42': Expect function name.\n   3 | fun 42() {}\n     |     ^^",
        ]
    );
}

#[test]
fn warnings_do_not_stop_a_run() {
    let warnings =
        diagnose("{ var unused = 1; var used = 2; print(used); }").expect("only a warning");
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].short("{ var unused = 1; var used = 2; print(used); }"),
        "[line 1:7] Warning at 'unused': Local variable is never used."
    );
}
