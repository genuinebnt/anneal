# Chapter `compilers_runtimes`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`dataflow_analysis_framework`](../../examples/compilers_runtimes/dataflow_analysis_framework.rs) | intermediate | a generic monotone dataflow framework (lattice + transfer + worklist) with six classic analyses. |
| 2 | [`lambda_calculus_toolkit`](../../examples/compilers_runtimes/lambda_calculus_toolkit.rs) | intermediate | untyped lambda calculus toolkit: substitution, de Bruijn, reduction strategies, Church/Scott encodings, SKI. |
| 3 | [`loop_optimizations`](../../crates/cb-loop-optimizations/) | intermediate | loop optimisations on a CFG IR: natural loops, LICM, strength reduction, unrolling, bounds-check hoisting, plus dependence-driven interchange / fusion / fission. |
| 4 | [`pattern_match_compilation_decision_trees`](../../examples/compilers_runtimes/pattern_match_compilation_decision_trees.rs) | intermediate | compiling pattern matching: decision trees, backtracking automata, sharing, exhaustiveness and redundancy. |
| 5 | [`abstract_interpretation_intervals`](../../crates/cb-abstract-interpretation-intervals/) | advanced | abstract interpretation: interval, sign, parity and reduced-product domains, widening/narrowing, difference bounds. |
| 6 | [`algebraic_effects_handlers`](../../crates/cb-algebraic-effects-handlers/) | advanced | algebraic effects and handlers, three ways: CPS with delimited continuations, a free monad, and a stack machine. |
| 7 | [`alias_analysis_points_to`](../../examples/compilers_runtimes/alias_analysis_points_to.rs) | advanced | pointer / alias analysis: Andersen (inclusion), Steensgaard (unification), field, flow and context sensitivity. |
| 8 | [`cps_closure_conversion_lambda_lifting`](../../crates/cb-cps-closure-conversion-lambda-lifting/) | advanced | ANF, CPS (Plotkin and one-pass), defunctionalisation, closure conversion, lambda lifting and trampolines. |
| 9 | [`dependent_types_nbe`](../../examples/compilers_runtimes/dependent_types_nbe.rs) | advanced | a tiny dependent type theory: normalisation by evaluation, bidirectional elaboration with holes, proofs by induction. |
| 10 | [`egraph_equality_saturation`](../../crates/cb-egraph-equality-saturation/) | advanced | e-graphs and equality saturation (egg): hash-consed e-nodes, congruence closure with deferred rebuilding, e-matching, rewrite rules, a backoff scheduler, constant folding as an analysis, and cost-based extraction. |
| 11 | [`hindley_milner_inference`](../../examples/compilers_runtimes/hindley_milner_inference.rs) | advanced | Hindley-Milner type inference with let-polymorphism, level-based generalisation and source-span errors. |
| 12 | [`parser_generators_lr_peg_earley`](../../crates/cb-parser-generators-lr-peg-earley/) | advanced | three general parsing techniques on the same grammars: packrat PEG, SLR(1) LR generator, Earley. |
| 13 | [`ssa_register_allocation`](../../crates/cb-ssa-register-allocation/) | advanced | a mini compiler backend: CFG, dominators, SSA, optimisation, liveness, register allocation, out-of-SSA. |
| 14 | [`symbolic_execution_smt_lite`](../../crates/cb-symbolic-execution-smt-lite/) | advanced | symbolic and concolic execution with a DPLL(T)-lite solver (boolean core + bounded linear-integer theory), state merging, bug finding and bounded proofs. |
| 15 | [`system_f_bidirectional_typing`](../../crates/cb-system-f-bidirectional-typing/) | advanced | System F, higher-rank bidirectional typing (Dunfield-Krishnaswami), record subtyping and variance. |
| 16 | [`term_rewriting_unification_logic_programming`](../../crates/cb-term-rewriting-unification-logic-programming/) | advanced | unification, term rewriting + Knuth-Bendix completion, a Prolog engine, miniKanren and Datalog. |
| 17 | [`wasm_binary_interpreter`](../../crates/cb-wasm-binary-interpreter/) | advanced | WebAssembly (MVP subset) binary decoder + validator + interpreter, with an assembler. |
