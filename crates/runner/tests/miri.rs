//! `[miri]`: the named tests run again under Miri once every test passed, and fail on what native tests can't see.
//!
//! The host test needs the Miri nightly (`rustup toolchain install nightly-2026-09-07 --component miri,rust-src`, or
//! `ANNEAL_MIRI_TOOLCHAIN=nightly` for another nightly with Miri); without it, it says so and passes. The Docker
//! test needs the runner image and runs with `cargo test -p anneal-runner --test miri -- --ignored`
//! (`ANNEAL_RUNNER_IMAGE` names the image, `anneal-runner:1.98` by default).

use std::path::Path;
use std::time::Duration;

use anneal_runner::{Miri, Outcome, Perf, RunResult, RunStatus, Runner, RunnerConfig, Sandbox, Submission, Suite};

/// A spinlock whose orderings are a parameter: `Relaxed` passes every native test and races under Miri.
fn spinlock(acquire: &str, release: &str) -> String {
    format!(
        r#"use std::cell::UnsafeCell;
use std::sync::atomic::{{AtomicBool, Ordering}};

pub struct SpinLock<T> {{ locked: AtomicBool, value: UnsafeCell<T> }}
unsafe impl<T: Send> Sync for SpinLock<T> {{}}

impl<T> SpinLock<T> {{
    pub fn new(value: T) -> Self {{ SpinLock {{ locked: AtomicBool::new(false), value: UnsafeCell::new(value) }} }}
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {{
        while self.locked.compare_exchange_weak(false, true, Ordering::{acquire}, Ordering::Relaxed).is_err() {{
            std::hint::spin_loop();
        }}
        let r = f(unsafe {{ &mut *self.value.get() }});
        self.locked.store(false, Ordering::{release});
        r
    }}
}}

/// Takes the lock once with a single weak CAS, as if it could not fail spuriously.
pub fn try_once(flag: &AtomicBool) -> bool {{
    flag.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_ok()
}}

/// Leaks one allocation.
pub fn leak() {{
    std::mem::forget(vec![1u8, 2, 3]);
}}
"#
    )
}

const VISIBLE: &str = r#"use solution::*;
use std::sync::Arc;

#[test]
fn counts_on_one_thread() {
    let l = SpinLock::new(1);
    l.with(|x| *x += 1);
    assert_eq!(l.with(|x| *x), 2);
}

#[test]
fn miri_two_threads() {
    let l = Arc::new(SpinLock::new(0u32));
    let hs: Vec<_> = (0..2)
        .map(|_| {
            let l = l.clone();
            std::thread::spawn(move || for _ in 0..3 { l.with(|x| *x += 1); })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    check!("2 threads x 3 increments", l.with(|x| *x), 6);
}
"#;

const HIDDEN: &str = r#"use solution::*;

#[test]
fn miri_weak_cas_taken_first_time() {
    let flag = std::sync::atomic::AtomicBool::new(false);
    let every = (0..8).all(|_| {
        flag.store(false, std::sync::atomic::Ordering::Relaxed);
        try_once(&flag)
    });
    check!("8 single weak CASes on a free flag", every, true);
}

#[test]
fn miri_leaks_nothing() {
    leak();
}
"#;

fn runner(sandbox: Sandbox) -> Runner {
    let mut cfg = RunnerConfig::new(sandbox, Path::new(env!("CARGO_TARGET_TMPDIR")).join("anneal"));
    cfg.test_timeout = Duration::from_secs(60);
    Runner::new(cfg)
}

async fn run(r: &Runner, key: &str, lib: &str, hidden: Option<&str>, tests: &[String], flags: &[String]) -> RunResult {
    let miri = Miri { tests, seeds: 4, flags, timeout: Duration::from_secs(90) };
    let sub = Submission { lib_rs: lib, visible_tests: VISIBLE, hidden_tests: hidden, crates: &[], perf: Perf::default(), miri: Some(miri) };
    r.run(key, &sub).await.expect("runner")
}

fn test<'r>(r: &'r RunResult, suite: Suite, name: &str) -> &'r anneal_runner::TestOutcome {
    r.tests.iter().find(|t| t.suite == suite && t.name == name).unwrap_or_else(|| panic!("no {name} in {r:#?}"))
}

