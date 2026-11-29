//! The parser: recursive descent for statements, Pratt binding powers for expressions. An error points at the
//! offending token, or at the end of the input. Hostile nesting is an error, not a stack overflow: the tree may be
//! `MAX_HEIGHT` tall and the parser may recurse `MAX_NESTING` deep.

use crate::ast::{AggFn, BinOp, Expr, Item, Select, Stmt};
use crate::lexer::{Tk, Token, lex, parse_err};
use crate::value::{Res, Ty, Value};

const RESERVED: [&str; 21] = [
    "select", "from", "where", "order", "by", "limit", "group", "and", "or", "not", "insert",
    "into", "values", "create", "table", "asc", "desc", "is", "null", "true", "false",
];

/// The tallest expression tree accepted. Binding, evaluating and dropping a tree all recurse once per level.
pub(crate) const MAX_HEIGHT: usize = 100;
/// The deepest the parser itself may recurse (parentheses add a level here but none to the tree).
const MAX_NESTING: usize = 200;

struct Parser<'a> {
    src: &'a str,
    toks: Vec<Token>,
    pos: usize,
    nesting: usize,
}

impl Parser<'_> {
    fn peek_tk(&self, n: usize) -> Option<&Tk> {
        self.toks.get(self.pos + n).map(|t| &t.tk)
    }
    /// Errors point at the offending token, or at end-of-input when the statement stops too early.
    fn fail<T>(&self, msg: impl Into<String>) -> Res<T> {
        match self.toks.get(self.pos) {
            Some(t) => parse_err(msg, t.span.start, t.span.end),
            None => parse_err(msg, self.src.len(), self.src.len()),
        }
    }
    fn at_kw(&self, kw: &str) -> bool {
        matches!(self.peek_tk(0), Some(Tk::Ident(s)) if s == kw)
    }
    fn eat_kw(&mut self, kw: &str) -> bool {
        let hit = self.at_kw(kw);
        self.pos += usize::from(hit);
        hit
    }
    fn expect_kw(&mut self, kw: &str) -> Res<()> {
        if self.eat_kw(kw) {
            Ok(())
        } else {
            self.fail(format!("expected {}", kw.to_uppercase()))
        }
    }
    fn eat_sym(&mut self, s: &str) -> bool {
        let hit = matches!(self.peek_tk(0), Some(Tk::Sym(x)) if *x == s);
        self.pos += usize::from(hit);
        hit
    }
    fn expect_sym(&mut self, s: &str) -> Res<()> {
        if self.eat_sym(s) {
            Ok(())
        } else {
            self.fail(format!("expected `{s}`"))
        }
    }
    fn ident(&mut self, what: &str) -> Res<String> {
        if let Some(Tk::Ident(s)) = self.peek_tk(0)
            && !RESERVED.contains(&s.as_str())
        {
            let s = s.clone();
            self.pos += 1;
            return Ok(s);
        }
        self.fail(format!("expected {what}"))
    }
    fn ty(&mut self) -> Res<Ty> {
        let ty = match self.peek_tk(0) {
            Some(Tk::Ident(s)) if s == "int" => Ty::Int,
            Some(Tk::Ident(s)) if s == "text" => Ty::Text,
            Some(Tk::Ident(s)) if s == "bool" => Ty::Bool,
            _ => return self.fail("expected a column type (INT, TEXT or BOOL)"),
        };
        self.pos += 1;
        Ok(ty)
    }

    fn create(&mut self) -> Res<Stmt> {
        self.expect_kw("table")?;
        let name = self.ident("a table name")?;
        self.expect_sym("(")?;
        let mut cols = vec![];
        loop {
            let col = self.ident("a column name")?;
            cols.push((col, self.ty()?));
            if !self.eat_sym(",") {
                break;
            }
        }
        self.expect_sym(")")?;
        Ok(Stmt::Create { name, cols })
    }

    fn insert(&mut self) -> Res<Stmt> {
        self.expect_kw("into")?;
        let table = self.ident("a table name")?;
        self.expect_kw("values")?;
        let mut rows = vec![];
        loop {
            self.expect_sym("(")?;
            let mut row = vec![self.expression()?];
            while self.eat_sym(",") {
                row.push(self.expression()?);
            }
            self.expect_sym(")")?;
            rows.push(row);
            if !self.eat_sym(",") {
                break;
            }
        }
        Ok(Stmt::Insert { table, rows })
    }

    fn item(&mut self) -> Res<Item> {
        if self.eat_sym("*") {
            return Ok(Item::Star);
        }
        if let (Some(Tk::Ident(f)), Some(Tk::Sym("("))) = (self.peek_tk(0), self.peek_tk(1))
            && let Some(f) = AggFn::from_name(f)
        {
            self.pos += 2;
            let col = if self.eat_sym("*") {
                None
            } else {
                Some(self.ident("a column name or *")?)
            };
            self.expect_sym(")")?;
            let name = format!("{f:?}({})", col.as_deref().unwrap_or("*")).to_lowercase();
            return Ok(Item::Agg { f, col, name });
        }
        let first = self.pos;
        let e = self.expression()?;
        let name = match &e {
            Expr::Col(c) => c.clone(),
            _ => {
                self.src[self.toks[first].span.start..self.toks[self.pos - 1].span.end].to_string()
            }
        };
        Ok(Item::Expr(e, name))
    }

    fn select(&mut self) -> Res<Stmt> {
        let mut items = vec![self.item()?];
        while self.eat_sym(",") {
            items.push(self.item()?);
        }
        self.expect_kw("from")?;
        let table = self.ident("a table name")?;
        let filter = if self.eat_kw("where") {
            Some(self.expression()?)
        } else {
            None
        };
        let group_by = if self.eat_kw("group") {
            self.expect_kw("by")?;
            Some(self.ident("a column name")?)
        } else {
            None
        };
        let order_by = if self.eat_kw("order") {
            self.expect_kw("by")?;
            let col = self.ident("a column name")?;
            let desc = self.eat_kw("desc");
            if !desc {
                self.eat_kw("asc");
            }
            Some((col, desc))
        } else {
            None
        };
        let limit = if self.eat_kw("limit") {
            let Some(Tk::Int(n)) = self.peek_tk(0) else {
                return self.fail("expected a row count");
            };
            let n = *n as usize; // the lexer only produces non-negative integers
            self.pos += 1;
            Some(n)
        } else {
            None
        };
        Ok(Stmt::Select(Select {
            items,
            table,
            filter,
            group_by,
            order_by,
            limit,
        }))
    }

    /// Binding powers (higher binds tighter): OR 1, AND 2, NOT 3, comparison/IS 4, + - 5, * / 6, unary minus 7.
    /// Returns the tree and its height. A chain such as `1+1+1+...` grows the tree inside the loop, without any
    /// recursion here, so the height is checked as well as the parser's own nesting.
    fn expr(&mut self, min_bp: u8) -> Res<(Expr, usize)> {
        if self.nesting == MAX_NESTING {
            return self.fail("expression is nested too deeply");
        }
        self.nesting += 1;
        let out = self.expr_loop(min_bp);
        self.nesting -= 1;
        out
    }

    fn expression(&mut self) -> Res<Expr> {
        Ok(self.expr(0)?.0)
    }

    /// One more node on top of a subtree of height `below`.
    fn grow(&self, below: usize) -> Res<usize> {
        if below >= MAX_HEIGHT {
            return self.fail("expression is nested too deeply");
        }
        Ok(below + 1)
    }

    fn expr_loop(&mut self, min_bp: u8) -> Res<(Expr, usize)> {
        let (mut lhs, mut height) = self.prefix(min_bp)?;
        loop {
            if self.at_kw("is") {
                if 4 < min_bp {
                    break;
                }
                self.pos += 1;
                let negated = self.eat_kw("not");
                self.expect_kw("null")?;
                height = self.grow(height)?;
                lhs = Expr::IsNull(Box::new(lhs), negated);
                continue;
            }
            let Some((op, bp)) = self.peek_tk(0).and_then(infix) else {
                break;
            };
            if bp < min_bp {
                break;
            }
            self.pos += 1;
            let (rhs, right) = self.expr(bp + 1)?; // +1 makes every operator left-associative
            height = self.grow(height.max(right))?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok((lhs, height))
    }

    fn prefix(&mut self, min_bp: u8) -> Res<(Expr, usize)> {
        let Some(tk) = self.peek_tk(0).cloned() else {
            return self.fail("expected an expression");
        };
        let e = match tk {
            Tk::Int(n) => Expr::Lit(Value::Int(n)),
            Tk::Str(s) => Expr::Lit(Value::Text(s)),
            Tk::Sym("(") => {
                self.pos += 1;
                let e = self.expr(0)?;
                return self.expect_sym(")").map(|_| e);
            }
            Tk::Sym("-") => {
                self.pos += 1;
                let (e, height) = self.expr(7)?;
                return Ok((Expr::Neg(Box::new(e)), self.grow(height)?));
            }
            Tk::Ident(w) => match w.as_str() {
                // NOT binds looser than comparisons, so it cannot start an operand of one: `a = NOT b = c`
                // would otherwise silently mean `a = NOT (b = c)`.
                "not" if min_bp <= 3 => {
                    self.pos += 1;
                    let (e, height) = self.expr(3)?;
                    return Ok((Expr::Not(Box::new(e)), self.grow(height)?));
                }
                "true" => Expr::Lit(Value::Bool(true)),
                "false" => Expr::Lit(Value::Bool(false)),
                "null" => Expr::Lit(Value::Null),
                _ => return self.ident("an expression").map(|c| (Expr::Col(c), 1)),
            },
            _ => return self.fail("expected an expression"),
        };
        self.pos += 1;
        Ok((e, 1))
    }
}

