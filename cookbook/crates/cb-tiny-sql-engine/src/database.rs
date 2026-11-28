//! The database: a catalog of tables and `execute`, which runs one statement. An INSERT is all or nothing. Also
//! `render_table`, which prints a result the way a SQL shell does.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::Stmt;
use crate::bind::{bind, eval};
use crate::parser::parse;
use crate::planner::{Table, plan};
use crate::value::{Res, Row, SqlError, Value, type_err};

pub enum Output {
    Created,
    Inserted(usize),
    Rows { cols: Vec<String>, rows: Vec<Row> },
}

#[derive(Default)]
pub struct Database {
    pub(crate) tables: HashMap<String, Table>,
}

impl Database {
    pub fn execute(&mut self, sql: &str) -> Res<Output> {
        match parse(sql)? {
            Stmt::Create { name, cols } => {
                if self.tables.contains_key(&name) {
                    return Err(SqlError::Catalog(format!("table `{name}` already exists")));
                }
                for (i, (col, _)) in cols.iter().enumerate() {
                    if cols[..i].iter().any(|(c, _)| c == col) {
                        return Err(SqlError::Catalog(format!("duplicate column `{col}`")));
                    }
                }
                let rows = Rc::default();
                self.tables.insert(name, Table { cols, rows });
                Ok(Output::Created)
            }
            Stmt::Insert { table, rows } => {
                let t = self
                    .tables
                    .get_mut(&table)
                    .ok_or_else(|| SqlError::Catalog(format!("no such table `{table}`")))?;
                let mut staged = Vec::with_capacity(rows.len());
                for exprs in &rows {
                    if exprs.len() != t.cols.len() {
                        return Err(SqlError::Catalog(format!(
                            "expected {} values, got {}",
                            t.cols.len(),
                            exprs.len()
                        )));
                    }
                    let mut row = vec![];
                    for (e, (name, ty)) in exprs.iter().zip(&t.cols) {
                        // the static type decides, as in a query: `NULL = 1` is a BOOL although its value is NULL
                        let (bound, got) = bind(e, &[])?;
                        if let Some(got) = got.filter(|got| got != ty) {
                            return type_err(format!("column `{name}` is {ty:?}, got {got:?}"));
                        }
                        row.push(eval(&bound, &[])?);
                    }
                    staged.push(row);
                }
                let n = staged.len();
                Rc::make_mut(&mut t.rows).extend(staged); // all-or-nothing: nothing is appended unless every row validated
                Ok(Output::Inserted(n))
            }
            Stmt::Select(sel) => {
                let (mut op, cols) = plan(&sel, &self.tables)?;
                let mut rows = vec![];
                while let Some(r) = op.next()? {
                    rows.push(r);
                }
                Ok(Output::Rows { cols, rows })
            }
        }
    }

    pub fn query(&mut self, sql: &str) -> Res<Vec<Row>> {
        match self.execute(sql)? {
            Output::Rows { rows, .. } => Ok(rows),
            _ => type_err("statement does not return rows"),
        }
    }
}

pub fn render_table(cols: &[String], rows: &[Row]) -> String {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(Value::to_string).collect())
        .collect();
    let widths: Vec<usize> = (0..cols.len())
        .map(|i| {
            cells
                .iter()
                .map(|r| r[i].chars().count())
                .chain([cols[i].chars().count()])
                .max()
                .unwrap_or(0)
        })
        .collect();
    let line = |cs: &[String]| {
        cs.iter()
            .zip(&widths)
            .map(|(c, w)| format!("{c:<w$}"))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let rule = widths
        .iter()
        .map(|w| "-".repeat(*w))
        .collect::<Vec<_>>()
        .join("-+-");
    let mut out = format!("{}\n{rule}\n", line(cols));
    for r in &cells {
        out += &format!("{}\n", line(r));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        let mut db = Database::default();
        db.execute("CREATE TABLE t (a INT, b TEXT)").unwrap();
        db.execute("INSERT INTO t VALUES (2, 'x'), (1, 'y')")
            .unwrap();
        db
    }

    #[test]
    fn a_failed_insert_appends_nothing() {
        let mut db = db();
        assert!(
            db.execute("INSERT INTO t VALUES (3, 'z'), ('bad', 'w')")
                .is_err()
        );
        assert_eq!(db.query("SELECT a FROM t").unwrap().len(), 2);
    }

    #[test]
    fn order_by_may_use_a_column_that_is_not_selected() {
        let mut db = db();
        let rows = db.query("SELECT b FROM t ORDER BY a").unwrap();
        assert_eq!(
            rows,
            vec![vec![Value::Text("y".into())], vec![Value::Text("x".into())]]
        );
    }

    #[test]
    fn a_result_prints_as_an_aligned_table() {
        let mut db = db();
        let Output::Rows { cols, rows } = db.execute("SELECT b, a FROM t LIMIT 1").unwrap() else {
            panic!("rows");
        };
        assert_eq!(render_table(&cols, &rows), "b | a\n--+--\nx | 2\n");
        assert!(matches!(
            db.query("CREATE TABLE u (a INT)"),
            Err(SqlError::Type(_))
        ));
    }
}
