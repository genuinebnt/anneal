# cb-crdt-block-editor-notion-like

The data model of a Notion-like block editor, as a CRDT. A page is a tree of blocks: paragraphs, headings, lists,
todos, quotes, code and dividers. Each block holds Fugue text with inline marks (bold, italic, code, links). Several
people can edit, move, split and merge blocks at once, offline too, and every replica ends up with the same page.

This was once a single 1,700-line example file. It is now a crate, with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: how the
tree, the text, the marks and split and merge work, the documented conflicts, the honest limits and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-crdt-block-editor-notion-like   # run every check, then a scripted three-person session
cargo test --release -p cb-crdt-block-editor-notion-like  # the same checks, one test each, plus unit tests
```

## Reading order

Read it from the inside out: the small types, the text of one block, the tree of blocks, the document that holds
both, and last the replica that a user interface would call.

| File | Part |
|---|---|
| `src/model.rs` | Ids and dots, version vectors, Lamport stamps, block kinds, mark kinds and their expand rule, the last-writer-wins register. |
| `src/text.rs` | The text of one block: a Fugue sequence with tombstones. |
| `src/tree.rs` | The movable tree: moves applied in stamp order with undo and redo, cycles skipped, fractional sibling keys. |
| `src/doc.rs` | Blocks, the op bodies and how each one applies; marks resolved per character. |
| `src/render.rs` | Markdown and HTML output. |
| `src/replica.rs` | Causal delivery, and the structure edits: create, move, delete, change kind, set an attribute, undo and redo. |
| `src/editing.rs` | The text edits: insert, delete, marks, split (Enter) and merge (Backspace). |

The checks have their own folder. They are listed in the order the binary runs them.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/marks.rs` | The Peritext essay's examples, as two-replica scenarios. |
| `src/checks/structure.rs` | Moves, undo and redo, and split and merge, with their documented concurrent outcomes. |
| `src/checks/net.rs` | The simulated network: reordered and duplicated delivery, partitions, a random editor. |
| `src/checks/convergence.rs` | 2000 random schedules: the tree stays sound at every step, and every replica ends up the same. |
| `src/checks/session.rs` | The scripted session: three people edit one page while one of them is offline. |
| `tests/checks.rs` | One test for each check. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each uses only modules before it in the reading order. `Doc` and `Replica` each have their
methods in two files (`doc.rs` and `render.rs`, `replica.rs` and `editing.rs`). Rust allows any number of `impl` blocks
for one type in a crate, so a long type can be read one topic at a time.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so the checks live in `src/checks/`. Each one
returns the lines it reports, and the binary prints them. The checks also compare the replicas' internals (the move
log, the tombstones, the mark ops), which only code inside the crate can see.

## What is public

Only `checks`. The editor is `pub(crate)`: a part is visible to the other parts, not to the outside world. It is a model
made to be read and tested, not a library to build on, so it keeps no public API to stay stable.
