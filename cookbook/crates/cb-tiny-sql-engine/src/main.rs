//! The demo: runs a short SQL script and prints each result as a table, shows a syntax error with its caret, then runs
//! every check (the same ones `cargo test` runs).   Run: cargo run --release -p cb-tiny-sql-engine

use tiny_sql_engine::{Database, Output, checks, render_error, render_table};

fn main() {
    let mut db = Database::default();
    let script = [
        "CREATE TABLE emp (id INT, name TEXT, dept TEXT, salary INT, active BOOL)",
        "INSERT INTO emp VALUES (1,'ann','eng',100,true),(2,'bob','eng',80,true),(3,'cy','ops',70,false),(4,'di','ops',NULL,true),(5,'ed','hr',60,NULL)",
        "SELECT * FROM emp WHERE salary > 65 ORDER BY salary DESC",
        "SELECT dept, COUNT(*), SUM(salary) FROM emp GROUP BY dept ORDER BY dept",
        "SELECT name, salary * 12 FROM emp WHERE active OR salary IS NULL LIMIT 3",
    ];
    for sql in script {
        println!("sql> {sql}");
        match db.execute(sql) {
            Ok(Output::Rows { cols, rows }) => println!("{}", render_table(&cols, &rows)),
            Ok(Output::Inserted(n)) => println!("{n} rows inserted\n"),
            Ok(Output::Created) => println!("table created\n"),
            Err(e) => println!("{}\n", render_error(sql, &e)),
        }
    }
    let bad = "SELECT name FROM emp WHERE salary >> 5";
    println!(
        "sql> {bad}\n{}\n",
        render_error(bad, &db.execute(bad).err().expect("must fail"))
    );

    checks::hand_checked();
    checks::error_cases();
    checks::regression_checks();
    checks::property_tests(0x5EED_C0DE, 400);
    checks::property_tests(0xDEAD_BEEF_1234_5678, 400);
    println!(
        "hand-checked queries, error cases and 800 seeded random tables (WHERE/ORDER BY/LIMIT/GROUP BY vs oracle): all passed"
    );
}
