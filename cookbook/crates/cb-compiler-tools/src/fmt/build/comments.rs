//! Comment re-attachment, the rules in the module notes made concrete.
//!
//! `lead` prints the comments before an element, `trail` the one on the same line after it,
//! and `dangling` the ones left before a closing delimiter. `each` is the loop that lays out
//! a list of elements with their comments. Where the author left blank lines between two
//! elements (`keep`), one blank line is kept.

use super::{Builder, comment_doc, is_line_comment};
use crate::analysis::source::Span;
use crate::fmt::doc::*;

impl Builder<'_> {
    fn newlines(&self, a: usize, b: usize) -> usize {
        if a >= b {
            0
        } else {
            self.src.as_bytes()[a..b.min(self.src.len())]
                .iter()
                .filter(|&&c| c == b'\n')
                .count()
        }
    }

    pub(super) fn has_comments_in(&self, a: usize, b: usize) -> bool {
        self.comments[self.cur..]
            .iter()
            .take_while(|c| (c.span.start as usize) < b)
            .any(|c| c.span.start as usize >= a)
    }

    /// Comments before `pos`, each on its own line, plus the blank line (if any) before the element.
    fn lead(&mut self, pos: usize, prev: Option<usize>, keep: bool, force: bool) -> Doc {
        let mut parts = Vec::new();
        let mut last = prev.unwrap_or(0);
        let mut first = true;
        while let Some(c) = self.comments.get(self.cur) {
            if c.span.end as usize > pos {
                break;
            }
            self.cur += 1;
            let start = c.span.start as usize;
            if prev.is_some() && ((first && force) || (keep && self.newlines(last, start) >= 2)) {
                parts.push(Doc::HardLine);
            }
            parts.push(comment_doc(c));
            parts.push(Doc::HardLine);
            last = c.span.end as usize;
            first = false;
        }
        if prev.is_some() && ((first && force) || (keep && self.newlines(last, pos) >= 2)) {
            parts.push(Doc::HardLine);
        }
        concat(parts)
    }

    /// Comments that start on the line where an element ended (and before `limit`).
    fn trail(&mut self, end: usize, limit: usize) -> (Doc, usize) {
        let mut parts = Vec::new();
        let mut at = end;
        let mut last_end = end;
        while let Some(c) = self.comments.get(self.cur) {
            let start = c.span.start as usize;
            if start < end
                || start >= limit
                || self.src.get(at..start).is_none_or(|s| s.contains('\n'))
            {
                break;
            }
            self.cur += 1;
            parts.push(text(" "));
            parts.push(comment_doc(c));
            if is_line_comment(c) {
                parts.push(Doc::BreakParent);
            }
            at = c.span.end as usize;
            last_end = at;
        }
        (concat(parts), last_end)
    }

    /// Comments left before a closing delimiter, one doc each.
    pub(super) fn dangling(&mut self, close: usize, prev: Option<usize>, keep: bool) -> Vec<Doc> {
        let mut out = Vec::new();
        let mut last = prev;
        while let Some(c) = self.comments.get(self.cur) {
            if c.span.end as usize > close {
                break;
            }
            self.cur += 1;
            let mut parts = Vec::new();
            if let Some(l) = last
                && keep
                && self.newlines(l, c.span.start as usize) >= 2
            {
                parts.push(Doc::HardLine);
            }
            parts.push(comment_doc(c));
            if is_line_comment(c) {
                parts.push(Doc::BreakParent);
            }
            out.push(concat(parts));
            last = Some(c.span.end as usize);
        }
        out
    }

    /// Build one doc per element, wrapping each with its leading and trailing comments.
    /// Returns the docs and the end offset of the last element (or its trailing comment).
    pub(super) fn each<T>(
        &mut self,
        items: &[T],
        span: impl Fn(&T) -> Span,
        limit: usize,
        keep: bool,
        force: &dyn Fn(usize) -> bool,
        mut f: impl FnMut(&mut Self, &T, bool) -> Doc,
    ) -> (Vec<Doc>, Option<usize>) {
        let mut docs = Vec::new();
        let mut prev: Option<usize> = None;
        for (i, item) in items.iter().enumerate() {
            let sp = span(item);
            let last = i + 1 == items.len();
            let lead = self.lead(sp.start as usize, prev, keep, i > 0 && force(i));
            let body = f(self, item, last);
            let lim = if last {
                limit
            } else {
                span(&items[i + 1]).start as usize
            };
            let (tr, end) = self.trail(sp.end as usize, lim);
            docs.push(concat(vec![lead, body, tr]));
            prev = Some(end.max(sp.end as usize));
        }
        (docs, prev)
    }

    pub(super) fn no_force(_: usize) -> bool {
        false
    }
}
