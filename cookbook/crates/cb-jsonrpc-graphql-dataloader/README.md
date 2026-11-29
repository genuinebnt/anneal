# cb-jsonrpc-graphql-dataloader

Three API styles over one small library of five authors and ten books, all behind a real axum server. JSON-RPC 2.0
replays the examples from its specification. A hand-written GraphQL parser and executor returns exactly the shape a
query asks for. The N+1 problem is counted in backend calls, and a per-request DataLoader brings 1 + 5 calls down
to 2. REST answers the same question for comparison.

This was once a single 1,250-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what
each style does, how the loader batches, and why it must live for one request only.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-jsonrpc-graphql-dataloader   # run the four sections and print the wire transcripts
cargo test --release -p cb-jsonrpc-graphql-dataloader  # the same sections as tests, plus unit tests
```

The transcript is the same on every run.

## Reading order

Read the modules in the order of the header. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/jsonrpc.rs` | JSON-RPC 2.0: requests, notifications, batches and the five error codes. |
| `src/data.rs` | The authors and books, and a backend that counts and logs every call. |
| `src/loader.rs` | The DataLoader: gather the keys of sibling resolvers, one batched call, a cache. |
| `src/parser.rs` | The GraphQL lexer and recursive-descent parser. |
| `src/executor.rs` | Resolvers per type and field, concurrent list items, the `/graphql` handler. |
| `src/server.rs` | The routes, with two REST endpoints over the same data. |
| `src/transcript.rs` | A loopback server, and a `curl -v` style printer that can be silenced. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/world.rs` | The data, the server, the client, and a helper that posts one GraphQL query. |
| `src/checks/rpc.rs` | 1: the specification's examples, one by one and in batches. |
| `src/checks/graphql.rs` | 2: aliases, arguments, variables and defaults, and four kinds of error. |
| `src/checks/dataloader.rs` | 3: N+1 counted at two and three levels, the batched statement, the per-request cache. |
| `src/checks/rest.rs` | 4: REST against GraphQL: requests and bytes for the same answer. |
| `tests/checks.rs` | The sections as tests, each on its own server. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its transcript. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The backend counts calls per request, so no section depends on another. The binary runs them all against one server,
as the single file did, and each test starts a server of its own.

`./study.sh jsonrpc_graphql_dataloader --blank` empties the bodies of the parts and keeps the checks and
`transcript.rs`, the plumbing they need.

## What is public

Only `checks`, with `World`, for the binary and the tests. The parser, the executor and the loader are
`pub(crate)`: they show the ideas, and a real service should use a maintained GraphQL library.

## Dependencies

axum serves, futures-util joins the list resolvers, reqwest is the client, serde_json holds every value, and tokio
runs it all. The versions match the cookbook workspace, with the features trimmed to what this crate uses.
