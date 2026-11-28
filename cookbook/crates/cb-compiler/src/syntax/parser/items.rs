//! Items (`fn`, `struct`, `enum`, `const`) and the comma-separated list helper they share.
//!
//! An item that cannot start is skipped up to the next item keyword, so one bad item never hides
//! the next one. `comma_list` is the single loop behind parameters, fields, variants, arguments
//! and generics: it stops at the closing delimiter, or reports it unclosed at a safe stop token.

use super::Parser;
use crate::diag::Diagnostic;
use crate::source::Span;
use crate::syntax::ast::*;
use crate::syntax::token::TokenKind;

impl Parser<'_> {
    pub(super) fn is_item_start(&self) -> bool {
        match self.nth(0) {
            TokenKind::Fn => *self.nth(1) == TokenKind::Ident,
            TokenKind::Struct | TokenKind::Enum | TokenKind::Const => true,
            _ => false,
        }
    }

    pub(super) fn parse_module(&mut self) -> Module {
        let mut items = Vec::new();
        while !self.at(&TokenKind::Eof) {
            let before = self.pos;
            items.push(self.parse_item());
            if self.pos == before {
                self.bump();
            }
        }
        let end = self.src.len();
        Module {
            items,
            span: Span::new(0, end),
            node_count: self.next_id,
        }
    }

    fn parse_item(&mut self) -> Item {
        let start = self.start();
        let kind = match self.kind() {
            TokenKind::Fn => ItemKind::Fn(self.parse_fn()),
            TokenKind::Struct => ItemKind::Struct(self.parse_struct()),
            TokenKind::Enum => ItemKind::Enum(self.parse_enum()),
            TokenKind::Const => ItemKind::Const(self.parse_const()),
            _ => {
                self.item_error();
                ItemKind::Error
            }
        };
        let span = self.span_from(start);
        Item {
            id: self.id(),
            span,
            kind,
        }
    }

    fn item_error(&mut self) {
        match self.kind() {
            TokenKind::RBrace | TokenKind::RParen | TokenKind::RBracket => {
                if !self.suppressed() {
                    let span = self.span();
                    self.diags.push(
                        Diagnostic::error(
                            "E0112",
                            format!("unexpected closing delimiter {}", self.found()),
                        )
                        .primary(span, "no matching opening delimiter"),
                    );
                }
            }
            _ => self.unexpected("E0105", "an item (`fn`, `struct`, `enum` or `const`)"),
        }
        self.bump();
        while !self.at(&TokenKind::Eof) && !self.is_item_start() {
            self.bump();
        }
    }

    fn parse_generics(&mut self) -> Vec<Ident> {
        if !self.at(&TokenKind::Lt) {
            return vec![];
        }
        let open = self.bump().span;
        self.comma_list(
            open,
            TokenKind::Gt,
            &[TokenKind::LBrace, TokenKind::LParen, TokenKind::Eq],
            |p| p.expect_ident(),
        )
    }

    fn parse_fn(&mut self) -> FnDecl {
        self.bump();
        let name = self.expect_ident();
        let generics = self.parse_generics();
        let params = if self.at(&TokenKind::LParen) {
            let open = self.bump().span;
            self.comma_list(
                open,
                TokenKind::RParen,
                &[TokenKind::LBrace, TokenKind::Arrow],
                |p| p.parse_param(),
            )
        } else {
            self.unexpected("E0101", "`(`");
            vec![]
        };
        let ret = if self.eat(&TokenKind::Arrow) {
            Some(self.parse_type())
        } else {
            None
        };
        let body = self.parse_block();
        FnDecl {
            name,
            generics,
            params,
            ret,
            body,
        }
    }

    fn parse_param(&mut self) -> Param {
        let start = self.start();
        let mutable = self.eat(&TokenKind::Mut);
        let name = self.expect_ident();
        self.expect(TokenKind::Colon);
        let ty = self.parse_type();
        Param {
            id: self.id(),
            span: self.span_from(start),
            mutable,
            name,
            ty,
        }
    }

    fn parse_field_decl(&mut self) -> FieldDecl {
        let start = self.start();
        let name = self.expect_ident();
        self.expect(TokenKind::Colon);
        let ty = self.parse_type();
        FieldDecl {
            id: self.id(),
            span: self.span_from(start),
            name,
            ty,
        }
    }

    fn parse_struct(&mut self) -> StructDecl {
        self.bump();
        let name = self.expect_ident();
        let generics = self.parse_generics();
        let fields = if self.at(&TokenKind::LBrace) {
            let open = self.bump().span;
            self.comma_list(open, TokenKind::RBrace, &[], |p| p.parse_field_decl())
        } else {
            self.unexpected("E0101", "`{`");
            vec![]
        };
        StructDecl {
            name,
            generics,
            fields,
        }
    }

    fn parse_enum(&mut self) -> EnumDecl {
        self.bump();
        let name = self.expect_ident();
        let generics = self.parse_generics();
        let variants = if self.at(&TokenKind::LBrace) {
            let open = self.bump().span;
            self.comma_list(open, TokenKind::RBrace, &[], |p| p.parse_variant())
        } else {
            self.unexpected("E0101", "`{`");
            vec![]
        };
        EnumDecl {
            name,
            generics,
            variants,
        }
    }

    fn parse_variant(&mut self) -> Variant {
        let start = self.start();
        let name = self.expect_ident();
        let kind = if self.at(&TokenKind::LParen) {
            let open = self.bump().span;
            VariantKind::Tuple(self.comma_list(open, TokenKind::RParen, &[], |p| p.parse_type()))
        } else if self.at(&TokenKind::LBrace) {
            let open = self.bump().span;
            VariantKind::Struct(
                self.comma_list(open, TokenKind::RBrace, &[], |p| p.parse_field_decl()),
            )
        } else {
            VariantKind::Unit
        };
        Variant {
            id: self.id(),
            span: self.span_from(start),
            name,
            kind,
        }
    }

    fn parse_const(&mut self) -> ConstDecl {
        self.bump();
        let name = self.expect_ident();
        self.expect(TokenKind::Colon);
        let ty = self.parse_type();
        self.expect(TokenKind::Eq);
        let value = self.parse_expr();
        self.expect_semi();
        ConstDecl { name, ty, value }
    }

    // ---------------------------------------------------------------- lists

    pub(super) fn at_list_stop(&self, close: &TokenKind, extra: &[TokenKind]) -> bool {
        let k = self.nth(0);
        *k == TokenKind::Eof
            || *k == TokenKind::Semi
            || self.is_item_start()
            || (*close != TokenKind::RBrace && *k == TokenKind::RBrace)
            || extra.contains(k)
    }

    /// Parse `elem (, elem)* ,? close` after the opening delimiter was consumed.
    pub(super) fn comma_list<T>(
        &mut self,
        open: Span,
        close: TokenKind,
        extra_stops: &[TokenKind],
        mut elem: impl FnMut(&mut Self) -> T,
    ) -> Vec<T> {
        let mut out = Vec::new();
        loop {
            if self.at(&close) {
                self.bump();
                break;
            }
            if self.at_list_stop(&close, extra_stops) {
                self.unclosed(open, &close);
                break;
            }
            let before = self.pos;
            out.push(elem(self));
            if self.eat(&TokenKind::Comma)
                || self.at(&close)
                || self.at_list_stop(&close, extra_stops)
            {
                continue;
            }
            self.unexpected("E0101", &format!("`,` or {}", close.describe()));
            if self.pos == before {
                self.bump();
            }
        }
        out
    }
}
