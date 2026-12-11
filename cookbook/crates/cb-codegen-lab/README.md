# cb-codegen-lab

Five questions about what the compiler does with your code, each answered twice: by reading the assembly and by measuring
the time. The functions live in files under `snippets/` that are compiled into this crate (for timing and for tests against a
plain reference) and also compiled alone with `rustc --emit asm` (for the assembly), so the assembly described is the code that
ran. The instruments come from `cb-perf-measure`; read that crate first.

The main result is that most of the folklore is smaller than it sounds. A bounds check cost almost nothing where it was
measured. An inline hint changed a serial loop by 12%. LTO and profile-guided optimization changed nothing on the project here.
The big effects were elsewhere: grouping data by kind (5x), a single concrete type that lets the compiler vectorize (7x), and one
`target-cpu` flag on a loop that could use it (1.9x).

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-codegen-lab     # five tables, about a minute (it builds small projects)
cargo test --release -p cb-codegen-lab    # 17 checks, about 8 seconds
```

Assembly tests describe the toolchain this crate was built with, on x86-64. They may need new thresholds on another compiler or
on AArch64. Timing tests assert a direction with a wide margin.

## What the run shows

All numbers come from one 4-core x86-64 cloud VM with AVX2 and AVX-512. Nothing here was run on a Mac or on Windows.

**Bounds checks**, 16,384 elements in cache, ns per element:

| Function | ns/element | Check call in the assembly | Vectorized |
|---|---|---|---|
| `bce_indexed`: `v[i]` for `i < n`, `n` unrelated | 0.043 | yes, hoisted before the loop | yes |
| `bce_prefix`: slice first, then index | 0.050 | no (one slice check) | yes |
| `bce_iter`: iterator | 0.045 | no (one slice check) | yes |
| `bce_chunks`: `chunks_exact(4)` | 0.044 | no | yes |
| `bce_gather_checked`: `v[idx[i]]` | 0.278 | yes, per element | no |
| `bce_gather_unchecked`: `get_unchecked` | 0.264 | no | no |
| `bce_gather_clamped`: `min(last)` before indexing | 0.400 | yes | no |

All four sequential loops cost the same. Removing the check from the gather saved 5%, which is inside the noise. Clamping did not
convince the compiler the index was in range, and the extra instruction made it slower.

**Inlining**, 10,000 elements:

| Hint | ns/element | Instructions | Calls in the loop |
|---|---|---|---|
| `#[inline(never)]` | 0.877 | 22 | 1 |
| `#[inline(always)]` | 0.783 | 61 | 0 |
| no hint | 0.792 | 61 | 0 |

The loop is a serial hash, so each step waits for the last, and the call overhead hides inside that wait. A function marked
`#[cold]` for its error path shrank the hot function from 26 to 8 instructions.

**Dispatch**, 1,000,000 shapes, ns per shape:

| Layout | ns/shape |
|---|---|
| generic over one type (vectorized) | 0.37 |
| `enum`, kinds grouped | 0.97 |
| `dyn`, one concrete type | 2.78 |
| `dyn`, kinds grouped | 2.77 |
| `enum`, kinds in random order | 5.13 |
| `dyn`, kinds in random order | 6.24 |

The order of the data matters more than the mechanism. Random kinds make the CPU mispredict which arm or which method comes next.

**Monomorphization**, instructions:

| Form | Functions | Total |
|---|---|---|
| generic with a big body, six types | 4 (LLVM merged two pairs) | 352 |
| inner-function trick | 6 | 454 |
| inner-function trick with `#[inline(never)]` | 5 + one shared body of 86 | 47 + 86 |

The trick alone made the code **larger**: LLVM inlined the nested function back into each wrapper and kept the shared copy.
The attribute is what makes the sharing certain.

**Builds**, a two-crate project, each row a real `cargo build`:

| Build | Build time | `mix` | `dot` | `classify` |
|---|---|---|---|---|
| `lto = false` | 0.3 s | 15.95 ms | 5.53 ms | 9.34 ms |
| thin LTO | 2.3 s | 16.50 ms | 5.57 ms | 9.35 ms |
| fat LTO | 2.8 s | 16.80 ms | 5.81 ms | 10.91 ms |
| `target-cpu = x86-64` | 0.2 s | 16.83 ms | 5.75 ms | 9.80 ms |
| `target-cpu = x86-64-v3` | 0.2 s | 17.15 ms | **2.98 ms** | 9.79 ms |
| profile-guided | 0.3 s | 17.08 ms | 5.89 ms | 9.99 ms |

LTO and PGO bought nothing here, and fat LTO's `classify` is probably noise. `target-cpu` halved the one loop that is
pure arithmetic over data in cache. A first version of that test used 32 MB arrays and showed no gain at all: the loop was
waiting for memory, not for instructions.

## Reading order

| File | What it holds |
|---|---|
| `snippets/bce.rs` | Seven ways to read a slice. |
| `snippets/inline.rs` | One helper with three inline hints, and a cold error path. |
| `snippets/dispatch.rs` | Generic, trait object and enum over the same shapes. |
| `snippets/mono.rs` | A generic function with a big body, and the inner-function trick with and without `inline(never)`. |
| `src/bce.rs`, `inline.rs`, `dispatch.rs`, `mono.rs` | The tests: each variant against a reference, and the assembly facts. |
| `src/builds.rs` | The two-crate project, LTO, `target-cpu` and the four-step PGO flow. |
| `src/main.rs` | The five tables. |

## Footguns this crate was built to show

- `#[inline]` on a `#[no_mangle]` function is ignored. The first version of the inline test measured nothing for this reason.
- LLVM merges functions with identical machine code, so two symbols can become one and a label search finds nothing.
- A bounds check in the assembly is not a bounds check in the loop.
- A benchmark that waits for memory does not show an instruction-level improvement. Check what the loop is bound by.
- `llvm-profdata` must match the LLVM inside `rustc`. A mismatch fails with "raw profile version mismatch". `rustup component
  add llvm-tools` installs the matching one.
