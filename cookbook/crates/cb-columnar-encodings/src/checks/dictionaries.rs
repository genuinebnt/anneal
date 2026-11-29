//! Why the dictionary must be ordered (ranges in code space), and the table of bytes per value by data shape.

use std::collections::HashMap;

use crate::checks::random::Rng;
use crate::encodings::{ALL, Encoded};
use crate::segment::{BLOCK, Policy, Segment};

pub fn demo_dictionaries(rng: &mut Rng) {
    // First-appearance dictionary: equality works in code space, ranges do not.
    let vals = [30i64, 10, 20, 10, 30, 20];
    let mut code_of: HashMap<i64, u32> = HashMap::new();
    let codes: Vec<u32> = vals
        .iter()
        .map(|&v| {
            let next = code_of.len() as u32;
            *code_of.entry(v).or_insert(next)
        })
        .collect();
    let naive: Vec<usize> = (0..vals.len())
        .filter(|&i| codes[i] <= code_of[&20])
        .collect(); // "v <= 20" as "code <= code(20)"
    let truth: Vec<usize> = (0..vals.len()).filter(|&i| vals[i] <= 20).collect();
    assert_ne!(naive, truth, "unordered codes break range predicates");
    println!(
        "unordered dict: `v <= 20` as code<=code(20) selects {naive:?}, truth is {truth:?} (so ranges need an ordered dict)"
    );

    // Order-preserving string dictionary: a range over strings becomes a code range.
    let vocab: Vec<String> = (0..60)
        .map(|i| format!("item-{:02}", (i * 37) % 60))
        .collect();
    let col: Vec<&str> = (0..5000)
        .map(|_| vocab[rng.below(60) as usize].as_str())
        .collect();
    let mut dict: Vec<&str> = col.clone();
    dict.sort_unstable();
    dict.dedup();
    let codes: Vec<u32> = col
        .iter()
        .map(|s| dict.binary_search(s).unwrap() as u32)
        .collect();
    for (lo, hi) in [
        ("item-10", "item-20"),
        ("item-00", "item-01"),
        ("zzz", "zzzz"),
        ("a", "item-05"),
    ] {
        let (clo, chi) = (
            dict.partition_point(|&s| s < lo) as u32,
            dict.partition_point(|&s| s < hi) as u32,
        );
        let got: Vec<usize> = (0..col.len())
            .filter(|&i| clo <= codes[i] && codes[i] < chi)
            .collect();
        let expect: Vec<usize> = (0..col.len())
            .filter(|&i| lo <= col[i] && col[i] < hi)
            .collect();
        assert_eq!(got, expect);
    }
    println!(
        "string dict: {} distinct of {} rows; 4 string range predicates answered in code space, all equal to the string scan",
        dict.len(),
        col.len()
    );
}

// ---------- size table ----------
pub fn size_table(rng: &mut Rng) {
    const N: usize = 200_000;
    let mut cur = 1_000_000i64;
    let shapes: Vec<(&str, Vec<i64>)> = vec![
        ("low-card random (40)", {
            let pool: Vec<i64> = (0..40).map(|_| rng.below(1_000_000_000) as i64).collect();
            (0..N).map(|_| pool[rng.below(40) as usize]).collect()
        }),
        (
            "sorted categories",
            (0..N).map(|i| (i / 5000) as i64 * 1000).collect(),
        ),
        (
            "sorted ids, gaps 1..8",
            (0..N)
                .map(|_| {
                    cur += 1 + rng.below(8) as i64;
                    cur
                })
                .collect(),
        ),
        (
            "timestamps, exact 1s tick",
            (0..N as i64)
                .map(|i| 1_700_000_000_000 + i * 1000)
                .collect(),
        ),
        (
            "timestamps, jitter 0..4ms",
            (0..N as i64)
                .map(|i| 1_700_000_000_000 + i * 1000 + rng.below(5) as i64)
                .collect(),
        ),
        (
            "random 0..1000",
            (0..N).map(|_| rng.below(1000) as i64).collect(),
        ),
        (
            "random u32",
            (0..N).map(|_| rng.below(1 << 32) as i64).collect(),
        ),
        ("random i64", (0..N).map(|_| rng.next() as i64).collect()),
    ];
    println!(
        "\ncompressed bytes/value ({N} rows, blocks of {BLOCK}, incl. 16 B zone map per block):"
    );
    println!(
        "{:<28}{:>7}{:>7}{:>7}{:>7}{:>7}{:>7}{:>8}  auto picks",
        "shape", "plain", "rle", "dict", "for", "delta", "delta2", "AUTO"
    );
    for (name, vals) in &shapes {
        let col: Vec<Option<i64>> = vals.iter().map(|&v| Some(v)).collect();
        let size = |p| Segment::build(&col, p).bytes();
        let fixed: Vec<usize> = ALL.iter().map(|&k| size(Policy::Force(k))).collect();
        let seg = Segment::build(&col, Policy::Auto);
        let auto = seg.bytes();
        assert!(
            fixed.iter().all(|&f| auto <= f),
            "per-block auto choice can never lose to one fixed encoding"
        );
        assert_eq!(seg.decode(), col);
        let mut picks: HashMap<String, usize> = HashMap::new();
        for b in &seg.blocks {
            let k = match b.enc {
                Encoded::Plain(_) => "plain",
                Encoded::Rle { .. } => "rle",
                Encoded::Dict { .. } => "dict",
                Encoded::For { .. } => "for",
                Encoded::Delta { .. } => "delta",
                Encoded::Delta2 { .. } => "delta2",
            };
            *picks.entry(k.to_string()).or_default() += 1;
        }
        let mut picks: Vec<_> = picks.into_iter().collect();
        picks.sort();
        let bpv = |b: usize| b as f64 / N as f64;
        println!(
            "{:<28}{:>7.2}{:>7.2}{:>7.2}{:>7.2}{:>7.2}{:>7.2}{:>8.3}  {:?}",
            name,
            bpv(fixed[0]),
            bpv(fixed[1]),
            bpv(fixed[2]),
            bpv(fixed[3]),
            bpv(fixed[4]),
            bpv(fixed[5]),
            bpv(auto),
            picks
        );
        match *name {
            "timestamps, exact 1s tick" => {
                assert!(bpv(auto) < 0.1, "steady tick collapses to ~0 bits")
            }
            "sorted categories" => assert!(bpv(fixed[1]) < 0.05, "RLE wins on sorted categories"),
            "low-card random (40)" => assert!(bpv(auto) < 1.3 && bpv(auto) < bpv(fixed[0]) / 5.0),
            "random i64" => assert!(bpv(auto) <= 8.1, "incompressible data costs ~plain"),
            "random 0..1000" => assert!(bpv(auto) < 1.4),
            _ => {}
        }
    }
}
