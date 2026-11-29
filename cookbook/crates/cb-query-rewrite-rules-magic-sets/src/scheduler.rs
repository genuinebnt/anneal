//! The rule scheduler: every rule runs on every box, children first; each class repeats until no rule fires, and the
//! whole sweep repeats until it is quiet. A cap on productive passes turns a rule set that never converges into
//! an error instead of a hang.

use std::collections::BTreeMap;

use crate::qgm::{QBox, Select};
use crate::rules::{
    rule_bad_flip, rule_const_fold, rule_contradiction, rule_distinct_elim, rule_empty_collapse,
    rule_exists_to_join, rule_fk_join_elim, rule_oj_simplify, rule_pull_up, rule_push_down,
    rule_self_join_elim, rule_transitive, rule_view_merge,
};

pub(crate) struct Rule {
    pub(crate) name: &'static str,
    pub(crate) class: usize,
    f: fn(&mut Select) -> bool,
}
pub(crate) const RULES: [Rule; 12] = [
    Rule {
        name: "const_fold",
        class: 0,
        f: rule_const_fold,
    },
    Rule {
        name: "contradiction",
        class: 0,
        f: rule_contradiction,
    },
    Rule {
        name: "empty_collapse",
        class: 0,
        f: rule_empty_collapse,
    },
    Rule {
        name: "view_merge",
        class: 1,
        f: rule_view_merge,
    },
    Rule {
        name: "exists_to_join",
        class: 1,
        f: rule_exists_to_join,
    },
    Rule {
        name: "oj_simplify",
        class: 1,
        f: rule_oj_simplify,
    },
    Rule {
        name: "transitive",
        class: 2,
        f: rule_transitive,
    },
    Rule {
        name: "pull_up",
        class: 2,
        f: rule_pull_up,
    },
    Rule {
        name: "push_down",
        class: 2,
        f: rule_push_down,
    },
    Rule {
        name: "self_join_elim",
        class: 3,
        f: rule_self_join_elim,
    },
    Rule {
        name: "fk_join_elim",
        class: 3,
        f: rule_fk_join_elim,
    },
    Rule {
        name: "distinct_elim",
        class: 3,
        f: rule_distinct_elim,
    },
];
pub(crate) const BAD_RULES: [Rule; 1] = [Rule {
    name: "bad_flip",
    class: 0,
    f: rule_bad_flip,
}];

/// Apply one rule to every box, children first (a view is simplified before its consumer looks at it). Returns how many boxes changed.
fn apply_rule(b: &mut QBox, r: &Rule) -> usize {
    match b {
        QBox::Base(_) => 0,
        QBox::Select(s) => {
            let below: usize = s
                .quants
                .iter_mut()
                .map(|q| apply_rule(&mut q.input, r))
                .sum();
            below + usize::from((r.f)(s))
        }
    }
}

/// Run rule classes to a fixpoint. `cap` bounds the number of productive passes so a non-terminating rule set is reported, not hung.
pub(crate) fn rewrite(
    root: &mut QBox,
    rules: &[Rule],
    fired: &mut BTreeMap<&'static str, usize>,
    cap: usize,
) -> Result<usize, String> {
    let classes = rules.iter().map(|r| r.class).max().unwrap_or(0);
    let mut passes = 0;
    loop {
        let mut any = false;
        for class in 0..=classes {
            loop {
                let mut n = 0;
                for r in rules.iter().filter(|r| r.class == class) {
                    let k = apply_rule(root, r);
                    *fired.entry(r.name).or_default() += k;
                    n += k;
                }
                if n == 0 {
                    break;
                }
                any = true;
                passes += 1;
                if passes > cap {
                    return Err(format!("no fixpoint after {cap} productive passes"));
                }
            }
        }
        if !any {
            return Ok(passes);
        }
    }
}
