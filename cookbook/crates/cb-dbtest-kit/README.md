# The database-testing toolbox (recipe 4200)

The small parts every other `cb-dbtest-*` recipe shares. Read this first, then pick the chapter you want to test.

Run: `cargo test --release -p cb-dbtest-kit`

| Module | What it gives you |
|---|---|
| `rng` | A seeded xorshift generator: `below`, `range`, `chance`, `pick`, `skewed` (hot keys), `shuffle`, `bytes`. Same seed, same run. |
| `ddmin` | Delta debugging: shrink a failing list (operations, plan items) until removing any one element makes it pass. |
| `model` | `run_model`: apply random operations to the system and to a simple model, compare every answer, shrink on failure. |
| `faults` | `flip_bit`, `truncate`, `torn_write`, `FailAfter` (a writer that fails after N bytes), `cut_points`. |
| `invariant` | `strictly_sorted`, `same_multiset`, `conserved`, `q_error`. |

## The recipes

| Recipe | Tests | Main techniques |
|---|---|---|
| 4201 `cb-dbtest-storage` | key-value store, LSM, buffer pool | model, crash prefix, corruption, differential |
| 4202 `cb-dbtest-indexes` | B-tree, copy-on-write tree, bitmap, hash | model, structure checks, crash at every event, decoder fuzzing |
| 4203 `cb-dbtest-execution` | SQL engine | differential against SQLite, TLP and NoREC, golden files, fuzzing |
| 4204 `cb-dbtest-optimizer` | optimizer | plan equivalence, q-error, golden EXPLAIN |
| 4205 `cb-dbtest-transactions` | isolation | all interleavings, history checking, loom |
| 4206 `cb-dbtest-recovery` | WAL and recovery | WAL rule, idempotence, chaos, PITR sweep |
| 4207 `cb-dbtest-analytics` | columnar format | round trip, codec laws, pushdown, hostile bytes |
| 4208 `cb-dbtest-distributed` | replication | linearizability, nemesis, shrinking |
| 4209 `cb-dbtest-bug-catalog` | thirteen classic bugs | one technique each |

## How real projects do it (from memory, UNVERIFIED)

- **PostgreSQL**: `pg_regress` golden-file SQL tests, an isolation tester that runs scripted interleavings, TAP tests for
  recovery and replication, `amcheck` for index structure.
- **SQLite**: a large TCL suite, the proprietary TH3 for branch coverage, fuzzers (`dbsqlfuzz`), `PRAGMA integrity_check`, and
  I/O and out-of-memory fault injection.
- **RocksDB and LevelDB**: `db_stress` against a model, crash tests that kill and reopen, fault-injecting environments.
- **SQLancer**: logic-bug finding with TLP, NoREC and PQS oracles.
- **FoundationDB**: the whole cluster in a deterministic simulator. **Jepsen** and **Elle**: histories checked from outside.

## Questions

1. For a feature you are about to write, which two techniques here would you choose, and what is the oracle for each?
2. Why does every recipe plant a bug and check that its test fails?
