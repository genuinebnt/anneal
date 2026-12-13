# Common database bugs and the tests that catch them (recipe 4209)

Thirteen classic bugs. Each is a small component in two versions: `check(false)` is correct, `check(true)` has the bug
planted, and the check is the test that catches it. `tests/catalog.rs` asserts that every check passes on the correct
version and fails on the buggy one, so none of them is a test that can never fail.

Run: `cargo test --release -p cb-dbtest-bug-catalog -- --nocapture` (the second test prints each failure message).

| Bug | Technique that catches it | How it shows up |
|---|---|---|
| lost update | all interleavings of two transactions | two counters incremented, one increment missing |
| resurrected delete | model comparison after compaction | a deleted row comes back after maintenance |
| off-by-one range | boundary keys against a model | a scan returns one row too many or too few at the edge |
| NULL equals NULL in a join | three-valued logic, hand cases | rows with a missing key join each other |
| sum overflow | boundary values against a wide oracle | a total goes negative on big data |
| non-idempotent redo | apply recovery twice | a crash during recovery double-applies changes |
| torn write undetected | truncate at every byte | a half-written record is read as real data |
| ack before fsync | crash after every acknowledged operation | a committed write vanishes after power loss |
| slot reuse (ABA) | stale handle after free and reuse | an old reference reads another row's data |
| midpoint overflow | boundary sizes of the index type | binary search loops or panics on large arrays |
| key encoding order | encode then compare bytes against values | negative numbers sort after positive in an index |
| stale cache | model comparison with deletes between reads | a read returns a value that was deleted |
| split loses a key | conservation invariant | a key vanishes when a page splits |

## How to use it

Read `src/bugs.rs` one entry at a time. For each, first predict which input finds the bug, then read the check and compare.
Notice the habits that repeat: boundary values (`MIN`, `MAX`, the edge of a range, length 0 and 1), a slow oracle beside the
clever code, every interleaving or every crash point instead of a few, and an invariant that does not care how the code
works (nothing lost, nothing duplicated, order preserved).

## Questions

1. Which of these bugs would a model-based random test find without being told about it, and which need a hand-written case?
2. Pick `ack before fsync`. How would you find it in a real engine with a fault-injecting file system?
3. Add a fourteenth bug from your own experience, with a correct version, a buggy version and a check. Does the check fail
   with a message that names the input?

## What this does not do

Each bug is a toy. The real versions hide inside large code, which is why the other crates in this track test whole
systems. The names are the real classes: Postgres, SQLite, RocksDB and others have shipped each of them (from memory, UNVERIFIED).
