//! The thread-caching allocator installed as the process's real allocator, under a workload that uses `Vec`, `String`,
//! `HashMap` and channels from many threads. If a block were handed out twice or lost, this test crashes or computes a
//! wrong checksum.

use allocator_lab::threaded::TcAlloc;
use std::collections::HashMap;
use std::sync::mpsc;

#[global_allocator]
static A: TcAlloc = TcAlloc;

fn work(seed: u64) -> u64 {
    let mut r = perf_measure::rng::Rng(seed);
    let mut map: HashMap<String, Vec<u32>> = HashMap::new();
    let mut check = 0u64;
    for i in 0..20_000u32 {
        let key = format!("key-{}", r.below(500));
        let v = map.entry(key).or_default();
        v.push(i);
        if v.len() > 50 {
            check = check.wrapping_add(v.iter().map(|&x| x as u64).sum::<u64>());
            v.clear();
            v.shrink_to_fit();
        }
    }
    for (k, v) in &map {
        check = check.wrapping_add(k.len() as u64 + v.iter().map(|&x| x as u64).sum::<u64>());
    }
    check
}

#[test]
fn a_multithreaded_workload_computes_the_same_answers_as_a_single_threaded_one() {
    let expected: Vec<u64> = (0..8).map(work).collect();
    let handles: Vec<_> = (0..8u64).map(|s| std::thread::spawn(move || work(s))).collect();
    let got: Vec<u64> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(got, expected);
}

#[test]
fn strings_sent_between_threads_arrive_intact() {
    let (tx, rx) = mpsc::channel::<String>();
    let senders: Vec<_> = (0..4)
        .map(|t| {
            let tx = tx.clone();
            std::thread::spawn(move || {
                for i in 0..20_000 {
                    tx.send(format!("{t}-{i}-{}", "x".repeat(i % 100))).unwrap();
                }
            })
        })
        .collect();
    drop(tx);
    let mut n = 0usize;
    for s in rx {
        let mut parts = s.splitn(3, '-');
        let _t = parts.next().unwrap();
        let i: usize = parts.next().unwrap().parse().unwrap();
        assert_eq!(parts.next().unwrap().len(), i % 100);
        n += 1;
    }
    for s in senders {
        s.join().unwrap();
    }
    assert_eq!(n, 80_000);
}

#[test]
fn growing_vectors_reallocate_correctly_across_size_classes() {
    let mut v: Vec<u64> = Vec::new();
    for i in 0..300_000u64 {
        v.push(i * 3);
    }
    assert!(v.iter().enumerate().all(|(i, &x)| x == i as u64 * 3));
    let mut s = String::new();
    for i in 0..50_000 {
        s.push_str(&i.to_string());
    }
    assert_eq!(s.len(), (0..50_000).map(|i: i32| i.to_string().len()).sum::<usize>());
}
