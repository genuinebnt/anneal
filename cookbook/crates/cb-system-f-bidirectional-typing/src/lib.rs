//! RECIPE 811 (compilers): System F, higher-rank bidirectional typing (Dunfield-Krishnaswami), record subtyping and variance.
//! LEVEL: advanced
//! Use in: type checkers for languages with generics, higher-rank types, structural records or row-like subtyping; understanding rustc's `for<'a>` bounds.   Run: cargo run --release -p cb-system-f-bidirectional-typing
//! COMMON USES: the core of GHC's RankNTypes/QuickLook-style checking (annotations only where needed), TypeScript/Flow structural
//! subtyping of object types and function parameter variance, Scala/Kotlin generics checking, language-server "what is the type of
//! this expression" engines, and soundness testing of any checker via progress + preservation.
//! Course: Dunfield and Krishnaswami, "Complete and Easy Bidirectional Typechecking for Higher-Rank Polymorphism" (ICFP 2013).
//!
//! THE IDEA: three layers in one file, each checked against a simpler oracle.
//!  A. CORE: fully annotated System F with records and SUBTYPING. `\x:A. e`, `/\a. e` (type abstraction), `e [A]` (type application).
//!     Checking is pure SYNTHESIS (bottom-up), because every binder says its type. Small-step call-by-value semantics. This part
//!     is simple enough to trust, so it is the oracle: PROGRESS (a closed well-typed term is a value or steps) and PRESERVATION
//!     (a step yields a term whose type is a subtype of the old type) are tested on thousands of terms produced by TYPE-DIRECTED
//!     GENERATION (build a term for a requested type, never guess-and-filter).
//!  B. BIDIRECTIONAL CHECKER (the paper's algorithmic system with an ORDERED CONTEXT): `\x. e` needs no annotation. Two modes:
//!     CHECK `e <= A` (the type flows in: lambdas read their parameter type off `A -> B`, `forall` is introduced by a fresh rigid
//!     variable) and SYNTHESISE `e => A` (the type flows out: variables, applications, annotations). Where the type of a lambda
//!     parameter is unknown the checker makes an EXISTENTIAL variable `^a` ("some monotype, to be decided"), and SUBTYPING
//!     (`forall a. a -> a  <:  Int -> Int` by instantiating `a := ^a` and then solving `^a := Int`) solves them. The context is an
//!     ORDERED list; a solution `^a := t` is legal only if everything `t` mentions is declared BEFORE `^a`. That one rule is what
//!     prevents a rigid variable from escaping its scope. Inference is predicative: `^a` is only ever solved with a MONOtype, so
//!     `\f. (f 1, f true)` stays rejected, while `(\f. f 1) : (forall a. a -> a) -> Int` works because the annotation supplies the
//!     polymorphic parameter type: "annotations only where needed" means exactly at higher-rank lambda parameters.
//!     Extensions beyond the paper: Int/Bool/`if`, explicit type application (arbitrary types allowed as arguments), RECORDS with
//!     width + depth subtyping, and `Top`. Record instantiation of an existential is only supported for monotypes.
//!  C. DIFFERENTIAL TEST: every random core term is ERASED to a surface term (lambda annotations dropped, annotations added only at
//!     synthesis positions: application heads, projections, record literals) and the bidirectional checker must accept it at the
//!     core type. Fully annotated terms must also synthesise a type equivalent to the oracle's.
//! SUBTYPING: width (`{a,b} <: {a}`), depth (`{a: Int} <: {a: Top}`), and functions are CONTRAVARIANT in the argument and COVARIANT in
//! the result: `(S -> T) <: (S' -> T')` iff `S' <: S` and `T <: T'`. The LISKOV test generates a value of a subtype, uses it through
//! the supertype (project every field, call every function) and asserts nothing gets stuck and the result still has the promised type.
//! FREE THEOREMS: by parametricity every closed term of type `forall a. a -> a` must be the identity; we sample random inhabitants
//! produced by the generator and check them on several instantiations. The same is done for `forall a b. a -> b -> a` (const),
//! `forall a. a -> a -> a` (one of the two arguments) and the Church-numeral type.
//! HOW RUST DIFFERS: rustc only has subtyping for LIFETIMES (`&'long T <: &'short T`), with the same variance rules (`fn(T)` is
//! contravariant, `&mut T` and `Cell<T>` are invariant, which is exactly the soundness condition for mutable fields). Higher-rank
//! types appear as `for<'a> Fn(&'a T) -> &'a U` (HRTB): rank-2 over lifetimes, and the checker needs no annotation because closure
//! parameter types are read from the expected `Fn` bound, the same "type flows inward" idea as CHECK mode.
//! Read: Dunfield and Krishnaswami, https://arxiv.org/abs/1306.6032 ; Pierce, "Types and Programming Languages", ch. 23 (System F) and 15
//! (subtyping) https://www.cis.upenn.edu/~bcpierce/tapl/ ; Wadler, "Theorems for free!" (FPCA 1989, cited by title, not fetched);
//! Pierce and Turner, "Local Type Inference" (TOPLAS 2000, by title).
//! TRY NEXT:
//!   - [S] Remove the occurs check in `Dk::sub` for `(Ex, _)`: which rejection-suite line fails, and does the checker loop or return garbage?
//!   - [S] Add a `Unit` type and `()` literal: what do `sub`, `gen_ty` and `core_ty` each need? Re-run the Liskov test.
//!   - [M] Predict, then measure: swap `sub` rule order so `forall`-left is tried before `forall`-right; do any of the 1500 differential terms stop checking?
//!   - [M] Make `If` synthesis return the join (least common supertype) of its branches in `core_ty`; update `Gen` option 4 to use different branch types.
//!   - [A] PROJECT: give `Dk` a source-span error type (see `hindley_milner_inference`) and a hover query "type at byte offset"; return types for every subterm.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: types and terms (the syntax), parser (text in and out), core (part A, the
// annotated oracle), then dk (part B, the bidirectional checker: its context, then subtyping, then the two modes).
// Then checks, which proves them against each other (part C is checks/differential.rs).
mod core; // part A: core subtyping, synthesis, small-step evaluation
mod dk; // part B: the ordered context, subtyping, check and synthesise
mod parser; // lexer and parser for terms and types
mod terms; // terms, substitution, printing
mod types; // types, substitution, equality, printing

pub mod checks;
