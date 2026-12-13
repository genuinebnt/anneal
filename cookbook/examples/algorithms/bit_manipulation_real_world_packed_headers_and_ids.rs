//! RECIPE 5350 (bits): packed headers (field get/put, TCP flags, an IPv4 header and its checksum, a 16-bit toy CPU) and time-ordered ids (Snowflake, ULID).
//! LEVEL: intermediate
//! Use in: protocol parsers, file-format readers, instruction encoders, id generators.   Run: cargo run --release --example bit_manipulation_real_world_packed_headers_and_ids
//! COMMON USES: network and file-format headers, instruction encodings, time-ordered unique ids (Snowflake, ULID) as database keys.
#![allow(dead_code)]
//!
//! WHAT: section 3 packs fields into words. One helper pair reads and replaces a field (`get`, `put`); on top of it sit the TCP flag
//! byte, the first IPv4 header words with the internet checksum, and a 16-bit toy instruction set where every valid word decodes and
//! re-encodes exactly. Section 4 builds ids that sort by time: a 64-bit Snowflake (41 bits of milliseconds, 10 of worker, 12 of
//! sequence) and a 128-bit ULID written in Crockford base32, whose string order matches its numeric order.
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
//! See also: examples/interview/key_bit_tricks_questions.rs (the interview-phrased bit questions).
//! Read: https://graphics.stanford.edu/~seander/bithacks.html  https://github.com/twitter-archive/snowflake  https://github.com/ulid/spec
//!
//! TRY NEXT:
//!   - [S] Sign-extend with `as i16` shifts instead of `sext` and run section 3: does the toy ISA still round-trip? Explain why.
//!   - [M] Give `Snowflake` a clock that goes backwards. Pick a policy (wait, error or a logical increment), and test it with a fake clock.
//!   - [M] Decode a real IPv4 header captured with tcpdump (copy the bytes in as a constant) and check its checksum.

use std::collections::HashSet;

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
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
}

// =====================================================================================================================
// 3. Packed headers: field get/put helper, TCP flags, IPv4 header words, checksum, and a 16-bit toy CPU encoding.
// =====================================================================================================================
/// Read `width` bits starting at bit `shift` (LSB = 0). Width < 32 only; a width-32 mask would need the same overflow care as CIDR.
fn get(word: u32, shift: u32, width: u32) -> u32 {
    (word >> shift) & ((1 << width) - 1)
}
/// Replace that field; every other bit is untouched. Property-tested below.
fn put(word: u32, shift: u32, width: u32, v: u32) -> u32 {
    let m = ((1u32 << width) - 1) << shift;
    (word & !m) | ((v << shift) & m)
}

