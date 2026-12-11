//! Every table of the lab. `cargo run --release -p cb-allocator-lab` (about 1 minute).

use allocator_lab::bump::Bump;
use allocator_lab::canary::Canary;
use allocator_lab::dropglue::*;
use allocator_lab::fragment::{churn, two_phases};
use allocator_lab::ns_per;
use allocator_lab::sizeclass::SizeClass;
use allocator_lab::threaded::TcAlloc;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::mpsc;
use std::time::Instant;

fn heading(s: &str) {
    println!("\n== {s} ==");
}

fn l(size: usize) -> Layout {
    Layout::from_size_align(size, 8).unwrap()
}

/// `n` allocations then `n` frees in reverse order, per pair, in nanoseconds.
fn batch<A: GlobalAlloc>(a: &A, size: usize, n: usize) -> f64 {
    let mut v: Vec<*mut u8> = Vec::with_capacity(n);
    ns_per(n as f64, || {
        // SAFETY: a valid layout; every block is freed once with the same layout.
        unsafe {
            for _ in 0..n {
                v.push(a.alloc(l(size)));
            }
            while let Some(p) = v.pop() {
                a.dealloc(black_box(p), l(size));
            }
        }
    })
}

/// One allocation and its free, back to back.
fn pair<A: GlobalAlloc>(a: &A, size: usize) -> f64 {
    ns_per(1000.0, || {
        for _ in 0..1000 {
            // SAFETY: a valid layout, freed at once with the same layout.
            unsafe {
                let p = a.alloc(l(black_box(size)));
                black_box(p);
                a.dealloc(p, l(size));
            }
        }
    })
}

