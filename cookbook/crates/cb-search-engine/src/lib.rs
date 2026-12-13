//! CAPSTONE 07 (search): a mini full-text search engine: positional postings, BM25, boolean/phrase/wildcard queries, segments
//! LEVEL: capstone
//! Use in: site/log/code search, embedded search in CLIs and services, learning how Lucene/tantivy work.   Run: cargo run --release -p cb-search-engine
//!
//! WHAT: documents are tokenised and written into immutable SEGMENTS. Each segment holds (1) an inverted index whose
//! positional postings are delta + varint compressed byte strings, (2) a trigram index over the raw lowercase text for
//! substring and `*wildcard*` queries, and (3) per-document lengths. An `Index` is a list of segments plus global
//! statistics, so BM25 gives the same answer however documents are split across segments.
//! LIMITS: everything is in memory; nothing is deleted or updated; `merge_all` is called by hand and folds every
//! segment into one, re-encoding shared terms once per segment (there is no background merge or merge policy). Every
//! query decodes its posting lists and builds whole doc sets. Doc ids and positions are `u32`. Text is not Unicode
//! normalised, so a decomposed "é" is not the same as a composed one. `AND`, `OR` and `NOT` are keywords only in capitals.
//! A wildcard word matches anywhere in the raw text (across word boundaries), so `cast*` also finds "broadcast"; it
//! adds nothing to a score. A query may hold at most 256 tokens, which bounds the recursion of parse, eval and drop.
//! WHY: delta coding turns large, increasing ids into small numbers, and varints store small numbers in one byte, so
//! postings shrink several-fold versus `Vec<u32>`. Immutable segments make incremental indexing cheap (build a new
//! small segment, never rewrite old ones); a MERGE folds segments together so a query visits fewer of them.
//! HOW: a boolean query string is parsed (`NOT` > `AND` > `OR`, parentheses, "quoted phrases", `*wildcards*`) into an
//! `Expr`; evaluation yields a sorted doc set (phrases check consecutive positions, wildcards use trigram
//! filter-then-verify); matches are scored with BM25 over the terms under an even number of NOTs, and the best k are
//! kept in a min-heap.
//! COMMON USES: product/site search (Lucene, Elasticsearch, tantivy), log search with substring filters (trigram
//! indexes as in Google Code Search), IDE "find in files", email/notes apps, autocomplete backends; patterns:
//! inverted index, posting compression, LSM-style immutable segments + merge, filter-then-verify, top-k heap.
//! Read: https://github.com/quickwit-oss/tantivy, https://swtch.com/~rsc/regexp/regexp4.html, https://en.wikipedia.org/wiki/Okapi_BM25

// Read the modules in the order a document travels: text is tokenised, its postings are encoded, a segment stores
// them; then a query is parsed, evaluated over the index and ranked. The checks are in checks/.
pub mod checks;
mod codec; // varint + delta coding of positional postings
mod index; // segments + global statistics: evaluation and BM25
mod query; // the lexer and the recursive-descent parser
mod rank; // BM25 settings, the ranked hit and the top-k heap
mod segment; // one immutable segment: postings, trigrams, lengths
mod text; // tokenizer, case folding, wildcard helpers

pub use index::Index;
pub use query::{MAX_TOKENS, QueryError};
pub use rank::{Bm25, Ranked};
