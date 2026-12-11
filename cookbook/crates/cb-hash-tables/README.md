# cb-hash-tables

Hash functions and hash tables, measured. Three modules.

- `hashers`: Fx, a multiply-fold hash, FNV-1a and SipHash-1-3. Judged on speed, on avalanche (does flipping one input bit flip half the
  output bits?) and on how keys with a pattern spread over buckets chosen by the low bits.
- `swiss`: a Swiss table written the way `hashbrown` is: a control byte per slot, a tag of seven hash bits, probing a group at a time,
  triangular probing, tombstones, 7/8 load. The group is 16 bytes with SSE2 on x86-64, or 8 bytes in a `u64` on any machine, behind one trait.
- `linear`: the baseline, linear probing over the keys themselves.

Every table is fuzzed against `std::collections::HashMap`: random inserts, lookups and removals, checked after every step. The fuzz
runs again with a hash that gives only three distinct values, so every probe is long.

## Run it

```sh
cargo run --release -p cb-hash-tables     # six tables, about 45 seconds
cargo test --release -p cb-hash-tables    # 18 checks, about 1 second
```

## What the run shows

One x86-64 cloud VM. Nothing was run on AArch64, where the SWAR group is the only one in use.

| Question | Result |
|---|---|
| Hash 8 bytes: Fx, Fold, FNV, SipHash | 5.0, 6.4, 2.9, 8.8 ns |
| Hash 1 KiB | 237, 241, 1,024, 363 ns: FNV is 4x slower than the rest |
| Avalanche, mean fraction of output bits flipped | Fx 0.28, FNV 0.40, Fold 0.50, SipHash 0.50 |
| Fullest of 1,024 buckets for 100,000 keys `i * 4096` | Fx 100,000 (all of them), FNV 102, Fold 133, SipHash 131 |
| HashDoS, `i << 32` keys into a `HashMap`, 2,000 to 16,000 keys | Fx 0.41 to 20 ms (quadratic), Fold 0.04 to 0.41, SipHash 0.06 to 0.57 |
| Lookup miss at 86% load, 4,096 slots | linear 22 ns, 18 slots visited; Swiss SWAR 14 ns, 2.2 groups |
| Lookup miss at 86% load, 1,048,576 slots | linear 52 ns, 26 slots; Swiss SWAR 20 ns, 2.4 groups |
| Lookup hit at 50% load, 1,048,576 slots | linear 12 ns, Swiss 11 to 14: no gain on a hit at low load |
| 1,000,000 inserts, then lookups | std with Fx 44 to 49 and 10 to 13 ns; ours (SWAR) 55 to 63 and 19 to 30 |
| SSE2 against SWAR | equal on lookups, slower on inserts (70 to 97 against 55 to 63 ns), cause not found |
| 2,000,000 replacements at 15% load | tombstones settle near 19,500, as many as there are live keys |

## Mistakes the first versions made

- The first `remove` always wrote a tombstone. `hashbrown` writes `EMPTY` when no probe can have passed through the slot. The rule is in
  the code now, and a test and a mutation check pin it: always-`EMPTY` breaks five tests, always-tombstone breaks the sparse-table test.
- A first guess that SSE2 would beat SWAR was wrong. Lookups tie, and inserts lose. A one-multiply hash instead of `mix64` cut 2 to 8 ns
  from our lookup, which explains part of the gap to `std` and not all of it.
- A table of lookups run once showed `std` at 12 ns and ours at 12 ns: a lucky run. Section 5 now runs three interleaved rounds and prints the range.

## What was not run

- No comparison with `hashbrown` itself or with `ahash` and `foldhash` as crates; `std` stands in for `hashbrown`.
- Keys and values are `u64`. Strings, `Borrow` and non-`Copy` values are not covered.
- No `SipHash` of a randomly keyed `RandomState` for the HashDoS table's timing apart from `std`'s own.
- The 2x gap to `std` on 1,000,000 lookups is not explained. Candidates: bounds checks, `mix64`, no prefetch, the layout of keys and values together.
- AArch64: `Swar` is the only group; NEON would give a 16-byte group, as `hashbrown` has.
