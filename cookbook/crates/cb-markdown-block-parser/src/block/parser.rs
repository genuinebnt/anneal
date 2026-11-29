//! Phase 1: the block parser. It keeps an arena of nodes and the chain of OPEN blocks. For each line it (a) walks down
//! the open chain and lets each block consume its continuation prefix, (b) tries to open new blocks on what is
//! left, and (c) hands the rest of the line to the innermost block. A line that matches nothing but follows an open
//! paragraph is a lazy continuation. A paragraph that closes gives up its leading link reference definitions.

use crate::ast::{Refs, Span};
use crate::block::line::{
    Cur, atx, fence_start, html_ends, html_start, list_marker, setext, thematic,
};
use crate::links::ref_def;
use crate::{MAX_BLOCK_DEPTH, tick};

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum NK {
    Doc,
    Quote,
    List {
        ordered: bool,
        delim: u8,
        start: u32,
    },
    Item {
        width: usize,
    },
    Para,
    Heading(u8),
    Fenced {
        ch: u8,
        len: usize,
        indent: usize,
    },
    Indented,
    Html(u8),
    Break,
    Gone, // a paragraph that held only link reference definitions
}
pub(crate) struct Node {
    pub(crate) kind: NK,
    parent: usize,
    pub(crate) kids: Vec<usize>,
    open: bool,
    pub(crate) text: String,
    pub(crate) info: String,
    pub(crate) start_line: usize,
    pub(crate) end_line: usize,
    pub(crate) span: Span,
}

pub(crate) struct BlockParser {
    pub(crate) n: Vec<Node>,
    pub(crate) refs: Refs,
    pub(crate) line: usize,
    pub(crate) line_start: usize,
    pub(crate) line_end: usize,
}
impl BlockParser {
    pub(crate) fn new() -> BlockParser {
        let doc = Node {
            kind: NK::Doc,
            parent: 0,
            kids: vec![],
            open: true,
            text: String::new(),
            info: String::new(),
            start_line: 0,
            end_line: 0,
            span: Span::default(),
        };
        BlockParser {
            n: vec![doc],
            refs: Refs::new(),
            line: 0,
            line_start: 0,
            line_end: 0,
        }
    }
    fn open_child(&self, i: usize) -> Option<usize> {
        self.n[i].kids.last().copied().filter(|k| self.n[*k].open)
    }
    fn tip(&self) -> usize {
        let mut i = 0;
        while let Some(k) = self.open_child(i) {
            i = k;
        }
        i
    }
    fn depth(&self, mut i: usize) -> usize {
        let mut d = 0;
        while i != 0 {
            i = self.n[i].parent;
            d += 1;
        }
        tick(d);
        d
    }
    /// A line that belongs to block `i` extends it and all its ancestors.
    fn touch(&mut self, mut i: usize) {
        loop {
            self.n[i].end_line = self.line;
            self.n[i].span.end = self.line_end;
            if i == 0 {
                return;
            }
            i = self.n[i].parent;
        }
    }
    pub(crate) fn close_below(&mut self, container: usize) {
        if let Some(k) = self.open_child(container) {
            self.close_below(k);
            self.finalize(k);
        }
    }
    fn finalize(&mut self, i: usize) {
        self.n[i].open = false;
        match self.n[i].kind {
            NK::Para => {
                self.take_ref_defs(i);
                if self.n[i].text.trim().is_empty() {
                    // it was only definitions. Keep the node: its LINES still matter when deciding whether a list is loose.
                    self.n[i].kind = NK::Gone;
                }
            }
            NK::Indented => {
                // trailing blank lines do not belong to an indented code block
                let t = &self.n[i].text;
                let mut end = t.len();
                while end > 0 {
                    let start = t[..end - 1].rfind('\n').map_or(0, |p| p + 1);
                    if !t[start..end].trim().is_empty() {
                        break;
                    }
                    end = start;
                }
                self.n[i].text.truncate(end);
            }
            NK::Html(_) => {
                // an unclosed `<!--` inside a container swallows the blank lines after it; they carry no meaning
                let keep = self.n[i].text.trim_end_matches([' ', '\t', '\n']).len();
                self.n[i].text.truncate(keep);
                self.n[i].text.push('\n');
            }
            _ => {}
        }
    }
    /// Strip `[label]: dest "title"` definitions from the front of a paragraph. The first definition of a label wins.
    fn take_ref_defs(&mut self, i: usize) {
        let text: Vec<char> = self.n[i].text.chars().collect();
        let mut at = 0;
        while text.get(at) == Some(&'[') {
            let Some((label, dest, title, next)) = ref_def(&text, at) else {
                break;
            };
            self.refs.entry(label).or_insert((dest, title));
            at = next;
        }
        if at > 0 {
            self.n[i].text = text[at..].iter().collect();
        }
    }
    fn add(&mut self, mut parent: usize, kind: NK, start: usize) -> usize {
        self.close_below(parent);
        loop {
            let ok = match self.n[parent].kind {
                NK::Doc | NK::Quote | NK::Item { .. } => !matches!(kind, NK::Item { .. }),
                NK::List { .. } => matches!(kind, NK::Item { .. }),
                _ => false,
            };
            if ok {
                break;
            }
            self.finalize(parent);
            parent = self.n[parent].parent;
        }
        let id = self.n.len();
        let span = Span {
            start: self.line_start + start,
            end: self.line_end,
        };
        self.n.push(Node {
            kind,
            parent,
            kids: vec![],
            open: true,
            text: String::new(),
            info: String::new(),
            start_line: self.line,
            end_line: self.line,
            span,
        });
        self.n[parent].kids.push(id);
        self.touch(id);
        id
    }
    fn append(&mut self, i: usize, s: &str) {
        self.n[i].text.push_str(s);
        self.n[i].text.push('\n');
        self.touch(i);
    }

