//! RECIPE 5255 (interview): "implement it yourself" Rust questions: a `Cow`-like enum that allocates only when it must, and an error enum with `From`, `Display`, `Error::source` and `?`.
//! LEVEL: advanced
//! Use in: Rust interviews that ask you to rebuild a std type, and as a tour of where `unsafe` is justified (every unsafe block here has a SAFETY comment).   Run: cargo run --release --example implement_std_from_scratch_cow_and_errors
//! COMMON USES: zero-copy normalisation, functions that return `Cow<str>`, library error types, `Box<dyn Error>` at the top level.
#![allow(dead_code)]
//! Read: https://rust-unofficial.github.io/too-many-lists/ , https://doc.rust-lang.org/nomicon/vec/vec.html , https://doc.rust-lang.org/nomicon/arc-mutex/arc.html
//! Part 7 of 8 of the "implement it yourself" questions. Before: implement_std_from_scratch_spinlock_and_scope.rs (Q10-Q11). Next: implement_std_from_scratch_closures_and_operators.rs (Q14-Q16).
//!
//! QUESTION BANK
//! Q12. Implement a `Cow`-like enum that allocates only when it must. [Medium] [asked: common]
//! Q13. Design an error enum with `From`, `Display`, `Error::source`, and use it with `?` (including into `Box<dyn Error>`). [Medium] [asked: very common]