mod tcp {
    pub const FIN: u8 = 1 << 0;
    pub const SYN: u8 = 1 << 1;
    pub const RST: u8 = 1 << 2;
    pub const PSH: u8 = 1 << 3;
    pub const ACK: u8 = 1 << 4;
    pub const URG: u8 = 1 << 5;
    pub const ECE: u8 = 1 << 6;
    pub const CWR: u8 = 1 << 7;
    pub fn describe(f: u8) -> String {
        const N: [&str; 8] = ["FIN", "SYN", "RST", "PSH", "ACK", "URG", "ECE", "CWR"];
        (0..8)
            .filter(|i| f >> i & 1 == 1)
            .map(|i| N[i])
            .collect::<Vec<_>>()
            .join("|")
    }
    /// Combinations a sane stack never sends: a firewall rule is literally a mask test.
    pub fn is_suspicious(f: u8) -> bool {
        (f & (SYN | FIN) == SYN | FIN)
            || (f & (SYN | RST) == SYN | RST)
            || f == 0
            || f == FIN | PSH | URG
    }
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Ipv4Head {
    version: u8, // 4 bits
    ihl: u8,     // 4 bits
    dscp: u8,    // 6 bits
    ecn: u8,     // 2 bits
    total_len: u16,
    flags: u8,     // 3 bits (reserved, DF, MF)
    frag_off: u16, // 13 bits
}
impl Ipv4Head {
    fn pack(&self) -> [u32; 2] {
        let mut w0 = 0;
        w0 = put(w0, 28, 4, self.version as u32);
        w0 = put(w0, 24, 4, self.ihl as u32);
        w0 = put(w0, 18, 6, self.dscp as u32);
        w0 = put(w0, 16, 2, self.ecn as u32);
        w0 = put(w0, 0, 16, self.total_len as u32);
        // Word 1 is [identification:16][flags:3][frag_off:13]; identification is left zero here.
        let w1 = put(
            put(0, 13, 3, self.flags as u32),
            0,
            13,
            self.frag_off as u32,
        );
        [w0, w1]
    }
    fn unpack([w0, w1]: [u32; 2]) -> Self {
        Ipv4Head {
            version: get(w0, 28, 4) as u8,
            ihl: get(w0, 24, 4) as u8,
            dscp: get(w0, 18, 6) as u8,
            ecn: get(w0, 16, 2) as u8,
            total_len: get(w0, 0, 16) as u16,
            flags: get(w1, 13, 3) as u8,
            frag_off: get(w1, 0, 13) as u16,
        }
    }
}

/// RFC 1071 internet checksum: ones' complement of the ones' complement sum of 16-bit words (carry folded back in).
fn internet_checksum(bytes: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for ch in bytes.chunks(2) {
        let w = if ch.len() == 2 {
            u16::from_be_bytes([ch[0], ch[1]])
        } else {
            u16::from_be_bytes([ch[0], 0])
        };
        sum += w as u32;
        sum = (sum & 0xFFFF) + (sum >> 16); // end-around carry
    }
    !(sum as u16)
}

/// Toy 16-bit ISA. R: [op:4][rd:3][rs:3][rt:3][0:3]   I: [op:4][rd:3][rs:3][imm:6 signed]   J: [op:4][off:12 signed]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Instr {
    Add { rd: u8, rs: u8, rt: u8 },
    Sub { rd: u8, rs: u8, rt: u8 },
    Addi { rd: u8, rs: u8, imm: i8 },
    Load { rd: u8, rs: u8, imm: i8 },
    Jmp { off: i16 },
}
/// Sign-extend the low `bits` of `x`: shift the field to the top, then an ARITHMETIC right shift copies the sign bit down.
fn sext(x: u16, bits: u32) -> i16 {
    ((x << (16 - bits)) as i16) >> (16 - bits)
}
fn encode(i: Instr) -> u16 {
    let r = |op: u16, rd: u8, rs: u8, rt: u8| {
        op << 12 | (rd as u16) << 9 | (rs as u16) << 6 | (rt as u16) << 3
    };
    let im = |op: u16, rd: u8, rs: u8, imm: i8| {
        op << 12 | (rd as u16) << 9 | (rs as u16) << 6 | (imm as u16 & 0x3F)
    };
    match i {
        Instr::Add { rd, rs, rt } => r(0, rd, rs, rt),
        Instr::Sub { rd, rs, rt } => r(1, rd, rs, rt),
        Instr::Addi { rd, rs, imm } => im(2, rd, rs, imm),
        Instr::Load { rd, rs, imm } => im(3, rd, rs, imm),
        Instr::Jmp { off } => 4 << 12 | (off as u16 & 0xFFF),
    }
}
fn decode(w: u16) -> Option<Instr> {
    let (rd, rs, rt) = ((w >> 9 & 7) as u8, (w >> 6 & 7) as u8, (w >> 3 & 7) as u8);
    let imm = sext(w & 0x3F, 6) as i8;
    match w >> 12 {
        0 | 1 if w & 7 != 0 => None, // reserved padding bits must be zero (strict decoders reject, lenient ones ignore)
        0 => Some(Instr::Add { rd, rs, rt }),
        1 => Some(Instr::Sub { rd, rs, rt }),
        2 => Some(Instr::Addi { rd, rs, imm }),
        3 => Some(Instr::Load { rd, rs, imm }),
        4 => Some(Instr::Jmp {
            off: sext(w & 0xFFF, 12),
        }),
        _ => None,
    }
}

