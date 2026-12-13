//! A random table and random predicates, typed so that both engines accept them.
use dbtest_kit::Rng;
use tiny_sql_engine::Database;

pub struct Gen {
    pub rng: Rng,
}

pub const TEXTS: [&str; 5] = ["a", "b", "ab", "", "zz"];

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen { rng: Rng::new(seed) }
    }

    /// `t(id INT, a INT, b INT, s TEXT)`: `id` is unique, `a`, `b` and `s` have NULLs and few distinct values, so predicates
    /// are sometimes true, sometimes false, sometimes NULL, and groups have several rows.
    pub fn table(&mut self, rows: usize) -> (String, Vec<String>) {
        let create = "CREATE TABLE t (id INT, a INT, b INT, s TEXT)".to_string();
        let inserts = (0..rows)
            .map(|i| {
                let int = |g: &mut Gen| if g.rng.chance(15) { "NULL".to_string() } else { (g.rng.below(7) as i64 - 3).to_string() };
                let s = if self.rng.chance(15) { "NULL".to_string() } else { format!("'{}'", self.rng.pick(&TEXTS)) };
                format!("INSERT INTO t VALUES ({i}, {}, {}, {s})", int(self), int(self))
            })
            .collect();
        (create, inserts)
    }

    pub fn int_expr(&mut self, depth: u32) -> String {
        if depth == 0 || self.rng.chance(35) {
            return match self.rng.below(4) {
                0 => "a".into(),
                1 => "b".into(),
                2 => "id".into(),
                _ => (self.rng.below(7) as i64 - 3).to_string(),
            };
        }
        let op = *self.rng.pick(&["+", "-", "*"]); // no `/`: see the divergence tests
        format!("({} {op} {})", self.int_expr(depth - 1), self.int_expr(depth - 1))
    }

    pub fn pred(&mut self, depth: u32) -> String {
        if depth == 0 || self.rng.chance(25) {
            return match self.rng.below(4) {
                0 | 1 => {
                    let op = *self.rng.pick(&["=", "<>", "<", "<=", ">", ">="]);
                    format!("{} {op} {}", self.int_expr(1), self.int_expr(1))
                }
                2 => format!("{} IS {}NULL", self.int_expr(1), if self.rng.chance(50) { "NOT " } else { "" }),
                _ => {
                    let op = *self.rng.pick(&["=", "<>", "<", ">"]);
                    format!("s {op} '{}'", self.rng.pick(&super::gen_sql::TEXTS))
                }
            };
        }
        match self.rng.below(3) {
            0 => format!("({} AND {})", self.pred(depth - 1), self.pred(depth - 1)),
            1 => format!("({} OR {})", self.pred(depth - 1), self.pred(depth - 1)),
            _ => format!("(NOT {})", self.pred(depth - 1)),
        }
    }
}

pub fn load(db: &mut Database, c: &rusqlite::Connection, create: &str, inserts: &[String]) {
    db.execute(create).unwrap();
    c.execute(create.replace("INT", "INTEGER").as_str(), []).unwrap();
    for ins in inserts {
        db.execute(ins).unwrap();
        c.execute(ins, []).unwrap();
    }
}
