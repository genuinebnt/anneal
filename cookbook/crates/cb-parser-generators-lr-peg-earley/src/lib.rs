//! RECIPE 424 (parsing): three general parsing techniques on the same grammars: packrat PEG, SLR(1) LR generator, Earley.
//! LEVEL: advanced
//! Use in: language front ends, config/DSL parsers, tooling that must accept ambiguous or left-recursive grammars, grammar debugging.   Run: cargo run --release -p cb-parser-generators-lr-peg-earley
//!
//! ONE GRAMMAR NOTATION, THREE ENGINES. Grammars are written `E->E+T|T;T->T*F|F;F->(E)|n` (uppercase = nonterminal, `_` = empty).
//! (a) PEG / PACKRAT: a grammar is a RECIPE, not a set of derivations: `/` is ORDERED choice (first success wins, no
//!     retry), plus greedy repetition and lookahead `&e` `!e`. Naive backtracking can be exponential; PACKRAT memoises
//!     (rule, position) -> result so each pair is computed once, giving O(n) time for O(n) memory. LEFT RECURSION
//!     (`E <- E '+' T`) re-enters the same (rule, position) forever; we detect it and show the standard rewrite
//!     `E <- T ('+' T)*`. Lookahead lets PEG recognise a^n b^n c^n, which is not even context-free.
//! (b) LR: from the grammar we compute NULLABLE/FIRST/FOLLOW, the LR(0) item-set automaton, and SLR(1) ACTION/GOTO tables
//!     (reduce on FOLLOW). Table cells holding two actions are CONFLICTS (shift/reduce, reduce/reduce) and are reported, not
//!     hidden. Yacc-style precedence/associativity resolves shift/reduce conflicts of the ambiguous `E->E+E|E*E|...`. The
//!     driver is the classic shift-reduce loop with a state stack and yields a parse tree.
//! (c) EARLEY: a chart of items `rule . dot @origin`; predictor/scanner/completer handle ANY context-free grammar (left
//!     recursive, ambiguous, nullable) in O(n^3) worst case, O(n^2) for unambiguous, O(n) for many LR grammars. Over the
//!     finished chart we count (or enumerate) parse trees, e.g. S -> S S | a has Catalan(n-1) trees for a^n.
//! WHY ALL THREE: they fail differently. PEG never reports ambiguity (the first match silently wins, so it can reject strings
//! the CFG generates, e.g. palindromes). LR gives the best speed and static ambiguity detection but rejects non-LR grammars at
//! generator time. Earley accepts everything context-free but is slower and leaves ambiguity to you.
//! COMMON USES: PEG: Python's CPython parser since 3.9, many hand-written DSL and Markdown/TOML parsers; LR: yacc/bison, most
//! language grammars in compiler courses and tools (LALR in practice); Earley: natural-language and ambiguous-grammar toolkits,
//! grammar-based fuzzers and syntax highlighters where the grammar is data supplied at runtime.
//! Read: Ford "Parsing Expression Grammars" https://bford.info/pub/lang/peg.pdf ; Aho, Lam, Sethi, Ullman "Compilers" ch. 4
//! (items, SLR); Earley "An Efficient Context-Free Parsing Algorithm" (CACM 1970);
//! https://en.wikipedia.org/wiki/Packrat_parser , https://en.wikipedia.org/wiki/Simple_LR_parser , https://en.wikipedia.org/wiki/Earley_parser

// Read grammar first: the notation, FIRST and FOLLOW, and the tree all three engines build. Then the engines in the
// header's order, (a) peg, (b) lr and (c) earley; each uses only grammar. Then checks, which runs them side by side.
mod earley; // (c) Earley: chart, tree counting, tree enumeration
mod grammar; // CFGs, NULLABLE/FIRST/FOLLOW, parse trees
mod lr; // (b) LR(0) items, SLR(1) tables, conflicts, precedence, the driver
mod peg; // (a) PEG with packrat memoisation, and the PEG grammars

pub mod checks;

pub use earley::{Chart, count_trees, earley};
pub use grammar::{Grammar, Tree};
pub use lr::{Assoc, Lr, Prec, build_slr, lr_parse};
pub use peg::{PegGrammar, PegRun, peg_anbncn, peg_arith, peg_parens, peg_run};
