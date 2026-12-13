//! Phase 2, the data: a linked list of inline nodes in an arena, the delimiter stack for `*` and `_` runs, and the
//! bracket stack for `[` and `![`. `process_emphasis` pairs delimiters (the flanking rules and the rule of 3) and
//! wraps the nodes between them in O(1) by splicing the list. `convert` turns the list into the typed tree.

use crate::ast::Inline;
use crate::{MAX_INLINE_DEPTH, tick};

#[derive(Debug)]
pub(crate) enum IK {
    Root,
    Text(String),
    Soft,
    Hard,
    Code(String),
    Emph(char),
    Strong(char),
    Link {
        dest: String,
        title: String,
        image: bool,
    },
}
pub(crate) struct INode {
    kind: IK,
    first: Option<usize>,
    last: Option<usize>,
    prev: Option<usize>,
    next: Option<usize>,
}
pub(crate) struct Delim {
    pub(crate) node: usize,
    pub(crate) ch: char,
    pub(crate) len: usize,
    pub(crate) orig: usize,
    pub(crate) can_open: bool,
    pub(crate) can_close: bool,
    pub(crate) prev: Option<usize>,
    pub(crate) next: Option<usize>,
}
pub(crate) struct Bracket {
    pub(crate) node: usize,
    pub(crate) image: bool,
    pub(crate) delim_bottom: Option<usize>,
    pub(crate) text_start: usize,
    pub(crate) has_inner_bracket: bool,
}
pub(crate) struct Inl {
    pub(crate) n: Vec<INode>,
    pub(crate) d: Vec<Delim>,
    pub(crate) d_tail: Option<usize>,
}
impl Inl {
    pub(crate) fn new_node(&mut self, kind: IK) -> usize {
        self.n.push(INode {
            kind,
            first: None,
            last: None,
            prev: None,
            next: None,
        });
        self.n.len() - 1
    }
    pub(crate) fn push(&mut self, parent: usize, kind: IK) -> usize {
        let id = self.new_node(kind);
        self.n[id].prev = self.n[parent].last;
        match self.n[parent].last {
            Some(l) => self.n[l].next = Some(id),
            None => self.n[parent].first = Some(id),
        }
        self.n[parent].last = Some(id);
        id
    }
    /// Move the siblings strictly between `after` and `before` (None = to the end) under a new node placed right after `after`. O(1).
    pub(crate) fn wrap(&mut self, after: usize, before: Option<usize>, kind: IK) {
        let w = self.new_node(kind);
        let first = self.n[after].next.filter(|f| Some(*f) != before);
        let last = match before {
            Some(b) => self.n[b].prev.filter(|l| *l != after),
            None => self.n[0].last.filter(|l| *l != after),
        };
        if let (Some(f), Some(l)) = (first, last) {
            self.n[w].first = Some(f);
            self.n[w].last = Some(l);
            self.n[f].prev = None;
            self.n[l].next = None;
        }
        self.n[w].prev = Some(after);
        self.n[w].next = before;
        self.n[after].next = Some(w);
        match before {
            Some(b) => self.n[b].prev = Some(w),
            None => self.n[0].last = Some(w),
        }
    }
    /// Remove a top-level node.
    pub(crate) fn unlink(&mut self, id: usize) {
        let (p, x) = (self.n[id].prev, self.n[id].next);
        match p {
            Some(p) => self.n[p].next = x,
            None => self.n[0].first = x,
        }
        match x {
            Some(x) => self.n[x].prev = p,
            None => self.n[0].last = p,
        }
    }
    fn remove_delim(&mut self, i: usize) {
        let (p, x) = (self.d[i].prev, self.d[i].next);
        if let Some(p) = p {
            self.d[p].next = x;
        }
        match x {
            Some(x) => self.d[x].prev = p,
            None => self.d_tail = p,
        }
    }
    fn shorten(&mut self, delim: usize, by: usize) {
        self.d[delim].len -= by;
        if let IK::Text(t) = &mut self.n[self.d[delim].node].kind {
            t.truncate(t.len() - by);
        }
    }
    /// Pair up emphasis delimiters above `bottom` (an index into `d`; indices grow along the stack, so they can be compared).
    pub(crate) fn process_emphasis(&mut self, bottom: Option<usize>) {
        let floor = bottom.map_or(-1, |b| b as isize);
        // for each (char, closer can also open, closer length mod 3): no opener exists at or below this index
        let mut openers_bottom = [[[floor; 3]; 2]; 2];
        // the first delimiter above `bottom`
        let mut closer = match bottom {
            Some(b) => self.d[b].next.filter(|_| self.d_tail != Some(b)),
            None => {
                let mut first = self.d_tail;
                while let Some(p) = first.and_then(|f| self.d[f].prev) {
                    tick(1);
                    first = Some(p);
                }
                first
            }
        };
        while let Some(c) = closer {
            tick(1);
            if !self.d[c].can_close {
                closer = self.d[c].next;
                continue;
            }
            let (ch, can_open, orig) = (self.d[c].ch, self.d[c].can_open, self.d[c].orig);
            let key = ((ch == '_') as usize, can_open as usize, orig % 3);
            let mut op = self.d[c].prev;
            let found = loop {
                let Some(o) = op.filter(|o| *o as isize > openers_bottom[key.0][key.1][key.2])
                else {
                    break None;
                };
                tick(1);
                let d = &self.d[o];
                let rule_of_3 = (can_open || d.can_close)
                    && (d.orig + orig).is_multiple_of(3)
                    && !(d.orig.is_multiple_of(3) && orig.is_multiple_of(3));
                if d.ch == ch && d.can_open && !rule_of_3 {
                    break Some(o);
                }
                op = d.prev;
            };
            let Some(o) = found else {
                openers_bottom[key.0][key.1][key.2] = self.d[c].prev.map_or(floor, |p| p as isize);
                closer = self.d[c].next;
                if !can_open {
                    self.remove_delim(c);
                }
                continue;
            };
            let used = if self.d[c].len >= 2 && self.d[o].len >= 2 {
                2
            } else {
                1
            };
            self.shorten(o, used);
            self.shorten(c, used);
            let (on, cn) = (self.d[o].node, self.d[c].node);
            self.wrap(
                on,
                Some(cn),
                if used == 2 {
                    IK::Strong(ch)
                } else {
                    IK::Emph(ch)
                },
            );
            // delimiters between the two can never match any more
            self.d[o].next = Some(c);
            self.d[c].prev = Some(o);
            if self.d[o].len == 0 {
                self.unlink(on);
                self.remove_delim(o);
            }
            if self.d[c].len == 0 {
                closer = self.d[c].next;
                self.unlink(cn);
                self.remove_delim(c);
            }
        }
        // everything above `bottom` is spent
        if let Some(b) = bottom {
            self.d[b].next = None;
        }
        self.d_tail = bottom;
    }
}

