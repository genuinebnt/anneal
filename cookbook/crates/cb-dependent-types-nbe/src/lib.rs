//! RECIPE 812 (compilers): a tiny dependent type theory: normalisation by evaluation, bidirectional elaboration with holes, proofs by induction.
//! LEVEL: advanced
//! Use in: proof assistants, dependently typed languages (Agda, Lean, Idris, Coq), refinement/indexed types, and any checker that compares types up to computation.   Run: cargo run --release -p cb-dependent-types-nbe
//! COMMON USES: the kernel/elaborator split of Lean 4, Agda, Coq, Idris 2 and Arend (evaluate into a semantic domain, compare there, read back
//! only to print), type-level computation in Rust-adjacent tools (const generics are the tiny, decidable cousin: `[T; N + 1]`), proof-carrying code,
//! verified compilers such as CompCert and seL4's Isabelle proofs (the same idea, different logic), and checking SMT/proof certificates.
//! Course: Abel, Coquand and others, tutorials on normalisation by evaluation; András Kovács, "elaboration-zoo" (structure of this file).
//!
//! THE THEORY (Martin-Lof style, deliberately small): terms and types are the SAME syntax. `(x : A) -> B` is the dependent function type
//! (a Pi type: the result type may mention the argument, which is how `Vec A n` can say "n elements"). `Type : Type` keeps the rule set
//! tiny but is INCONSISTENT (Girard's paradox): fine for a teaching kernel, never for a real prover, which has a universe hierarchy
//! `Type 0 : Type 1 : ...`. Nat has zero, suc and the eliminator `natrec` (induction principle AND recursion). `Vec A n` is an indexed family with
//! `nil`, `cons`, `vecrec`. `Id A a b` is propositional equality with `refl` and the eliminator `J` (the induction principle of equality:
//! to prove something about every `p : Id A a b` it is enough to prove it for `refl`). All constants are PRIMITIVES with their types written as
//! ordinary source text and checked once; their computation rules live in one function (`reduce_elim`), so the checker has no special cases.
//! WHY NORMALISATION BY EVALUATION: type checking needs "are these two types equal up to computation?" (`Vec A (plus 2 3)` vs `Vec A 5`).
//! Substituting naively and reducing terms is slow and capture-prone. NbE instead EVALUATES a term into a semantic domain of host-language
//! values (closures for lambdas, NEUTRALS for stuck terms such as `natrec P z s n` with a variable `n`), compares values, and only
//! reads back (`quote`) to syntax when printing. Two index systems fall out naturally: terms use de Bruijn INDICES (distance to the binder: good
//! for substitution and alpha-equivalence), values use de Bruijn LEVELS (distance from the root: a variable keeps its name when it is moved under
//! more binders, which is what makes weakening free). `quote` converts levels back to indices: `index = depth - level - 1`.
//! CONVERSION (definitional equality) compares values structurally and uses the ETA rule for functions: `f` equals `\x. f x`, checked by
//! applying both sides to a fresh variable. It is symmetric and transitive because it equates normal forms; the tests check exactly that.
//! BIDIRECTIONAL ELABORATION: `infer` returns a term and its type; `check` takes the expected type, which is what lets `\x. e` omit its
//! annotation. HOLES: `_` makes a METAVARIABLE solved by unification (so `cons Nat _ 1 xs` needs no length argument, and `cong suc _ _ ih`
//! finds both sides from `ih`); `?name` is a TYPED HOLE that fails with the goal type and the context, the "what do I need here?"
//! workflow of Agda/Lean. Our metas are simple: a meta may be solved only by a term whose variables were all in scope where the meta was created
//! (checked with levels) and that does not mention the meta (occurs check); metas are never applied to arguments, so there is no higher-order
//! pattern unification (the elaboration-zoo covers that next).
//! THE EXAMPLES, all checked by the kernel here: plus, cong, sym, trans, transport (from J), vector append with the length index
//! `Vec A (plus m n)`, vmap, associativity and commutativity of plus by induction (proof terms written out), plus 20 deliberately wrong programs.
//! HOW RUST DIFFERS: Rust's const generics evaluate `N + 1` only for concrete literals; `Vec<T, N>` with N a variable and a proof that `N + M == M + N` is
//! impossible without nightly `generic_const_exprs` precisely because the compiler has no normaliser for open terms. Everything here is the
//! opposite design: types are values you can compute with.
//! Read: András Kovács, elaboration-zoo https://github.com/AndrasKovacs/elaboration-zoo ; Abel, "Normalization by Evaluation: Dependent Types
//! and Impredicativity" (habilitation thesis, by title) and the tutorial "Checking Dependent Types with Normalization by Evaluation: A Tutorial"
//! (Coquand-style, cited by title, not fetched); Löh, McBride and Swierstra, "A tutorial implementation of a dependently typed lambda calculus"
//! (Fundamenta Informaticae 2010, by title); https://en.wikipedia.org/wiki/Normalisation_by_evaluation
//! TRY NEXT:
//!   - [S] Add `Bool` with `true`, `false` and `boolrec` to `PRIM_TYPES` and `reduce_elim`; prove `not (not b) = b` by induction on `b`.
//!   - [S] Remove the occurs check in `scope_check`: what happens to the occurs-check case in `test_holes_and_scope`? Predict first.
//!   - [M] Replace `Type : Type` by a hierarchy `Type 0`, `Type 1`: change `Val::Ty`, `check_ty` and `unify`; then try to type `Type : Type` and observe the rejection.
//!   - [M] Predict, then measure: time `nbe_nf` against `nf_naive` on `plus 12 12` unrolled as `natrec`; which is faster and why (sharing in closures vs substitution)?
//!   - [A] PROJECT: pair with `hindley_milner_inference` by elaborating its `forall` types into Pi types over `Type`, so an ML program becomes a term of this kernel.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: core (terms with de Bruijn indices, the primitives, printing), nbe (values with
// levels, evaluation and read-back), parser (the surface syntax), unify (definitional equality and holes), elab
// (bidirectional checking, programs of definitions). Then checks, which runs the proofs, the wrong programs and the
// differential tests against a naive normaliser.
mod core; // terms, primitives, printing
mod elab; // check and infer, the context, programs of definitions
mod nbe; // values, eval, the computation rules, quote, the hole store
mod parser; // the surface syntax and its parser
mod unify; // definitional equality, solving holes, zonk

pub mod checks;
