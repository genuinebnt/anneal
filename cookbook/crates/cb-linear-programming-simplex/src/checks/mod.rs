//! The checks. The binary runs them all, in the order of the old single file, printing what each one found. `cargo
//! test` runs them too (`tests/checks.rs`). A failed check panics with a message that names the LP.
//!
//! The first four checks seed their own inputs. The four model checks after them share one generator, as the single
//! file did, so they run in order through [`run_models_through`].

mod basics; // the textbook LP, unbounded, infeasible, Beale's cycling, 1500 random LPs
mod integer; // branch and bound: knapsack and assignment
mod models; // diet, max-flow as an LP, bipartite matching
mod oracle; // vertex enumeration and the random small LPs

pub use basics::{demo_basics, demo_cycling, random_verification};
pub use models::diet;

/// What the seeded model checks print. A check that did not run leaves its field at zero.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ModelCounts {
    /// Max-flow as an LP: edges over the 300 random networks.
    pub flow_edges: usize,
    /// Knapsack: LP nodes branch and bound solved over the 200 instances.
    pub bnb_nodes: usize,
    /// Knapsack: the subsets brute force would try over the same instances.
    pub brute_subsets: u64,
}

/// Runs the seeded model checks 1 to `last` (1 max-flow, 2 matching, 3 knapsack, 4 assignment) in order, on one
/// generator seeded as the old file seeded it.
pub fn run_models_through(last: u8) -> ModelCounts {
    let mut rng = Rng(0xD1B54A32D192ED03);
    let mut counts = ModelCounts::default();
    if last >= 1 {
        counts.flow_edges = models::maxflow_lp(&mut rng);
    }
    if last >= 2 {
        models::matching_lp(&mut rng);
    }
    if last >= 3 {
        (counts.bnb_nodes, counts.brute_subsets) = integer::knapsack_bnb(&mut rng);
    }
    if last >= 4 {
        integer::assignment_bnb(&mut rng);
    }
    counts
}

/// Every check, in the binary's order.
pub fn run() -> ModelCounts {
    demo_basics();
    demo_cycling();
    random_verification();
    diet();
    run_models_through(4)
}

/// The seeded xorshift generator of the random checks.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// uniform integer in [lo, hi]
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}
