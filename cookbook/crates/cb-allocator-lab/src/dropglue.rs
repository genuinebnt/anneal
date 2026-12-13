//! What runs when a value goes away, and how to take control of it.
//!
//! **Drop glue** is the code the compiler writes to destroy a value: it calls the type's `Drop::drop` if there is one, then
//! drops each field, in declaration order. Locals drop in the reverse of the order they were declared. A type with no
//! destructor and no fields that need one has no drop glue at all, and `std::mem::needs_drop::<T>()` says so, which is what
//! lets a `Vec<u32>` free without visiting any element.
//!
//! The tools for taking control are `mem::forget` and `ManuallyDrop` (do not run it), `drop_in_place` (run it where it
//! sits), and `Box::leak` with `Box::from_raw` (give up ownership, then take it back).

use std::cell::{Cell, RefCell};
use std::mem::{ManuallyDrop, MaybeUninit};
use std::rc::Rc;

/// A value that records, in a shared log, when it is dropped.
pub struct Noisy {
    pub name: &'static str,
    log: Rc<RefCell<Vec<&'static str>>>,
}

impl Noisy {
    pub fn new(name: &'static str, log: &Rc<RefCell<Vec<&'static str>>>) -> Noisy {
        Noisy { name, log: log.clone() }
    }
}

impl Drop for Noisy {
    fn drop(&mut self) {
        self.log.borrow_mut().push(self.name);
    }
}

pub type Log = Rc<RefCell<Vec<&'static str>>>;

pub fn new_log() -> Log {
    Rc::new(RefCell::new(Vec::new()))
}

/// Two fields, dropped in declaration order after the struct's own destructor.
pub struct Pair {
    pub first: Noisy,
    pub second: Noisy,
}

/// The order of destruction: three locals, then a struct. Returns the log.
pub fn drop_order() -> Vec<&'static str> {
    let log = new_log();
    {
        let _a = Noisy::new("a", &log);
        let _b = Noisy::new("b", &log);
        let _p = Pair { first: Noisy::new("p.first", &log), second: Noisy::new("p.second", &log) };
        let _c = Noisy::new("c", &log);
    }
    let out = log.borrow().clone();
    out
}

/// `mem::forget` skips the destructor. The value's resources are leaked, which is safe (it cannot cause undefined
/// behaviour) but wasteful. Returns how many drops ran.
pub fn forget_skips_the_destructor() -> usize {
    let log = new_log();
    let n = Noisy::new("n", &log);
    std::mem::forget(n);
    let drops = log.borrow().len();
    drops
}

/// `ManuallyDrop` holds a value and does not drop it. The caller drops it explicitly, once, or never.
pub fn manually_drop_then_drop() -> (usize, usize) {
    let log = new_log();
    let mut m = ManuallyDrop::new(Noisy::new("m", &log));
    let before = log.borrow().len();
    // SAFETY: `m` is dropped exactly once here and never used again.
    unsafe { ManuallyDrop::drop(&mut m) };
    let after = log.borrow().len();
    (before, after)
}

/// Gives up ownership of a heap value as a raw pointer, then takes it back and lets it drop. Between the two calls the
/// value is leaked on purpose, as an FFI callback holding a `void*` would hold it.
pub fn leak_and_reclaim() -> (usize, usize) {
    let log = new_log();
    let raw: *mut Noisy = Box::into_raw(Box::new(Noisy::new("boxed", &log)));
    let while_leaked = log.borrow().len();
    // SAFETY: `raw` came from `Box::into_raw` and has not been freed or aliased mutably since.
    drop(unsafe { Box::from_raw(raw) });
    let after = log.borrow().len();
    (while_leaked, after)
}

/// A fixed-capacity array that is only partly initialized. `Drop` drops exactly the initialized prefix, so a panic while
/// filling it neither leaks the elements already written nor drops uninitialized ones.
pub struct PartialArray<T, const N: usize> {
    items: [MaybeUninit<T>; N],
    len: usize,
}

impl<T, const N: usize> Default for PartialArray<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> PartialArray<T, N> {
    pub fn new() -> Self {
        PartialArray { items: [const { MaybeUninit::uninit() }; N], len: 0 }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, v: T) -> Result<(), T> {
        if self.len == N {
            return Err(v);
        }
        self.items[self.len].write(v);
        self.len += 1;
        Ok(())
    }

