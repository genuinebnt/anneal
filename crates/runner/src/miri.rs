//! `[miri]`: once every test passes, the problem's Miri tests run again under Miri, which catches what no
//! host test can: undefined behaviour in `unsafe` code, data races and orderings too weak to publish a write
//! (a spinlock whose lock is `Relaxed` passes every host test and fails under Miri on every seed).
//!
//! One `cargo +<nightly> miri test` per test file that holds Miri tests, with `--test-threads=1` and
//! `-Zmiri-many-seeds=0..N`, so each test runs under N thread schedules (in parallel, one per CPU). The
//! results replace the tests' own outcomes: a test passes only when it passed natively and under Miri. A
//! failed test carries Miri's report, cut to the learner's files.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::ansi::strip_ansi;
use crate::exec::{self, Program};
use crate::result::{MiriReport, Outcome, RunStatus, Suite, TestOutcome};
use crate::{Diagnostic, RunnerError, Sandbox, Submission, parse};

/// The nightly the runner image installs Miri from (`docker/runner.Dockerfile`, `ARG MIRI_TOOLCHAIN`), with its
/// sysroot built at image build time. Host runs use it too unless `ANNEAL_MIRI_TOOLCHAIN` names another.
pub const MIRI_TOOLCHAIN: &str = "nightly-2026-09-07";

/// Where the image keeps Miri's prebuilt sysroot (`MIRI_SYSROOT`), so runs need no network.
pub const MIRI_SYSROOT: &str = "/opt/miri-sysroot";

/// The toolchain `cargo +…` names for a sandbox: the image's own in Docker, else the override or the pin.
pub(crate) fn toolchain(sandbox: &Sandbox) -> String {
    match sandbox {
        Sandbox::Docker { .. } => MIRI_TOOLCHAIN.to_owned(),
        Sandbox::Host => std::env::var("ANNEAL_MIRI_TOOLCHAIN").ok().filter(|t| !t.is_empty()).unwrap_or_else(|| MIRI_TOOLCHAIN.to_owned()),
    }
}

/// `MIRIFLAGS` for a run: the problem's flags, then the seeds.
pub(crate) fn flags(m: &crate::Miri<'_>) -> String {
    let mut f: Vec<String> = m.flags.to_vec();
    if m.seeds > 1 {
        f.push(format!("-Zmiri-many-seeds=0..{}", m.seeds));
    }
    f.join(" ")
}

/// Whether `source` defines the test `path` (`name`, or `module::name` for a test inside a module): its last segment
/// as a function. The content check makes every Miri test one.
pub(crate) fn defines(source: &str, path: &str) -> bool {
    let name = path.rsplit("::").next().unwrap_or(path);
    source.match_indices(&format!("fn {name}(")).any(|(i, _)| source[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '_'))
}

pub(crate) struct Step {
    pub status: RunStatus,
    pub report: MiriReport,
    pub diagnostics: Vec<Diagnostic>,
}

/// What a learner sees when Miri itself could not run. Nothing from the server (paths, cargo's output) goes in it.
pub(crate) const UNAVAILABLE: &str = "Miri, the checker for undefined behaviour and data races, is unavailable on this server right now. \
Your code passed every other test; submit again later.";

