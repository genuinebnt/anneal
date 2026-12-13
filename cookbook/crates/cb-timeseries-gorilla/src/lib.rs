//! RECIPE 860 (compression): Gorilla time-series compression: delta-of-delta timestamps, XOR floats, Chimp/Chimp128, an Elf-style eraser, simple8b integers, dictionary+RLE tags.
//! LEVEL: advanced
//! Use in: any TSDB or metrics pipeline that must keep millions of (timestamp, float) samples in RAM or in small blocks.   Run: cargo run --release -p cb-timeseries-gorilla
//! COMMON USES: the Gorilla scheme (Facebook, 2015) is the in-memory chunk format of Prometheus/VictoriaMetrics-style engines
//! (Prometheus's XOR chunks follow it closely) and of InfluxDB's float blocks; simple8b packs the integer columns
//! of InfluxDB TSM files; dictionary + RLE is how columnar stores keep low-cardinality tag columns; Chimp and Elf are
//! 2022-23 research improvements of the XOR idea.
//! Course: CMU Database Group time-series talks (InfluxDB storage engine); paper: Gorilla (VLDB 2015), Chimp (VLDB 2022).

//!
//! WHAT: monitoring data is (timestamp, f64) pairs where consecutive timestamps are almost equally spaced and consecutive
//! values are almost equal. A raw sample is 128 bits; Gorilla reports ~1.37 bytes per sample on Facebook's data.
//! HOW (all codecs below share one MSB-first `BitWriter`/`BitReader`; chunk = header + one interleaved bit stream):
//! * TIMESTAMPS: delta-of-delta. dod = (t[i]-t[i-1]) - (t[i-1]-t[i-2]). Prefix codes: `0` (dod 0), `10`+7 bits, `110`+9,
//!   `1110`+12, `1111`+64 raw bits (the paper uses 32; 64 keeps i64 extremes exact). A perfectly regular series therefore costs
//!   ONE bit per timestamp. All arithmetic is wrapping, so even i64::MIN..MAX jumps and out-of-order input round-trip.
//! * GORILLA XOR: x = bits(v) ^ bits(prev). `0` = identical. `10` = x fits in the previous (leading, trailing) zero window:
//!   write only the window bits. `11` = new window: 5 bits leading zeros (capped at 31), 6 bits length (64 stored as 0), payload.
//! * CHIMP: observes that the window-reuse code is rarely worth it and trailing zeros only pay off when there are MANY.
//!   Flags (2 bits): `00` same, `01` trailing zeros > 6 (3-bit rounded leading, 6-bit length, payload), `10` same rounded
//!   leading as before (write 64-lead bits), `11` new rounded leading. Leading zeros are rounded DOWN to {0,8,12,16,18,20,22,24}
//!   so 3 bits suffice. Constant series cost 2 bits per value (Gorilla: 1), noisy series cost less.
//! * CHIMP128: also considers the last 128 values: a hash on the low 14 bits finds a previous value whose XOR with the
//!   current one has > 13 trailing zeros (6 + log2 128); the 7-bit ring index is the price. Wins on periodic data.
//! * ELF-STYLE (simplified): sensor values are usually decimals like 21.3. If v has d decimal places, the low mantissa bits
//!   can be ERASED (zeroed) as long as formatting the erased value to d places and parsing it returns exactly v. The erased
//!   value XORs with long trailing-zero runs; the decoder restores v by `parse(format("{:.d}"))`. We search the largest erasable
//!   bit count by binary search and VERIFY it, so the scheme is lossless by construction (the real Elf derives it arithmetically and
//!   spends fewer header bits; here 1 flag bit + 4 bits for d).
//! * INTEGERS: delta (or delta-of-delta) + zigzag + simple8b: a 64-bit word = 4-bit selector + 60 payload bits holding 240..1
//!   values; here selectors 0/1 are runs of ZEROS (InfluxDB uses ones), values >= 2^60 fall back to raw 8-byte mode.
//! * TAGS: dictionary (distinct strings once) + RLE of dictionary indexes as (index, run) varint pairs.
//! TESTS: 3000 random series (regular, jittery, bursty, constant, random walk, decimals, counters, random bits, NaN/inf/-0.0/
//! subnormals, i64 extreme timestamps, unsorted) round-trip BIT-EXACT through all four value codecs; truncation is an error, not a
//! panic; out-of-order `append` is rejected. Then a bits-per-sample table vs the raw 128 bits.
//!
//! Read: Pelkonen et al., "Gorilla: A Fast, Scalable, In-Memory Time Series Database", VLDB 2015  https://www.vldb.org/pvldb/vol8/p1816-teller.pdf
//! Read: Liakos et al., "Chimp: Efficient Lossless Floating Point Compression for Time Series Databases", VLDB 2022  https://www.vldb.org/pvldb/vol15/p3058-liakos.pdf
//! Read: Li et al., "Elf: Erasing-based Lossless Floating-Point Compression", VLDB 2023 (cited by title; link not checked)
//! Read: Anh & Moffat, "Index compression using 64-bit words" (simple8b), Software: Practice & Experience 2010 (cited by title)
//!
//! TRY NEXT:
//!   - [S] In `GorillaXor::put` change the leading-zero cap from 31 to 15 (4-bit field). Predict the change in bits/sample for
//!     `Kind::RandomWalk`, then measure with `table`; which invariant in `get` must you also change?
//!   - [S] Shrink the first-delta cost: the 68-bit escape in `TsState::put` hits sample 2. Try a 14-bit header delta like the paper
//!     and keep `test_bit_io` bucket sizes honest. What breaks for i64 extreme timestamps?
//!   - [M] Add a `Codec::Delta2Int` for series whose values are integers (counters): zigzag + simple8b on `encode_ints`. Predict whether it
//!     beats Gorilla on `Kind::Counter`, measure, and explain where Gorilla's XOR wastes bits on integer-valued floats.
//!   - [M] Failure mode: flip one random bit in a chunk and decode. Does `decode_chunk` panic, return garbage, or error? Add a CRC32 in the
//!     header and make corruption always detectable (see the `encodings_codecs` recipe for checksums).
//!   - [A] PROJECT: use `Chunk` as the block format of the `tsm_time_series_engine` recipe (swap its simple encoding), then compare
//!     on-disk bytes per sample at 1k, 100k and 1M samples per series.

#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in this order: bits (the shared MSB-first bit stream), timestamps (delta-of-delta), values (the
// four float codecs), chunk (header + one interleaved stream), then the two integer and string columns: ints
// (simple8b) and tags (dictionary + RLE). Each one uses only the modules before it. The workloads are in corpus/.
mod bits; // BitWriter and BitReader, most significant bit first
mod chunk; // the GRL1 chunk: append policy, encode, decode, per-stream bit counts
mod ints; // zigzag, simple8b, delta and delta-of-delta integer columns
mod tags; // varints, dictionary + run-length tag columns
mod timestamps; // delta-of-delta with four prefix-coded buckets
mod values; // Gorilla XOR, Chimp, Chimp128 and the Elf-style eraser

mod corpus; // the seeded generator and eleven kinds of series

pub mod checks;