fn threads_per_op<A: GlobalAlloc + Sync + Copy + Send + 'static>(a: A, threads: usize, size: usize) -> f64 {
    const OPS: usize = 2_000_000;
    let t0 = Instant::now();
    let hs: Vec<_> = (0..threads)
        .map(|_| {
            std::thread::spawn(move || {
                let mut v: Vec<usize> = Vec::with_capacity(100);
                for _ in 0..OPS / 100 {
                    // SAFETY: valid layout; each block is freed once, on the same thread.
                    unsafe {
                        for _ in 0..100 {
                            v.push(a.alloc(l(size)) as usize);
                        }
                        while let Some(p) = v.pop() {
                            a.dealloc(p as *mut u8, l(size));
                        }
                    }
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    t0.elapsed().as_nanos() as f64 / OPS as f64
}

#[derive(Clone, Copy)]
struct Sys;
// SAFETY: forwards to `System`.
unsafe impl GlobalAlloc for Sys {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: forwarded.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        // SAFETY: forwarded.
        unsafe { System.dealloc(p, layout) }
    }
}

fn cross_thread<A: GlobalAlloc + Copy + Send + 'static>(a: A, size: usize) -> f64 {
    const N: usize = 1_000_000;
    let (tx, rx) = mpsc::sync_channel::<usize>(4096);
    let t0 = Instant::now();
    let p = std::thread::spawn(move || {
        for _ in 0..N {
            // SAFETY: a valid layout; the block is freed once, by the consumer.
            tx.send(unsafe { a.alloc(l(size)) } as usize).unwrap();
        }
    });
    let c = std::thread::spawn(move || {
        for p in rx {
            // SAFETY: freed once with the layout it was allocated with.
            unsafe { a.dealloc(p as *mut u8, l(size)) };
        }
    });
    p.join().unwrap();
    c.join().unwrap();
    t0.elapsed().as_nanos() as f64 / N as f64
}

struct Node<'a> {
    value: u64,
    next: Option<&'a Node<'a>>,
}

struct BoxNode {
    value: u64,
    next: Option<Box<BoxNode>>,
}

fn main() {
    heading("1. Fast path: one allocation and its free, back to back (ns per pair)");
    println!("{:>8} {:>10} {:>12} {:>12} {:>10}", "size", "system", "size class", "thread cache", "bump");
    for size in [16usize, 64, 256, 1024, 2048, 4096] {
        let sc = SizeClass::new();
        let bump = Bump::new(1 << 20);
        let b = if size <= 2048 {
            let t = ns_per(1000.0, || {
                for _ in 0..1000 {
                    black_box(bump.alloc_layout(l(black_box(size))));
                }
            });
            format!("{t:>10.2}")
        } else {
            "-".to_string()
        };
        println!("{size:>8} {:>10.2} {:>12.2} {:>12.2} {b}", pair(&System, size), pair(&sc, size), pair(&TcAlloc, size));
    }

    heading("2. 100 allocations then 100 frees in reverse (ns per allocation and free)");
    println!("{:>8} {:>10} {:>12} {:>12}", "size", "system", "size class", "thread cache");
    for size in [16usize, 64, 256, 1024] {
        let sc = SizeClass::new();
        println!("{size:>8} {:>10.2} {:>12.2} {:>12.2}", batch(&System, size, 100), batch(&sc, size, 100), batch(&TcAlloc, size, 100));
    }

    heading("3. Threads (64-byte blocks, 100 live at a time, wall ns per operation per thread)");
    println!("{:>8} {:>10} {:>14}", "threads", "system", "thread cache");
    for t in [1usize, 2, 4] {
        println!("{t:>8} {:>10.2} {:>14.2}", threads_per_op(Sys, t, 64), threads_per_op(TcAlloc, t, 64));
    }

    heading("4. Allocated on one thread and freed on another (ns per block, 1,000,000 blocks)");
    for size in [64usize, 512] {
        println!("{size:>5} bytes: system {:>7.1}, thread cache {:>7.1}", cross_thread(Sys, size), cross_thread(TcAlloc, size));
    }

    heading("5. A linked list of 1,000,000 nodes: Box against bump arena (ns per node)");
    let n = 1_000_000usize;
    let box_build = ns_per(n as f64, || {
        let mut head: Option<Box<BoxNode>> = None;
        for i in 0..n as u64 {
            head = Some(Box::new(BoxNode { value: i, next: head.take() }));
        }
        // drop iteratively so a long list does not overflow the stack
        let mut sum = 0u64;
        while let Some(mut b) = head {
            sum += b.value;
            head = b.next.take();
        }
        sum
    });
    let bump_build = ns_per(n as f64, || {
        let arena = Bump::new(1 << 20);
        let mut head: Option<&Node> = None;
        for i in 0..n as u64 {
            head = Some(arena.alloc_val(Node { value: i, next: head }));
        }
        let mut sum = 0u64;
        let mut cur = head;
        while let Some(x) = cur {
            sum += x.value;
            cur = x.next;
        }
        sum
    });
    println!("Box: {box_build:.1} ns per node to build, walk and free; bump arena: {bump_build:.1}");

    heading("6. Fragmentation (size-class allocator, 10,000 blocks per phase)");
    println!("{:<34} {:>10} {:>10} {:>12} {:>10}", "workload", "live", "reserved", "free blocks", "unused");
    for (name, a, b) in [("40 B then 33 B (same class)", 40usize, 33usize), ("40 B then 70 B (class 48 to 80)", 40, 70), ("40 B then 1000 B (48 to 1024)", 40, 1000)] {
        let (_, s) = two_phases(a, b, 10_000);
        println!("{name:<34} {:>10} {:>10} {:>12} {:>9.0}%", s.live, s.reserved, s.free, s.unused_share() * 100.0);
    }
    println!("{:<34} {:>10} {:>10} {:>10} {:>10}", "churn of 5,000 live, 500,000 steps", "requested", "live", "reserved", "unused");
    for (name, s) in [
        ("fixed 100 B", churn(5000, 500_000, |_| 100, 1)),
        ("uniform 16 to 2,000 B", churn(5000, 500_000, |r| 16 + r.below(1985) as usize, 1)),
        ("two sizes, 24 B and 1,500 B", churn(5000, 500_000, |r| if r.below(2) == 0 { 24 } else { 1500 }, 1)),
    ] {
        println!("{name:<34} {:>10} {:>10} {:>10} {:>9.0}%   (rounding {:.0}%)", s.requested, s.live, s.reserved, s.unused_share() * 100.0, s.internal_fragmentation() * 100.0);
    }

    heading("7. Drop glue");
    println!("drop order: {:?}", drop_order());
    println!("forget runs {} destructors; ManuallyDrop before and after drop: {:?}; leaked Box before and after reclaim: {:?}", forget_skips_the_destructor(), manually_drop_then_drop(), leak_and_reclaim());
    std::panic::set_hook(Box::new(|_| {}));
    for fail_at in [0usize, 3, 7] {
        let (c, d) = fill_with_panic(8, fail_at);
        println!("panic while filling at element {fail_at}: {c} created, {d} dropped");
    }
    let _ = std::panic::take_hook();
    println!("needs_drop: {}", needs_drop_table().iter().map(|(n, b)| format!("{n}={b}")).collect::<Vec<_>>().join(", "));

    heading("8. Canary wrapper");
    let a = Canary::new(System);
    // SAFETY: the one-byte overrun stays inside the canary guard, which belongs to the allocation.
    unsafe {
        let p = a.alloc(l(32));
        a.dealloc(p, l(32));
        let q = a.alloc(l(32));
        *q.add(32) = 1;
        a.dealloc(q, l(32));
    }
    println!("one clean block and one block with a 1-byte overrun: {} violation(s) counted", a.violations());
}