fn push_text(out: &mut Vec<Inline>, t: &str) {
    if t.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Inline::Text(prev)) => prev.push_str(t),
        _ => out.push(Inline::Text(t.to_string())),
    }
}
/// Linked list to tree. Recursion is capped: below the cap only the text survives.
pub(crate) fn convert(s: &Inl, parent: usize, depth: usize) -> Vec<Inline> {
    let mut out = vec![];
    let mut cur = s.n[parent].first;
    while let Some(i) = cur {
        cur = s.n[i].next;
        let nested = !matches!(
            s.n[i].kind,
            IK::Root | IK::Text(_) | IK::Soft | IK::Hard | IK::Code(_)
        );
        if nested && depth >= MAX_INLINE_DEPTH {
            let mut stack = vec![i];
            while let Some(x) = stack.pop() {
                if let IK::Text(t) | IK::Code(t) = &s.n[x].kind {
                    push_text(&mut out, t);
                }
                let mut kids = vec![];
                let mut k = s.n[x].first;
                while let Some(child) = k {
                    kids.push(child);
                    k = s.n[child].next;
                }
                stack.extend(kids.into_iter().rev());
            }
            continue;
        }
        match &s.n[i].kind {
            IK::Root => {}
            IK::Text(t) => push_text(&mut out, t),
            IK::Soft => out.push(Inline::Soft),
            IK::Hard => out.push(Inline::Hard),
            IK::Code(t) => out.push(Inline::Code(t.clone())),
            IK::Emph(d) => out.push(Inline::Emph(*d, convert(s, i, depth + 1))),
            IK::Strong(d) => out.push(Inline::Strong(*d, convert(s, i, depth + 1))),
            IK::Link { dest, title, image } => {
                let (dest, title, kids) = (dest.clone(), title.clone(), convert(s, i, depth + 1));
                out.push(if *image {
                    Inline::Image { dest, title, kids }
                } else {
                    Inline::Link { dest, title, kids }
                });
            }
        }
    }
    out
}
