//! A recursive-descent parser, one function per precedence level: `if`/`let`/lambda, then `<` and `==`, then `::`
//! (right associative), then `+ -`, then `*`, then application. Binary operators become applications of the operator's
//! name, so inference treats `+` like any other function. `src` prints a tree back to fully parenthesised source.

use crate::syntax::{Expr, K, KEYWORDS, Res, Tok, err, lex};

struct Parser {
    toks: Vec<(Tok, usize, usize)>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].0
    }
    fn span(&self) -> (usize, usize) {
        (self.toks[self.pos].1, self.toks[self.pos].2)
    }
    fn prev_hi(&self) -> usize {
        self.toks[self.pos.saturating_sub(1)].2
    }
    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Tok::Sym(x) if *x == s)
    }
    fn is_kw(&self, s: &str) -> bool {
        matches!(self.peek(), Tok::Id(x) if x == s)
    }
    fn eat(&mut self, s: &str) -> bool {
        let hit = self.is_sym(s) || self.is_kw(s);
        if hit {
            self.pos += 1;
        }
        hit
    }
    fn expect(&mut self, s: &str) -> Res<()> {
        if self.eat(s) {
            Ok(())
        } else {
            let (lo, hi) = self.span();
            err(format!("parse error: expected `{s}`"), lo, hi)
        }
    }
    fn ident(&mut self) -> Res<String> {
        match self.peek().clone() {
            Tok::Id(x) if !KEYWORDS.contains(&x.as_str()) => {
                self.pos += 1;
                Ok(x)
            }
            _ => {
                let (lo, hi) = self.span();
                err("parse error: expected an identifier", lo, hi)
            }
        }
    }
    fn expr(&mut self) -> Res<Expr> {
        let lo = self.span().0;
        if self.eat("\\") {
            let mut params = vec![self.ident()?];
            while !self.is_sym(".") {
                params.push(self.ident()?);
            }
            self.expect(".")?;
            let mut body = self.expr()?;
            for p in params.into_iter().rev() {
                body = Expr {
                    lo,
                    hi: body.hi,
                    k: K::Lam(p, Box::new(body)),
                };
            }
            Ok(body)
        } else if self.eat("let") {
            let rec = self.eat("rec");
            let name = self.ident()?;
            self.expect("=")?;
            let rhs = Box::new(self.expr()?);
            self.expect("in")?;
            let body = self.expr()?;
            let hi = body.hi;
            let (name, body) = (name, Box::new(body));
            Ok(Expr {
                lo,
                hi,
                k: if rec {
                    K::LetRec(name, rhs, body)
                } else {
                    K::Let(name, rhs, body)
                },
            })
        } else if self.eat("if") {
            let c = self.expr()?;
            self.expect("then")?;
            let t = self.expr()?;
            self.expect("else")?;
            let e = self.expr()?;
            Ok(Expr {
                lo,
                hi: e.hi,
                k: K::If(Box::new(c), Box::new(t), Box::new(e)),
            })
        } else {
            self.cmp()
        }
    }
    fn binary(&mut self, op: &'static str, l: Expr, r: Expr, op_lo: usize, op_hi: usize) -> Expr {
        let f = Expr {
            lo: op_lo,
            hi: op_hi,
            k: K::Var(op.into()),
        };
        let inner = Expr {
            lo: l.lo,
            hi: op_hi,
            k: K::App(Box::new(f), Box::new(l.clone())),
        };
        Expr {
            lo: l.lo,
            hi: r.hi,
            k: K::App(Box::new(inner), Box::new(r)),
        }
    }
    fn cmp(&mut self) -> Res<Expr> {
        let l = self.cons()?;
        for op in ["<", "=="] {
            if self.is_sym(op) {
                let (lo, hi) = self.span();
                self.pos += 1;
                let r = self.cons()?;
                return Ok(self.binary(if op == "<" { "<" } else { "==" }, l, r, lo, hi));
            }
        }
        Ok(l)
    }
    fn cons(&mut self) -> Res<Expr> {
        let l = self.add()?;
        if self.is_sym("::") {
            let (lo, hi) = self.span();
            self.pos += 1;
            let r = self.cons()?; // right associative
            return Ok(self.binary("::", l, r, lo, hi));
        }
        Ok(l)
    }
    fn add(&mut self) -> Res<Expr> {
        let mut l = self.mul()?;
        loop {
            let op = if self.is_sym("+") {
                "+"
            } else if self.is_sym("-") {
                "-"
            } else {
                return Ok(l);
            };
            let (lo, hi) = self.span();
            self.pos += 1;
            let r = self.mul()?;
            l = self.binary(op, l, r, lo, hi);
        }
    }
    fn mul(&mut self) -> Res<Expr> {
        let mut l = self.app()?;
        while self.is_sym("*") {
            let (lo, hi) = self.span();
            self.pos += 1;
            let r = self.app()?;
            l = self.binary("*", l, r, lo, hi);
        }
        Ok(l)
    }
    fn starts_atom(&self) -> bool {
        match self.peek() {
            Tok::Int(_) => true,
            Tok::Id(x) => !["let", "rec", "in", "if", "then", "else"].contains(&x.as_str()),
            Tok::Sym(s) => ["(", "[]"].contains(s),
            Tok::Eof => false,
        }
    }
    fn app(&mut self) -> Res<Expr> {
        let mut f = self.atom()?;
        while self.starts_atom() {
            let a = self.atom()?;
            f = Expr {
                lo: f.lo,
                hi: a.hi,
                k: K::App(Box::new(f), Box::new(a)),
            };
        }
        Ok(f)
    }
    fn atom(&mut self) -> Res<Expr> {
        let (lo, hi) = self.span();
        let mk = |k| Expr { k, lo, hi };
        match self.peek().clone() {
            Tok::Int(n) => {
                self.pos += 1;
                Ok(mk(K::Int(n)))
            }
            Tok::Id(x) if x == "true" || x == "false" => {
                self.pos += 1;
                Ok(mk(K::Bool(x == "true")))
            }
            Tok::Id(_) => Ok(mk(K::Var(self.ident()?))),
            Tok::Sym("[]") => {
                self.pos += 1;
                Ok(mk(K::Nil))
            }
            Tok::Sym("(") => {
                self.pos += 1;
                let a = self.expr()?;
                let inner = if self.eat(",") {
                    let b = self.expr()?;
                    self.expect(")")?;
                    Expr {
                        lo,
                        hi: self.prev_hi(),
                        k: K::Pair(Box::new(a), Box::new(b)),
                    }
                } else {
                    self.expect(")")?;
                    a
                };
                Ok(inner)
            }
            _ => err("parse error: expected an expression", lo, hi.max(lo + 1)),
        }
    }
}
pub(crate) fn parse(src: &str) -> Res<Expr> {
    let mut p = Parser {
        toks: lex(src)?,
        pos: 0,
    };
    let e = p.expr()?;
    if *p.peek() != Tok::Eof {
        let (lo, hi) = p.span();
        return err("parse error: unexpected trailing input", lo, hi);
    }
    Ok(e)
}

