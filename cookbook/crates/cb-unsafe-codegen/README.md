# cb-unsafe-codegen

What `unsafe` buys, and the code the compiler writes around it. Four modules and a folder of assembly.

- `unchecked`: five classic unsafe tweaks against the safe form, each pair returning the same answer, each with a ratio and a verdict.
- `niches`: which types cost nothing in an `Option`, a `NonZero` handle that halves a table, and `Pin` against a value that moves.
- `erasure`: type erasure written by hand (a data pointer and a table of function pointers) against `dyn`, an enum, and generics.
- `noalias`: the loops for timing, and `asm/noalias.rs`, which `tests/asm_noalias.rs` compiles for x86-64 and AArch64 to check what
  the `&mut` promise changed.
- `unsound` (feature, off by default): four examples of undefined behaviour for Miri.

## Run it

```sh
cargo run --release -p cb-unsafe-codegen     # five tables, about 45 seconds
cargo test --release -p cb-unsafe-codegen    # 24 checks, about 10 seconds
cargo +nightly miri test -p cb-unsafe-codegen                              # needs nightly and Miri
cargo +nightly miri test -p cb-unsafe-codegen --features unsound -- --ignored   # each should report an error
```

## What the run shows

One x86-64 cloud VM. Nothing was run on AArch64 (its assembly was generated and read), and nothing under Miri.

| Question | Result |
|---|---|
| `get_unchecked` in a gather, 4,096 and 8M entries | 0.25 against 0.26, and 5.3 to 5.5 against 5.6 to 5.7 ns: nothing |
| Fill 4M `u64`: `vec![0; n]` then write, `collect`, `set_len` | 1.57 to 1.58, 1.77 to 2.04, 1.60 to 1.64 ns: only `collect` is slower, by 10 to 24% |
| Divide by `NonZeroU32` against `u32` | 1.54 to 1.57 against 1.56 to 1.57 ns: nothing; the divide is the cost |
| `unwrap` against `unwrap_unchecked` in a sum | 0.35 against 0.12 ns, 2.8x; a safe `map_or(0)` is 0.23 to 0.24 |
| An indexed loop against `assert_unchecked`, and slicing first | 0.09 to 0.10 for all three: nothing |
| `Option<T>` sizes | free for `&T`, `Box`, `Rc`, `NonNull`, `NonZero*`, `bool`, `char`, `String`, `Vec`; not for `u32`, `u8` or `*const T` |
| Scan 32M optional ids: `Option<u32>` against `Option<NonZeroU32>` | 1.06 against 0.35 ns: 3x for half the memory |
| An unpinned value with a pointer to itself, moved | the pointer no longer names its own data; a `Pin<Box>` in a `Vec` that is swapped and grown keeps it |
| Sum of areas, 4,096 shapes: generic, enum sorted, `dyn` one type, `dyn` four types at random | 0.28, 0.6, 1.0, 5.4 to 5.7 ns |
| The same, 1M shapes | 0.33 to 0.47, 0.9 to 1.3, 1.7 to 2.2, 6.3 to 6.5 ns |
| Enum, four shapes at random | 5.7 to 5.8 (4,096) and 6.4 to 6.7 (1M): as slow as `dyn` |
| Hand-made `Erased` against `Box<dyn>` | equal in both sizes: 1.0 against 1.0 and 5.4 against 5.4 |
| `add_twice` with `&mut` and `&`, against raw pointers | 3 instructions and one load of `b`; 5 instructions and two loads |
| `axpy` over slices against raw pointers | 38 and 59 instructions; the pointer form has overlap checks; timing equal |

## Mistakes the first versions made

- The first `Naive` constructor set the self-pointer and then returned the value. The return is a move, so the pointer was stale
  before the caller had it. A test now asserts exactly that.
- A first run showed the hand-made `Erased` at 1.1 ns against `Box<dyn>` at 1.3 and 1.7 against 3.1 at a million shapes. It did not
  repeat: two further runs gave equal times. Both forms are one indirect call.
- `unwrap_unchecked` looked like a large win. It is one, but a safe `map_or(0)` captures half of it, and a plain `Vec<u32>`
  would need no check at all. The lesson reports the ladder and not just the top.

## What was not run

- Miri. The toolchain here is stable and has no `miri`. The `unsound` examples say what each should report, from the documentation, and
  have not been observed.
- AArch64 and Windows runs. The assembly for the `noalias` pairs was generated for AArch64 and checked, not executed.
- `Pin` with `async` and self-referential futures; only the plain self-pointer struct.
- Variance is shown by a doc test that compiles and one that must not.