/// Runs the Miri tests of every suite present and folds the results into `tests`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run(
    sandbox: &Sandbox,
    toolchain: &str,
    work: &Path,
    target: &Path,
    sub: &Submission<'_>,
    m: crate::Miri<'_>,
    offline: bool,
    tests: &mut [TestOutcome],
) -> Result<Step, RunnerError> {
    let start = Instant::now();
    let deadline = start + m.timeout;
    let mut report = MiriReport { seeds: m.seeds.max(1), listed: 0, ran: 0, failed: 0, timed_out: false, unavailable: false, duration_ms: 0, detail: None };
    let mut status = RunStatus::Passed;
    let mut diagnostics = Vec::new();
    let suites = [(Suite::Visible, "visible", Some(sub.visible_tests)), (Suite::Hidden, "hidden", sub.hidden_tests)];
    let per_suite: Vec<(Suite, &str, Vec<&str>)> = suites
        .into_iter()
        .filter_map(|(suite, file, source)| {
            let source = source?;
            Some((suite, file, m.tests.iter().map(String::as_str).filter(|n| defines(source, n)).collect::<Vec<_>>()))
        })
        .filter(|(_, _, names)| !names.is_empty())
        .collect();
    report.listed = per_suite.iter().map(|(_, _, n)| n.len()).sum();
    for (i, (suite, file, names)) in per_suite.iter().enumerate() {
        let plus = format!("+{toolchain}");
        let mut args: Vec<&str> = vec![&plus, "miri", "test"];
        if offline {
            args.push("--offline");
        }
        args.extend(["--message-format=json-diagnostic-rendered-ansi", "--test", file, "--"]);
        args.extend(["-Z", "unstable-options", "--format", "json", "--test-threads=1", "--exact"]);
        args.extend(names.iter().copied());
        let limit = deadline.saturating_duration_since(Instant::now()).max(Duration::from_secs(1));
        let out = exec::run_env(sandbox, work, target, Program::Cargo, &args, &[("MIRIFLAGS", flags(&m))], limit).await?;

        let verdict = if parse::build_failed(&out.stdout) {
            // Errors in the learner's files are theirs to fix; anything else (no sysroot, a broken toolchain) is ours.
            let theirs: Vec<Diagnostic> = parse::diagnostics(&out.stdout).into_iter().filter(|d| d.is_error() && !d.spans.is_empty()).collect();
            if !theirs.is_empty() {
                diagnostics.extend(theirs);
                report.duration_ms = start.elapsed().as_millis() as u64;
                return Ok(Step { status: RunStatus::CompileError, report, diagnostics });
            }
            Verdict::Unavailable
        } else {
            fold(names, &parse::tests_of_one_file(&out.stdout, *suite), &out.stderr, out.exit_code, out.timed_out, m.seeds, m.timeout)
        };
        match verdict {
            Verdict::Unavailable => {
                report.unavailable = true;
                report.detail = Some(tail(&out.stderr));
                for (suite, _, names) in &per_suite[i..] {
                    for name in names {
                        mark(tests, *suite, name, Outcome::Failed, UNAVAILABLE.to_owned());
                    }
                }
                report.failed += per_suite[i..].iter().map(|(_, _, n)| n.len()).sum::<usize>();
                status = RunStatus::Failed;
                break;
            }
            Verdict::Results { marks, ran } => {
                report.ran += ran;
                report.failed += marks.len();
                for (name, outcome, text) in marks {
                    mark(tests, *suite, &name, outcome, bound(&text));
                }
                if out.timed_out {
                    report.timed_out = true;
                    status = RunStatus::Timeout;
                    break;
                }
                if report.failed > 0 {
                    status = RunStatus::Failed;
                }
            }
        }
    }
    report.duration_ms = start.elapsed().as_millis() as u64;
    Ok(Step { status, report, diagnostics })
}

pub(crate) enum Verdict {
    /// Miri never started the test binary: no toolchain, no sysroot, no `cargo miri`.
    Unavailable,
    /// The tests to fail, with what to show, and how many listed tests ran under Miri.
    Results { marks: Vec<(String, Outcome, String)>, ran: usize },
}

