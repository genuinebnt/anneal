//! The plumbing every question and every check uses: the tree type and its builders, the oracle traversals and the
//! arena view (`tree`), and seeded random trees (`random`). `./study.sh --blank` keeps it, so you write only the answers.

pub(crate) mod random; // seeded xorshift and random trees
pub(crate) mod tree; // the Option<Box<Tree>> type, builders, oracles and the arena view
