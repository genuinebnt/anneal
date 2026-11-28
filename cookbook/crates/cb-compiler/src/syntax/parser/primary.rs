//! Primary expressions: literals, names and paths, parentheses and tuples, arrays,
//! struct literals, blocks, `if`, `match`, loops and the jump keywords.
//!
//! `no_struct` is the one piece of context: in `if c { .. }` the `{` opens the body, not a
//! struct literal, until a parenthesis or bracket turns it back off.

use super::Parser;
use crate::syntax::ast::*;
use crate::syntax::token::TokenKind;

impl Parser<'_> {
    fn looks_like_struct_lit(&self) -> bool {
        *self.nth(0) == TokenKind::LBrace
            && (*self.nth(1) == TokenKind::RBrace
                || (*self.nth(1) == TokenKind::Ident && *self.nth(2) == TokenKind::Colon))
    }

    pub(super) fn primary(&mut self) -> Expr {
        let start = self.start();
        match self.kind().clone() {
            TokenKind::Int(v) => {
                self.bump();
                self.mk(start, ExprKind::Lit(Lit::Int(v)))
            }
            TokenKind::Str(s) => {
                self.bump();
                self.mk(start, ExprKind::Lit(Lit::Str(s)))
            }
            TokenKind::True | TokenKind::False => {
                let v = self.bump().kind == TokenKind::True;
                self.mk(start, ExprKind::Lit(Lit::Bool(v)))
            }
            TokenKind::Ident => {
                let path = self.parse_path();
                if !self.no_struct && self.looks_like_struct_lit() {
                    return self.struct_lit(start, path);
                }
                self.mk(start, ExprKind::Path(path))
            }
            TokenKind::LParen => self.paren(start),
            TokenKind::LBracket => {
                let open = self.bump().span;
                let saved = std::mem::replace(&mut self.no_struct, false);
                let xs = self.comma_list(open, TokenKind::RBracket, &[], |p| p.parse_expr());
                self.no_struct = saved;
                self.mk(start, ExprKind::Array(xs))
            }
            TokenKind::LBrace => {
                let b = self.parse_block();
                self.mk(start, ExprKind::Block(b))
            }
            TokenKind::If => self.parse_if(),
            TokenKind::Match => self.parse_match(),
            TokenKind::While => {
                self.bump();
                let cond = self.parse_expr_no_struct();
                let body = self.parse_block();
                self.mk(
                    start,
                    ExprKind::While {
                        cond: Box::new(cond),
                        body,
                    },
                )
            }
            TokenKind::Loop => {
                self.bump();
                let body = self.parse_block();
                self.mk(start, ExprKind::Loop(body))
            }
            TokenKind::Break => {
                self.bump();
                let v = if self.starts_expr() {
                    Some(Box::new(self.parse_expr()))
                } else {
                    None
                };
                self.mk(start, ExprKind::Break(v))
            }
            TokenKind::Continue => {
                self.bump();
                self.mk(start, ExprKind::Continue)
            }
            TokenKind::Return => {
                self.bump();
                let v = if self.starts_expr() {
                    Some(Box::new(self.parse_expr()))
                } else {
                    None
                };
                self.mk(start, ExprKind::Return(v))
            }
            _ => {
                self.unexpected("E0102", "an expression");
                self.error_expr()
            }
        }
    }

    fn starts_expr(&self) -> bool {
        use TokenKind::*;
        matches!(
            self.nth(0),
            Int(_)
                | Str(_)
                | True
                | False
                | Ident
                | LParen
                | LBracket
                | LBrace
                | If
                | Match
                | While
                | Loop
                | Break
                | Continue
                | Return
                | Minus
                | Bang
        ) && !(self.no_struct && *self.nth(0) == LBrace)
    }

    fn paren(&mut self, start: u32) -> Expr {
        let open = self.bump().span;
        let saved = std::mem::replace(&mut self.no_struct, false);
        if self.eat(&TokenKind::RParen) {
            self.no_struct = saved;
            return self.mk(start, ExprKind::Lit(Lit::Unit));
        }
        let first = self.parse_expr();
        let result = if self.at(&TokenKind::Comma) {
            let mut xs = vec![first];
            while self.eat(&TokenKind::Comma) {
                if self.at(&TokenKind::RParen) {
                    break;
                }
                let before = self.pos;
                xs.push(self.parse_expr());
                if self.pos == before {
                    break;
                }
            }
            if !self.eat(&TokenKind::RParen) {
                self.unclosed(open, &TokenKind::RParen);
            }
            self.mk(start, ExprKind::Tuple(xs))
        } else {
            if !self.eat(&TokenKind::RParen) {
                self.unclosed(open, &TokenKind::RParen);
            }
            self.mk(start, ExprKind::Paren(Box::new(first)))
        };
        self.no_struct = saved;
        result
    }

    fn struct_lit(&mut self, start: u32, path: Path) -> Expr {
        let open = self.bump().span;
        let saved = std::mem::replace(&mut self.no_struct, false);
        let fields = self.comma_list(open, TokenKind::RBrace, &[], |p| {
            let fstart = p.start();
            let name = p.expect_ident();
            p.expect(TokenKind::Colon);
            let value = p.parse_expr();
            FieldInit {
                id: p.id(),
                span: p.span_from(fstart),
                name,
                value,
            }
        });
        self.no_struct = saved;
        self.mk(start, ExprKind::Struct { path, fields })
    }

    fn parse_if(&mut self) -> Expr {
        let start = self.start();
        self.bump();
        let cond = self.parse_expr_no_struct();
        let then = self.parse_block();
        let els = if self.eat(&TokenKind::Else) {
            if self.at(&TokenKind::If) {
                if !self.enter() {
                    return self.error_expr();
                }
                let e = self.parse_if();
                self.depth -= 1;
                Some(Box::new(e))
            } else {
                let bstart = self.start();
                let b = self.parse_block();
                Some(Box::new(self.mk(bstart, ExprKind::Block(b))))
            }
        } else {
            None
        };
        self.mk(
            start,
            ExprKind::If {
                cond: Box::new(cond),
                then,
                els,
            },
        )
    }

    fn parse_match(&mut self) -> Expr {
        let start = self.start();
        self.bump();
        let scrut = self.parse_expr_no_struct();
        let mut arms = Vec::new();
        if !self.at(&TokenKind::LBrace) {
            self.unexpected("E0101", "`{`");
            return self.mk(
                start,
                ExprKind::Match {
                    scrut: Box::new(scrut),
                    arms,
                },
            );
        }
        let open = self.bump().span;
        let saved = std::mem::replace(&mut self.no_struct, false);
        loop {
            if self.eat(&TokenKind::RBrace) {
                break;
            }
            if self.at_list_stop(&TokenKind::RBrace, &[]) {
                self.unclosed(open, &TokenKind::RBrace);
                break;
            }
            let before = self.pos;
            let astart = self.start();
            let pat = self.parse_pattern();
            let guard = if self.eat(&TokenKind::If) {
                Some(self.parse_expr())
            } else {
                None
            };
            self.expect(TokenKind::FatArrow);
            let bstart = self.start();
            let body_is_block = self.at(&TokenKind::LBrace);
            let body = if body_is_block {
                let b = self.parse_block();
                self.mk(bstart, ExprKind::Block(b))
            } else {
                self.parse_expr()
            };
            arms.push(MatchArm {
                id: self.id(),
                span: self.span_from(astart),
                pat,
                guard,
                body,
            });
            if self.eat(&TokenKind::Comma) || self.at(&TokenKind::RBrace) {
                continue;
            }
            let blocky = body_is_block
                || matches!(
                    arms.last().map(|a| &a.body.kind),
                    Some(
                        ExprKind::If { .. }
                            | ExprKind::Match { .. }
                            | ExprKind::Loop(_)
                            | ExprKind::While { .. }
                    )
                );
            if !blocky && !self.at_list_stop(&TokenKind::RBrace, &[]) {
                self.unexpected("E0101", "`,` or `}`");
            }
            if self.pos == before {
                self.bump();
            }
        }
        self.no_struct = saved;
        self.mk(
            start,
            ExprKind::Match {
                scrut: Box::new(scrut),
                arms,
            },
        )
    }
}
