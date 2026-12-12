`replace_with_or_default(slot, f)` moves the value out of `*slot`, passes it to `f` by value, and stores what `f`
returns. Moving out of a `&mut T` is not allowed in safe Rust, so it uses `ptr::read` and `ptr::write`.

It works until `f` panics. Then `f` drops the old value while it unwinds, and the caller drops it again when
its own `T` goes away: a double drop, which for a `Box` or a `Vec` is a double free.

Fix it so that if `f` panics:
- the panic still reaches the caller,
- the old value is dropped exactly once,
- `*slot` holds `T::default()`, a valid value that the caller can use or drop.

The tests use a type that records each drop, and catch the panic with `catch_unwind`.
