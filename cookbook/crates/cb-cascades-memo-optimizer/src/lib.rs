//! RECIPE 750 (database): a Cascades-style top-down optimiser: memo of groups, transformation + implementation rules, enforcers, branch-and-bound.
//! LEVEL: advanced
//! Use in: query optimisers that must stay extensible (new rules, new operators, new physical properties), SQL planners, EXPLAIN tooling.   Run: cargo run --release -p cb-cascades-memo-optimizer
//! COMMON USES: Microsoft SQL Server's optimiser (Cascades descendant), Greenplum/Pivotal Orca, Apache Calcite's VolcanoPlanner (memo = RelSet/RelSubset, traits = physical
//! properties, converters = enforcers), CockroachDB's `opt` package (memo + normalisation and exploration rules), Apache Doris "Nereids" and StarRocks (Cascades-style planners).
//! Course: CMU 15-799 Query Optimization (Spring 2025), lectures 04-06 (Volcano, Cascades, transformations)
//!
//! WHAT: the heart of a Cascades optimiser in one std-only file, for select-filter-join queries with an optional ORDER BY.
//! * MEMO: a table of GROUPS. A group is a set of logically EQUIVALENT expressions (same result), identified here by
//!   (set of tables, set of applied filters). Its LOGICAL PROPERTIES (schema = the table set, a cardinality estimate) are computed ONCE per group,
//!   because every member must produce the same relation. A GROUP EXPRESSION is an operator whose inputs are GROUPS, not trees: Join(g3, g5).
//!   One memo entry therefore stands for exponentially many trees. DUPLICATE DETECTION: every expression is hashed (its fingerprint is
//!   the derived `Hash`/`Eq` of `LOp`); inserting an expression that already exists returns the existing group, so the rules cannot loop forever.
//! * TRANSFORMATION RULES (logical -> logical): join COMMUTATIVITY, join ASSOCIATIVITY (Join(Join(A,B),C) -> Join(A,Join(B,C)), only when B-C is
//!   connected so no cross product is invented), SELECTION PUSHDOWN through a join (creating new groups for the filtered inputs), SELECTION MERGE.
//!   Each rule has a PATTERN (operator plus the operator of an input group; binding enumerates the input group's expressions) and a PROMISE (a priority
//!   so the likeliest-useful rules fire first, which finds cheap plans early and makes pruning bite). Not implemented: projection pushdown and
//!   aggregate pushdown (the memo shape is the same; they add operators, not machinery).
//! * IMPLEMENTATION RULES (logical -> physical): SeqScan, IndexScan (index on column 0 of every table, delivers rows sorted by it, or a range scan when
//!   a filter hits column 0), Filter, NestedLoop/Hash/MergeJoin. Physical expressions are costed with one shared cost model (`cost` module).
//! * PHYSICAL PROPERTIES: the required SORT ORDER (a column id). A plan delivers an order or not: an IndexScan delivers col 0, a MergeJoin delivers its
//!   join columns (they are equal on matches), a Filter preserves its input's order, hash/NL joins deliver nothing. Each (group, required order) pair has
//!   its OWN winner. ENFORCER: when no candidate delivers the required order, a Sort over the same group with no requirement competes with the rest.
//!   Required properties also propagate to inputs: a MergeJoin asks its children for sorted inputs, which a child satisfies for free with an IndexScan
//!   (an INTERESTING ORDER) instead of paying a Sort. This is Selinger's insight embedded in the search rather than the DP table.
//! * SEARCH: an explicit TASK STACK (no recursion) with the five Cascades tasks: OptimizeGroup, ExploreGroup, ExploreExpr (OptimizeExpr in the paper),
//!   ApplyRule, OptimizeInputs. Exploration is demand-driven (only groups reachable from the root, only when a group is first optimised). OptimizeInputs
//!   costs a physical expression child by child, accumulating cost, and abandons it the moment cost-so-far exceeds the LIMIT.
//! * BRANCH-AND-BOUND: the limit for a candidate is min(caller's limit, cheapest complete plan found so far for this (group, order)). Children get
//!   limit - local cost - accumulated cost. A group that fails under limit L records Failed(L): asked again with limit <= L it answers instantly.
//!   A group that succeeds records its WINNER per (group, required order), so each combination is solved once (memoisation = dynamic programming).
//!
//! COMPARISON. VOLCANO generator (Graefe/McKenna 1993): the ancestor. It first expands ALL logical alternatives (exhaustive), then runs top-down
//! directed dynamic programming with memoisation and branch-and-bound. Rules were compiled from a model file into C. Cascades (Graefe 1995) turns
//! rules and tasks into objects: exploration becomes lazy, rules carry promise, the search can be guided and abandoned, and enforcers/properties are
//! first-class. ORCA keeps Cascades (a MEMO with groups, rules, enforcers, property requests), adds a multi-threaded job scheduler (the task stack
//! becomes parallel jobs) and a stateless interface to the host database. CALCITE's VolcanoPlanner keeps a memo (RelSet = group, RelSubset = group
//! under one trait set) but fires rules from a priority queue, bottom-up and cost-propagating, rather than driving a goal-oriented top-down search; its newer top-down
//! rule driver moves toward Cascades. Bottom-up DP (the `query_optimizer` capstone, PostgreSQL) is simpler and faster for plain join ordering; a memo
//! pays for generality: new rewrite rules and physical properties plug in without touching the search.
//!
//! CHECKS (asserts): (a) chosen cost == brute force over ALL bushy join trees (n <= 5) with the same cost model, and the tree counts match the closed
//! forms; (b) a clique query on n tables yields exactly 2^n - 1 groups, a chain n(n+1)/2 (connected subsets); (c) pruning explores strictly fewer physical
//! expressions in total and never changes the optimum; (d) every (expression, rule) pair fires at most once; (e) executing the chosen plan on random data
//! equals the naive reference result (multiset) on 400 queries + 40 six-table queries; (f) interesting orders: two index-scanned inputs feed a MergeJoin with NO
//! Sort when the order is satisfied, and a Sort enforcer appears exactly when no cheaper source of the order exists; no plan ever sorts an already-sorted input.
//! Read: "The Volcano Optimizer Generator: Extensibility and Efficient Search" (Graefe, McKenna, 1993)   "The Cascades Framework for Query Optimization" (Graefe, 1995)
//!       "Orca: A Modular Query Optimizer Architecture for Big Data" (Soliman et al., 2014)   CMU 15-799 schedule https://15799.courses.cs.cmu.edu/spring2025/schedule.html
//!       Apache Calcite https://calcite.apache.org/docs/   CMU 15-445 https://15445.courses.cs.cmu.edu/
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in pipeline order: query (the input and its statistics), cost (the shared cost model), memo
// (groups and duplicate detection), search (the task stack and branch-and-bound), rules (transformation and
// implementation rules), and plan (extraction and EXPLAIN). Then the two oracles: brute (every bushy tree, same cost
// model) and exec (run the plan on real rows).
mod brute; // every bushy join tree, costed for every order
mod cost; // the cost model both the memo and the brute force use
mod exec; // execute a plan, and the unoptimised reference
mod memo; // groups, group expressions, duplicate detection, winners
mod plan; // the chosen plan: orders it delivers, EXPLAIN
mod query; // tables, statistics, join edges, filters, ORDER BY
mod rules; // transformation rules with promise, implementation rules
mod search; // the Cascades tasks on an explicit stack, branch-and-bound

pub mod checks;
mod corpus; // seeded random data and queries
