//! RECIPE 854 (database): query compilation: data-centric produce/consume codegen (closures, register bytecode, Rust source) vs Volcano and vectorized
//! LEVEL: advanced
//! Use in: query engines, rule / filter / expression engines, any interpreter that evaluates the same user-defined logic over many rows.   Run: cargo run --release -p cb-query-compilation-data-centric-codegen
//!
//! `volcano_vectorized_push` (recipe 211) compares execution models on ONE hard-coded query. Here the plan is DATA (random at
//! run time), so a "compiled" engine really has to be a COMPILER: plan in, program out.
//! PRODUCE / CONSUME (Neumann, HyPer): every operator implements two things. `produce` asks the operator to start generating
//! tuples; `consume` is what its parent does with ONE tuple that is already in registers. The compiler walks the plan once:
//! a filter produces from its child and, in the consume step, wraps the parent's code in an `if`; a hash join first produces its
//! BUILD child with a consumer that inserts into a hash table (that ends a PIPELINE: a "pipeline breaker"), then produces its
//! PROBE child with a consumer that probes and runs the parent's code inside the match loop. Operator boundaries disappear from
//! the generated program: one tight loop per pipeline, and a tuple stays in registers from the scan to the next breaker.
//! There is no JIT in std, so the same walk targets THREE backends:
//!  (a) CLOSURE COMPILATION (`closure_*`): plan -> one tree of boxed closures. Decisions (which operator, which column) are made
//!      once, at compile time. What REMAINS is an indirect call per closure per tuple; `col <op> const` is fused into one
//!      closure (a "superinstruction") and the saving is measured.
//!  (b) REGISTER BYTECODE (`bytecode_*`): plan -> a flat `Vec<Insn>` with jumps, run by one `match` loop. `continue` of the
//!      innermost loop is a backward jump; AND / OR become conditional jumps.
//!  (c) RUST SOURCE (`codegen_*`): plan -> the text a native compiler would receive. It is printed and structurally checked
//!      (balanced scopes, every register declared in an enclosing scope before use, hash tables built before they are probed,
//!      one loop per scan and per probe). It is NOT compiled by this program.
//! Baselines: VOLCANO (`next()` per tuple per operator, expression tree walked per tuple) and VECTORIZED (`next_batch`, one
//! dispatch per operator / expression node per BATCH). An independent ORACLE (materialising, nested-loop join, unoptimised
//! expressions) defines the right answer.
//! EXPRESSIONS AND SQL NULL: values are `Option<i64>`, logic is three-valued. Division by zero yields NULL here (real SQL raises
//! an error, which also restricts reordering: an engine must not let a moved predicate raise an error the query would not).
//!  * CONSTANT FOLDING: evaluate constant subtrees once. Only NULL-safe identities: `x AND FALSE -> FALSE`, `x OR TRUE -> TRUE`,
//!    `x AND TRUE -> x`, `x OR FALSE -> x`, `NOT NOT x -> x`. `x * 0 -> 0` is WRONG (NULL * 0 is NULL); the unsound rule is
//!    available as an injected bug and the differential test must catch it.
//!  * PREDICATE ORDER: a WHERE clause keeps a row only if the predicate is TRUE, so every conjunct can reject on FALSE *or* NULL
//!    (a value-context AND may only short-circuit on FALSE). Conjuncts are ordered by rank = cost / (1 - selectivity), with
//!    selectivity estimated on a sample: cheap and very selective tests first.
//! COUNTING: `indirect` = calls through a vtable or boxed closure; `switch` = interpreter `match` dispatches (expression node or
//! bytecode instruction). Both are counted by a `const COUNT: bool` instantiation, so the timed runs carry no counters. They
//! measure the DESIGN, not what LLVM or the branch predictor does with it. Generated Rust has neither, by construction.
//! COMMON USES: HyPer / Umbra (data-centric compilation), PostgreSQL's LLVM JIT for expressions, Spark whole-stage codegen
//! (emits Java source, the shape of backend (c)), SQLite's VDBE (bytecode, backend (b)), closure compilation in many rule
//! engines; vectorized: DuckDB, ClickHouse, Velox.
//! Read: https://www.vldb.org/pvldb/vol4/p539-neumann.pdf (Neumann, "Efficiently Compiling Efficient Query Plans for Modern
//! Hardware") and https://www.vldb.org/pvldb/vol11/p2209-kersten.pdf (Kersten et al., compiled vs vectorized).
//!
//! TRY NEXT:
//!   - [S] Disable the `col <op> const` superinstruction and predict the change in indirect calls per tuple before running.
//!   - [S] Reverse the rank order in `order_conjuncts` and measure `predicate evaluations`; when would the two orders tie?
//!   - [M] Add column pruning: let `consume` request the slots it needs so scans load only those. Which backend gains most?
//!   - [M] Add a LEFT OUTER JOIN to all engines; in produce/consume, where does the "no match" code go in each backend?
//!   - [A] PROJECT: compile the text of backend (c) with `rustc` from a build script, load it as a `cdylib` (see the ffi recipes) and find the table size at which compile time pays off.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order: plan (the data model), runtime (what every engine shares), oracle (the right
// answer), optimizer, then the engines from slowest dispatch to none: volcano, vectorized, closures, bytecode and
// codegen. The three compiled engines walk the plan the same way (produce / consume); only what they emit differs.
mod bytecode; // engine 3b: plan -> register bytecode, one match loop
mod closures; // engine 3a: plan -> a tree of boxed closures
mod codegen; // engine 3c: plan -> Rust source text, checked for structure
mod optimizer; // NULL-safe constant folding and predicate ordering
mod oracle; // materialising, nested-loop join: the right answer
mod plan; // tables, SQL values, expressions, plans
mod runtime; // GROUP BY state and dispatch counters
mod vectorized; // engine 2: one dispatch per batch
mod volcano; // engine 1: one next() per tuple per operator

pub mod checks;
mod corpus; // the random cases and the benchmark queries

/// The join query the demo prints, compiled to Rust source text (after the optimiser).
pub fn demo_join_source() -> String {
    let (db, q) = corpus::join_query(1000);
    let o = optimizer::optimize(&q, &db, optimizer::OPT);
    codegen::codegen_rust(&o, &db)
}

/// The same plan as register bytecode: one line per instruction, and the number of registers it uses.
pub fn demo_join_bytecode() -> (Vec<String>, u32) {
    let (db, q) = corpus::join_query(1000);
    let o = optimizer::optimize(&q, &db, optimizer::OPT);
    let bc = bytecode::bc_compile(&o, &db);
    (
        bc.code.iter().map(|insn| format!("{insn:?}")).collect(),
        bc.regs,
    )
}
