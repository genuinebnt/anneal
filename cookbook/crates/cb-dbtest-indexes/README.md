# cb-dbtest-indexes

How to test an index: a disk B+tree, a copy-on-write B+tree and compressed bitmaps. The systems under test are
`cb-disk-btree-on-buffer-pool`, `cb-cow-btree` and `cb-hash-and-bitmap-indexes`. Seven test shapes, each a file in `tests/`.

## Run it

From the `cookbook/` folder:

```sh
cargo test --release -p cb-dbtest-indexes
cargo test --release -p cb-dbtest-indexes --test decoder_fuzz -- --nocapture   # prints the fuzz counts (and panic messages from the finding)
```

## Reading order

| File | Shape |
|---|---|
| `src/lib.rs` | `IxOp`, the model (`BTreeMap`), and `run_btree`: answers and structure checked after every operation. |
| `tests/btree_model.rs` | Model-based testing with a structural checker and a shrinker. |
| `tests/btree_math.rs` | Mathematical properties: height and fill bounds, page conservation, an algebraic law, and a bound restated independently of the checker. |
| `tests/btree_crash.rs` | Crash at every recorded event, with torn log tails; recovery must show a prefix of the operations. |
| `tests/cow_snapshots.rs` | Snapshot isolation of a copy-on-write tree, and exact page accounting. |
| `tests/bitmap_laws.rs` | Compressed bitmaps against a `Vec<bool>` oracle, then the laws of set algebra. |
| `tests/hash_model.rs` | One generic model test for two hash indexes (extendible and linear) over awkward key sets. |
| `tests/btree_fuzz.rs` | The disk B-tree's pages: every single bit flip of every page must be an error from `BTree::try_open`, never a panic; noise; a torn page repaired from the log. Found that these pages had no checksum (now a CRC in each page header). |
| `tests/decoder_fuzz.rs` | Fuzzing what is read from disk: noise, and a valid file with flipped bits. Found a bug, now a regression test. |

## Three promises, three kinds of check

An index promises **answers** (`get` and `range` equal a sorted map), **structure** (nodes sorted and within fill bounds, all leaves at
one depth, separators bounding their children) and **cost** (height about log of the size). The model test checks the first two
after every operation, not just at the end: a bug that heals itself by the final scan is found at the step that introduced it.
The math tests check the third.

### The structural checker is part of the tree

