//! Type erasure by hand, and what it costs against `dyn`, an enum, and generics.
//!
//! Type erasure forgets a value's type and keeps what is needed to use it: a pointer to the value and a table of functions that
//! know the type. That is a trait object. [`Erased`] builds one by hand: a data pointer and a `&'static VTable` with a call, a
//! drop, a size and an alignment, written as plain function pointers.
//!
//! The comparison is a list of shapes and a sum of their areas, five ways:
//!
//! * generics over one concrete type: the compiler sees the whole loop, inlines `area`, and can vectorize it;
//! * an enum and a `match`: no indirection, the compiler sees every case;
//! * `Box<dyn Area>` holding one type: an indirect call, always to the same place, so the CPU predicts it;
//! * `Box<dyn Area>` holding four types in random order: the call target changes, and a wrong prediction costs about 15 cycles;
//! * the same four types sorted by type: the target repeats in runs, and prediction recovers.

use crate::ns_per;
use std::hint::black_box;
use std::ptr::NonNull;

pub trait Area {
    fn area(&self) -> u64;
}

#[derive(Clone, Copy)]
pub struct Square(pub u64);
#[derive(Clone, Copy)]
pub struct Rect(pub u64, pub u64);
#[derive(Clone, Copy)]
pub struct Tri(pub u64, pub u64);
#[derive(Clone, Copy)]
pub struct Circle(pub u64);

impl Area for Square {
    fn area(&self) -> u64 {
        self.0 * self.0
    }
}
impl Area for Rect {
    fn area(&self) -> u64 {
        self.0 * self.1
    }
}
impl Area for Tri {
    fn area(&self) -> u64 {
        self.0 * self.1 / 2
    }
}
impl Area for Circle {
    fn area(&self) -> u64 {
        3 * self.0 * self.0
    }
}

#[derive(Clone, Copy)]
pub enum Shape {
    Square(Square),
    Rect(Rect),
    Tri(Tri),
    Circle(Circle),
}

impl Area for Shape {
    #[inline]
    fn area(&self) -> u64 {
        match self {
            Shape::Square(s) => s.area(),
            Shape::Rect(s) => s.area(),
            Shape::Tri(s) => s.area(),
            Shape::Circle(s) => s.area(),
        }
    }
}

pub struct VTable {
    call: unsafe fn(*const ()) -> u64,
    drop: unsafe fn(*mut ()),
    size: usize,
    align: usize,
}

trait HasVTable {
    const VT: VTable;
}

impl<T: Area> HasVTable for T {
    const VT: VTable = VTable {
        // SAFETY (both): `p` was made from a `Box<T>` by `Erased::new` for this very `T`.
        call: |p| unsafe { (*(p as *const T)).area() },
        drop: |p| unsafe { drop(Box::from_raw(p as *mut T)) },
        size: std::mem::size_of::<T>(),
        align: std::mem::align_of::<T>(),
    };
}

/// A hand-made `Box<dyn Area>`: 16 bytes, a data pointer and a table.
pub struct Erased {
    ptr: NonNull<()>,
    vt: &'static VTable,
}

impl Erased {
    pub fn new<T: Area + 'static>(v: T) -> Erased {
        let ptr = Box::into_raw(Box::new(v)) as *mut ();
        // SAFETY: `Box::into_raw` never returns null, even for a zero-sized `T` (it returns a dangling, aligned pointer).
        Erased { ptr: unsafe { NonNull::new_unchecked(ptr) }, vt: &<T as HasVTable>::VT }
    }
    #[inline]
    pub fn area(&self) -> u64 {
        // SAFETY: `ptr` and `vt` were made together for the same `T` and `ptr` is live until `drop`.
        unsafe { (self.vt.call)(self.ptr.as_ptr()) }
    }
    pub fn size(&self) -> usize {
        self.vt.size
    }
    pub fn align(&self) -> usize {
        self.vt.align
    }
}

impl Drop for Erased {
    fn drop(&mut self) {
        // SAFETY: the table's drop was made for the type behind `ptr`, and this runs once.
        unsafe { (self.vt.drop)(self.ptr.as_ptr()) };
    }
}

/// The mix of shapes: `n` of them, kind chosen at random, or sorted by kind.
pub fn make_kinds(n: usize, sorted: bool) -> Vec<u8> {
    let mut r = perf_measure::rng::Rng(21);
    let mut k: Vec<u8> = (0..n).map(|_| r.below(4) as u8).collect();
    if sorted {
        k.sort_unstable();
    }
    k
}

fn make(kind: u8, i: u64) -> Shape {
    match kind {
        0 => Shape::Square(Square(i % 100 + 1)),
        1 => Shape::Rect(Rect(i % 90 + 1, i % 70 + 1)),
        2 => Shape::Tri(Tri(i % 80 + 1, i % 60 + 1)),
        _ => Shape::Circle(Circle(i % 50 + 1)),
    }
}

pub fn shapes(kinds: &[u8]) -> Vec<Shape> {
    kinds.iter().enumerate().map(|(i, &k)| make(k, i as u64)).collect()
}

