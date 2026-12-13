//! The report: every check in the old order.
//! Run: cargo run --release -p cb-pattern-match-compilation-decision-trees

use pattern_match_compilation_decision_trees::checks::{self, Rng};

fn main() {
    print!("{}", checks::diagnostics_demo());
    print!("{}", checks::classic_examples());
    print!("{}", checks::red_black_balance());
    print!(
        "{}",
        checks::random_differential(&mut Rng::new(checks::SEED))
    );
    println!("all pattern match compilation checks passed");
}
