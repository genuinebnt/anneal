//! RECIPE 6453 (language): implementing the std traits, part 5: operators and I/O (`Add`/`Sum`/`Product`, `io::Read`/`io::Write`)
//! LEVEL: intermediate
//! Use in: numeric newtypes, in-memory byte sources and sinks, test doubles for sockets and files.   Run: cargo run --release --example implementing_std_traits_operators_and_io
#![allow(dead_code)]
//!
//! WHAT: part 5 of the std traits tour (part 1 is `implementing_std_traits.rs`). Operators: `Add` for owned and
//! borrowed values, and `Sum` and `Product` so `.sum()` and `.product()` work, with their identity and associativity
//! laws. I/O: an in-memory pipe that implements `Write` and `Read`, so `writeln!`, `read_to_end`, `io::copy` and
//! `BufReader::lines` all work on it.
//! WHY: users of your type expect `a + b`, `.iter().sum()` and the std I/O adapters to work. The `Read` contract is
//! "some bytes", not "all bytes", and code that forgets it breaks on short reads.
//! HOW: every section prints a line and asserts the law, including seeded random tests (xorshift, no deps).
//!
//! COMMON USES: numeric newtypes (money, units), in-memory buffers for tests.
//!
//! Read: The Rust API Guidelines, Interoperability https://rust-lang.github.io/api-guidelines/interoperability.html
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::iter::{Product, Sum};
use std::ops::{Add, Mul};

/// Tiny seeded xorshift64 generator so the random tests are reproducible without dependencies.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 10. Operators: Add, Sum, Product
// ---------------------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Money(i64); // cents
impl Add for Money {
    type Output = Money;
    fn add(self, o: Money) -> Money {
        Money(self.0 + o.0)
    }
}
impl<'a> Add<&'a Money> for Money {
    type Output = Money;
    fn add(self, o: &Money) -> Money {
        self + *o
    }
}
// Sum needs an identity (Default/zero); implement for owned and borrowed items so `.iter().sum()` and `.into_iter().sum()` both work.
impl Sum for Money {
    fn sum<I: Iterator<Item = Money>>(iter: I) -> Money {
        iter.fold(Money(0), Add::add)
    }
}
impl<'a> Sum<&'a Money> for Money {
    fn sum<I: Iterator<Item = &'a Money>>(iter: I) -> Money {
        iter.fold(Money(0), Add::add)
    }
}
#[derive(Debug, Clone, Copy, PartialEq)]
struct Factor(f64);
impl Mul for Factor {
    type Output = Factor;
    fn mul(self, o: Factor) -> Factor {
        Factor(self.0 * o.0)
    }
}
impl Product for Factor {
    fn product<I: Iterator<Item = Factor>>(iter: I) -> Factor {
        iter.fold(Factor(1.0), Mul::mul) // identity of multiplication
    }
}

fn operator_demo() {
    let mut rng = Rng(1);
    let xs: Vec<Money> = (0..300)
        .map(|_| Money(rng.below(10_000) as i64 - 5_000))
        .collect();
    let total: Money = xs.iter().sum();
    assert_eq!(total, xs.iter().copied().sum::<Money>());
    assert_eq!(total, Money(xs.iter().map(|m| m.0).sum()));
    // laws: identity and associativity
    assert_eq!(
        Vec::<Money>::new().into_iter().sum::<Money>(),
        Money::default()
    );
    let (a, b, c) = (xs[0], xs[1], xs[2]);
    assert_eq!((a + b) + c, a + (b + c));
    assert_eq!(
        Vec::<Factor>::new().into_iter().product::<Factor>(),
        Factor(1.0)
    );
    let p: Factor = [Factor(2.0), Factor(3.0), Factor(0.5)]
        .into_iter()
        .product();
    assert_eq!(p, Factor(3.0));
    println!(
        "10. operators: sum of 300 Money = {:?}, product = {:?}",
        total, p
    );
}

// ---------------------------------------------------------------------------------------------------------------
// 11. io::Write / io::Read for an in-memory type
// ---------------------------------------------------------------------------------------------------------------

/// FIFO byte pipe: write at the back, read from the front. Handy as a test double for a socket.
#[derive(Default)]
struct Pipe {
    buf: VecDeque<u8>,
}
impl Write for Pipe {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend(data);
        Ok(data.len()) // we always accept everything; real sinks may return less, which is why write_all exists
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(()) // nothing is buffered below us
    }
}
impl Read for Pipe {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = out.len().min(self.buf.len());
        for (slot, byte) in out.iter_mut().zip(self.buf.drain(..n)) {
            *slot = byte;
        }
        Ok(n) // Ok(0) means EOF, so only return 0 when the buffer is empty or `out` is
    }
}

fn io_demo() {
    let mut p = Pipe::default();
    writeln!(p, "line one").unwrap(); // Write gives write!/writeln!/write_all/by_ref for free
    write!(p, "line {}", "two\nthree").unwrap();
    // tiny reads must still reassemble the stream: the Read contract is "some bytes", not "all bytes"
    let mut small = [0u8; 3];
    let mut got = Vec::new();
    let first = p.read(&mut small).unwrap();
    got.extend_from_slice(&small[..first]);
    assert_eq!(first, 3);
    p.read_to_end(&mut got).unwrap(); // Read gives read_to_end/read_to_string/bytes/take/chain
    assert_eq!(String::from_utf8(got).unwrap(), "line one\nline two\nthree");
    assert_eq!(p.read(&mut small).unwrap(), 0, "drained pipe reports EOF");

    // compose with std adapters: BufReader::lines over our Read, and io::copy between two Pipes
    let mut src = Pipe::default();
    for i in 0..5 {
        writeln!(src, "row {i}").unwrap();
    }
    let mut dst = Pipe::default();
    let copied = io::copy(&mut src, &mut dst).unwrap();
    assert_eq!(copied, 30);
    let lines: Vec<String> = BufReader::new(dst).lines().map(Result::unwrap).collect();
    assert_eq!(lines, ["row 0", "row 1", "row 2", "row 3", "row 4"]);
    println!(
        "11. io: Pipe works with writeln!, read_to_end, io::copy and BufReader::lines ({copied} bytes)"
    );
}

fn main() {
    operator_demo();
    io_demo();
    println!("all trait laws verified");
}
