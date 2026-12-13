//! RECIPE 4209 (database testing): a catalog of common database bugs. Every entry is a small component in two versions,
//! `check(false)` is the correct one and `check(true)` has the bug planted. The check is the test that catches it: it must
//! pass on the correct version and fail on the buggy one (`tests/catalog.rs` asserts both for every entry).
//!
//! The point is to build the habit: for each bug class know which TECHNIQUE finds it (model, invariant, interleavings, crash
//! points, boundary values, round trip, metamorphic) and what a good failure message looks like.
pub mod bugs;

pub struct Entry {
    pub name: &'static str,
    /// The technique the check uses.
    pub technique: &'static str,
    /// How it shows up in production.
    pub symptom: &'static str,
    /// `check(false)` must return Ok, `check(true)` must return Err.
    pub check: fn(bool) -> Result<(), String>,
}

pub fn catalog() -> Vec<Entry> {
    use bugs::*;
    vec![
        Entry { name: "lost update", technique: "all interleavings of two transactions", symptom: "two counters incremented, one increment missing", check: lost_update },
        Entry { name: "resurrected delete", technique: "model comparison after compaction", symptom: "a deleted row comes back after maintenance", check: resurrected_delete },
        Entry { name: "off-by-one range", technique: "boundary keys against a model", symptom: "a scan returns one row too many or too few at the edge", check: range_bound },
        Entry { name: "NULL equals NULL in a join", technique: "metamorphic (three-valued logic) plus tiny hand cases", symptom: "rows with a missing key join each other", check: null_join },
        Entry { name: "sum overflow", technique: "boundary values against a wide oracle", symptom: "a total goes negative on big data", check: sum_overflow },
        Entry { name: "non-idempotent redo", technique: "apply recovery twice", symptom: "a crash during recovery double-applies changes", check: redo_twice },
        Entry { name: "torn write undetected", technique: "truncate at every byte", symptom: "a half-written record is read as real data", check: torn_record },
        Entry { name: "ack before fsync", technique: "crash after every acknowledged operation", symptom: "a committed write vanishes after power loss", check: ack_before_sync },
        Entry { name: "slot reuse (ABA)", technique: "stale handle after free and reuse", symptom: "an old reference reads another row's data", check: slot_reuse },
        Entry { name: "midpoint overflow", technique: "boundary sizes of the index type", symptom: "binary search loops or panics on large arrays", check: midpoint },
        Entry { name: "key encoding order", technique: "encode then compare bytes against compare values", symptom: "negative numbers sort after positive in an index", check: key_encoding },
        Entry { name: "stale cache", technique: "model comparison with deletes between reads", symptom: "a read returns a value that was deleted", check: stale_cache },
        Entry { name: "split loses a key", technique: "conservation invariant (same multiset before and after)", symptom: "a key vanishes when a page splits", check: bad_split },
    ]
}