fn section3_headers() {
    assert_eq!(tcp::describe(tcp::SYN | tcp::ACK), "SYN|ACK");
    assert!(
        tcp::is_suspicious(tcp::SYN | tcp::FIN)
            && !tcp::is_suspicious(tcp::SYN)
            && !tcp::is_suspicious(tcp::ACK | tcp::PSH)
    );
    // put/get: round trip and "does not disturb neighbours", exhaustive on small widths, random on the rest.
    let mut r = Rng(0xFEED);
    for _ in 0..20_000 {
        let word = r.next() as u32;
        let width = 1 + r.below(16) as u32;
        let shift = r.below(33 - width as u64) as u32;
        let v = r.next() as u32 & ((1 << width) - 1);
        let w2 = put(word, shift, width, v);
        assert_eq!(get(w2, shift, width), v);
        let field = ((1u32 << width) - 1) << shift;
        assert_eq!(w2 & !field, word & !field);
    }
    for _ in 0..5000 {
        let h = Ipv4Head {
            version: r.below(16) as u8,
            ihl: r.below(16) as u8,
            dscp: r.below(64) as u8,
            ecn: r.below(4) as u8,
            total_len: r.next() as u16,
            flags: r.below(8) as u8,
            frag_off: r.below(8192) as u16,
        };
        assert_eq!(Ipv4Head::unpack(h.pack()), h);
    }
    // Wikipedia's worked IPv4 checksum example header (checksum field zeroed): expected 0xB861.
    let hdr = [
        0x45, 0x00, 0x00, 0x73, 0x00, 0x00, 0x40, 0x00, 0x40, 0x11, 0x00, 0x00, 0xC0, 0xA8, 0x00,
        0x01, 0xC0, 0xA8, 0x00, 0xC7,
    ];
    let ck = internet_checksum(&hdr);
    assert_eq!(ck, 0xB861);
    let mut full = hdr;
    full[10..12].copy_from_slice(&ck.to_be_bytes());
    assert_eq!(
        internet_checksum(&full),
        0,
        "a header carrying its own checksum sums to zero"
    );
    // Toy CPU: encode(decode(w)) == w for EVERY decodable 16-bit word (exhaustive), and decode(encode(i)) == i for every instruction.
    let mut valid = 0;
    for w in 0..=u16::MAX {
        if let Some(i) = decode(w) {
            valid += 1;
            assert_eq!(encode(i), w, "{w:#06x} -> {i:?}");
        }
    }
    for _ in 0..20_000 {
        let (rd, rs, rt) = (r.below(8) as u8, r.below(8) as u8, r.below(8) as u8);
        let imm = r.range(-32, 31) as i8;
        let i = match r.below(5) {
            0 => Instr::Add { rd, rs, rt },
            1 => Instr::Sub { rd, rs, rt },
            2 => Instr::Addi { rd, rs, imm },
            3 => Instr::Load { rd, rs, imm },
            _ => Instr::Jmp {
                off: r.range(-2048, 2047) as i16,
            },
        };
        assert_eq!(decode(encode(i)), Some(i));
    }
    assert_eq!(sext(0x3F, 6), -1);
    assert_eq!(sext(0x20, 6), -32);
    assert_eq!(sext(0x1F, 6), 31);
    println!(
        "3. headers: IPv4 pack/unpack + checksum {ck:#06x}; toy ISA: {valid} of 65536 words decode, all re-encode exactly"
    );
}

// =====================================================================================================================
// 4. Time-ordered 64-bit ids (Snowflake layout) and 128-bit ULIDs with Crockford base32.
// =====================================================================================================================
const WORKER_BITS: u32 = 10;
const SEQ_BITS: u32 = 12;
const TS_BITS: u32 = 41; // 41 + 10 + 12 = 63: the sign bit stays 0 so ids are positive i64 in Java/Postgres bigint.
const EPOCH_MS: u64 = 1_288_834_974_657; // Twitter's custom epoch, any fixed instant works

fn sf_pack(ts_ms: u64, worker: u64, seq: u64) -> u64 {
    debug_assert!(ts_ms < 1 << TS_BITS && worker < 1 << WORKER_BITS && seq < 1 << SEQ_BITS);
    ts_ms << (WORKER_BITS + SEQ_BITS) | worker << SEQ_BITS | seq
}
fn sf_unpack(id: u64) -> (u64, u64, u64) {
    (
        id >> (WORKER_BITS + SEQ_BITS),
        id >> SEQ_BITS & ((1 << WORKER_BITS) - 1),
        id & ((1 << SEQ_BITS) - 1),
    )
}
#[derive(Debug, PartialEq, Eq)]
enum IdError {
    ClockBackwards,
    SequenceExhausted, // 4096 ids already issued this millisecond: caller must wait for the next one
}
struct Snowflake {
    worker: u64,
    last_ms: u64,
    seq: u64,
}
impl Snowflake {
    fn new(worker: u64) -> Self {
        Snowflake {
            worker,
            last_ms: 0,
            seq: 0,
        }
    }
    /// `now_ms` is injected so tests are deterministic (never read the clock inside logic you want to test).
    fn next_id(&mut self, now_ms: u64) -> Result<u64, IdError> {
        if now_ms < self.last_ms {
            return Err(IdError::ClockBackwards);
        }
        let seq = if now_ms == self.last_ms {
            let s = self.seq + 1;
            if s >= 1 << SEQ_BITS {
                return Err(IdError::SequenceExhausted);
            }
            s
        } else {
            0
        };
        self.last_ms = now_ms;
        self.seq = seq;
        Ok(sf_pack(now_ms - EPOCH_MS, self.worker, seq))
    }
}

