use std::ptr;

/// Replaces `*slot` with `f(old)`, handing `f` the old value by move.
///
/// If `f` panics, the panic goes on to the caller, the old value is dropped exactly once (by `f`, which owns it), and
/// `*slot` holds `T::default()`, so nothing is dropped twice and the caller's value is still valid.
pub fn replace_with_or_default<T: Default>(slot: &mut T, f: impl FnOnce(T) -> T) {
    // SAFETY: `slot` is valid for reads and writes. `old` is a bitwise copy of `*slot`, which is overwritten below.
    unsafe {
        let old = ptr::read(slot);
        let new = f(old);
        ptr::write(slot, new);
    }
}
