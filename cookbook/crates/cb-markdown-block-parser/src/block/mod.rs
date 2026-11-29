//! Phase 1: the block structure. `line` recognises what a line could start; `parser` keeps the open blocks and feeds
//! each line through them.

mod line;
pub(crate) mod parser;
