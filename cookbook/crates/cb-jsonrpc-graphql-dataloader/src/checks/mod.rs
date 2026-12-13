//! The checks, in the order the demo runs them: four sections over one loopback server ([`World`]), each printing its
//! transcript. Each check panics on its first failed assert. `cargo test` runs them (`tests/checks.rs`), and the
//! binary runs them in order.

mod dataloader; // 3: N+1 counted, the DataLoader fix, the per-request cache
mod graphql; // 2: the parser, exact-shape results, errors
mod rest; // 4: REST against GraphQL on the same question
mod rpc; // 1: the examples from the JSON-RPC specification
mod world; // the data, the server, the client and a GraphQL helper

pub use dataloader::n_plus_one;
pub use graphql::graphql_queries;
pub use rest::rest_vs_graphql;
pub use rpc::json_rpc;
pub use world::World;
