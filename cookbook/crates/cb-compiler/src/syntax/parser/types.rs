//! Types: names and generic paths (`int`, `Point`, `Option<int>`; sema resolves the built-in
//! names), arrays `[T]`, tuples `(A, B)`, function types `fn(A) -> B` and `!`.
//! A missing type becomes `TypeKind::Error`.

use super::Parser;
use crate::syntax::ast::*;
use crate::syntax::token::TokenKind;

impl Parser<'_> {
    pub(super) fn parse_type(&mut self) -> Type {
        if !self.enter() {
            let span = self.err_span();
            return Type {
                id: self.id(),
                span,
                kind: TypeKind::Error,
            };
        }
        let t = self.type_inner();
        self.depth -= 1;
        t
    }

    fn type_inner(&mut self) -> Type {
        let start = self.start();
        let kind = match self.kind() {
            TokenKind::Ident => {
                let name = self.expect_ident();
                let args = if self.at(&TokenKind::Lt) {
                    let open = self.bump().span;
                    self.comma_list(
                        open,
                        TokenKind::Gt,
                        &[TokenKind::LBrace, TokenKind::LParen, TokenKind::Eq],
                        |p| p.parse_type(),
                    )
                } else {
                    vec![]
                };
                TypeKind::Path { name, args }
            }
            TokenKind::LParen => {
                let open = self.bump().span;
                let mut tys = self.comma_list(open, TokenKind::RParen, &[], |p| p.parse_type());
                if tys.len() == 1 {
                    return tys.remove(0);
                }
                TypeKind::Tuple(tys)
            }
            TokenKind::LBracket => {
                self.bump();
                let inner = self.parse_type();
                self.expect(TokenKind::RBracket);
                TypeKind::Array(Box::new(inner))
            }
            TokenKind::Fn => {
                self.bump();
                let params = if self.at(&TokenKind::LParen) {
                    let open = self.bump().span;
                    self.comma_list(open, TokenKind::RParen, &[], |p| p.parse_type())
                } else {
                    self.unexpected("E0101", "`(`");
                    vec![]
                };
                let ret = if self.eat(&TokenKind::Arrow) {
                    Some(Box::new(self.parse_type()))
                } else {
                    None
                };
                TypeKind::Fn { params, ret }
            }
            TokenKind::Bang => {
                self.bump();
                TypeKind::Never
            }
            _ => {
                self.unexpected("E0103", "a type");
                let span = self.err_span();
                return Type {
                    id: self.id(),
                    span,
                    kind: TypeKind::Error,
                };
            }
        };
        Type {
            id: self.id(),
            span: self.span_from(start),
            kind,
        }
    }
}
