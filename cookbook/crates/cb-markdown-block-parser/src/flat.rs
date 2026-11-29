//! The flat block list, as a block editor stores a page: one row per block with an id, a type, a depth and text with
//! marks. `to_flat` goes there and `from_flat` comes back, losing nothing.

use crate::ast::{Block, Inline, Item, Kind, List, ListMeta, Span};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RowKind {
    Paragraph,
    Heading(u8),
    Quote, // a container: its content is the following rows with a greater depth
    /// One list item. Its first paragraph is the row's text, further blocks follow one level deeper.
    Item {
        list: ListMeta,
        first_of_list: bool,
        task: Option<bool>,
        has_text: bool,
    },
    Code(String),
    Html,
    Divider,
}
/// A mark carries an instance number so that two adjacent marks of the same kind stay two.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Mark {
    Emph(char),
    Strong(char),
    Link { dest: String, title: String },
    Image { dest: String, title: String },
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    Text(String),
    Code(String),
    Soft,
    Hard,
    Empty, // keeps a mark with no content, such as `[](url)`
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Run {
    pub(crate) piece: Piece,
    pub(crate) marks: Vec<(u32, Mark)>, // outermost first
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub(crate) id: u32,
    pub(crate) depth: usize,
    pub(crate) kind: RowKind,
    pub(crate) text: Vec<Run>,
}
fn flatten(inl: &[Inline], marks: &mut Vec<(u32, Mark)>, next: &mut u32, out: &mut Vec<Run>) {
    for x in inl {
        let piece = match x {
            Inline::Text(t) => Piece::Text(t.clone()),
            Inline::Code(t) => Piece::Code(t.clone()),
            Inline::Soft => Piece::Soft,
            Inline::Hard => Piece::Hard,
            Inline::Emph(_, kids)
            | Inline::Strong(_, kids)
            | Inline::Link { kids, .. }
            | Inline::Image { kids, .. } => {
                let mark = match x {
                    Inline::Emph(d, _) => Mark::Emph(*d),
                    Inline::Strong(d, _) => Mark::Strong(*d),
                    Inline::Link { dest, title, .. } => Mark::Link {
                        dest: dest.clone(),
                        title: title.clone(),
                    },
                    Inline::Image { dest, title, .. } => Mark::Image {
                        dest: dest.clone(),
                        title: title.clone(),
                    },
                    _ => unreachable!(),
                };
                *next += 1;
                marks.push((*next, mark));
                if kids.is_empty() {
                    out.push(Run {
                        piece: Piece::Empty,
                        marks: marks.clone(),
                    });
                } else {
                    flatten(kids, marks, next, out);
                }
                marks.pop();
                continue;
            }
        };
        out.push(Run {
            piece,
            marks: marks.clone(),
        });
    }
}
/// Rebuild the inline tree: neighbouring runs that share the mark instance at `level` belong to one node.
fn unflatten(runs: &[Run], level: usize) -> Vec<Inline> {
    let (mut out, mut i) = (vec![], 0);
    while i < runs.len() {
        let Some((id, mark)) = runs[i].marks.get(level) else {
            match &runs[i].piece {
                Piece::Text(t) => out.push(Inline::Text(t.clone())),
                Piece::Code(t) => out.push(Inline::Code(t.clone())),
                Piece::Soft => out.push(Inline::Soft),
                Piece::Hard => out.push(Inline::Hard),
                Piece::Empty => {}
            }
            i += 1;
            continue;
        };
        let n = runs[i..]
            .iter()
            .take_while(|r| r.marks.get(level).is_some_and(|m| m.0 == *id))
            .count();
        let kids = unflatten(&runs[i..i + n], level + 1);
        out.push(match mark {
            Mark::Emph(d) => Inline::Emph(*d, kids),
            Mark::Strong(d) => Inline::Strong(*d, kids),
            Mark::Link { dest, title } => Inline::Link {
                dest: dest.clone(),
                title: title.clone(),
                kids,
            },
            Mark::Image { dest, title } => Inline::Image {
                dest: dest.clone(),
                title: title.clone(),
                kids,
            },
        });
        i += n;
    }
    out
}
pub(crate) fn to_flat(blocks: &[Block]) -> Vec<Row> {
    fn walk(blocks: &[Block], depth: usize, mark: &mut u32, rows: &mut Vec<Row>) {
        for b in blocks {
            let mut text = vec![];
            let push = |rows: &mut Vec<Row>, kind, text| {
                rows.push(Row {
                    id: rows.len() as u32 + 1,
                    depth,
                    kind,
                    text,
                })
            };
            match &b.kind {
                Kind::Paragraph(i) => {
                    flatten(i, &mut vec![], mark, &mut text);
                    push(rows, RowKind::Paragraph, text);
                }
                Kind::Heading(l, i) => {
                    flatten(i, &mut vec![], mark, &mut text);
                    push(rows, RowKind::Heading(*l), text);
                }
                Kind::Break => push(rows, RowKind::Divider, text),
                Kind::Code { info, text: code } => push(
                    rows,
                    RowKind::Code(info.clone()),
                    vec![Run {
                        piece: Piece::Text(code.clone()),
                        marks: vec![],
                    }],
                ),
                Kind::Html(h) => push(
                    rows,
                    RowKind::Html,
                    vec![Run {
                        piece: Piece::Text(h.clone()),
                        marks: vec![],
                    }],
                ),
                Kind::Quote(k) => {
                    push(rows, RowKind::Quote, text);
                    walk(k, depth + 1, mark, rows);
                }
                Kind::List(l) => {
                    for (n, it) in l.items.iter().enumerate() {
                        let (lead, rest) = match it.blocks.split_first() {
                            Some((
                                Block {
                                    kind: Kind::Paragraph(i),
                                    ..
                                },
                                rest,
                            )) => (Some(i), rest),
                            _ => (None, &it.blocks[..]),
                        };
                        let mut text = vec![];
                        if let Some(i) = lead {
                            flatten(i, &mut vec![], mark, &mut text);
                        }
                        let kind = RowKind::Item {
                            list: l.meta,
                            first_of_list: n == 0,
                            task: it.task,
                            has_text: lead.is_some(),
                        };
                        rows.push(Row {
                            id: rows.len() as u32 + 1,
                            depth,
                            kind,
                            text,
                        });
                        walk(rest, depth + 1, mark, rows);
                    }
                }
            }
        }
    }
    let mut rows = vec![];
    walk(blocks, 0, &mut 0, &mut rows);
    rows
}
pub(crate) fn from_flat(rows: &[Row]) -> Vec<Block> {
    fn level(rows: &[Row], at: &mut usize, depth: usize) -> Vec<Block> {
        let mut out: Vec<Block> = vec![];
        while let Some(row) = rows.get(*at).filter(|r| r.depth == depth) {
            *at += 1;
            let raw = || {
                row.text
                    .iter()
                    .filter_map(|r| {
                        if let Piece::Text(t) = &r.piece {
                            Some(t.as_str())
                        } else {
                            None
                        }
                    })
                    .collect::<String>()
            };
            let kind = match &row.kind {
                RowKind::Paragraph => Kind::Paragraph(unflatten(&row.text, 0)),
                RowKind::Heading(l) => Kind::Heading(*l, unflatten(&row.text, 0)),
                RowKind::Divider => Kind::Break,
                RowKind::Code(info) => Kind::Code {
                    info: info.clone(),
                    text: raw(),
                },
                RowKind::Html => Kind::Html(raw()),
                RowKind::Quote => Kind::Quote(level(rows, at, depth + 1)),
                RowKind::Item {
                    list,
                    first_of_list,
                    task,
                    has_text,
                } => {
                    let mut blocks = vec![];
                    if *has_text {
                        blocks.push(Block {
                            span: Span::default(),
                            kind: Kind::Paragraph(unflatten(&row.text, 0)),
                        });
                    }
                    blocks.extend(level(rows, at, depth + 1));
                    let item = Item {
                        span: Span::default(),
                        task: *task,
                        blocks,
                    };
                    match out.last_mut() {
                        Some(Block {
                            kind: Kind::List(l),
                            ..
                        }) if !*first_of_list => {
                            l.items.push(item);
                            continue;
                        }
                        _ => Kind::List(List {
                            meta: *list,
                            items: vec![item],
                        }),
                    }
                }
            };
            out.push(Block {
                span: Span::default(),
                kind,
            });
        }
        out
    }
    level(rows, &mut 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse;

    #[test]
    fn nested_blocks_become_rows_with_a_depth_and_come_back() {
        let doc = parse("> quote\n>\n> - item\n").0;
        let rows = to_flat(&doc);
        let depths: Vec<usize> = rows.iter().map(|r| r.depth).collect();
        assert_eq!(depths, [0, 1, 1]);
        assert_eq!(from_flat(&rows), doc);
    }
}
