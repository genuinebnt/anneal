//! RECIPE 5351 (bits): bit streams: LEB128 varint, zigzag, Elias-gamma and Golomb-Rice codes with a BitWriter and a BitReader, sizes compared on one workload.
//! LEVEL: intermediate
//! Use in: compressors, serialisers, protocol and file formats.   Run: cargo run --release --example bit_manipulation_real_world_bit_streams
//! COMMON USES: varint encodings (protobuf-style), entropy-coder bit streams, posting-list and time-series compression.
#![allow(dead_code)]
//!
//! WHAT: a varint stores 7 bits per byte and a continuation bit, so small numbers take one byte. Zigzag maps signed numbers to unsigned
//! ones (0, -1, 1, -2 to 0, 1, 2, 3), so a small negative number stays small. Elias-gamma and Golomb-Rice codes go below the byte: they need a
//! `BitWriter` and a `BitReader`, written here bit by bit. Each code round-trips a stream of 20,000 values, and the sizes are printed side by side.
//! Each section is a real use of bits, and each has an ORACLE: an obviously-correct slow version, an exhaustive loop, or seeded
//! random inputs. examples/algorithms/bit_tricks.rs is the toolbox (popcount, SWAR, Morton, PDEP/PEXT, clmul...); this set is the
//! applications, and it only re-derives a trick when the application needs it.
//!
//! THE SET: the bit-manipulation applications are split by topic, one file each. Sections keep their numbers, so "section 12"
//! means that section, in whichever file holds it:
//!   bit_manipulation_real_world                             1 flag sets, 2 CIDR and longest-prefix match
//!   bit_manipulation_real_world_packed_headers_and_ids      3 packed headers and a toy CPU, 4 Snowflake and ULID ids
//!   bit_manipulation_real_world_bit_streams                 5 varint, zigzag, Elias-gamma and Rice bit streams
//!   bit_manipulation_real_world_chess_attacks               6 chess bitboards, part one: attack sets and magic bitboards
//!   bit_manipulation_real_world_chess_perft                 6 chess bitboards, part two: move generation and perft
//!   bit_manipulation_real_world_bitmask_dp_and_popcount     7 bitmask DP (TSP, subset sum, SOS), 8 Gray code, reversal, popcount
//!   bit_manipulation_real_world_branchless_xor_and_subsets  9 branchless tricks, 10 XOR tricks, 11 submasks and Gosper's hack
//!   bit_manipulation_real_world_bitmaps_and_sudoku          12 bitmap index, Bloom filter, rank/select, 13 Sudoku masks
//!   bit_manipulation_real_world_endianness_and_pitfalls     14 endianness, 15 Rust pitfalls
//!
//! See also: examples/encoding_compression (the codecs in real formats).
//! Read: https://graphics.stanford.edu/~seander/bithacks.html
//!
//! TRY NEXT:
//!   - [M] Port `BitWriter`/`BitReader` to write 64-bit words at a time (buffer in a u64 accumulator) and re-run the Rice round-trip property; measure the speedup versus the per-bit `put_bit`.
//!   - [S] Pick the best Rice parameter k from the mean of the values and compare its size with k = 2 on the same workload.
//!   - [S] Feed `varint_decode` a buffer cut in the middle of a value and check that it returns None, never a wrong number.

// =====================================================================================================================
// Plumbing: seeded xorshift.
// =====================================================================================================================
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

// =====================================================================================================================
// 5. Bit streams: LEB128 varint, zigzag, Elias-gamma and Golomb-Rice codes with a BitWriter / BitReader.
// =====================================================================================================================
fn varint_encode(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push((v & 0x7F) as u8 | 0x80); // low 7 bits + continuation flag
        v >>= 7;
    }
    out.push(v as u8);
}
fn varint_decode(buf: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, &b) in buf.iter().enumerate() {
        if i >= 10 {
            return None; // u64 needs at most 10 groups of 7 bits
        }
        let part = (b & 0x7F) as u64;
        if i == 9 && part > 1 {
            return None; // would overflow 64 bits
        }
        v |= part << (7 * i);
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None // truncated
}
/// Zigzag maps signed to unsigned so small magnitudes stay small: 0,-1,1,-2,2 -> 0,1,2,3,4. `>> 63` on i64 is an arithmetic shift (all ones if negative).
fn zigzag(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}
fn unzigzag(z: u64) -> i64 {
    (z >> 1) as i64 ^ -((z & 1) as i64)
}

