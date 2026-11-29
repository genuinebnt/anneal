//! RECIPE 5256 (interview): "implement it yourself" Rust questions: a registry of boxed closures, `Display` for an aligned matrix with multiplication and indexing, and operators for a Complex number.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_closures_and_operators
//! COMMON USES: command and plugin registries, pretty-printed tables, numeric types, library-style operator APIs.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 8 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch_cow_and_errors.rs (Q12-Q13).
//!
//! QUESTION BANK
//! Q14. Build a registry of named functions with `Box<dyn Fn>` / `Box<dyn FnMut>` and capturing closures. [Medium] [asked: common]
//! Q15. Implement `Display` for a matrix that respects precision and aligns columns, plus multiplication and indexing. [Medium] [asked: common]
//! Q16. Operator overloading for a Complex number: Add, Sub, Mul, Neg, AddAssign, scalar Mul both ways, and `Sum`. [Easy] [asked: very common]

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Index, IndexMut, Mul, Neg, Sub};
use std::rc::Rc;

// ---------------------------------------------------------------------------------------------------------------------
// Shared plumbing: seeded xorshift.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q14. A registry of named functions with `Box<dyn Fn>` / `Box<dyn FnMut>`.
// Closures each have a unique anonymous type, so a collection of different closures needs type erasure: `Box<dyn Fn(&[f64]) -> f64>`. The vtable gives
// one indirect call per use; the Box owns the captured environment. `Fn` can be called through `&self` (any number of times, shared), `FnMut` needs `&mut`
// (it mutates captured state), `FnOnce` consumes. Pick the most permissive trait for the CALLER of your API: accept `FnOnce` if you call once, `FnMut` if
// repeatedly, `Fn` only if you need shared calls (threads, reentrancy).
// Rust wrinkle: `register` takes a generic `F: Fn(..) + 'static` and boxes it (`Box::new(f)` unsizes to `dyn Fn`); `'static` because the box lives in the
// map (closures that borrow locals need a lifetime parameter on the registry, or `move`/clone their captures). `move` closures own their environment.
// Interviewer is testing: Fn/FnMut/FnOnce hierarchy, `dyn` vs generics (static vs dynamic dispatch, code size), captured state, the `'static` bound.
// Mistakes: `Vec<Fn(..)>` without a Box (unsized); `Box<dyn Fn>` where the closure mutates state (needs FnMut); forgetting `move` and borrowing a local.
// Follow-ups: callbacks with `Rc<RefCell<..>>` state, `Arc<dyn Fn + Send + Sync>` for threads, function pointers `fn(..)` (no captures, Copy).
// ---------------------------------------------------------------------------------------------------------------------
#[allow(clippy::type_complexity)] // the boxed closure types are the lesson, so they stay spelled out
struct Registry {
    pure: HashMap<String, Box<dyn Fn(&[f64]) -> f64>>,
    stateful: HashMap<String, Box<dyn FnMut() -> u32>>,
}
impl Registry {
    fn new() -> Self {
        Registry {
            pure: HashMap::new(),
            stateful: HashMap::new(),
        }
    }
    fn register<F: Fn(&[f64]) -> f64 + 'static>(&mut self, name: &str, f: F) {
        self.pure.insert(name.to_string(), Box::new(f));
    }
    fn register_counter<F: FnMut() -> u32 + 'static>(&mut self, name: &str, f: F) {
        self.stateful.insert(name.to_string(), Box::new(f));
    }
    fn call(&self, name: &str, args: &[f64]) -> Option<f64> {
        self.pure.get(name).map(|f| f(args))
    }
    fn tick(&mut self, name: &str) -> Option<u32> {
        self.stateful.get_mut(name).map(|f| f())
    }
}
fn q14() {
    let mut reg = Registry::new();
    reg.register("sum", |a| a.iter().sum());
    reg.register("max", |a| a.iter().copied().fold(f64::MIN, f64::max));
    let factor = 2.5;
    reg.register("scaled_sum", move |a| factor * a.iter().sum::<f64>()); // captures `factor` by move
    let offset = Rc::new(Cell::new(10.0));
    let o2 = offset.clone();
    // Rc is not Send but the registry is single-threaded, so this is fine; a Send registry would need Arc<Atomic..>
    reg.register("plus_offset", move |a| a.len() as f64 + o2.get());
    let mut n = 0;
    reg.register_counter("next_id", move || {
        n += 1; // FnMut: mutates its own captured state
        n
    });
    assert_eq!(reg.call("sum", &[1.0, 2.0, 3.0]), Some(6.0));
    assert_eq!(reg.call("max", &[1.0, 9.0, 3.0]), Some(9.0));
    assert_eq!(reg.call("scaled_sum", &[2.0, 2.0]), Some(10.0));
    assert_eq!(reg.call("plus_offset", &[0.0; 4]), Some(14.0));
    offset.set(100.0); // shared captured state is visible through the closure
    assert_eq!(reg.call("plus_offset", &[]), Some(100.0));
    assert_eq!(reg.call("nope", &[]), None);
    assert_eq!(
        (reg.tick("next_id"), reg.tick("next_id"), reg.tick("zzz")),
        (Some(1), Some(2), None)
    );
    let mut r = Rng(0x1414_0000_BBBB_1414);
    for _ in 0..2000 {
        let xs: Vec<f64> = (0..1 + r.range(8)).map(|_| r.range(100) as f64).collect();
        assert_eq!(reg.call("sum", &xs), Some(xs.iter().sum::<f64>()));
        assert_eq!(
            reg.call("max", &xs),
            Some(xs.iter().cloned().fold(f64::MIN, f64::max))
        );
        assert_eq!(
            reg.call("scaled_sum", &xs),
            Some(2.5 * xs.iter().sum::<f64>())
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q15. `Display` for a matrix, plus multiplication and indexing.
// `fmt::Display::fmt(&self, f)` writes into the `Formatter`; `f.precision()` and `f.width()` carry the caller's `{:.2}` / `{:8}` request, so a good impl
// honours them (format each cell with the requested precision, right-align per column). Build rows from per-column widths computed first. `Index<(usize,
// usize)>` makes `m[(i, j)]` work; multiplication is the i-k-j triple loop on a flat row-major `Vec<f64>` (cache-friendly: the inner loop walks contiguous
// memory in both the result and the right operand).
// Rust wrinkle: `write!(f, ...)` returns `fmt::Result` and `?` propagates it; use `f.pad` for string-like cells so width/fill flags work; do not
// `println!` inside Display. `impl Mul for &Matrix` avoids moving operands. Const generics (`Matrix<const R: usize, const C: usize>`) can enforce
// dimension compatibility at compile time; the runtime version panics on mismatch.
// Interviewer is testing: Formatter API knowledge, trait impls for ergonomics (Index, Mul, Display), loop order and complexity O(n^3), panics vs `Result`.
// Mistakes: trailing newline from Display; ignoring precision; recomputing widths per row (ragged columns); `&Matrix * &Matrix` impl on the owned type only.
// Follow-ups: transpose and blocked multiplication, Strassen, const-generic dimensions, `IndexMut`, `Debug` vs `Display`, `Matrix::from_rows` with `TryFrom`.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, PartialEq, Debug)]
struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}
impl Matrix {
    fn new(rows: usize, cols: usize, data: Vec<f64>) -> Self {
        assert_eq!(
            data.len(),
            rows * cols,
            "data length must equal rows * cols"
        );
        Matrix { rows, cols, data }
    }
    fn identity(n: usize) -> Self {
        let mut m = Matrix::new(n, n, vec![0.0; n * n]);
        (0..n).for_each(|i| m[(i, i)] = 1.0);
        m
    }
}
impl Index<(usize, usize)> for Matrix {
    type Output = f64;
    fn index(&self, (i, j): (usize, usize)) -> &f64 {
        assert!(i < self.rows && j < self.cols, "matrix index out of bounds");
        &self.data[i * self.cols + j]
    }
}
impl IndexMut<(usize, usize)> for Matrix {
    fn index_mut(&mut self, (i, j): (usize, usize)) -> &mut f64 {
        assert!(i < self.rows && j < self.cols, "matrix index out of bounds");
        &mut self.data[i * self.cols + j]
    }
}
impl Mul for &Matrix {
    type Output = Matrix;
    fn mul(self, rhs: &Matrix) -> Matrix {
        assert_eq!(self.cols, rhs.rows, "dimension mismatch");
        let mut out = Matrix::new(self.rows, rhs.cols, vec![0.0; self.rows * rhs.cols]);
        for i in 0..self.rows {
            for k in 0..self.cols {
                let a = self.data[i * self.cols + k];
                for j in 0..rhs.cols {
                    out.data[i * rhs.cols + j] += a * rhs.data[k * rhs.cols + j];
                }
            }
        }
        out
    }
}
impl fmt::Display for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let prec = f.precision().unwrap_or(1);
        let cells: Vec<String> = self.data.iter().map(|v| format!("{v:.prec$}")).collect();
        let widths: Vec<usize> = (0..self.cols)
            .map(|j| {
                (0..self.rows)
                    .map(|i| cells[i * self.cols + j].len())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        for i in 0..self.rows {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "|")?;
            for j in 0..self.cols {
                write!(f, " {:>w$}", cells[i * self.cols + j], w = widths[j])?;
            }
            write!(f, " |")?;
        }
        Ok(())
    }
}
fn q15() {
    let m = Matrix::new(2, 3, vec![1.0, -2.5, 3.0, 10.0, 0.5, -7.25]);
    assert_eq!(m.to_string(), "|  1.0 -2.5  3.0 |\n| 10.0  0.5 -7.2 |"); // default precision 1 ("-7.25" rounds to even: -7.2)
    assert_eq!(
        format!("{m:.2}"),
        "|  1.00 -2.50  3.00 |\n| 10.00  0.50 -7.25 |"
    );
    assert_eq!(m[(1, 2)], -7.25);
    let sq = Matrix::new(2, 2, vec![1.0, 2.0, 3.0, 4.0]);
    assert_eq!((&sq * &sq).data, vec![7.0, 10.0, 15.0, 22.0]);
    let mut r = Rng(0x1515_FACE_0000_1515);
    for _ in 0..2000 {
        let (n, k, p) = (1 + r.range(4), 1 + r.range(4), 1 + r.range(4));
        let mk = |rows: usize, cols: usize, r: &mut Rng| {
            Matrix::new(
                rows,
                cols,
                (0..rows * cols).map(|_| r.range(7) as f64 - 3.0).collect(),
            )
        };
        let (a, b, c) = (mk(n, k, &mut r), mk(k, p, &mut r), mk(p, 2, &mut r));
        let prod = &a * &b;
        for i in 0..n {
            for j in 0..p {
                let want: f64 = (0..k).map(|t| a[(i, t)] * b[(t, j)]).sum(); // oracle: the textbook definition (small integers: exact in f64)
                assert_eq!(prod[(i, j)], want);
            }
        }
        assert_eq!(&(&a * &b) * &c, &a * &(&b * &c), "associativity");
        assert_eq!(&a * &Matrix::identity(k), a);
        let s = a.to_string();
        assert_eq!(s.lines().count(), n);
        assert!(!s.ends_with('\n'));
        assert!(
            s.lines()
                .all(|l| l.len() == s.lines().next().unwrap().len()),
            "columns are aligned"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q16. Operator overloading for a Complex number, with `Sum`.
// Each operator is a trait in `std::ops` (`Add::add`, `Mul::mul`, `Neg::neg`, `AddAssign::add_assign`). Implement them on the value type for `Copy` data
// (cheap), optionally also on references (`&a + &b`) for big types. Scalars on the left need an impl for the SCALAR type (`impl Mul<Complex> for i64`),
// which the orphan rule allows because `Complex` is local. `Sum` lets `iter.sum::<Complex>()` work: implement for owned and for `&Complex` items.
// Rust wrinkle: `Output` is an associated type so `Mul<i64> for Complex` and `Mul<Complex> for Complex` can differ; `impl<'a> Sum<&'a Complex>` needs the
// lifetime; `Sum` starts from the additive identity (`Complex::ZERO`) so an empty iterator sums to zero, not a panic.
// Interviewer is testing: the operator traits and associated types, orphan-rule awareness, `Copy` derive, `Sum`/`Product`, `Display` for output.
// Mistakes: implementing `Mul` with the wrong formula (re*re - im*im, re*im + im*re); forgetting `AddAssign` when `+=` is used; moving non-Copy operands out.
// Follow-ups: `Div` (conjugate trick), `PartialOrd` (complex numbers have none: say why), generic `Complex<T>` with `T: Add + Mul + ...`, `Product`.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Complex {
    re: i64,
    im: i64,
}
impl Complex {
    const ZERO: Complex = Complex { re: 0, im: 0 };
    const I: Complex = Complex { re: 0, im: 1 };
    fn new(re: i64, im: i64) -> Self {
        Complex { re, im }
    }
    fn norm_sqr(self) -> i64 {
        self.re * self.re + self.im * self.im
    }
    fn conj(self) -> Self {
        Complex {
            re: self.re,
            im: -self.im,
        }
    }
}
impl Add for Complex {
    type Output = Complex;
    fn add(self, o: Complex) -> Complex {
        Complex::new(self.re + o.re, self.im + o.im)
    }
}
impl Sub for Complex {
    type Output = Complex;
    fn sub(self, o: Complex) -> Complex {
        Complex::new(self.re - o.re, self.im - o.im)
    }
}
impl Mul for Complex {
    type Output = Complex;
    fn mul(self, o: Complex) -> Complex {
        Complex::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }
}
impl Mul<i64> for Complex {
    type Output = Complex;
    fn mul(self, k: i64) -> Complex {
        Complex::new(self.re * k, self.im * k)
    }
}
impl Mul<Complex> for i64 {
    type Output = Complex;
    fn mul(self, c: Complex) -> Complex {
        c * self
    } // scalar on the left: allowed because Complex is a local type
}
impl Neg for Complex {
    type Output = Complex;
    fn neg(self) -> Complex {
        Complex::new(-self.re, -self.im)
    }
}
impl AddAssign for Complex {
    fn add_assign(&mut self, o: Complex) {
        *self = *self + o;
    }
}
impl Sum for Complex {
    fn sum<I: Iterator<Item = Complex>>(iter: I) -> Complex {
        iter.fold(Complex::ZERO, |a, b| a + b)
    }
}
impl<'a> Sum<&'a Complex> for Complex {
    fn sum<I: Iterator<Item = &'a Complex>>(iter: I) -> Complex {
        iter.copied().sum()
    }
}
impl<'a> Add<&'a Complex> for &'a Complex {
    type Output = Complex;
    fn add(self, o: &Complex) -> Complex {
        *self + *o
    }
}
impl fmt::Display for Complex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.im < 0 {
            write!(f, "{}-{}i", self.re, -self.im)
        } else {
            write!(f, "{}+{}i", self.re, self.im)
        }
    }
}
#[allow(clippy::op_ref)] // `&a + &b` below tests the impl on references
fn q16() {
    assert_eq!(Complex::I * Complex::I, Complex::new(-1, 0));
    assert_eq!(
        Complex::new(1, 2) * Complex::new(3, 4),
        Complex::new(-5, 10)
    );
    assert_eq!(3 * Complex::new(1, -1), Complex::new(3, -3));
    assert_eq!((-Complex::new(2, 3)).to_string(), "-2-3i");
    assert_eq!(Complex::new(2, 3).to_string(), "2+3i");
    assert_eq!(
        Vec::<Complex>::new().into_iter().sum::<Complex>(),
        Complex::ZERO
    );
    let mut r = Rng(0x1616_7777_0000_1616);
    let rc = |r: &mut Rng| Complex::new(r.range(41) as i64 - 20, r.range(41) as i64 - 20);
    for _ in 0..2000 {
        let (a, b, c) = (rc(&mut r), rc(&mut r), rc(&mut r));
        assert_eq!(a + b, b + a);
        assert_eq!(a * b, b * a);
        assert_eq!((a * b) * c, a * (b * c));
        assert_eq!(a * (b + c), a * b + a * c, "distributive law");
        assert_eq!(a - b, a + -b);
        assert_eq!(
            (a * b).norm_sqr(),
            a.norm_sqr() * b.norm_sqr(),
            "|ab|^2 = |a|^2 |b|^2"
        );
        assert_eq!(a * a.conj(), Complex::new(a.norm_sqr(), 0));
        let v: Vec<Complex> = (0..r.range(10)).map(|_| rc(&mut r)).collect();
        let by_fold = v.iter().fold(Complex::ZERO, |acc, x| acc + *x);
        assert_eq!(v.iter().sum::<Complex>(), by_fold); // Sum<&Complex>
        assert_eq!(v.iter().copied().sum::<Complex>(), by_fold); // Sum<Complex>
        let mut acc = Complex::ZERO;
        v.iter().for_each(|x| acc += *x);
        assert_eq!(acc, by_fold);
        assert_eq!(&a + &b, a + b); // on purpose: this checks the `Add for &Complex` impl
    }
}

