//! RECIPE 238 (patterns): undo/redo for a text editor: command, memento, persistent rope, piece table and undo tree, tested against a model
//! LEVEL: advanced
//! Use in: editors, drawing tools, form builders, spreadsheets, any app with history; also persistent data structures and version control ideas.   Run: cargo run --release -p cb-undo-redo-editors
//!
//! Five ways to remember the past, all behind one `Editor` trait and all checked against a deliberately naive MODEL
//! (a vector of full document states plus a cursor into it), so any disagreement points at the design, not at the test.
//! (a) COMMAND: each edit stores its inverse (insert <-> delete with the removed text). Tiny entries, but every operation
//!     needs a correct inverse, and undo replays work. Consecutive typing is COALESCED into one undo step (a burst of
//!     adjacent inserts, capped at 16 chars), as users expect; any undo/redo or non-adjacent edit ends the burst.
//! (b) MEMENTO: copy the whole document per step. Trivial and obviously correct, but cost is O(document) per entry.
//! (c) PERSISTENT: the document is an immutable rope of `Arc` nodes. An edit rebuilds only the path to the change and
//!     SHARES everything else, so a snapshot is one pointer copy and entries cost O(log n) new nodes (sharing is asserted
//!     with `Arc::ptr_eq` and strong counts). This is the idea behind persistent vectors and git trees.
//! (d) PIECE TABLE: the original text and an append-only add buffer never change; the document is a list of (buffer, start,
//!     len) pieces. Edits touch O(pieces) and undo restores an older piece list; text is never copied or moved.
//! (e) UNDO TREE: history is a tree. Undo then a new edit creates a BRANCH instead of discarding the redo stack, and any
//!     state can be reached (goto = undo to the common ancestor, then redo down the other branch); nothing is ever lost.
//! Properties (20k seeded random sequences): undo followed by redo is the identity; any edits followed by undoing everything
//! returns the initial text and redoing everything returns the final text; every design equals the model after every step.
//! COMMON USES: text and code editors (VS Code uses a piece-tree buffer; Vim has an undo tree), Photoshop-style history,
//! CAVEAT: the piece-table design here snapshots by CLONING the whole piece vector, so its per-history-entry memory is larger than the memento in the printed table. A production piece table shares structure (persistent tree) or stores deltas, which is what makes it cheap; read the table as "naive snapshots", not as a verdict on piece tables.
//! collaborative editing (operations have inverses), Emacs undo, database transactions (savepoints), game save states.
//! Read: https://refactoring.guru/design-patterns/command , https://en.wikipedia.org/wiki/Piece_table ,
//! https://www.finseth.com/craft/ and https://docs.rs/im (persistent collections in Rust)

// Read the modules in this order: ops (what every design shares), then the five designs from simplest to richest:
// command, memento, rope (persistent), piece (piece table) and tree (undo tree). The model they are all checked
// against, the random workload and the demos live in `checks/`.
mod command; // (a) the command pattern: every edit stores its inverse
mod memento; // (b) the memento: a whole-document copy per step
mod ops; // Op, its inverse, the typing-burst rule and the Editor trait
mod piece; // (d) the piece table over an immutable and an append-only buffer
mod rope; // (c) the persistent rope with structural sharing
mod tree; // (e) the undo tree: branches instead of a lost redo stack

pub mod checks;

/// The seeded xorshift generator for the random histories.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}
