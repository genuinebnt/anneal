A server needs a scratch buffer per request, and allocating one each time is slow. `Pool<T>` keeps idle
objects for reuse.

- `get()` returns a guard that holds an idle object, or builds one with `make` if none is idle.
- Dropping the guard first runs `reset` on the object, then makes it idle again.
- `detach()` keeps the object for good: it is not returned to the pool.
- `idle()` is the number of objects waiting, and `created()` is how many times `make` has run.

The starter builds a new object on every `get` and never takes one back. The tests check the counts, that
returned buffers come back empty with their capacity, and that after a warm-up the pool allocates nothing.
