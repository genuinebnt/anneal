//! The HTML renderer, written to match the CommonMark reference output byte for byte on the spec examples.

use std::fmt::Write as _;

use crate::ast::{Block, Inline, Kind};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
/// Percent-encode a URL the way the reference implementation does. This is NOT a safety filter: `javascript:` URLs pass through.
fn url(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.+!*'(),;/?:@=#$~%".contains(&b) {
            out.push(b as char);
        } else if b == b'&' {
            out.push_str("&amp;");
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}
fn plain(inl: &[Inline], out: &mut String) {
    for x in inl {
        match x {
            Inline::Text(t) | Inline::Code(t) => out.push_str(t),
            Inline::Soft | Inline::Hard => out.push('\n'),
            Inline::Emph(_, k)
            | Inline::Strong(_, k)
            | Inline::Link { kids: k, .. }
            | Inline::Image { kids: k, .. } => plain(k, out),
        }
    }
}
fn html_inlines(inl: &[Inline], o: &mut String) {
    let title_attr = |t: &str| {
        if t.is_empty() {
            String::new()
        } else {
            format!(" title=\"{}\"", esc(t))
        }
    };
    for x in inl {
        match x {
            Inline::Text(t) => o.push_str(&esc(t)),
            Inline::Soft => o.push('\n'),
            Inline::Hard => o.push_str("<br />\n"),
            Inline::Code(t) => write!(o, "<code>{}</code>", esc(t)).unwrap(),
            Inline::Emph(_, k) | Inline::Strong(_, k) => {
                let tag = if matches!(x, Inline::Emph(..)) {
                    "em"
                } else {
                    "strong"
                };
                write!(o, "<{tag}>").unwrap();
                html_inlines(k, o);
                write!(o, "</{tag}>").unwrap();
            }
            Inline::Link { dest, title, kids } => {
                write!(o, "<a href=\"{}\"{}>", url(dest), title_attr(title)).unwrap();
                html_inlines(kids, o);
                o.push_str("</a>");
            }
            Inline::Image { dest, title, kids } => {
                let mut alt = String::new();
                plain(kids, &mut alt);
                write!(
                    o,
                    "<img src=\"{}\" alt=\"{}\"{} />",
                    url(dest),
                    esc(&alt),
                    title_attr(title)
                )
                .unwrap();
            }
        }
    }
}
fn cr(o: &mut String) {
    if !o.is_empty() && !o.ends_with('\n') {
        o.push('\n');
    }
}
fn html_blocks(blocks: &[Block], tight: bool, o: &mut String) {
    for b in blocks {
        match &b.kind {
            Kind::Paragraph(i) if tight => html_inlines(i, o),
            Kind::Paragraph(i) => {
                cr(o);
                o.push_str("<p>");
                html_inlines(i, o);
                o.push_str("</p>\n");
            }
            Kind::Heading(l, i) => {
                cr(o);
                write!(o, "<h{l}>").unwrap();
                html_inlines(i, o);
                writeln!(o, "</h{l}>").unwrap();
            }
            Kind::Break => {
                cr(o);
                o.push_str("<hr />\n");
            }
            Kind::Code { info, text } => {
                cr(o);
                let class = info
                    .split_whitespace()
                    .next()
                    .map_or(String::new(), |l| format!(" class=\"language-{}\"", esc(l)));
                writeln!(o, "<pre><code{class}>{}</code></pre>", esc(text)).unwrap();
            }
            Kind::Html(t) => {
                cr(o);
                o.push_str(t);
                cr(o);
            }
            Kind::Quote(k) => {
                cr(o);
                o.push_str("<blockquote>\n");
                html_blocks(k, false, o);
                cr(o);
                o.push_str("</blockquote>\n");
            }
            Kind::List(l) => {
                cr(o);
                let tag = if l.meta.ordered { "ol" } else { "ul" };
                let start = if l.meta.ordered && l.meta.start != 1 {
                    format!(" start=\"{}\"", l.meta.start)
                } else {
                    String::new()
                };
                writeln!(o, "<{tag}{start}>").unwrap();
                for it in &l.items {
                    o.push_str("<li>");
                    if let Some(done) = it.task {
                        write!(
                            o,
                            "<input {}disabled=\"\" type=\"checkbox\"> ",
                            if done { "checked=\"\" " } else { "" }
                        )
                        .unwrap();
                    }
                    html_blocks(&it.blocks, l.meta.tight, o);
                    o.push_str("</li>\n");
                }
                writeln!(o, "</{tag}>").unwrap();
            }
        }
    }
}
pub(crate) fn to_html(blocks: &[Block]) -> String {
    let mut o = String::new();
    html_blocks(blocks, false, &mut o);
    o
}
