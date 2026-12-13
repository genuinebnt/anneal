use benchmark_harness_ycsb_tpch::sim::*;
use benchmark_harness_ycsb_tpch::ycsb::*;

#[test]
fn zipfian_draws_follow_the_distribution() {
    let n = 1000;
    let z = Zipf::new(n, 0.99);
    let mut r = Rng(7);
    let draws = 2_000_000u64;
    let mut hits = vec![0u64; n as usize];
    for _ in 0..draws {
        hits[z.next(&mut r) as usize] += 1;
    }
    let freq = |i: usize| hits[i] as f64 / draws as f64;
    assert!((freq(0) / z.probability(0) - 1.0).abs() < 0.03, "{} vs {}", freq(0), z.probability(0));
    assert!((freq(1) / z.probability(1) - 1.0).abs() < 0.05);
    // the cumulative share of the hottest 10 and 100 keys, from the exact distribution
    for top in [10usize, 100] {
        let want: f64 = (0..top as u64).map(|i| z.probability(i)).sum();
        let got: f64 = (0..top).map(freq).sum();
        assert!((got / want - 1.0).abs() < 0.05, "top {top}: {got} vs {want}");
    }
    assert!(hits.iter().all(|&h| h > 0) || hits.iter().filter(|&&h| h == 0).count() < 5, "the tail is reached");
}

#[test]
fn growing_the_generator_equals_building_it_again() {
    let mut a = Zipf::new(1000, 0.99);
    a.grow(5000);
    let b = Zipf::new(5000, 0.99);
    for i in [0u64, 1, 10, 4999] {
        assert!((a.probability(i) / b.probability(i) - 1.0).abs() < 1e-9);
    }
    let (mut r1, mut r2) = (Rng(3), Rng(3));
    for _ in 0..1000 {
        assert_eq!(a.next(&mut r1), b.next(&mut r2));
    }
}

#[test]
fn workload_mixes_match_their_definitions() {
    for name in ['A', 'B', 'C', 'D', 'E', 'F'] {
        let mix = core_workload(name);
        let mut wl = Workload::new(mix, 10_000, 5);
        let n = 200_000;
        let (mut rd, mut up, mut ins, mut sc, mut rmw) = (0, 0, 0, 0, 0);
        for _ in 0..n {
            match wl.next_op() {
                Op::Read(k) => {
                    rd += 1;
                    assert!(k < wl.count);
                }
                Op::Update(k) => {
                    up += 1;
                    assert!(k < wl.count);
                }
                Op::Insert(k) => {
                    ins += 1;
                    assert_eq!(k, wl.count - 1, "an insert takes the next key");
                }
                Op::Scan(k, len) => {
                    sc += 1;
                    assert!(k < wl.count && (1..=100).contains(&len));
                }
                Op::ReadModifyWrite(k) => {
                    rmw += 1;
                    assert!(k < wl.count);
                }
            }
        }
        let share = |c: i32| c as f64 / n as f64;
        assert!((share(rd) - mix.read).abs() < 0.01, "{name} read");
        assert!((share(up) - mix.update).abs() < 0.01, "{name} update");
        assert!((share(ins) - mix.insert).abs() < 0.01, "{name} insert");
        assert!((share(sc) - mix.scan).abs() < 0.01, "{name} scan");
        assert!((share(rmw) - mix.rmw).abs() < 0.01, "{name} rmw");
    }
}

#[test]
fn latest_follows_the_newest_keys() {
    let mut wl = Workload::new(core_workload('D'), 10_000, 9);
    let mut near = 0;
    let mut reads = 0;
    for _ in 0..100_000 {
        if let Op::Read(k) = wl.next_op() {
            reads += 1;
            if wl.count - 1 - k < 100 {
                near += 1;
            }
        }
    }
    assert!(wl.count > 10_000 + 4000, "inserts grew the key space");
    assert!(near as f64 / reads as f64 > 0.5, "most reads hit the newest hundred keys: {near}/{reads}");
}

#[test]
fn values_say_who_they_are() {
    let v = make_value(42, 7);
    assert_eq!(check_value(42, &v), Some(7));
    assert_eq!(check_value(43, &v), None, "another key's value");
    for i in 0..v.len() {
        let mut bad = v.clone();
        bad[i] ^= 1;
        assert_eq!(check_value(42, &bad), None, "a flipped bit at byte {i}");
    }
    assert_eq!(check_value(42, &v[..99]), None);
}

#[test]
fn the_runner_accepts_a_correct_store_on_every_workload() {
    for name in ['A', 'B', 'C', 'D', 'E', 'F'] {
        let mut s = BTreeStore::default();
        load(&mut s, 5000);
        let mut wl = Workload::new(core_workload(name), 5000, 11);
        let rep = run(&mut s, &mut wl, 5000, 30_000);
        assert_eq!(rep.wrong, 0, "workload {name}");
        assert!(rep.verified > 0 && rep.unsupported == 0);
    }
}

