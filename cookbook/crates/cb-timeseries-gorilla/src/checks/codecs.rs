//! The codec checks: bit I/O and bucket sizes, 3000 random series through every codec bit-exact (and truncated), and
//! the chunk's policies.

use crate::bits::{BitReader, BitWriter};
use crate::chunk::{AppendError, Chunk, DecodeError, MAGIC, decode_chunk, encode_chunk};
use crate::corpus::{KINDS, Kind, Rng, gen_series};
use crate::ints::{decode_ints, encode_ints};
use crate::timestamps::TsState;
use crate::values::{CODECS, Codec, elf_erase};

fn assert_exact(codec: Codec, ts: &[i64], vals: &[f64], got: &[(i64, f64)], ctx: &str) {
    assert_eq!(got.len(), ts.len(), "{ctx} {codec:?}: length");
    for (i, &(t, v)) in got.iter().enumerate() {
        assert_eq!(t, ts[i], "{ctx} {codec:?}: ts[{i}]");
        assert_eq!(
            v.to_bits(),
            vals[i].to_bits(),
            "{ctx} {codec:?}: value[{i}] {} vs {}",
            v,
            vals[i]
        );
    }
}

// ---------------------------------------------------------------- tests
pub fn test_bit_io() {
    let mut w = BitWriter::default();
    w.bits(0b101, 3);
    w.bits(u64::MAX, 64);
    w.bits(0, 0);
    w.bits(0x1234, 13);
    w.bit(true);
    let mut r = BitReader::new(&w.buf);
    assert_eq!(r.bits(3), Some(0b101));
    assert_eq!(r.bits(64), Some(u64::MAX));
    assert_eq!(r.bits(13), Some(0x1234 & 0x1fff));
    assert_eq!(r.bit(), Some(true));
    assert_eq!(w.nbits, 81);
    assert!(r.bits(8).is_none() || w.buf.len() * 8 >= r.pos + 8);
    // dod bucket boundaries each cost the documented number of bits
    for (dod, cost) in [
        (0i64, 1),
        (1, 9),
        (-63, 9),
        (64, 9),
        (65, 12),
        (-255, 12),
        (256, 12),
        (257, 16),
        (2048, 16),
        (2049, 68),
        (i64::MIN, 68),
    ] {
        let (mut w, mut s) = (BitWriter::default(), TsState::default());
        s.put(&mut w, 0);
        s.put(&mut w, 0); // delta 0
        let before = w.nbits;
        s.put(&mut w, dod); // delta = dod, previous delta 0
        assert_eq!(w.nbits - before, cost, "dod {dod}");
    }
    println!("bit I/O and dod bucket sizes: ok");
}

/// Returns the samples per codec and the total chunk bytes of each codec, as printed.
pub fn test_round_trips(rng: &mut Rng) -> (usize, [usize; 4]) {
    let mut sizes = [0usize; 4];
    let mut samples = 0usize;
    for case in 0..3000 {
        let kind = KINDS[case % KINDS.len()];
        let n = match rng.below(8) {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => rng.below(300) as usize,
        };
        let (ts, vals) = gen_series(kind, n, rng);
        for (ci, &codec) in CODECS.iter().enumerate() {
            let bytes = encode_chunk(codec, &ts, &vals);
            let got = decode_chunk(&bytes)
                .unwrap_or_else(|e| panic!("case {case} {kind:?} {codec:?}: {e:?}"));
            assert_exact(codec, &ts, &vals, &got, &format!("case {case} {kind:?}"));
            sizes[ci] += bytes.len();
            // truncation must be a clean error: drop one byte (>= 1 real bit is lost) and a random prefix
            if n > 0 {
                assert_eq!(
                    decode_chunk(&bytes[..bytes.len() - 1]),
                    Err(DecodeError::Truncated),
                    "{kind:?} {codec:?} trunc"
                );
                let cut = rng.below(bytes.len() as u64) as usize;
                assert!(decode_chunk(&bytes[..cut]).is_err());
            }
        }
        samples += n;
        // integer path: timestamps with order 2, arbitrary ints with order 1, including i64 extremes
        for order in [1, 2] {
            let ints: Vec<i64> = if kind == Kind::Extremes || kind == Kind::Unsorted {
                ts.clone()
            } else {
                ts.iter().map(|&t| t - 1_700_000_000_000).collect()
            };
            let enc = encode_ints(&ints, order);
            assert_eq!(
                decode_ints(&enc).as_deref(),
                Some(&ints[..]),
                "ints {kind:?} order {order}"
            );
        }
    }
    println!(
        "round-trip: 3000 series x 4 codecs bit-exact ({samples} samples/codec); total bytes {sizes:?} (Gorilla/Chimp/Chimp128/Elf)"
    );
    (samples, sizes)
}

pub fn test_policies() {
    let mut c = Chunk::new(Codec::Gorilla);
    c.append(100, 1.0).unwrap();
    c.append(100, 2.0).unwrap(); // duplicate timestamp is allowed
    c.append(160, 3.0).unwrap();
    assert_eq!(
        c.append(150, 4.0),
        Err(AppendError::OutOfOrder {
            last: 160,
            got: 150
        })
    );
    assert_eq!(c.count, 3, "rejected sample must not be written");
    let got = decode_chunk(&c.finish()).unwrap();
    assert_eq!(got, vec![(100, 1.0), (100, 2.0), (160, 3.0)]);
    assert_eq!(decode_chunk(b"nope"), Err(DecodeError::BadHeader));
    let mut hdr = MAGIC.to_vec();
    hdr.extend_from_slice(&[9, 0, 0, 0, 0]);
    assert_eq!(
        decode_chunk(&hdr),
        Err(DecodeError::BadHeader),
        "unknown codec id"
    );
    let mut lying = MAGIC.to_vec();
    lying.extend_from_slice(&[0, 255, 255, 255, 255, 0]);
    assert_eq!(
        decode_chunk(&lying),
        Err(DecodeError::Truncated),
        "huge count with tiny payload"
    );
    // Elf erase is lossless and actually erases on decimals
    let (d, e) = elf_erase(21.3).unwrap();
    assert_eq!(d, 1);
    assert!(
        e.to_bits().trailing_zeros() >= 30,
        "21.3 should lose many mantissa bits, got {}",
        e.to_bits().trailing_zeros()
    );
    assert_eq!(format!("{e:.1}").parse::<f64>().unwrap(), 21.3);
    assert!(
        elf_erase(f64::NAN).is_none() && elf_erase(0.0).is_none() && elf_erase(0.1 + 0.2).is_none()
    );
    println!("policies (reject out-of-order, header/lying-count errors, Elf erase): ok");
}
