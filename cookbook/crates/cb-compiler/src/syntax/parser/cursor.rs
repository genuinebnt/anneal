//! The token cursor and the error helpers every other part of the parser uses.
//!
//! The cursor (`kind`, `nth`, `bump`, `eat`) never runs past the end: past the last token it
//! answers `Eof`. `kind` also burns one unit of fuel, so a parser bug ends the file instead of
//! looping forever.
//!
//! The error helpers keep the "one mistake, one diagnostic" promise. `suppressed` drops a second
//! error at the same token, and any error right after a token the lexer already rejected.
//! `enter` caps nesting at `MAX_DEPTH`; past it, `bail` gives up on the rest of the file.

use super::{MAX_DEPTH, Parser};
use crate::diag::{Applicability, Diagnostic, Edit, Suggestion};
use crate::source::Span;
use crate::syntax::ast::*;
use crate::syntax::token::{Token, TokenKind};

static EOF: TokenKind = TokenKind::Eof;

impl Parser<'_> {
    pub(super) fn kind(&self) -> &TokenKind {
        let f = self.fuel.get();
        if f == 0 {
            self.exhausted.set(true);
            return &EOF;
        }
        self.fuel.set(f - 1);
        &self.toks[self.pos].kind
    }
    pub(super) fn nth(&self, n: usize) -> &TokenKind {
        self.toks.get(self.pos + n).map(|t| &t.kind).unwrap_or(&EOF)
    }
    pub(super) fn at(&self, k: &TokenKind) -> bool {
        self.kind() == k
    }
    pub(super) fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    pub(super) fn start(&self) -> u32 {
        self.span().start
    }
    pub(super) fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if t.kind != TokenKind::Eof {
            self.pos += 1;
            self.prev_end = t.span.end;
        }
        t
    }
    pub(super) fn eat(&mut self, k: &TokenKind) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }
    pub(super) fn id(&mut self) -> NodeId {
        self.next_id += 1;
        NodeId(self.next_id - 1)
    }
    pub(super) fn span_from(&self, start: u32) -> Span {
        Span::new(start as usize, self.prev_end.max(start) as usize)
    }
    /// An empty span at the cursor, used for nodes that are missing from the source.
    /// Moving `prev_end` up keeps enclosing nodes' spans covering the placeholder.
    pub(super) fn err_span(&mut self) -> Span {
        let p = self.start();
        self.prev_end = self.prev_end.max(p);
        Span::point(p as usize)
    }
    fn text(&self, span: Span) -> &str {
        span.slice(self.src)
    }
    pub(super) fn found(&self) -> String {
        let t = &self.toks[self.pos];
        match &t.kind {
            TokenKind::Ident | TokenKind::Int(_) => format!("`{}`", self.text(t.span)),
            k => k.describe(),
        }
    }

    // ---------------------------------------------------------------- errors

    /// Should an error at the current token be dropped (cascade control)?
    pub(super) fn suppressed(&mut self) -> bool {
        if self.bailed || self.gap[self.pos] || self.last_err == Some(self.pos) {
            return true;
        }
        self.last_err = Some(self.pos);
        false
    }
    pub(super) fn unexpected(&mut self, code: &'static str, what: &str) {
        if self.suppressed() {
            return;
        }
        let msg = format!("expected {what}, found {}", self.found());
        let span = self.span();
        self.diags
            .push(Diagnostic::error(code, msg).primary(span, format!("expected {what}")));
    }
    pub(super) fn expect(&mut self, k: TokenKind) -> bool {
        if self.at(&k) {
            self.bump();
            return true;
        }
        self.unexpected("E0101", &k.describe());
        false
    }
    /// Like `expect(Semi)` but blames the end of the previous token and offers to insert it.
    pub(super) fn expect_semi(&mut self) {
        if self.eat(&TokenKind::Semi) {
            return;
        }
        if self.suppressed() {
            return;
        }
        let at = Span::point(self.prev_end as usize);
        let msg = format!("expected `;`, found {}", self.found());
        let mut d = Diagnostic::error("E0101", msg).primary(at, "expected `;` here");
        d.suggestions.push(Suggestion {
            message: "add a semicolon".into(),
            edits: vec![Edit {
                span: at,
                replacement: ";".into(),
            }],
            applicability: Applicability::MachineApplicable,
        });
        self.diags.push(d);
    }
    pub(super) fn expect_ident(&mut self) -> Ident {
        if *self.kind() == TokenKind::Ident {
            let t = self.bump();
            let id = self.id();
            return Ident {
                id,
                span: t.span,
                name: self.text(t.span).to_string(),
            };
        }
        self.unexpected("E0101", "identifier");
        let span = self.err_span();
        let id = self.id();
        Ident {
            id,
            span,
            name: String::new(),
        }
    }
    pub(super) fn unclosed(&mut self, open: Span, close: &TokenKind) {
        if self.suppressed() {
            return;
        }
        let o = match close {
            TokenKind::RParen => "(",
            TokenKind::RBracket => "[",
            TokenKind::Gt => "<",
            _ => "{",
        };
        let here = self.span();
        let mut d = Diagnostic::error("E0106", format!("unclosed delimiter `{o}`"))
            .primary(open, "unclosed delimiter");
        d.labels.push(crate::diag::Label {
            span: here,
            text: format!("expected {} before this", close.describe()),
            primary: false,
        });
        self.diags.push(d);
    }
    /// Give up on the rest of the file (nesting too deep): jump to EOF.
    pub(super) fn bail(&mut self, msg: &str) {
        if !self.bailed {
            let span = self.span();
            self.diags.push(
                Diagnostic::error("E0113", msg.to_string())
                    .primary(span, "gave up here")
                    .note("the rest of the file is ignored"),
            );
        }
        self.bailed = true;
        self.pos = self.toks.len() - 1;
    }
    pub(super) fn enter(&mut self) -> bool {
        if self.depth >= MAX_DEPTH {
            self.bail("this code is nested too deeply");
            return false;
        }
        self.depth += 1;
        true
    }
}
