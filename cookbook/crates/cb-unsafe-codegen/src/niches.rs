//! Niches, `NonZero` handles and `Pin`.
//!
//! A **niche** is a bit pattern a type never uses. `&T` is never null, `NonZeroU32` is never 0, `bool` is never 2. The compiler stores
//! `None` in that pattern, so `Option<&T>` is the size of `&T`. A table of sizes below asserts which types have one.
//!
//! A table of 32 million optional indices shows what that is worth: `Option<u32>` is 8 bytes (a tag and a value), and
//! `Option<NonZeroU32>` is 4. A scan that is limited by memory runs twice as fast.
//!
//! **`Pin`** is a promise that a value will not move. A struct that holds a pointer into itself breaks if it moves, because the
//! pointer keeps the old address. Moving a value is a copy, and Rust moves freely; `Pin<Box<T>>` puts the value on the heap and does
//! not hand out `&mut T`, so it stays where it is. `PhantomPinned` makes the type `!Unpin`, so safe code cannot unpin it.

use std::marker::PhantomPinned;
use std::num::{NonZeroU32, NonZeroU64, NonZeroUsize};
use std::pin::Pin;
use std::ptr::NonNull;
use std::rc::Rc;

/// (type, size of T, size of Option<T>)
pub fn size_table() -> Vec<(&'static str, usize, usize)> {
    use std::mem::size_of as s;
    vec![
        ("u32", s::<u32>(), s::<Option<u32>>()),
        ("NonZeroU32", s::<NonZeroU32>(), s::<Option<NonZeroU32>>()),
        ("NonZeroU64", s::<NonZeroU64>(), s::<Option<NonZeroU64>>()),
        ("NonZeroUsize", s::<NonZeroUsize>(), s::<Option<NonZeroUsize>>()),
        ("&u8", s::<&u8>(), s::<Option<&u8>>()),
        ("&[u8] (a fat pointer)", s::<&[u8]>(), s::<Option<&[u8]>>()),
        ("Box<u8>", s::<Box<u8>>(), s::<Option<Box<u8>>>()),
        ("NonNull<u8>", s::<NonNull<u8>>(), s::<Option<NonNull<u8>>>()),
        ("*const u8", s::<*const u8>(), s::<Option<*const u8>>()),
        ("Rc<u8>", s::<Rc<u8>>(), s::<Option<Rc<u8>>>()),
        ("String", s::<String>(), s::<Option<String>>()),
        ("Vec<u8>", s::<Vec<u8>>(), s::<Option<Vec<u8>>>()),
        ("bool", s::<bool>(), s::<Option<bool>>()),
        ("Option<bool>", s::<Option<bool>>(), s::<Option<Option<bool>>>()),
        ("char", s::<char>(), s::<Option<char>>()),
        ("std::cmp::Ordering", s::<std::cmp::Ordering>(), s::<Option<std::cmp::Ordering>>()),
        ("(u8, bool)", s::<(u8, bool)>(), s::<Option<(u8, bool)>>()),
        ("u8", s::<u8>(), s::<Option<u8>>()),
    ]
}

/// A handle that is never zero, so `Option<Id>` is four bytes. Index `i` is stored as `i + 1`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Id(NonZeroU32);

impl Id {
    pub fn new(index: u32) -> Option<Id> {
        index.checked_add(1).and_then(NonZeroU32::new).map(Id)
    }
    pub fn index(self) -> u32 {
        self.0.get() - 1
    }
}

const _: () = assert!(std::mem::size_of::<Option<Id>>() == 4);
const _: () = assert!(std::mem::size_of::<Option<NonNull<u8>>>() == std::mem::size_of::<*const u8>());
const _: () = assert!(std::mem::size_of::<Option<Option<bool>>>() == 1);
const _: () = assert!(std::mem::size_of::<Pin<Box<u64>>>() == 8);

/// Sum of the present values in `xs`, treating `None` as absent. Two layouts of the same data.
pub fn sum_option_u32(xs: &[Option<u32>]) -> u64 {
    xs.iter().map(|x| x.map_or(0, |v| v as u64)).sum()
}

pub fn sum_option_nonzero(xs: &[Option<NonZeroU32>]) -> u64 {
    xs.iter().map(|x| x.map_or(0, |v| v.get() as u64)).sum()
}

/// `n` entries, about one in three `None`, in both layouts.
pub fn make_tables(n: usize) -> (Vec<Option<u32>>, Vec<Option<NonZeroU32>>) {
    let mut r = perf_measure::rng::Rng(9);
    let raw: Vec<u32> = (0..n).map(|_| if r.below(3) == 0 { 0 } else { (r.below(1 << 20) + 1) as u32 }).collect();
    (raw.iter().map(|&v| (v != 0).then_some(v)).collect(), raw.iter().map(|&v| NonZeroU32::new(v)).collect())
}

/// A struct with a pointer to one of its own fields. Only sound while it does not move.
pub struct SelfRef {
    pub data: [u8; 16],
    ptr: *const u8,
    _pin: PhantomPinned,
}

