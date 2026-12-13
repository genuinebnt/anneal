//! The four parsers. They share the cursor `P` (peek, eat, expect), the depth guard and the postfix loop, and each one
//! has the same signature, [`Method`]: tokens and a start position in, a tree and the position after it out.
//!
//! Each parser sits in its own file between `// SECTION-BEGIN` and `// SECTION-END` markers. The comparison table
//! counts the code lines between them.

use crate::MAX_DEPTH;
use crate::ast::Expr;
use crate::diag::{Diag, too_deep, unexpected};
use crate::token::{K, Token};

mod pratt; // (c) binding powers
mod precedence_climbing; // (b) one function and a table
mod recursive_descent; // (a) one function per rule
pub(crate) mod shunting_yard; // (d) an operator stack and RPN

pub(crate) use pratt::m_pratt;
pub(crate) use precedence_climbing::m_pc;
pub(crate) use recursive_descent::m_rd;
pub(crate) use shunting_yard::m_shunt;

pub(crate) type R = Result<Expr, Diag>;
pub(crate) type Method = fn(&[Token], usize) -> Result<(Expr, usize), Diag>;

struct P<'a> {
    t: &'a [Token],
    pos: usize,
    depth: usize,
}

impl<'a> P<'a> {
    fn new(t: &'a [Token], pos: usize) -> Self {
        P { t, pos, depth: 0 }
    }
    // These return `'a` references (not tied to &self) so a peeked token can be held while we keep mutating the parser.
    fn peek(&self) -> &'a Token {
        &self.t[self.pos.min(self.t.len() - 1)]
    }
    fn kind(&self) -> &'a K {
        &self.peek().kind
    }
    fn eat(&mut self, k: &K) -> bool {
        let hit = self.kind() == k;
        if hit {
            self.pos += 1;
        }
        hit
    }
    fn expect(&mut self, k: K, expected: &[&'static str]) -> Result<(), Diag> {
        if self.eat(&k) {
            Ok(())
        } else {
            Err(unexpected(self.peek(), expected))
        }
    }
    /// Depth guard: every recursive entry goes through here, so hostile nesting is an error, not a stack overflow.
    fn guarded(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(too_deep(self.peek()));
        }
        let r = f(self);
        self.depth -= 1;
        r
    }
    fn ident_after_dot(&mut self) -> Result<String, Diag> {
        match self.kind() {
            K::Id(s) => {
                self.pos += 1;
                Ok(s.clone())
            }
            _ => Err(unexpected(self.peek(), &["identifier"])),
        }
    }
    fn args(&mut self, sub: fn(&mut Self) -> R) -> Result<Vec<Expr>, Diag> {
        let mut v = vec![];
        if self.eat(&K::RParen) {
            return Ok(v);
        }
        loop {
            v.push(sub(self)?);
            if !self.eat(&K::Comma) {
                self.expect(K::RParen, &["`,`", "`)`"])?;
                return Ok(v);
            }
        }
    }
    /// Postfix loop shared by recursive descent and precedence climbing; `sub` parses a full sub-expression with THAT method.
    fn suffixes(&mut self, mut base: Expr, sub: fn(&mut Self) -> R) -> R {
        loop {
            match self.kind() {
                K::LParen => {
                    self.pos += 1;
                    let args = self.args(sub)?;
                    base = Expr::Call(Box::new(base), args);
                }
                K::LBracket => {
                    self.pos += 1;
                    let i = sub(self)?;
                    self.expect(K::RBracket, &["`]`"])?;
                    base = Expr::Index(Box::new(base), Box::new(i));
                }
                K::Dot => {
                    self.pos += 1;
                    base = Expr::Member(Box::new(base), self.ident_after_dot()?);
                }
                _ => return Ok(base),
            }
        }
    }
    fn leaf(&mut self) -> Option<Expr> {
        let e = match self.kind() {
            K::Num(n) => Expr::Num(*n),
            K::Id(s) => Expr::Var(s.clone()),
            _ => return None,
        };
        self.pos += 1;
        Some(e)
    }
}

pub(crate) const METHODS: [(&str, Method); 4] = [
    ("recursive descent", m_rd),
    ("precedence climbing", m_pc),
    ("pratt", m_pratt),
    ("shunting-yard", m_shunt),
];
