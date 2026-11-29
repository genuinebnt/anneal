//! CAPSTONE 14 (search): a type-ahead service (axum): prefix trie + trigram typo index, merged ranking, LRU cache, live updates
//! LEVEL: capstone
//! Use in: search boxes, command palettes, address/product/user pickers: any "suggest as I type" backend.   Run: cargo run --release -p cb-typeahead-service
//!
//! WHAT: an HTTP service on loopback: `GET /suggest?q=&limit=`, `POST /events` (a suggestion was chosen), `POST /index`
//! (add terms), `GET /metrics`. Behind it, one `Engine` combines two indexes and a cache:
//!
//!   GET /suggest?q=rsut --> normalize --> LRU cache (key = normalized q + limit, valid only for the current generation)
//!                                            | miss
//!                       +--------------------+---------------------+
//!                       v                                          v
//!        prefix TRIE (per-node cached top-K,            TRIGRAM inverted index (padded char trigrams)
//!        decayed popularity)  -> O(|q|+K)               infix: intersect postings, verify `contains`
//!                       |                               typo : count shared trigrams >= need, verify edit distance
//!                       +--------------> final ranker <------------+   prefix first, then (distance, popularity,
//!                                  dedupe by term id, cut to limit      recency, text, id): a TOTAL order
//!   POST /events, /index --> writer mutex --> mutate index in place (RwLock) or copy-and-swap (Arc snapshot)
//!                            --> bump generation --> invalidate only the cache entries the change can affect
//!
//! WHY each piece:
//!  * trie with cached top-K: a query for "a" must not scan every word starting with "a"; each node already holds its
//!    K best term ids, so a lookup is a walk of |q| nodes plus a clone of <= 20 ids. Writes pay: an event re-sorts one
//!    small list per node on the term's path. Scores only ever grow (popularity += 2^(t/half_life), kept as its log2), so promoting one
//!    term never invalidates the order of the others (see autocomplete_engine for the decay trick).
//!  * trigrams: a trie cannot find "script" inside "javascript" or repair "rsut". Every term is indexed by its padded
//!    character trigrams. Candidates are found by counting shared trigrams (cheap, set arithmetic on posting lists),
//!    then VERIFIED with the real predicate (substring / Damerau-Levenshtein): filter-then-verify, no false positives.
//!    Matching policy (like pg_trgm's similarity threshold): a typo match needs >= max(2, grams(q) - 4*d) shared
//!    trigrams AND distance <= d, d = 1 for 3-5 chars, 2 beyond; queries under 3 chars match by prefix only.
//!    LIMIT: the shared-trigram floor is stricter than the distance. A half-typed word loses the end padding, so a
//!    short typo in the start of a long word can be missed ("rsut" does not find "rustacean", one swap away).
//!  * one ranker, one total order, so results are deterministic and testable against a brute-force oracle.
//!  * cache invalidation: a change to term t can only alter cached queries that t matches (prefix, infix or typo), so
//!    only those entries are dropped; hot unrelated prefixes keep their hits. The cache records which index
//!    generation its entries are valid for; a reader of any other generation neither takes from it nor adds to it.
//!  * RwLock vs copy-on-write snapshots: the engine can run on either; main() MEASURES both under reader/writer load
//!    and picks the better one. In-place RwLock updates cost O(path); a snapshot swap costs a full index clone per
//!    write but readers never wait. The clone grows with index size (hundreds of writes/s on 5000 terms is fine, millions of terms is not), so big indexes
//!    use in-place updates or persistent/segmented structures; snapshots win for rare bulk rebuilds.
//!  * limits: one request may carry 128 characters of text and 1000 terms. The index as a whole is not capped, there
//!    is no authentication or rate limit, handlers run the search on the async worker threads, and the `epoch` that
//!    a write returns is read after the write, so under concurrent writers it may belong to a later one.
//!  * request coalescing / debouncing (design note, not coded): clients should debounce keystrokes (~100-150 ms) and
//!    cancel in-flight requests when a newer one is sent (the response to "ru" is useless once "rus" is typed). The
//!    server can additionally coalesce identical concurrent misses ("single flight"): the first request computes,
//!    followers wait on the same future. The LRU already gives the same effect for the second request onwards.
//!  * Unicode: queries and terms are folded (lowercase, accents stripped via a small table, combining marks dropped,
//!    whitespace collapsed), so "CAFE", "Café" and "cafe\u{301}" are one key. Display text is kept as entered.
//!
//! COMMON USES: search-as-you-type in e-commerce, IDE/command palettes, address and contact pickers, "frecency" ranking
//! in shells and browsers (decayed popularity), spell-tolerant lookup (pg_trgm, Elasticsearch completion/fuzzy suggesters
//! are the same ideas); patterns: per-node top-K caching, filter-then-verify, LRU with targeted invalidation,
//! generation stamps against races, copy-on-write snapshots vs RwLock, latency histograms with percentiles.
//! Read: https://en.wikipedia.org/wiki/Trie https://swtch.com/~rsc/regexp/regexp4.html https://en.wikipedia.org/wiki/Levenshtein_distance https://docs.rs/axum/latest/axum/ https://en.wikipedia.org/wiki/Cache_replacement_policies

// Read the modules in the order a query meets them: text, terms, trie and index (the search), then lru, clock and
// engine (the cache, the time and the store around the index), then http (the service). The checks come last.
mod clock; // the injectable clock and the latency histogram
mod engine; // the store (RwLock or snapshot), the generation-stamped cache, the writer
mod http; // the axum routes, the request limits, a loopback server
mod index; // terms + trie + trigrams under one generation, the merged search, the oracle
mod lru; // the LRU cache with targeted invalidation
mod terms; // terms, decayed popularity, the total ranking order
mod text; // folding, edit distance, trigrams, the match rule
mod trie; // the prefix trie (top-K per node) and the trigram index

pub mod checks;

pub use clock::{Clock, ManualClock, SystemClock};
pub use engine::{Answer, Engine, StoreKind};
pub use http::{Http, router, serve};
pub use index::{Applied, Hit};
pub use terms::Op;
pub use text::{Kind, normalize};

/// Top-K cached per trie node; also the largest `limit` a query may ask for.
pub const K: usize = 20;

// What one request may carry. Without these, one long term builds one trie node per character, one long query makes
// every candidate an expensive edit-distance run, and a huge batch holds the cache lock while it is matched against
// every cached query.
/// Characters in one query or one term.
pub const MAX_TEXT_CHARS: usize = 128;
/// Terms in one `POST /index`.
pub const MAX_BATCH: usize = 1_000;
