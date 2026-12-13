//! The checks, in the order the demo runs them. The first three need no network. The others run against servers on
//! this machine, with a fake resolver, so no real host is contacted. Each check panics on its first failed assert.
//! `cargo test` runs them (`tests/checks.rs`), and the binary runs them in order.

mod addresses; // the address text, random hostile text, and the public-address rule against a table
mod fakes; // a scripted resolver and small servers that answer with fixed bytes
mod hops; // redirects, then the limits on status, encoding, bytes and time
mod pinning; // lookups, the pinned client, and a name that changes between check and use
mod proxy; // a proxy set in the environment must not get the request

pub use addresses::{address_text_checks, public_address_checks, random_address_checks};
pub use hops::{limit_checks, redirect_checks};
pub use pinning::{lookup_checks, pinning_checks, rebinding_checks};
pub use proxy::{proxy_checks, proxy_child};
