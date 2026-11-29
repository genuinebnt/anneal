//! The queries the checks run: the hand-written demos, and seeded random databases and query graphs.

mod demos; // one query per rewrite the page talks about
mod random; // the xorshift generator, random databases and random query graphs

pub(crate) use demos::demos;
pub(crate) use random::{Rng, gen_db, gen_select};
