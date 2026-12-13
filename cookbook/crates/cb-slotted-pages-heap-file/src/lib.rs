//! RECIPE 700 (database): slotted pages and a heap file: variable-length tuples, stable record ids, compaction, forwarding, overflow pages.
//! LEVEL: advanced
//! Use in: row-store storage engines, anything that keeps variable-length records in fixed-size disk blocks.   Run: cargo run --release -p cb-slotted-pages-heap-file
//! COMMON USES: the heap files of PostgreSQL (line pointers + tuples in 8 KiB pages, TOAST for big values), the page format of
//! SQLite and InnoDB (a cell/record pointer array in a page), SQL Server (forwarded records), and the "record id = (page, slot)"
//! convention every secondary index in a row store stores as its payload.
//! Course: CMU 15-445 Intro to Database Systems, Lecture 03 (Database Storage I: pages, slotted pages, heap files, tuple layout).
//!
//! WHAT: a DBMS stores tuples in fixed-size PAGES (here 512 bytes, so tests hit every corner; real engines use 4-16 KiB).
//! A SLOTTED PAGE has a small header, a SLOT ARRAY growing from the front and tuple bytes growing from the back; the free
//! space is the gap in the middle. A slot is `(offset, len)`; the record id `Rid = (page_id, slot_id)` names a tuple forever,
//! so an index may keep it. The page may move tuple bytes around (COMPACTION) as long as the slot keeps pointing at them.
//!
//! HOW (page): header `[checksum u32 | page_id u32 | kind u8 | pad | nslots u16 | free_end u16 | live_bytes u16]`.
//! `live_bytes` makes FREE-SPACE ACCOUNTING exact and O(1): `free = PAGE - HEADER - 4*nslots - live_bytes`. Deleting a tuple
//! zeroes its slot (a TOMBSTONE that insert reuses, so rids of other tuples never shift) and leaves a hole; when an insert
//! fits in total free space but not in the contiguous gap, the page compacts itself (slides tuples to the back, slot ids and
//! therefore rids unchanged). A checksum over the page catches torn or rotted pages on read.
//! HOW (updates): a record is `[tag | ...]` padded to 9 bytes minimum so it can always be overwritten by a pointer.
//!   Inline(0): the data. Forward(1): `(page, slot)` of the real data, a Moved(3) record in some other page; Overflow(2): the
//!   length and first page of a chain of OVERFLOW pages for values over 120 bytes (PostgreSQL's TOAST idea). An update first
//!   tries in place (shrink, or grow after compaction); failing that, it relocates the data and leaves a FORWARD pointer in
//!   the original slot, so the rid never changes; the next update collapses or re-points the pointer (never a chain of two).
//! HOW (heap file): the pages of a table plus a PAGE DIRECTORY with the free bytes of each page (a free-space map) so insert
//! finds a page with room without any IO. The alternatives are measured too: a LINKED LIST of pages (walk and read pages
//! until one fits: O(pages) IO per insert) and APPEND-ONLY (only ever look at the last page: never reuses freed space).
//! Storage is a `PageStore` trait with a counted in-memory disk and a real temp file using positional IO (`read_at`).
//!
//! VERIFIED: 30k seeded random insert/delete/update/read operations against a `HashMap<Rid, Vec<u8>>` model; after every
//! op the touched page is checked (tuples never overlap and stay inside the data area, `free` and `live_bytes` equal a
//! recomputation, the directory entry equals the page) and periodically the whole file (every forward pointer targets a
//! Moved record, every overflow page is reachable exactly once, a full scan equals the model). The same workload on the
//! file-backed store must give byte-identical results to the in-memory store, and a flipped byte must fail the checksum.
//!
//! Read: https://15445.courses.cs.cmu.edu/fall2024/slides/03-storage1.pdf (CMU 15-445 storage lecture),
//! https://www.postgresql.org/docs/current/storage-page-layout.html (PostgreSQL page layout) and
//! https://www.postgresql.org/docs/current/storage-toast.html (TOAST: oversized values out of line)

// Read the modules in this order: page (one slotted page), store (where pages live), record (record ids and what a
// slot holds), heap (the heap file: placement, updates, overflow chains) and invariants (what the model test checks).
// Each one uses only the modules before it.
mod heap; // the heap file: directory, placement, forward pointers, overflow pages
mod invariants; // page and file invariants, space accounting
mod page; // the slotted page: slots, tombstones, compaction, checksum
mod record; // Rid, and inline / forward / overflow / moved records
mod store; // PageStore: a counted memory disk and a real file

pub mod checks;
