//! Diagnostics: a span, a message and the list of things the parser expected there. `render` prints one the way a
//! compiler does, with the source line and a caret under the span.

use std::fmt::Write as _;

use crate::MAX_DEPTH;
use crate::token::{Span, Token};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Diag {
    pub(crate) span: Span,
    pub(crate) message: String,
    pub(crate) expected: Vec<&'static str>,
}

pub(crate) const ATOM_EXPECTED: &[&str] = &["number", "identifier", "`(`", "`-`", "`!`"];
pub(crate) const TRAILING_EXPECTED: &[&str] = &["operator", "`;`", "end of input"];

pub(crate) fn unexpected(t: &Token, expected: &[&'static str]) -> Diag {
    Diag {
        span: t.span,
        message: format!("unexpected {}", t.kind.text()),
        expected: expected.to_vec(),
    }
}
pub(crate) fn too_deep(t: &Token) -> Diag {
    Diag {
        span: t.span,
        message: format!("expression nested more than {MAX_DEPTH} levels deep"),
        expected: vec![],
    }
}
pub(crate) fn chain_err(t: &Token) -> Diag {
    Diag {
        span: t.span,
        message: "comparison operators are non-associative: write `(a < b) && (b < c)` instead of chaining".into(),
        expected: vec![],
    }
}

/// Render compiler-style: `error: msg`, location, the source line and a caret line under the span.
pub(crate) fn render(src: &str, d: &Diag) -> String {
    let ls = src[..d.span.start].rfind('\n').map_or(0, |i| i + 1);
    let le = src[d.span.start..]
        .find('\n')
        .map_or(src.len(), |i| d.span.start + i);
    let line_no = src[..d.span.start].matches('\n').count() + 1;
    let col = src[ls..d.span.start].chars().count() + 1; // columns count chars, spans count bytes
    let width = src[d.span.start..d.span.end.min(le)].chars().count().max(1);
    let gutter = line_no.to_string();
    let pad = " ".repeat(gutter.len());
    let mut s = format!(
        "error: {}\n{pad}--> {line_no}:{col}\n{pad} |\n{gutter} | {}\n{pad} | ",
        d.message,
        &src[ls..le]
    );
    s += &" ".repeat(col - 1);
    s += &"^".repeat(width);
    if !d.expected.is_empty() {
        let _ = write!(s, " expected {}", d.expected.join(", "));
    }
    s
}
