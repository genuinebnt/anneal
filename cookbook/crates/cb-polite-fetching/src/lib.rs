//! RECIPE 1212 (web): collect pages politely.
//! LEVEL: intermediate
//! Use in: any program that asks someone else's server for many pages.   Run: cargo run --release -p cb-polite-fetching
//! COMMON USES: link checkers, feed readers, documentation indexers, importers.
//!
//! A reader for `robots.txt` that follows the main rules of RFC 9309, one request at a time to each host with a gap
//! between them, waiting that respects `Retry-After`, a user agent that says who is asking, and a stop that stays
//! stopped when a host says no. When a site refuses you, the program stops. It does not try to get round the refusal.
//!
//! **LIMITS**: following `robots.txt` is not permission. A site's terms, the law and the owner's wishes still apply.
//! This keeps its state in one process, reads one of the three HTTP date forms, and cannot recognise a refusal that
//! arrives as an ordinary page with status 200. It does not read `Crawl-delay` or `Sitemap` lines.
//! Time is passed in, so the checks never sleep. The one network check uses a local server.
//! Read: https://www.rfc-editor.org/rfc/rfc9309.html

// Read the modules in the order a visit meets them: robots.txt before the first page, then the pace for each host,
// then the two headers a polite client handles. The checks come last.
mod headers; // Retry-After as a number of seconds or a date, and a User-Agent that says who is asking
mod pace; // one host at a time: a gap, backoff with jitter, Retry-After, and a stop that stays stopped
mod robots; // robots.txt: the groups that apply, the patterns, and what to assume from the answer

pub mod checks;
