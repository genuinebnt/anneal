//! Shape 4: fuzzing the front end. The engine's header says "nothing panics on user input". A fuzz test checks the claim:
//! thousands of hostile inputs, each must return `Ok` or `Err`, never panic, never overflow the stack.
use dbtest_kit::Rng;
use std::panic::{AssertUnwindSafe, catch_unwind};
use tiny_sql_engine::Database;

fn db() -> Database {
    let mut db = Database::default();
    db.execute("CREATE TABLE t (id INT, a INT, s TEXT)").unwrap();
    db.execute("INSERT INTO t VALUES (1, 5, 'x'), (2, NULL, 'y'), (3, -7, NULL)").unwrap();
    db
}

const SEEDS: [&str; 6] = [
    "SELECT id, a FROM t WHERE a > 1 AND s = 'x' ORDER BY a DESC LIMIT 2",
    "SELECT s, COUNT(*), SUM(a) FROM t GROUP BY s",
    "SELECT a * 2 + 1, -id FROM t WHERE NOT (a IS NULL OR id = 2)",
    "INSERT INTO t VALUES (9, 9, 'z'), (8, NULL, 'w')",
    "CREATE TABLE u (x INT, y TEXT, z BOOL)",
    "SELECT id FROM t WHERE a / 2 - 3 * (id + 1) <= 0",
];

const TOKENS: [&str; 30] = [
    "SELECT", "FROM", "WHERE", "GROUP", "BY", "ORDER", "LIMIT", "INSERT", "INTO", "VALUES", "CREATE", "TABLE", "t", "a", "s", "(", ")", ",", "*", "'", "''",
    "NULL", "AND", "OR", "NOT", "=", "<>", "99999999999999999999", "-9223372036854775808", ";",
];

fn must_not_panic(db: &mut Database, sql: &str) {
    let r = catch_unwind(AssertUnwindSafe(|| {
        let _ = db.execute(sql);
    }));
    assert!(r.is_ok(), "panic on input {sql:?}");
}

#[test]
fn token_soup() {
    let mut r = Rng::new(1);
    let mut d = db();
    for _ in 0..5000 {
        let n = r.range(1, 14);
        let sql: Vec<&str> = (0..n).map(|_| *r.pick(&TOKENS)).collect();
        must_not_panic(&mut d, &sql.join(" "));
    }
}

#[test]
fn mutated_valid_queries() {
    // Mutation-based fuzzing starts from inputs that already parse, so mutants reach the binder and the executor, not just the lexer.
    let mut r = Rng::new(2);
    let mut d = db();
    for _ in 0..8000 {
        let mut bytes = r.pick(&SEEDS).as_bytes().to_vec();
        for _ in 0..r.range(1, 4) {
            let i = r.below(bytes.len() as u64) as usize;
            match r.below(4) {
                0 => bytes[i] = r.next_u64() as u8,
                1 => {
                    bytes.remove(i);
                }
                2 => bytes.insert(i, *r.pick(b"()',*<>=-0123456789 ")),
                _ => {
                    let j = r.below(bytes.len() as u64) as usize;
                    bytes.swap(i, j);
                }
            }
        }
        must_not_panic(&mut d, &String::from_utf8_lossy(&bytes));
    }
}

#[test]
fn resource_bombs() {
    let mut d = db();
    // a nesting bomb: a recursive-descent parser with no depth limit overflows the stack and kills the process
    must_not_panic(&mut d, &format!("SELECT id FROM t WHERE {}1 = 1{}", "(".repeat(50_000), ")".repeat(50_000)));
    must_not_panic(&mut d, &format!("SELECT id FROM t WHERE {}a > 1", "NOT ".repeat(50_000)));
    must_not_panic(&mut d, &format!("SELECT id FROM t WHERE a {}", "+ 1 ".repeat(50_000)));
    // numeric edges
    must_not_panic(&mut d, "SELECT id FROM t WHERE a * 9223372036854775807 > 0");
    must_not_panic(&mut d, "SELECT -9223372036854775807 - 2 FROM t");
    must_not_panic(&mut d, "SELECT SUM(a * 4611686018427387904) FROM t");
    // multi-byte text and an embedded NUL
    must_not_panic(&mut d, "INSERT INTO t VALUES (1, 1, 'héllo wörld \u{1F600} \0')");
    must_not_panic(&mut d, "SELECT '\u{202E}' FROM t");
}
