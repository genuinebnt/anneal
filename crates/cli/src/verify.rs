//! `anneal verify`: every ready problem checked end to end, the way the live app grades it.
//!
//! Each submission runs exactly as Submit does in the app (`crates/api`): the host runner with clippy on, so a clippy
//! error fails the run before any test. On top of what a run reports:
//! - the reference solution must pass, clippy included;
//! - a clippy error in a test file fails the problem: it breaks the problem for every learner;
//! - the starter must not carry a clippy error that isn't the learner's job (see [`starter_issues`]);
//! - a `wrong/` solution must be rejected by a test (or a broken rule), not by clippy or the compiler;
//! - every Rust file is formatted the way the editor's rustfmt formats it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::Arc;
use std::time::Duration;

use anneal_content::{Catalog, Language, Mode, Status};
use anneal_runner::{Diagnostic, Outcome, RunResult, RunStatus, Runner, RunnerConfig, Sandbox, Submission, strip_ansi};
use tokio::io::AsyncWriteExt;

/// The edition problem crates are built with (the manifest in `crates/runner/src/project.rs`); rustfmt formats with it.
pub(crate) const PROBLEM_EDITION: &str = "2021";

pub(crate) struct Case {
    pub id: String,
    pub dir: PathBuf,
    pub mode: Mode,
    pub language: Language,
    pub starter: String,
    pub solution: String,
    pub visible: String,
    pub hidden: String,
    pub wrong: Vec<(String, String)>,
    pub rules: Option<anneal_content::Rules>,
    pub crates: Vec<String>,
    pub perf: anneal_runner::Perf,
    pub miri: Option<anneal_content::Miri>,
}

impl Case {
    /// The Rust files rustfmt checks, as (path in the problem folder, contents). Absent files are skipped.
    fn rust_files(&self) -> Vec<(String, &str)> {
        if self.language != Language::Rust {
            return Vec::new();
        }
        let mut files: Vec<(String, &str)> = [
            ("solution.rs", &self.solution),
            ("starter.rs", &self.starter),
            ("tests/visible.rs", &self.visible),
            ("tests/hidden.rs", &self.hidden),
        ]
        .into_iter()
        .filter(|(name, _)| self.dir.join(name).is_file())
        .map(|(name, code)| (name.to_owned(), code.as_str()))
        .collect();
        files.extend(self.wrong.iter().map(|(name, code)| (format!("wrong/{name}.rs"), code.as_str())));
        files
    }
}

