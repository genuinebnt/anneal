//! Layer 1, the schema: a collection's dimension, metric and typed fields, the values those fields hold, and the
//! validation every write passes BEFORE it is logged. Every metric becomes a distance, where lower is better.

use std::collections::BTreeMap;

use crate::error::{Result, schema_err};

// ============================================================ schema and values ============================================================
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Metric {
    L2,
    Cosine,
    Dot,
}
impl Metric {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Metric::L2 => "l2",
            Metric::Cosine => "cosine",
            Metric::Dot => "dot",
        }
    }
    /// Distance (lower is better). Cosine assumes both vectors are already unit length.
    pub(crate) fn distance(self, a: &[f32], b: &[f32]) -> f32 {
        match self {
            Metric::L2 => a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum(),
            Metric::Cosine => 1.0 - a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>(),
            Metric::Dot => -a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>(),
        }
    }
    /// Validate and canonicalise a vector (stored or query).
    pub(crate) fn prepare(self, v: &[f32], dim: usize) -> Result<Vec<f32>> {
        if v.len() != dim {
            return schema_err(format!(
                "vector has {} dimensions, collection needs {dim}",
                v.len()
            ));
        }
        // the magnitude limit keeps every squared distance finite
        if v.iter().any(|x| !x.is_finite() || x.abs() > 1e15) {
            return schema_err("vector components must be finite and at most 1e15 in magnitude");
        }
        if self != Metric::Cosine {
            return Ok(v.to_vec());
        }
        let norm = v
            .iter()
            .map(|x| (*x as f64) * (*x as f64))
            .sum::<f64>()
            .sqrt();
        if norm < 1e-12 {
            return schema_err("cosine distance is undefined for a zero vector");
        }
        Ok(v.iter().map(|x| (*x as f64 / norm) as f32).collect())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum FieldType {
    Keyword,
    Int,
    Bool,
    /// tokenised for BM25; not usable in filters
    Text,
}
impl FieldType {
    pub(crate) const ALL: [FieldType; 4] = [
        FieldType::Keyword,
        FieldType::Int,
        FieldType::Bool,
        FieldType::Text,
    ];
    pub(crate) fn name(self) -> &'static str {
        ["keyword", "int", "bool", "text"][self as usize]
    }
}

/// The derived order (Bool < Int < Str) only matters inside one field, where all values share a variant.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Value {
    Bool(bool),
    Int(i64),
    Str(String),
}
impl Value {
    pub(crate) fn fits(&self, t: FieldType) -> bool {
        matches!(
            (self, t),
            (Value::Bool(_), FieldType::Bool)
                | (Value::Int(_), FieldType::Int)
                | (Value::Str(_), FieldType::Keyword | FieldType::Text)
        )
    }
}
impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Str(s) => {
                write!(f, "\"")?;
                for c in s.chars() {
                    if c == '"' || c == '\\' {
                        write!(f, "\\")?;
                    }
                    write!(f, "{c}")?;
                }
                write!(f, "\"")
            }
        }
    }
}
pub(crate) type Meta = BTreeMap<String, Value>;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Schema {
    pub(crate) dim: usize,
    pub(crate) metric: Metric,
    pub(crate) fields: BTreeMap<String, FieldType>,
}
pub(crate) fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars()
            .enumerate()
            .all(|(i, c)| c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
}
const MAX_DIM: usize = 4096;
pub(crate) const RESERVED: [&str; 5] = ["and", "or", "not", "in", "true"];
impl Schema {
    pub(crate) fn new(dim: usize, metric: Metric, fields: &[(&str, FieldType)]) -> Schema {
        Schema {
            dim,
            metric,
            fields: fields.iter().map(|(n, t)| (n.to_string(), *t)).collect(),
        }
    }
    pub(crate) fn validate(&self) -> Result<()> {
        if self.dim == 0 || self.dim > MAX_DIM {
            return schema_err(format!("dim must be in 1..={MAX_DIM}"));
        }
        match self
            .fields
            .keys()
            .find(|n| !is_ident(n) || RESERVED.contains(&n.as_str()) || *n == "false")
        {
            Some(n) => schema_err(format!("'{n}' is not a usable field name")),
            None => Ok(()),
        }
    }
    pub(crate) fn check_meta(&self, meta: &Meta) -> Result<()> {
        for (name, v) in meta {
            match self.fields.get(name) {
                None => return schema_err(format!("unknown field '{name}'")),
                Some(t) if !v.fits(*t) => {
                    return schema_err(format!("field '{name}' is {}, got {v}", t.name()));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Record {
    pub(crate) vector: Vec<f32>,
    pub(crate) meta: Meta,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_metric_is_a_distance_where_lower_is_better() {
        let (a, near, far) = ([1.0, 0.0], [0.9, 0.1], [-1.0, 0.0]);
        for m in [Metric::L2, Metric::Cosine, Metric::Dot] {
            let (a, near, far) = (
                m.prepare(&a, 2).unwrap(),
                m.prepare(&near, 2).unwrap(),
                m.prepare(&far, 2).unwrap(),
            );
            assert!(m.distance(&a, &near) < m.distance(&a, &far), "{}", m.name());
        }
    }

    #[test]
    fn cosine_vectors_are_normalised_once_on_the_way_in() {
        let v = Metric::Cosine.prepare(&[3.0, 4.0], 2).unwrap();
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
        assert!(
            Metric::Cosine.prepare(&[0.0, 0.0], 2).is_err(),
            "a zero vector has no direction"
        );
        assert!(Metric::L2.prepare(&[1.0], 2).is_err(), "wrong dimension");
        assert!(Metric::L2.prepare(&[f32::NAN, 0.0], 2).is_err());
    }

    #[test]
    fn schemas_refuse_reserved_names_and_metadata_of_the_wrong_type() {
        assert!(
            Schema::new(3, Metric::L2, &[("and", FieldType::Int)])
                .validate()
                .is_err()
        );
        assert!(Schema::new(0, Metric::L2, &[]).validate().is_err());
        let s = Schema::new(
            3,
            Metric::L2,
            &[("year", FieldType::Int), ("title", FieldType::Text)],
        );
        s.validate().unwrap();
        let meta = |k: &str, v: Value| Meta::from([(k.to_string(), v)]);
        assert!(s.check_meta(&meta("year", Value::Int(1999))).is_ok());
        assert!(
            s.check_meta(&meta("year", Value::Str("1999".into())))
                .is_err()
        );
        assert!(s.check_meta(&meta("colour", Value::Int(1))).is_err());
    }
}
