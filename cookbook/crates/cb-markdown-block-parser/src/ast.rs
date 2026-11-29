//! The typed syntax tree that both phases produce: blocks with byte spans, and inlines inside them. Equality ignores
//! spans, because a reprinted document has the same meaning at different positions.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Span {
    pub(crate) start: usize, // byte offsets into the source
    pub(crate) end: usize,
}
#[derive(Clone, Debug)]
pub(crate) struct Block {
    pub(crate) span: Span,
    pub(crate) kind: Kind,
}
/// Equality is about meaning: spans are positions, so a reprinted document has different ones.
impl PartialEq for Block {
    fn eq(&self, o: &Block) -> bool {
        self.kind == o.kind
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Kind {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Quote(Vec<Block>),
    List(List),
    Code { info: String, text: String },
    Html(String),
    Break,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ListMeta {
    pub(crate) ordered: bool,
    pub(crate) delim: char, // bullet char, or '.' / ')'
    pub(crate) start: u32,
    pub(crate) tight: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct List {
    pub(crate) meta: ListMeta,
    pub(crate) items: Vec<Item>,
}
#[derive(Clone, Debug)]
pub(crate) struct Item {
    // The item's source range. An editor needs it to map a list item back to the text; none of the outputs here
    // reads it (the unit tests in `parse.rs` do).
    #[allow(dead_code)]
    pub(crate) span: Span,
    pub(crate) task: Option<bool>,
    pub(crate) blocks: Vec<Block>,
}
impl PartialEq for Item {
    fn eq(&self, o: &Item) -> bool {
        self.task == o.task && self.blocks == o.blocks
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Inline {
    Text(String),
    Soft,
    Hard,
    Code(String),
    Emph(char, Vec<Inline>), // the delimiter char is kept so that printing preserves how neighbours pair up
    Strong(char, Vec<Inline>),
    Link {
        dest: String,
        title: String,
        kids: Vec<Inline>,
    },
    Image {
        dest: String,
        title: String,
        kids: Vec<Inline>,
    },
}
pub(crate) type Refs = HashMap<String, (String, String)>;
