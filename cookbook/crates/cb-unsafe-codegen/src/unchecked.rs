//! What do five classic `unsafe` tweaks buy?
//!
//! Each study has a safe form and an unsafe form that must return the same answer, and a ratio of their times. A ratio near 1 means
//! the unsafe code bought nothing measurable. The studies:
//!
//! 1. **`get_unchecked` in a gather**: `data[idx[i]]` with indices known to be in range.
//! 2. **`set_len` after filling spare capacity** against `vec![0; n]` then overwriting, and against `collect`.
//! 3. **A `NonZeroU32` divisor** against a `u32` one: the compiler need not emit the divide-by-zero check.
//! 4. **`unwrap_unchecked`** on options that are always `Some`.
//! 5. **`assert_unchecked`** to promise a bound, against the safe idiom of slicing first.

use crate::ns_per;
use std::hint::black_box;
use std::num::NonZeroU32;

#[derive(Debug, Clone)]
pub struct Study {
    pub name: String,
    pub safe_ns: f64,
    pub unsafe_ns: f64,
    /// Both forms returned the same value.
    pub same: bool,
}

impl Study {
    pub fn ratio(&self) -> f64 {
        self.safe_ns / self.unsafe_ns
    }
    /// "bought it" if the unsafe form is at least 15% faster, "cost it" if at least 15% slower.
    pub fn verdict(&self) -> &'static str {
        match self.ratio() {
            r if r >= 1.15 => "bought a speed-up",
            r if r <= 0.87 => "was slower",
            _ => "bought nothing measurable",
        }
    }
}

fn indices(n: usize, len: usize, seed: u64) -> Vec<u32> {
    let mut r = perf_measure::rng::Rng(seed);
    (0..n).map(|_| r.below(len as u64) as u32).collect()
}

pub fn gather_safe(data: &[u64], idx: &[u32]) -> u64 {
    idx.iter().fold(0u64, |s, &i| s.wrapping_add(data[i as usize]))
}

/// # Safety
/// Every index in `idx` must be below `data.len()`.
pub unsafe fn gather_unchecked(data: &[u64], idx: &[u32]) -> u64 {
    // SAFETY: the caller guarantees every index is in bounds.
    idx.iter().fold(0u64, |s, &i| s.wrapping_add(unsafe { *data.get_unchecked(i as usize) }))
}

pub fn fill_zero_then_write(n: usize) -> Vec<u64> {
    let mut v = vec![0u64; n];
    for (i, x) in v.iter_mut().enumerate() {
        *x = i as u64 * 3 + 1;
    }
    v
}

pub fn fill_collect(n: usize) -> Vec<u64> {
    (0..n as u64).map(|i| i * 3 + 1).collect()
}

pub fn fill_set_len(n: usize) -> Vec<u64> {
    let mut v: Vec<u64> = Vec::with_capacity(n);
    let p = v.as_mut_ptr();
    for i in 0..n {
        // SAFETY: `i < n <= capacity`, and each slot is written exactly once before `set_len` exposes it.
        unsafe { p.add(i).write(i as u64 * 3 + 1) };
    }
    // SAFETY: the first `n` elements were all initialized above.
    unsafe { v.set_len(n) };
    v
}

pub fn div_sum_u32(xs: &[u32], d: u32) -> u64 {
    xs.iter().map(|&x| (x / d) as u64).sum()
}

pub fn div_sum_nonzero(xs: &[u32], d: NonZeroU32) -> u64 {
    xs.iter().map(|&x| (x / d) as u64).sum()
}

pub fn unwrap_sum(xs: &[Option<u32>]) -> u64 {
    xs.iter().map(|x| x.unwrap() as u64).sum()
}

/// The safe form with no panic branch: absent counts as zero. Equal to `unwrap_sum` when every element is `Some`.
pub fn map_or_sum(xs: &[Option<u32>]) -> u64 {
    xs.iter().map(|x| x.map_or(0, |v| v as u64)).sum()
}

