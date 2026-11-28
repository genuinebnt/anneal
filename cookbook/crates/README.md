# Multi-crate recipes

Some Rust concepts cannot live in a single example file: procedural macros (`proc-macro = true`), `build.rs` scripts, cargo features and
workspaces, `#![no_std]`, and C-ABI libraries (`cdylib`). Each directory here is a workspace member with its own `Cargo.toml`, a
`description`, a `README.md` explaining the concept, and tests that verify it (`cargo test -p <crate>`; `./check.sh` runs them all).

Some crates here are examples that grew too long for one file and were split into modules
(`cb-toy-language-interpreter`). Their `Cargo.toml` has a `[package.metadata.cookbook]` table naming the example and its
chapter (read by `split_meta.py`, the one reader all the tools share), so the indexes, the learning paths and the
Cookbook page keep listing them under the old name. Their
`src/lib.rs` keeps the example's header, `cargo run -p <crate>` runs the demo the file used to run, and `./check.sh`
runs both their tests and their binary. `./study.sh <old name>` gives you a scratch copy of the crate.