pub(crate) async fn verify(catalog: &Catalog, track: Option<&str>, jobs: usize) -> anyhow::Result<ExitCode> {
    // As the app's Submit runs it: `RunnerConfig::new` turns clippy on, and nothing here turns it off.
    let config = RunnerConfig::new(Sandbox::Host, anneal_runner::default_work_root());
    let runner = Arc::new(Runner::new(config));
    let slots = Arc::new(tokio::sync::Semaphore::new(jobs.max(1)));
    let mut tasks = tokio::task::JoinSet::new();
    for t in &catalog.tracks {
        if track.is_some_and(|c| !t.code.eq_ignore_ascii_case(c) && t.slug != c) {
            continue;
        }
        // DSA problems are LeetCode links: there's nothing to run.
        for p in t.problems.iter().filter(|p| p.meta.status == Status::Ready && p.dsa.is_none()) {
            let f = &p.files;
            let case = Case {
                id: p.id.clone(),
                dir: p.dir.clone(),
                mode: p.meta.mode,
                language: p.meta.language,
                starter: f.starter.clone().unwrap_or_default(),
                solution: f.solution.clone().unwrap_or_default(),
                visible: f.visible_tests.clone().unwrap_or_default(),
                hidden: f.hidden_tests.clone().unwrap_or_default(),
                wrong: f.wrong.clone(),
                rules: p.meta.rules.clone(),
                crates: p.meta.crates.clone(),
                perf: crate::runner_perf(p.meta.perf),
                miri: p.meta.miri.clone(),
            };
            let (runner, slots) = (runner.clone(), slots.clone());
            tasks.spawn(async move {
                let _permit = slots.acquire_owned().await;
                let (issues, note) = verify_one(&runner, &case).await;
                (case.id, issues, note)
            });
        }
    }
    let mut results = Vec::new();
    while let Some(r) = tasks.join_next().await {
        results.push(r?);
    }
    results.sort();
    let failed = results.iter().filter(|(_, i, _)| !i.is_empty()).count();
    for (id, issues, note) in &results {
        if issues.is_empty() {
            println!("ok    {id}{note}");
        } else {
            println!("FAIL  {id}");
            for i in issues {
                println!("        {i}");
            }
        }
    }
    println!("{} problems verified, {failed} failed", results.len());
    Ok(if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}

/// The problems with `c`, and a note for its ok line (how long Miri took on the solution).
pub(crate) async fn verify_one(runner: &Runner, c: &Case) -> (Vec<String>, String) {
    let mut issues = Vec::new();
    let mut note = String::new();
    let marker = if c.language == Language::Python { "\ndef test_" } else { "#[test]" };
    let count = |src: &str| format!("\n{src}").matches(marker).count();
    // The bar from the test-hardening pass (HANDOFF §6.1): enough visible tests to explain the problem, enough
    // hidden ones to check it, and at least one wrong solution the tests are shown to reject.
    if count(&c.visible) < 5 {
        issues.push(format!("only {} visible tests; want at least 5", count(&c.visible)));
    }
    if count(&c.hidden) < 8 {
        issues.push(format!("only {} hidden tests; want at least 8", count(&c.hidden)));
    }
    if c.wrong.is_empty() {
        issues.push(format!("no wrong/<name>.{}; add a plausible wrong solution the tests reject", c.language.ext()));
    }
    issues.extend(fmt_issues(c).await);
    let broken = |code: &str| {
        let mut v = c.rules.as_ref().map(|r| anneal_rules::check(code, &c.starter, r)).unwrap_or_default();
        // Code checked by Miri may not ask whether it runs under Miri.
        if c.miri.is_some() {
            v.extend(anneal_rules::miri_cfg(code));
        }
        v
    };
    // Clippy errors in a test file with the reference solution: they fail Submit for every learner.
    let mut in_tests = BTreeSet::new();
    // The solution's own clippy errors in src/lib.rs, by lint name: a fix-it starter's lint that is gone here was the bug.
    let mut solution_lints = BTreeSet::new();

    match submit(runner, c, &c.solution).await {
        Ok(r) => {
            let e = Errors::of(&r);
            in_tests.extend(e.in_tests.iter().cloned());
            solution_lints.extend(lib_lints(&r));
            if !e.in_lib.is_empty() {
                issues.push(format!("solution fails clippy, which Submit runs: {}", e.in_lib.join("; ")));
            } else if r.status != RunStatus::Passed && !(e.only_test_clippy() && r.status == RunStatus::CompileError) {
                issues.push(format!("solution: {:?}, {}/{} passing{}", r.status, r.passed, r.total, first_problem(&r)));
            }
            for v in broken(&c.solution) {
                issues.push(format!("solution breaks rule {}: {}", v.rule, v.message));
            }
            if let Some(listed) = c.miri.as_ref().map(|m| m.tests.len()) {
                match &r.miri {
                    Some(m) if m.unavailable => {
                        issues.push(format!("solution: Miri is unavailable here: {}", m.detail.as_deref().unwrap_or("").replace('\n', " | ")))
                    }
                    Some(m) if m.ran == listed && m.listed == listed => {
                        note = format!("  (miri {:.1}s, {} tests x {} seeds)", m.duration_ms as f64 / 1000.0, m.ran, m.seeds)
                    }
                    Some(m) => issues.push(format!("solution: Miri ran {} of the {listed} [miri] tests (found {} in the test files)", m.ran, m.listed)),
                    None if r.status == RunStatus::Passed => issues.push("solution: Miri did not run".into()),
                    None => {}
                }
            }
        }
        Err(e) => issues.push(format!("solution: runner error {e}")),
    }
    match submit(runner, c, &c.starter).await {
        Ok(r) => {
            let e = Errors::of(&r);
            if r.status == RunStatus::Passed && broken(&c.starter).is_empty() {
                issues.push("starter already passes every test without breaking a rule".into());
            }
            if c.mode == Mode::Write && r.status == RunStatus::CompileError && e.rustc {
                issues.push(format!("write-it starter doesn't compile{}", first_problem(&r)));
            }
            issues.extend(starter_issues(c, &r, &solution_lints));
            // A test that clippy can judge from the starter's values (`0 > 0` once a constant is inlined): the learner's
            // first run shows a lint in a file they can't edit instead of a failing test.
            for at in e.in_tests.iter().filter(|at| !in_tests.contains(*at)) {
                issues.push(format!("with the starter, a test file fails clippy before any test runs: {at}"));
            }
        }
        Err(e) => issues.push(format!("starter: runner error {e}")),
    }
    // A wrong solution must be caught by a failing or timed-out test (or a broken rule), not by the compiler or clippy:
    // a clippy error stops the run before any test, so it would say nothing about the tests.
    // With [miri], one of them must pass every native test and fail only under Miri: that is what Miri adds.
    let mut miri_only = false;
    for (name, code) in &c.wrong {
        let file = format!("wrong/{name}.{}", c.language.ext());
        match submit(runner, c, code).await {
            Ok(r) if r.status == RunStatus::CompileError => {
                let e = Errors::of(&r);
                let lints: Vec<&String> = e.in_lib.iter().chain(&e.in_tests).collect();
                if e.rustc {
                    issues.push(format!("{file} doesn't compile{}", first_problem(&r)));
                } else if !lints.is_empty() {
                    let lints: Vec<&str> = lints.iter().map(|l| l.as_str()).collect();
                    issues.push(format!("{file} is rejected by clippy, not by a test: {}; make it clippy-clean (or allow that lint in it) so a test has to catch it", lints.join("; ")));
                }
            }
            Ok(r) if r.status == RunStatus::Passed && broken(code).is_empty() => {
                issues.push(format!("{file} passes every test; add a test that catches it"));
            }
            Ok(r) => miri_only |= r.miri.as_ref().is_some_and(|m| m.failed > 0 && !m.unavailable),
            Err(e) => issues.push(format!("{file}: runner error {e}")),
        }
    }
    for at in in_tests {
        issues.push(format!("a test file fails clippy with the solution, so Submit fails for every learner: {at}"));
    }
    if c.miri.is_some() && !miri_only {
        issues.push("no wrong/*.rs fails under Miri only; add one that passes the native tests and that Miri catches".into());
    }
    (issues, note)
}

/// The errors of one run, sorted by who has to fix them.
#[derive(Debug, Default)]
struct Errors {
    /// Clippy errors in `src/lib.rs`, the learner's file, as `clippy::lint at src/lib.rs:N`.
    in_lib: Vec<String>,
    /// Clippy errors in the problem's test files.
    in_tests: Vec<String>,
    /// Any other error: rustc's own, or a failed build without one.
    rustc: bool,
}

impl Errors {
    fn of(r: &RunResult) -> Self {
        let mut e = Errors::default();
        for d in r.diagnostics.iter().filter(|d| d.is_error()) {
            let Some(lint) = clippy_lint(d) else {
                e.rustc = true;
                continue;
            };
            let at = primary_span(d).map(|s| (s.file.as_str(), s.line_start));
            match at {
                Some((file, line)) if file.starts_with("tests/") => e.in_tests.push(format!("{lint} at {file}:{line}")),
                Some((file, line)) => e.in_lib.push(format!("{lint} at {file}:{line}")),
                None => e.in_lib.push(lint.to_owned()),
            }
        }
        e
    }

    /// Nothing but clippy errors in the test files.
    fn only_test_clippy(&self) -> bool {
        !self.in_tests.is_empty() && self.in_lib.is_empty() && !self.rustc
    }
}

/// The names of the clippy errors in `src/lib.rs`.
fn lib_lints(r: &RunResult) -> impl Iterator<Item = String> + '_ {
    r.diagnostics
        .iter()
        .filter(|d| d.is_error() && primary_span(d).is_some_and(|s| s.file == "src/lib.rs"))
        .filter_map(|d| clippy_lint(d).map(str::to_owned))
}

