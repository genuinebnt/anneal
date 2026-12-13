# cb-dbtest-execution

How to test a SQL engine when you do not know the right answer. The system under test is `cb-tiny-sql-engine`; the trusted oracle is
SQLite (bundled through `rusqlite`). Four oracles, four test files.

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-execution
UPDATE_EXPECTED=1 cargo test --release -p cb-dbtest-execution --test regress_files   # rewrite golden files, then READ the diff
```

## Reading order

| File | Oracle |
|---|---|
| `src/gen_sql.rs` | The generator: a random table with NULLs and typed random predicates, rendered for both engines. |
| `src/lib.rs` | `Cell`, the common value; `run_tiny`, `run_sqlite`; `same_bag`. |
| `tests/differential.rs` | Another engine (SQLite). Filters, grouped aggregates, `ORDER BY ... LIMIT`, arithmetic, and the pinned divergences. |
| `tests/metamorphic.rs` | The engine itself, two queries that must be related: ternary logic partitioning, NoREC, rewrites. |
| `tests/regress_files.rs`, `tests/regress/*.sql,.out` | A human-reviewed golden file, `pg_regress` style. |
| `tests/fuzz.rs` | No oracle: must not crash. Token soup, mutated queries, nesting bombs, numeric edges. |

## The oracle problem

A model test needs the right answer. For `SELECT ... WHERE (a + 3) * b > 2 OR s IS NULL` over a random table, there is no easy model: you
would be writing a second SQL engine. So query-engine testing is mostly the art of getting an oracle cheaply.

### 1. Differential testing

Run the same random query on a trusted engine. 1,600 random filters, 450 grouped aggregates, 60 `ORDER BY ... LIMIT` queries and 400
arithmetic projections agree with SQLite. Details that make it work:

- **Bags, not lists.** A query without `ORDER BY` promises no order, so compare sorted rows. For `ORDER BY a LIMIT k`, ties are unordered
  too, so the test compares only the sequence of sort keys, which also pins down where NULLs sort.
- **Typed generation.** `int_expr` and `pred` are separate generators, so both engines accept every query. A generator that makes
  type errors tests the error path, not the executor.
- **NULLs everywhere.** 15% of values are NULL, values come from a range of seven, so predicates are TRUE, FALSE and NULL in similar
  proportions and groups have several rows.
- **A list of known divergences, as tests.** SQLite divides by zero to NULL; this engine reports an error. SQLite coerces `s = 1`; this engine
  refuses it. `known_divergences_are_pinned` states each. A new difference is a failure; an old one is documentation.

### 2. Metamorphic testing (SQLancer's idea)

Two queries of one engine whose results must be related, whatever the data.

- **Ternary logic partitioning (TLP).** Every row makes a predicate `p` TRUE, FALSE or NULL, so
  `rows(all) = rows(WHERE p) + rows(WHERE NOT p) + rows(WHERE p IS NULL)` as bags. This single equation catches NULL-handling bugs,
  broken short-circuiting and wrong pushdown, with no expected output.
- **NoREC.** `SELECT COUNT(*) ... WHERE p` must equal the number of rows where `p` evaluates to TRUE when moved into a place no filter or
  index can optimize. The two paths share nothing, so an optimizer bug splits them.
- **Rewrites.** `p AND q = q AND p`, De Morgan, `NOT NOT p = p`. And one that is **false** in SQL: `p OR NOT p` is not TRUE for NULL `p`.
  `excluded_middle_is_false_in_three_valued_logic` proves it; an engine (or a human) that "simplifies" it to TRUE is wrong.

**What metamorphic tests cannot see:** a bug that preserves the relation. See the mutation table: a swapped comparison operand
is self-consistent (`a < b` and `NOT a < b` still partition the table) and only the differential and golden tests notice.

### 3. Golden files

`pg_regress` runs `sql/foo.sql`, writes `results/foo.out`, and diffs against `expected/foo.out` (from memory, UNVERIFIED in detail).
`regress.rs` does the same: the transcript holds each statement, its table or error, and a row count. `nulls.out` was read line by line
once: `NOT (salary > 70)` returns cy and ed but not di, because `NULL > 70` is NULL, and `NOT NULL` is NULL. After that review, any
change in behaviour (including a changed error message) shows up as a diff with its line number. Golden files are the cheapest test to
write and the most expensive to review carelessly: **never regenerate and commit without reading the diff.**

### 4. Fuzzing the front end

The engine's header claims nothing panics on user input. The fuzz test checks the claim with 5,000 token soups, 8,000 mutated valid
queries (delete, insert, swap, replace a byte), and resource bombs: 50,000 nested parentheses, 50,000 `NOT`s and 50,000 `+ 1`s (a
recursive parser without a depth limit dies of stack overflow here), `i64` edges, multi-byte text and an embedded NUL. All pass. Mutation-based
fuzzing beats pure noise because mutants of valid input get past the lexer into the binder and executor. For coverage-guided fuzzing with a
real fuzzer (cargo-fuzz, libFuzzer), see `cb-consistent-snapshots-sql-logic-tests`, and the Testing subject for the toolchain.

## Break it yourself (mutation results)

Each row: one line of `cb-tiny-sql-engine` changed, `cargo test --release --no-fail-fast -p cb-dbtest-execution` run.

| Change | Caught by |
|---|---|
| `false OR false` returns TRUE | golden file, three differential tests, the rewrite test. **Not** TLP. |
| Comparison operands swapped | golden file and the three differential tests. **Neither metamorphic test**: the bug is self-consistent. |
| `<>` is true only when left > right | **only** the differential tests (golden file has no `<>`). |
| `IS NULL` and `IS NOT NULL` swapped | everything: golden file, differential, TLP, excluded-middle. |
| `NOT NULL` yields TRUE | golden file, differential, TLP, excluded-middle. |
| `SUM` of no rows is 0 instead of NULL | golden file and the grouped-aggregate differential test. |

The `<>` row is the lesson: a feature with no golden-file coverage was caught only because a generator produced it. Add every operator to a
script anyway.

## Real systems, mapped (from memory, UNVERIFIED)

| Idea here | In real systems |
|---|---|
| Golden files | PostgreSQL `src/test/regress` (`sql/`, `expected/`); `make check` starts a temporary server, `make installcheck` uses a running one. |
| Scripts of statements and expected rows | sqllogictest (SQLite's, adopted by DuckDB and CockroachDB's logic tests, whose format is `statement ok` and `query III rowsort`). |
| Differential testing | SQLite's `sqllogictest` compared engines (SQLite, MySQL, PostgreSQL, SQL Server, Oracle); SQLsmith compares PostgreSQL builds. |
| TLP, NoREC | SQLancer (Rigger and Su) reported hundreds of bugs in SQLite, MySQL, PostgreSQL, CockroachDB, TiDB and others. |
| Coverage-driven fuzzing | SQLite's `fuzzcheck`, `dbsqlfuzz` and OSS-Fuzz; SQLite also reports 100% branch coverage from its own test suites (sqlite.org/testing.html). |
| Resource bombs | Every parser has a recursion limit for this reason (PostgreSQL's `max_stack_depth`, SQLite's `SQLITE_LIMIT_EXPR_DEPTH`). |

## Questions you should now be able to answer

1. Why compare query results as bags, and what does `ORDER BY ... LIMIT` let you compare?
2. State the TLP equation. Why three partitions and not two?
3. Give a bug that TLP cannot detect, and the oracle that does.
4. Why is `p OR NOT p` not a tautology in SQL?
5. What must you do before committing a regenerated golden file?
6. Why does the generator produce typed expressions?
7. What is a pinned divergence, and why write it as a test?
8. Why is mutating valid input better than random bytes for a parser fuzzer?

## What this does not do

- No joins, subqueries, windows or DDL beyond `CREATE`: the engine has none. The same oracles work unchanged on them.
- No coverage-guided fuzzer: the mutation fuzzer is blind. It found no bug here; that is evidence, not proof.
- No test of the optimizer: `cb-dbtest-optimizer` does that.
