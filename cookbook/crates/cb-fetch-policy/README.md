# cb-fetch-policy

How to fetch an address that someone else chose. The address text is checked strictly, and only listed origins
pass. Every address behind the name is checked, and the client connects only to those. Redirects are followed by
hand, each hop gets every check again, and the body and the total time are limited.

This was once a single 1,100-line example file. It is now a crate: three short modules for the policy, and a folder
of checks. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header, with what
this layer does not protect against.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-fetch-policy   # run every check and print one line for each
cargo test --release -p cb-fetch-policy  # the same checks as tests, plus unit tests
```

Nothing leaves your machine. The servers listen on `127.0.0.1` (and `::1` for the rebinding check), and the
resolver is a fake that gives scripted answers. A test rule lets `127.0.0.1` play a public address. Never use that
rule outside tests.

## Reading order

Read the modules in the order a fetch uses them. Each file uses only the files above it.

| File | Step |
|---|---|
| `src/policy.rs` | 1. The allowed origins, the reasons for a refusal, and the check of the address text. |
| `src/addresses.rs` | 2. Every address behind a name, and `is_public`, the rule real programs pass. |
| `src/fetch.rs` | 3 to 5. A pinned client, redirects by hand, the byte count and one deadline. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/fakes.rs` | A scripted resolver that counts its questions, and servers that answer with fixed bytes. |
| `src/checks/addresses.rs` | Hostile address text, random text read a second way, and the public rule against a table. |
| `src/checks/pinning.rs` | Lookups, the pinned client, and a name that changes between the check and the use. |
| `src/checks/hops.rs` | Redirects, then the limits on status, encoding, bytes and time. |
| `src/checks/proxy.rs` | A proxy in the environment, tried in a child process. |
| `tests/checks.rs` | The checks as tests, one each. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate. So the binary has to run the checks, and the tests have to run the
same ones. Both can only reach the library, so `src/checks/` lives there.

The proxy check starts a child process with `HTTP_PROXY` set, because the setting is read from the environment.
The child is the demo binary itself, started as `proxy-child <port>`. The binary passes its own path. The test passes the path
cargo gives it, built from the package's name, so a copy made by `./study.sh` finds its own binary too.

`./study.sh fetch_policy --blank` empties the bodies in the three policy modules and keeps the checks and their fakes.

## What is public

Only `checks`, for the binary and the tests. The policy itself is `pub(crate)`: it shows the layers, and one layer
is not a sandbox. `SystemLookup`, the lookup a real program would pass, is never used here, so it carries an
`#[expect(dead_code)]` with that reason.

## What changed in the split

The slow-server checks no longer time the run with a wall clock. `Refused::TooSlow` can only come from the one
deadline around the fetch, so the answer itself proves the deadline worked.

## Dependencies

reqwest is the client (no default features: no TLS, and no decoders), and tokio runs the servers, the lookups and the
child process. The versions match the cookbook workspace.
