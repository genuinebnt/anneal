//! Instruction counts with `valgrind --tool=cachegrind`: exact and repeatable on a machine where time is noisy and there
//! is no hardware counter. They do not see cache misses or branch costs, so a version with fewer instructions can still
//! be slower. Use them to catch regressions in CI and to confirm that a change removed work, never to rank versions that
//! differ in memory behaviour.

use std::process::Command;

pub fn valgrind_available() -> bool {
    Command::new("valgrind").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Runs `exe args...` under cachegrind and returns the total instructions executed (`I refs`).
pub fn instructions(exe: &std::path::Path, args: &[&str]) -> Option<u64> {
    let out_file = std::env::temp_dir().join(format!("cg-{}-{}.out", std::process::id(), args.join("_")));
    let o = Command::new("valgrind")
        .args(["--tool=cachegrind", "--cache-sim=no"])
        .arg(format!("--cachegrind-out-file={}", out_file.display()))
        .arg(exe)
        .args(args)
        .output()
        .ok()?;
    let _ = std::fs::remove_file(&out_file);
    let text = String::from_utf8_lossy(&o.stderr).to_string() + &String::from_utf8_lossy(&o.stdout);
    parse_irefs(&text)
}

pub fn parse_irefs(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.contains("I   refs:") || l.contains("I refs:"))?;
    let digits: String = line.split(':').nth(1)?.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}
