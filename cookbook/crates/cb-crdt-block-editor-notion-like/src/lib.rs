//! RECIPE 802 (distributed): a Notion/Outline-like block editor as a CRDT: a movable block TREE, Fugue text per block, Peritext-style marks, split/merge, undo and Markdown/HTML rendering.
//! LEVEL: advanced
//! Use in: the data model behind block editors (pages made of nested paragraphs, headings, lists, todos, code) that sync without a central lock.   Run: cargo run --release -p cb-crdt-block-editor-notion-like
//! COMMON USES: Notion/Outline/AppFlowy-style documents, collaborative outliners, local-first note apps, design tools with layer trees.
//! Course: Kleppmann et al., "A highly-available move operation for replicated trees"; Litt et al., "Peritext".
//!
//! WHAT: a document is a TREE of blocks. Each block has a kind (paragraph, heading, bullet, numbered, todo, quote, code, divider), LWW attributes, and
//! a text that is a Fugue sequence of characters plus inline MARKS (bold, italic, code, link).
//! HOW (tree): creating, moving and deleting a block are all one op: `Move{child, parent, key}` (delete = move into `Parent::Trash`). Two users can
//! move blocks concurrently so that applying both naively would create a cycle (A moves X under Y while B moves Y under X). The Kleppmann algorithm:
//! every move has a Lamport timestamp and every replica applies moves in TIMESTAMP order. When an op arrives that is older than ops already applied, the
//! newer ones are UNDONE (the log remembers each move's old parent), the old op is applied, and the newer ones are REDONE. A move that would create a
//! cycle is skipped at apply time (same decision on every replica because they all replay the same total order). Sibling order is a fractional key
//! (`between`) plus a per-op suffix, so two replicas inserting at the same spot never mint equal keys (equal keys leave no room for a later insert).
//! HOW (text): `Text` is Fugue (see crdt_fugue_text_editor) with tombstones. Marks use the Peritext idea: a mark is `(start gap, end gap, kind, value)` where a gap is
//! "just after char c" or "just before char c". Where the gap anchors decide whether text typed at the boundary joins the mark: marks START with a
//! "before first char" anchor (no growth at the front; except that bold/italic from the first char of a paragraph start at the paragraph start) and bold/italic
//! END with a "before the NEXT char" anchor (grows at the end), links/code end "after the last char" (no growth). Per char and mark kind the op with the newest stamp wins, so bold-vs-unbold conflicts resolve identically everywhere. Anchors point at char
//! ids, so deleting boundary characters (tombstones) never loses a mark.
//! HOW (split / merge): Enter in the middle of a block is a composite of ordinary ops: create a sibling after it, copy the tail text and its marks into it, delete
//! the tail from the original. Backspace at the start of a block appends its text and marks to the previous sibling and trashes the block. Documented
//! conflict behaviour: text typed concurrently INSIDE a tail that another user moved stays in the old block; two users pressing Enter at the same spot get two new blocks
//! (each with a copy of the tail); two users merging the same block duplicate its text. Backspace moves the block's nested children under the surviving block.
//! All of that converges; none of it loses data (the trashed block keeps its text). Not covered: a child that someone else nests under a block while it is
//! being merged away goes to the Trash with it (the data stays in the replica, but is not rendered).
//! UNDO: block-level undo/redo records the inverse structural op (old parent/key, old kind) and applies it as a NEW op, so it merges like any other edit.
//! Split and merge are an undo barrier (they clear both stacks).
//! Op delivery is causal (version vector + dot per op). No database: the document is its op log plus derived state.
//! Honest limits: marks are checked on the scenarios below (not proved), undo covers structure and kind (not text, attributes, split or merge), key growth for repeated inserts at one spot
//! is not rebalanced, sibling runs inserted concurrently at one position may interleave (block keys are not Fugue), text position lookup is O(n) per char,
//! Markdown output does not escape Markdown syntax, and link URLs are escaped but not checked (a real editor must reject `javascript:`).
//! Read: https://martin.kleppmann.com/papers/move-op.pdf ; https://www.inkandswitch.com/peritext/ (the "bold grows at the end, links do not" rule is stated there) ; Fugue https://arxiv.org/abs/2305.00583
//! TRY NEXT:
//!   - [S] Add a `Quote` -> `Callout` kind and render it in `render_md`/`render_html`; which functions must change and which must not?
//!   - [S] Change `expands()` so Link grows at the end like bold; which of the Peritext scenarios flips, and which assertion tells you?
//!   - [M] Predict, then measure: how many moves does `MoveState::integrate` undo/redo on average when the delivery order is reversed (`schedule`)? `MoveState::redone` counts them: print it per replica and per move.
//!   - [M] Make double merges idempotent: give copied chars a `copy_of` id and hide duplicates in `Text::visible`; update the documented conflict list.
//!   - [A] PROJECT: store `Doc` snapshots and the op log with the page/WAL ideas of `crdt_todo_app_no_db` (save/load) and feed the tail of the log to a second replica over the `swim_gossip` membership view.

// Read the modules from the inside out: model (ids, clocks, kinds, marks), text (Fugue for one block), tree (the movable
// tree), doc (blocks, ops and how they apply), render (Markdown and HTML), then replica and editing (causal delivery
// and the local editing API a UI would call).
mod doc; // blocks, the op bodies, apply, marks resolved per character
mod editing; // text, marks, split and merge on a replica
mod model; // ids, version vectors, stamps, kinds, marks, the LWW register
mod render; // Markdown and HTML
mod replica; // causal delivery, structure edits, block-level undo and redo
mod text; // the Fugue text of one block
mod tree; // the movable tree and its fractional sibling keys

pub mod checks;
