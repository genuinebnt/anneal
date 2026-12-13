//! The two phases joined. `parse` feeds every line to the block parser, closes what is still open, then builds the
//! typed tree. Inlines are parsed only then, because `[a]` may refer to a definition further down.

use crate::ast::{Block, Item, Kind, List, ListMeta, Refs};
use crate::block::parser::{BlockParser, NK};
use crate::inline::scan::inlines;
use crate::links::unescape;
use crate::tick;

pub(crate) fn parse(src: &str) -> (Vec<Block>, Refs) {
    let mut p = BlockParser::new();
    let mut start = 0;
    while start < src.len() {
        let end = src[start..]
            .find(['\n', '\r'])
            .map_or(src.len(), |i| start + i);
        p.line += 1;
        p.line_start = start;
        p.line_end = end;
        let line = src[start..end].replace('\0', "\u{FFFD}");
        tick(line.len() + 1);
        p.feed(&line);
        start = end + if src[end..].starts_with("\r\n") { 2 } else { 1 };
    }
    p.close_below(0);
    let blocks = build(&p, 0);
    (blocks, p.refs)
}

/// Phase 2 driver: turn the node arena into the typed AST, parsing inlines now that every reference definition is known.
fn build(p: &BlockParser, i: usize) -> Vec<Block> {
    p.n[i]
        .kids
        .iter()
        .filter(|k| p.n[**k].kind != NK::Gone)
        .map(|k| build_one(p, *k))
        .collect()
}
fn build_one(p: &BlockParser, i: usize) -> Block {
    let n = &p.n[i];
    let kind = match &n.kind {
        NK::Para => Kind::Paragraph(inlines(n.text.trim_end_matches([' ', '\t', '\n']), &p.refs)),
        NK::Heading(l) => {
            Kind::Heading(*l, inlines(n.text.trim_matches([' ', '\t', '\n']), &p.refs))
        }
        NK::Quote => Kind::Quote(build(p, i)),
        NK::Break => Kind::Break,
        NK::Fenced { .. } => Kind::Code {
            info: unescape(&n.info),
            text: n.text.clone(),
        },
        NK::Indented => Kind::Code {
            info: String::new(),
            text: n.text.clone(),
        },
        NK::Html(_) => Kind::Html(n.text.clone()),
        NK::List {
            ordered,
            delim,
            start,
        } => {
            let gap = |ids: &[usize]| {
                ids.windows(2)
                    .any(|w| p.n[w[0]].end_line + 1 < p.n[w[1]].start_line)
            };
            let tight = !gap(&n.kids) && !n.kids.iter().any(|it| gap(&p.n[*it].kids));
            let items = n.kids.iter().map(|it| item(p, *it)).collect();
            Kind::List(List {
                meta: ListMeta {
                    ordered: *ordered,
                    delim: *delim as char,
                    start: *start,
                    tight,
                },
                items,
            })
        }
        NK::Doc | NK::Item { .. } | NK::Gone => unreachable!("only reached through their parent"),
    };
    Block { span: n.span, kind }
}
fn item(p: &BlockParser, i: usize) -> Item {
    let mut blocks = build(p, i);
    // GFM task list item: the first paragraph starts with "[ ] " or "[x] "
    let mut task = None;
    if let Some(Block {
        kind: Kind::Paragraph(inl),
        ..
    }) = blocks.first_mut()
    {
        let first = p.n[i]
            .kids
            .iter()
            .map(|k| &p.n[*k])
            .find(|n| n.kind != NK::Gone)
            .map_or("", |n| n.text.as_str());
        let b = first.as_bytes();
        if b.len() > 4
            && b[0] == b'['
            && matches!(b[1], b' ' | b'x' | b'X')
            && b[2] == b']'
            && b[3] == b' '
            && !first[4..].trim().is_empty()
        {
            task = Some(b[1] != b' ');
            *inl = inlines(first[4..].trim_matches([' ', '\n']), &p.refs);
        }
    }
    Item {
        span: p.n[i].span,
        task,
        blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Inline;
    use crate::links::normalize_label;

    #[test]
    fn a_reference_further_down_is_known_when_inlines_are_parsed() {
        let (doc, refs) = parse("see [x]\n\n[x]: /u \"T\"\n");
        assert_eq!(
            refs.get(&normalize_label("x")),
            Some(&("/u".to_string(), "T".to_string()))
        );
        assert_eq!(doc.len(), 1, "the definition leaves no block behind");
        let Kind::Paragraph(inl) = &doc[0].kind else {
            panic!("a paragraph")
        };
        assert!(matches!(&inl[1], Inline::Link { dest, .. } if dest == "/u"));
    }

    #[test]
    fn a_list_is_loose_when_two_items_have_a_blank_line_between_them() {
        let tight = |src: &str| match &parse(src).0[0].kind {
            Kind::List(l) => l.meta.tight,
            other => panic!("a list, got {other:?}"),
        };
        assert!(tight("- a\n- b\n"));
        assert!(!tight("- a\n\n- b\n"));
    }

    #[test]
    fn item_spans_and_task_markers_come_from_the_source() {
        let src = "- [x] done\n- [ ] todo\n";
        let Kind::List(l) = &parse(src).0[0].kind else {
            panic!("a list")
        };
        let tasks: Vec<Option<bool>> = l.items.iter().map(|it| it.task).collect();
        assert_eq!(tasks, [Some(true), Some(false)]);
        let first = l.items[0].span;
        assert_eq!(&src[first.start..first.end], "- [x] done");
    }
}
