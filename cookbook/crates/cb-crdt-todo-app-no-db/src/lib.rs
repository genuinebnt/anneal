//! RECIPE 800 (distributed): an offline-first collaborative TODO list with NO database: composed CRDTs + three list orderings (RGA, Logoot/LSEQ, Fugue).
//! LEVEL: intermediate
//! Use in: any app where every device keeps its own full copy and syncs peer to peer.   Run: cargo run --release -p cb-crdt-todo-app-no-db
//! COMMON USES: offline-first note/todo/task apps, local-first software (Automerge, Yjs, Ink & Switch research), collaborative lists in design tools.
//! Course: Weidner & Kleppmann, "The Art of the Fugue: Minimizing Interleaving in Collaborative Text Editing"; Kleppmann "Designing Data-Intensive Applications" ch. 5 (leaderless replication).
//!
//! WHAT: replicas keep ALL state in memory and sync over a simulated network that loses, duplicates, reorders and partitions
//! messages. State is a composition of CRDTs:
//!  * items: an OR-Set style "alive" flag (add tags + observed-remove set) with an ADD-WINS or REMOVE-WINS policy (`Policy`),
//!  * per-field registers: `title`/`due` are LWW registers stamped with a hybrid logical clock (`Hlc`), `done` is a multi-value
//!    register (concurrent true/false both survive, read policy = "done wins"),
//!  * a PN-counter of completion events (increment on done, decrement on un-done); it counts EVENTS, so under concurrent toggles
//!    it can differ from "how many items are done": the demo prints both,
//!  * ORDER of items: a sequence CRDT behind one trait `Seq`, implemented three ways: RGA, Logoot/LSEQ position ids, and Fugue.
//! HOW (replication): every local change is an `Op` stamped with a dot (replica, seq) and its causal dependencies (a version
//! vector). Delivery goes through a CAUSAL BUFFER (an op waits until its origin's previous op and every dep were delivered; duplicates
//! are dropped by the version vector). Sync is delta-state: replica A sends B only the ops B's version vector lacks.
//! HOW (the three orders): RGA/Fugue store a tree (each node names its parent), Logoot stores a dense position id per element.
//! In every case the visible order is a pure function of the SET of nodes, so merge = set union and the three CRDT laws
//! (commutative, associative, idempotent) are tested directly on `Doc::merge`.
//!  * Fugue (Weidner et al.): to insert after visible element L: if L has no right child, become L's right child, otherwise become
//!    a LEFT child of the next node in the full (tombstones included) traversal. Siblings sort by id. This keeps one author's run contiguous.
//!    This is BASIC Fugue, not FugueMax: FugueMax orders right-side siblings by their right origins (reverse order, ids break ties) and is the
//!    variant the paper proves "maximally non-interleaving"; basic Fugue may interleave more than necessary where some interleaving is unavoidable.
//!  * RGA: insert after L; siblings with the same origin sort newest-first by a Lamport timestamp. Typing BACKWARDS interleaves.
//!  * Logoot/LSEQ: a position is a path of (digit, site, counter); allocate between neighbours with boundary strategies. Concurrent runs interleave.
//! HOW (garbage collection): a tombstone is removable once its delete is CAUSALLY STABLE (every replica reported a version vector covering it) AND
//! this replica has delivered everything those reports cover (otherwise a concurrent op that names the tombstone as origin could still be in flight).
//! RGA and Logoot satisfy this per tombstone. Fugue may name a tombstone as `rightOrigin` even after seeing its delete, so its tombstones are only
//! collected at a BARRIER (all replicas identical, nothing in flight); we do that explicitly. Tags of the OR-sets are collected the same way.
//! SNAPSHOT: `Replica::save`/`load` use a hand-written binary format (magic, LEB128 varints, length-prefixed strings, FNV checksum).
//! Honest limits: snapshots do not contain the op log (restart only when your local ops are already replicated); GC'd state must not be
//! state-merged with un-GC'd old states (tag removal assumes op-based delivery); only the happy path of Fugue's published proofs is exercised here.
//! Read: Fugue paper https://arxiv.org/abs/2305.00583 ; "A Conflict-Free Replicated JSON Datatype" https://arxiv.org/abs/1608.03960 ; https://crdt.tech
//! TRY NEXT:
//!   - [S] In `Policy::RemoveWins` a concurrent edit does not resurrect a deleted item. Add a third policy "last-writer-wins by Hlc" in `Item::alive` and extend `add_wins_vs_remove_wins` to show three outcomes.
//!   - [S] Predict, then measure: change `Rng::chance` drop rate in `Sim::send` from 10% to 60%. How many extra drain rounds does `Sim::drain` need and why does the final state not change?
//!   - [M] Replace `Logoot::alloc`'s boundary strategy with uniform random choice and rerun `interleave_stats`: does the interleaved fraction go up or down, and why?
//!   - [M] Make `Replica::gc` collect Fugue tombstones without the barrier by also recording `rightOrigin` in `TNode` and keeping tombstones that any live node references; which invariant do you need from `deliver_ready`?
//!   - [A] PROJECT: put this replica behind the framed protocol of `record_batch_codec` (ops as records, checksum per batch) and gossip membership with `swim_gossip` so `Replica::peers` is discovered rather than fixed.
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules from the bottom up: ids (dots and version vectors), registers (the HLC, LWW, and one item's
// fields), codec (the snapshot's bytes), seq (the three list orderings), doc (the whole todo document), and replica
// (local edits, sync, garbage collection, save and load).
mod codec; // varints, strings, the reader, the checksum
mod doc; // items + list + counter: ops, apply, merge, view, encode
mod ids; // dots, version vectors, the seeded generator
mod registers; // HLC, LWW register, add-wins / remove-wins, Item
mod replica; // causal delivery, delta sync, causal-stability GC, snapshots
mod seq; // the Seq trait: RGA, Fugue, Logoot

pub mod checks;