impl SelfRef {
    pub fn new(first: u8) -> Pin<Box<SelfRef>> {
        let mut b = Box::pin(SelfRef { data: [0; 16], ptr: std::ptr::null(), _pin: PhantomPinned });
        // SAFETY: we only write fields; the value is not moved out of the pin.
        let this = unsafe { b.as_mut().get_unchecked_mut() };
        this.data[0] = first;
        this.ptr = &this.data[0];
        b
    }

    /// Reads the first byte through the stored pointer.
    pub fn first_via_ptr(self: Pin<&Self>) -> u8 {
        // SAFETY: `ptr` was set to the address of `data[0]` inside this heap allocation, and a pinned value never moves.
        unsafe { *self.ptr }
    }

    pub fn ptr_is_self(&self) -> bool {
        std::ptr::eq(self.ptr, &self.data[0])
    }
}

/// The same shape without pinning, so it can be moved and its pointer goes stale.
pub struct Naive {
    pub data: [u8; 16],
    pub ptr: *const u8,
}

impl Naive {
    /// Builds the value and points `ptr` at its own `data`, then returns it. Returning is a move, so the pointer already names
    /// the local that was just left behind: it is stale before the caller sees it. This is the whole problem in one function.
    pub fn new(first: u8) -> Naive {
        let mut n = Naive { data: [0; 16], ptr: std::ptr::null() };
        n.data[0] = first;
        n.ptr = &n.data[0];
        n
    }

    /// Points `ptr` at `data` where the value now lives. Correct until the next move.
    pub fn init(&mut self) {
        self.ptr = &self.data[0];
    }

    pub fn ptr_is_self(&self) -> bool {
        std::ptr::eq(self.ptr, &self.data[0])
    }
}

/// `NonNull<T>` is covariant in `T`, like `&T`; `*mut T` is invariant, like `&mut T`.
///
/// ```
/// use std::ptr::NonNull;
/// fn shorten<'a>(p: NonNull<&'static str>) -> NonNull<&'a str> { p }
/// ```
///
/// The same with `*mut` is rejected:
///
/// ```compile_fail
/// fn shorten<'a>(p: *mut &'static str) -> *mut &'a str { p }
/// ```
pub fn variance_note() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_table_matches_what_the_docs_promise() {
        let t: std::collections::HashMap<_, _> = size_table().into_iter().map(|(n, a, b)| (n, (a, b))).collect();
        assert_eq!(t["u32"], (4, 8));
        assert_eq!(t["NonZeroU32"], (4, 4));
        assert_eq!(t["&u8"], (8, 8));
        assert_eq!(t["&[u8] (a fat pointer)"], (16, 16));
        assert_eq!(t["Box<u8>"], (8, 8));
        assert_eq!(t["Rc<u8>"], (8, 8));
        assert_eq!(t["String"], (24, 24));
        assert_eq!(t["bool"], (1, 1));
        assert_eq!(t["Option<bool>"], (1, 1));
        assert_eq!(t["char"], (4, 4));
        assert_eq!(t["std::cmp::Ordering"], (1, 1));
        // A raw pointer may be null, so it has no niche, and `u8` uses every bit pattern.
        assert_eq!(t["*const u8"], (8, 16));
        assert_eq!(t["u8"], (1, 2));
        assert_eq!(t["(u8, bool)"], (2, 2));
    }

    #[test]
    fn id_round_trips_and_rejects_the_largest_index() {
        for i in [0u32, 1, 1000, u32::MAX - 1] {
            assert_eq!(Id::new(i).unwrap().index(), i);
        }
        assert_eq!(Id::new(u32::MAX), None);
    }

    #[test]
    fn both_layouts_hold_the_same_data() {
        let (a, b) = make_tables(10_000);
        assert_eq!(sum_option_u32(&a), sum_option_nonzero(&b));
        assert!(a.iter().zip(&b).all(|(x, y)| *x == y.map(|v| v.get())));
        assert!(a.iter().filter(|x| x.is_none()).count() > 2000);
    }

    #[test]
    fn a_pinned_value_keeps_its_self_pointer_when_the_handle_moves() {
        let a = SelfRef::new(42);
        let mut v = vec![a];
        v.push(SelfRef::new(7));
        v.swap(0, 1);
        assert!(v.iter().all(|p| p.ptr_is_self()));
        assert_eq!(v[0].as_ref().first_via_ptr(), 7);
        assert_eq!(v[1].as_ref().first_via_ptr(), 42);
    }

    #[test]
    fn an_unpinned_value_loses_its_self_pointer_when_it_moves() {
        #[inline(never)]
        fn pass_through(n: Naive) -> Naive {
            std::hint::black_box(n)
        }
        let mut n = Naive { data: [1; 16], ptr: std::ptr::null() };
        n.init();
        assert!(n.ptr_is_self());
        let moved = pass_through(n);
        assert!(!moved.ptr_is_self(), "the pointer still names the old location");
    }

    #[test]
    fn a_constructor_that_returns_the_value_has_already_moved_it() {
        // The pointer was set inside `new`, then the value was moved out to the caller.
        assert!(!std::hint::black_box(Naive::new(1)).ptr_is_self());
    }
}
