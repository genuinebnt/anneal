# cb-ssi-serializable-snapshot-isolation

Snapshot isolation is fast and never blocks a reader, and it is not serializable: it allows write skew. Serializable
snapshot isolation (SSI) keeps SI's speed and adds one check, so that PostgreSQL's `SERIALIZABLE` and CockroachDB can promise
real serializability. This crate builds that check on a small MVCC store, then builds the tool that tells you whether a
database kept its promise: an Elle-style anomaly checker that works from client observations alone.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-ssi-serializable-snapshot-isolation    # 400 workloads per isolation level, judged by the checker
cargo test --release -p cb-ssi-serializable-snapshot-isolation
```

## Reading order

| File | What it holds |
|---|---|
| `src/history.rs` | The observation format: transactions of `Append(key, value)` and `Read(key, whole list)`. |
| `src/engine.rs` | The store: three modes, SIREAD marks on keys and ranges, the rw-edge set, `resolve` (the dangerous-structure rule). |
| `src/elle.rs` | The checker: version order from list prefixes, ww/wr/rw graph, cycle classes G0, G1a/b/c, G-single, G2. |
| `src/serial.rs` | A brute-force "is any serial order consistent with every read" referee. |
| `src/sim.rs` | Seeded clients, one transaction each, stepped in a random order. |
| `tests/checker.rs` | One hand-built history per anomaly. |
| `tests/engine.rs` | Write skew, the read-only anomaly and a phantom, on SI and SSI. |
| `tests/random.rs` | 400 seeds per level; the checker against brute force. |

## A worked example: write skew, step by step

A hospital rule: at least one of two doctors must stay on call. Key 1 is Alice's off-duty list and key 2 is Bob's. A transaction
that wants to go off duty checks that the other is still on call (the other's list is empty), then appends to its own list.

```text
 T1 (Alice)                          T2 (Bob)
 begin  (snapshot: both lists empty) begin  (snapshot: both lists empty)
 read key 2  -> []   Bob is on call
                                     read key 1  -> []   Alice is on call
 append key 1 (Alice goes off duty)
                                     append key 2 (Bob goes off duty)
 commit                              commit
```

Snapshot isolation commits both: their write sets are disjoint, so first-updater-wins sees no conflict. Afterwards both lists are
non-empty and nobody is on call. No serial order allows that: if T1 ran first, T2 would have read `key 1 = [alice]` and stayed.

Read it as a graph. T1 read key 2 and did not see T2's write to it, so T1 must come *before* T2: `T1 -rw-> T2`. T2 read key 1 and
did not see T1's write, so `T2 -rw-> T1`. Two antidependencies pointing at each other: a cycle, so not serializable. The Elle
checker finds it from the lists alone (`key 1 = [alice]`, `key 2 = [bob]`, and each reader saw `[]` for the other's key) and names
it **G2**. SSI finds it as the dangerous structure `T2 -rw-> T1 -rw-> T2`: whichever of the two commits second is the pivot, and
it is aborted. `tests/engine.rs::write_skew_commits_under_si_and_is_stopped_by_ssi` runs exactly this, in both modes.

## A worked example: the read-only anomaly (why SSI must watch readers)

Three transactions, one of them read-only. Key 1 is a balance, key 2 a savings account; T2 withdraws and charges a fee if the
combined balance is low; T1 deposits; T3 only prints a report.

```text
 T2 begin, read key 1, read key 2                        (T2 will write key 2)
 T1 begin, append key 1 (deposit), commit
 T3 begin, read key 1 (sees the deposit), read key 2, commit      <- the report
 T2 append key 2, commit
```

T3 printed a state in which the deposit happened but T2's withdrawal had not. T2 *did* run before T1 in effect (it read the old
balance), so no serial order contains that report: `T2 -rw-> T1` (T2 did not see the deposit), `T1 -wr-> T3`, `T3 -rw-> T2`
(T3 did not see the withdrawal). Without the report, T1 and T2 alone are serializable; the read-only T3 *makes* the anomaly. SSI
catches it because T3's read of key 2 records an edge to T2 the moment T2 appends to it: T2 becomes a pivot with T1 committed
first, and the append fails. A scheme that ignored read-only transactions (many "serializable" implementations did) would miss it.

## A worked example: the checker reads a history

The checker is given only this, from clients that never saw the database's internals:

```text
 T0: append(x, 1)                      T2: read(x) = [1, 2]    read(y) = [3]
 T1: append(x, 2); append(y, 3)        T3: read(y) = [3]