use std::error::Error;
use std::fmt;
use std::num::ParseIntError;
use std::ops::Deref;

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
// Q12. Implement a `Cow`-like enum that allocates only when it must.
// `MyCow<'a, B>` is either `Borrowed(&'a B)` or `Owned(B::Owned)` (`str`/`String`, `[T]`/`Vec<T>`, `Path`/`PathBuf`). Reads go through `Deref`
// (borrowed: the reference; owned: `Borrow::borrow`). The first write calls `to_mut()`, which converts Borrowed into Owned ONCE (clone-on-write) and
// returns `&mut B::Owned`. `into_owned` yields the owned value, cloning only if still borrowed. Typical use: a function that usually returns its input
// unchanged (no allocation) and allocates only when it actually modifies it.
// Rust wrinkle: the `ToOwned` trait links the unsized borrowed type to its owned type (`<str as ToOwned>::Owned = String`), and `B: ?Sized` is needed to
// allow `str`/`[T]`. `if let Borrowed(b) = *self` copies the `&B` out (references are Copy) so the following assignment `*self = Owned(..)` is allowed.
// Interviewer is testing: ToOwned vs Clone, `?Sized`, lazy cloning, and API design (functions returning `Cow<str>`).
// Mistakes: always allocating (defeats the point); `Borrowed` returned with a lifetime tied to a temporary; assuming `Cow` is only for strings.
// Follow-ups: `Cow<'static, str>` for config keys; `Cow<[T]>`; serde's `#[serde(borrow)]`; comparing Cow with &str.
// ---------------------------------------------------------------------------------------------------------------------
enum MyCow<'a, B: ?Sized + ToOwned + 'a> {
    Borrowed(&'a B),
    Owned(<B as ToOwned>::Owned),
}
impl<B: ?Sized + ToOwned> MyCow<'_, B> {
    fn is_borrowed(&self) -> bool {
        matches!(self, MyCow::Borrowed(_))
    }
    fn to_mut(&mut self) -> &mut <B as ToOwned>::Owned {
        if let MyCow::Borrowed(b) = *self {
            *self = MyCow::Owned(b.to_owned()); // the one and only allocation
        }
        match self {
            MyCow::Owned(o) => o,
            MyCow::Borrowed(_) => unreachable!("converted above"),
        }
    }
    fn into_owned(self) -> <B as ToOwned>::Owned {
        match self {
            MyCow::Borrowed(b) => b.to_owned(),
            MyCow::Owned(o) => o,
        }
    }
}
impl<B: ?Sized + ToOwned> Deref for MyCow<'_, B>
where
    B::Owned: std::borrow::Borrow<B>,
{
    type Target = B;
    fn deref(&self) -> &B {
        match self {
            MyCow::Borrowed(b) => b,
            MyCow::Owned(o) => std::borrow::Borrow::<B>::borrow(o),
        }
    }
}
/// Collapse runs of spaces; returns the input untouched (no allocation) when there is nothing to collapse.
fn collapse_spaces(s: &str) -> MyCow<'_, str> {
    if !s.contains("  ") {
        return MyCow::Borrowed(s);
    }
    let mut out = MyCow::Borrowed(s);
    let o = out.to_mut();
    while o.contains("  ") {
        *o = o.replace("  ", " ");
    }
    out
}
fn q12() {
    let c = collapse_spaces("no change");
    assert!(c.is_borrowed() && &*c == "no change");
    let c = collapse_spaces("a   b    c");
    assert!(!c.is_borrowed());
    assert_eq!(c.into_owned(), "a b c");
    let mut v: MyCow<[i32]> = MyCow::Borrowed(&[1, 2, 3]);
    assert_eq!(v.len(), 3); // Deref to [i32]
    v.to_mut().push(4);
    assert_eq!(&*v, &[1, 2, 3, 4]);
    let mut r = Rng(0x1212_AAAA_0000_1212);
    for _ in 0..2000 {
        let s: String = (0..r.range(15))
            .map(|_| [' ', ' ', 'a', 'b'][r.range(4)])
            .collect();
        let mut want = s.clone();
        while want.contains("  ") {
            want = want.replace("  ", " ");
        }
        let got = collapse_spaces(&s);
        assert_eq!(got.is_borrowed(), want == s, "{s:?}");
        if got.is_borrowed() {
            assert_eq!(
                got.as_ptr(),
                s.as_ptr(),
                "borrowed means the very same bytes"
            );
        }
        assert_eq!(&*got, want.as_str());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q13. Design an error enum with `From`, `Display`, `Error::source`, and use `?`.
// One enum per module/crate lists the failure modes. `impl From<ParseIntError> for ConfigError` is what lets `?` convert automatically (`?` calls
// `From::from` on the error). `Display` is the human message; `std::error::Error` makes the type interoperable (`Box<dyn Error>`, anyhow) and its
// `source()` exposes the underlying cause so reporters can print the chain. Library crates: a typed enum (callers can match; thiserror generates
// the boilerplate). Applications: `Box<dyn Error>`/anyhow (just propagate and report).
// Rust wrinkle: `?` in a function returning `Result<T, Box<dyn Error>>` converts ANY `E: Error + 'static` via `From<E> for Box<dyn Error>`. `From` cannot
// add context (the key name): use `map_err` with a variant that carries it. Keep `source` returning `Some(&self.0)` for wrapped causes, `None` for leaves.
// Interviewer is testing: `From` + `?` desugaring, `Display` vs `Debug`, `source` chains, enum vs trait object trade-offs.
// Mistakes: stringly-typed errors (`Result<T, String>`) that callers cannot match on; `unwrap` in library code; forgetting `Error::source`; implementing
// `Display` by calling `{:?}`.
// Follow-ups: `#[non_exhaustive]`, `thiserror`/`anyhow`, `Error::downcast_ref`, error codes for FFI, backtraces.
// ---------------------------------------------------------------------------------------------------------------------
#[derive(Debug)]
enum ConfigError {
    MissingEquals,
    BadKey(String),
    Int(ParseIntError),
    OutOfRange { key: String, value: i64 },
}
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::MissingEquals => write!(f, "line has no '='"),
            ConfigError::BadKey(k) => write!(f, "invalid key {k:?}"),
            ConfigError::Int(e) => write!(f, "bad integer: {e}"),
            ConfigError::OutOfRange { key, value } => {
                write!(f, "{key} = {value} is outside 0..=1000")
            }
        }
    }
}
impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            ConfigError::Int(e) => Some(e), // the underlying cause
            _ => None,
        }
    }
}
impl From<ParseIntError> for ConfigError {
    fn from(e: ParseIntError) -> Self {
        ConfigError::Int(e)
    }
}
fn parse_line(line: &str) -> Result<(String, i64), ConfigError> {
    let (k, v) = line.split_once('=').ok_or(ConfigError::MissingEquals)?;
    let key = k.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ConfigError::BadKey(key.to_string()));
    }
    let value: i64 = v.trim().parse()?; // ParseIntError -> ConfigError via From
    if !(0..=1000).contains(&value) {
        return Err(ConfigError::OutOfRange {
            key: key.to_string(),
            value,
        });
    }
    Ok((key.to_string(), value))
}
fn sum_config(text: &str) -> Result<i64, Box<dyn Error>> {
    let mut total = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        total += parse_line(line)?.1; // ConfigError -> Box<dyn Error>
    }
    if total == 0 {
        return Err("config sums to zero".into()); // &str -> Box<dyn Error>
    }
    Ok(total)
}
fn q13() {
    assert_eq!(parse_line(" port = 80 ").unwrap(), ("port".to_string(), 80));
    assert!(matches!(
        parse_line("port 80"),
        Err(ConfigError::MissingEquals)
    ));
    assert!(matches!(parse_line("po rt=1"), Err(ConfigError::BadKey(_))));
    let e = parse_line("port=eighty").unwrap_err();
    assert!(e.to_string().starts_with("bad integer:") && e.source().is_some());
    assert_eq!(
        parse_line("n=5000").unwrap_err().to_string(),
        "n = 5000 is outside 0..=1000"
    );
    assert_eq!(sum_config("a=1\n\nb=2").unwrap(), 3);
    let err = sum_config("a=1\nb=x").unwrap_err();
    assert!(err.downcast_ref::<ConfigError>().is_some() && err.source().is_some());
    assert_eq!(
        sum_config("a=0").unwrap_err().to_string(),
        "config sums to zero"
    );
    // generated lines with a known expected category
    let mut r = Rng(0x1313_BEEF_0000_1313);
    for _ in 0..2000 {
        let (key, val, kind): (String, String, u8) = match r.range(5) {
            0 => ("k1".into(), r.range(1001).to_string(), 0),
            1 => ("k1".into(), (1001 + r.range(50)).to_string(), 1),
            2 => ("k 1".into(), "5".into(), 2),
            3 => ("k1".into(), "5x".into(), 3),
            _ => ("k1".into(), format!("-{}", 1 + r.range(9)), 1),
        };
        let res = parse_line(&format!("{key}={val}"));
        match (kind, res) {
            (0, Ok((k, v))) => assert_eq!((k, v.to_string()), ("k1".to_string(), val)),
            (1, Err(ConfigError::OutOfRange { .. }))
            | (2, Err(ConfigError::BadKey(_)))
            | (3, Err(ConfigError::Int(_))) => {}
            (k, other) => panic!("kind {k}: unexpected {other:?}"),
        }
    }
}

fn main() {
    q12();
    println!("Q12: ok");
    q13();
    println!("Q13: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapse_spaces_allocates_only_when_it_changes_the_text() {
        assert!(collapse_spaces("a b c").is_borrowed());
        let c = collapse_spaces("a   b");
        assert!(!c.is_borrowed());
        assert_eq!(&*c, "a b");
        assert_eq!(c.into_owned(), "a b");
    }

    #[test]
    fn a_bad_integer_keeps_its_cause_as_the_source() {
        let e = parse_line("port = eighty").unwrap_err();
        assert!(matches!(e, ConfigError::Int(_)));
        assert!(e.source().is_some(), "the ParseIntError is the source");
        assert!(parse_line("port 80").unwrap_err().source().is_none());
        let boxed = sum_config("a = 1\nb = 2000").unwrap_err();
        assert_eq!(boxed.to_string(), "b = 2000 is outside 0..=1000");
    }
}
