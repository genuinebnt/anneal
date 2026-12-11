//! Every table of the lab. `cargo run --release -p cb-unsafe-codegen` (about 1 minute).

use unsafe_codegen::{erasure, niches, noalias, ns_per, unchecked};

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn main() {
    heading("1. What did the unsafe code buy? (ns per element; ratio = safe / unsafe)");
    println!("{:<56} {:>9} {:>9} {:>7}  verdict", "study", "safe", "unsafe", "ratio");
    for s in unchecked::run_studies() {
        assert!(s.same, "{}: the two forms disagreed", s.name);
        println!("{:<56} {:>9.2} {:>9.2} {:>6.2}x  {}", s.name, s.safe_ns, s.unsafe_ns, s.ratio(), s.verdict());
    }

    heading("2. Niches: size of T and of Option<T>, in bytes");
    println!("{:<26} {:>6} {:>10}", "type", "T", "Option<T>");
    for (name, t, o) in niches::size_table() {
        println!("{name:<26} {t:>6} {o:>10}{}", if o == t { "   (free)" } else { "" });
    }
    let n = 32 << 20;
    let (a, b) = niches::make_tables(n);
    let (ta, tb) = (
        ns_per(n as f64, || niches::sum_option_u32(std::hint::black_box(&a))),
        ns_per(n as f64, || niches::sum_option_nonzero(std::hint::black_box(&b))),
    );
    assert_eq!(niches::sum_option_u32(&a), niches::sum_option_nonzero(&b));
    println!("scan of 32M optional ids: Option<u32> ({} MB) {ta:.2} ns each, Option<NonZeroU32> ({} MB) {tb:.2} ns each: {:.2}x", (n * 8) >> 20, (n * 4) >> 20, ta / tb);

    heading("3. Moving a value with a pointer into itself");
    let mut naive = niches::Naive { data: [1; 16], ptr: std::ptr::null() };
    naive.init();
    let before = naive.ptr_is_self();
    let moved = std::hint::black_box(naive);
    println!("unpinned: pointer is its own data before a move: {before}, after: {}", moved.ptr_is_self());
    println!("returned from its own constructor: {}", std::hint::black_box(niches::Naive::new(1)).ptr_is_self());
    let mut v = vec![niches::SelfRef::new(1), niches::SelfRef::new(2)];
    v.swap(0, 1);
    v.push(niches::SelfRef::new(3));
    println!("pinned in a Vec, swapped and grown: pointer is its own data for all {} of them: {}", v.len(), v.iter().all(|p| p.ptr_is_self()));

    heading("4. Type erasure: sum of areas (ns per shape)");
    for n in [4096usize, 1 << 20] {
        println!("-- {n} shapes");
        for r in erasure::compare(n) {
            println!("{:<42} {:>8.2}", r.name, r.ns_per_item);
        }
    }

    heading("5. noalias: dst += 2 * src (ns per element), reference form against raw-pointer form");
    for n in [4096usize, 1 << 20] {
        let (r, p) = noalias::time(n);
        println!("{n:>8} elements: slices {r:.3}, raw pointers {p:.3}");
    }
}
