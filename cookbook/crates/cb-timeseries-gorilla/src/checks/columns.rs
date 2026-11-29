//! The integer and tag columns: simple8b round trips at every width, zigzag, and dictionary + RLE tag columns.

use crate::corpus::Rng;
use crate::ints::{simple8b_pack, simple8b_unpack, unzigzag, zigzag};
use crate::tags::{decode_tags, encode_tags};

/// Returns the tag column's raw and encoded byte counts, as printed.
pub fn test_simple8b_and_tags(rng: &mut Rng) -> (usize, usize) {
    for _ in 0..500 {
        let n = rng.below(500) as usize;
        let width = [0u32, 1, 3, 8, 20, 40, 60][rng.below(7) as usize];
        let vals: Vec<u64> = (0..n)
            .map(|_| {
                if width == 0 {
                    0
                } else {
                    rng.next() >> (64 - width)
                }
            })
            .collect();
        let words = simple8b_pack(&vals).unwrap();
        assert_eq!(simple8b_unpack(&words, n).unwrap(), vals);
        assert!(
            words.len() <= n.max(1),
            "never worse than one word per value"
        );
    }
    assert!(
        simple8b_pack(&[1 << 60]).is_none(),
        "values >= 2^60 need the raw fallback"
    );
    assert_eq!(
        simple8b_pack(&vec![0u64; 480]).unwrap().len(),
        2,
        "480 zeros = two 240-runs"
    );
    assert!(
        (-3i64..3)
            .chain([i64::MIN, i64::MAX])
            .all(|x| unzigzag(zigzag(x)) == x)
    );
    // tags
    let hosts = ["web-01", "web-02", "db-01", "cache-7", ""];
    let mut raw = 0;
    let mut enc = 0;
    for _ in 0..300 {
        let mut col = Vec::new();
        while col.len() < rng.below(400) as usize {
            let h = hosts[rng.below(hosts.len() as u64) as usize].to_string();
            let run = 1 + rng.below(30) as usize;
            col.extend(std::iter::repeat_n(h, run));
        }
        let b = encode_tags(&col);
        assert_eq!(decode_tags(&b).unwrap(), col);
        raw += col.iter().map(|s| s.len() + 1).sum::<usize>();
        enc += b.len();
        assert!(decode_tags(&b[..b.len().saturating_sub(1)]).is_none() || b.is_empty());
    }
    println!(
        "simple8b + dictionary/RLE tags: ok (tag column bytes {raw} raw -> {enc} encoded, {:.1}x)",
        raw as f64 / enc as f64
    );
    (raw, enc)
}
