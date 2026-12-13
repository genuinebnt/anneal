# cb-crdt-todo-app-no-db

An offline-first collaborative todo list, with no database. Every device keeps the whole list in memory and syncs
with the others over a network that loses, duplicates, reorders and partitions messages. The list is made of small
CRDTs: an observed-remove set for which items exist, registers for each field, a counter of completions, and a
sequence CRDT for the order. The order comes in three versions behind one trait: RGA, Logoot/LSEQ and Fugue.

This was once a single 1,600-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what each
CRDT does, how replication and garbage collection work, the snapshot format, the honest limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-crdt-todo-app-no-db   # run every check and print the report
cargo test --release -p cb-crdt-todo-app-no-db  # the same checks, one test each, plus unit tests
```

## Reading order

Read it from the bottom up: the ids, the small CRDTs, the bytes, the list orderings, the document, and last the
replica that an app would hold.

| File | Part |
|---|---|
| `src/ids.rs` | Replica ids, dots, version vectors and the helpers that compare and join them, and the seeded generator. |
| `src/registers.rs` | The hybrid logical clock, the LWW register, add-wins or remove-wins, and `Item`, whose fields merge on their own. |
| `src/codec.rs` | The snapshot's binary format: varints, strings, a reader that refuses bad input, the checksum. |
| `src/seq/mod.rs` | The `Seq` trait: one list ordering, three implementations. |
| `src/seq/tree.rs` | RGA and Fugue on one tree type, told apart by a const generic. |
| `src/seq/logoot.rs` | Logoot/LSEQ position ids. |
| `src/doc.rs` | The todo document: the ops, how each applies, the state merge, the view, the encoding. |
| `src/replica.rs` | Local edits, delta sync through a causal buffer, causal-stability GC, and snapshot save and load. |

The checks have their own folder. They are listed in the order the binary runs them.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/sim.rs` | The simulated network, and anti-entropy until every replica has everything. |
| `src/checks/demos.rs` | Small runs with fixed expectations: HLC, add-wins against remove-wins, the done register, snapshots, the GC race. |
| `src/checks/random.rs` | 1000 scenarios per ordering, the merge laws on whole documents, and the interleaving experiment. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each uses only modules before it in the reading order. `Doc<L>` and `Replica<L>` are generic
over `Seq`, so the same document and replica code runs on all three orderings. `seq/mod.rs` keeps its two
implementations private and re-exports `Rga`, `Fugue` and `Logoot`, so the rest of the crate never names the files.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each one
returns the lines it reports, and the binary prints them. The checks also compare whole replica states (tags,
tombstones, counter slots), which only code inside the crate can see.

## What is public

Only `checks`. The CRDTs are `pub(crate)`: a part is visible to the other parts, not to the outside world. The crate is
made to be read and tested, not to build on, so it keeps no public API to stay stable. The checks that are generic over
the ordering stay private, and a plain `pub fn` runs each one on all three orderings.
