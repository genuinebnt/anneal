# cb-layout-and-zero-copy

How data is laid out and how it is read without being copied. Six small modules, each with a plain reference to test against
and each measured by time and, where it matters, by exact allocation count:

- `layout`: the size, alignment and field offsets of `repr(Rust)`, `repr(C)`, `repr(packed)` and `repr(transparent)`, and
  which `Option<T>` cost nothing, all asserted with `size_of`, `align_of` and `offset_of!`.
- `soa`: array of structs against struct of arrays for a query that reads two of ten fields.
- `smallstr`: a string that lives inside its own 24 bytes when it has 22 or fewer.
- `records`: one line format parsed by an owning, a borrowing and a byte-level parser that accept and reject the same lines.
- `cast`: fixed-size binary records viewed in place as a slice of structs, with the size and alignment checks that make that sound.
- `utf8`: validation three ways, against a byte-at-a-time validator written straight from the RFC.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-layout-and-zero-copy     # six tables, about 15 seconds
cargo test --release -p cb-layout-and-zero-copy    # 29 checks, about 3 seconds
```

## What the run shows

One x86-64 cloud VM. Nothing was run on a Mac or on Windows. Where two runs differ, both are given.

| Question | Result |
|---|---|
| Four fields (u8, u64, u8, u32): default repr, written order, largest first, packed | 16, 24, 16 and 14 bytes |
| `Option<u32>`, `Option<NonZeroU32>`, `Option<&T>`, `Option<Box<T>>` | 8, 4, 8, 8 bytes: the last three cost nothing |
| Sum over 2 million orders: 48-byte structs against split arrays | 3.3 against 0.45 ns per order, 7x |
| The same at 4,096 orders (in the L1 cache) | 0.50 against 0.35 ns, 1.4x |
| 1,000,000 short ids: `String` against `SmallStr` | 45 to 61 against 15 ns each; 1 allocation against none |
| Parsing a line: owning, borrowing | 216 to 221 ns with 8 allocations; 76 to 78 ns with none |
| Same, from bytes with no UTF-8 check | 52 and 95 ns in two runs, so no reliable gain over borrowing |
| 1,000,000 binary records: cast in place, copy out | 0.6 to 0.7 against 1.8 ns per record |
| Validate 1 MiB of ASCII: byte loop, `from_utf8`, `is_ascii` first | 1.3, 29 to 46, 61 to 89 GB/s |
| Validate 1 MiB of randomly mixed multi-byte text | about 0.3 GB/s for all three |

## Mistakes the first versions made

- A sketch of `SmallStr` made the enum public, so any caller could build an `Inline` with a length past the buffer, and
  `as_str` would then read past it. The representation is now private, and the `SAFETY` comment names the reason.
- A timing of `SmallStr` reads came out twice as slow as `String` because the test matched twice per item. Calling
  `as_str` once gave the honest figure, within a nanosecond.
- `try_cast_slice` on an empty slice returned an alignment error, because an empty slice's pointer is dangling. It returns
  an empty result first.

## What was not run

No big-endian target: `cast.rs` refuses to compile there. No SIMD UTF-8 validator is written here; the standard library's
is the baseline and the `cb-simd-intrinsics` crate has an ASCII-prefix routine. Layout sizes on 32-bit and Windows targets
are not checked.