fn main() {
    q14();
    println!("Q14: ok");
    q15();
    println!("Q15: ok");
    q16();
    println!("Q16: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boxed_fnmut_keeps_its_captured_state_between_calls() {
        let mut reg = Registry::new();
        let mut n = 0;
        reg.register_counter("next", move || {
            n += 1;
            n
        });
        assert_eq!((reg.tick("next"), reg.tick("next")), (Some(1), Some(2)));
        assert_eq!(reg.tick("missing"), None);
        reg.register("len", |a| a.len() as f64);
        assert_eq!(reg.call("len", &[1.0, 2.0]), Some(2.0));
    }

    #[test]
    fn complex_operators_follow_the_algebra() {
        let a = Complex::new(1, 2);
        assert_eq!(2 * a, a * 2); // scalar on either side
        assert_eq!(-a + a, Complex::ZERO);
        assert_eq!(a * Complex::new(0, 1), Complex::new(-2, 1)); // i * (1 + 2i)
        assert_eq!(format!("{} {}", a, a.conj()), "1+2i 1-2i");
    }

    #[test]
    fn identity_times_a_matrix_is_the_matrix() {
        let m = Matrix::new(2, 3, vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        let p = &Matrix::identity(2) * &m;
        assert_eq!(p.to_string(), m.to_string());
        assert_eq!(p[(1, 2)], 6.0);
    }
}