fn infix(tk: &Tk) -> Option<(BinOp, u8)> {
    Some(match tk {
        Tk::Ident(s) if s == "or" => (BinOp::Or, 1),
        Tk::Ident(s) if s == "and" => (BinOp::And, 2),
        Tk::Sym("=") => (BinOp::Eq, 4),
        Tk::Sym("<>") => (BinOp::Ne, 4),
        Tk::Sym("<") => (BinOp::Lt, 4),
        Tk::Sym("<=") => (BinOp::Le, 4),
        Tk::Sym(">") => (BinOp::Gt, 4),
        Tk::Sym(">=") => (BinOp::Ge, 4),
        Tk::Sym("+") => (BinOp::Add, 5),
        Tk::Sym("-") => (BinOp::Sub, 5),
        Tk::Sym("*") => (BinOp::Mul, 6),
        Tk::Sym("/") => (BinOp::Div, 6),
        _ => return None,
    })
}

pub(crate) fn parse(src: &str) -> Res<Stmt> {
    let mut p = Parser {
        src,
        toks: lex(src)?,
        pos: 0,
        nesting: 0,
    };
    let stmt = if p.eat_kw("create") {
        p.create()?
    } else if p.eat_kw("insert") {
        p.insert()?
    } else if p.eat_kw("select") {
        p.select()?
    } else {
        return p.fail("expected CREATE, INSERT or SELECT");
    };
    p.eat_sym(";");
    if p.pos < p.toks.len() {
        return p.fail("unexpected trailing input");
    }
    Ok(stmt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::SqlError;

    fn lit(i: i64) -> Box<Expr> {
        Box::new(Expr::Lit(Value::Int(i)))
    }

    #[test]
    fn multiplication_binds_tighter_than_addition_and_subtraction_is_left_associative() {
        let Ok(Stmt::Select(sel)) = parse("SELECT 1 + 2 * 3, 10 - 4 - 3 FROM t") else {
            panic!("a select");
        };
        let exprs: Vec<&Expr> = sel
            .items
            .iter()
            .map(|i| match i {
                Item::Expr(e, _) => e,
                _ => panic!("an expression"),
            })
            .collect();
        let mul = Expr::Bin(BinOp::Mul, lit(2), lit(3));
        assert_eq!(exprs[0], &Expr::Bin(BinOp::Add, lit(1), Box::new(mul)));
        let left = Expr::Bin(BinOp::Sub, lit(10), lit(4));
        assert_eq!(exprs[1], &Expr::Bin(BinOp::Sub, Box::new(left), lit(3)));
    }

    #[test]
    fn every_clause_of_a_select_lands_in_its_field() {
        let sql = "SELECT dept, COUNT(*) FROM emp WHERE x IS NOT NULL GROUP BY dept ORDER BY dept DESC LIMIT 2";
        let Ok(Stmt::Select(sel)) = parse(sql) else {
            panic!("a select");
        };
        assert_eq!(sel.table, "emp");
        assert_eq!(
            sel.filter,
            Some(Expr::IsNull(Box::new(Expr::Col("x".into())), true))
        );
        assert_eq!(sel.group_by.as_deref(), Some("dept"));
        assert_eq!(sel.order_by, Some(("dept".into(), true)));
        assert_eq!(sel.limit, Some(2));
        assert!(
            matches!(&sel.items[1], Item::Agg { f: AggFn::Count, col: None, name } if name == "count(*)")
        );
    }

    #[test]
    fn a_reserved_word_is_not_a_column_name() {
        assert!(matches!(
            parse("SELECT from FROM t"),
            Err(SqlError::Parse { .. })
        ));
        assert!(matches!(
            parse("CREATE TABLE t (a INT, b BLOB)"),
            Err(SqlError::Parse { .. })
        ));
    }
}