/// The lint name of a clippy diagnostic (`clippy::eq_op`); `None` for rustc's own.
fn clippy_lint(d: &Diagnostic) -> Option<&str> {
    d.code.as_deref().filter(|c| c.starts_with("clippy::"))
}

fn primary_span(d: &Diagnostic) -> Option<&anneal_runner::Span> {
    d.spans.iter().find(|s| s.primary).or(d.spans.first())
}

/// Clippy errors in the starter that the learner shouldn't have to fix. A write-it or stage starter is code the learner
/// didn't write, so any clippy error in it is the author's. A fix-it starter is broken on purpose, and its bug may be the
/// lint itself (a `for` that always `break`s trips `never_loop`). There a lint is the learner's job when a line diff of
/// starter and solution changes a line inside the lint's span, or when the lint is gone in the solution's run
/// (`solution_lints`, the solution's clippy errors in `src/lib.rs`); it is the author's when the solution keeps every
/// flagged line and still trips the lint.
fn starter_issues(c: &Case, r: &RunResult, solution_lints: &BTreeSet<String>) -> Vec<String> {
    let changed = changed_starter_lines(&c.starter, &c.solution);
    let mut issues = Vec::new();
    for d in r.diagnostics.iter().filter(|d| d.is_error()) {
        let Some(lint) = clippy_lint(d) else { continue };
        let Some(span) = primary_span(d).filter(|s| s.file == "src/lib.rs") else { continue };
        let line = span.line_start;
        if c.mode != Mode::Fix {
            issues.push(format!("starter fails clippy before the learner changes anything: {lint} at starter.rs:{line}"));
            continue;
        }
        let touched = (span.line_start..=span.line_end.max(span.line_start)).any(|l| changed.contains(&l));
        if !touched && solution_lints.contains(lint) {
            issues.push(format!("starter fails clippy ({lint} at starter.rs:{line}) on lines the solution keeps, and the solution trips it too, so it isn't the learner's job"));
        }
    }
    issues
}

