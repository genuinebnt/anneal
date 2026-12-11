Write a counting allocator and `measure(f)`, which runs `f` and returns its result with an `Allocs`:
how many allocations `f` made and how many bytes they asked for.

- `alloc` counts one allocation of `layout.size()` bytes.
- `realloc` counts one allocation of `new_size` bytes. A `Vec` that grows is one allocation per growth.
- `dealloc` counts nothing.
- Only the calling thread counts. Work done by other threads while `f` runs is not part of its result.

The starter forwards every call to `System` and reports zeros. The `#[global_allocator]` is already in
place. Everything the tests allocate goes through yours.
