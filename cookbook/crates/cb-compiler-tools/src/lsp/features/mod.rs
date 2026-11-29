//! Request handlers that answer from one [`Snapshot`]: hover, navigation, rename,
//! outline, signature help, code actions, inlay hints and folding.
//!
//! This file holds the helpers the handlers share, which `completion.rs` and `nav.rs` use
//! too: `walk` over the syntax tree, `word_at`, and the signatures of definitions and
//! built-ins.

use super::snapshot::Snapshot;
use crate::analysis::sema::{Builtin, DefInfo, DefKind};
use crate::analysis::source::Span;
use crate::analysis::syntax::ast::*;

// Reading order: this file (shared helpers), hover, rename, outline, assist.
mod assist; // signature help, code actions, inlay hints
mod hover; // hover, definition, references
mod outline; // document symbols, folding ranges
mod rename; // prepareRename and rename, with the safety checks

pub use assist::{code_actions, inlay_hints, signature_help};
pub use hover::{definition, hover, references};
pub use outline::{document_symbols, folding_ranges};
pub use rename::{prepare_rename, rename};

pub(super) fn walk<'a>(n: Node<'a>, f: &mut impl FnMut(Node<'a>)) {
    f(n);
    for c in n.children() {
        walk(c, f);
    }
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// The identifier-shaped word touching `offset` (works even where the parser gave no node).
pub(super) fn word_at(text: &str, offset: usize) -> Option<(Span, &str)> {
    let mut o = offset.min(text.len());
    while !text.is_char_boundary(o) {
        o -= 1;
    }
    let start = text[..o]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_ident_char(*c))
        .last()
        .map(|(i, _)| i)
        .unwrap_or(o);
    let end = o + text[o..]
        .char_indices()
        .find(|(_, c)| !is_ident_char(*c))
        .map(|(i, _)| i)
        .unwrap_or(text.len() - o);
    (start < end).then(|| (Span::new(start, end), &text[start..end]))
}

/// (signature, one-line summary) of every built-in, also used for completion and signature help.
pub(super) fn builtin_info(
    name: &str,
) -> Option<(&'static str, &'static [&'static str], &'static str)> {
    Some(match name {
        "print" => (
            "print(x) -> ()",
            &["x"],
            "Prints an `int`, `bool`, `str` or `()` without a newline.",
        ),
        "println" => (
            "println(x) -> ()",
            &["x"],
            "Prints a value followed by a newline; `println()` prints just the newline.",
        ),
        "assert" => (
            "assert(cond: bool, msg: str) -> ()",
            &["cond: bool", "msg: str"],
            "Traps when `cond` is false.",
        ),
        "panic" => (
            "panic(msg: str) -> !",
            &["msg: str"],
            "Stops the program with a message.",
        ),
        "to_str" => (
            "to_str(x) -> str",
            &["x"],
            "Converts an `int`, `bool` or `str` to `str`.",
        ),
        "len" => (
            "len(x) -> int",
            &["x"],
            "The length of an array, or the byte length of a string.",
        ),
        "push" => (
            "push(xs: [T], v: T) -> ()",
            &["xs: [T]", "v: T"],
            "Appends to an array (the array must be `mut`).",
        ),
        "pop" => (
            "pop(xs: [T]) -> T",
            &["xs: [T]"],
            "Removes and returns the last element; traps when empty.",
        ),
        "chars" => (
            "chars(s: str) -> [str]",
            &["s: str"],
            "Splits a string into one string per Unicode scalar.",
        ),
        _ => return None,
    })
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A one-line declaration for hover, assembled from the source text and the def's type.
pub(super) fn signature(s: &Snapshot, d: &DefInfo) -> String {
    let full = d.full_span.slice(&s.src);
    let ty = d.ty.as_ref().map(|t| t.to_string()).unwrap_or_default();
    match d.kind {
        DefKind::Fn => collapse(full.split('{').next().unwrap_or(full)),
        DefKind::Struct | DefKind::Enum => {
            let one = collapse(full);
            if one.chars().count() <= 160 {
                one
            } else {
                format!(
                    "{} {{ ... }}",
                    collapse(full.split('{').next().unwrap_or(full))
                )
            }
        }
        DefKind::Const => collapse(full.split('=').next().unwrap_or(full)),
        DefKind::Local => format!(
            "let {}{}: {ty}",
            if d.mutable { "mut " } else { "" },
            d.name
        ),
        DefKind::Param => format!(
            "(parameter) {}{}: {ty}",
            if d.mutable { "mut " } else { "" },
            d.name
        ),
        DefKind::Field => format!("(field) {}: {ty}", d.name),
        DefKind::Variant => {
            let owner = d
                .parent
                .map(|p| s.an.index.def(p).name.clone())
                .unwrap_or_default();
            format!("{owner}::{}", collapse(full))
        }
        DefKind::TypeParam => format!("type parameter {}", d.name),
    }
}

/// Builtin names for completion.
pub(super) fn builtin_names() -> Vec<&'static str> {
    Builtin::ALL.iter().map(|b| b.name()).collect()
}

#[cfg(test)]
mod tests {
    use super::word_at;

    #[test]
    fn word_at_finds_the_identifier_touching_the_offset() {
        let text = "let foo_1 = bar;";
        // Inside, at the start and just after the end of `foo_1`.
        for off in [4, 6, 9] {
            assert_eq!(
                word_at(text, off).map(|(_, w)| w),
                Some("foo_1"),
                "offset {off}"
            );
        }
        assert_eq!(
            word_at(text, 10),
            None,
            "between `foo_1 ` and `=` there is no word"
        );
        // Offsets inside a multi-byte character snap back to a boundary.
        assert_eq!(word_at("é", 1).map(|(_, w)| w), Some("é"));
    }
}
