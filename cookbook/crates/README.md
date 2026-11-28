# Multi-crate recipes

Some Rust concepts cannot live in a single example file: procedural macros (`proc-macro = true`), `build.rs` scripts, cargo features and
workspaces, `#![no_std]`, and C-ABI libraries (`cdylib`). Each directory here is a workspace member with its own `Cargo.toml`, a
`description`, a `README.md` explaining the concept, and tests that verify it (`cargo test -p <crate>`; `./check.sh` runs them all).

Some crates here are examples that grew too long for one file and were split into modules. Their `Cargo.toml` has a
`[package.metadata.cookbook]` table naming the example and its chapter (read by `split_meta.py`, the one reader all the
tools share), so the indexes, the learning paths and the Cookbook page keep listing them under the old name. Their
`src/lib.rs` keeps the example's header, `cargo run -p <crate>` runs the demo the file used to run, and `./check.sh`
runs both their tests and their binary. `./study.sh <old name>` gives you a scratch copy of the crate.

| Crate | Split from | What it is |
|---|---|---|
| [cb-toy-language-interpreter](cb-toy-language-interpreter/) | `capstones/toy_language_interpreter.rs` | A Lox-style scripting language: scanner, Pratt/recursive-descent parser, resolver, tree-walk interpreter AND a bytecode VM, differentially tested (std only). |
| [cb-mini-redis](cb-mini-redis/) | `capstones/mini_redis.rs` | A mini Redis: RESP2 over TCP, five data types, expiry, pub/sub, transactions, AOF + snapshots, checked against a reference model. |
| [cb-mini-async-runtime](cb-mini-async-runtime/) | `capstones/mini_async_runtime.rs` | A miniature tokio: tasks, a work-stealing scheduler, a timer driver, sync primitives and a mio reactor, checked against tokio. |
| [cb-mini-http-server-thread-pool](cb-mini-http-server-thread-pool/) | `capstones/mini_http_server_thread_pool.rs` | A multithreaded HTTP/1.1 server from scratch on std::net: thread pool, bounded queue, keep-alive, pipelining, router, static files, metrics, compared with tokio. |
| [cb-toy-filesystem](cb-toy-filesystem/) | `capstones/toy_filesystem.rs` | A toy UNIX filesystem on a block device: inodes, indirect blocks, directories, a write-ahead journal, fsck and a buffer cache, checked against a model and at every crash point (std only). |
| [cb-query-optimizer](cb-query-optimizer/) | `capstones/query_optimizer.rs` | A cost-based query optimizer in miniature: statistics, cardinality estimates, rewrite rules, physical costing, Selinger join ordering and Volcano execution, checked against brute force and naive plans (std only). |
| [cb-typeahead-service](cb-typeahead-service/) | `capstones/typeahead_service.rs` | A type-ahead service (axum): prefix trie with cached top-K, trigram index for infix and typo matches, one ranked merge, an LRU with targeted invalidation, and live updates, checked against a brute-force oracle. |
| [cb-event-sourced-ledger](cb-event-sourced-ledger/) | `capstones/event_sourced_ledger.rs` | An event-sourced bank ledger: pure decide/evolve, optimistic concurrency, a crash-safe file store, snapshots, upcasting, CQRS read models, a transfer reactor and an outbox, checked by a seeded simulation. |
| [cb-ray-tracer](cb-ray-tracer/) | `capstones/ray_tracer.rs` | A Whitted + path-tracing ray tracer with a flattened BVH, glass, soft shadows, depth of field and PNG output, checked by BVH == brute force, thread independence, a white furnace and convergence (std only). |
| [cb-tiny-sql-engine](cb-tiny-sql-engine/) | `capstones/tiny_sql_engine.rs` | A tiny in-memory SQL engine: lexer, Pratt parser, binder with static types and three-valued logic, a planner and volcano operators, checked against a brute-force oracle. |
| [cb-job-service-axum](cb-job-service-axum/) | `capstones/job_service_axum.rs` | An in-process image-resize job service on axum: idempotency keys, cursor pagination, workers with a semaphore, panic isolation, cancellation, SSE replay and graceful shutdown. |
| [cb-binary-trees-in-rust](cb-binary-trees-in-rust/) | `interview/binary_trees_in_rust.rs` | Binary-tree interview questions in Rust: traversals, BSTs, serialisation, Rc<RefCell> and Weak parents, each checked against an oracle (std only). |
