//! Blocks and statements. A block is a list of statements and an optional tail expression
//! (its value).
//!
//! Recovery happens here: after a bad statement, `skip_stmt` skips to the next `;` or `}`,
//! stepping over balanced brackets, so the rest of the block is still parsed.

use super::Parser;
use crate::diag::Diagnostic;
use crate::source::Span;
use crate::syntax::ast::*;
use crate::syntax::token::TokenKind;

enum Parsed {
    Stmt(Stmt),
    Tail(Expr),
}

impl Parser<'_> {
    pub(super) fn parse_block(&mut self) -> Block {
        let start = self.start();
        if !self.at(&TokenKind::LBrace) {
            self.unexpected("E0101", "`{`");
            let span = self.err_span();
            return Block {
                id: self.id(),
                span,
                stmts: vec![],
                tail: None,
            };
        }
        if !self.enter() {
            let span = self.err_span();
            return Block {
                id: self.id(),
                span,
                stmts: vec![],
                tail: None,
            };
        }
        let open = self.bump().span;
        let saved = std::mem::replace(&mut self.no_struct, false);
        let mut stmts = Vec::new();
        let mut tail = None;
        loop {
            if self.eat(&TokenKind::RBrace) {
                break;
            }
            if self.at(&TokenKind::Eof) || self.is_item_start() {
                self.unclosed(open, &TokenKind::RBrace);
                break;
            }
            if self.eat(&TokenKind::Semi) {
                continue;
            }
            let before = self.pos;
            let s0 = self.start();
            match self.parse_stmt() {
                Parsed::Stmt(s) if self.pos != before => stmts.push(s),
                Parsed::Tail(e) if self.pos != before => {
                    tail = Some(Box::new(e));
                    // A tail must be last; anything else is reported by expect-`}`.
                    if !self.at(&TokenKind::RBrace) {
                        let e = tail.take().map(|b| *b);
                        if let Some(e) = e {
                            let id = self.id();
                            stmts.push(Stmt {
                                id,
                                span: e.span,
                                kind: StmtKind::Expr {
                                    expr: e,
                                    semi: true,
                                },
                            });
                        }
                    }
                }
                _ => {
                    // No progress: skip to a synchronisation point, remembering what we dropped.
                    self.skip_stmt();
                    let span = Span::new(s0 as usize, self.prev_end.max(s0) as usize);
                    let id = self.id();
                    stmts.push(Stmt {
                        id,
                        span,
                        kind: StmtKind::Error,
                    });
                }
            }
        }
        self.no_struct = saved;
        self.depth -= 1;
        Block {
            id: self.id(),
            span: self.span_from(start),
            stmts,
            tail,
        }
    }

    /// Skip tokens to the end of the current statement: past a `;`, or up to (not
    /// including) a `}` / item keyword / EOF. Balanced groups are skipped whole.
    fn skip_stmt(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.kind() {
                TokenKind::Eof => break,
                _ if self.is_item_start() => break,
                TokenKind::Semi if depth == 0 => {
                    self.bump();
                    break;
                }
                TokenKind::RBrace if depth == 0 => break,
                TokenKind::LBrace | TokenKind::LParen | TokenKind::LBracket => {
                    depth += 1;
                    self.bump();
                }
                TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                    depth = depth.saturating_sub(1);
                    self.bump();
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn stmt(&mut self, start: u32, kind: StmtKind) -> Stmt {
        Stmt {
            id: self.id(),
            span: self.span_from(start),
            kind,
        }
    }

    fn parse_stmt(&mut self) -> Parsed {
        let start = self.start();
        if self.at(&TokenKind::Let) {
            return Parsed::Stmt(self.parse_let(start));
        }
        let block_like = matches!(
            self.kind(),
            TokenKind::If
                | TokenKind::Match
                | TokenKind::While
                | TokenKind::Loop
                | TokenKind::LBrace
        );
        let expr = if block_like {
            self.primary()
        } else {
            self.parse_expr()
        };
        if self.at(&TokenKind::RBrace) {
            return Parsed::Tail(expr);
        }
        if self.eat(&TokenKind::Semi) {
            return Parsed::Stmt(self.stmt(start, StmtKind::Expr { expr, semi: true }));
        }
        if block_like {
            return Parsed::Stmt(self.stmt(start, StmtKind::Expr { expr, semi: false }));
        }
        self.expect_semi();
        Parsed::Stmt(self.stmt(start, StmtKind::Expr { expr, semi: true }))
    }

    fn parse_let(&mut self, start: u32) -> Stmt {
        self.bump();
        let pat = self.parse_pattern();
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type())
        } else {
            None
        };
        let init = if self.eat(&TokenKind::Eq) {
            Some(self.parse_expr())
        } else {
            if !self.suppressed() {
                let at = Span::point(self.prev_end as usize);
                self.diags.push(
                    Diagnostic::error("E0107", "`let` binding has no initialiser")
                        .primary(at, "expected `= value` here")
                        .help("every binding must be initialised, e.g. `let x = 0;`"),
                );
            }
            None
        };
        self.expect_semi();
        self.stmt(start, StmtKind::Let { pat, ty, init })
    }
}
