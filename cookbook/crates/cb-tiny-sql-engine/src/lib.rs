//! CAPSTONE 02 (database): a tiny in-memory SQL engine: lex -> Pratt parse -> AST -> bind/plan -> volcano executor.
//! LEVEL: capstone
//! Use in: embedded query layers, admin consoles, test doubles for a database, learning how SQL engines are shaped.   Run: cargo run --release -p cb-tiny-sql-engine
//!
//! WHAT: CREATE TABLE / INSERT / SELECT (WHERE, GROUP BY with COUNT/SUM/MIN/MAX, ORDER BY, LIMIT) over typed INT/TEXT/BOOL columns.
//! WHY: every database is this pipeline at a different scale; seeing it in one file of about 1200 lines (tests not counted) makes DataFusion or SQLite readable.
//! HOW (each stage is a plain function you can test alone):
//!   lex      bytes -> tokens carrying byte spans         parse   tokens -> AST (recursive descent + Pratt for expressions)
//!   bind     AST expr -> `Bound` expr (column names become indices, static type check, so type errors surface BEFORE any row is read)
//!   plan     Select -> a tree of operators:  Scan -> Filter -> Sort -> Limit -> Project   (or ... Filter -> Aggregate -> Sort -> Limit)
//!   execute  volcano model: every operator implements `next() -> Result<Option<Row>>` and pulls from its child, so LIMIT stops the scan early.
//! NULL SEMANTICS (three-valued logic): any comparison or arithmetic with NULL is NULL; `NULL AND false` = false, `NULL AND true` = NULL,
//!   `NULL OR true` = true, `NULL OR false` = NULL, `NOT NULL` = NULL; WHERE keeps a row only when the predicate is exactly TRUE.
//!   NULLs sort first in ASC order (last in DESC); aggregates ignore NULLs; SUM/MIN/MAX of nothing is NULL, COUNT of nothing is 0.
//! ERRORS are values: parse errors carry a span and render compiler-style with a caret line; type, catalog and runtime
//!   (division by zero, overflow) errors are `SqlError` variants. Nothing in the engine panics on user input.
//! LIMITS: an expression tree may be 100 nodes tall (nesting is bounded too). AND and OR evaluate both sides, so
//!   `false AND 1 / 0 = 1` is a runtime error. ORDER BY takes one column name (no expressions, no aliases), so a result
//!   cannot be ordered by `count(*)`. The smallest INT cannot be written as a literal. SUM fails if the running total
//!   overflows, even if the final total would fit. Everything lives in memory and nothing bounds a table's size.
//! VERIFICATION: hand-checked results on a small table, then seeded random tables/predicates compared with an independent
//!   brute-force Rust oracle (sortedness, LIMIT = min(n, rows), WHERE = closure filter, GROUP BY = BTreeMap fold).
//! COMMON USES: query layers over in-memory data (DataFusion, DuckDB-style engines), SQLite-like embedded stores, log/CSV query tools,
//!   admin-console filters, rule engines, test doubles for databases; patterns: Pratt parsing, volcano iterators, bind-then-execute, differential testing.
//! Read: https://github.com/apache/datafusion and https://15445.courses.cs.cmu.edu/ and https://craftinginterpreters.com/

// Read the modules in pipeline order: value (values, types and errors), lexer, ast and parser (text to a tree), bind
// (names to indices, static types, three-valued logic), operators (the volcano iterators), planner (a query to a tree of
// operators) and database, which runs a statement from start to end.
mod ast; // the syntax tree: expressions, select items, statements
mod bind; // name resolution, static typing, evaluation with NULLs
mod corpus; // random tables and predicates for the property tests
mod database; // the catalog, execute, and printing a result
mod lexer; // bytes to tokens with spans
mod operators; // Scan, Filter, Sort, Limit, Project, Aggregate
mod parser; // recursive descent + Pratt, with nesting limits
mod planner; // a Select to a tree of operators
mod value; // values, types, errors and the caret rendering

pub mod checks;

pub use database::{Database, Output, render_table};
pub use value::{Row, Span, SqlError, Value, render_error};
