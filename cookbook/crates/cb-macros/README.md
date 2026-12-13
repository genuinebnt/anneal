# cb-macros

Procedural macros built with syn 2, quote and proc-macro2: a derive, an attribute and a function-like macro. A proc-macro crate
cannot be used by its own tests, so the examples live in [`cb-macros-demo`](../cb-macros-demo/), which uses these macros and tests
their output. Run `cargo test -p cb-macros-demo`.
