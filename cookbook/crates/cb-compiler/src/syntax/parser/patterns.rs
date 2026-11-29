//! Patterns for `let` and `match` arms: literals (negative numbers too), bindings (`mut x`),
//! `_`, tuples, enum variants with tuple or struct fields (`..` skips the other fields), and
//! `|` alternatives.
//!
//! `no_struct_pat` mirrors the expression rule that `if x { .. }` is not a struct literal.

use super::Parser;
use crate::syntax::ast::*;
use crate::syntax::token::TokenKind;

enum PField {
    Field(FieldPat),
    Rest,
}

impl Parser<'_> {
    pub(super) fn parse_pattern(&mut self) -> Pattern {
        if !self.enter() {
            let span = self.err_span();
            return Pattern {
                id: self.id(),
                span,
                kind: PatKind::Error,
            };
        }
        let start = self.start();
        let first = self.pattern_atom();
        let p = if self.at(&TokenKind::Pipe) {
            let mut alts = vec![first];
            while self.eat(&TokenKind::Pipe) {
                alts.push(self.pattern_atom());
            }
            Pattern {
                id: self.id(),
                span: self.span_from(start),
                kind: PatKind::Or(alts),
            }
        } else {
            first
        };
        self.depth -= 1;
        p
    }

    fn pat(&mut self, start: u32, kind: PatKind) -> Pattern {
        Pattern {
            id: self.id(),
            span: self.span_from(start),
            kind,
        }
    }

    pub(super) fn parse_path(&mut self) -> Path {
        let start = self.start();
        let mut segments = vec![self.expect_ident()];
        if self.at(&TokenKind::ColonColon) {
            self.bump();
            segments.push(self.expect_ident());
        }
        Path {
            id: self.id(),
            span: self.span_from(start),
            segments,
        }
    }

    fn pattern_atom(&mut self) -> Pattern {
        let start = self.start();
        match self.kind().clone() {
            TokenKind::Underscore => {
                self.bump();
                self.pat(start, PatKind::Wild)
            }
            TokenKind::Mut => {
                self.bump();
                let name = self.expect_ident();
                self.pat(
                    start,
                    PatKind::Binding {
                        mutable: true,
                        name,
                    },
                )
            }
            TokenKind::Int(v) => {
                self.bump();
                self.pat(start, PatKind::Lit(Lit::Int(v)))
            }
            TokenKind::Minus if matches!(self.nth(1), TokenKind::Int(_)) => {
                self.bump();
                let v = match self.bump().kind {
                    TokenKind::Int(v) => v,
                    _ => 0,
                };
                self.pat(start, PatKind::Lit(Lit::Int(v.wrapping_neg())))
            }
            TokenKind::Str(s) => {
                self.bump();
                self.pat(start, PatKind::Lit(Lit::Str(s)))
            }
            TokenKind::True | TokenKind::False => {
                let v = self.bump().kind == TokenKind::True;
                self.pat(start, PatKind::Lit(Lit::Bool(v)))
            }
            TokenKind::LParen => {
                let open = self.bump().span;
                let mut ps = self.comma_list(open, TokenKind::RParen, &[], |p| p.parse_pattern());
                if ps.is_empty() {
                    return self.pat(start, PatKind::Lit(Lit::Unit));
                }
                if ps.len() == 1
                    && !matches!(self.toks[self.pos.saturating_sub(2)].kind, TokenKind::Comma)
                {
                    return ps.remove(0);
                }
                self.pat(start, PatKind::Tuple(ps))
            }
            TokenKind::Ident => {
                if *self.nth(1) == TokenKind::ColonColon
                    || *self.nth(1) == TokenKind::LBrace && !self.no_struct_pat()
                {
                    return self.adt_pattern(start);
                }
                let name = self.expect_ident();
                if self.at(&TokenKind::LParen) {
                    // `Foo(...)` without an enum prefix: parse as an Adt pattern so sema can explain.
                    let path = Path {
                        id: self.id(),
                        span: name.span,
                        segments: vec![name],
                    };
                    return self.adt_pattern_rest(start, path);
                }
                self.pat(
                    start,
                    PatKind::Binding {
                        mutable: false,
                        name,
                    },
                )
            }
            _ => {
                self.unexpected("E0104", "a pattern");
                let span = self.err_span();
                Pattern {
                    id: self.id(),
                    span,
                    kind: PatKind::Error,
                }
            }
        }
    }

    fn no_struct_pat(&self) -> bool {
        false
    }

    fn adt_pattern(&mut self, start: u32) -> Pattern {
        let path = self.parse_path();
        self.adt_pattern_rest(start, path)
    }

    fn adt_pattern_rest(&mut self, start: u32, path: Path) -> Pattern {
        let fields = if self.at(&TokenKind::LParen) {
            let open = self.bump().span;
            PatFields::Tuple(self.comma_list(open, TokenKind::RParen, &[], |p| p.parse_pattern()))
        } else if self.at(&TokenKind::LBrace) {
            let open = self.bump().span;
            let items = self.comma_list(open, TokenKind::RBrace, &[], |p| p.parse_field_pat());
            let mut rest = false;
            let mut fields = Vec::new();
            for it in items {
                match it {
                    PField::Field(f) => fields.push(f),
                    PField::Rest => rest = true,
                }
            }
            PatFields::Struct { fields, rest }
        } else {
            PatFields::Unit
        };
        self.pat(start, PatKind::Adt { path, fields })
    }

    fn parse_field_pat(&mut self) -> PField {
        if self.eat(&TokenKind::DotDot) {
            return PField::Rest;
        }
        let start = self.start();
        let mutable = self.eat(&TokenKind::Mut);
        let name = self.expect_ident();
        let pat = if !mutable && self.eat(&TokenKind::Colon) {
            self.parse_pattern()
        } else {
            let nid = self.id();
            let alias = Ident {
                id: nid,
                span: name.span,
                name: name.name.clone(),
            };
            let pid = self.id();
            Pattern {
                id: pid,
                span: name.span,
                kind: PatKind::Binding {
                    mutable,
                    name: alias,
                },
            }
        };
        PField::Field(FieldPat {
            id: self.id(),
            span: self.span_from(start),
            name,
            pat,
        })
    }
}