    pub fn as_slice(&self) -> &[T] {
        // SAFETY: the first `len` slots were initialized by `push` and are never uninitialized again.
        unsafe { std::slice::from_raw_parts(self.items.as_ptr() as *const T, self.len) }
    }
}

impl<T, const N: usize> Drop for PartialArray<T, N> {
    fn drop(&mut self) {
        // SAFETY: the first `len` slots are initialized, each exactly once, and `drop_in_place` runs each destructor once.
        unsafe { std::ptr::drop_in_place(std::ptr::slice_from_raw_parts_mut(self.items.as_mut_ptr() as *mut T, self.len)) };
    }
}

/// Fills a `PartialArray` from `make`, which panics on its `fail_at`-th call. Returns how many values were created and how
/// many were dropped after the panic was caught: they must be equal, or the array leaked or double-dropped.
pub fn fill_with_panic(n: usize, fail_at: usize) -> (usize, usize) {
    let created = Rc::new(Cell::new(0usize));
    let dropped = Rc::new(Cell::new(0usize));
    struct Counted(Rc<Cell<usize>>);
    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let (c, d) = (created.clone(), dropped.clone());
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let mut a: PartialArray<Counted, 8> = PartialArray::new();
        for i in 0..n {
            if i == fail_at {
                panic!("make failed");
            }
            c.set(c.get() + 1);
            let _ = a.push(Counted(d.clone()));
        }
    }));
    assert_eq!(r.is_err(), fail_at < n);
    (created.get(), dropped.get())
}

/// Which types have drop glue.
pub fn needs_drop_table() -> Vec<(&'static str, bool)> {
    use std::mem::needs_drop;
    vec![
        ("u64", needs_drop::<u64>()),
        ("[u8; 64]", needs_drop::<[u8; 64]>()),
        ("&String", needs_drop::<&String>()),
        ("Box<u8>", needs_drop::<Box<u8>>()),
        ("String", needs_drop::<String>()),
        ("Vec<u32>", needs_drop::<Vec<u32>>()),
        ("(u8, String)", needs_drop::<(u8, String)>()),
        ("Rc<u8>", needs_drop::<Rc<u8>>()),
        ("ManuallyDrop<String>", needs_drop::<ManuallyDrop<String>>()),
        ("Option<Box<u8>>", needs_drop::<Option<Box<u8>>>()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locals_drop_in_reverse_and_fields_in_declaration_order() {
        assert_eq!(drop_order(), vec!["c", "p.first", "p.second", "b", "a"]);
    }

    #[test]
    fn forget_leaks_and_manually_drop_runs_the_destructor_once_on_request() {
        assert_eq!(forget_skips_the_destructor(), 0);
        assert_eq!(manually_drop_then_drop(), (0, 1));
    }

    #[test]
    fn a_leaked_box_is_not_dropped_until_it_is_reclaimed() {
        assert_eq!(leak_and_reclaim(), (0, 1));
    }

    #[test]
    fn a_panic_while_filling_neither_leaks_nor_double_drops() {
        for fail_at in 0..10 {
            let (created, dropped) = fill_with_panic(8, fail_at);
            assert_eq!(created, dropped, "fail_at {fail_at}");
        }
        let (c, d) = fill_with_panic(8, 100);
        assert_eq!((c, d), (8, 8));
    }

    #[test]
    fn the_array_refuses_past_its_capacity_and_returns_the_value() {
        let mut a: PartialArray<String, 2> = PartialArray::new();
        assert!(a.push("x".into()).is_ok() && a.push("y".into()).is_ok());
        assert_eq!(a.push("z".into()), Err("z".to_string()));
        assert_eq!(a.as_slice(), &["x".to_string(), "y".to_string()]);
    }

    #[test]
    fn only_types_that_own_something_need_drop() {
        let t = needs_drop_table();
        let get = |n: &str| t.iter().find(|r| r.0 == n).unwrap().1;
        assert!(!get("u64") && !get("[u8; 64]") && !get("&String") && !get("ManuallyDrop<String>"));
        assert!(get("Box<u8>") && get("String") && get("Vec<u32>") && get("(u8, String)") && get("Rc<u8>") && get("Option<Box<u8>>"));
    }
}
