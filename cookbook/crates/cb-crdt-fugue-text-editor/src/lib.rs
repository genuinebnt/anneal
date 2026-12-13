//! RECIPE 801 (distributed): a collaborative plain-text engine: Fugue (and a YATA/Yjs-style integrate to compare) with an O(log n) order-statistic treap, run-length ops, stable cursors, undo/redo and a diff adapter.
//! LEVEL: advanced
//! Use in: the core of a Google-Docs-like or code-editor collaboration feature.   Run: cargo run --release -p cb-crdt-fugue-text-editor
//! COMMON USES: collaborative text editing (Yjs/Automerge style engines), shared notes, in-browser IDE pair programming, local-first apps.
//! Course: Weidner & Kleppmann, "The Art of the Fugue: Minimizing Interleaving in Collaborative Text Editing"; Yjs internals (YATA, Nicolaescu et al.).
//!
//! WHAT: every character is a node with a unique id (replica, counter). Two list CRDTs decide where a concurrent insert lands:
//!  * FUGUE: the node names a PARENT and a SIDE (left/right child). Rule for a local insert after visible char L: if L has no right child, be
//!    L's right child; otherwise be a LEFT child of the next node in the full traversal (tombstones included). Siblings sort by id.
//!    The document is the in-order traversal (left kids, node, right kids). That construction is what makes two authors' runs stay contiguous.
//!  * YATA (Yjs): the node names a LEFT and a RIGHT origin; `Yata::integrate` scans the gap between them with the conflict rules of Yjs.
//! WHY a treap: an editor speaks "index 17", a CRDT speaks "after id (3,9)". `Treap` is an arena (Vec) of nodes with subtree counts
//! (total and visible) and parent pointers, so index -> node (`by_visible`) and node -> index (`rank_*`) are both O(log n), and so is insertion
//! at a position (rotations restore the heap property). Remote Fugue inserts find their slot from the sibling set: after the LAST node of the
//! previous sibling's subtree (`FugueDoc::last`), or before the first node of the next one. Local inserts use the shortcut and assert it agrees.
//! HOW (the editor pains):
//!  * runs: consecutive typing is one `Run{id, parent, text}` on the wire instead of one op per char (`batch_runs`), deletes compact into id ranges
//!    (`compact_deletes`); `overhead_report` prints bytes per character for both encodings,
//!  * cursors are `Anchor`s (an id plus left/right stickiness), not integers, so remote edits move them correctly (`index_of`),
//!  * undo/redo are per user and use INVERSE ops (undo of an insert deletes those ids; undo of a delete re-inserts the text at an anchor),
//!  * `Peer::set_text` takes any new string, computes an LCS diff with prefix/suffix trimming, and emits minimal inserts/deletes.
//! Delivery is causal-by-dependency: an op waits in `pending` until every id it references exists; duplicates are ignored.
//! Honest limits: no garbage collection. Local editing and cursors are O(log n) (checked: no full-document walk), but placing a node that has
//! earlier siblings calls `FugueDoc::last`, which walks a right spine (O(length of a typed run); run-based storage like Yjs's items avoids that),
//! and `first` does the same on a left spine. `set_text` (O(old * new) LCS table on the differing middle), the YATA engine and the causal buffer's
//! retry loop are not O(log n). Tombstones stay one treap node each: run-length compaction is applied to the WIRE form only.
//! This is basic Fugue, not FugueMax. FugueMax orders right-side siblings by their right origins (reverse order, ids break ties) and is the variant
//! the paper proves "maximally non-interleaving"; basic Fugue may interleave more than necessary where some interleaving is unavoidable.
//! Read: Fugue paper https://arxiv.org/abs/2305.00583 ; Yjs https://github.com/yjs/yjs ; YATA paper "Near Real-Time Peer-to-Peer Shared Editing on Extensible Data Types" (title only, not fetched).
//! TRY NEXT:
//!   - [S] `Treap::insert_at` uses random priorities from `Treap::rng`. Feed it sorted positions (always append) and print the tree height with `Treap::height`: why does it stay O(log n)?
//!   - [S] In `Yata::integrate`, delete the `before.contains(&other.lo)` branch and run `convergence_suite::<Yata>`: which seed diverges first, and what does that teach about the rule?
//!   - [M] Predict, then measure: change `batch_runs` to also merge a run when `side == 0` chains (backward typing). Does `overhead_report` improve, and why can Fugue not store backward typing as one run?
//!   - [M] Make `FugueDoc::last` O(1) by caching the last node per subtree root and invalidating it in `apply_ins`; keep `treap_vs_vec_oracle` and the convergence suite green.
//!   - [A] PROJECT: ship the ops of a `Peer` over the length-prefixed protocol from `record_batch_codec` and store the treap state with the snapshot idea of `crdt_todo_app_no_db`, so a restarted editor resumes without a database.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: engine (what both engines share), treap (the index), fugue and yata (the two
// engines), diff (the LCS diff behind set_text), peer (what an editor calls: causal delivery, undo and redo,
// set_text), then wire (the wire encodings).
mod diff; // LCS diff with prefix and suffix trimming
mod engine; // ids, ops, anchors and the Engine trait
mod fugue; // Fugue on the treap
mod peer; // causal buffer, undo and redo, the diff adapter
mod treap; // the order-statistic treap in an arena
mod wire; // naive vs run-length wire encoding
mod yata; // the YATA (Yjs) integrate rule on a flat Vec

pub mod checks;