/// Prints an AST back to source, fully parenthesised (used to feed generated terms through the real parser).
pub(crate) fn src(e: &Expr) -> String {
    match &e.k {
        K::Int(n) => n.to_string(),
        K::Bool(b) => b.to_string(),
        K::Nil => "[]".into(),
        K::Var(x) => x.clone(),
        K::Lam(x, b) => format!("(\\{x}. {})", src(b)),
        K::App(f, a) => {
            if let K::App(op, l) = &f.k
                && let K::Var(o) = &op.k
                && ["+", "-", "*", "<", "==", "::"].contains(&o.as_str())
            {
                return format!("({} {o} {})", src(l), src(a));
            }
            format!("({} {})", src(f), src(a))
        }
        K::Let(x, a, b) => format!("(let {x} = {} in {})", src(a), src(b)),
        K::LetRec(x, a, b) => format!("(let rec {x} = {} in {})", src(a), src(b)),
        K::If(c, t, f) => format!("(if {} then {} else {})", src(c), src(t), src(f)),
        K::Pair(a, b) => format!("({}, {})", src(a), src(b)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lambda_with_many_parameters_is_nested_lambdas() {
        let e = parse("\\x y. x").unwrap();
        let K::Lam(x, body) = &e.k else { panic!() };
        assert_eq!(x, "x");
        assert!(matches!(&body.k, K::Lam(y, _) if y == "y"));
    }

    #[test]
    fn cons_is_right_associative_and_binds_looser_than_plus() {
        assert_eq!(
            src(&parse("1 + 2 :: 3 :: []").unwrap()),
            "((1 + 2) :: (3 :: []))"
        );
    }

    #[test]
    fn printed_source_parses_back_to_the_same_text() {
        let text = "let rec f = \\n. if n < 1 then (n, []) else f (n - 1) in f 3";
        let once = src(&parse(text).unwrap());
        assert_eq!(src(&parse(&once).unwrap()), once);
    }

    #[test]
    fn spans_cover_the_source_of_each_node() {
        let text = "(1, true) :: []";
        let e = parse(text).unwrap();
        assert_eq!((e.lo, e.hi), (0, text.len()));
        assert!(
            parse("1 +")
                .unwrap_err()
                .msg
                .contains("expected an expression")
        );
    }
}