    pub(crate) fn feed(&mut self, line: &str) {
        let mut cur = Cur {
            s: line,
            off: 0,
            col: 0,
            partial_tab: false,
        };
        // (a) let the open blocks consume their prefixes
        let mut container = 0;
        while let Some(c) = self.open_child(container) {
            tick(1);
            let (nns, _) = cur.nonspace();
            let (indent, blank) = (cur.indent(), nns == line.len());
            let matched = match self.n[c].kind {
                NK::Quote => {
                    let hit = indent <= 3 && cur.byte(nns) == b'>';
                    if hit {
                        cur.skip_to_nonspace();
                        cur.bump(1);
                        cur.optional_space();
                        self.touch(c);
                    }
                    hit
                }
                NK::List { .. } => true,
                NK::Item { width } => {
                    if blank {
                        // an item may start with at most one blank line
                        cur.skip_to_nonspace();
                        !self.n[c].kids.is_empty() || self.n[c].start_line + 1 < self.line
                    } else if indent >= width {
                        cur.advance_cols(width);
                        true
                    } else {
                        false
                    }
                }
                NK::Fenced {
                    ch,
                    len,
                    indent: fence_indent,
                } => {
                    let t = &line[nns..];
                    let run = t.bytes().take_while(|b| *b == ch).count();
                    if indent <= 3 && run >= len && t[run..].trim().is_empty() {
                        self.touch(c);
                        self.finalize(c);
                        return;
                    }
                    cur.advance_cols(fence_indent.min(indent));
                    true
                }
                NK::Indented => {
                    if indent >= 4 {
                        cur.advance_cols(4);
                        true
                    } else if blank {
                        cur.skip_to_nonspace();
                        true
                    } else {
                        false
                    }
                }
                NK::Html(k) => !(k == 6 && blank),
                NK::Para => !blank,
                _ => false,
            };
            if !matched {
                break;
            }
            container = c;
        }
        // An item that began with a blank line and gets a second one is closed (the check above let line 2 through only if it has content).
        if let NK::Item { .. } = self.n[container].kind
            && cur.blank()
            && self.n[container].kids.is_empty()
            && self.line > self.n[container].start_line
        {
            container = self.n[container].parent;
        }
        let tip = self.tip();
        let all_matched = container == tip;
        // (b) open new blocks
        let mut opened = false;
        while !matches!(
            self.n[container].kind,
            NK::Fenced { .. } | NK::Indented | NK::Html(_)
        ) {
            let (nns, _) = cur.nonspace();
            let indent = cur.indent();
            let s = &line[nns..];
            let in_para = self.n[container].kind == NK::Para;
            // would this line otherwise continue a paragraph (also lazily)?
            let para_tip = !opened && self.n[tip].kind == NK::Para;
            if indent >= 4 {
                if !para_tip && !cur.blank() && !(in_para) {
                    cur.advance_cols(4);
                    container = self.add(container, NK::Indented, nns);
                    opened = true;
                }
                break;
            }
            let room = self.depth(container) < MAX_BLOCK_DEPTH;
            if s.starts_with('>') && room {
                cur.skip_to_nonspace();
                cur.bump(1);
                cur.optional_space();
                container = self.add(container, NK::Quote, nns);
            } else if let Some((level, body)) = atx(s) {
                container = self.add(container, NK::Heading(level), nns);
                self.n[container].text = body;
                self.n[container].open = false;
                return;
            } else if let Some((ch, len, info)) = fence_start(s) {
                container = self.add(container, NK::Fenced { ch, len, indent }, nns);
                self.n[container].info = info.to_string();
                return;
            } else if let Some(k) = html_start(s) {
                container = self.add(container, NK::Html(k), nns);
                opened = true;
                break; // the whole line is content
            } else if let (true, Some(level)) = (in_para, setext(s)) {
                self.take_ref_defs(container);
                if self.n[container].text.trim().is_empty() {
                    break; // the paragraph was only definitions: this line is ordinary text (or a thematic break below)
                }
                self.n[container].kind = NK::Heading(level);
                self.touch(container);
                self.n[container].open = false;
                return;
            } else if thematic(s) {
                container = self.add(container, NK::Break, nns);
                self.n[container].open = false;
                return;
            } else if let Some((ordered, delim, start, mlen)) = list_marker(s).filter(|_| room) {
                let empty = s[mlen..].trim().is_empty();
                // an empty item, or an ordered list not starting at 1, cannot interrupt a paragraph
                if in_para && (empty || (ordered && start != 1)) {
                    break;
                }
                cur.skip_to_nonspace();
                cur.bump(mlen);
                let spaces = cur.indent();
                let pad = if empty || spaces >= 5 {
                    cur.optional_space();
                    1
                } else {
                    cur.advance_cols(spaces);
                    spaces
                };
                let width = indent + mlen + pad;
                let same = matches!(self.n[container].kind, NK::List { ordered: o, delim: d, .. } if o == ordered && d == delim);
                if !same {
                    if matches!(self.n[container].kind, NK::List { .. }) {
                        self.close_below(container);
                        self.finalize(container);
                        container = self.n[container].parent;
                    }
                    container = self.add(
                        container,
                        NK::List {
                            ordered,
                            delim,
                            start,
                        },
                        nns,
                    );
                }
                container = self.add(container, NK::Item { width }, nns);
            } else {
                break;
            }
            opened = true;
        }
        // (c) the rest of the line is text
        let blank = cur.blank();
        if !all_matched && !opened && !blank && self.n[tip].kind == NK::Para {
            cur.skip_to_nonspace();
            self.append(tip, &cur.rest()); // lazy continuation
            return;
        }
        self.close_below(container);
        match self.n[container].kind {
            NK::Fenced { .. } | NK::Indented => self.append(container, &cur.rest()),
            NK::Html(k) => {
                let rest = cur.rest();
                self.append(container, &rest);
                if html_ends(k, &rest) {
                    self.finalize(container);
                }
            }
            NK::Para if !blank => {
                cur.skip_to_nonspace();
                self.append(container, &cur.rest());
            }
            _ if !blank => {
                // a List cannot hold text: `add` closes it
                let (nns, _) = cur.nonspace();
                cur.skip_to_nonspace();
                let p = self.add(container, NK::Para, nns);
                self.append(p, &cur.rest());
            }
            _ => {}
        }
    }
}