/// Judges one `cargo miri test` from what it printed and how it ended. A listed test passes only if it ran and passed
/// under every seed that reached it, and the process ended cleanly; anything else fails a test, so a Miri that dies
/// quietly (killed, out of memory, `process::exit`) never counts as a pass.
pub(crate) fn fold(names: &[&str], runs: &[TestOutcome], stderr: &str, exit: Option<i32>, timed_out: bool, seeds: u32, limit: Duration) -> Verdict {
    let plain = strip_ansi(stderr);
    let started = plain.lines().any(|l| l.trim_start().starts_with("Running tests/"));
    // Cargo prints `Running tests/…` just before Miri interprets the binary: without it Miri never ran our code.
    if !started && !timed_out {
        return Verdict::Unavailable;
    }
    let error = report_text(stderr);
    let seed = failing_seed(stderr);
    let head = heading(seed, seeds);
    let unfinished = |n: &str| runs.iter().any(|t| t.name == n && t.outcome == Outcome::TimedOut);
    let reached = |n: &str| runs.iter().any(|t| t.name == n);
    // Who Miri's error belongs to: the tests its backtrace or thread names (libtest names a test's thread after it);
    // else the tests a seed was still running when the interpreter stopped (other seeds stop with it, so this is a
    // guess); else every test that ran (a leak with no test in its backtrace).
    let blamed: Vec<&str> = match &error {
        None => Vec::new(),
        Some(e) => {
            let named = blamed_tests(e, names);
            let stopped: Vec<&str> = names.iter().copied().filter(|n| unfinished(n)).collect();
            if !named.is_empty() {
                named
            } else if !stopped.is_empty() {
                stopped
            } else {
                names.iter().copied().filter(|n| reached(n)).collect()
            }
        }
    };
    let error = error.map(|e| cut(&e));
    let mut marks = Vec::new();
    for &name in names {
        let mine: Vec<&TestOutcome> = runs.iter().filter(|t| t.name == name).collect();
        if let Some(f) = mine.iter().find(|t| t.outcome == Outcome::Failed) {
            // An ordinary panic under Miri: a weak memory read or a spurious CAS failure broke an assertion.
            let why = f.check.as_ref().map(|c| format!("expected {}, got {}", c.expected, c.got)).or_else(|| f.panic.clone()).unwrap_or_default();
            marks.push((name.to_owned(), Outcome::Failed, format!("{head}{why}")));
        } else if blamed.contains(&name) {
            marks.push((name.to_owned(), Outcome::Failed, format!("{head}{}", error.clone().unwrap_or_default())));
        } else if timed_out && (mine.is_empty() || unfinished(name)) {
            marks.push((name.to_owned(), Outcome::TimedOut, timeout_text(limit)));
        } else if exit == Some(0) && mine.is_empty() {
            marks.push((name.to_owned(), Outcome::Failed, format!("Miri: no test named {name} ran. A test inside a module is listed by its path, e.g. module::{name}")));
        } else if exit == Some(0) && unfinished(name) {
            marks.push((name.to_owned(), Outcome::Failed, "Miri: this test never finished under Miri: the process ended in the middle of it (does the code exit the process?)".to_owned()));
        }
    }
    if marks.is_empty() && !timed_out && exit != Some(0) {
        // It failed, and said nothing we could pin on a test: killed, out of memory, or `process::exit` with a code.
        let how = ended_how(&plain).unwrap_or_else(|| exit.map_or("killed by a signal".to_owned(), |c| format!("exit status {c}")));
        let text = match &error {
            Some(e) => format!("{head}{e}"),
            None => format!("Miri: the test binary stopped without reporting an error ({how}); this test did not finish under Miri"),
        };
        let stopped: Vec<&str> = names.iter().copied().filter(|n| unfinished(n) || !reached(n)).collect();
        let hit = if stopped.is_empty() { names.to_vec() } else { stopped };
        marks.extend(hit.into_iter().map(|n| (n.to_owned(), Outcome::Failed, text.clone())));
    }
    let ran = names.iter().filter(|n| reached(n)).count();
    Verdict::Results { marks, ran }
}

/// How cargo says the test binary ended: `exit status: 3`, `signal: 9, SIGKILL: kill`.
fn ended_how(plain: &str) -> Option<String> {
    plain.lines().find(|l| l.contains("process didn't exit successfully")).and_then(|l| {
        let open = l.rfind('(')?;
        Some(l[open + 1..].trim_end().trim_end_matches(')').to_owned())
    })
}

/// The end of what cargo printed, for the author (`anneal verify`); never sent to a learner.
fn tail(stderr: &str) -> String {
    let plain = strip_ansi(stderr);
    let lines: Vec<&str> = plain.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(12)..].join("\n")
}

/// At most [`MAX_LINES`] lines and [`MAX_CHARS`] characters, for anything shown from a Miri run.
fn bound(text: &str) -> String {
    let mut t = cut(text);
    if t.len() > MAX_CHARS {
        let mut end = MAX_CHARS;
        while !t.is_char_boundary(end) {
            end -= 1;
        }
        t.truncate(end);
        t.push_str("\n… (cut)");
    }
    t
}

fn heading(seed: Option<u64>, seeds: u32) -> String {
    match seed {
        Some(s) if seeds > 1 => format!("Miri: failed under seed {s} of 0..{seeds} (reproduce with MIRIFLAGS=-Zmiri-seed={s})\n"),
        _ => "Miri: failed under Miri\n".to_owned(),
    }
}

fn timeout_text(limit: Duration) -> String {
    format!("Miri: did not finish within the {}s Miri time limit", limit.as_secs())
}

fn mark(tests: &mut [TestOutcome], suite: Suite, name: &str, outcome: Outcome, text: String) {
    // A test listed by its bare name may live in a module: its native result is under `module::name`.
    let found = tests.iter().position(|t| t.suite == suite && t.name == name).or_else(|| tests.iter().position(|t| t.suite == suite && t.name.ends_with(&format!("::{name}"))));
    if let Some(t) = found.map(|i| &mut tests[i]) {
        t.outcome = outcome;
        t.check = None;
        t.panic = Some(text);
    }
}

