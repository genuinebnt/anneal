//! A lexer and a Pratt parser for the subset. Printing a query and parsing it back gives the same query, which the
//! checks use to test the parser on random queries.

use crate::sql::{Expr, Join, Op, Select, Stmt};

fn lex(s: &str) -> Result<Vec<String>, String> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < c.len() {
        let start = i;
        if c[i].is_whitespace() {
            i += 1;
            continue;
        } else if c[i].is_ascii_alphanumeric() || c[i] == '_' {
            while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_' || c[i] == '.') {
                i += 1;
            }
        } else if "<>".contains(c[i]) {
            i += 1;
            if i < c.len() && (c[i] == '=' || (c[i - 1] == '<' && c[i] == '>')) {
                i += 1;
            }
        } else if "()=,*+-;".contains(c[i]) {
            i += 1;
        } else {
            return Err(format!("syntax error: unexpected character {:?}", c[i]));
        }
        out.push(c[start..i].iter().collect());
    }
    Ok(out)
}
struct Parser {
    t: Vec<String>,
    p: usize,
}
impl Parser {
    fn peek(&self) -> &str {
        self.t.get(self.p).map_or("", |s| s)
    }
    fn bump(&mut self) -> String {
        let s = self.peek().to_string();
        self.p += 1;
        s
    }
    fn eat(&mut self, kw: &str) -> bool {
        let hit = self.peek().eq_ignore_ascii_case(kw);
        self.p += hit as usize;
        hit
    }
    fn expect(&mut self, kw: &str) -> Result<(), String> {
        if self.eat(kw) {
            Ok(())
        } else {
            Err(format!(
                "syntax error: expected {kw}, found {:?}",
                self.peek()
            ))
        }
    }
    fn expr(&mut self, min: u8) -> Result<Expr, String> {
        let mut lhs = self.prefix()?;
        loop {
            if self.eat("IS") {
                let negated = self.eat("NOT");
                self.expect("NULL")?;
                lhs = Expr::IsNull(Box::new(lhs));
                if negated {
                    lhs = Expr::Not(Box::new(lhs));
                }
                continue;
            }
            let ops = [
                Op::Eq,
                Op::Ne,
                Op::Lt,
                Op::Le,
                Op::Gt,
                Op::Ge,
                Op::And,
                Op::Or,
                Op::Add,
            ];
            let Some(op) = ops
                .into_iter()
                .find(|o| self.peek().eq_ignore_ascii_case(o.sql()))
            else {
                return Ok(lhs);
            };
            if op.power() < min {
                return Ok(lhs);
            }
            self.p += 1;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(self.expr(op.power() + 1)?));
        }
    }
    fn prefix(&mut self) -> Result<Expr, String> {
        let t = self.bump();
        if t == "(" {
            let e = self.expr(1)?;
            self.expect(")")?;
            Ok(e)
        } else if t.eq_ignore_ascii_case("NOT") {
            Ok(Expr::Not(Box::new(self.expr(3)?)))
        } else if t.eq_ignore_ascii_case("NULL") {
            Ok(Expr::Lit(None))
        } else if t == "-" {
            let n: i64 = self
                .bump()
                .parse()
                .map_err(|_| "syntax error: expected a number after -".to_string())?;
            Ok(Expr::Lit(Some(-n)))
        } else if let Ok(n) = t.parse() {
            Ok(Expr::Lit(Some(n)))
        } else if t.contains('.') {
            Ok(Expr::Col(t))
        } else {
            Err(format!(
                "syntax error: expected table.column or literal, found {t:?}"
            ))
        }
    }
    fn list<T>(
        &mut self,
        mut f: impl FnMut(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        let mut v = vec![f(self)?];
        while self.eat(",") {
            v.push(f(self)?);
        }
        Ok(v)
    }
    fn statement(&mut self) -> Result<Stmt, String> {
        if self.eat("CREATE") {
            self.expect("TABLE")?;
            let name = self.bump();
            self.expect("(")?;
            let cols = self.list(|p| Ok(p.bump()))?;
            self.expect(")")?;
            Ok(Stmt::Create(name, cols))
        } else if self.eat("INSERT") {
            self.expect("INTO")?;
            let name = self.bump();
            self.expect("VALUES")?;
            let rows = self.list(|p| {
                p.expect("(")?;
                let r = p.list(|p| match p.expr(1)? {
                    Expr::Lit(v) => Ok(v),
                    other => Err(format!("only literals in VALUES, found {}", other.sql())),
                })?;
                p.expect(")")?;
                Ok(r)
            })?;
            Ok(Stmt::Insert(name, rows))
        } else {
            self.expect("SELECT")?;
            let items = if self.eat("*") {
                None
            } else {
                Some(self.list(|p| p.expr(1))?)
            };
            self.expect("FROM")?;
            let from = self.bump();
            let left_outer = self.eat("LEFT");
            let join = if self.eat("JOIN") {
                let table = self.bump();
                self.expect("ON")?;
                Some(Join {
                    table,
                    left_outer,
                    on: self.expr(1)?,
                })
            } else if left_outer {
                return Err("syntax error: expected JOIN".into());
            } else {
                None
            };
            let filter = if self.eat("WHERE") {
                Some(self.expr(1)?)
            } else {
                None
            };
            Ok(Stmt::Select(Select {
                items,
                from,
                join,
                filter,
            }))
        }
    }
}
pub(crate) fn parse(sql: &str) -> Result<Stmt, String> {
    let mut p = Parser { t: lex(sql)?, p: 0 };
    let s = p.statement()?;
    p.eat(";");
    if p.p < p.t.len() {
        Err(format!("syntax error: trailing {:?}", p.peek()))
    } else {
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_parse_and_bad_ones_say_why() {
        assert!(
            matches!(parse("CREATE TABLE t(a, b)"), Ok(Stmt::Create(n, c)) if n == "t" && c.len() == 2)
        );
        assert!(
            matches!(parse("INSERT INTO t VALUES (1, NULL), (2, 3)"), Ok(Stmt::Insert(_, rows)) if rows.len() == 2)
        );
        assert!(parse("DROP TABLE t").is_err(), "not in the subset");
        assert!(
            parse("CREATE TABLE t a, b)").is_err(),
            "missing parenthesis"
        );
    }

    #[test]
    fn addition_binds_tighter_than_comparison() {
        let Ok(Stmt::Select(q)) = parse("SELECT * FROM t WHERE t.a + 1 = 2 OR t.b IS NULL") else {
            panic!("should parse")
        };
        assert_eq!(
            q.filter.unwrap().sql(),
            "(((t.a + 1) = 2) OR (t.b IS NULL))"
        );
    }
}
