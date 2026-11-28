//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all after its
//! demo. Each panics with a message that names the query when something is wrong.

use std::collections::BTreeMap;
use std::rc::Rc;

use crate::ast::Stmt;
use crate::corpus::{OracleRow, Pred, Rng, random_table};
use crate::database::{Database, Output};
use crate::parser::{MAX_HEIGHT, parse};
use crate::planner::plan;
use crate::value::{Row, Span, SqlError, Value, render_error};

/// One group of the oracle's GROUP BY: (count, sum, min, max).
type Fold = (i64, Option<i64>, Option<i64>, Option<i64>);

fn cells(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|r| r.iter().map(Value::to_string).collect::<Vec<_>>().join("|"))
        .collect()
}

fn ids(rows: &[Row]) -> Vec<i64> {
    rows.iter()
        .map(|r| if let Value::Int(i) = r[0] { i } else { -1 })
        .collect()
}

fn sorted_asc(db: &mut Database) -> Vec<Row> {
    db.query("SELECT id FROM t ORDER BY score").unwrap()
}

pub fn hand_checked() {
    let mut db = Database::default();
    db.execute("CREATE TABLE emp (id INT, name TEXT, dept TEXT, salary INT, active BOOL)")
        .unwrap();
    let n = db
        .execute(
            "INSERT INTO emp VALUES (1,'ann','eng',100,true),(2,'bob','eng',80,true),(3,'cy','ops',70,false),(4,'di','ops',NULL,true),(5,'ed','hr',60,NULL)",
        )
        .unwrap();
    assert!(matches!(n, Output::Inserted(5)));
    let mut check = |sql: &str, want: &[&str]| {
        let got = cells(&db.query(sql).unwrap_or_else(|e| panic!("{sql}: {e}")));
        assert_eq!(got, want, "{sql}");
    };
    check("SELECT name FROM emp WHERE salary > 70", &["ann", "bob"]); // di's NULL salary is NULL > 70 = NULL: rejected
    check(
        "SELECT name FROM emp WHERE NOT (salary > 70)",
        &["cy", "ed"],
    ); // NOT NULL is still NULL
    check(
        "SELECT name FROM emp WHERE salary > 70 OR active",
        &["ann", "bob", "di"],
    ); // NULL OR true = true
    check(
        "SELECT name FROM emp WHERE salary > 70 AND active",
        &["ann", "bob"],
    );
    check("SELECT name FROM emp WHERE active = NULL", &[]); // `= NULL` is never true; IS NULL is the right test
    check("SELECT name FROM emp WHERE salary IS NULL", &["di"]);
    check(
        "SELECT name FROM emp WHERE salary IS NOT NULL AND dept <> 'eng'",
        &["cy", "ed"],
    );
    check(
        "SELECT name, salary FROM emp ORDER BY salary DESC LIMIT 2",
        &["ann|100", "bob|80"],
    );
    check("SELECT name FROM emp ORDER BY salary LIMIT 1", &["di"]); // NULL sorts first ascending
    check(
        "SELECT salary * 2 + 1, -id FROM emp WHERE id = 1",
        &["201|-1"],
    );
    check(
        "SELECT id FROM emp WHERE 2 + 3 * 4 = 14 AND (1 + 2) * 3 = 9 AND 7 / 2 = 3 AND 10 - 4 - 3 = 3 LIMIT 1",
        &["1"],
    );
    check(
        "SELECT dept, COUNT(*), SUM(salary), MAX(salary) FROM emp GROUP BY dept ORDER BY dept",
        &["eng|2|180|100", "hr|1|60|60", "ops|2|70|70"],
    );
    check(
        "SELECT COUNT(*), COUNT(salary), MIN(name) FROM emp",
        &["5|4|ann"],
    );
    check(
        "SELECT COUNT(*), SUM(salary) FROM emp WHERE id > 99",
        &["0|NULL"],
    );
    check(
        "SELECT dept, COUNT(*) FROM emp GROUP BY dept ORDER BY dept DESC LIMIT 1",
        &["ops|2"],
    );
    check("select NAME from EMP where Id=3;", &["cy"]); // keywords and identifiers are case-insensitive
    check("SELECT name FROM emp WHERE name = 'it''s'", &[]);
}