/// The first `FAILING SEED: n` Miri printed.
pub(crate) fn failing_seed(stderr: &str) -> Option<u64> {
    strip_ansi(stderr).lines().find_map(|l| l.trim().strip_prefix("FAILING SEED:")?.trim().parse().ok())
}

/// Test names a report mentions: as a backtrace frame (`1: miri_two_threads::{closure#0}`) or as a thread
/// (`` on thread `miri_two_threads` ``).
fn blamed_tests<'n>(report: &str, names: &[&'n str]) -> Vec<&'n str> {
    let frames: Vec<&str> = report.lines().filter_map(|l| l.trim().split_once(": ").filter(|(n, _)| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty()).map(|(_, f)| f)).collect();
    names
        .iter()
        .copied()
        .filter(|n| frames.iter().any(|f| *f == *n || f.starts_with(&format!("{n}::"))) || report.contains(&format!("thread `{n}`")))
        .collect()
}

/// A source path from the learner's package: the library or a test file (not anneal's prelude).
fn user_path(path: &str) -> bool {
    let p = path.strip_prefix("/work/").unwrap_or(path);
    p.starts_with("src/") || (p.starts_with("tests/") && !p.starts_with("tests/anneal/"))
}

const MAX_LINES: usize = 40;
const MAX_CHARS: usize = 4000;

/// Miri's first error, cut to what helps: the message, the snippets and backtrace frames in the learner's files,
/// and none of the generic help. `None` when Miri reported no error (an ordinary panic, or a clean run).
pub(crate) fn report_text(stderr: &str) -> Option<String> {
    let plain = strip_ansi(stderr);
    let lines: Vec<&str> = plain.lines().collect();
    let start = lines.iter().position(|l| {
        l.starts_with("error: ") && !l.starts_with("error: test failed") && !l.starts_with("error: aborting") && !l.starts_with("error: could not compile")
    })?;
    let mut out: Vec<String> = Vec::new();
    // Whether the snippet lines (` |`, `12 | …`) after the last `-->` belong to a learner's file.
    let mut keep_snippet = true;
    let mut in_backtrace = false;
    let mut i = start;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if line.trim().is_empty() {
            break;
        }
        let t = line.trim_start();
        if let Some(path) = t.strip_prefix("--> ") {
            keep_snippet = user_path(path);
            if keep_snippet {
                out.push(line.replace("/work/", ""));
            }
            continue;
        }
        if t.starts_with('|') || t.split_once('|').is_some_and(|(n, _)| !n.trim().is_empty() && n.trim().chars().all(|c| c.is_ascii_digit())) || t == "..." {
            if keep_snippet {
                out.push(line.to_owned());
            }
            continue;
        }
        if t.starts_with("= help: this indicates a bug in the program") || t.starts_with("= help: see https://") || t.starts_with("note: some details are omitted") {
            continue;
        }
        if t == "= note: stack backtrace:" || t.starts_with("= note: inside ") {
            in_backtrace = t == "= note: stack backtrace:";
            if in_backtrace {
                out.push(line.to_owned());
                continue;
            }
            // Older Miri: one `inside … at path` line per frame.
            if t.rsplit_once(" at ").is_some_and(|(_, p)| user_path(p)) {
                out.push(line.replace("/work/", ""));
            }
            continue;
        }
        if in_backtrace {
            // `N: function` followed by `at path:line:col`.
            if t.split_once(": ").is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
                let at = lines.get(i).map(|l| l.trim_start()).filter(|l| l.starts_with("at "));
                if let Some(at) = at {
                    i += 1;
                    if user_path(&at[3..]) {
                        out.push(line.to_owned());
                        out.push(lines[i - 1].replace("/work/", ""));
                    }
                }
                continue;
            }
            if t.starts_with("at ") {
                continue;
            }
            in_backtrace = false;
        }
        keep_snippet = true;
        out.push(line.to_owned());
    }
    Some(out.join("\n"))
}

