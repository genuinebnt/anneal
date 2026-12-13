//! The data both the checks and the demo use: seeded random cases for the differential test, and the two fixed
//! benchmark queries with their database.

mod bench; // the two benchmark queries and the hand-written native loop
mod random; // seeded random tables, expressions and plans

pub(crate) use bench::{bench_db, filter_query, hand_filter, join_query};
pub(crate) use random::gen_case;
