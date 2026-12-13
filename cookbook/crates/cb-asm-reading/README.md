# cb-asm-reading

The same fourteen small Rust functions compiled for four targets, so you can read x86-64 and AArch64 assembly side by side and
see which differences are real. The targets are Linux x86-64 (System V), Windows x86-64, Linux AArch64 and Apple silicon.

Emitting assembly needs no linker and no way to run the result, so a plain x86-64 Linux machine can produce the assembly for all
four. It cannot run three of them. Everything below is about what the compiler wrote, not about how fast it ran.

## Run it

From the `cookbook/` folder, after `rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc aarch64-unknown-linux-gnu`:

```sh
cargo run --release -p cb-asm-reading               # every function, every target
cargo run --release -p cb-asm-reading k_cas k_popcount
cargo test --release -p cb-asm-reading              # 12 checks; a missing target skips its checks with a message
```

## What the run shows

- **Calling conventions.** `a + b` reads `rdi, rsi` on System V, `rcx, rdx` on Windows, and `x0, x1` on AArch64. Windows also
  reserves 40 bytes of shadow space before any call.
- **Addressing.** x86 folds a scaled index into the load (`(%rdi,%rdx,4)`). AArch64 does the same (`[x0, x2, lsl #2]`). The
  bounds check is `jae` on one and `b.hs` on the other, the same test under two names.
- **Selects.** `max` is `cmov` on x86 and `csel` on AArch64, with no branch on either.
- **128-bit multiply.** One `mulq` on x86. Two instructions on AArch64, `mul` for the low half and `umulh` for the high half.
- **Population count.** Baseline x86-64 has no `popcnt`, so the compiler writes about 20 instructions. With `x86-64-v2` it is
  one. AArch64 has no scalar `popcnt`, and uses `cnt` and `addv` on a vector register.
- **Division by a constant** is a multiply and a shift on every target.
- **Memory orderings.** An acquire load and a release store are plain `mov` on x86. On AArch64 they are `ldar` and `stlr`
  (`ldapr` on Apple). Only a sequentially consistent store costs an `xchg` on x86.
- **Atomic read-modify-write.** x86 uses `lock xadd` and `lock cmpxchg`. Baseline AArch64 Linux calls a library routine that
  picks an instruction at run time. Apple targets use `ldadd` and `casal` directly, as does `+lse`. With
  `-outline-atomics` the compiler writes the load-exclusive loop (`ldaxr`, `stlxr`, `cbnz`).

`handwritten.rs` has two `asm!` functions, a population count and a 128-bit add, one version per instruction set, each checked
against the portable result.

## What was not run

Nothing was run on Windows or on ARM. The assembly for those targets was generated here and the code was compile-checked for
them (`cargo check --target ...`). The M4 Mac and Windows checks are listed in `docs/cookbook/RUST_PERF_CHECKLIST.md`.