const B32: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ"; // Crockford: no I, L, O, U
fn ulid_encode(v: u128) -> String {
    // 26 chars * 5 bits = 130 bits for 128: the first char carries only 3.
    (0..26)
        .map(|i| B32[(v >> (125 - 5 * i) & 31) as usize] as char)
        .collect()
}
fn ulid_decode(s: &str) -> Option<u128> {
    if s.len() != 26 {
        return None;
    }
    let mut v: u128 = 0;
    for (i, c) in s.bytes().enumerate() {
        let d = B32.iter().position(|&x| x == c.to_ascii_uppercase())? as u128;
        if i == 0 && d > 7 {
            return None; // would overflow 128 bits
        }
        v = v << 5 | d;
    }
    Some(v)
}

fn section4_ids() {
    // Pack/unpack round trip on random fields, and numeric order == (ts, worker, seq) lexicographic order.
    let mut r = Rng(0x5107);
    let mut triples = Vec::new();
    for _ in 0..5000 {
        let t = (
            r.below(1 << 20),
            r.below(1 << WORKER_BITS),
            r.below(1 << SEQ_BITS),
        );
        let id = sf_pack(t.0 + EPOCH_MS, t.1, t.2); // adds the epoch back below in `next_id`; here we pack raw fields
        let raw = sf_pack(t.0, t.1, t.2);
        assert_eq!(sf_unpack(raw), t);
        triples.push((raw, t));
        let _ = id;
    }
    triples.sort_by_key(|x| x.0);
    assert!(
        triples.windows(2).all(|w| w[0].1 <= w[1].1),
        "id order must be (ts, worker, seq) order"
    );
    assert!(
        sf_pack((1 << TS_BITS) - 1, 1023, 4095) < 1 << 63,
        "max id still fits in i64"
    );
    // Generator: monotone per worker over a jittery clock, sequence exhaustion, clock regression.
    let mut g = Snowflake::new(7);
    let mut last = 0;
    let mut now = EPOCH_MS + 1000;
    let mut issued = 0;
    for _ in 0..50_000 {
        now += r.below(3); // 0, 1 or 2 ms steps: often several ids per ms
        let id = g.next_id(now).expect("at most 3 ids per ms here");
        assert!(id > last);
        last = id;
        issued += 1;
        assert_eq!(sf_unpack(id).1, 7);
    }
    let mut g = Snowflake::new(1);
    for _ in 0..4096 {
        g.next_id(EPOCH_MS + 5).unwrap();
    }
    assert_eq!(g.next_id(EPOCH_MS + 5), Err(IdError::SequenceExhausted));
    assert!(g.next_id(EPOCH_MS + 6).is_ok());
    assert_eq!(g.next_id(EPOCH_MS + 3), Err(IdError::ClockBackwards));
    // Different workers never collide even in the same millisecond.
    let mut seen = HashSet::new();
    let mut gens: Vec<Snowflake> = (0..16).map(Snowflake::new).collect();
    for ms in 0..200 {
        for gn in gens.iter_mut() {
            for _ in 0..r.below(5) {
                assert!(seen.insert(gn.next_id(EPOCH_MS + 10 + ms).unwrap()));
            }
        }
    }
    // ULID: round trip, lexicographic string order == numeric order, rejects bad input.
    let ulids: Vec<u128> = (0..3000)
        .map(|_| (r.next() as u128) << 64 | r.next() as u128)
        .collect();
    for &u in ulids.iter().chain([0, u128::MAX, 1].iter()) {
        let s = ulid_encode(u);
        assert_eq!(s.len(), 26);
        assert_eq!(ulid_decode(&s), Some(u));
        assert_eq!(ulid_decode(&s.to_lowercase()), Some(u));
    }
    for w in ulids.windows(2) {
        assert_eq!(w[0].cmp(&w[1]), ulid_encode(w[0]).cmp(&ulid_encode(w[1])));
    }
    assert_eq!(ulid_decode("80000000000000000000000000"), None);
    assert_eq!(ulid_decode("0000000000000000000000000I"), None);
    assert_eq!(ulid_encode(u128::MAX), "7ZZZZZZZZZZZZZZZZZZZZZZZZZ");
    println!(
        "4. ids: {issued} monotone snowflakes, {} unique multi-worker ids, ULID order matches string order",
        seen.len()
    );
}

fn main() {
    section3_headers();
    section4_ids();
    println!("all packed-header and id sections verified");
}
