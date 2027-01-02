# Our own security challenges

**Spoilers.** This folder holds the sources, the answers and the tests. What the player gets is in `content/security/challenges/<step id>/` (page, hints, walkthrough) and `content/security/files/<step id>/` (zips). Never link here from the site.

Before building a challenge, look for an existing one that teaches the same thing. [SEARCHES.md](SEARCHES.md) records what was looked for and what was found. Only build what is missing.

## Build and test

```text
sudo apt install gcc gdb gcc-13-multilib gcc-aarch64-linux-gnu qemu-user gcc-mingw-w64 wine wine32:i386 \
    g++-aarch64-linux-gnu g++-mingw-w64 lld-18 gdb-multiarch
rustup toolchain install 1.101.0 --profile minimal \
    -t x86_64-pc-windows-gnu -t aarch64-unknown-linux-gnu
python3 -m venv .venv && .venv/bin/pip install ziglang==0.17.1 unicorn lief capstone cryptography
.venv/bin/python build.py boss1
.venv/bin/python boss1/test.py
```

Install the ARM64 compiler without the `gcc-multilib` package: the two can't be installed together, and `gcc-13-multilib` is enough.

`build.py` fills the constants in the C source from `gen.py`, compiles for every system in its `TARGETS`, strips, packs and writes the page. The same source gives the same zips. C++ for the Mac is compiled with zig and linked with LLVM's linker, because zig's own linker writes a damaged symbol table for it.

## What each test run proves

| Build | How it is tested |
| --- | --- |
| Linux x64 and x86 | Runs directly |
| Linux ARM64 | Runs under QEMU |
| Windows x64 and x86 | Runs under Wine, not on Windows |
| Mac ARM64 and x64 | `emulate_macho.py` runs the program's own code with stand-ins for the C library. Nothing here has been run on a Mac. `check_signature.py` checks the signature Apple silicon needs |

## Files per challenge

- `*.c`, `*.cpp`, `*.rs`: source, with `@NAME@` where a constant goes.
- `gen.py`: `constants()` returns those constants, and `code()` an answer that has to be worked out.
- `give/`: extra files for the player, such as an answer checker. Constants are filled in there too.
- `build.toml`: builds, flags, how each system was tested, and the answers.
- `page.toml`: how to run it, and exactly three hints.
- `walkthrough.md`: copied to the site as it is.
- `solve.py`, `test.py`: solve it from the built file, and check every build.

Look at the compiled result before you ship it. Clang unrolled the first version of the badge check in `boss1` into eight plain comparisons, which printed the answer in the disassembly.