`BTree::check` walks the whole tree. PostgreSQL ships the same idea as a contrib module (`amcheck`'s `bt_index_check`), SQLite as
`PRAGMA integrity_check`, InnoDB as `CHECK TABLE` (all from memory, UNVERIFIED). Write the checker first, call it after every
operation in every test. It is the cheapest oracle you will ever have, because it needs no model.

### Mathematics: bounds that must hold

With leaves holding at least `ceil(L/2)` entries, `n` entries need at most `n / ceil(L/2)` leaves. With internal nodes having at least
2 children, height is at most `2 + log2(leaves)`. The test inserts 2,000 keys in ascending, descending, "organ pipe" and random order
(the orders that unbalance naive trees) and asserts both bounds. Then it checks **conservation**: insert 500 keys, delete them all, the
tree is empty and every page is back on the free list; refilling does not grow the file by more than 10%.

**An independent check.** `check` uses the tree's own `min_leaf`. If that function is wrong (say it returns 1), the checker agrees with
the bug. `the_fill_bound_is_checked_independently_of_the_checker` restates the bound from the definition. Mutation result below.

### Crash at every event

`MemStorage::recording()` remembers every page write and log append. `crash_at(i, torn)` rebuilds the disk as a crash just before
event `i` would leave it, with `torn` bytes of the unsynced log tail surviving. The test crashes at every event with three tear
lengths, runs recovery, runs `check`, and demands the content be the state after operation `k` where `returned <= k <= returned + 1`
(not less than what had been acknowledged, not more than what had begun). Note the subtlety: a remove of an absent key emits no
events and leaves the state unchanged, so several prefixes share one state; the assertion asks "is there a k in range with this
state", not "which k". The first version of this test failed on exactly that.

### Snapshot isolation of a copy-on-write tree

Hold a snapshot, keep writing, release other snapshots so pages are recycled, and assert every held snapshot still equals the model
as it was when taken. `Db::check` accounts for every page after each commit.

### Algebraic laws

A compressed bitmap is a set. Tests: equality with a `Vec<bool>` for AND, OR, AND-NOT, NOT and count, at lengths around the 63-bit
group (1, 62, 63, 64, 125...127) where padding bugs live; then commutativity, associativity, distributivity, idempotence, double
negation, De Morgan, and inclusion-exclusion `|A or B| + |A and B| = |A| + |B|`. Generators mix dense, sparse, long-run and
boundary-aligned inputs, because compression bugs sit where runs meet.

### Fuzzing a decoder: finding a bug, pinning it, fixing it

Anything read from disk is untrusted. The test feeds `Db::open` pure noise (200 files), flips bits in the checksummed meta pages
(1,000 files), and flips bits in the tree pages. **The first run found a real bug**: tree-page flips panicked in about 2% of trials,
because a flipped child pointer was followed to a page that does not exist, or a page of unknown kind hit a `panic!` in `decode`.
Tree pages had no checksum.

The fix, in `cb-cow-btree`: every tree and freelist page now carries a checksum in its header, and `Db::open` walks the whole tree
and freelist and checks every page (range, checksum, kind, entry count, key order, depth) before it trusts any of them. The
fuzz test is now a regression test (`flips_in_tree_pages_never_panic_and_are_detected`). A second test goes further and flips **every
single bit of every page**: a live page must reject all 2,048 flips (padding bytes included), and the pages whose flips are
accepted must be exactly the pages no version reaches. Between the discovery and the fix the test was a **characterization test**
(it asserted the panic still happened); that is the right way to hold a bug you are not fixing yet.

## Break it yourself (mutation results)

| Change | Where | Caught by |
|---|---|---|
| `not` uses a universe one bit too large | `Wah::not` | both bitmap tests |
| Off-by-one in the last group mask | `Wah::ones` | both bitmap tests |
| `or` computed as xor | `Wah::or` | both bitmap tests |
| Reuse a page although a reader holds it | `Txn::alloc` | `old_snapshots_never_change_and_pages_are_never_leaked` |
| Minimum leaf fill 1 instead of `ceil(L/2)` | `BTree::min_leaf` | only `the_fill_bound_is_checked_independently_of_the_checker`; the model test, the checker and the first math tests all **passed** (the checker shares the constant) |
| Recovery skips a page whose lsn equals the record's (`<=` to `<`) | `BTree::recover` | **survived**: `MemStorage` tears the log but not page writes, so no test here makes a page with a new header and an old body. `cb-crash-consistency-fault-fs` and `cb-full-page-writes-pitr` model torn pages. |

## Real systems, mapped (from memory, UNVERIFIED)

| Idea here | In real systems |
|---|---|
| Structural checker | PostgreSQL `amcheck` (`bt_index_check`, `bt_index_parent_check`); SQLite `PRAGMA integrity_check`; InnoDB `CHECK TABLE`. |
| Model + random operations | SQLite fuzzers and `testfixture` scripts that compare b-tree behaviour; LevelDB/RocksDB tests against `std::map` models. |
| Crash at every event | SQLite's crash test VFS; PostgreSQL's `recovery` TAP tests restart a node after `pg_ctl stop -m immediate`. |
| Characterization tests | "Golden master" tests in legacy code bases; here used to pin a known gap. |

## Questions you should now be able to answer

1. Why call the checker after every operation, not once at the end?
2. State the height and fill bounds of a B+tree with leaf capacity `L`. Why do ascending inserts test them?
3. Why can a checker that shares a constant with the code miss a bug in that constant? How did the test fix that?
4. A crash recovered to prefix `k`. What range may `k` lie in, and why a range, not equality?
5. Name three set-algebra laws and a bug each would catch in a compressed bitmap.
6. What is a characterization test, and when do you write one?
7. Why test lengths 62, 63 and 64 for a bitmap with 63-bit groups?

## What this does not do

- No concurrent operations on the trees (`cb-dbtest-transactions` has threads and histories).
- No torn page writes (see the survivor above).
- The hash indexes get one generic model test (`hash_model.rs`); their directory-doubling and split-pointer internals are exercised only through that trait.
