# cb-markdown-block-parser

A parser for a subset of CommonMark, built for a block editor. It reads Markdown in two phases, the way the spec's
appendix describes: first the block structure, one line at a time, then the inlines of each block. It produces a typed
tree with byte spans, and three outputs: HTML, normalised Markdown, and the flat list of rows an editor stores.

The checks run 220 examples from the CommonMark 0.31.2 spec, round-trip 2,000 random documents through the printer
and the flat form, parse 20,000 random byte strings without a panic, and count the work on fourteen kinds of hostile
input to show it grows linearly.

This was once a single 3,400-line example file. It is now a crate, with one module for each stage, so you can read one
stage at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: how the
two phases work, how the parser avoids quadratic blowup, what the printer promises, and what is not supported.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-markdown-block-parser   # run every check, then show one document in all three outputs
cargo test --release -p cb-markdown-block-parser  # the same checks, one test each, plus unit tests
```

## Reading order

The stages run in this order, and that is the best order to read them in.

| File | Stage |
|---|---|
| `src/ast.rs` | The typed tree both phases produce: blocks with spans, and the inlines inside them. |
| `src/links.rs` | Link syntax both phases need: entities, escapes, labels, destinations, titles, reference definitions. |
| `src/block/mod.rs` | Phase 1 in one paragraph. |
| `src/block/line.rs` | Phase 1: a tab-aware cursor in one line, and the functions that recognise the start of each block. |
| `src/block/parser.rs` | Phase 1: the block parser. The open blocks, and what each line does to them. |
| `src/inline/mod.rs` | Phase 2 in one paragraph. |
| `src/inline/nodes.rs` | Phase 2: the linked list of nodes, the delimiter stack, and `process_emphasis`. |
| `src/inline/scan.rs` | Phase 2: the one left-to-right scan over a block's text. |
| `src/parse.rs` | The two phases joined: every line through phase 1, then the typed tree with its inlines. |
| `src/html.rs` | Output: HTML, as the CommonMark reference renders it. |
| `src/printer.rs` | Output: normalised Markdown that parses back to the same tree. |
| `src/flat.rs` | Output: the flat block list an editor stores, and the way back. |

The checks have their own folders.

| File | What it holds |
|---|---|
| `src/corpus/mod.rs` | The spec examples, joined in spec order. |
| `src/corpus/spec_leaf_blocks.rs` | Spec examples 1 to 227: tabs, escapes, entities and the leaf blocks. |
| `src/corpus/spec_container_blocks.rs` | Spec examples 228 to 326: block quotes and lists. |
| `src/corpus/spec_inlines.rs` | Spec examples 327 to 651: code spans, emphasis, links, images and the rest. |
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/generator.rs` | Seeded random documents for the round trip. |
| `src/checks/properties.rs` | The spec examples, the round trip and the fuzz run. |
| `src/checks/pathological.rs` | Hostile input at two sizes, and the step counter that must grow linearly. |
| `src/checks/demo.rs` | The demo document in all three outputs. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: each stage uses only the stages before it. `links.rs` comes before both phases because
phase 1 takes reference definitions out of paragraphs and phase 2 parses links with the same functions. `parse.rs`
comes after phase 2 because it parses the inlines last, once every reference definition is known.

## The step counter

`lib.rs` holds a thread-local counter, `STEPS`, and `tick(n)` adds to it. The scanning loops that could go
super-linear call `tick`. `src/checks/pathological.rs` resets it, parses an input at 8k and 32k bytes, and checks that
the steps per byte stay about the same. It counts the loops that could blow up, not every instruction.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there and both call it. Each
check returns what it counted, and the binary prints it.

## What is public

Most of the crate is `pub(crate)`: a stage is visible to the other stages, but not to the outside world. The public
API is small:

- `to_html` and `normalize` take Markdown text and return HTML or normalised Markdown.
- `checks` (with `round_trip`) and the two depth limits are what the binary and the tests need.
