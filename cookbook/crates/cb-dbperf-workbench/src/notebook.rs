//! The lab notebook: one line per change, with the decision made by a rank test and a minimum effect, not by eye.

use perf_measure::regression::{compare, Verdict};
use perf_measure::stats::summarize;

#[derive(Debug, Clone)]
pub struct Entry {
    pub hypothesis: String,
    pub change: String,
    pub before: Vec<f64>,
    pub after: Vec<f64>,
}

impl Entry {
    pub fn verdict(&self, min_effect: f64) -> Verdict {
        compare(&self.before, &self.after, min_effect, 0.01)
    }

    pub fn line(&self, min_effect: f64) -> String {
        let (b, a) = (summarize(&self.before), summarize(&self.after));
        let v = match self.verdict(min_effect) {
            Verdict::Faster { ratio, .. } => format!("KEEP    {ratio:.2}x faster"),
            Verdict::Slower { ratio, .. } => format!("REVERT  {:.2}x slower", 1.0 / ratio),
            Verdict::Same { ratio, .. } => format!("NO EFFECT ({ratio:.2}x, under {:.0}% or noise)", min_effect * 100.0),
        };
        format!(
            "{:<44} {:>10.1} -> {:>10.1} us  (noise {:>4.1}%)  {}\n    hypothesis: {}",
            self.change,
            b.median / 1e3,
            a.median / 1e3,
            b.noise().max(a.noise()) * 100.0,
            v,
            self.hypothesis
        )
    }
}
