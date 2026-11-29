//! Shared helpers for the checks: test schemas, random metadata and filters, and the logical content of a
//! database.

use std::collections::BTreeMap;

use crate::db::Db;
use crate::filter::{CmpOp, Filter};
use crate::schema::{FieldType, Meta, Metric, Record, Schema, Value};
use crate::util::Rng;

const CATS: [&str; 6] = ["jazz", "rock", "folk", "né\"o", "b\\ack", ""];
pub(crate) const VOCAB: [&str; 14] = [
    "red", "blue", "green", "fast", "slow", "river", "stone", "cloud", "ember", "frost", "delta",
    "orbit", "cedar", "quartz",
];
pub(crate) fn test_schema(dim: usize, metric: Metric) -> Schema {
    Schema::new(
        dim,
        metric,
        &[
            ("cat", FieldType::Keyword),
            ("price", FieldType::Int),
            ("live", FieldType::Bool),
            ("title", FieldType::Text),
        ],
    )
}
/// Each field is sometimes missing, so predicates on absent values get exercised.
pub(crate) fn random_meta(rng: &mut Rng) -> Meta {
    let mut m = Meta::new();
    if rng.chance(0.9) {
        m.insert("cat".into(), Value::Str(CATS[rng.below(CATS.len())].into()));
    }
    if rng.chance(0.9) {
        m.insert("price".into(), Value::Int(rng.below(100) as i64 - 10));
    }
    if rng.chance(0.8) {
        m.insert("live".into(), Value::Bool(rng.chance(0.5)));
    }
    if rng.chance(0.85) {
        let len = 1 + rng.below(7);
        // two-level draw: early words are much more common, as in real text
        let words: Vec<&str> = (0..len)
            .map(|_| {
                let bound = 1 + rng.below(VOCAB.len());
                VOCAB[rng.below(bound)]
            })
            .collect();
        m.insert("title".into(), Value::Str(words.join(" ")));
    }
    m
}
pub(crate) fn random_filter(rng: &mut Rng, depth: usize) -> Filter {
    let price = |rng: &mut Rng| rng.below(110) as i64 - 15;
    let cat = |rng: &mut Rng| Value::Str(CATS[rng.below(CATS.len())].into());
    match rng.below(if depth >= 3 { 5 } else { 8 }) {
        0 => Filter::Cmp("cat".into(), CmpOp::ALL[rng.below(6)], cat(rng)),
        1 => Filter::Cmp(
            "price".into(),
            CmpOp::ALL[rng.below(6)],
            Value::Int(price(rng)),
        ),
        2 => Filter::Cmp(
            "live".into(),
            CmpOp::ALL[rng.below(2)],
            Value::Bool(rng.chance(0.5)),
        ),
        3 => Filter::In("cat".into(), (0..rng.below(4)).map(|_| cat(rng)).collect()),
        4 => Filter::Range("price".into(), price(rng), price(rng)), // may be inverted: matches nothing
        5 => Filter::And(
            (0..2 + rng.below(2))
                .map(|_| random_filter(rng, depth + 1))
                .collect(),
        ),
        6 => Filter::Or(
            (0..2 + rng.below(2))
                .map(|_| random_filter(rng, depth + 1))
                .collect(),
        ),
        _ => Filter::Not(Box::new(random_filter(rng, depth + 1))),
    }
}

/// The logical content of a database, independent of how it is laid out in segments.
pub(crate) type Logical = BTreeMap<String, BTreeMap<u64, Record>>;
pub(crate) fn logical(db: &Db) -> Logical {
    let g = db.inner.read().unwrap();
    g.collections
        .iter()
        .map(|(n, c)| {
            (
                n.clone(),
                c.loc
                    .keys()
                    .map(|&id| (id, c.get(id).expect("loc is accurate")))
                    .collect(),
            )
        })
        .collect()
}
