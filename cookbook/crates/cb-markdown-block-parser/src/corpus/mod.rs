//! The data the checks run on: a selection of the CommonMark 0.31.2 spec examples this parser passes, numbered as in
//! the spec's machine-readable test file (spec text by John MacFarlane, CC BY-SA 4.0). Split by the spec's own parts.

mod spec_container_blocks;
mod spec_inlines;
mod spec_leaf_blocks;

/// Every example, in spec order: (number, Markdown, expected HTML).
pub(crate) fn spec() -> Vec<(u16, &'static str, &'static str)> {
    [
        spec_leaf_blocks::LEAF_BLOCKS,
        spec_container_blocks::CONTAINER_BLOCKS,
        spec_inlines::INLINES,
    ]
    .concat()
}
