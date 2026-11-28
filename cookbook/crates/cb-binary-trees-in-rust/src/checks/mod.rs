//! The checks, one function per question. The binary runs them all and `tests/checks.rs` runs each as a test.
//! They live apart from the answers, so `./study.sh binary_trees_in_rust --blank` keeps them while it empties
//! the answers you write yourself.

// Read them next to the answers they check: each file is named after its question module.
mod harder; // Q18-Q20
mod paths_and_shapes; // Q5-Q8
mod rust_ownership; // Q21-Q24
mod search_trees; // Q9-Q12
mod serialize_and_rebuild; // Q13-Q17
mod traversals; // Q1-Q4

pub use harder::{q18, q19, q20};
pub use paths_and_shapes::{q5, q6, q7, q8};
pub use rust_ownership::{q21, q22, q23, q24};
pub use search_trees::{q9, q10, q11, q12};
pub use serialize_and_rebuild::{q13, q14, q15, q16, q17};
pub use traversals::{q1, q2, q3, q4};

use crate::corpus::random::Rng;
use crate::corpus::tree::T;
use crate::search_trees::bst_insert;

// Random BSTs for the checks. They are built with `bst_insert` (Q12, in search_trees.rs), so they live with the checks and not in the corpus.
pub(crate) fn bst_from(vals: &[i32]) -> T {
    let mut t = None;
    for &v in vals {
        bst_insert(&mut t, v);
    }
    t
}

pub(crate) fn rand_bst(r: &mut Rng, max_n: usize) -> T {
    let n = r.range(max_n + 1);
    let vals: Vec<i32> = (0..n).map(|_| r.int(-20, 20)).collect();
    bst_from(&vals)
}