async fn miri_checks(r: Runner, key: &str) {
    let names = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let two = names(&["miri_two_threads"]);

    // Acquire/Release: everything passes, natively and under Miri.
    let sound = run(&r, key, &spinlock("Acquire", "Release"), None, &two, &[]).await;
    assert_eq!((sound.status, sound.passed, sound.total), (RunStatus::Passed, 2, 2), "{sound:#?}");
    let m = sound.miri.clone().expect("Miri ran");
    assert_eq!((m.listed, m.ran, m.failed, m.seeds, m.timed_out), (1, 1, 0, 4, false), "{m:?}");

    // Relaxed: the native tests pass, Miri reports the data race on the Miri test only, in the learner's files.
    let relaxed = run(&r, key, &spinlock("Relaxed", "Relaxed"), None, &two, &[]).await;
    assert_eq!((relaxed.status, relaxed.passed, relaxed.total), (RunStatus::Failed, 1, 2), "{relaxed:#?}");
    assert_eq!(relaxed.miri.as_ref().map(|m| (m.ran, m.failed)), Some((1, 1)));
    let t = test(&relaxed, Suite::Visible, "miri_two_threads");
    let why = t.panic.as_deref().unwrap_or_default();
    assert_eq!(t.outcome, Outcome::Failed);
    assert!(why.starts_with("Miri: failed under seed ") && why.contains("Data race detected"), "{why}");
    assert!(why.contains("src/lib.rs") && !why.contains("/rustc/") && !why.contains(".rustup") && !why.contains("/work/"), "{why}");
    assert_eq!(test(&relaxed, Suite::Visible, "counts_on_one_thread").outcome, Outcome::Passed);

    // A native failure comes first: Miri doesn't run at all.
    // (`try_once` reports the opposite, which a native hidden test catches)
    let broken = spinlock("Acquire", "Release").replace(".is_ok()", ".is_err()");
    let failed = run(&r, key, &broken, Some(HIDDEN), &two, &[]).await;
    assert_eq!((failed.status, failed.miri.is_none()), (RunStatus::Failed, true), "{failed:#?}");

    // Flags reach Miri (weak CASes that fail spuriously half the time break the assertion) and the hidden suite
    // runs too.
    let all = names(&["miri_two_threads", "miri_weak_cas_taken_first_time", "miri_leaks_nothing"]);
    let rate = names(&["-Zmiri-compare-exchange-weak-failure-rate=0.5"]);
    let hidden = run(&r, key, &spinlock("Acquire", "Release").replace("compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err()", "compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err()"), Some(HIDDEN), &all, &rate).await;
    assert_eq!(hidden.status, RunStatus::Failed, "{hidden:#?}");
    let cas = test(&hidden, Suite::Hidden, "miri_weak_cas_taken_first_time");
    assert!(cas.panic.as_deref().is_some_and(|p| p.contains("expected true, got false")), "{cas:#?}");
    assert_eq!(test(&hidden, Suite::Visible, "miri_two_threads").outcome, Outcome::Passed, "{hidden:#?}");
}

/// Whether `cargo +<toolchain> miri` works here.
fn miri_available(toolchain: &str) -> bool {
    std::process::Command::new("cargo").args([&format!("+{toolchain}"), "miri", "--version"]).output().is_ok_and(|o| o.status.success())
}

#[tokio::test]
async fn miri_catches_what_native_tests_cannot() {
    let r = runner(Sandbox::Host);
    if !miri_available(&r.config().miri_toolchain) {
        eprintln!("skipped: no Miri on {} (install it, or set ANNEAL_MIRI_TOOLCHAIN)", r.config().miri_toolchain);
        return;
    }
    miri_checks(r, "miri-host").await;
}

#[tokio::test]
async fn a_leak_fails_the_test_that_made_it() {
    let r = runner(Sandbox::Host);
    if !miri_available(&r.config().miri_toolchain) {
        eprintln!("skipped: no Miri on {}", r.config().miri_toolchain);
        return;
    }
    let tests = vec!["miri_leaks_nothing".to_owned()];
    let res = run(&r, "miri-leak", &spinlock("Acquire", "Release"), Some(HIDDEN), &tests, &[]).await;
    assert_eq!(res.status, RunStatus::Failed, "{res:#?}");
    let leak = test(&res, Suite::Hidden, "miri_leaks_nothing");
    assert!(leak.panic.as_deref().is_some_and(|p| p.contains("memory leaked")), "{leak:#?}");
    assert_eq!(test(&res, Suite::Hidden, "miri_weak_cas_taken_first_time").outcome, Outcome::Passed);
}

