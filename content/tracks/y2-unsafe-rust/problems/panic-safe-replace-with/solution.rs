use std::ptr;

/// Puts a default value back into the slot if `f` unwinds.
struct Restore<'a, T: Default> {
    slot: &'a mut T,
    done: bool,
}

impl<T: Default> Drop for Restore<'_, T> {
    fn drop(&mut self) {
        if !self.done {
            // SAFETY: `*self.slot` is a bitwise copy of a value that `f` owns and is dropping while it unwinds, so it must
            // not be dropped again: `ptr::write` overwrites it without running its destructor.
            unsafe { ptr::write(self.slot, T::default()) };
        }
    }
}

/// Replaces `*slot` with `f(old)`, handing `f` the old value by move.
///
/// If `f` panics, the panic goes on to the caller, the old value is dropped exactly once (by `f`, which owns it), and
/// `*slot` holds `T::default()`, so nothing is dropped twice and the caller's value is still valid.
pub fn replace_with_or_default<T: Default>(slot: &mut T, f: impl FnOnce(T) -> T) {
    // SAFETY: `slot` is valid for reads. `old` is a bitwise copy of `*slot`; until the write below, `*slot` must not be
    // dropped or read, and `Restore` is what makes that true if `f` unwinds.
    let old = unsafe { ptr::read(slot) };
    let mut restore = Restore { slot, done: false };
    let new = f(old);
    // SAFETY: the copy in `*restore.slot` was moved into `f` and is gone, so it is overwritten without a drop.
    unsafe { ptr::write(restore.slot, new) };
    restore.done = true;
}
