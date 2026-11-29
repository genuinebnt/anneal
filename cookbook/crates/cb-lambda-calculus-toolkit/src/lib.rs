//! RECIPE 810 (compilers): untyped lambda calculus toolkit: substitution, de Bruijn, reduction strategies, Church/Scott encodings, SKI.
//! LEVEL: intermediate
//! Use in: understanding what every functional-language core does, writing interpreters, optimisers and proof-assistant kernels.   Run: cargo run --release -p cb-lambda-calculus-toolkit
//! COMMON USES: the semantic core of ML/Haskell/Lisp compilers (Core/ANF are typed, strict or lazy cousins), term rewriting engines,
//! proof-assistant kernels (Lean/Coq/Agda all rely on capture-free substitution or de Bruijn terms), template/macro hygiene,
//! combinator-based execution of lazy languages (the Miranda/early Haskell graph-reduction lineage) and, via the S and K
//! combinators, point-free code generation.
//! Course: Pierce, "Types and Programming Languages", ch. 5-7 (untyped lambda calculus, nameless representation).
//!
//! THE IDEA: a term is a variable, `\x. body` or an application `f a`. The only computation rule is BETA: `(\x. b) a -> b[x := a]`.
//! Everything else (numbers, booleans, data, recursion) is an ENCODING. This file builds the machinery around that one rule:
//!
//! 1. NAMED terms with CAPTURE-AVOIDING substitution (rename a binder when it would capture a free variable of the argument)
//!    and ALPHA-equivalence (equal up to consistent renaming of bound variables).
//! 2. DE BRUIJN indices: a variable is the number of binders between it and its binder, so alpha-equivalent terms are
//!    literally `==` and substitution needs `shift` instead of fresh names. The cost is that humans cannot read them.
//!    The two evaluators (named and nameless) must take exactly the same steps: tested on thousands of random terms.
//! 3. REDUCTION STRATEGIES: normal order (leftmost-outermost, reduces under lambdas; finds a normal form whenever one exists),
//!    applicative order (innermost first; may diverge on terms that have a normal form), call-by-name and call-by-value
//!    (WEAK: never reduce under a lambda, stop at a lambda value) and call-by-need (call-by-name plus memoised arguments,
//!    here a Krivine-style environment machine whose thunks are updated in place). CHURCH-ROSSER (confluence): any two
//!    reduction orders that reach a normal form reach the SAME one (up to alpha); tested with a random-redex strategy.
//! 4. ENCODINGS as library terms: Church numerals/booleans/pairs/lists, Scott numerals/lists (data = its own case analysis,
//!    predecessor is O(1) but folding needs recursion), recursion through the Y combinator (normal order) and the Z combinator
//!    (an eta-expanded Y that survives call-by-value).
//! 5. COMBINATORS: BRACKET ABSTRACTION removes variables altogether: `[x]x = I`, `[x]E = K E` if x is not free in E,
//!    `[x](E1 E2) = S [x]E1 [x]E2`. Optimised variants add B (compose) and C (flip), and eta (`[x](E x) = E`), which shrinks output.
//!    Eta is NOT a beta rule, so the eta variant is only checked observationally (Church arithmetic), not by normal-form equality.
//!    The BCKW family (B, C, K, W) and S, K, I are standard; this file uses S K I B C.
//! WHY NON-TERMINATION IS DETECTED BY FUEL: beta-equivalence of terms is undecidable (it can encode the halting problem), so every
//! evaluator here counts steps and size and gives up with `Out::Fuel`; `omega = (\x. x x)(\x. x x)` reduces to itself forever.
//! HOW RUST DIFFERS: a closure `|x| body` is a lambda whose free variables are captured by an ENVIRONMENT (the Krivine machine
//! below is exactly what a closure is), but Rust is call-by-value and its types forbid self-application, so `omega` does not
//! typecheck: `let f = |x| x(x)` fails the occurs check. `Rc<RefCell<..>>` thunks are how `lazy_static`/`OnceCell` implement need.
//! Read: Pierce "Types and Programming Languages" https://www.cis.upenn.edu/~bcpierce/tapl/ ; Barendregt "The Lambda Calculus: its Syntax
//! and Semantics" (cited by title, not fetched); Turner "Another algorithm for bracket abstraction" (JSL 1979, by title);
//! https://en.wikipedia.org/wiki/Lambda_calculus , https://en.wikipedia.org/wiki/Church%E2%80%93Rosser_theorem and
//! Krivine "A call-by-name lambda-calculus machine" (by title).
//! TRY NEXT:
//!   - [S] Break `subst`: delete the `fs.contains(y)` rename branch and rerun; which test fails first, and on what term? Print it.
//!   - [S] Add `eta_reduce` on named terms and check `to_comb(.., BC_ETA)` output is smaller than BC on 1000 random terms.
//!   - [M] Predict, then measure: how often does applicative order beat normal order in step count on `random_closed`? Tally both.
//!   - [M] Add a `Strat::Lazy` (call-by-need on named terms using a shared `Rc<RefCell<..>>` let-heap) and compare `forces` with `Counters`.
//!   - [A] PROJECT: combine with `hindley_milner_inference`: parse these terms with its typechecker, show which library terms (`omega`, `Y`) it rejects and which Church terms need System F.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: named terms and the parser (the syntax), de Bruijn terms (the nameless form), the
// generator, the reducer (strategies), the machine (by name and by need), the encodings, then the combinators.
// Then checks, which proves each layer against the others.
mod combinators; // bracket abstraction and combinator reduction
mod debruijn; // nameless terms, shift and substitution
mod encodings; // Church and Scott data, Y and Z, decoders
mod machine; // the Krivine machine, by name and by need
mod named; // named terms, capture-avoiding substitution, alpha
mod parser; // text to named terms
mod random; // the seeded generator and random closed terms
mod reduce; // the four strategies, the de Bruijn reducer, random redexes

pub mod checks;
