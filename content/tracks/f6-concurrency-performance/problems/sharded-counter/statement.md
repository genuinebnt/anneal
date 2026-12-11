Four threads add to one `AtomicU64`. Each add needs the cache line that holds it, so the line travels from core
to core, and four threads end up slower than one. Fix that, keeping the same API.

`Counter::new(shards)` makes a counter with `shards` slots (at least one: `new(0)` makes one). `add(n)` adds
to the calling thread's slot, and `get()` returns the sum of all slots. Threads take slots in turn, the first
time they add, so with at least as many slots as threads no two share one.

`add` takes `&self` and is called from many threads at once. The tests run four threads against your counter
and against the starter's single atomic, and need yours to be at least 2.5 times faster.
