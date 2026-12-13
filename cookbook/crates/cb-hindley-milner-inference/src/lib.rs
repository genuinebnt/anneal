//! RECIPE 423 (compilers): Hindley-Milner type inference with let-polymorphism, level-based generalisation and source-span errors.
//! LEVEL: advanced
//! Use in: language implementations, DSL type checkers, config/query languages with inferred types, and understanding what rustc's inference does and does not do.   Run: cargo run --release -p cb-hindley-milner-inference
//!
//! THE IDEA: give every unknown a type variable, walk the term emitting equations, solve them by UNIFICATION (structural
//! matching that binds variables) and, at each `let`, GENERALISE the bound expression's type: variables that are not tied
//! to the surrounding context become `forall`-bound, so `let id = \x. x in (id 1, id true)` works while the lambda-bound
//! `(\id. (id 1, id true)) (\x. x)` does not (a lambda parameter has ONE monomorphic type). The result is the PRINCIPAL type:
//! the most general one, from which every other valid type is an instance.
//! HOW (the efficient "levels" variant of Algorithm W, as in OCaml): each type variable carries the let-nesting LEVEL at which
//! it was created. Entering a `let` right-hand side bumps the level; afterwards any variable still at a deeper level than the
//! current one cannot be reachable from the environment, so it is generalised. Unifying a variable with a type lowers the
//! levels of all variables inside that type to the variable's own level (this is what stops `\y. let f = \x. y in f` from
//! generalising y's type). The bindings live in a vector (union-find style), so no substitution is ever composed or applied.
//! OCCURS CHECK: binding `a := a -> b` would create an infinite type; that is exactly why `\x. x x` and the Y combinator are
//! rejected, and why recursion needs `let rec` (typed with the name monomorphic inside its own body) instead.
//! LANGUAGE: ints, bools, lambda, application, let, let rec, if, pairs `(a, b)`, lists `[]` / `::`, a few primitives
//! (fst snd uncons not + - * < ==). `uncons xs nil_case (\h t. cons_case)` is a total list eliminator, so well-typed programs
//! never fail at runtime (no `head []`): the soundness test below needs "well-typed programs do not go wrong" to be literally true.
//! HOW RUST DIFFERS: rustc does not generalise local bindings: `let id = |x| x; id(1); id(true)` fails because a closure is
//! monomorphic (only items, i.e. `fn`s with explicit generics, are polymorphic). Its inference is BIDIRECTIONAL and
//! order-dependent: expected types flow inward (a closure's parameter type is read off the `Fn` bound it is passed to), method
//! calls need the receiver type known at that point ("type annotations needed"), and unification variables carry pending TRAIT
//! OBLIGATIONS (`?T: Add<?U>`) solved as information arrives, with integer-literal fallback to i32. Subtyping only exists for
//! lifetimes. HM, by contrast, is complete and needs no annotations at all, at the price of no overloading or subtyping.
//! COMMON USES: ML, OCaml, Haskell (as the core of a richer system), Elm and PureScript inference; typed configuration and query
//! DSLs; type checkers for spreadsheet-like formula languages; teaching how generics are checked.
//! Read: Damas and Milner "Principal type-schemes for functional programs" (POPL 1982); Pierce "Types and Programming Languages" ch. 22 https://www.cis.upenn.edu/~bcpierce/tapl/ ;
//! https://okmij.org/ftp/ML/generalization.html (levels) and https://en.wikipedia.org/wiki/Hindley%E2%80%93Milner_type_system

// Read the modules in this order: types (what inference produces), syntax and parser (text to a tree with spans),
// infer (unification, levels, generalisation), eval (running a program, for the soundness test). Then checks, which
// proves them against each other on hand-written and generated programs.
mod eval; // the evaluator with fuel and the value-conforms-to-type test
mod infer; // unification, levels, generalisation, principal types
mod parser; // recursive descent, and printing a tree back to source
mod syntax; // the syntax tree, errors with spans, the lexer
mod types; // types, schemes, printing

pub mod checks;
