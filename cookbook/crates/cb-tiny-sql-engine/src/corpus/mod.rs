//! The data the property tests generate: random tables, and random predicates with their own oracle.

mod oracle;

pub(crate) use oracle::{OracleRow, Pred, Rng, random_table};
