//! RECIPE 723 (database): relational model and algebra: bags vs sets, operators, a typed expression evaluator, equivalence rewrites.
//! LEVEL: intermediate
//! Use in: SQL planners and optimizers, dataframe query layers, rule-based rewrite engines, teaching how a query becomes a plan.   Run: cargo run --release -p cb-relational-algebra-engine
//! COMMON USES: the logical-plan layer of every SQL engine (PostgreSQL's parse tree -> Query -> Plan, Apache Calcite's RelNode
//! with rewrite rules, Spark Catalyst's logical optimizer, DataFusion's LogicalPlan): predicate pushdown, projection pushdown,
//! join reordering and "cross product + filter -> join" are exactly the rules implemented below.
//! Course: CMU 15-445 Lecture 01 (relational model and relational algebra); the rewrites also prepare 15-445's query optimization lectures.
//!
//! WHAT: a relation is a SCHEMA (named, typed columns) plus a multiset of rows. SQL works on BAGS (duplicates are kept); the
//! textbook algebra works on SETS; `Distinct` (delta) converts. Operators (SQL in brackets):
//! * select sigma_p(R)        [WHERE p]            * project pi_A(R)       [SELECT A: bag projection keeps duplicates]
//! * rename rho               [AS]                 * UNION ALL / INTERSECT / EXCEPT with bag counts (sum, min, monus)
//! * cross product R x S      [FROM R, S]          * theta join R |x|_p S  [JOIN ... ON p]
//! * natural join R |x| S     [NATURAL JOIN]       * semi join (EXISTS) and anti join (NOT EXISTS)
//! * division R / S           [relational "for all": a such that (a,b) in R for EVERY b in S]
//! * grouping/aggregation gamma_{G; f(x)}(R) [GROUP BY G]. A global aggregate over an EMPTY input returns no row here (SQL
//!   returns one row of COUNT = 0); everything else follows SQL.
//! Expressions are a small typed language (Int, Bool, Str) with a type CHECKER (`a + 'x'` and `a = 'x'` are rejected before
//! execution, as a planner's binder would) and an evaluator.
//!
//! SQL to algebra, by hand:
//!   SELECT a, d FROM R, U, T WHERE b = x AND y = c AND a < 2 AND d >= 3
//!     = pi_{a,d}( sigma_{b=x AND y=c AND a<2 AND d>=3}( (R x U) x T ) )          <- the naive plan, huge intermediate result
//!     = pi_{a,d}( (R' |x|_{b=x} U) |x|_{y=c} T' )  with R' = sigma_{a<2}(R), T' = sigma_{d>=3}(T)   <- after the rewrites below
//!   SELECT DISTINCT b FROM R           = delta(pi_b(R))          SELECT b FROM R   = pi_b(R)           (bag: differs when b repeats)
//!   SELECT a FROM R WHERE NOT EXISTS (SELECT 1 FROM S WHERE S.b = R.b)  = R anti-join_{R.b = S.b} S
//!   SELECT a, COUNT(*) FROM R GROUP BY a                 = gamma_{a; count(*)}(R)
//!
//! EQUIVALENCE RULES (each is a function Plan -> Option<Plan> that fires at the ROOT of the plan it is given):
//!   cascade   sigma_{p AND q}(R)  =  sigma_p(sigma_q(R))        merge  is the reverse
//!   commute   sigma_p(sigma_q(R)) =  sigma_q(sigma_p(R))
//!   pushdown  sigma_p(R x S) = sigma_{p_R}(R) x sigma_{p_S}(S) when each conjunct only mentions one side (also for theta/natural join)
//!   cross2join  sigma_p(R x S) = R |x|_p S
//!   join commutativity  R |x| S = S |x| R      associativity  (R |x| S) |x| T = R |x| (S |x| T)   (columns reorder; compared by name)
//!   projection pushdown  pi_A(R |x| S) = pi_A( pi_{A_R + join cols}(R) |x| pi_{A_S + join cols}(S) )   (join columns must survive)
//!   sigma through gamma  sigma_p(gamma_G(R)) = gamma_G(sigma_p(R))  when p only mentions grouping columns
//! WHY the optimizer wants them: selection and projection shrink inputs BEFORE the expensive operator; join order and
//! cross2join turn a quadratic cross product into a keyed join. The demo prints the plan tree before/after and the total number
//! of rows every operator produced (a proxy for work).
//!
//! BAG vs SET: rewrites are verified under BAG semantics (multiset equality), the strict one. Some laws hold only for sets:
//! the demo shows R INTERSECT S == R natural-join S when both have the same schema holds for SETS but not for bags (a
//! natural join multiplies duplicate counts, intersection takes the minimum) and that projection/union change counts.
//!
//! CHECKS: 500 random database instances (empty relations, duplicates, tiny value domains so joins match often): every rewrite
//! fires on shaped plans and preserves the result (canonical form: columns sorted by name, rows sorted); operators are checked
//! against independent naive implementations (nested-loop join, BTreeMap grouping, remove-first-match bag ops); division equals its
//! textbook derivation pi_A(R) - pi_A((pi_A(R) x S) - R); type errors are rejected; the optimizer's output equals the naive plan.
//! Read: Relational algebra https://en.wikipedia.org/wiki/Relational_algebra   Codd, A Relational Model of Data for Large Shared Data Banks https://www.seas.upenn.edu/~zives/03f/cis550/codd.pdf
//!       CMU 15-445 https://15445.courses.cs.cmu.edu/fall2024/
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: relation (values, schemas, bags), expr (typed expressions), plan (the operators,
// tree printing, output schemas), eval (bag semantics), rules (the equivalences and the optimizer). The checks live
// under checks/.
mod eval; // the evaluator under bag semantics, with a rows-produced work count
mod expr; // typed expressions: checker and evaluator
mod plan; // one variant per operator; children, tree printer, output schema
mod relation; // values, types, schemas, relations as bags, canonical form
mod rules; // equivalence rules and the bottom-up optimizer

pub mod checks;