/// # Safety
/// Every element must be `Some`.
pub unsafe fn unwrap_unchecked_sum(xs: &[Option<u32>]) -> u64 {
    // SAFETY: the caller guarantees every element is `Some`.
    xs.iter().map(|x| unsafe { x.unwrap_unchecked() } as u64).sum()
}

#[allow(clippy::needless_range_loop)]
pub fn prefix_sum_indexed(v: &[u32], n: usize) -> u64 {
    let mut s = 0u64;
    for i in 0..n {
        s += v[i] as u64;
    }
    s
}

pub fn prefix_sum_sliced(v: &[u32], n: usize) -> u64 {
    v[..n].iter().map(|&x| x as u64).sum()
}

/// # Safety
/// `n` must be at most `v.len()`.
#[allow(clippy::needless_range_loop)]
pub unsafe fn prefix_sum_assumed(v: &[u32], n: usize) -> u64 {
    // SAFETY: the caller guarantees `n <= v.len()`.
    unsafe { std::hint::assert_unchecked(n <= v.len()) };
    let mut s = 0u64;
    for i in 0..n {
        s += v[i] as u64;
    }
    s
}

pub fn run_studies() -> Vec<Study> {
    let mut out = Vec::new();
    for (label, len) in [("in cache, 4,096 entries", 4096usize), ("main memory, 8M entries", 8 << 20)] {
        let data: Vec<u64> = (0..len as u64).map(|i| i * 7 + 1).collect();
        let idx = indices(1 << 16, len, 5);
        let safe = ns_per(idx.len() as f64, || gather_safe(black_box(&data), black_box(&idx)));
        // SAFETY: `indices` generates values below `len`.
        let uns = ns_per(idx.len() as f64, || unsafe { gather_unchecked(black_box(&data), black_box(&idx)) });
        // SAFETY: as above.
        let same = gather_safe(&data, &idx) == unsafe { gather_unchecked(&data, &idx) };
        out.push(Study { name: format!("1. gather with get_unchecked, {label}"), safe_ns: safe, unsafe_ns: uns, same });
    }
    let n = 4 << 20;
    let safe = ns_per(n as f64, || fill_zero_then_write(black_box(n)));
    let uns = ns_per(n as f64, || fill_set_len(black_box(n)));
    let col = ns_per(n as f64, || fill_collect(black_box(n)));
    let same = fill_zero_then_write(1000) == fill_set_len(1000) && fill_set_len(1000) == fill_collect(1000);
    out.push(Study { name: "2a. fill 4M u64: zero then write, against set_len".into(), safe_ns: safe, unsafe_ns: uns, same });
    out.push(Study { name: "2b. fill 4M u64: collect, against set_len".into(), safe_ns: col, unsafe_ns: uns, same });

    let xs: Vec<u32> = (0..1 << 16).map(|i| i * 2654435761u32).collect();
    let d = black_box(7u32);
    let nz = NonZeroU32::new(d).unwrap();
    let safe = ns_per(xs.len() as f64, || div_sum_u32(black_box(&xs), d));
    let uns = ns_per(xs.len() as f64, || div_sum_nonzero(black_box(&xs), nz));
    out.push(Study { name: "3. divide by u32, against NonZeroU32".into(), safe_ns: safe, unsafe_ns: uns, same: div_sum_u32(&xs, d) == div_sum_nonzero(&xs, nz) });

    let opts: Vec<Option<u32>> = (0..1 << 16).map(|i| Some(i * 31)).collect();
    let safe = ns_per(opts.len() as f64, || unwrap_sum(black_box(&opts)));
    // SAFETY: every element above is `Some`.
    let uns = ns_per(opts.len() as f64, || unsafe { unwrap_unchecked_sum(black_box(&opts)) });
    // SAFETY: as above.
    let same = unwrap_sum(&opts) == unsafe { unwrap_unchecked_sum(&opts) };
    out.push(Study { name: "4a. unwrap, against unwrap_unchecked".into(), safe_ns: safe, unsafe_ns: uns, same });
    let mo = ns_per(opts.len() as f64, || map_or_sum(black_box(&opts)));
    out.push(Study { name: "4b. map_or(0) (safe, no panic), against unwrap_unchecked".into(), safe_ns: mo, unsafe_ns: uns, same: map_or_sum(&opts) == unwrap_sum(&opts) });

    let v: Vec<u32> = (0..1 << 16).collect();
    let n = black_box(v.len());
    let safe = ns_per(n as f64, || prefix_sum_indexed(black_box(&v), n));
    // SAFETY: `n == v.len()`.
    let uns = ns_per(n as f64, || unsafe { prefix_sum_assumed(black_box(&v), n) });
    let sl = ns_per(n as f64, || prefix_sum_sliced(black_box(&v), n));
    // SAFETY: as above.
    let same = prefix_sum_indexed(&v, n) == unsafe { prefix_sum_assumed(&v, n) } && prefix_sum_sliced(&v, n) == prefix_sum_indexed(&v, n);
    out.push(Study { name: "5a. indexed loop, against assert_unchecked".into(), safe_ns: safe, unsafe_ns: uns, same });
    out.push(Study { name: "5b. slice first (safe), against assert_unchecked".into(), safe_ns: sl, unsafe_ns: uns, same });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_gives_the_same_answer() {
        let data: Vec<u64> = (0..1000).map(|i| i * i).collect();
        let idx = indices(5000, 1000, 1);
        // SAFETY: indices are below 1000.
        assert_eq!(gather_safe(&data, &idx), unsafe { gather_unchecked(&data, &idx) });
        assert_eq!(fill_zero_then_write(777), fill_set_len(777));
        assert_eq!(fill_collect(777), fill_set_len(777));
        assert_eq!(fill_set_len(0), Vec::<u64>::new());
        let xs: Vec<u32> = (0..1000).map(|i| i * 40503).collect();
        assert_eq!(div_sum_u32(&xs, 13), div_sum_nonzero(&xs, NonZeroU32::new(13).unwrap()));
        let opts: Vec<Option<u32>> = (0..500).map(Some).collect();
        // SAFETY: all `Some`.
        assert_eq!(unwrap_sum(&opts), unsafe { unwrap_unchecked_sum(&opts) });
        assert_eq!(unwrap_sum(&opts), map_or_sum(&opts));
        let v: Vec<u32> = (0..300).collect();
        // SAFETY: n <= len.
        assert_eq!(prefix_sum_indexed(&v, 200), unsafe { prefix_sum_assumed(&v, 200) });
        assert_eq!(prefix_sum_sliced(&v, 200), prefix_sum_indexed(&v, 200));
    }

    #[test]
    fn the_safe_forms_panic_where_the_unsafe_forms_would_be_undefined() {
        let data = vec![1u64, 2, 3];
        assert!(std::panic::catch_unwind(|| gather_safe(&data, &[5])).is_err());
        assert!(std::panic::catch_unwind(|| unwrap_sum(&[None])).is_err());
        assert!(std::panic::catch_unwind(|| prefix_sum_indexed(&[1, 2], 3)).is_err());
        assert!(std::panic::catch_unwind(|| prefix_sum_sliced(&[1, 2], 3)).is_err());
        assert!(std::panic::catch_unwind(|| div_sum_u32(&[1], 0)).is_err());
    }

    #[test]
    fn set_len_with_a_drop_type_is_why_this_is_only_for_plain_data() {
        // If a panic happened between `with_capacity` and `set_len`, nothing initialized would be dropped and nothing
        // uninitialized would be: the length is still 0. That is why `set_len` goes last.
        let r = std::panic::catch_unwind(|| {
            let v: Vec<String> = Vec::with_capacity(4);
            assert_eq!(v.len(), 0);
            panic!("while filling");
        });
        assert!(r.is_err());
    }

    #[test]
    fn the_verdict_follows_the_ratio() {
        let s = |a, b| Study { name: String::new(), safe_ns: a, unsafe_ns: b, same: true };
        assert_eq!(s(10.0, 5.0).verdict(), "bought a speed-up");
        assert_eq!(s(10.0, 10.5).verdict(), "bought nothing measurable");
        assert_eq!(s(10.0, 14.0).verdict(), "was slower");
    }
}