/// At most [`MAX_LINES`] lines of a report.
fn cut(report: &str) -> String {
    let lines: Vec<&str> = report.lines().collect();
    if lines.len() <= MAX_LINES {
        return report.to_owned();
    }
    format!("{}\n… (cut)", lines[..MAX_LINES].join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RACE: &str = "   Compiling solution v0.1.0 (/work)
     Running tests/visible.rs (/target/miri/x86_64-unknown-linux-gnu/debug/deps/visible-1)
Trying seed: 0
Trying seed: 1
\x1b[1m\x1b[91merror\x1b[0m: Undefined Behavior: Data race detected between (1) non-atomic write on thread `unnamed-4` and (2) retag write of type `u32` on thread `unnamed-3` at alloc430025+0x10
 --> src/lib.rs:9:28
  |
9 |         let r = f(unsafe { &mut *self.data.get() });
  |                            ^^^^^^^^^^^^^^^^^^^^^ (2) just happened here
  |
help: and (1) occurred earlier here
 --> tests/visible.rs:8:112
  |
8 |     for _ in 0..3 { l.with(|x| *x += 1); }
  |                                ^^^^^^^
  = help: retags occur on all (re)borrows and as well as when references are copied or moved
  = help: this indicates a bug in the program: it performed an invalid operation, and caused Undefined Behavior
  = help: see https://doc.rust-lang.org/nightly/reference/behavior-considered-undefined.html for further information
  = note: this is on thread `unnamed-3`
  = note: stack backtrace:
          0: std::ptr::write::<u32>
              at /rustc/5a2be9f5f/library/core/src/ptr/mod.rs:1400:9: 1400:30
          1: solution::SpinLock::<u32>::with::<()>
              at src/lib.rs:9:28: 9:49
          2: miri_two_threads::{closure#0}::{closure#0}
              at tests/visible.rs:8:101: 8:120
note: the last function in that backtrace got called indirectly due to this code

FAILING SEED: 1
error: test failed, to rerun pass `--test visible`
";

    #[test]
    fn report_keeps_the_learners_files_only() {
        let r = report_text(RACE).expect("a report");
        assert!(r.starts_with("error: Undefined Behavior: Data race detected"), "{r}");
        assert!(r.contains(" --> src/lib.rs:9:28") && r.contains(" --> tests/visible.rs:8:112"), "{r}");
        assert!(r.contains("retags occur") && r.contains("this is on thread"), "{r}");
        assert!(!r.contains("library/core") && !r.contains("std::ptr::write"), "std frames go: {r}");
        assert!(r.contains("1: solution::SpinLock") && r.contains("at src/lib.rs:9:28"), "{r}");
        assert!(!r.contains("indicates a bug") && !r.contains("https://"), "generic help goes: {r}");
        assert!(!r.contains("FAILING SEED") && !r.contains("test failed"), "{r}");
        assert_eq!(failing_seed(RACE), Some(1));
        assert_eq!(blamed_tests(&r, &["miri_two_threads", "miri_other"]), ["miri_two_threads"]);
    }

    #[test]
    fn snippets_in_std_are_dropped_and_long_reports_cut() {
        let stderr = "error: Undefined Behavior: out-of-bounds pointer use\n --> /rustc/abc/library/core/src/ptr/mod.rs:10:5\n   |\n10 |     copy_nonoverlapping(src, dst, 1)\n   |     ^^^^ here\n   |\n  = note: this is on thread `main`\nnote: inside `solution::MiniVec::<i32>::push`\n --> /work/src/lib.rs:40:9\n   |\n40 |         ptr::write(self.ptr.add(self.len), v);\n   |         ^^^^\n";
        let r = report_text(stderr).unwrap();
        assert!(!r.contains("copy_nonoverlapping") && !r.contains("library/core"), "{r}");
        assert!(r.contains(" --> src/lib.rs:40:9") && r.contains("ptr::write(self.ptr.add"), "{r}");

        let long = format!("error: memory leaked: alloc1\n{}", "  = note: x\n".repeat(80));
        assert_eq!(cut(&report_text(&long).unwrap()).lines().count(), MAX_LINES + 1);
        assert_eq!(report_text("thread 'x' panicked\nerror: test failed, to rerun pass `--test hidden`\n"), None);
    }

    #[test]
    fn finds_test_functions_and_builds_flags() {
        let src = "#[test]\nfn miri_push() {}\n#[test]\nfn not_miri_push() {}\n";
        assert!(defines(src, "miri_push") && defines(src, "not_miri_push") && !defines(src, "push"));
        assert!(!defines("fn not_miri_pop() {}", "miri_pop"));
        let flags_in = ["-Zmiri-compare-exchange-weak-failure-rate=0.5".to_owned()];
        let m = crate::Miri { tests: &[], seeds: 8, flags: &flags_in, timeout: Duration::from_secs(5) };
        assert_eq!(flags(&m), "-Zmiri-compare-exchange-weak-failure-rate=0.5 -Zmiri-many-seeds=0..8");
        assert_eq!(flags(&crate::Miri { seeds: 1, flags: &[], ..m }), "");
    }

    fn outcome(name: &str, outcome: Outcome) -> TestOutcome {
        TestOutcome { suite: Suite::Visible, name: name.into(), outcome, duration_ms: None, check: None, panic: None, stdout: String::new() }
    }

    const STARTED: &str = "     Running tests/visible.rs (target/miri/debug/deps/visible-1)\n";
    const LIMIT: Duration = Duration::from_secs(60);

    fn marks(v: Verdict) -> Vec<(String, Outcome, String)> {
        match v {
            Verdict::Results { marks, .. } => marks,
            Verdict::Unavailable => panic!("judged unavailable"),
        }
    }

    #[test]
    fn a_quiet_crash_is_never_a_pass() {
        let names = ["miri_a", "miri_b"];
        // Killed (out of memory, say) while miri_b ran: cargo says how, Miri says nothing.
        let killed = format!("{STARTED}error: test failed, to rerun pass `--test visible`\n\nCaused by:\n  process didn't exit successfully: `/srv/x/cargo-miri runner …` (signal: 9, SIGKILL: kill)\n");
        let runs = [outcome("miri_a", Outcome::Passed), outcome("miri_b", Outcome::TimedOut)];
        let m = marks(fold(&names, &runs, &killed, Some(101), false, 4, LIMIT));
        assert_eq!(m.iter().map(|(n, o, _)| (n.as_str(), *o)).collect::<Vec<_>>(), [("miri_b", Outcome::Failed)]);
        assert!(m[0].2.contains("signal: 9, SIGKILL: kill") && !m[0].2.contains("/srv"), "{}", m[0].2);

        // `process::exit(3)` before any test reported: every listed test fails.
        let exit3 = format!("{STARTED}error: test failed\n  process didn't exit successfully: `x` (exit status: 3)\n");
        let m = marks(fold(&names, &[], &exit3, Some(101), false, 4, LIMIT));
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[0].2.contains("exit status: 3"));

        // `process::exit(0)` in the middle of a test: cargo is happy, the test never finished.
        let runs = [outcome("miri_a", Outcome::Passed), outcome("miri_b", Outcome::TimedOut)];
        let m = marks(fold(&names, &runs, STARTED, Some(0), false, 4, LIMIT));
        assert_eq!(m.iter().map(|(n, o, _)| (n.as_str(), *o)).collect::<Vec<_>>(), [("miri_b", Outcome::Failed)]);
        assert!(m[0].2.contains("never finished"));
    }

    #[test]
    fn a_listed_test_that_did_not_run_fails() {
        let m = marks(fold(&["miri_a", "inner::miri_b"], &[outcome("miri_a", Outcome::Passed)], STARTED, Some(0), false, 1, LIMIT));
        assert_eq!(m.len(), 1);
        assert!(m[0].2.contains("no test named inner::miri_b ran"), "{}", m[0].2);
        match fold(&["miri_a"], &[outcome("miri_a", Outcome::Passed)], STARTED, Some(0), false, 1, LIMIT) {
            Verdict::Results { marks, ran } => assert_eq!((marks.len(), ran), (0, 1)),
            Verdict::Unavailable => panic!(),
        }
        assert!(defines("mod inner {\n    #[test]\n    fn miri_b() {}\n}\n", "inner::miri_b"));
    }

    #[test]
    fn a_missing_miri_is_unavailable_and_says_nothing_of_the_server() {
        let stderr = "error: toolchain 'nightly-2026-09-07-x86_64-unknown-linux-gnu' is not installed\n";
        assert!(matches!(fold(&["miri_a"], &[], stderr, Some(1), false, 8, LIMIT), Verdict::Unavailable));
        assert!(!UNAVAILABLE.contains('/'));
        assert_eq!(bound(&"x".repeat(10_000)).len(), MAX_CHARS + "\n… (cut)".len());
    }

    #[test]
    fn the_image_installs_the_pinned_nightly() {
        let dockerfile = include_str!("../../../docker/runner.Dockerfile");
        assert!(dockerfile.contains(&format!("ARG MIRI_TOOLCHAIN={MIRI_TOOLCHAIN}")), "docker/runner.Dockerfile must pin {MIRI_TOOLCHAIN}");
        assert!(dockerfile.contains(&format!("MIRI_SYSROOT={MIRI_SYSROOT}")), "the image must build the sysroot into {MIRI_SYSROOT}");
    }
}
