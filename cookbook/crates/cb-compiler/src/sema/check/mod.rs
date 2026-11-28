//! The type checker: walks each function body once, inferring types by
//! unification (Hindley-Milner style, without let-polymorphism: only items are
//! generic), resolving local names, and producing typed HIR.
//!
//! Design notes (the "why"):
//! * `Ty::Error` absorbs everything, so one mistake never produces a second error.
//! * `Ty::Never` is *coerced* rather than unified: any expression of type `!`
//!   is accepted where a value is expected, and `join` skips `!` branches.
//! * Types are zonked and checked for leftover variables once per body, after all
//!   constraints are known; pattern analysis runs on the zonked tree.

use super::hir::*;
use super::index::SemanticIndex;
use super::types::*;
use super::unify::Infer;
use super::{CheckOptions, CheckResult};
use crate::diag::Diagnostic;
use crate::source::Span;
use crate::syntax::ast::{self, Expr, ExprKind};
use std::collections::{HashMap, HashSet};

// Reading order: driver, scopes, unification, blocks, expr, control, names, calls, places, fields.
// Each file adds its own `impl Checker<'_>` block.
mod blocks; // blocks, statements and `let`
mod calls; // calls, variant constructors, methods, built-ins
mod control; // break, if, match, unary and binary operators
mod driver; // check every body, then main, const cycles and dead code
mod expr; // check_expr: the dispatcher
mod fields; // field access and struct literals
mod names; // names, generic instantiation, enum variants as values
mod places; // assignable places and `=`
mod scopes; // scopes, locals and unused-variable warnings
mod unification; // fresh, demand, join and node builders

pub(super) struct FnSig {
    pub generics: Vec<Name>,
    pub params: Vec<Ty>,
    pub ret: Ty,
    pub ret_span: Option<Span>,
}

pub(super) struct LocalInfo {
    pub name: String,
    pub ty: Ty,
    pub mutable: bool,
    pub used: bool,
    pub mutated: bool,
    pub is_param: bool,
    pub name_span: Span,
    pub decl_span: Span,
}

pub(super) struct Scope {
    pub names: Vec<(String, DefId)>,
    pub end: u32,
}

pub(super) struct LoopCtx {
    pub is_loop: bool,
    pub break_ty: Option<Ty>,
    pub has_break: bool,
}

/// Extra context for a type mismatch message.
#[derive(Default, Clone)]
pub(super) struct Why {
    pub msg: Option<&'static str>,
    pub origin: Option<(Span, String)>,
    pub help: Option<String>,
}

impl Why {
    pub fn msg(msg: &'static str) -> Why {
        Why {
            msg: Some(msg),
            ..Why::default()
        }
    }
    pub fn origin(span: Span, text: &str) -> Why {
        Why {
            origin: Some((span, text.to_string())),
            ..Why::default()
        }
    }
}

pub(super) struct Checker<'m> {
    pub m: &'m ast::Module,
    pub opts: CheckOptions,
    pub diags: Vec<Diagnostic>,
    pub prog: Program,
    pub index: SemanticIndex,
    pub types: HashMap<String, DefId>,
    pub values: HashMap<String, DefId>,
    pub adt_generics: HashMap<DefId, Vec<Name>>,
    pub sigs: HashMap<DefId, FnSig>,
    pub item_defs: Vec<Option<DefId>>,
    pub has_item_errors: bool,
    pub cur_item: Option<DefId>,
    pub used_types: HashSet<DefId>,
    pub uses: HashMap<DefId, Vec<DefId>>,
    // per-body state
    pub infer: Infer,
    pub scopes: Vec<Scope>,
    pub locals: HashMap<DefId, LocalInfo>,
    pub loops: Vec<LoopCtx>,
    pub ret_ty: Option<Ty>,
    pub ret_origin: Option<(Span, String)>,
    pub generics: Vec<Name>,
}

pub(super) fn run(m: &ast::Module, opts: &CheckOptions) -> CheckResult {
    let mut c = Checker {
        m,
        opts: *opts,
        diags: Vec::new(),
        prog: Program::default(),
        index: SemanticIndex::default(),
        types: HashMap::new(),
        values: HashMap::new(),
        adt_generics: HashMap::new(),
        sigs: HashMap::new(),
        item_defs: Vec::new(),
        has_item_errors: false,
        cur_item: None,
        used_types: HashSet::new(),
        uses: HashMap::new(),
        infer: Infer::new(),
        scopes: Vec::new(),
        locals: HashMap::new(),
        loops: Vec::new(),
        ret_ty: None,
        ret_origin: None,
        generics: Vec::new(),
    };
    c.collect_items();
    c.lower_signatures();
    c.check_bodies();
    c.finish()
}

/// What a struct literal builds: display name, fields, generics, type and variant index.
type LitTarget = (String, Vec<FieldInfo>, Vec<Name>, DefId, Option<usize>);

fn peel(e: &Expr) -> &Expr {
    match &e.kind {
        ExprKind::Paren(inner) => peel(inner),
        _ => e,
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("{n} {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// Replace any remaining inference variables by `Error` (after reporting them).
fn erase_vars(t: &Ty) -> Ty {
    match t {
        Ty::Var(_) => Ty::Error,
        _ => t.map_children(&mut erase_vars),
    }
}

#[cfg(test)]
mod tests {
    use crate::sema::check;
    use crate::syntax::parse;

    /// The error codes the checker reports for `src` (warnings left out).
    fn errors(src: &str) -> Vec<&'static str> {
        let p = parse(src);
        assert!(
            p.diagnostics.is_empty(),
            "the test program must parse: {:?}",
            p.diagnostics
        );
        let c = check(&p.ast);
        c.diagnostics
            .iter()
            .filter(|d| d.is_error())
            .map(|d| d.code)
            .collect()
    }

    #[test]
    fn one_mistake_reports_one_error() {
        // `x` gets type `Error`, which then unifies with `int` and `bool` without a word.
        let src =
            "fn main() { let x = nope; let y: int = x + 1; let z: bool = x; println(to_str(y)); }";
        assert_eq!(errors(src), ["E0201"]);
    }

    #[test]
    fn never_is_accepted_where_a_value_is_expected() {
        let src = "fn pick(b: bool) -> int { let x: int = if b { 1 } else { return 2 }; x }\n\
                   fn main() { println(to_str(pick(true))); }";
        assert_eq!(errors(src), Vec::<&str>::new());
    }

    #[test]
    fn a_variable_left_unsolved_is_reported_once_per_body() {
        assert_eq!(errors("fn main() { let xs = []; }"), ["E0310"]);
    }

    #[test]
    fn each_bad_argument_gets_its_own_error_but_a_bad_count_one() {
        let add = "fn add(a: int, b: int) -> int { a + b }\n";
        let types = format!("{add}fn main() {{ println(to_str(add(true, \"s\"))); }}");
        assert_eq!(errors(&types), ["E0301", "E0301"]);
        let count = format!("{add}fn main() {{ println(to_str(add(1, \"s\", 3))); }}");
        assert_eq!(errors(&count), ["E0302"]);
    }
}
