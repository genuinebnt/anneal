//! RECIPE 1211 (web): control what a program may fetch.
//! LEVEL: intermediate
//! Use in: any program that fetches an address it did not write.   Run: cargo run --release -p cb-fetch-policy
//! COMMON USES: link previews, webhooks, import-from-address features, link checkers, collectors.
//!
//! Strict address checks, a list of allowed origins, a check of every address a name resolves to, a connection
//! pinned to the checked addresses, redirects followed by hand, and limits on bytes and total time.
//!
//! **LIMITS**: this is one layer, not a sandbox. It does not replace network rules (a firewall or an egress proxy that
//! you control). `is_public` is a list that can go out of date, and it cannot know that a public address belongs to
//! your own service. There is no TLS in this build, so nothing here tests `https` on the wire.
//! Every test uses local servers and a fake resolver. No real host is contacted.
//! Read: https://cheatsheetseries.owasp.org/cheatsheets/Server_Side_Request_Forgery_Prevention_Cheat_Sheet.html

// Read the modules in the order a fetch uses them: the policy and the text check, then the addresses behind the
// name, then the fetch itself (a pinned client, redirects by hand, the byte count and one deadline). The checks come
// last, with the fake resolver and the fake servers they run on.
mod addresses; // step 2: every address behind a name, and which addresses count as public
mod fetch; // steps 3 to 5: a pinned client, redirects by hand, a byte limit and one deadline
mod policy; // step 1: the allowed origins and the strict check of the address text

pub mod checks;
