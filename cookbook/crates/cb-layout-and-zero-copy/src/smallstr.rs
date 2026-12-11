//! A string that lives inside its own 24 bytes when it is short, and on the heap when it is not.
//!
//! A `String` is 24 bytes (pointer, capacity, length) and owns a separate heap block even for "user-17". For the short
//! identifiers that dominate logs, keys and tags, the heap block costs an allocation, a free, a cache miss on every read,
//! and 16 to 32 bytes of allocator overhead. `SmallStr` holds up to 22 bytes inline and has the same 24-byte size as a
//! `String`, so swapping it in costs no space.

use std::ops::Deref;

pub const INLINE: usize = 22;

/// The representation is private, so no code outside this module can build an `Inline` whose bytes are not UTF-8 or whose
/// length exceeds the buffer; `as_str` relies on that.
#[derive(Clone, Debug)]
pub struct SmallStr(Repr);

#[derive(Clone, Debug)]
enum Repr {
    /// `len <= INLINE`, and `buf[..len]` is valid UTF-8 (it was copied from a `&str`).
    Inline { len: u8, buf: [u8; INLINE] },
    Heap(Box<str>),
}

impl SmallStr {
    pub fn new(s: &str) -> SmallStr {
        if s.len() <= INLINE {
            let mut buf = [0u8; INLINE];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            SmallStr(Repr::Inline { len: s.len() as u8, buf })
        } else {
            SmallStr(Repr::Heap(s.into()))
        }
    }

    pub fn as_str(&self) -> &str {
        match &self.0 {
            // SAFETY: the invariant on `Inline` says `buf[..len]` came from a `&str`, so it is valid UTF-8, and
            // `len <= INLINE` so the slice is in bounds. `Repr` is private, so only `new` can build it.
            Repr::Inline { len, buf } => unsafe { std::str::from_utf8_unchecked(&buf[..*len as usize]) },
            Repr::Heap(b) => b,
        }
    }

    pub fn is_inline(&self) -> bool {
        matches!(self.0, Repr::Inline { .. })
    }
}

impl Deref for SmallStr {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl PartialEq for SmallStr {
    fn eq(&self, o: &SmallStr) -> bool {
        self.as_str() == o.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn it_is_no_larger_than_a_string() {
        assert_eq!(size_of::<SmallStr>(), 24);
        assert_eq!(size_of::<String>(), 24);
    }

    #[test]
    fn every_length_round_trips_and_only_long_ones_use_the_heap() {
        for n in 0..=60 {
            let s: String = "abcdefghij".chars().cycle().take(n).collect();
            let t = SmallStr::new(&s);
            assert_eq!(t.as_str(), s);
            assert_eq!(t.len(), n);
            assert_eq!(t.is_inline(), n <= INLINE, "length {n}");
        }
    }

    #[test]
    fn multibyte_text_is_kept_whole_at_the_boundary() {
        let s = "é".repeat(11); // 22 bytes: fits exactly
        let t = SmallStr::new(&s);
        assert!(t.is_inline());
        assert_eq!(&*t, s);
        let u = SmallStr::new(&"é".repeat(12)); // 24 bytes: heap
        assert!(!u.is_inline());
    }

    #[test]
    fn equality_ignores_representation() {
        let a = SmallStr::new("hello");
        let b = a.clone();
        assert_eq!(a, b);
        assert_ne!(a, SmallStr::new("world"));
    }
}
