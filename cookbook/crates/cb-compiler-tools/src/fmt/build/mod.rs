//! AST to [`Doc`], with comment re-attachment.
//!
//! COMMENT RULES (see docs/FORMATTER.md): the builder walks the tree strictly in
//! source order and keeps a cursor into the comment side table.
//! * LEADING: before an element (item, statement, field, arm, argument) every
//!   comment that ends before it is printed on its own line(s) above it.
//! * TRAILING: a comment starting on the same line where an element ends, and
//!   before the next element or the closing delimiter, stays on that line.
//! * DANGLING: comments left before a closing delimiter (including inside an empty
//!   block) are printed last, inside the delimiters.
//!
//! Because the cursor only moves forward and everything left over is flushed at
//! the end of the module, no comment can be lost or reordered.

use super::INDENT;
use super::doc::*;
use crate::analysis::syntax::ast::*;
use crate::analysis::syntax::{Comment, CommentKind};

// Reading order: this file (entry point, shared helpers), comments, items, expr, strings.
// The `Builder` methods are spread over comments.rs, items.rs and expr.rs.
mod comments; // lead, trail and dangling comments; the list loop
mod expr; // expressions, operators, calls, match
mod items; // items, blocks, statements, patterns
mod strings; // generics, types, paths, patterns and variants as plain text

pub fn module_doc(src: &str, m: &Module, comments: &[Comment]) -> Doc {
    let mut b = Builder {
        src,
        comments,
        cur: 0,
    };
    let items: Vec<&Item> = m.items.iter().collect();
    let force = |i: usize| {
        !(matches!(items[i].kind, ItemKind::Const(_))
            && matches!(items[i - 1].kind, ItemKind::Const(_)))
    };
    let (mut docs, last) = b.each(
        &items,
        |i| i.span,
        src.len(),
        true,
        &force,
        |b, i, _| b.item(i),
    );
    docs.extend(b.dangling(src.len(), last, true));
    if docs.is_empty() {
        return Doc::Nil;
    }
    concat(vec![join(&Doc::HardLine, docs), Doc::HardLine])
}

struct Builder<'a> {
    src: &'a str,
    comments: &'a [Comment],
    cur: usize,
}

enum Stmtish<'a> {
    Stmt(&'a Stmt),
    Tail(&'a Expr),
}

fn is_line_comment(c: &Comment) -> bool {
    c.kind != CommentKind::Block
}

fn comment_doc(c: &Comment) -> Doc {
    let t = if is_line_comment(c) {
        c.text.trim_end()
    } else {
        c.text.as_str()
    };
    text(t)
}

fn with_comma(d: Doc, last: bool, force: bool) -> Doc {
    let comma = if !last || force {
        text(",")
    } else {
        if_break(text(","), Doc::Nil)
    };
    concat(vec![d, comma])
}

fn delimited(open: &str, close: &str, docs: Vec<Doc>, soft: bool) -> Doc {
    if docs.is_empty() {
        return text(format!("{open}{close}"));
    }
    let sp = if soft { Doc::SoftLine } else { Doc::Line };
    group(concat(vec![
        text(open),
        nest(INDENT, concat(vec![sp.clone(), join(&Doc::Line, docs)])),
        sp,
        text(close),
    ]))
}

#[cfg(test)]
mod tests {
    use crate::fmt::format;

    #[test]
    fn leading_trailing_and_dangling_comments_stay_where_they_were() {
        let src = "// leading\nfn main() {   let x = 1; // trailing\n    println(to_str(x));\n    // dangling\n}\n";
        let want = "// leading\nfn main() {\n    let x = 1; // trailing\n    println(to_str(x));\n    // dangling\n}\n";
        assert_eq!(format(src).unwrap(), want);
    }

    #[test]
    fn a_short_block_stays_on_one_line_unless_it_holds_a_comment() {
        let wrap = |body: &str| format!("fn f(b: bool) -> int {{\n    {body}\n}}\n");
        let short = wrap("if b { 1 } else { 2 }");
        assert_eq!(format(&short).unwrap(), short);
        let commented = wrap("if b { /* why */ 1 } else { 2 }");
        let out = format(&commented).unwrap();
        // The commented branch opens up; the other one stays inline.
        let want = "if b {\n        /* why */\n        1\n    } else { 2 }";
        assert!(out.contains(want), "{out}");
    }
}
