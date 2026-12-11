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

## The ideas worth being able to explain

**Why SI is not serializable.** SI makes each transaction read a snapshot, so a read never conflicts with a write. The
missing edges are the *rw antidependencies*: `R -rw-> W` means R read a version that W's write replaced, so in any serial
order R comes before W. Write skew is two of them pointing at each other (`T1 -rw-> T2 -rw-> T1`). Locking databases see
these as lock conflicts; SI does not look.

**What SSI watches.** Fekete et al. proved that every cycle in an SI history has two rw edges in a row,
`T1 -rw-> T2 -rw-> T3`, with T3 the first of the three to commit. So SSI only needs to find that shape, not cycles: it records
each rw edge (a read of a key that has a newer or uncommitted write; a write to a key someone concurrent already read; a write
into a scanned range) and aborts the pivot T2, or T1 if T2 already committed. It cannot miss a cycle, and sometimes aborts a
transaction that was not in one: the price of not building the full graph.

**Why ranges.** If the only record is "I read key 7", a phantom (a concurrent insert of key 8 into the range you scanned)
leaves no trace. PostgreSQL takes predicate locks on index pages for this; here a scan records its range.

**How a checker can be trusted without the database's logs.** Reads return whole lists, so the longest one is the version
order of that key, and unique values name their writers. Every edge is inferred from what clients saw, so a reported cycle is a
real violation no matter how the database works inside. The brute-force referee checks the checker in both directions on small
histories, which is what makes a "valid" verdict worth something.

## What this does not do

- One transaction call at a time, no real threads: the tests choose the interleaving. Concurrency of the engine's own data
  structures (PostgreSQL's SIREAD lock manager, with lock promotion to coarser granularity) is not modelled.
- The edge set is never garbage collected; PostgreSQL keeps summarised conflicts once old transactions finish.
- PostgreSQL's read-only optimisations (a read-only transaction on a "safe snapshot" is never aborted) are not implemented.
- A second writer to a key aborts at once instead of waiting for the first to finish.
- The checker infers version order only from list reads and does not use real-time order, so it checks serializability, not
  strict serializability; Elle can also add real-time and per-session edges.
