//! RECIPE 4203 (database testing): testing a SQL engine: differential, metamorphic, golden-file and fuzz tests.
//! LEVEL: advanced
//! Use in: checking a query engine you wrote against a trusted one, and finding optimizer and NULL-handling bugs with no expected output.
//!
//! WHAT: the hard part of testing a query engine is the oracle: for a random query, what is the right answer? Four answers:
//! (1) another engine that is trusted (differential testing: SQLite here); (2) a relation between two queries of the same
//! engine that must hold whatever the data (metamorphic testing: ternary logic partitioning and NoREC); (3) a file of
//! expected output reviewed by a human (golden files, as PostgreSQL's `pg_regress` does); (4) no answer at all, only "must
//! not crash" (fuzzing).
//!
//! HOW: `Gen` makes a random table and random typed predicates, and renders the same SQL for both engines. `Cell` is the common
//! value both engines' results are converted to. `regress` runs a script and renders the output the way a golden file holds it.
//!
//! VERIFIED: `cargo test --release -p cb-dbtest-execution`.
//!
//! Read: https://www.manuelrigger.at/dbms-testing/ (Rigger, SQLancer: ternary logic partitioning, NoREC, PQS; from memory,
//! UNVERIFIED), https://www.sqlite.org/sqllogictest/doc/trunk/about.wiki (sqllogictest) and
//! https://www.postgresql.org/docs/current/regress.html (the PostgreSQL regression tests)

pub mod gen_sql;
pub mod regress;

use tiny_sql_engine::{Database, Value};

/// The value type both engines' results are converted to. `Ord` gives NULL < INT < TEXT, the same as SQLite's order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cell {
    Null,
    Int(i64),
    Text(String),
}

pub fn from_tiny(v: &Value) -> Cell {
    match v {
        Value::Null => Cell::Null,
        Value::Int(i) => Cell::Int(*i),
        Value::Bool(b) => Cell::Int(*b as i64), // SQLite has no BOOL; true is 1
        Value::Text(s) => Cell::Text(s.clone()),
    }
}

pub fn run_tiny(db: &mut Database, sql: &str) -> Result<Vec<Vec<Cell>>, String> {
    db.query(sql).map(|rows| rows.iter().map(|r| r.iter().map(from_tiny).collect()).collect()).map_err(|e| e.to_string())
}

pub fn run_sqlite(c: &rusqlite::Connection, sql: &str) -> Result<Vec<Vec<Cell>>, String> {
    let mut st = c.prepare(sql).map_err(|e| e.to_string())?;
    let n = st.column_count();
    let rows = st
        .query_map([], |r| {
            (0..n)
                .map(|i| {
                    Ok(match r.get_ref(i)? {
                        rusqlite::types::ValueRef::Null => Cell::Null,
                        rusqlite::types::ValueRef::Integer(v) => Cell::Int(v),
                        rusqlite::types::ValueRef::Text(t) => Cell::Text(String::from_utf8_lossy(t).into_owned()),
                        other => Cell::Text(format!("{other:?}")),
                    })
                })
                .collect::<rusqlite::Result<Vec<Cell>>>()
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>().map_err(|e| e.to_string())
}

/// Bag equality: the same rows, order ignored. A query without ORDER BY promises no order.
pub fn same_bag(a: &[Vec<Cell>], b: &[Vec<Cell>]) -> bool {
    let (mut a, mut b) = (a.to_vec(), b.to_vec());
    a.sort();
    b.sort();
    a == b
}
