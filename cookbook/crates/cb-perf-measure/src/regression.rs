//! A regression gate for CI: store a baseline's samples, compare a new run to it, fail only on a difference that is
//! both **statistically real** (rank test) and **big enough to matter** (a minimum effect).
//!
//! Both conditions are needed. With enough samples a 0.3% difference is "significant" and still irrelevant; with few
//! samples a 20% difference may not clear the noise. A gate that fires on noise gets disabled by the team within a week.

use std::fs;
use std::io;
use std::path::Path;

use crate::stats::{mann_whitney, summarize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Verdict {
    /// The candidate is faster by `ratio` (baseline median / candidate median).
    Faster { ratio: f64, p: f64 },
    Slower { ratio: f64, p: f64 },
    /// No difference that is both real and at least `min_effect`.
    Same { ratio: f64, p: f64 },
}

/// `min_effect` is a fraction: 0.05 means "ignore anything under 5%". `alpha` is the p-value limit, such as 0.01.
pub fn compare(baseline: &[f64], candidate: &[f64], min_effect: f64, alpha: f64) -> Verdict {
    let (b, c) = (summarize(baseline), summarize(candidate));
    let ratio = b.median / c.median;
    let p = mann_whitney(baseline, candidate).p;
    if p < alpha && ratio >= 1.0 + min_effect {
        Verdict::Faster { ratio, p }
    } else if p < alpha && ratio <= 1.0 / (1.0 + min_effect) {
        Verdict::Slower { ratio, p }
    } else {
        Verdict::Same { ratio, p }
    }
}

/// Baseline file format: one line per benchmark, `name<TAB>sample sample sample ...`. Plain text so it diffs in review.
pub fn save_baseline(path: &Path, name: &str, samples: &[f64]) -> io::Result<()> {
    let mut lines: Vec<String> = match fs::read_to_string(path) {
        Ok(t) => t.lines().filter(|l| l.split('\t').next() != Some(name)).map(str::to_string).collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let body: Vec<String> = samples.iter().map(|s| format!("{s}")).collect();
    lines.push(format!("{name}\t{}", body.join(" ")));
    lines.sort();
    fs::write(path, lines.join("\n") + "\n")
}

pub fn load_baseline(path: &Path, name: &str) -> io::Result<Option<Vec<f64>>> {
    let text = fs::read_to_string(path)?;
    for line in text.lines() {
        if let Some((n, rest)) = line.split_once('\t')
            && n == name
        {
            let parsed: Result<Vec<f64>, _> = rest.split_whitespace().map(str::parse).collect();
            return parsed.map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
        }
    }
    Ok(None)
}

/// The CI entry point: no baseline yet means record one and pass; otherwise compare. `Err` is a failed gate.
pub fn gate(path: &Path, name: &str, candidate: &[f64], min_effect: f64, alpha: f64) -> Result<Verdict, String> {
    match load_baseline(path, name) {
        Ok(Some(base)) => match compare(&base, candidate, min_effect, alpha) {
            v @ Verdict::Slower { ratio, p } => Err(format!("{name}: {:.1}% slower (p = {p:.4}): {v:?}", (1.0 / ratio - 1.0) * 100.0)),
            v => Ok(v),
        },
        Ok(None) | Err(_) => {
            save_baseline(path, name, candidate).map_err(|e| e.to_string())?;
            Ok(Verdict::Same { ratio: 1.0, p: 1.0 })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    fn noisy(rng: &mut Rng, base: f64, n: usize) -> Vec<f64> {
        (0..n).map(|_| base * (1.0 + (rng.below(200) as f64 - 100.0) / 5000.0)).collect() // +-2%
    }

    #[test]
    fn same_distribution_is_same_even_with_many_samples() {
        let mut rng = Rng(1);
        for _ in 0..50 {
            let (a, b) = (noisy(&mut rng, 100.0, 40), noisy(&mut rng, 100.0, 40));
            assert!(matches!(compare(&a, &b, 0.05, 0.01), Verdict::Same { .. }));
        }
    }

    #[test]
    fn a_real_slowdown_is_caught_and_a_real_speedup_is_reported() {
        let mut rng = Rng(2);
        let base = noisy(&mut rng, 100.0, 40);
        let slow = noisy(&mut rng, 112.0, 40);
        let fast = noisy(&mut rng, 80.0, 40);
        assert!(matches!(compare(&base, &slow, 0.05, 0.01), Verdict::Slower { .. }));
        match compare(&base, &fast, 0.05, 0.01) {
            Verdict::Faster { ratio, .. } => assert!((1.2..1.3).contains(&ratio)),
            v => panic!("{v:?}"),
        }
    }

    #[test]
    fn a_tiny_but_significant_difference_is_ignored() {
        let mut rng = Rng(3);
        let a = noisy(&mut rng, 100.0, 400);
        let b = noisy(&mut rng, 101.0, 400);
        assert!(mann_whitney(&a, &b).p < 0.01, "test setup: difference should be significant");
        assert!(matches!(compare(&a, &b, 0.05, 0.01), Verdict::Same { .. }));
    }

    #[test]
    fn baseline_roundtrip_replaces_by_name_and_keeps_others() {
        let dir = std::env::temp_dir().join(format!("pm-base-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("base.txt");
        save_baseline(&path, "scan", &[1.5, 2.5]).unwrap();
        save_baseline(&path, "parse", &[9.0]).unwrap();
        save_baseline(&path, "scan", &[3.0, 4.0, 5.0]).unwrap();
        assert_eq!(load_baseline(&path, "scan").unwrap(), Some(vec![3.0, 4.0, 5.0]));
        assert_eq!(load_baseline(&path, "parse").unwrap(), Some(vec![9.0]));
        assert_eq!(load_baseline(&path, "nope").unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn gate_records_then_compares() {
        let dir = std::env::temp_dir().join(format!("pm-gate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("g.txt");
        let mut rng = Rng(4);
        let base = noisy(&mut rng, 100.0, 40);
        assert!(gate(&path, "x", &base, 0.05, 0.01).is_ok()); // first run records
        assert!(gate(&path, "x", &noisy(&mut rng, 100.0, 40), 0.05, 0.01).is_ok());
        let err = gate(&path, "x", &noisy(&mut rng, 130.0, 40), 0.05, 0.01).unwrap_err();
        assert!(err.contains("slower"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
