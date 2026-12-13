# cb-security-pitfalls-secure-coding

Sixteen security bugs, each as a pair: a `vuln_*` function with the bug, and a fixed version. A check runs a real
attack against both. The attack must work on the broken one, fail on the fixed one, and ordinary input must still
work. A fix that refuses everything proves nothing.

This was once a single 1,300-line example file. It is now a crate with one module for each group of pitfalls, so you
can read one at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header:
the common root of these bugs, what Rust does and does not stop, and the limits of the demos.

Everything runs in the process or in a private temporary folder. Nothing touches the network, and the only command an
attack runs is `echo`. The file, shell and `/dev/urandom` parts need a Unix system.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-security-pitfalls-secure-coding   # run every pair and print one line for each
cargo test --release -p cb-security-pitfalls-secure-coding  # the same checks, one test each, plus unit tests
```

The report is the same on every run.

## Reading order

Read the pitfalls in the order of the report. The number in front of each is its place there.

| File | Pitfalls |
|---|---|
| `src/injection.rs` | 1 SQL injection, 4 shell and argument injection, 5 XSS in four output contexts, 14 log injection. |
| `src/files.rs` | 2 path traversal (four fixes that fail, one that holds), 3 TOCTOU on files. |
| `src/urls.rs` | 6 SSRF and DNS rebinding, 7 open redirects. |
| `src/redos.rs` | 8 ReDoS: a backtracking matcher against a Thompson NFA. |
| `src/limits.rs` | 9 integer wrap and truncation, 10 allocation, expansion and depth limits, 11 a reused buffer. |
| `src/secrets.rs` | 12 a timing side channel, 13 predictable tokens. |
| `src/requests.rs` | 15 mass assignment, 16 CSRF. |
| `src/rng.rs` | The seeded generator the checks use to make thousands of inputs. |
| `src/tempdir.rs` | The private scratch folder (mode 0o700) the file and command checks work in. |

The attacks have their own folder, one file per module above.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | `PAIRS`: every check with the name the report prints. |
| `src/checks/injection.rs` | The attacks on `injection.rs`, and property tests of the three encoders. |
| `src/checks/files.rs` | Five ways out of a base folder, and a file swapped between check and write. |
| `src/checks/urls.rs` | Internal addresses spelled nine ways, DNS rebinding, redirects that leave the site. |
| `src/checks/redos.rs` | `(a*)*!` on a run of `a`s, after 4000 random patterns where both matchers agree. |
| `src/checks/limits.rs` | Sizes that wrap, lengths that lie, a decompression bomb, deep nesting, an over-read. |
| `src/checks/secrets.rs` | Recovering a secret from the work a compare does, predicting the next token. |
| `src/checks/requests.rs` | An `is_admin` the form never offered, and a transfer posted from another site. |
| `tests/checks.rs` | One test for each pair. |
| `src/main.rs` | The report binary. |

Unit tests sit at the bottom of the module they test. They check what the fixes promise for ordinary input.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its report. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

It also helps when you study. `./study.sh security_pitfalls_secure_coding --blank` empties the function bodies in the
pitfall modules, the broken ones and the fixed ones, and keeps the checks, `rng.rs` and `tempdir.rs`. Write them
again. The checks tell you when each attack works where it should and fails where it should.

## What is public

Only `checks`: the sixteen check functions and `PAIRS`. The broken and fixed functions are `pub(crate)`. They are
demonstrations, not a library to call, and the `vuln_*` ones must never be copied.

## Dependencies

rusqlite (with its bundled SQLite) runs the SQL injection, serde and serde_json parse the request bodies of the mass
assignment pair, and libc gives the `O_NOFOLLOW` flag. The versions and features are the cookbook workspace's own.