/// Code that leaves the process early under Miri (`cfg!(miri)` is true there) must not pass: with a failing exit code
/// before any test reported, or with exit code 0 in the middle of a test.
#[tokio::test]
async fn leaving_the_process_under_miri_fails() {
    let r = runner(Sandbox::Host);
    if !miri_available(&r.config().miri_toolchain) {
        eprintln!("skipped: no Miri on {}", r.config().miri_toolchain);
        return;
    }
    let names = vec!["miri_two_threads".to_owned()];
    for code in [3, 0] {
        let lib = spinlock("Acquire", "Release").replace("        let r = f(", &format!("        if cfg!(miri) {{ std::process::exit({code}); }}\n        let r = f("));
        let res = run(&r, "miri-exit", &lib, None, &names, &[]).await;
        assert_eq!(res.status, RunStatus::Failed, "exit({code}): {res:#?}");
        let t = test(&res, Suite::Visible, "miri_two_threads");
        assert_eq!(t.outcome, Outcome::Failed, "exit({code}): {res:#?}");
        let why = t.panic.as_deref().unwrap_or_default();
        assert!(if code == 0 { why.contains("never finished") } else { why.contains("exit status: 3") }, "exit({code}): {why}");
    }
}

/// A test inside a module runs when it is listed by its path; listed by its bare name it fails instead of passing
/// unchecked.
#[tokio::test]
async fn tests_in_modules_need_their_path() {
    let r = runner(Sandbox::Host);
    if !miri_available(&r.config().miri_toolchain) {
        eprintln!("skipped: no Miri on {}", r.config().miri_toolchain);
        return;
    }
    let visible = format!("{VISIBLE}\nmod inner {{\n    #[test]\n    fn miri_in_a_module() {{\n        assert_eq!(solution::SpinLock::new(1).with(|x| *x), 1);\n    }}\n}}\n");
    let lib = spinlock("Acquire", "Release");
    for (listed, passes) in [("inner::miri_in_a_module", true), ("miri_in_a_module", false)] {
        let tests = vec![listed.to_owned()];
        let miri = Miri { tests: &tests, seeds: 1, flags: &[], timeout: Duration::from_secs(90) };
        let sub = Submission { lib_rs: &lib, visible_tests: &visible, hidden_tests: None, crates: &[], perf: Perf::default(), miri: Some(miri) };
        let res = r.run("miri-mod", &sub).await.unwrap();
        let m = res.miri.clone().expect("Miri ran");
        assert_eq!((res.status == RunStatus::Passed, m.listed, m.ran), (passes, 1, usize::from(passes)), "{listed}: {res:#?}");
        if !passes {
            let t = test(&res, Suite::Visible, "inner::miri_in_a_module");
            assert!(t.panic.as_deref().is_some_and(|p| p.contains("module::")), "{t:#?}");
        }
    }
}

/// When Miri can't start, the learner is told the checker is unavailable: no compile error, no server paths.
#[tokio::test]
async fn a_missing_miri_is_reported_as_unavailable() {
    let mut cfg = RunnerConfig::new(Sandbox::Host, Path::new(env!("CARGO_TARGET_TMPDIR")).join("anneal"));
    cfg.miri_toolchain = "nightly-2001-01-01".into();
    let r = Runner::new(cfg);
    let names = vec!["miri_two_threads".to_owned()];
    let res = run(&r, "miri-missing", &spinlock("Acquire", "Release"), None, &names, &[]).await;
    assert_eq!((res.status, res.diagnostics.len()), (RunStatus::Failed, 0), "{res:#?}");
    let m = res.miri.clone().unwrap();
    assert!(m.unavailable && m.detail.is_some(), "{m:?}");
    let why = test(&res, Suite::Visible, "miri_two_threads").panic.clone().unwrap_or_default();
    assert!(why.contains("unavailable") && !why.contains('/'), "{why}");
    assert!(!serde_json::to_string(&res).unwrap().contains("nightly-2001"), "the server's details stay out of the result");
}

#[tokio::test]
#[ignore = "needs the runner image: docker build -t anneal-runner:1.98 -f docker/runner.Dockerfile docker"]
async fn docker_sandbox_runs_miri_offline() {
    let image = std::env::var("ANNEAL_RUNNER_IMAGE").unwrap_or_else(|_| "anneal-runner:1.98".into());
    // CI has no OrbStack: ANNEAL_DOCKER_CONTEXT= (empty) uses the current context.
    let context = std::env::var("ANNEAL_DOCKER_CONTEXT").unwrap_or_else(|_| anneal_runner::DEFAULT_DOCKER_CONTEXT.into());
    miri_checks(runner(Sandbox::docker(image).in_context(&context)), "miri-docker").await;
}
