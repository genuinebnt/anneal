//! A prediction from `llvm-mca`, to set beside the measurement.
//!
//! `llvm-mca` simulates a block of instructions on a model of one core and reports the cycles it expects per iteration. It
//! knows latencies, port counts and the width of the machine. It does not know about caches, branch mispredictions or
//! memory dependences, so it predicts the core-bound kernels well and says nothing useful about the memory-bound ones.
//! When prediction and measurement agree, the explanation (a latency chain, a port limit) is probably right. When they
//! differ, the gap is the thing to look into.

use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub iterations: u32,
    pub instructions: u32,
    pub total_cycles: u32,
    pub ipc: f64,
    /// The limit from ports alone, ignoring dependencies.
    pub block_rthroughput: f64,
}

impl Report {
    /// Predicted cycles for one run of the block.
    pub fn cycles_per_iteration(&self) -> f64 {
        self.total_cycles as f64 / self.iterations as f64
    }
}

pub fn available() -> bool {
    Command::new("llvm-mca").arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Runs `llvm-mca -mcpu=<cpu>` on AT&T x86 assembly given on standard input.
pub fn run(asm: &str, cpu: &str, iterations: u32) -> Result<Report, String> {
    let mut child = Command::new("llvm-mca")
        .args([&format!("-mcpu={cpu}"), &format!("--iterations={iterations}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("llvm-mca not found: {e}"))?;
    child.stdin.take().unwrap().write_all(asm.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse(text: &str) -> Result<Report, String> {
    let find = |key: &str| -> Result<f64, String> {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|r| r.trim().parse::<f64>().ok())
            .ok_or_else(|| format!("no `{key}` in llvm-mca output"))
    };
    Ok(Report {
        iterations: find("Iterations:")? as u32,
        instructions: find("Instructions:")? as u32,
        total_cycles: find("Total Cycles:")? as u32,
        ipc: find("IPC:")?,
        block_rthroughput: find("Block RThroughput:")?,
    })
}

/// The body of the floating-point sum with `n` accumulators, `n` adds from memory per iteration, in AT&T syntax.
pub fn sum_f64_body(n: usize) -> String {
    (0..n).map(|k| format!("addsd {}(%rdi), %xmm{}\n", 8 * k, k)).collect()
}

/// A dependent chain of `n` one-cycle adds.
pub fn add_chain_body(n: usize) -> String {
    "addq $1, %rax\n".repeat(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_summary_lines() {
        let text = "Iterations:        100\nInstructions:      200\nTotal Cycles:      404\nTotal uOps:        200\n\nDispatch Width:    6\nuOps Per Cycle:    0.50\nIPC:               0.50\nBlock RThroughput: 2.0\n";
        let r = parse(text).unwrap();
        assert_eq!((r.iterations, r.instructions, r.total_cycles), (100, 200, 404));
        assert_eq!(r.block_rthroughput, 2.0);
        assert!((r.cycles_per_iteration() - 4.04).abs() < 1e-9);
        assert!(parse("nothing").is_err());
    }

    #[test]
    fn a_dependent_add_chain_takes_one_cycle_per_add() {
        if !available() {
            eprintln!("skipped: llvm-mca not installed");
            return;
        }
        let r = run(&add_chain_body(8), "skylake-avx512", 100).unwrap();
        let per = r.cycles_per_iteration() / 8.0;
        assert!((per - 1.0).abs() < 0.1, "{per}");
    }

    #[test]
    fn a_single_float_accumulator_is_limited_by_latency_and_eight_are_not() {
        if !available() {
            eprintln!("skipped: llvm-mca not installed");
            return;
        }
        let one = run(&sum_f64_body(1), "skylake-avx512", 200).unwrap().cycles_per_iteration();
        let eight = run(&sum_f64_body(8), "skylake-avx512", 200).unwrap().cycles_per_iteration() / 8.0;
        assert!(one > 3.5 && one < 4.6, "one accumulator: {one} cycles per add");
        assert!(eight < 1.0, "eight accumulators: {eight} cycles per add");
    }
}
