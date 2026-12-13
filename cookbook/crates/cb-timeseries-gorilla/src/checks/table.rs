//! The bits-per-sample table, with the paper's headline guarantees asserted on it.

use std::collections::HashMap;

use crate::chunk::{ts_bits, val_bits};
use crate::corpus::{Kind, Rng, gen_series};
use crate::ints::encode_ints;
use crate::values::{CODECS, Codec};

/// Returns the bytes of the regular timestamps packed as deltas and as deltas of deltas, as printed.
pub fn table(rng: &mut Rng) -> (usize, usize) {
    const N: usize = 10_000;
    println!(
        "\nbits per sample (raw = 128), N = {N}; ts = timestamp stream, then value stream per codec"
    );
    println!(
        "{:<11}{:>7} | {:>9}{:>9}{:>9}{:>9} | {:>7}",
        "dataset", "ts", "Gorilla", "Chimp", "Chimp128", "Elf", "best/128"
    );
    let mut result: HashMap<(Kind, Codec), f64> = HashMap::new();
    let mut ts_cost: HashMap<Kind, f64> = HashMap::new();
    for kind in [
        Kind::Regular,
        Kind::Jittery,
        Kind::Bursty,
        Kind::Constant,
        Kind::RandomWalk,
        Kind::Decimals,
        Kind::Counter,
        Kind::RandomBits,
    ] {
        let (ts, vals) = gen_series(kind, N, rng);
        let tsb = ts_bits(&ts) as f64 / N as f64;
        ts_cost.insert(kind, tsb);
        let mut row = String::new();
        let mut best = f64::MAX;
        for codec in CODECS {
            let vb = val_bits(codec, &vals) as f64 / N as f64;
            result.insert((kind, codec), vb);
            best = best.min(vb);
            row += &format!("{vb:>9.2}");
        }
        println!(
            "{:<11}{tsb:>7.2} | {row} | {:>6.1}x",
            format!("{kind:?}"),
            128.0 / (tsb + best)
        );
    }
    // Headline guarantees of the paper's design
    assert!(
        ts_cost[&Kind::Regular] < 1.05,
        "regular timestamps ~1 bit, got {}",
        ts_cost[&Kind::Regular]
    );
    assert!(
        result[&(Kind::Constant, Codec::Gorilla)] < 1.05,
        "constant values ~1 bit with Gorilla"
    );
    assert!(
        result[&(Kind::Constant, Codec::Chimp)] > 1.95
            && result[&(Kind::Constant, Codec::Chimp)] < 2.05,
        "Chimp pays 2 bits for 'same'"
    );
    assert!(
        ts_cost[&Kind::Jittery] > 5.0 && ts_cost[&Kind::Jittery] < 20.0,
        "jitter costs 8-16 bits per timestamp"
    );
    assert!(
        result[&(Kind::Decimals, Codec::Elf)] < result[&(Kind::Decimals, Codec::Gorilla)],
        "Elf erasing wins on 1-decimal sensor data"
    );
    assert!(
        result[&(Kind::RandomBits, Codec::Gorilla)] > 64.0,
        "incompressible bits expand slightly, never shrink"
    );
    assert!(
        result[&(Kind::Counter, Codec::Gorilla)] < 40.0,
        "integer-valued floats have long trailing zero runs"
    );

    // integer packing of the same regular timestamps and of a bursty one, in bytes
    let (ts, _) = gen_series(Kind::Regular, N, rng);
    let rel: Vec<i64> = ts.iter().map(|&t| t - ts[0]).collect();
    let (d1, d2) = (encode_ints(&rel, 1), encode_ints(&rel, 2));
    println!(
        "\nregular timestamps as integers: raw {} B, delta+zigzag+simple8b {} B, delta-of-delta {} B ({:.2} bits/ts); Gorilla ts stream {} B",
        N * 8,
        d1.len(),
        d2.len(),
        d2.len() as f64 * 8.0 / N as f64,
        ts_bits(&ts) / 8
    );
    assert!(d2.len() < d1.len() && d2.len() < 500);
    (d1.len(), d2.len())
}
