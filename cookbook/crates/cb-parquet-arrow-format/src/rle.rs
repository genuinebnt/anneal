//! The RLE / bit-packing hybrid, Parquet's encoding for definition levels and dictionary indices.
//!
//! Both are lists of small integers that are usually long runs ("not null" 10,000 times) or usually small numbers. The format is a
//! sequence of RUNS, each starting with a varint header whose lowest bit says which kind:
//!
//! * lowest bit 0: an RLE run. `header >> 1` is the repeat count; the value follows in `ceil(bit_width / 8)` bytes, little endian.
//! * lowest bit 1: a bit-packed run. `header >> 1` is the number of GROUPS of 8 values; each value takes `bit_width` bits, packed
//!   from the least significant bit of each byte. A group of 8 values is therefore exactly `bit_width` bytes.
//!
//! The encoder chooses per stretch of input: eight or more equal values become an RLE run, anything else is bit-packed in groups
//! of eight (the last group is padded with zeros, and the reader stops at the count it was told, so padding is never read).

use crate::thrift::put_varint;

pub fn bit_width(max_value: u32) -> u8 {
    (32 - max_value.leading_zeros()) as u8
}

pub fn encode(values: &[u32], width: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    let mut literal: Vec<u32> = Vec::new(); // values waiting to be bit-packed
    let flush = |out: &mut Vec<u8>, literal: &mut Vec<u32>| {
        if literal.is_empty() {
            return;
        }
        let groups = literal.len().div_ceil(8);
        literal.resize(groups * 8, 0);
        put_varint(out, (groups as u64) << 1 | 1);
        let mut acc = 0u64;
        let mut bits = 0u32;
        for &v in literal.iter() {
            acc |= (v as u64) << bits;
            bits += width as u32;
            while bits >= 8 {
                out.push(acc as u8);
                acc >>= 8;
                bits -= 8;
            }
        }
        debug_assert_eq!(bits, 0);
        literal.clear();
    };
    while i < values.len() {
        let mut run = 1;
        while i + run < values.len() && values[i + run] == values[i] {
            run += 1;
        }
        // Bit-packed runs come in whole groups of 8, so before an RLE run the pending literal must be topped up to a group
        // boundary with the first values of the run. That is only worth doing if at least 8 values still remain for the RLE run.
        let fill = (8 - literal.len() % 8) % 8;
        if run >= 8 && run - fill >= 8 {
            literal.extend(std::iter::repeat_n(values[i], fill));
            flush(&mut out, &mut literal);
            let rle = run - fill;
            put_varint(&mut out, (rle as u64) << 1);
            out.extend_from_slice(&values[i].to_le_bytes()[..(width as usize).div_ceil(8)]);
        } else {
            literal.extend(std::iter::repeat_n(values[i], run));
        }
        i += run;
    }
    flush(&mut out, &mut literal);
    out
}

/// Decode exactly `count` values. The input is untrusted: every length is checked against the buffer before it is used, a run
/// never produces more than the values still wanted, and nothing is allocated from a claimed size.
pub fn decode(buf: &[u8], width: u8, count: usize) -> Result<Vec<u32>, String> {
    if width > 32 {
        return Err(format!("bit width {width} is more than 32"));
    }
    // `count` comes from the file: reserve at most a modest amount and let the vector grow as real values arrive
    let mut out = Vec::with_capacity(count.min(1 << 16));
    let mut pos = 0;
    let short = || "RLE data ends early".to_string();
    while out.len() < count {
        let (mut header, mut shift) = (0u64, 0u32);
        loop {
            let b = *buf.get(pos).ok_or_else(short)?;
            pos += 1;
            if shift >= 64 {
                return Err("RLE run header is too long".into());
            }
            header |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        let want = count - out.len();
        if header & 1 == 0 {
            let n = usize::try_from(header >> 1).unwrap_or(usize::MAX);
            let nbytes = (width as usize).div_ceil(8);
            let mut v = [0u8; 4];
            v[..nbytes].copy_from_slice(buf.get(pos..pos + nbytes).ok_or_else(short)?);
            pos += nbytes;
            let v = u32::from_le_bytes(v);
            if width < 32 && v >> width != 0 {
                return Err(format!("RLE value {v} does not fit in {width} bits"));
            }
            out.extend(std::iter::repeat_n(v, n.min(want)));
        } else {
            let groups = usize::try_from(header >> 1).unwrap_or(usize::MAX);
            let nbytes = groups.checked_mul(width as usize).ok_or_else(short)?;
            let end = pos.checked_add(nbytes).ok_or_else(short)?;
            let bytes = buf.get(pos..end).ok_or_else(short)?;
            pos = end;
            if width == 0 {
                // zero-width values are all 0 and take no bytes: do not loop over a claimed group count
                out.extend(std::iter::repeat_n(0, groups.saturating_mul(8).min(want)));
                continue;
            }
            let (mut acc, mut bits, mut at) = (0u64, 0u32, 0);
            for _ in 0..groups.saturating_mul(8).min(want) {
                while bits < width as u32 {
                    acc |= (bytes[at] as u64) << bits;
                    at += 1;
                    bits += 8;
                }
                let v = (acc & ((1u64 << width) - 1)) as u32;
                acc >>= width;
                bits -= width as u32;
                out.push(v);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rng(seed: &mut u64) -> u64 {
        *seed ^= *seed >> 12;
        *seed ^= *seed << 25;
        *seed ^= *seed >> 27;
        seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[test]
    fn bit_widths() {
        assert_eq!([0, 1, 2, 3, 4, 255, 256].map(bit_width), [0, 1, 2, 2, 3, 8, 9]);
    }

    #[test]
    fn a_long_run_is_one_rle_run() {
        let enc = encode(&vec![1; 1000], 1);
        assert_eq!(enc, vec![0xD0, 0x0F, 0x01], "header (1000 << 1) as a varint, then the value 1");
        assert_eq!(decode(&enc, 1, 1000).unwrap(), vec![1; 1000]);
    }

    #[test]
    fn eight_distinct_values_are_one_bit_packed_group() {
        let v = [0, 1, 2, 3, 4, 5, 6, 7];
        let enc = encode(&v, 3);
        assert_eq!(enc.len(), 1 + 3, "one header byte (1 group, odd) and 3 bytes for 8 values of 3 bits");
        assert_eq!(enc[0], 0b11);
        assert_eq!(enc[1..], [0b1000_1000, 0b1100_0110, 0b1111_1010]);
        assert_eq!(decode(&enc, 3, 8).unwrap(), v);
    }

    #[test]
    fn random_sequences_of_every_width_and_shape_round_trip() {
        let mut seed = 99;
        for width in 1..=20u8 {
            for shape in 0..40 {
                let n = (rng(&mut seed) % 200) as usize;
                let max = (1u64 << width) - 1;
                let mut v = Vec::new();
                while v.len() < n {
                    let x = (rng(&mut seed) & max) as u32;
                    let run = if shape % 3 == 0 { 1 } else { 1 + (rng(&mut seed) % 20) as usize };
                    v.extend(std::iter::repeat_n(x, run));
                }
                v.truncate(n);
                let enc = encode(&v, width);
                assert_eq!(decode(&enc, width, n).unwrap(), v, "width {width} shape {shape} n {n}");
            }
        }
    }

    #[test]
    fn truncated_data_is_an_error() {
        let enc = encode(&[1, 2, 3, 4, 5, 6, 7, 1, 2], 3);
        assert!(decode(&enc[..enc.len() - 1], 3, 9).is_err());
    }
}
