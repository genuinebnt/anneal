//! The checks, in the order the demo runs them. First the parsers on their own, at their edges. Then seven sections
//! over one loopback server ([`World`]), each printing its transcript. Each check panics on its first failed
//! assert. `cargo test` runs them (`tests/checks.rs`), and the binary runs them in order.

mod cache; // 3: freshness and revalidation, counted in server hits
mod edges; // the hash, dates, tags and ranges at their edges, without a network
mod negotiation; // 4: Vary, content negotiation and gzip
mod preconditions; // 7: If-Match and If-None-Match against lost updates
mod ranges; // 5 and 6: byte ranges, and a download resumed after a broken connection
mod validators; // 1 and 2: ETag and date validators, Cache-Control parsed
mod world; // the server, its hit counters and the client

pub use cache::client_cache;
pub use edges::edge_cases;
pub use negotiation::negotiation;
pub use preconditions::preconditions;
pub use ranges::{ranges, resumable_download};
pub use validators::{cache_control, validators};
pub use world::World;