pub fn error_cases() {
    let mut db = Database::default();
    db.execute("CREATE TABLE emp (id INT, name TEXT, salary INT)")
        .unwrap();
    db.execute("INSERT INTO emp VALUES (1,'ann',100)").unwrap();
    let kind = |db: &mut Database, sql: &str| {
        db.execute(sql)
            .err()
            .unwrap_or_else(|| panic!("expected an error for {sql}"))
    };

    let src = "SELECT FROM emp";
    let e = kind(&mut db, src);
    assert_eq!(
        e,
        SqlError::Parse {
            msg: "expected an expression".into(),
            span: Span { start: 7, end: 11 }
        }
    );
    let shown = render_error(src, &e);
    assert!(
        shown.contains("^^^^") && shown.contains("line 1, col 8") && shown.contains(src),
        "{shown}"
    );
    let e = kind(&mut db, "SELECT * FROM emp WHERE name = 'oops");
    assert!(
        matches!(
            e,
            SqlError::Parse {
                span: Span { start: 31, .. },
                ..
            }
        ),
        "{e:?}"
    );
    assert!(matches!(
        kind(&mut db, "SELECT * FROM emp LIMIT"),
        SqlError::Parse {
            span: Span { start: 23, end: 23 },
            ..
        }
    ));
    assert!(matches!(
        kind(&mut db, "SELECT * FROM emp WHERE id = 1 junk"),
        SqlError::Parse { .. }
    ));
    assert!(matches!(
        kind(&mut db, "SELECT * FROM emp WHERE id = #"),
        SqlError::Parse { .. }
    ));
    assert!(matches!(
        kind(&mut db, "SELECT * FROM emp WHERE salary > 'x'"),
        SqlError::Type(_)
    ));
    assert!(matches!(
        kind(&mut db, "SELECT * FROM emp WHERE salary"),
        SqlError::Type(_)
    ));
    assert!(matches!(
        kind(&mut db, "SELECT name + 1 FROM emp"),
        SqlError::Type(_)
    ));
    assert!(matches!(
        kind(&mut db, "SELECT SUM(name) FROM emp"),
        SqlError::Type(_)
    ));
    assert!(matches!(
        kind(&mut db, "SELECT name, COUNT(*) FROM emp"),
        SqlError::Type(_)
    ));
    assert!(matches!(
        kind(&mut db, "INSERT INTO emp VALUES ('x','y',1)"),
        SqlError::Type(_)
    ));
    assert!(matches!(
        kind(&mut db, "INSERT INTO emp VALUES (1,'y')"),
        SqlError::Catalog(_)
    ));
    assert!(matches!(
        kind(&mut db, "SELECT nope FROM emp"),
        SqlError::Catalog(_)
    ));
    assert!(matches!(
        kind(&mut db, "SELECT * FROM ghost"),
        SqlError::Catalog(_)
    ));
    assert!(matches!(
        kind(&mut db, "CREATE TABLE emp (a INT)"),
        SqlError::Catalog(_)
    ));
    assert_eq!(
        kind(&mut db, "SELECT 1 / 0 FROM emp"),
        SqlError::Runtime("division by zero".into())
    );
    assert!(matches!(
        kind(&mut db, "SELECT 9223372036854775807 + 1 FROM emp"),
        SqlError::Runtime(_)
    ));
    assert_eq!(
        db.query("SELECT id FROM emp").unwrap().len(),
        1,
        "failed INSERT must not append rows"
    );
    assert_eq!(
        db.query("SELECT 1 / 0 FROM emp LIMIT 0").unwrap().len(),
        0,
        "LIMIT 0 never pulls rows, so no error"
    );
}

/// One check for each bug a review found. Each fails if its fix is taken out.
pub fn regression_checks() {
    let mut db = Database::default();
    db.execute("CREATE TABLE t (a INT, b BOOL)").unwrap();
    db.execute("INSERT INTO t VALUES (1, true), (2, false)")
        .unwrap();

    // hostile nesting is an error, not a stack overflow: parentheses, prefix operators, and a chain built by a loop
    let n = 100_000;
    for bad in [
        format!("SELECT {}1{} FROM t", "(".repeat(n), ")".repeat(n)),
        format!("SELECT a FROM t WHERE {}b", "NOT ".repeat(n)),
        format!("SELECT {}1 FROM t", "- ".repeat(n)),
        format!("SELECT 1{} FROM t", " + 1".repeat(n)),
        format!("SELECT a{} FROM t", " IS NULL".repeat(n)),
    ] {
        assert!(matches!(db.execute(&bad), Err(SqlError::Parse { .. })));
    }
    let tallest = format!("SELECT 1{} FROM t LIMIT 1", " + 1".repeat(MAX_HEIGHT - 1));
    assert_eq!(cells(&db.query(&tallest).unwrap()), ["100"]);
    let too_tall = format!("SELECT 1{} FROM t", " + 1".repeat(MAX_HEIGHT));
    assert!(db.execute(&too_tall).is_err());

    assert!(
        matches!(
            db.execute("CREATE TABLE d (x INT, x TEXT)"),
            Err(SqlError::Catalog(_))
        ),
        "a column name used twice"
    );
    for bad in [
        "SELECT a FROM t ORDER BY a DESC ASC",
        "SELECT a = NOT b = b FROM t",
        "SELECT 1 + NOT b FROM t",
    ] {
        assert!(
            matches!(db.execute(bad), Err(SqlError::Parse { .. })),
            "{bad}"
        );
    }
    assert!(
        matches!(
            db.execute("INSERT INTO t VALUES (NULL = 1, true)"),
            Err(SqlError::Type(_))
        ),
        "a BOOL expression does not go into an INT column because its value is NULL"
    );

    // a plan shares the table's rows instead of copying all of them before the first one is asked for
    let Ok(Stmt::Select(sel)) = parse("SELECT a FROM t LIMIT 1") else {
        panic!("a select");
    };
    let (op, _) = plan(&sel, &db.tables).unwrap();
    assert_eq!(Rc::strong_count(&db.tables["t"].rows), 2);
    drop(op);
}