#[derive(Default)]
struct BitWriter {
    bytes: Vec<u8>,
    nbits: usize,
}
impl BitWriter {
    fn put_bit(&mut self, b: bool) {
        if self.nbits.is_multiple_of(8) {
            self.bytes.push(0);
        }
        if b {
            *self.bytes.last_mut().unwrap() |= 0x80 >> (self.nbits % 8); // MSB-first within each byte
        }
        self.nbits += 1;
    }
    /// Write the low `n` bits of `v`, most significant first.
    fn put_bits(&mut self, v: u64, n: u32) {
        for i in (0..n).rev() {
            self.put_bit(v >> i & 1 == 1);
        }
    }
}
struct BitReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        BitReader { bytes, pos: 0 }
    }
    fn bit(&mut self) -> Option<bool> {
        let byte = *self.bytes.get(self.pos / 8)?;
        let b = byte & (0x80 >> (self.pos % 8)) != 0;
        self.pos += 1;
        Some(b)
    }
    fn bits(&mut self, n: u32) -> Option<u64> {
        let mut v = 0;
        for _ in 0..n {
            v = v << 1 | self.bit()? as u64;
        }
        Some(v)
    }
}
/// Elias gamma for n >= 1: floor(log2 n) zeros, then n in binary (which starts with the 1 that ends the zero run). Length 2*floor(log2 n)+1.
fn gamma_put(w: &mut BitWriter, n: u64) {
    assert!(n >= 1);
    let l = 63 - n.leading_zeros();
    w.put_bits(0, l);
    w.put_bits(n, l + 1);
}
fn gamma_get(r: &mut BitReader) -> Option<u64> {
    let mut zeros = 0;
    while !r.bit()? {
        zeros += 1;
        if zeros > 63 {
            return None;
        }
    }
    Some(1u64 << zeros | r.bits(zeros)?)
}
/// Golomb-Rice with divisor 2^k: quotient in unary (q ones, one zero), remainder in k bits. Optimal for geometric data (used in FLAC, lossless audio).
fn rice_put(w: &mut BitWriter, n: u64, k: u32) {
    for _ in 0..n >> k {
        w.put_bit(true);
    }
    w.put_bit(false);
    w.put_bits(n, k); // put_bits keeps only the low k bits: exactly the remainder
}
fn rice_get(r: &mut BitReader, k: u32) -> Option<u64> {
    let mut q = 0u64;
    while r.bit()? {
        q += 1;
    }
    Some(q << k | r.bits(k)?)
}

fn section5_streams() {
    let mut buf = Vec::new();
    varint_encode(300, &mut buf);
    assert_eq!(buf, [0xAC, 0x02], "the protobuf documentation example");
    let mut r = Rng(0xB175);
    // zigzag exhaustive over i16, edge cases over i64.
    for n in i16::MIN..=i16::MAX {
        assert_eq!(unzigzag(zigzag(n as i64)), n as i64);
    }
    for n in [i64::MIN, i64::MAX, 0, -1, 1] {
        assert_eq!(unzigzag(zigzag(n)), n);
    }
    assert_eq!([0, -1, 1, -2, 2].map(zigzag), [0, 1, 2, 3, 4]);
    // varint round trip over a stream of mixed magnitudes, plus malformed inputs.
    let values: Vec<u64> = (0..20_000).map(|_| r.next() >> r.below(64)).collect();
    let mut stream = Vec::new();
    for &v in &values {
        varint_encode(v, &mut stream);
    }
    let (mut pos, mut got) = (0, Vec::new());
    while pos < stream.len() {
        let (v, n) = varint_decode(&stream[pos..]).unwrap();
        got.push(v);
        pos += n;
    }
    assert_eq!(got, values);
    assert_eq!(varint_decode(&[0x80]), None, "truncated");
    assert_eq!(varint_decode(&[0xFF; 11]), None, "too long");
    let mut max = Vec::new();
    varint_encode(u64::MAX, &mut max);
    assert_eq!((max.len(), varint_decode(&max)), (10, Some((u64::MAX, 10))));
    // Gamma and Rice: round trip + gamma length formula + compression vs fixed 32-bit on geometric-ish data.
    let data: Vec<u64> = (0..20_000)
        .map(|_| (r.next().trailing_zeros() as u64) * 3 + r.below(4))
        .collect();
    let mut gw = BitWriter::default();
    for &x in &data {
        let before = gw.nbits;
        gamma_put(&mut gw, x + 1);
        assert_eq!(
            gw.nbits - before,
            2 * (63 - (x + 1).leading_zeros()) as usize + 1
        );
    }
    let mut gr = BitReader::new(&gw.bytes);
    for &x in &data {
        assert_eq!(gamma_get(&mut gr), Some(x + 1));
    }
    let mean = data.iter().sum::<u64>() / data.len() as u64;
    let k = 63 - mean.max(1).leading_zeros();
    let mut rw = BitWriter::default();
    for &x in &data {
        rice_put(&mut rw, x, k);
    }
    let mut rr = BitReader::new(&rw.bytes);
    for &x in &data {
        assert_eq!(rice_get(&mut rr, k), Some(x));
    }
    let mut vb = Vec::new();
    data.iter().for_each(|&x| varint_encode(x, &mut vb));
    assert!(rw.bytes.len() < data.len() * 4 && gw.bytes.len() < data.len() * 4);
    println!(
        "5. streams: {} values: fixed u32 {} B, varint {} B, gamma {} B, Rice(k={k}) {} B",
        data.len(),
        data.len() * 4,
        vb.len(),
        gw.bytes.len(),
        rw.bytes.len()
    );
    assert_eq!(BitReader::new(&[]).bit(), None);
}

fn main() {
    section5_streams();
    println!("all bit-stream sections verified");
}
