//! A golden-file runner in the style of PostgreSQL's `pg_regress`: a `.sql` script is run, every statement and its result is
//! written to a transcript, and the transcript is compared with a reviewed `.out` file. A change in behaviour shows up as a diff.
use tiny_sql_engine::{Database, Output, render_table};

pub fn transcript(script: &str) -> String {
    let mut db = Database::default();
    let mut out = String::new();
    for stmt in script.split(";\n").map(str::trim).filter(|s| !s.is_empty()) {
        let stmt = stmt.trim_end_matches(';');
        out.push_str(stmt);
        out.push_str(";\n");
        match db.execute(stmt) {
            Ok(Output::Created) => out.push_str("CREATE TABLE\n"),
            Ok(Output::Inserted(n)) => out.push_str(&format!("INSERT {n}\n")),
            Ok(Output::Rows { cols, rows }) => {
                out.push_str(&render_table(&cols, &rows));
                out.push_str(&format!("({} rows)\n", rows.len()));
            }
            Err(e) => out.push_str(&format!("ERROR:  {e}\n")),
        }
        out.push('\n');
    }
    out
}

/// A line diff small enough to read in a test failure: first differing line with context.
pub fn first_difference(expected: &str, actual: &str) -> Option<String> {
    let (e, a): (Vec<_>, Vec<_>) = (expected.lines().collect(), actual.lines().collect());
    (0..e.len().max(a.len())).find(|&i| e.get(i) != a.get(i)).map(|i| {
        format!("line {}:\n  expected: {:?}\n  actual:   {:?}", i + 1, e.get(i).unwrap_or(&"<end>"), a.get(i).unwrap_or(&"<end>"))
    })
}