pub fn property_tests(seed: u64, iterations: usize) {
    let mut r = Rng(seed);
    for _ in 0..iterations {
        let mut db = Database::default();
        let table = random_table(&mut r, &mut db);
        let all_ids: Vec<i64> = table.iter().map(|x| x.id).collect();
        assert_eq!(ids(&db.query("SELECT id FROM t").unwrap()), all_ids);

        // (c) + (d): WHERE equals a brute-force closure filter, and is a subset of the unfiltered rows.
        let p = Pred::random(&mut r, 3);
        let want: Vec<i64> = table
            .iter()
            .filter(|x| p.eval(x) == Some(true))
            .map(|x| x.id)
            .collect();
        let got = ids(&db
            .query(&format!("SELECT id FROM t WHERE {}", p.sql()))
            .unwrap());
        assert_eq!(got, want, "WHERE {}", p.sql());
        assert!(got.iter().all(|i| all_ids.contains(i)));

        // (a) ORDER BY output is sorted (NULLs first when ascending) and ties keep scan order.
        let desc = r.below(2) == 0;
        let sorted = db
            .query(&format!(
                "SELECT id, score FROM t ORDER BY score {}",
                if desc { "DESC" } else { "ASC" }
            ))
            .unwrap();
        let key = |row: &Row| {
            if let Value::Int(s) = row[1] {
                Some(s)
            } else {
                None
            }
        };
        for w in sorted.windows(2) {
            let (a, b) = (key(&w[0]), key(&w[1]));
            assert!(if desc { a >= b } else { a <= b }, "not sorted: {sorted:?}");
            if a == b {
                assert!(ids(&w[..1])[0] < ids(&w[1..])[0], "unstable tie order");
            }
        }
        assert_eq!(sorted.len(), table.len());

        // (b) LIMIT n returns min(n, rows) and is a prefix of the unlimited result.
        let n = r.below(50) as usize;
        let limited = ids(&db
            .query(&format!("SELECT id FROM t ORDER BY score LIMIT {n}"))
            .unwrap());
        assert_eq!(limited.len(), n.min(table.len()));
        assert_eq!(limited[..], ids(&sorted_asc(&mut db))[..limited.len()]);

        // (d) the full pipeline WHERE + ORDER BY + LIMIT against the oracle.
        let mut oracle: Vec<&OracleRow> =
            table.iter().filter(|x| p.eval(x) == Some(true)).collect();
        oracle.sort_by_key(|x| std::cmp::Reverse(x.score)); // stable; Reverse(None) sorts last, matching DESC
        let sql = format!(
            "SELECT id FROM t WHERE {} ORDER BY score DESC LIMIT {n}",
            p.sql()
        );
        let want: Vec<i64> = oracle.iter().take(n).map(|x| x.id).collect();
        assert_eq!(ids(&db.query(&sql).unwrap()), want, "{sql}");

        // GROUP BY against a BTreeMap fold: (count, sum, min, max); NULL group sorts first in both.
        let mut groups: BTreeMap<Option<&str>, Fold> = BTreeMap::new();
        for x in &table {
            let g = groups.entry(x.grp).or_insert((0, None, None, None));
            g.0 += 1;
            if let Some(s) = x.score {
                g.1 = Some(g.1.unwrap_or(0) + s);
                g.2 = Some(g.2.map_or(s, |m| m.min(s)));
                g.3 = Some(g.3.map_or(s, |m| m.max(s)));
            }
        }
        let opt = |o: Option<i64>| o.map_or("NULL".to_string(), |v| v.to_string());
        let want: Vec<String> = groups
            .iter()
            .map(|(g, a)| {
                format!(
                    "{}|{}|{}|{}|{}",
                    g.unwrap_or("NULL"),
                    a.0,
                    opt(a.1),
                    opt(a.2),
                    opt(a.3)
                )
            })
            .collect();
        let got = cells(&db.query("SELECT grp, COUNT(*), SUM(score), MIN(score), MAX(score) FROM t GROUP BY grp ORDER BY grp").unwrap());
        assert_eq!(got, want);
    }
}