/// The 1-based starter lines a line diff to the solution touches: lines removed or replaced, and the lines on either
/// side of a pure insertion (code added inside a block changes what the block's lint sees).
fn changed_starter_lines(starter: &str, solution: &str) -> BTreeSet<u32> {
    use similar::{ChangeTag, TextDiff};
    let mut changed = BTreeSet::new();
    let mut at = 0u32; // starter lines consumed so far
    let mut replacing = false; // inserts right after a delete replace the deleted lines
    for change in TextDiff::from_lines(starter, solution).iter_all_changes() {
        match change.tag() {
            ChangeTag::Equal => {
                at += 1;
                replacing = false;
            }
            ChangeTag::Delete => {
                at += 1;
                changed.insert(at);
                replacing = true;
            }
            ChangeTag::Insert if !replacing => changed.extend([at, at + 1].into_iter().filter(|&l| l > 0)),
            ChangeTag::Insert => {}
        }
    }
    changed
}

/// Every Rust file in the problem that the editor's rustfmt would change, or can't parse.
async fn fmt_issues(c: &Case) -> Vec<String> {
    let mut issues = Vec::new();
    for (name, code) in c.rust_files() {
        match rustfmt(&c.dir, code).await {
            Ok(formatted) if formatted == code => {}
            Ok(_) => issues.push(format!("{name} isn't rustfmt-formatted: rustfmt --edition {PROBLEM_EDITION} {}", c.dir.join(&name).display())),
            Err(e) => issues.push(format!("{name}: rustfmt failed: {e}")),
        }
    }
    issues
}

