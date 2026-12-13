//! Every allocator, fuzzed against the model of live ranges: alignment, overlap, and data integrity, on hundreds of thousands
//! of operations, single-threaded and across threads.

use allocator_lab::canary::Canary;
use allocator_lab::model::fuzz;
use allocator_lab::sizeclass::SizeClass;
use allocator_lab::threaded::TcAlloc;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::mpsc;

#[test]
fn the_system_allocator_passes_as_a_control() {
    let s = fuzz(&System, 200_000, 1, 500).unwrap();
    assert!(s.allocs > 50_000);
}

#[test]
fn the_size_class_allocator_survives_the_fuzzer() {
    for seed in 1..=4 {
        let a = SizeClass::new();
        let s = fuzz(&a, 200_000, seed, 1000).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert!(s.allocs > 50_000 && s.reallocs > 5_000, "{s:?}");
        assert_eq!(a.stats().live, 0, "every block was freed");
        assert_eq!(a.stats().requested, 0);
    }
}

#[test]
fn the_thread_caching_allocator_survives_the_fuzzer_on_one_thread() {
    for seed in 1..=4 {
        fuzz(&TcAlloc, 200_000, seed, 1000).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

#[test]
fn the_thread_caching_allocator_survives_the_fuzzer_on_many_threads_at_once() {
    let handles: Vec<_> = (0..8u64).map(|t| std::thread::spawn(move || fuzz(&TcAlloc, 100_000, 100 + t, 500))).collect();
    for (t, h) in handles.into_iter().enumerate() {
        h.join().unwrap().unwrap_or_else(|e| panic!("thread {t}: {e}"));
    }
}

#[test]
fn blocks_allocated_on_one_thread_and_freed_on_another_stay_intact() {
    const BLOCKS: usize = 100_000;
    let (tx, rx) = mpsc::channel::<(usize, usize, u8)>();
    let producer = std::thread::spawn(move || {
        let mut r = perf_measure::rng::Rng(9);
        for i in 0..BLOCKS {
            let size = 1 + r.below(1500) as usize;
            let layout = Layout::from_size_align(size, 8).unwrap();
            // SAFETY: a valid layout; the block is sent to the consumer, which frees it once with the same layout.
            let p = unsafe { TcAlloc.alloc(layout) };
            let pat = (i % 251) as u8 + 1;
            // SAFETY: `p` is a live block of `size` bytes.
            unsafe { std::ptr::write_bytes(p, pat, size) };
            tx.send((p as usize, size, pat)).unwrap();
        }
    });
    let consumer = std::thread::spawn(move || {
        let mut n = 0;
        for (p, size, pat) in rx {
            let layout = Layout::from_size_align(size, 8).unwrap();
            // SAFETY: the block is live, `size` bytes, and owned by this thread now.
            let s = unsafe { std::slice::from_raw_parts(p as *const u8, size) };
            assert!(s.iter().all(|&b| b == pat), "block {n} was damaged in transit");
            // SAFETY: freed once with the layout it was allocated with.
            unsafe { TcAlloc.dealloc(p as *mut u8, layout) };
            n += 1;
        }
        n
    });
    producer.join().unwrap();
    assert_eq!(consumer.join().unwrap(), BLOCKS);
}

#[test]
fn threads_that_exit_with_cached_blocks_return_them_to_the_shared_lists() {
    let before = allocator_lab::threaded::reserved();
    for _ in 0..50 {
        std::thread::spawn(|| {
            let ptrs: Vec<usize> = (0..40).map(|_| {
                // SAFETY: valid layout; freed below with the same layout.
                unsafe { TcAlloc.alloc(Layout::from_size_align(256, 8).unwrap()) as usize }
            }).collect();
            for p in ptrs {
                // SAFETY: as above.
                unsafe { TcAlloc.dealloc(p as *mut u8, Layout::from_size_align(256, 8).unwrap()) };
            }
        })
        .join()
        .unwrap();
    }
    // 50 threads each cached 40 blocks of 256 bytes, 10 KiB; if they were leaked the allocator would have needed a slab
    // per few threads. They were returned, so growth is a handful of slabs at most.
    let grew = allocator_lab::threaded::reserved() - before;
    assert!(grew <= 4 * 64 * 1024, "reserved grew by {grew} bytes");
}

#[test]
fn the_canary_wrapper_around_the_thread_cache_sees_no_violation() {
    let a = Canary::new(TcAlloc);
    fuzz(&a, 100_000, 3, 500).unwrap();
    assert_eq!(a.violations(), 0);
}
