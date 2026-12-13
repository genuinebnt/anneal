use dbperf_mem::arena::Arena;
use dbperf_mem::layouts::*;
use dbperf_mem::padded::{Padded, PAD};
use dbperf_mem::result::*;
use perf_measure::alloc::{measure, CountingAlloc};
use perf_measure::rng::Rng;

#[global_allocator]
static A: CountingAlloc = CountingAlloc;

fn strings(n: usize, seed: u64) -> Vec<Vec<u8>> {
    let mut r = Rng(seed);
    (0..n).map(|_| (0..r.below(70)).map(|_| r.below(256) as u8).collect()).collect()
}

#[test]
fn arena_handles_stay_valid_across_growth_and_oversize_requests() {
    let mut a = Arena::new(256);
    let data = strings(500, 1);
    let hs: Vec<_> = data.iter().map(|s| a.alloc(s)).collect();
    let big = vec![9u8; 5000];
    let hb = a.alloc(&big);
    let more: Vec<_> = strings(100, 2).iter().map(|s| a.alloc(s)).collect();
    for (h, s) in hs.iter().zip(&data) {
        assert_eq!(a.get(*h), &s[..]);
    }
    assert_eq!(a.get(hb), &big[..]);
    assert_eq!(more.len(), 100);
    assert!(a.chunks_allocated > 2);
}

#[test]
fn reset_reuses_the_first_chunk_and_drops_the_rest() {
    let mut a = Arena::new(1024);
    for _ in 0..50 {
        a.alloc(&[1u8; 300]);
    }
    assert!(a.chunks_allocated > 5);
    a.reset();
    assert_eq!(a.bytes_used(), 0);
    let (_, c) = measure(|| {
        for _ in 0..3 {
            a.alloc(&[2u8; 300]);
        }
    });
    assert_eq!(c.allocs, 0, "the kept chunk should serve a small second query without allocating");
}

#[test]
fn the_three_layouts_hold_the_same_strings() {
    for n in [0usize, 1, 5, 3000] {
        let data = strings(n, n as u64);
        let refs: Vec<&[u8]> = data.iter().map(|v| &v[..]).collect();
        let (b, a, p) = (boxed(&refs), in_arena(&refs, 4096), packed(&refs));
        assert_eq!((b.len(), a.len(), p.len()), (n, n, n));
        for i in 0..n {
            assert_eq!(b.get(i), refs[i]);
            assert_eq!(a.get(i), refs[i]);
            assert_eq!(p.get(i), refs[i]);
        }
    }
}

#[test]
fn allocation_counts_follow_the_layout() {
    let data = strings(20_000, 3);
    let refs: Vec<&[u8]> = data.iter().map(|v| &v[..]).collect();
    let nonempty = refs.iter().filter(|s| !s.is_empty()).count() as u64;
    let (_, cb) = measure(|| boxed(&refs));
    let (_, ca) = measure(|| in_arena(&refs, 1 << 20));
    let (_, cp) = measure(|| packed(&refs));
    assert!(cb.allocs >= nonempty, "a box per non-empty string: {}", cb.allocs);
    assert!(ca.allocs <= 6, "arena: {} allocations for 20,000 strings", ca.allocs);
    assert!(cp.allocs <= 3, "packed: {}", cp.allocs);
}

#[test]
fn every_result_path_writes_the_same_bytes_and_borrowing_allocates_nothing() {
    let data = strings(5000, 4);
    let names: Vec<&[u8]> = data.iter().map(|v| &v[..]).collect();
    let ids: Vec<u64> = (0..5000u64).map(|i| i * 7).collect();
    let src = Source { ids: &ids, names: &names };
    let mut a = Vec::new();
    clone_then_serialize(&src, &mut a);
    let mut b = Vec::with_capacity(a.len() + 16);
    let (_, c) = measure(|| borrowed(&src, &mut b));
    assert_eq!(a, b);
    assert_eq!(c.allocs, 0, "serializing into a presized buffer must not allocate");
    let parsed = parse(&b);
    assert_eq!(parsed.len(), 5000);
    assert!(parsed.iter().zip(ids.iter().zip(&names)).all(|(p, (i, n))| p.0 == *i && p.1 == **n));
    let mut again = Vec::new();
    let (_, c2) = measure(|| clone_then_serialize(&src, &mut again));
    let nonempty = names.iter().filter(|n| !n.is_empty()).count() as u64;
    assert!(c2.allocs >= nonempty, "cloning allocates per non-empty row: {} for {nonempty}", c2.allocs);
}

/// Every length around the 16-byte step, the last string included (its over-read is what the padding is for).
#[test]
fn over_copying_appends_exactly_what_an_exact_copy_appends() {
    let mut r = Rng(12);
    let items: Vec<Vec<u8>> = (0..600).map(|i| (0..i % 49).map(|_| r.below(256) as u8).collect()).collect();
    let mut with_longest_last = items.clone();
    with_longest_last.push(vec![9; 33]);
    for items in [items, with_longest_last, vec![], vec![vec![]], vec![vec![1; 16]]] {
        let refs: Vec<&[u8]> = items.iter().map(|v| &v[..]).collect();
        let p = Padded::new(&refs);
        assert_eq!(p.len(), refs.len());
        let (mut exact, mut over) = (vec![7u8; 3], vec![7u8; 3]);
        for (i, want) in refs.iter().enumerate() {
            assert_eq!(p.get(i), *want);
            p.append_exact(i, &mut exact);
            p.append_overcopy(i, &mut over);
            assert!(over.capacity() >= over.len() + PAD - want.len().min(PAD));
        }
        assert_eq!(over, exact);
        assert_eq!(over.len(), 3 + refs.iter().map(|s| s.len()).sum::<usize>());
    }
}