/// `code` as the editor's Format formats it (`POST /api/format`): rustfmt on stdin with the problem crates' edition.
/// It runs in `dir`, so a `rustfmt.toml` in the content tree (there is none today) would apply.
pub(crate) async fn rustfmt(dir: &Path, code: &str) -> Result<String, String> {
    let binary = std::env::var("ANNEAL_RUSTFMT").unwrap_or_else(|_| "rustfmt".into());
    let run = async {
        let mut child = tokio::process::Command::new(&binary)
            .args(["--edition", PROBLEM_EDITION, "--emit", "stdout", "--quiet"])
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        stdin.write_all(code.as_bytes()).await?;
        drop(stdin);
        child.wait_with_output().await
    };
    let out = tokio::time::timeout(Duration::from_secs(30), run)
        .await
        .map_err(|_| "rustfmt took over 30 s".to_owned())?
        .map_err(|e| format!("couldn't run {binary}: {e}"))?;
    if !out.status.success() {
        let raw = String::from_utf8_lossy(&out.stderr);
        let stderr = strip_ansi(&raw);
        return Err(stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("it can't parse the code").trim().to_owned());
    }
    String::from_utf8(out.stdout).map_err(|_| "rustfmt printed invalid UTF-8".to_owned())
}

async fn submit(runner: &Runner, c: &Case, code: &str) -> Result<RunResult, anneal_runner::RunnerError> {
    if c.language == Language::Python {
        return runner.run_python(&anneal_runner::PySubmission { code, visible_tests: &c.visible, hidden_tests: Some(&c.hidden) }).await;
    }
    let sub = Submission { lib_rs: code, visible_tests: &c.visible, hidden_tests: Some(&c.hidden), crates: &c.crates, perf: c.perf, miri: crate::runner_miri(&c.miri) };
    runner.run(&c.id, &sub).await
}

