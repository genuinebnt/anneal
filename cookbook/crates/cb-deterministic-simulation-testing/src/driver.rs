//! One run from a seed and a plan, the delta-debugging shrinker, a one-line description of a plan, and the bug hunt
//! over a budget of seeds.

use crate::Variant;
use crate::linearizability::linearizable;
use crate::plan::{Ext, Plan, gen_plan};
use crate::sim::Sim;
use crate::state::Report;

pub(crate) fn run(seed: u64, variant: Variant, plan: &Plan, text: bool) -> Report {
    let mut s = Sim::new(seed, variant, plan, text);
    s.run();
    let history_lin = linearizable(&s.history);
    let (completed, indeterminate) = (
        s.history.values().filter(|h| h.ret.is_some()).count(),
        s.history.values().filter(|h| h.ret.is_none()).count(),
    );
    Report {
        violation: s.violation.clone(),
        lin_ok: history_lin,
        liveness_ok: s.violation.is_some() || s.liveness(),
        hash: s.hash,
        trace: std::mem::take(&mut s.trace),
        completed,
        indeterminate,
        committed_entries: s.committed.len(),
        buggify_hits: s.buggify_hits,
        probe_latency: s.probe_latency(),
    }
}

/// Delta debugging: drop chunks of the plan while the run still fails (in any way, not only the way it first failed).
/// It ends only after a pass that removes no single event, so removing any one event from the result makes the run pass.
pub(crate) fn shrink(seed: u64, variant: Variant, mut plan: Plan) -> Plan {
    let mut chunk = plan.len() / 2;
    while chunk >= 1 {
        let mut i = 0;
        let mut progressed = false;
        while i < plan.len() {
            let mut cand = plan.clone();
            cand.drain(i..(i + chunk).min(plan.len()));
            if run(seed, variant, &cand, false).failed() {
                plan = cand;
                progressed = true;
            } else {
                i += chunk;
            }
        }
        // after a pass with progress, try the same size again: one removal can make another possible
        if !progressed {
            chunk /= 2;
        }
    }
    plan
}

pub(crate) fn describe(plan: &Plan) -> String {
    let ops = plan.iter().filter(|i| matches!(i.ext, Ext::Op(_))).count();
    let crashes = plan
        .iter()
        .filter(|i| matches!(i.ext, Ext::Crash { .. }))
        .count();
    let parts = plan
        .iter()
        .filter(|i| matches!(i.ext, Ext::Partition { .. }))
        .count();
    format!(
        "{} events ({ops} client ops, {crashes} crashes, {parts} partitions)",
        plan.len()
    )
}

pub(crate) fn hunt(variant: Variant, budget: u64) -> Option<u64> {
    let mut first = None;
    let mut failures = 0;
    for seed in 1..=budget {
        let plan = gen_plan(seed);
        let r = run(seed, variant, &plan, false);
        if r.failed() {
            failures += 1;
            first.get_or_insert(seed);
        }
    }
    println!("{variant:?}: {failures}/{budget} seeds fail");
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_a_function_of_seed_and_plan() {
        let plan = gen_plan(9);
        let (a, b) = (
            run(9, Variant::Correct, &plan, false),
            run(9, Variant::Correct, &plan, false),
        );
        assert_eq!(
            (a.hash, a.completed, a.committed_entries),
            (b.hash, b.completed, b.committed_entries)
        );
        assert!(!a.failed() && a.liveness_ok);
    }

    #[test]
    fn describe_counts_each_kind_of_event() {
        let plan = gen_plan(3);
        let ops = plan.iter().filter(|i| matches!(i.ext, Ext::Op(_))).count();
        assert!(describe(&plan).starts_with(&format!("{} events ({ops} client ops", plan.len())));
    }
}
