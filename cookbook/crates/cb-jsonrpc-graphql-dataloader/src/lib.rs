//! RECIPE 309 (web): JSON-RPC 2.0, a mini GraphQL executor, and the DataLoader fix for N+1
//! LEVEL: advanced
//! Use in: choosing an API style (RPC vs query language vs REST).   Run: cargo run --release -p cb-jsonrpc-graphql-dataloader
//!
//! What: three API styles over the same in-memory library (5 authors, 10 books), all behind a real axum server:
//!  1. JSON-RPC 2.0 on `POST /rpc`: request/response objects, notifications (no response, HTTP 204), batches, and the
//!     error codes -32700 parse, -32600 invalid request, -32601 method not found, -32602 invalid params, -32603
//!     internal. The assertions replay the examples from the specification.
//!  2. A tiny GraphQL executor on `POST /graphql`: hand-written lexer + recursive-descent parser (operations,
//!     variables with defaults, nested selection sets, arguments, aliases, `__typename`), resolvers per type/field,
//!     and a result containing EXACTLY the requested shape. Errors come back as `{"errors":[..]}` with HTTP 200 (the
//!     historic GraphQL-over-HTTP convention).
//!  3. The N+1 problem: resolving `books` once per author hits the backend 1+N times. A per-request DATALOADER
//!     collects the keys requested "at the same time", issues ONE batched call, and caches results for the rest of
//!     the request: 1+5 backend calls become 2 (and 1+5+10 become 3). Batching here waits until the scheduler is quiescent
//!     (no new key arrived during a whole polling round), the same idea as the "next tick" of JS DataLoader.
//!     The loader MUST be per request: a global cache would leak data between users and go stale.
//!  And a comparison with REST on the same data: under-fetching (1 + N round trips) and over-fetching (whole objects).
//! COMMON USES: GraphQL gateways (GitHub, Shopify), BFFs for mobile clients, JSON-RPC in Ethereum nodes / LSP / MCP / editors,
//! any resolver-based API where list items trigger per-item lookups.
//! Read: https://www.jsonrpc.org/specification , https://graphql.org/learn/queries/ ,
//! https://developer.mozilla.org/en-US/docs/Web/HTTP
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order of the header: JSON-RPC first, then the shared data, the DataLoader, the GraphQL
// parser and its executor, and the routes (with REST for the comparison). The loopback server and the transcript
// printer come last, and the checks after them.
mod data; // five authors, ten books, and a backend that counts every call
mod executor; // GraphQL resolvers, with or without the loaders, and the /graphql handler
mod jsonrpc; // JSON-RPC 2.0: requests, notifications, batches, the five error codes
mod loader; // the per-request DataLoader: gather sibling keys, one batched call, a cache
mod parser; // the GraphQL lexer and recursive-descent parser
mod server; // the routes: /rpc, /graphql and two REST endpoints
mod transcript; // a real loopback server and a `curl -v` style printer

pub mod checks;
