//! Expressions, the Pratt way. `infix` gives each operator a left and a right binding power;
//! `expr_bp` keeps folding operators while their left power is at least `min_bp`.
//! Assignment (`=`, `+=`, ...) has the lowest power, `as` casts the highest. Unary operators
//! and postfix forms (calls, `.field`, `.0`, `[i]`, method calls) bind tighter still.
//!
//! `a < b < c` is reported (comparisons do not chain), and chains are capped at `MAX_CHAIN`.

use super::{MAX_CHAIN, Parser};
use crate::diag::{Applicability, Diagnostic, Edit, Suggestion};
use crate::source::Span;
use crate::syntax::ast::*;
use crate::syntax::token::TokenKind;

fn is_cmp(k: &TokenKind) -> bool {
    matches!(
        k,
        TokenKind::EqEq
            | TokenKind::NotEq
            | TokenKind::Lt
            | TokenKind::Le
            | TokenKind::Gt
            | TokenKind::Ge
    )
}

/// (op, left binding power, right binding power, assignment?) for infix tokens.
fn infix(k: &TokenKind) -> Option<(Option<BinOp>, u8, u8, bool)> {
    use TokenKind::*;
    Some(match k {
        Eq => (None, 1, 1, true),
        PlusEq => (Some(BinOp::Add), 1, 1, true),
        MinusEq => (Some(BinOp::Sub), 1, 1, true),
        StarEq => (Some(BinOp::Mul), 1, 1, true),
        SlashEq => (Some(BinOp::Div), 1, 1, true),
        PercentEq => (Some(BinOp::Rem), 1, 1, true),
        OrOr => (Some(BinOp::Or), 2, 3, false),
        AndAnd => (Some(BinOp::And), 4, 5, false),
        EqEq => (Some(BinOp::Eq), 6, 7, false),
        NotEq => (Some(BinOp::Ne), 6, 7, false),
        Lt => (Some(BinOp::Lt), 6, 7, false),
        Le => (Some(BinOp::Le), 6, 7, false),
        Gt => (Some(BinOp::Gt), 6, 7, false),
        Ge => (Some(BinOp::Ge), 6, 7, false),
        Plus => (Some(BinOp::Add), 8, 9, false),
        Minus => (Some(BinOp::Sub), 8, 9, false),
        Star => (Some(BinOp::Mul), 10, 11, false),
        Slash => (Some(BinOp::Div), 10, 11, false),
        Percent => (Some(BinOp::Rem), 10, 11, false),
        _ => return None,
    })
}
const AS_BP: u8 = 12;

