use solution::*;

#[test]
fn growth_is_a_realloc_each_time() {
    let (_, n) = measure(|| {
        let mut v = Vec::new();
        for i in 0..9u8 {
            v.push(i);
        }
        v
    });
    check!(
        r#"push 9 bytes onto an empty Vec<u8>: capacity 8, then 16"#,
        n,
        Allocs {
            count: 2,
            bytes: 24
        }
    );
}

#[test]
fn realloc_counts_the_new_size() {
    let mut v = Vec::<u32>::with_capacity(4);
    let (_, n) = measure(|| v.reserve(100));
    check!(
        r#"reserve(100) on a Vec<u32> of capacity 4"#,
        n,
        Allocs {
            count: 1,
            bytes: 400
        }
    );
}

#[test]
fn zeroed_allocation_counts() {
    let (_, n) = measure(|| vec![0u8; 1000]);
    check!(
        r#"vec![0u8; 1000]"#,
        n,
        Allocs {
            count: 1,
            bytes: 1000
        }
    );
}

#[test]
fn freeing_counts_nothing() {
    let (_, n) = measure(|| {
        let b = Box::new(1u64);
        drop(b);
    });
    check!(
        r#"allocate and drop a Box<u64>"#,
        n,
        Allocs { count: 1, bytes: 8 }
    );
}

#[test]
fn three_boxes_add_up() {
    let (_, n) = measure(|| {
        (
            Box::new([0u8; 10]),
            Box::new([0u8; 20]),
            Box::new([0u8; 30]),
        )
    });
    check!(
        r#"boxes of 10, 20 and 30 bytes"#,
        n,
        Allocs {
            count: 3,
            bytes: 60
        }
    );
}

#[test]
fn nested_measures_both_count() {
    let ((_, inner), outer) = measure(|| measure(|| (Box::new(1u8), Box::new(2u8))));
    check!(
        r#"an inner measure of two boxes inside an outer measure"#,
        (inner.count, outer.count),
        (2, 2)
    );
}

#[test]
fn another_threads_allocations_are_not_counted() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let stop = Arc::new(AtomicBool::new(false));
    let busy = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                std::hint::black_box(Box::new(0u8));
            }
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(20));
    let (_, n) = measure(|| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        Box::new(1u8)
    });
    stop.store(true, Ordering::Relaxed);
    busy.join().unwrap();
    check!(
        "one Box here while another thread allocates in a loop",
        n,
        Allocs { count: 1, bytes: 1 }
    );
}

#[test]
fn each_thread_measures_its_own_work() {
    let handle = std::thread::spawn(|| measure(|| Vec::<u64>::with_capacity(10)).1);
    let (_, here) = measure(|| Box::new(1u8));
    check!(
        "a thread allocating 80 bytes, this thread 1 byte",
        (handle.join().unwrap(), here),
        (
            Allocs {
                count: 1,
                bytes: 80
            },
            Allocs { count: 1, bytes: 1 }
        )
    );
}

#[test]
fn a_collected_vec_of_vecs() {
    let (_, n) = measure(|| (0..4).map(|_| vec![1u8; 16]).collect::<Vec<_>>());
    check!(
        r#"four Vec<u8> of 16 bytes collected into a Vec"#,
        n,
        Allocs {
            count: 5,
            bytes: 160
        }
    );
}

#[test]
fn random_allocation_sequences_are_counted_exactly() {
    let mut rng = anneal_prelude::Rng::new(7202);
    for _ in 0..200 {
        let k = rng.int(0, 12);
        let sizes: Vec<usize> = (0..k).map(|_| rng.int(1, 2000) as usize).collect();
        let want = Allocs {
            count: sizes.len() as u64,
            bytes: sizes.iter().sum::<usize>() as u64,
        };
        let (kept, got) = measure(|| {
            sizes
                .iter()
                .map(|&n| Vec::<u8>::with_capacity(n))
                .collect::<Vec<_>>()
        });
        // The outer Vec of Vecs is one more allocation, unless there are no elements.
        let outer = if sizes.is_empty() {
            Allocs { count: 0, bytes: 0 }
        } else {
            Allocs {
                count: 1,
                bytes: (sizes.len() * std::mem::size_of::<Vec<u8>>()) as u64,
            }
        };
        let want = Allocs {
            count: want.count + outer.count,
            bytes: want.bytes + outer.bytes,
        };
        check!(
            format!("allocate {k} buffers of sizes {sizes:?}"),
            got,
            want
        );
        drop(kept);
    }
}
