An `Rcu<T>` holds a value that many threads read and a few replace. `read()` returns an `Arc<T>`: a snapshot
that stays the same however many updates follow. `update(f)` stores `f(&current)` as the next version.

The starter keeps the whole value behind one `Mutex` and holds it while `f` runs, so a slow update stops every
reader. Fix it so that:

- A reader never waits for a running `f`. `f` can take a second.
- A reader never waits for an old version to be dropped. Dropping a `T` can be slow too.
- Updates still take turns: `f` sees the result of the update before it, and no update is lost.
- `f` runs exactly once per update. If it panics, the value stays as it was, and later updates and reads work.
- A snapshot a reader holds stays valid and unchanged, and its memory is freed when the last holder drops it.

The tests time the slowest `read` while a slow `f` runs and while a slow `Drop` runs, and need it under 150 ms.
