# cb-dbtest-transactions

How to test concurrency control. Systems under test: the MVCC engine with READ COMMITTED, SNAPSHOT and SERIALIZABLE modes and its
Elle-style checker from `cb-ssi-serializable-snapshot-isolation`; plus two lock-free mechanisms modelled with `loom`.

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-transactions
cargo test --release -p cb-dbtest-transactions --test checker -- --nocapture   # prints planted/caught counts
```

## Reading order

| File | Technique |
|---|---|
| `src/lib.rs` | `Session`, `interleavings`, `run_one`, `explore`: an isolation tester in about 100 lines. |
| `tests/isolation_spec.rs` | Scripted scenarios, every interleaving, every level: the table of what each level allows. |
| `tests/checker.rs` | History checking at scale, planted bugs to test the checker, and a brute-force referee. |
| `tests/loom_models.rs` | Exhaustive thread interleavings and memory orderings for a timestamp allocator and a publish flag. |

## Why random concurrency tests are not enough

A race that needs one particular ordering of three steps, among thousands of possible schedules, may never show in a million random
runs and then show once a week in production. Three tools make the schedules visible.

### 1. Run all interleavings of a small scenario

`explore` takes two or three sessions of two or three steps, enumerates every merge that keeps each session's own order (20 for two
sessions of three steps, 560 for sessions of 3, 3 and 2: the multinomial coefficient, and the first test counts them), runs each on a
fresh engine, and reports which anomalies the recorded history contains. This is the idea of PostgreSQL's isolation tester: a `.spec`
file lists sessions and steps, `permutation` lines name interleavings, and the expected output records who blocked and what each
saw (from memory, UNVERIFIED). Because the exploration is exhaustive, **"never" means never**, for that scenario.

The scenarios, and what they pin down:

| Scenario | READ COMMITTED | SNAPSHOT | SERIALIZABLE |
|---|---|---|---|
| Write skew: each reads the other's row, writes its own | G2 appears | G2 appears, **no transaction ever aborts** | no anomaly; some interleavings abort, the serial ones commit |
| Read skew: a reader reads x, a writer updates x and y, the reader reads y | G-single appears | none | none |
| Phantom: scan a range, act on its emptiness, while another inserts into it | (not asserted) | G2 appears | none, thanks to range marks |
| Aborted write: write then abort, a reader reads | no G1a | no G1a | no G1a |
| Two writers on one key, each reading first | (not asserted) | one always aborts: first committer wins | same |

Two details that cost a failed test each time they are forgotten. A session's snapshot is taken at its **first step**, so the two-writers
scenario starts with a read; without it, the interleavings that exercise the commit-time conflict check do not exist (the mutation table
shows that check surviving until the scenario was fixed). And the observer transaction at the end: Elle infers each key's version order from
the lists clients read, so a run needs a final read of every key.

`the_hierarchy_is_monotone` is a property over scenarios: a stronger level may show only a subset of the weaker level's anomalies.

### 2. Check the history, not the engine

For a workload too big to enumerate, record what clients saw (lists they read, values they appended) and decide from the history alone
whether the isolation level was honoured. This works against any database, trusting nothing inside it, which is what Jepsen's Elle does. Here, 200
seeded runs per mode: SERIALIZABLE shows nothing; SNAPSHOT shows only G2; READ COMMITTED never shows dirty reads or writes but shows read skew in
more than 20 runs. The last assertion guards the test: **a workload too tame to produce the anomaly proves nothing**.

### 3. Test the checker

A checker that never complains is worthless, and a checker is code. Two ways to test it:

- **Plant bugs in good histories.** Take a SERIALIZABLE history, and change one read: drop the newest element, swap two, or insert a value
  nobody wrote. 150 histories give 150 plants; the checker flags 141. The 9 it misses are not a defect in the checker: dropping the newest
  element of a list nobody extended afterwards produces another legal history. A test that demands 100% would be wrong; the bound is 70%.
- **A brute-force referee.** For histories of five transactions, try every serial order and ask whether one explains the reads. The
  checker (a dependency graph and cycle search) and the referee (permutations) must agree in both directions on 800 histories, with both
  valid and invalid histories present in the sample. Two algorithms for one question is the cheapest test of the cleverer one.

### 4. loom: all schedules of lock-free code

`loom::model` re-runs a closure under every thread interleaving and every memory-ordering behaviour its atomics allow. Two models, each with a
correct and a broken version, and a test that **asserts loom finds the bug** (a model checker you have never seen fail is a model checker you
cannot trust):

- A commit-timestamp oracle. `fetch_add` gives distinct timestamps in every interleaving; `load` then `store` gives two transactions the same timestamp.
- A publish flag (the pattern of a log buffer: fill the slot, then set the header). `Release`/`Acquire` is correct; `Relaxed` on both sides lets
  a reader see the flag and a stale slot.

Limits (also in `cb-testing-tools`): two or three threads, a few operations; only loom's own types are modelled; spin loops must call `yield_now`.

## Break it yourself (mutation results)

| Change in the engine | Caught by |
|---|---|
| First-committer-wins check removed | the two-writers scenario, the hierarchy test, the random runs |
| Snapshot reads one commit too new | read-skew scenario, random runs, hierarchy |
| Range reads not remembered | phantom scenario, hierarchy, random runs |
| Dangerous structure never detected | write skew, phantom, hierarchy, random runs |
| Write locks ignored | two-writers scenario, random runs |

## Real systems, mapped (from memory, UNVERIFIED)

| Idea here | In real systems |
|---|---|
| All interleavings of scripted sessions | PostgreSQL `src/test/isolation` (specs with `permutation`); MySQL and CockroachDB have similar scripted-session tests. |
| History checking | Jepsen with Knossos (linearizability) and Elle (list-append and rw-register transactional checks). |
| Anomaly names | Adya's thesis (G0, G1a, G1b, G1c, G2) and Berenson et al., "A Critique of ANSI SQL Isolation Levels" (read skew, write skew, phantom). |
| Simulation | FoundationDB runs the whole cluster in one deterministic simulator with injected faults; see `cb-dbtest-distributed`. |
| Lock-free model checking | `loom` for Rust; `TLA+`/TLC and CDSChecker/GenMC for C and C++. |

## Questions you should now be able to answer

1. How many interleavings do sessions of 4 and 4 steps have? Why does that stop scaling at about 4 sessions?
2. Why is write skew invisible to snapshot isolation, and what does SSI abort to remove it?
3. What must a history contain for a checker to find an anomaly without trusting the engine?
4. Why does a random workload need an assertion that the anomaly *did* occur at the weaker level?
5. Your checker missed 9 of 150 planted bugs. How do you decide if that is a bug?
6. What does it mean that loom found the bug in the `load`/`store` oracle, and why is a test that asserts the failure valuable?
7. Why does a Release store pair with an Acquire load, and what exactly does `Relaxed` lose?

## What this does not do

- No real threads against the engine: it is a single-threaded model driven by schedules. Real threaded stress is in `cb-dbtest-storage`'s pool test.
- The workload is list-append; there are no predicates other than key ranges, and no deletes.
- Distributed transactions and consensus are in `cb-dbtest-distributed`.
