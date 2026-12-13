//! The relational model: values, column types, schemas, and a relation as a schema plus a BAG of rows (duplicates
//! kept, order irrelevant). `canon` gives the canonical form two bags are compared in.

use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Value {
    Int(i64),
    Bool(bool),
    Str(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Type {
    Int,
    Bool,
    Str,
}
pub(crate) type Schema = Vec<(String, Type)>;
pub(crate) type Row = Vec<Value>;
pub(crate) type Db = HashMap<String, Relation>;
pub(crate) type Catalog = HashMap<String, Schema>;

#[derive(Clone, Debug)]
pub(crate) struct Relation {
    pub(crate) schema: Schema,
    pub(crate) rows: Vec<Row>, // a BAG: duplicates allowed, order irrelevant
}
impl Relation {
    pub(crate) fn distinct(&self) -> Relation {
        let mut seen = BTreeSet::new();
        let rows = self
            .rows
            .iter()
            .filter(|r| seen.insert((*r).clone()))
            .cloned()
            .collect();
        Relation {
            schema: self.schema.clone(),
            rows,
        }
    }
    /// Canonical form for bag equality: columns sorted by name, then rows sorted. Equal canon <=> same bag up to column order.
    pub(crate) fn canon(&self) -> (Schema, Vec<Row>) {
        let mut idx: Vec<usize> = (0..self.schema.len()).collect();
        idx.sort_by(|&a, &b| self.schema[a].0.cmp(&self.schema[b].0));
        let schema = idx.iter().map(|&i| self.schema[i].clone()).collect();
        let mut rows: Vec<Row> = self
            .rows
            .iter()
            .map(|r| idx.iter().map(|&i| r[i].clone()).collect())
            .collect();
        rows.sort();
        (schema, rows)
    }
}
pub(crate) fn pos(schema: &Schema, name: &str) -> Result<usize, String> {
    schema
        .iter()
        .position(|(n, _)| n == name)
        .ok_or_else(|| format!("unknown column {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(names: [&str; 2], rows: &[[i64; 2]]) -> Relation {
        Relation {
            schema: names.iter().map(|n| (n.to_string(), Type::Int)).collect(),
            rows: rows
                .iter()
                .map(|r| r.iter().map(|&v| Value::Int(v)).collect())
                .collect(),
        }
    }

    #[test]
    fn canon_ignores_column_and_row_order_but_keeps_duplicates() {
        let r = rel(["a", "b"], &[[1, 2], [1, 2], [3, 4]]);
        let s = rel(["b", "a"], &[[4, 3], [2, 1], [2, 1]]);
        assert_eq!(r.canon(), s.canon());
        assert_ne!(
            r.canon(),
            r.distinct().canon(),
            "a bag with a duplicate is not its set"
        );
        assert_eq!(r.distinct().rows.len(), 2);
    }

    #[test]
    fn an_unknown_column_is_an_error_not_a_panic() {
        let r = rel(["a", "b"], &[]);
        assert_eq!(pos(&r.schema, "b"), Ok(1));
        assert_eq!(pos(&r.schema, "z"), Err("unknown column z".to_string()));
    }
}
