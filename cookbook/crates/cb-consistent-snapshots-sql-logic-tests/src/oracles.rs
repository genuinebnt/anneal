//! The three automatic oracles: differential (two engines), TLP (WHERE p, NOT p and p IS NULL partition the rows) and
//! NoREC (the optimised row count equals the number of TRUEs computed row by row).

use crate::engine::{Bug, Db, Engine, truthy};
use crate::sql::{Coverage, Expr, Row, Select};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Oracle {
    Differential,
    Tlp,
    NoRec,
}
pub(crate) const ORACLES: [Oracle; 3] = [Oracle::Differential, Oracle::Tlp, Oracle::NoRec];
fn bag(mut v: Vec<Row>) -> Vec<Row> {
    v.sort();
    v
}
/// True when the oracle says the optimised engine (with `bug`) is wrong on this case.
/// TLP and NoREC never consult the reference engine.
pub(crate) fn fails(oracle: Oracle, db: &Db, q: &Select, bug: Bug, cov: &mut Coverage) -> bool {
    let sut = Engine::Optimised(bug);
    let mut run = |q: &Select, e| bag(db.select(q, e, cov).expect("generated queries are valid"));
    match oracle {
        Oracle::Differential => run(q, sut) != run(q, Engine::Reference),
        Oracle::Tlp => {
            let Some(p) = q.filter.clone() else {
                return false;
            };
            let whole = run(
                &Select {
                    filter: None,
                    ..q.clone()
                },
                sut,
            );
            let mut union = vec![];
            for part in [
                p.clone(),
                Expr::Not(Box::new(p.clone())),
                Expr::IsNull(Box::new(p)),
            ] {
                union.extend(run(
                    &Select {
                        filter: Some(part),
                        ..q.clone()
                    },
                    sut,
                ));
            }
            bag(union) != whole
        }
        Oracle::NoRec => {
            let Some(p) = q.filter.clone() else {
                return false;
            };
            let optimisable = run(q, sut).len();
            let unoptimisable = run(
                &Select {
                    items: Some(vec![p]),
                    filter: None,
                    ..q.clone()
                },
                sut,
            );
            optimisable != unoptimisable.iter().filter(|r| truthy(r[0])).count()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Engine;
    use crate::parser::parse;
    use crate::sql::Stmt;

    #[test]
    fn every_oracle_sees_the_null_is_true_bug_on_the_minimal_repro() {
        let mut db = Db::default();
        for sql in [
            "CREATE TABLE t(a, b)",
            "INSERT INTO t VALUES (NULL, 3)",
            "CREATE TABLE u(a, c)",
        ] {
            db.execute(sql, Engine::Reference).unwrap();
        }
        let Ok(Stmt::Select(q)) = parse("SELECT * FROM t WHERE t.a") else {
            panic!("should parse")
        };
        for o in ORACLES {
            assert!(
                !fails(o, &db, &q, Bug::None, &mut Coverage::new()),
                "{o:?} false positive"
            );
            assert!(
                fails(o, &db, &q, Bug::PushedNullIsTrue, &mut Coverage::new()),
                "{o:?} missed it"
            );
        }
    }
}
