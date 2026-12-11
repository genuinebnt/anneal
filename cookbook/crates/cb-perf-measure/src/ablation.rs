//! Finding where time goes without a profiler: **ablation**. Run the naive scanner in stages, each doing a little more
//! than the one before, and subtract. The difference between stage *k* and stage *k-1* is what stage *k* costs.
//!
//! A sampling profiler (`perf record`, samply, Instruments) does this by statistics and needs no source change. Ablation
//! is slower to set up but needs no tool at all, works on any OS, and cannot be fooled by inlining: you changed the
//! source, so you know what the number is for. The stages must keep the previous work alive with `black_box`, or the
//! optimizer removes it and the subtraction means nothing.

use std::collections::HashMap;
use std::hint::black_box;

use crate::harness::{Config, bench};
use crate::scanner::Stat;

pub const STAGES: [&str; 6] = ["split lines", "copy each line", "split and copy fields", "upper-case the level", "parse the latency", "update the map"];

/// Runs stage `k` (0-based): the work of stages `0..=k` on `text`. Returns something derived from the work.
pub fn run_stage(text: &str, k: usize) -> usize {
    let mut seen = 0usize;
    let mut map: HashMap<String, Stat> = HashMap::new();
    for line in text.lines() {
        if k == 0 {
            seen += black_box(line).len();
            continue;
        }
        let line = black_box(line.to_string());
        if k == 1 {
            seen += line.len();
            continue;
        }
        let fields: Vec<String> = line.split_ascii_whitespace().map(|f| f.to_string()).collect();
        if k == 2 {
            seen += black_box(&fields).len();
            continue;
        }
        if fields.len() < 4 {
            continue;
        }
        let level = black_box(fields[1].to_uppercase());
        let keep = level == "ERROR" || level == "WARN";
        if k == 3 {
            seen += keep as usize;
            continue;
        }
        if !keep {
            continue;
        }
        let ms = black_box(fields[3].strip_suffix("ms").and_then(|d| d.parse::<u64>().ok()));
        if k == 4 {
            seen += ms.is_some() as usize;
            continue;
        }
        if let Some(ms) = ms {
            let s = map.entry(fields[2].clone()).or_default();
            s.count += 1;
            s.total_ms += ms;
        }
    }
    seen + map.len()
}

/// Cumulative nanoseconds per line for each stage, and the cost each stage adds.
pub fn profile(text: &str, cfg: &Config) -> Vec<(&'static str, f64, f64)> {
    let lines = text.lines().count().max(1) as f64;
    let mut out = Vec::new();
    let mut prev = 0.0;
    for (k, name) in STAGES.iter().enumerate() {
        let ns = bench(cfg, || run_stage(text, k)).summary().median / lines;
        // Noise can make a later stage look cheaper than an earlier one; never report a negative cost.
        out.push((*name, ns, (ns - prev).max(0.0)));
        prev = prev.max(ns);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::generate;

    #[test]
    fn stages_do_the_work_they_name() {
        let text = generate(2_000, 21, false);
        assert_eq!(run_stage(&text, 0), text.lines().map(str::len).sum::<usize>());
        assert_eq!(run_stage(&text, 1), text.lines().map(str::len).sum::<usize>());
        let fields: usize = text.lines().map(|l| l.split_ascii_whitespace().count()).sum();
        assert_eq!(run_stage(&text, 2), fields);
        // The last stage's map holds one entry per module that had a match.
        assert!(run_stage(&text, 5) >= 12);
    }

    #[test]
    fn costs_are_cumulative_and_the_total_matches_the_naive_scanner() {
        let text = generate(20_000, 22, false);
        let cfg = Config::quick();
        let p = profile(&text, &cfg);
        let lines = 20_000.0;
        assert_eq!(p.len(), STAGES.len());
        // Stage 2 (a String per field) must cost more than stage 0 (only walking the text).
        assert!(p[2].1 > 2.0 * p[0].1, "{p:?}");
        let whole = bench(&cfg, || crate::scanner::naive(&text)).summary().median / lines;
        assert!((p[5].1 / whole - 1.0).abs() < 0.5, "stages {} ns vs whole {} ns", p[5].1, whole);
    }
}