/// The first compiler error or failing test, for a one-line report.
fn first_problem(r: &RunResult) -> String {
    if let Some(d) = r.diagnostics.iter().find(|d| d.is_error()) {
        return format!(" · {}", strip_ansi(&d.rendered).lines().take(3).collect::<Vec<_>>().join(" | "));
    }
    r.tests
        .iter()
        .find(|t| t.outcome != Outcome::Passed)
        .map(|t| match &t.check {
            Some(c) => format!(" · {} expected {} got {}", t.name, c.expected, c.got),
            None => format!(" · {} {}", t.name, t.panic.as_deref().unwrap_or("")),
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anneal_runner::{Level, Span};

    fn error(code: Option<&str>, file: &str, line: u32) -> Diagnostic {
        Diagnostic {
            level: Level::Error,
            code: code.map(str::to_owned),
            message: "boom".into(),
            rendered: format!("error: boom\n --> {file}:{line}:1"),
            spans: vec![Span { file: file.into(), line_start: line, line_end: line, col_start: 1, col_end: 2, primary: true, label: None }],
            notes: Vec::new(),
        }
    }

    fn compile_error(diagnostics: Vec<Diagnostic>) -> RunResult {
        RunResult { status: RunStatus::CompileError, diagnostics, tests: Vec::new(), passed: 0, total: 0, duration_ms: 0, miri: None }
    }

    fn case(mode: Mode, starter: &str, solution: &str) -> Case {
        Case {
            id: "t-x".into(),
            dir: PathBuf::from("."),
            mode,
            language: Language::Rust,
            starter: starter.into(),
            solution: solution.into(),
            visible: String::new(),
            hidden: String::new(),
            wrong: Vec::new(),
            rules: None,
            crates: Vec::new(),
            perf: anneal_runner::Perf::default(),
            miri: None,
        }
    }

    #[test]
    fn errors_are_sorted_by_who_fixes_them() {
        let r = compile_error(vec![
            error(Some("clippy::eq_op"), "src/lib.rs", 3),
            error(Some("clippy::absurd_extreme_comparisons"), "tests/hidden.rs", 9),
            error(Some("E0308"), "src/lib.rs", 4),
        ]);
        let e = Errors::of(&r);
        assert_eq!(e.in_lib, ["clippy::eq_op at src/lib.rs:3"]);
        assert_eq!(e.in_tests, ["clippy::absurd_extreme_comparisons at tests/hidden.rs:9"]);
        assert!(e.rustc, "E0308 is rustc's, not clippy's");
        assert!(!e.only_test_clippy());
        let only_tests = Errors::of(&compile_error(vec![error(Some("clippy::eq_op"), "tests/visible.rs", 2)]));
        assert!(only_tests.only_test_clippy());
    }

    #[test]
    fn a_failed_build_without_a_compiler_error_counts_as_rustc() {
        let mut d = error(None, "src/lib.rs", 1);
        d.spans.clear();
        assert!(Errors::of(&compile_error(vec![d])).rustc);
    }

    fn lints(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn spanning(code: &str, first: u32, last: u32) -> Diagnostic {
        let mut d = error(Some(code), "src/lib.rs", first);
        d.spans[0].line_end = last;
        d
    }

    #[test]
    fn any_clippy_error_in_a_write_starter_is_the_authors() {
        let c = case(Mode::Write, "pub fn f() {\n    todo!()\n}\n", "pub fn f() {}\n");
        let issues = starter_issues(&c, &compile_error(vec![error(Some("clippy::eq_op"), "src/lib.rs", 2)]), &lints(&[]));
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].contains("clippy::eq_op at starter.rs:2"), "{issues:?}");
        // rustc errors and test-file lints are reported elsewhere
        let other = compile_error(vec![error(Some("E0425"), "src/lib.rs", 2), error(Some("clippy::eq_op"), "tests/visible.rs", 2)]);
        assert!(starter_issues(&c, &other, &lints(&[])).is_empty());
    }

    #[test]
    fn a_fix_starter_lint_is_the_authors_only_on_kept_lines_the_solution_still_trips() {
        let starter = "pub fn f(x: u32) -> bool {\n    let same = x == x;\n    x <= u32::MIN || same\n}\n";
        let solution = "pub fn f(x: u32) -> bool {\n    let same = x == x;\n    x == 0 || same\n}\n";
        let c = case(Mode::Fix, starter, solution);
        let absurd = compile_error(vec![error(Some("clippy::absurd_extreme_comparisons"), "src/lib.rs", 3)]);
        let eq_op = compile_error(vec![error(Some("clippy::eq_op"), "src/lib.rs", 2)]);
        // line 3 is the exercise: the diff rewrites it, whatever the solution's run says
        assert!(starter_issues(&c, &absurd, &lints(&["clippy::absurd_extreme_comparisons"])).is_empty());
        // line 2 is kept and the solution trips the same lint: the learner would be blocked by the author's code
        let issues = starter_issues(&c, &eq_op, &lints(&["clippy::eq_op"]));
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].contains("lines the solution keeps"), "{issues:?}");
        // a lint the solution's run no longer has was part of the fix
        assert!(starter_issues(&c, &eq_op, &lints(&[])).is_empty());
    }

    /// The reviewer's case: the bug is `never_loop` itself. The `for` line is kept, the `break` inside it goes.
    #[test]
    fn a_fix_whose_bug_is_the_lint_is_the_learners() {
        let starter = "pub fn first_even(v: &[u32]) -> Option<u32> {\n    for &x in v {\n        if x % 2 == 0 {\n            return Some(x);\n        }\n        break;\n    }\n    None\n}\n";
        let solution = "pub fn first_even(v: &[u32]) -> Option<u32> {\n    for &x in v {\n        if x % 2 == 0 {\n            return Some(x);\n        }\n    }\n    None\n}\n";
        let c = case(Mode::Fix, starter, solution);
        assert_eq!(changed_starter_lines(starter, solution), BTreeSet::from([6]));
        // clippy spans the whole loop (lines 2 to 7): the diff changes line 6 inside it
        let whole_loop = compile_error(vec![spanning("clippy::never_loop", 2, 7)]);
        assert!(starter_issues(&c, &whole_loop, &lints(&["clippy::never_loop"])).is_empty());
        // even with a span on the kept `for` line alone, the lint is gone in the solution's run
        let for_line = compile_error(vec![error(Some("clippy::never_loop"), "src/lib.rs", 2)]);
        assert!(starter_issues(&c, &for_line, &lints(&[])).is_empty());
    }

    #[test]
    fn insertions_touch_the_lines_around_them() {
        let starter = "a\nb\nc\n";
        assert_eq!(changed_starter_lines(starter, "a\nb\nx\nc\n"), BTreeSet::from([2, 3]));
        assert_eq!(changed_starter_lines(starter, "x\na\nb\nc\n"), BTreeSet::from([1]));
        assert_eq!(changed_starter_lines(starter, "a\nB\nc\n"), BTreeSet::from([2]));
        assert!(changed_starter_lines(starter, starter).is_empty());
    }

    #[test]
    fn the_edition_is_the_one_problem_crates_are_built_with() {
        let dir = tempfile::tempdir().expect("temp dir");
        let sub = Submission { lib_rs: "", visible_tests: "", hidden_tests: None, crates: &[], perf: anneal_runner::Perf::default(), miri: None };
        anneal_runner::write_project(dir.path(), &sub, false).expect("write project");
        let manifest = std::fs::read_to_string(dir.path().join("Cargo.toml")).expect("Cargo.toml");
        assert!(manifest.contains(&format!("edition = \"{PROBLEM_EDITION}\"")), "{manifest}");
    }

    #[tokio::test]
    async fn rustfmt_accepts_formatted_code_and_reports_the_rest() {
        let dir = tempfile::tempdir().expect("temp dir");
        let formatted = "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n";
        assert_eq!(rustfmt(dir.path(), formatted).await.as_deref(), Ok(formatted));
        let messy = "pub fn add(a:i32,b:i32)->i32{a+b}\n";
        assert_eq!(rustfmt(dir.path(), messy).await.as_deref(), Ok(formatted));
        // raw strings are left exactly as written
        let raw = "pub const S: &str = r\"a  +  b\n   c\";\n";
        assert_eq!(rustfmt(dir.path(), raw).await.as_deref(), Ok(raw));
        assert!(rustfmt(dir.path(), "pub fn broken( {").await.is_err());
    }

    #[tokio::test]
    async fn every_rust_file_is_checked_and_named() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("tests")).expect("tests dir");
        for f in ["solution.rs", "starter.rs", "tests/visible.rs", "tests/hidden.rs"] {
            std::fs::write(dir.path().join(f), "").expect("write");
        }
        let mut c = case(Mode::Write, "pub fn f() {\n    todo!()\n}\n", "pub fn f(){}\n");
        c.dir = dir.path().to_owned();
        c.visible = "#[test]\nfn a() {}\n".into();
        c.hidden = "#[test] fn b() {}\n".into();
        c.wrong = vec![("w".into(), "pub fn f() {}".into())];
        let issues = fmt_issues(&c).await;
        let named: Vec<&str> = issues.iter().map(|i| i.split_whitespace().next().unwrap_or("")).collect();
        assert_eq!(named, ["solution.rs", "tests/hidden.rs", "wrong/w.rs"], "{issues:#?}");
        // Python problems aren't rustfmt's
        c.language = Language::Python;
        assert!(fmt_issues(&c).await.is_empty());
    }
}
