//! The checks and the tables, one public function each. Each prints its part of the report (or returns what the
//! binary prints) and panics with a clear message when something is wrong. The demo binary runs them all;
//! `cargo test` runs each one as a test (`tests/checks.rs`), where the printing is captured.

mod correctness; // all exact algorithms agree; closed forms; hypergraphs; heuristics never beat the optimum
mod tables; // the demo plans and the effort, quality and large-query tables

pub use correctness::{
    check_closed_forms, check_equivalence, check_heuristics, check_hypergraphs, closed_form_chain,
    closed_form_clique, closed_form_star,
};
pub use tables::{counts_table, demo_hyper, demo_plan, large_table, quality_table};

/// The name of the i-th query shape, in the order `check_equivalence` reports them.
pub fn shape_name(i: usize) -> String {
    format!("{:?}", crate::query::SHAPES[i])
}
