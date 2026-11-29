//! RECIPE 753 (database): query rewrite rules over a Query Graph Model (view merging, pushdown, join/DISTINCT elimination, outer-join simplification, unnesting) and magic sets
//! LEVEL: advanced
//! Use in: SQL planners' logical-rewrite phase, view expansion, ORM/BI query generators that emit nested SELECTs, Datalog/recursive-query engines.   Run: cargo run --release -p cb-query-rewrite-rules-magic-sets
//! COMMON USES: Starburst/DB2 "query rewrite" (QGM boxes, rule classes, the model for most later rewriters), PostgreSQL's planner (subquery pull-up, outer-join reduction, join removal, DISTINCT elimination via unique keys),
//! Apache Calcite and Spark Catalyst rule batches run to fixpoint, Datalog engines (magic-sets / demand transformation), SQL Server and Oracle view merging and subquery unnesting.
//! Course: CMU 15-799 Query Optimization (Spring 2025), lecture 03 (Starburst, query rewrites)
//!
//! WHAT: a miniature of Starburst's rewrite phase. A query is a tree of BOXES. A `Base` box is a stored table. A `Select` box owns QUANTIFIERS (range variables whose
//! type says how they feed the box: FOREACH = join, LEFT OUTER = null-supplying side, EXISTS / NOT EXISTS = subquery predicates), PREDICATES, a HEAD (output
//! expressions) and a DISTINCT flag. Every quantifier is ranged over another box, so views, derived tables and subqueries are all the same thing.
//!
//! RULES (each is `fn(&mut Select) -> bool`, true = it changed something), grouped into RULE CLASSES that the scheduler runs to a fixpoint, class by class:
//!   class 0 simplify    constant folding; CONTRADICTION detection (a=1 AND a=2, a=1 AND a>5 -> WHERE FALSE); empty-box collapse (a FALSE box drops its inputs)
//!   class 1 restructure VIEW MERGING (flatten a FOREACH over a Select box: substitute its head expressions, splice its quantifiers); EXISTS -> JOIN (valid when the
//!                       subquery matches at most one row per outer row, i.e. an equality on a key, or when the outer box is DISTINCT so duplicates vanish);
//!                       OUTER-JOIN SIMPLIFICATION (a null-rejecting WHERE predicate on the null-supplying side makes the padded rows die, so LEFT JOIN = inner join)
//!   class 2 predicates  PREDICATE TRANSITIVE CLOSURE (union-find over equalities: a=b AND b=5 => a=5, a=b AND b=c => a=c); PULL-UP (a view's `col = const` is
//!                       exported to its consumer as a derived fact so closure can use it); PUSHDOWN (a consumer predicate on one view column moves into the view)
//!   class 3 eliminate   JOIN ELIMINATION: a self-join on the key is one scan; a FOREIGN-KEY join to a parent table that nothing else reads is dropped (the FK is
//!                       NOT NULL and referentially valid, so the join neither filters nor multiplies); DISTINCT ELIMINATION when the head covers a key of every quantifier
//! SCHEDULER: sweeps the classes; inside a class repeats all rules until none fires; repeats the whole sequence until a full sweep is quiet. A TERMINATION GUARD
//! (sweep cap) turns an oscillating rule set into an error instead of a hang; a deliberately bad "flip equalities" rule demonstrates it.
//! WHY classes: simplification first exposes contradictions cheaply; merging creates the flat shape that predicate rules need; predicate rules create the
//! equalities (and the unreferenced quantifiers) that elimination needs. Rules stay local and independently testable, which is Starburst's point.
//! WHY the guards matter: pull-up and pushdown would ping-pong forever if each re-created what the other removed, so PUSHDOWN skips a predicate the view already
//! holds, and PULL-UP skips one the consumer already holds; both are monotone, so the fixpoint exists.
//! SEMANTICS: three-valued comparison (NULL = i64::MIN, any comparison with NULL is unknown and filters the row out). That is exactly why OUTER-JOIN
//! SIMPLIFICATION and FK elimination are sound only with null-rejecting predicates and NOT NULL foreign keys.
//!
//! MAGIC SETS: for recursive (and correlated/aggregate-view) queries, evaluating the whole view then filtering wastes work. The rewrite first computes the MAGIC set of
//! relevant bindings (sideways information passing): for `anc(s, Y)` with `anc(X,Y) :- edge(X,Y). anc(X,Y) :- edge(X,Z), anc(Z,Y).` the magic set is
//! `magic(s). magic(Z) :- magic(X), edge(X,Z).` and the rewritten rules are guarded by `magic(X)`, so only ancestors of reachable nodes are derived. The same trick on a
//! GROUP-BY view computes the aggregate only for the groups the outer query selects (the decorrelation form), including the COUNT-bug case of empty groups.
//!
//! VERIFICATION (asserts): 500 random databases x random query graphs (nested views, DISTINCT, left outer/exists/not exists quantifiers, contradictions) must return
//! the same row multiset before and after rewriting; every rule must fire somewhere; the scheduler must reach a fixpoint under the sweep cap and trip the guard on
//! the bad rule; magic-set answers must equal full evaluation and a BFS oracle on 500 random graphs with fewer derived facts on the sparse demo; magic group counts
//! must equal full group counts. Work (rows visited by the executor) is printed before and after; timings are machine dependent and not used.
//! Read: Extensible/Rule Based Query Rewrite Optimization in Starburst (Pirahesh, Hellerstein, Hasan, SIGMOD 1992)   Magic Sets and Other Strange Ways to Implement Logic Programs (Bancilhon, Maier, Sagiv, Ullman, PODS 1986)
//!       Magic is Relevant (Mumick, Finkelstein, Pirahesh, Ramakrishnan, SIGMOD 1990)   CMU 15-799 schedule https://15799.courses.cs.cmu.edu/spring2025/schedule.html   Datalog https://en.wikipedia.org/wiki/Datalog
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: qgm (the catalog and the query graph), exec (the semantics), rules (one rewrite
// each), scheduler (rule classes to a fixpoint), then magic (recursive and aggregate views). The corpus holds the
// demo queries and the random generators; checks holds what the binary and the tests both run.
mod exec; // the executor: three-valued logic, outer padding, EXISTS, DISTINCT
mod magic; // semi-naive ancestors, the magic-set rewrite, the COUNT view
mod qgm; // tables, boxes, quantifiers, predicates, builders and EXPLAIN
mod rules; // the twelve rewrite rules (and one broken on purpose)
mod scheduler; // rule classes run to a fixpoint under a pass cap

pub mod checks;
mod corpus; // the demo queries and the seeded random generators
