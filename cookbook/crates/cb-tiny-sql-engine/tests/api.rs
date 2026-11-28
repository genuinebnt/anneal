//! The public API as a reader would use it: create a table, insert rows, query them, print the result, and show an
//! error with its caret. These are the statements the demo binary runs.

use tiny_sql_engine::{Database, Output, SqlError, Value, render_error, render_table};

fn emp() -> Database {
    let mut db = Database::default();
    let created =
        db.execute("CREATE TABLE emp (id INT, name TEXT, dept TEXT, salary INT, active BOOL)");
    assert!(matches!(created, Ok(Output::Created)));
    let inserted = db.execute(
        "INSERT INTO emp VALUES (1,'ann','eng',100,true),(2,'bob','eng',80,true),(3,'cy','ops',70,false),(4,'di','ops',NULL,true),(5,'ed','hr',60,NULL)",
    );
    assert!(matches!(inserted, Ok(Output::Inserted(5))));
    db
}

#[test]
fn group_by_prints_one_row_per_group() {
    let mut db = emp();
    let Ok(Output::Rows { cols, rows }) =
        db.execute("SELECT dept, COUNT(*), SUM(salary) FROM emp GROUP BY dept ORDER BY dept")
    else {
        panic!("rows");
    };
    assert_eq!(
        render_table(&cols, &rows),
        "dept | count(*) | sum(salary)\n-----+----------+------------\neng  | 2        | 180        \nhr   | 1        | 60         \nops  | 2        | 70         \n"
    );
}

#[test]
fn null_salaries_pass_through_arithmetic_as_null() {
    let mut db = emp();
    let rows = db
        .query("SELECT name, salary * 12 FROM emp WHERE active OR salary IS NULL LIMIT 3")
        .unwrap();
    assert_eq!(rows[2], vec![Value::Text("di".into()), Value::Null]);
}

#[test]
fn a_syntax_error_renders_with_a_caret() {
    let mut db = emp();
    let bad = "SELECT name FROM emp WHERE salary >> 5";
    let err = db.execute(bad).err().expect("must fail");
    assert!(matches!(err, SqlError::Parse { .. }));
    assert_eq!(
        render_error(bad, &err),
        "error: expected an expression\n --> line 1, col 36\n  |\n1 | SELECT name FROM emp WHERE salary >> 5\n  |                                    ^"
    );
}
