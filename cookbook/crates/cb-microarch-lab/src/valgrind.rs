//! Instruction counts from `valgrind --tool=cachegrind`.
//!
//! The count is exact and repeats to the digit, which timing never does. It also cannot see latency: a loop that waits on
//! one long dependency chain and a loop that does not can run the same number of instructions and differ by 4x in time.
//! Use the count to find out whether a change removed work, and the clock to find out whether it removed waiting.

use std::path::Path;
use std::process::Command;

pub fn available() -> bool {
    Command::new("valgrind").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Instructions executed by `exe args...` under cachegrind with cache simulation off.
pub fn instructions(exe: &Path, args: &[&str]) -> Result<u64, String> {
    let out = Command::new("valgrind")
        .args(["--tool=cachegrind", "--cache-sim=no", "--cachegrind-out-file=/dev/null"])
        .arg(exe)
        .args(args)
        .output()
        .map_err(|e| format!("valgrind not found: {e}"))?;
    parse(&String::from_utf8_lossy(&out.stderr))
}

pub fn parse(stderr: &str) -> Result<u64, String> {
    let line = stderr.lines().find(|l| l.contains("I   refs:") || l.contains("I refs:")).ok_or("no `I refs` line in the valgrind output")?;
    let digits: String = line.split(':').nth(1).unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().map_err(|_| format!("cannot read a count from `{line}`"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_instruction_total() {
        let text = "==1== I   refs:      12,345,678\n==1== \n";
        assert_eq!(parse(text), Ok(12_345_678));
        assert!(parse("==1== nothing").is_err());
    }
}
