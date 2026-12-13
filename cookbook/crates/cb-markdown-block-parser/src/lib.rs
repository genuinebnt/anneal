//! RECIPE 803 (parsing): a CommonMark-subset parser that produces the BLOCK model of a block editor: two-phase parsing, delimiter-run emphasis, printer, HTML and flat blocks.
//! LEVEL: intermediate
//! Use in: importing and exporting Markdown in a block editor, previews, static site generators.   Run: cargo run --release -p cb-markdown-block-parser
//! COMMON USES: paste/import in Notion-like editors, docs tooling, chat message formatting, linters and formatters.
//!
//! HOW (phase 1, blocks): one line at a time. (a) walk down the chain of OPEN blocks and let each consume its continuation prefix (`>` for a quote,
//! indentation for a list item, ...); (b) try to open new blocks on what is left; (c) hand the rest of the line to the innermost block. A line that
//! matches nothing but follows an open paragraph is a LAZY CONTINUATION. A paragraph that closes gives up leading link reference definitions.
//! Whether a list is loose is decided at the end from line numbers: is there a gap between two items, or between two children of one item?
//! HOW (phase 2, inlines): runs only after phase 1, because `[a]` may refer to a definition further down. One left-to-right scan builds a linked list
//! of nodes; `*`/`_` runs go on a DELIMITER STACK and `[`/`![` on a bracket stack. `process_emphasis` pairs delimiters (left/right flanking rules,
//! the "rule of 3") and wraps the nodes between them in O(1) by splicing the list.
//! HOW (no quadratic blowup): `openers_bottom` remembers where a search for an opener already failed; backtick runs are indexed up front; "all
//! earlier `[` are now inactive" is one watermark instead of a loop; link destinations allow 32 nested parentheses (labels are also limited to
//! 999 chars, as the spec says, but their scans stop at the next bracket and would be linear without it); block
//! containers and inline formatting have a depth cap, so the recursive renderer cannot overflow the stack. A global STEP COUNTER counts the work of
//! the scanning loops and `pathological_inputs` checks that doubling the input about doubles it. (It counts the loops that could be super-linear, not
//! every instruction.)
//! OUTPUTS: typed AST with byte spans, HTML renderer, normalising Markdown PRINTER (indented code becomes fenced, setext becomes ATX when it fits,
//! reference links become inline links), and a FLAT BLOCK LIST (`id, type, depth, text with marks`) as editors store it, with the way back.
//!
//! PRINTER LIMIT: `parse(print(parse(x))) == parse(x)` holds on the 2000 seeded documents checked here, but those seeds are also the ones the printer
//! was debugged against. On 100,000 OTHER seeds of the same generator (measured once, not part of this run) 32 documents did not round-trip:
//! mostly dense mixes of literal and live `*` `_`, which the bounded escape search cannot reproduce, and quotes or lists that only a (dropped)
//! reference definition kept apart inside a tight list item. The generator does not produce every construct, so arbitrary input can fail more often.
//!
//! SUBSET. Not supported, or only partly: raw inline HTML (printed as text); HTML blocks of start conditions 3, 4, 5 and 7; named entities beyond a
//! small table; full Unicode punctuation and case folding for flanking rules and labels (ASCII plus a few common marks); GFM extensions other than
//! task-list items (no tables, strikethrough or bare autolinks). Nesting deeper than the caps is flattened, which the spec does not do.
//! MEASURED (once, over all 652 examples of spec 0.31.2): 614 render exactly. All 38 others are in the "Raw HTML" and "HTML blocks" sections or
//! need raw inline HTML. The embedded examples are taken from the spec's machine-readable test file (https://spec.commonmark.org/0.31.2/spec.json, spec text by John
//! MacFarlane, CC BY-SA 4.0), numbered as there. They are a SELECTION of the ones this parser passes, so passing them is a regression check, not a
//! conformance claim.
//! Read: https://spec.commonmark.org/0.31.2/ (the appendix "A parsing strategy" describes both phases); reference implementations
//! https://github.com/commonmark/commonmark.js and https://github.com/raphlinus/pulldown-cmark
//! TRY NEXT:
//!   - [S] Add `~~strikethrough~~` (GFM): which of the delimiter fields change? Add examples before you start.
//!   - [S] Remove the `openers_bottom` update in `process_emphasis` and run again: which pathological input trips the step budget first?
//!   - [M] Make `from_flat` accept rows whose depth jumps by more than one (an editor can produce them by indenting) and decide what they mean.
//!   - [A] PROJECT: import with `to_flat` into the block CRDT of `crdt_block_editor_notion_like` (one `Move` per row, one `Mark` per mark) and export
//!     again; list what survives the round trip and what the CRDT model cannot hold.

use std::cell::Cell;

// Read the modules in pipeline order: ast (what both phases produce), links (syntax both phases share), block/ (phase 1:
// line recognisers, then the block parser), inline/ (phase 2: the node list and delimiter stack, then the scan), parse
// (the two phases joined), and the three outputs: html, printer and flat. The checks are in checks/, their data in
// corpus/.
mod ast; // the typed tree with byte spans
mod block; // phase 1: block structure, one line at a time
mod flat; // the flat block list an editor stores, and the way back
mod html; // the HTML renderer
mod inline; // phase 2: inlines, with the delimiter and bracket stacks
mod links; // entities, escapes, labels, destinations, titles, reference definitions
mod parse; // phase 1 over every line, then the typed tree
mod printer; // the normalising Markdown printer

pub mod checks;
mod corpus;

/// Block containers (quotes, list items) nested deeper than this are flattened, so the recursive renderer cannot
/// overflow the stack.
pub const MAX_BLOCK_DEPTH: usize = 64;
/// Inline formatting (emphasis, links) nested deeper than this keeps only its text.
pub const MAX_INLINE_DEPTH: usize = 64;

thread_local! {
    /// The step counter: the scanning loops that could be super-linear add their work here, and the pathological
    /// check reads it.
    static STEPS: Cell<u64> = const { Cell::new(0) };
}
fn tick(n: usize) {
    STEPS.with(|s| s.set(s.get() + n as u64));
}

/// Parses `src` and renders it as HTML.
pub fn to_html(src: &str) -> String {
    html::to_html(&parse::parse(src).0)
}

/// Parses `src` and prints it back as normalised Markdown: fenced code, ATX headings where they fit, inline links.
pub fn normalize(src: &str) -> String {
    printer::to_markdown(&parse::parse(src).0)
}
