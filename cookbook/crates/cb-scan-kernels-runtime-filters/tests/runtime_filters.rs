use scan_kernels_runtime_filters::rtfilter::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn a_bloom_filter_never_says_no_to_a_key_it_holds() {
    let mut rng = Rng(11);
    let keys: Vec<i32> = (0..20_000).map(|_| (rng.next() % 1_000_000) as i32).collect();
    let mut b = Bloom::with_bits_per_key(keys.len(), 12);
    keys.iter().for_each(|k| b.insert(*k));
    assert!(keys.iter().all(|k| b.maybe_contains(*k)));
}

#[test]
fn the_false_positive_rate_falls_as_the_filter_grows() {
    let keys: Vec<i32> = (0..20_000).map(|i| i * 2).collect(); // even numbers
    let absent: Vec<i32> = (0..50_000).map(|i| i * 2 + 1).collect(); // odd numbers, none present
    let mut rates = vec![];
    for bpk in [4usize, 8, 12, 16, 24] {
        let mut b = Bloom::with_bits_per_key(keys.len(), bpk);
        keys.iter().for_each(|k| b.insert(*k));
        let fp = absent.iter().filter(|k| b.maybe_contains(**k)).count();
        rates.push(fp as f64 / absent.len() as f64);
    }
    println!("false positive rates at 4, 8, 12, 16, 24 bits per key: {rates:.4?}");
    assert!(rates.windows(2).all(|w| w[1] < w[0]), "{rates:?}");
    assert!(rates[2] < 0.10, "12 bits per key: {}", rates[2]);
    assert!(rates[4] < 0.02, "24 bits per key: {}", rates[4]);
}

fn workload(seed: u64) -> (Vec<i32>, Vec<i32>) {
    let mut rng = Rng(seed);
    // a dimension with 500 keys, all inside 40_000..42_000
    let build: Vec<i32> = (0..500).map(|_| 40_000 + (rng.next() % 2000) as i32).collect();
    // a fact column sorted by key (clustered, as a table loaded in date order is), keys 0..200_000, a few per key
    let mut probe: Vec<i32> = (0..400_000).map(|_| (rng.next() % 200_000) as i32).collect();
    probe.sort();
    (build, probe)
}

#[test]
fn every_filter_mode_gives_the_same_join_result() {
    for seed in 1..=5 {
        let (build, probe) = workload(seed);
        let none = join_count(&build, &probe, Mode::None, 12);
        let mm = join_count(&build, &probe, Mode::MinMax, 12);
        let both = join_count(&build, &probe, Mode::MinMaxBloom, 12);
        assert_eq!(none.matches, mm.matches, "seed {seed}");
        assert_eq!(none.matches, both.matches, "seed {seed}");
        assert!(none.matches > 0);
    }
}

#[test]
fn min_max_skips_whole_blocks_of_a_clustered_column_and_bloom_cuts_the_probes() {
    let (build, probe) = workload(3);
    let none = join_count(&build, &probe, Mode::None, 12);
    let mm = join_count(&build, &probe, Mode::MinMax, 12);
    let both = join_count(&build, &probe, Mode::MinMaxBloom, 12);
    println!("none {none:?}\nminmax {mm:?}\nbloom {both:?}");
    assert_eq!(none.hash_probes, probe.len());
    // the build keys span 1% of the key range, so about 99% of a sorted column's blocks lie outside it
    assert!(mm.blocks_skipped * 100 >= (probe.len() / BLOCK_ROWS) * 95, "{} blocks skipped", mm.blocks_skipped);
    assert!(mm.rows_read * 20 < none.rows_read);
    // inside the surviving range, most rows still miss the 500 keys; the Bloom filter rejects nearly all of them
    assert!(both.hash_probes * 5 < mm.hash_probes, "bloom left {} probes of {}", both.hash_probes, mm.hash_probes);
}

#[test]
fn an_unclustered_column_gets_no_help_from_min_max_but_still_from_bloom() {
    let mut rng = Rng(21);
    let build: Vec<i32> = (0..500).map(|_| (rng.next() % 200_000) as i32).collect(); // spread over the whole range
    let probe: Vec<i32> = (0..200_000).map(|_| (rng.next() % 200_000) as i32).collect(); // not sorted
    let mm = join_count(&build, &probe, Mode::MinMax, 12);
    let both = join_count(&build, &probe, Mode::MinMaxBloom, 12);
    assert_eq!(mm.blocks_skipped, 0, "every block spans the whole key range");
    assert_eq!(mm.matches, both.matches);
    assert!(both.hash_probes * 10 < mm.hash_probes);
}

#[test]
fn an_empty_build_side_skips_everything() {
    let probe: Vec<i32> = (0..5000).collect();
    let r = join_count(&[], &probe, Mode::MinMax, 12);
    assert_eq!((r.matches, r.rows_read), (0, 0));
}

#[test]
fn a_block_that_only_touches_the_edge_of_the_build_range_is_not_skipped() {
    // build keys span exactly [100, 100]; the probe block's smallest key is 100, and its largest is far above
    let probe: Vec<i32> = std::iter::once(100).chain(5000..5100).collect();
    for mode in [Mode::None, Mode::MinMax, Mode::MinMaxBloom] {
        assert_eq!(join_count(&[100], &probe, mode, 12).matches, 1, "{mode:?}");
    }
    let probe2: Vec<i32> = (0..100).chain(std::iter::once(100)).collect(); // block max equals the build key
    assert_eq!(join_count(&[100], &probe2, Mode::MinMax, 12).matches, 1);
}
