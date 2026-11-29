//! A hand-written, error-recovering parser: recursive descent for items,
//! statements, types and patterns, and Pratt (binding-power) parsing for expressions.
//!
//! Recovery rules (the contract the tests rely on):
//! * It never panics and always terminates: every loop either consumes a token
//!   or exits, nesting is capped (`MAX_DEPTH`), and a global fuel counter turns
//!   any bug into "end of file" rather than a hang.
//! * It always returns a complete tree: missing pieces become `Error` nodes
//!   whose empty span sits where the piece should have been.
//! * One mistake yields one diagnostic: errors at the same token are dropped, and
//!   errors right after a lexer error are suppressed (the lexer already spoke).
//! * Synchronisation points: `;`, `}`, item keywords, and closing delimiters.
//!
//! Further reading: <https://matklad.github.io/2023/05/21/resilient-ll-parsing-tutorial.html>.

use super::ast::*;
use super::lexer::lex;
use super::token::{Comment, Token, TokenKind};
use crate::diag::Diagnostic;
use std::cell::Cell;

// Reading order: cursor, items, types, patterns, blocks, expr, primary.
// Each file adds its own `impl Parser<'_>` block.
mod blocks; // blocks, statements, `let`, statement recovery
mod cursor; // the token cursor, fuel, error reporting and cascade control
mod expr; // Pratt loop: binding powers, unary and postfix
mod items; // fn, struct, enum, const; the comma-list helper
mod patterns; // patterns for let and match
mod primary; // literals, paths, parens, arrays, struct literals, if, match, loops
mod types; // type syntax

const MAX_DEPTH: u32 = 100;
const MAX_CHAIN: u32 = 300;

pub struct ParseResult {
    pub ast: Module,
    pub comments: Vec<Comment>,
    /// Lexer and parser diagnostics, in source order.
    pub diagnostics: Vec<Diagnostic>,
    /// True if the safety fuel ran out (indicates a parser bug; never expected).
    pub fuel_exhausted: bool,
}

/// Parse a whole file. Always succeeds in producing a [`Module`].
pub fn parse(src: &str) -> ParseResult {
    let (all, comments, mut diags) = lex(src);
    let mut toks: Vec<Token> = Vec::with_capacity(all.len());
    let mut gap: Vec<bool> = Vec::with_capacity(all.len());
    let mut pending = false;
    for t in all {
        if t.kind == TokenKind::Error {
            pending = true;
        } else {
            gap.push(pending);
            pending = false;
            toks.push(t);
        }
    }
    let fuel = toks.len() * 50 + 2000;
    let mut p = Parser {
        src,
        toks,
        gap,
        pos: 0,
        prev_end: 0,
        diags: Vec::new(),
        next_id: 0,
        depth: 0,
        no_struct: false,
        bailed: false,
        last_err: None,
        fuel: Cell::new(fuel),
        exhausted: Cell::new(false),
    };
    let ast = p.parse_module();
    diags.append(&mut p.diags);
    crate::diag::sort_and_dedup(&mut diags);
    ParseResult {
        ast,
        comments,
        diagnostics: diags,
        fuel_exhausted: p.exhausted.get(),
    }
}

struct Parser<'a> {
    src: &'a str,
    toks: Vec<Token>,
    /// `gap[i]`: a lexer error token was dropped just before token `i`.
    gap: Vec<bool>,
    pos: usize,
    prev_end: u32,
    diags: Vec<Diagnostic>,
    next_id: u32,
    depth: u32,
    no_struct: bool,
    bailed: bool,
    last_err: Option<usize>,
    fuel: Cell<usize>,
    exhausted: Cell<bool>,
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::syntax::ast::{BinOp, Expr, ExprKind, ItemKind, Lit, StmtKind};

    /// The tail expression of the first function's body.
    fn tail(src: &str) -> Expr {
        let p = parse(src);
        assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
        let ItemKind::Fn(f) = &p.ast.items[0].kind else {
            panic!("expected a function");
        };
        *f.body.tail.clone().expect("a tail expression")
    }

    /// The expression as a parenthesised string: `(1 + (2 * 3))`.
    fn show(e: &Expr) -> String {
        match &e.kind {
            ExprKind::Lit(Lit::Int(v)) => v.to_string(),
            ExprKind::Binary(op, a, b) => format!("({} {} {})", show(a), op.symbol(), show(b)),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn binding_powers_give_precedence_and_left_associativity() {
        assert_eq!(show(&tail("fn f() -> int { 1 + 2 * 3 }")), "(1 + (2 * 3))");
        assert_eq!(show(&tail("fn f() -> int { 1 - 2 - 3 }")), "((1 - 2) - 3)");
        let e = tail("fn f() -> bool { 1 < 2 || 3 == 4 && 5 >= 6 }");
        assert!(matches!(e.kind, ExprKind::Binary(BinOp::Or, ..)));
    }

    #[test]
    fn a_missing_piece_is_an_error_node_and_one_diagnostic() {
        let p = parse("fn main() { let x = ; let y = 2; }");
        assert_eq!(p.diagnostics.len(), 1, "{:?}", p.diagnostics);
        let ItemKind::Fn(f) = &p.ast.items[0].kind else {
            panic!("expected a function");
        };
        // Both statements are still in the tree; the hole is an empty `Error` expression.
        assert_eq!(f.body.stmts.len(), 2);
        let StmtKind::Let {
            init: Some(init), ..
        } = &f.body.stmts[0].kind
        else {
            panic!("expected `let x = <error>`");
        };
        assert!(matches!(init.kind, ExprKind::Error));
        assert!(init.span.is_empty());
    }

    #[test]
    fn chained_comparisons_are_reported() {
        let p = parse("fn f(a: int, b: int, c: int) -> bool { a < b < c }");
        let codes: Vec<_> = p.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, ["E0109"]);
    }

    #[test]
    fn deep_nesting_gives_up_instead_of_overflowing_the_stack() {
        let src = format!("fn main() {{ let x = {}1; }}", "(".repeat(10_000));
        let p = parse(&src);
        assert!(!p.fuel_exhausted);
        assert!(p.diagnostics.iter().any(|d| d.code == "E0113"));
        assert_eq!(p.ast.items.len(), 1, "the tree is still complete");
    }
}