/// A store that is quietly wrong, as a bug in a real one would be.
struct Lossy<S: Store> {
    inner: S,
    mode: u8,
    n: u64,
}
impl<S: Store> Store for Lossy<S> {
    fn insert(&mut self, k: u64, v: Vec<u8>) {
        self.inner.insert(k, v)
    }
    fn update(&mut self, k: u64, v: Vec<u8>) -> bool {
        self.n += 1;
        if self.mode == 1 && self.n.is_multiple_of(50) {
            return true; // acknowledges the write and drops it
        }
        self.inner.update(k, v)
    }
    fn read(&mut self, k: u64) -> Option<Vec<u8>> {
        self.n += 1;
        match self.mode {
            2 if self.n.is_multiple_of(50) => self.inner.read(k.wrapping_add(1)), // the neighbour's value
            3 if self.n.is_multiple_of(50) => self.inner.read(k).map(|mut v| {
                v[50] ^= 0xff;
                v
            }),
            _ => self.inner.read(k),
        }
    }
    fn scan(&mut self, s: u64, l: u32) -> Option<Vec<u64>> {
        self.inner.scan(s, l)
    }
}

#[test]
fn the_runner_catches_stores_that_return_wrong_answers() {
    for mode in [1u8, 2, 3] {
        let mut s = Lossy { inner: BTreeStore::default(), mode, n: 0 };
        load(&mut s.inner, 2000);
        let mut wl = Workload::new(core_workload('A'), 2000, 3);
        let rep = run(&mut s, &mut wl, 2000, 20_000);
        assert!(rep.wrong > 20, "mode {mode}: {} wrong", rep.wrong);
    }
}

#[test]
fn a_store_without_scans_is_reported_unsupported() {
    let mut s = HashStore::default();
    load(&mut s, 1000);
    let mut wl = Workload::new(core_workload('E'), 1000, 3);
    let rep = run(&mut s, &mut wl, 1000, 5000);
    assert!(rep.unsupported > 4000);
    assert_eq!(rep.wrong, 0);
}

#[test]
fn skew_decides_how_much_a_small_cache_helps() {
    let n = 100_000u64;
    let cap = 1000; // 1% of the keys
    let draws = 400_000;
    let hit = |dist: Dist| {
        let mut wl = Workload::new(Mix { read: 1.0, update: 0.0, insert: 0.0, scan: 0.0, rmw: 0.0, dist }, n, 1);
        lru_hit_rate(cap, (0..draws).map(move |_| if let Op::Read(k) = wl.next_op() { k } else { unreachable!() }))
    };
    let (u, z, s, h) = (hit(Dist::Uniform), hit(Dist::Zipfian), hit(Dist::Scrambled), hit(Dist::Hotspot));
    assert!((u - 0.01).abs() < 0.005, "uniform keys: the cache holds 1% of them and hits about 1%: {u}");
    assert!(z > 10.0 * u && s > 10.0 * u, "zipfian {z} scrambled {s} uniform {u}");
    assert!((z - s).abs() < 0.03, "scrambling moves the hot keys but does not change the hit rate: {z} vs {s}");
    // 80% of the traffic goes to 20,000 keys: a 1,000-entry cache holds 5% of them, so it can only catch about 0.8 * 5%
    assert!(h > 0.02 && h < 0.06, "hotspot with a cache smaller than the hot set: {h}");
    let mut wl = Workload::new(Mix { read: 1.0, update: 0.0, insert: 0.0, scan: 0.0, rmw: 0.0, dist: Dist::Hotspot }, n, 1);
    let big = lru_hit_rate(25_000, (0..draws).map(move |_| if let Op::Read(k) = wl.next_op() { k } else { unreachable!() }));
    assert!(big > 0.6 && big < 0.8, "a cache that holds the hot set: {big}");
}

#[test]
fn scrambling_spreads_the_hot_keys_over_the_range_partitions() {
    let n = 1_000_000u64;
    let parts = 8u64;
    let share = |dist: Dist| {
        let mut wl = Workload::new(Mix { read: 1.0, update: 0.0, insert: 0.0, scan: 0.0, rmw: 0.0, dist }, n, 2);
        let mut c = vec![0u64; parts as usize];
        for _ in 0..400_000 {
            if let Op::Read(k) = wl.next_op() {
                c[(k * parts / n) as usize] += 1;
            }
        }
        c.iter().map(|&x| x as f64 / 400_000.0).collect::<Vec<_>>()
    };
    let (plain, scr) = (share(Dist::Zipfian), share(Dist::Scrambled));
    assert!(plain[0] > 0.5, "the first partition takes most of the load: {plain:?}");
    assert!(scr.iter().all(|&s| s > 0.05 && s < 0.25), "scrambled: {scr:?}");
}

#[test]
fn a_stall_is_visible_only_to_the_open_loop() {
    let service = |i: usize| if i == 5000 { 1_000_000_000 } else { 100_000 }; // 0.1 ms, one 1 s stall
    let (n, interval) = (10_000, 1_000_000); // meant to send one request per millisecond
    let closed = closed_loop(n, service);
    let open = open_loop(n, interval, service);
    assert!(closed.quantile(0.99) < 200_000, "closed loop p99: {}", closed.quantile(0.99));
    assert_eq!(closed.max(), 1_000_000_000, "it saw the stall once");
    // about a thousand requests were due during the stalled second, and each is charged the time it waited
    assert!(open.quantile(0.99) > 100_000_000, "open loop p99: {}", open.quantile(0.99));
    assert!(open.quantile(0.5) < 200_000);
}
