# cb-crdt-fugue-text-editor

The core of a collaborative text editor. Every character gets a unique id, and a list CRDT decides where a concurrent
insert lands. Two of them sit behind one trait: Fugue, and YATA (the rule inside Yjs). Fugue runs on an
order-statistic treap, so an editor's "index 17" and the CRDT's "after id (3, 9)" convert both ways in O(log n).
On top come the things an editor needs: run-length ops on the wire, cursors that stay put, undo and redo per user,
and a diff adapter that turns any new string into minimal edits.

This was once a single 1,700-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: how
Fugue and YATA place a character, why a treap, the editor pains, the honest limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-crdt-fugue-text-editor   # run every check and print the report
cargo test --release -p cb-crdt-fugue-text-editor  # the same checks, one test each, plus unit tests
```

## Reading order

Start with what both engines share, then the index, the two engines, the diff, and what an editor calls.

| File | Part |
|---|---|
| `src/engine.rs` | Character ids, the insert and delete ops, cursor anchors, and the `Engine` trait both engines implement. |
| `src/treap.rs` | The order-statistic treap in an arena: index to node and node to index in O(log n). |
| `src/fugue.rs` | Fugue on the treap: parents and sides, the slot rule for remote inserts, the local shortcut. |
| `src/yata.rs` | The YATA (Yjs) integrate rule on a flat `Vec`, to compare with Fugue. |
| `src/diff.rs` | The LCS diff that `Peer::set_text` uses. |
| `src/peer.rs` | A peer: the causal buffer, per-user undo and redo with inverse ops, and `set_text`. |
| `src/wire.rs` | The wire forms: one op per character against runs and delete ranges. |

The checks have their own folder. They are listed in about the order the binary runs them.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/random.rs` | The seeded generator, random schedules for the convergence suite, and the interleaving experiment. |
| `src/checks/treap.rs` | The treap against a `Vec` oracle, and the check that editing never walks the whole document. |
| `src/checks/cursors.rs` | Anchors against a linear scan, stickiness, deleted anchors, selections. |
| `src/checks/editing.rs` | Undo and redo, and the diff adapter's minimality, on both engines. |
| `src/checks/wire.rs` | Bytes per typed character on the wire. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each uses only modules before it in the reading order. `engine` and `diff` use nothing
else. `treap` and `yata` use only `engine`, and `fugue` adds `treap`. `peer` uses `engine` and `diff`, and it is generic
over `Engine`, so it never names a concrete engine; the checks run every property on both by naming `Peer<FugueDoc>`
and `Peer<Yata>`. `wire` uses only `engine`.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each one
returns the lines it reports, and the binary prints them. The checks also reach inside the engines (the treap's
nodes, the count of full-document walks), which only code inside the crate can do.

## What is public

Only `checks`. The engines are `pub(crate)`: a part is visible to the other parts, not to the outside world. The crate
is made to be read and tested, not to build on, so it keeps no public API to stay stable. A check that is generic over
the engine (`diff_checks::<E>`) stays private, and a plain `pub fn` runs it on both engines.