pub fn boxed(kinds: &[u8]) -> Vec<Box<dyn Area>> {
    shapes(kinds)
        .into_iter()
        .map(|s| -> Box<dyn Area> {
            match s {
                Shape::Square(x) => Box::new(x),
                Shape::Rect(x) => Box::new(x),
                Shape::Tri(x) => Box::new(x),
                Shape::Circle(x) => Box::new(x),
            }
        })
        .collect()
}

pub fn erased(kinds: &[u8]) -> Vec<Erased> {
    shapes(kinds)
        .into_iter()
        .map(|s| match s {
            Shape::Square(x) => Erased::new(x),
            Shape::Rect(x) => Erased::new(x),
            Shape::Tri(x) => Erased::new(x),
            Shape::Circle(x) => Erased::new(x),
        })
        .collect()
}

pub fn sum_generic<T: Area>(xs: &[T]) -> u64 {
    xs.iter().map(|x| x.area()).fold(0u64, u64::wrapping_add)
}

pub fn sum_boxed(xs: &[Box<dyn Area>]) -> u64 {
    xs.iter().map(|x| x.area()).fold(0u64, u64::wrapping_add)
}

pub fn sum_erased(xs: &[Erased]) -> u64 {
    xs.iter().map(|x| x.area()).fold(0u64, u64::wrapping_add)
}

pub struct Row {
    pub name: &'static str,
    pub ns_per_item: f64,
}

/// All the variants on `n` items, with the same total checked across the ones that hold the same shapes.
pub fn compare(n: usize) -> Vec<Row> {
    let one_kind = vec![0u8; n];
    let random = make_kinds(n, false);
    let sorted = make_kinds(n, true);
    let squares: Vec<Square> = (0..n as u64).map(|i| Square(i % 100 + 1)).collect();
    let e_random = shapes(&random);
    let e_sorted = shapes(&sorted);
    let b_one = boxed(&one_kind);
    let b_random = boxed(&random);
    let b_sorted = boxed(&sorted);
    let h_random = erased(&random);
    let h_one = erased(&one_kind);
    let want = sum_generic(&e_random);
    assert_eq!(sum_boxed(&b_random), want);
    assert_eq!(sum_erased(&h_random), want);
    assert_eq!(sum_boxed(&b_sorted), sum_generic(&shapes(&sorted)));
    assert_eq!(sum_boxed(&b_one), sum_generic(&squares));
    let t = |f: &mut dyn FnMut() -> u64| ns_per(n as f64, || black_box(f()));
    vec![
        Row { name: "generic over one type (Square)", ns_per_item: t(&mut || sum_generic(black_box(&squares))) },
        Row { name: "enum, four shapes at random", ns_per_item: t(&mut || sum_generic(black_box(&e_random))) },
        Row { name: "enum, four shapes sorted", ns_per_item: t(&mut || sum_generic(black_box(&e_sorted))) },
        Row { name: "Box<dyn>, one type", ns_per_item: t(&mut || sum_boxed(black_box(&b_one))) },
        Row { name: "Box<dyn>, four types sorted", ns_per_item: t(&mut || sum_boxed(black_box(&b_sorted))) },
        Row { name: "Box<dyn>, four types at random", ns_per_item: t(&mut || sum_boxed(black_box(&b_random))) },
        Row { name: "hand-made Erased, one type", ns_per_item: t(&mut || sum_erased(black_box(&h_one))) },
        Row { name: "hand-made Erased, four types at random", ns_per_item: t(&mut || sum_erased(black_box(&h_random))) },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn erased_matches_dyn_on_every_kind() {
        let kinds = make_kinds(2000, false);
        let (b, e) = (boxed(&kinds), erased(&kinds));
        for (x, y) in b.iter().zip(&e) {
            assert_eq!(x.area(), y.area());
        }
    }

    #[test]
    fn erased_is_the_size_of_a_fat_pointer_and_records_the_type() {
        assert_eq!(std::mem::size_of::<Erased>(), std::mem::size_of::<Box<dyn Area>>());
        assert_eq!(std::mem::size_of::<Erased>(), 16);
        assert_eq!(Erased::new(Rect(1, 2)).size(), 16);
        assert_eq!(Erased::new(Square(3)).size(), 8);
        assert_eq!(Erased::new(Square(3)).align(), 8);
    }

    #[test]
    fn dropping_an_erased_value_runs_its_destructor_exactly_once() {
        struct Counted(Rc<Cell<u32>>);
        impl Area for Counted {
            fn area(&self) -> u64 {
                1
            }
        }
        impl Drop for Counted {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let n = Rc::new(Cell::new(0));
        {
            let a = Erased::new(Counted(n.clone()));
            let b = Erased::new(Counted(n.clone()));
            assert_eq!(a.area() + b.area(), 2);
            assert_eq!(n.get(), 0);
        }
        assert_eq!(n.get(), 2);
    }

    #[test]
    fn a_zero_sized_type_works() {
        struct Unit;
        impl Area for Unit {
            fn area(&self) -> u64 {
                9
            }
        }
        let e = Erased::new(Unit);
        assert_eq!((e.size(), e.area()), (0, 9));
        drop(e);
    }

    #[test]
    fn the_enum_and_the_generic_agree_with_the_boxed_sum() {
        let kinds = make_kinds(1000, true);
        assert_eq!(sum_generic(&shapes(&kinds)), sum_boxed(&boxed(&kinds)));
    }
}