impl Parser<'_> {
    pub(super) fn mk(&mut self, start: u32, kind: ExprKind) -> Expr {
        Expr {
            id: self.id(),
            span: self.span_from(start),
            kind,
        }
    }
    pub(super) fn error_expr(&mut self) -> Expr {
        let span = self.err_span();
        Expr {
            id: self.id(),
            span,
            kind: ExprKind::Error,
        }
    }

    pub(super) fn parse_expr(&mut self) -> Expr {
        self.expr_bp(0)
    }

    /// An expression where `Name {` must not start a struct literal (`if`, `while`, `match` heads).
    pub(super) fn parse_expr_no_struct(&mut self) -> Expr {
        let saved = std::mem::replace(&mut self.no_struct, true);
        let e = self.parse_expr();
        self.no_struct = saved;
        e
    }

    fn expr_bp(&mut self, min_bp: u8) -> Expr {
        if !self.enter() {
            return self.error_expr();
        }
        let e = self.expr_bp_inner(min_bp);
        self.depth -= 1;
        e
    }

    fn expr_bp_inner(&mut self, min_bp: u8) -> Expr {
        let start = self.start();
        let mut lhs = self.unary();
        let mut chain = 0;
        loop {
            chain += 1;
            if chain > MAX_CHAIN {
                self.bail("this operator chain is too long");
                break;
            }
            let k = self.kind().clone();
            if k == TokenKind::As {
                if AS_BP < min_bp {
                    break;
                }
                self.bump();
                let ty = self.parse_type();
                lhs = self.mk(start, ExprKind::Cast(Box::new(lhs), ty));
                continue;
            }
            let Some((op, lbp, rbp, assign)) = infix(&k) else {
                break;
            };
            if lbp < min_bp {
                break;
            }
            let op_span = self.bump().span;
            let rhs = self.expr_bp(rbp);
            if assign {
                lhs = self.mk(
                    start,
                    ExprKind::Assign {
                        op,
                        target: Box::new(lhs),
                        value: Box::new(rhs),
                    },
                );
                continue;
            }
            let op = op.unwrap_or(BinOp::Add);
            let (lstart, rend) = (lhs.span.start, rhs.span.end);
            lhs = self.mk(start, ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)));
            if op.is_comparison() && is_cmp(self.kind()) && !self.suppressed() {
                let next = self.span();
                let mut d = Diagnostic::error("E0109", "comparison operators cannot be chained")
                    .primary(next, "chained comparison")
                    .secondary(op_span, "first comparison")
                    .help("use `&&` to combine comparisons, or parenthesise explicitly");
                d.suggestions.push(Suggestion {
                    message: "parenthesise the first comparison".into(),
                    edits: vec![
                        Edit {
                            span: Span::point(lstart as usize),
                            replacement: "(".into(),
                        },
                        Edit {
                            span: Span::point(rend as usize),
                            replacement: ")".into(),
                        },
                    ],
                    applicability: Applicability::MaybeIncorrect,
                });
                self.diags.push(d);
            }
        }
        lhs
    }

    fn unary(&mut self) -> Expr {
        let start = self.start();
        let op = match self.kind() {
            TokenKind::Minus => UnOp::Neg,
            TokenKind::Bang => UnOp::Not,
            _ => return self.postfix(),
        };
        if !self.enter() {
            return self.error_expr();
        }
        self.bump();
        let inner = self.unary();
        self.depth -= 1;
        self.mk(start, ExprKind::Unary(op, Box::new(inner)))
    }

    fn call_args(&mut self) -> Vec<Expr> {
        let open = self.bump().span;
        let saved = std::mem::replace(&mut self.no_struct, false);
        let args = self.comma_list(open, TokenKind::RParen, &[], |p| p.parse_expr());
        self.no_struct = saved;
        args
    }

    fn postfix(&mut self) -> Expr {
        let start = self.start();
        let mut e = self.primary();
        let mut chain = 0;
        loop {
            chain += 1;
            if chain > MAX_CHAIN {
                self.bail("this postfix chain is too long");
                break;
            }
            match self.kind() {
                TokenKind::LParen => {
                    let args = self.call_args();
                    e = self.mk(
                        start,
                        ExprKind::Call {
                            callee: Box::new(e),
                            args,
                        },
                    );
                }
                TokenKind::LBracket => {
                    let open = self.bump().span;
                    let saved = std::mem::replace(&mut self.no_struct, false);
                    let idx = self.parse_expr();
                    self.no_struct = saved;
                    if !self.eat(&TokenKind::RBracket) {
                        self.unclosed(open, &TokenKind::RBracket);
                    }
                    e = self.mk(start, ExprKind::Index(Box::new(e), Box::new(idx)));
                }
                TokenKind::Dot => {
                    self.bump();
                    match self.kind().clone() {
                        TokenKind::Int(v) => {
                            let t = self.bump();
                            let n = u32::try_from(v).unwrap_or(u32::MAX);
                            e = self.mk(start, ExprKind::TupleField(Box::new(e), n, t.span));
                        }
                        TokenKind::Ident => {
                            let name = self.expect_ident();
                            if self.at(&TokenKind::LParen) {
                                let args = self.call_args();
                                e = self.mk(
                                    start,
                                    ExprKind::MethodCall {
                                        recv: Box::new(e),
                                        method: name,
                                        args,
                                    },
                                );
                            } else {
                                e = self.mk(start, ExprKind::Field(Box::new(e), name));
                            }
                        }
                        _ => {
                            self.unexpected("E0101", "a field name or tuple index after `.`");
                            let name = self.expect_ident();
                            e = self.mk(start, ExprKind::Field(Box::new(e), name));
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
        e
    }
}