```

Version order of `x` is the longest list anyone read, `[1, 2]`, so `1` was installed before `2`. Value 1 was appended by T0 and
value 2 by T1, hence **ww**: `T0 -> T1`. T2's read of `x` ended in 2 (T1's value) and its read of `y` ended in 3 (T1's value):
**wr**, `T1 -> T2`. T3 read `y` as `[3]` as well: **wr**, `T1 -> T3`. Nobody read a list that stops short of the longest, so there is no **rw**
edge. The graph `T0 -> T1 -> {T2, T3}` is acyclic: serializable, in the order T0, T1, T2, T3, and the checker says nothing.

Now change T2's `read(y)` to `[]`. T3 still shows that `y`'s version order is `[3]`, so T2 read `y` *before* T1's write and
`T2 -rw-> T1`. Together with `T1 -wr-> T2` (T2 read T1's `x`) that closes a cycle with exactly one rw edge: **G-single**, read skew,
the anomaly snapshot isolation forbids. T2 saw T1's write to `x` but not its write to `y`: it read half of T1's transaction.
`tests/checker.rs::the_readme_inference_example` runs both versions.

## The anomaly ladder

| Name | Cycle made of | Example in one line | Forbidden by |
|---|---|---|---|
| G0 | ww only | two transactions write x then y in opposite orders | read uncommitted |
| G1a | (a read) | read a value from a transaction that aborted | read committed |
| G1b | (a read) | read a value the writer later overwrote in the same transaction | read committed |
| G1c | ww, wr | each transaction read the other's committed write | read committed |
| G-single | ww, wr, one rw | read skew: x before a transaction's write, y after it | snapshot isolation |
| G2 | at least one rw | write skew; the read-only anomaly | serializable |

`tests/random.rs` shows the ladder as measurements: read committed produces G-single, snapshot isolation produces only G2, SSI
produces nothing in 400 runs.

## Asides

- **"Repeatable read" is not one thing.** In PostgreSQL it is snapshot isolation (write skew possible). In MySQL/InnoDB it is a
  snapshot for reads and locks for writes. The SQL standard's definition, written in terms of three phenomena, allows both, which
  is why Berenson et al. (1995) wrote "A Critique of ANSI SQL Isolation Levels" and Adya wrote the cycle-based definitions used here.
- **Why the rule is about two edges in a row.** Fekete et al. proved that in any SI history, every cycle contains a *consecutive*
  pair of rw edges, and the transaction at the far end of the pair committed first. Checking pairs is cheap and local; finding
  cycles is not. The price is false positives: a dangerous structure is necessary for an anomaly, not sufficient.
- **Why aborting the pivot is usually right.** The pivot has both an in-edge and an out-edge, so it is the one transaction whose
  removal breaks every cycle through that structure. If the pivot already committed, the remaining active transaction (T1) is aborted.
- **PostgreSQL's cost.** SIREAD locks live in shared memory, so a very read-heavy serializable workload can run out, and the
  system promotes row locks to page locks to table locks, aborting more. Its docs say to expect retries and to keep transactions short.
- **Why list-append?** A register (`x = 5`) tells a checker little: two writes of the same value look identical, and a read shows
  only one version. A list shows *every* earlier write at once, so one read reveals the whole version order. That is Elle's trick.

## Real systems, mapped

| This recipe | Where it lives |
|---|---|
| `Mode::Snapshot` write conflicts | PostgreSQL `REPEATABLE READ` ("could not serialize access due to concurrent update") |
| SIREAD marks, dangerous structures | PostgreSQL `SERIALIZABLE` (Ports and Grittner, VLDB 2012); `pg_locks` shows `SIReadLock` |
| Serializable by default, optimistic | CockroachDB (timestamp ordering with read refreshes; also snapshot-based) |
| The checker | Jepsen/Elle, run against PostgreSQL, MySQL, TiDB, CockroachDB, YugabyteDB and others; each has had anomalies found |

## Try it yourself

1. In `engine.rs`, delete the `ranges` check in `append`. `tests/engine.rs::a_phantom_insert_into_a_scanned_range_is_a_conflict`
   fails. What does that tell you about row-level read locks alone?
2. Change the dangerous-structure test so `c` does not have to commit first (`cc < order(b)` becomes `true`). Run the random
   tests: SSI still passes, and its commit count drops. That is the false-positive cost, made visible.
3. Make `resolve` always abort `a` instead of the pivot. Does serializability still hold? (Yes, any victim in the structure
   works; the choice affects which retries succeed.)
4. Add a transaction type that reads the same key twice with another commit between them. Under which mode does the checker flag
   it, and as what? (Read committed, as G-single.)
5. Write a history by hand with a G1b in it, and then change one value until the checker reports `incompatible-order` instead.

## Questions you should now be able to answer

- What is an rw antidependency, and why is it the only edge snapshot isolation cannot see? *Reads do not block writes, and a
  snapshot reader never learns of a write that happens after it began.*
- Why does SSI need to track reads at all? *Write-write conflicts are already caught; the dangerous edges are read-write.*
- Why is a read-only transaction ever aborted? *It can be the third corner of a cycle (the read-only anomaly).*
- How does Elle check a database it cannot see inside? *It infers version order from list reads and builds the graph from
  observations; a cycle in inferred edges is a violation however the database works.*
- What does SSI give up compared to two-phase locking? *Some false-positive aborts. It gains: readers never block and are
  never blocked.*

## What this does not do

- One transaction call at a time, no real threads: the tests choose the interleaving. Concurrency of the engine's own data
  structures (PostgreSQL's SIREAD lock manager, with lock promotion to coarser granularity) is not modelled.
- The edge set is never garbage collected; PostgreSQL keeps summarised conflicts once old transactions finish.
- PostgreSQL's read-only optimisations (a read-only transaction on a "safe snapshot" is never aborted) are not implemented.
- A second writer to a key aborts at once instead of waiting for the first to finish.
- The checker infers version order only from list reads and does not use real-time order, so it checks serializability, not
  strict serializability; Elle can also add real-time and per-session edges.
