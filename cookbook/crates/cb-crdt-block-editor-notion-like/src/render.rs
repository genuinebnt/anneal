//! Rendering the document as Markdown and as HTML, with inline marks. Text and attributes are escaped in HTML; link
//! URLs are escaped but not checked.

use std::fmt::Write as _;

use crate::doc::Doc;
use crate::model::{Id, Kind, MarkKind};
use crate::tree::Parent;

impl Doc {
    fn inline_md(&self, id: Id) -> String {
        let mut s = String::new();
        for (t, m) in self.spans(id) {
            let mut piece = t;
            if m.contains_key(&MarkKind::Code) {
                piece = format!("`{piece}`");
            }
            if m.contains_key(&MarkKind::Italic) {
                piece = format!("*{piece}*");
            }
            if m.contains_key(&MarkKind::Bold) {
                piece = format!("**{piece}**");
            }
            if let Some(url) = m.get(&MarkKind::Link) {
                piece = format!("[{piece}]({url})");
            }
            s += &piece;
        }
        s
    }
    fn inline_html(&self, id: Id) -> String {
        let mut s = String::new();
        for (t, m) in self.spans(id) {
            let mut piece = esc(&t);
            for (k, tag) in [
                (MarkKind::Code, "code"),
                (MarkKind::Italic, "em"),
                (MarkKind::Bold, "strong"),
            ] {
                if m.contains_key(&k) {
                    piece = format!("<{tag}>{piece}</{tag}>");
                }
            }
            if let Some(url) = m.get(&MarkKind::Link) {
                piece = format!("<a href=\"{}\">{piece}</a>", esc(url));
            }
            s += &piece;
        }
        s
    }
    pub(crate) fn render_md(&self) -> String {
        let mut out = String::new();
        self.md_children(Parent::Root, 0, &mut out);
        out
    }
    fn md_children(&self, p: Parent, depth: usize, out: &mut String) {
        let ind = "  ".repeat(depth);
        let mut n = 0;
        for c in self.mv.children(p) {
            let k = self.kind(c);
            n = if k == Kind::Numbered { n + 1 } else { 0 };
            let t = self.inline_md(c);
            match k {
                Kind::Paragraph => writeln!(out, "{ind}{t}"),
                Kind::Heading(l) => {
                    writeln!(out, "{ind}{} {t}", "#".repeat(l.clamp(1, 6) as usize))
                }
                Kind::Bullet => writeln!(out, "{ind}- {t}"),
                Kind::Numbered => writeln!(out, "{ind}{n}. {t}"),
                Kind::Todo => writeln!(
                    out,
                    "{ind}- [{}] {t}",
                    if self.attr(c, "checked") == Some("true") {
                        'x'
                    } else {
                        ' '
                    }
                ),
                Kind::Quote => writeln!(out, "{ind}> {t}"),
                Kind::Code => writeln!(
                    out,
                    "{ind}```{}\n{ind}{}\n{ind}```",
                    self.attr(c, "lang").unwrap_or(""),
                    self.blocks
                        .get(&c)
                        .map_or(String::new(), |b| b.text.string())
                ),
                Kind::Divider => writeln!(out, "{ind}---"),
            }
            .unwrap();
            self.md_children(Parent::Block(c), depth + 1, out);
        }
    }
    pub(crate) fn render_html(&self) -> String {
        let mut out = String::new();
        self.html_children(Parent::Root, &mut out);
        out
    }
    fn html_children(&self, p: Parent, out: &mut String) {
        let kids = self.mv.children(p);
        let mut i = 0;
        while i < kids.len() {
            let k = self.kind(kids[i]);
            if matches!(k, Kind::Bullet | Kind::Numbered | Kind::Todo) {
                let tag = if k == Kind::Numbered { "ol" } else { "ul" };
                let class = if k == Kind::Todo {
                    " class=\"todo\""
                } else {
                    ""
                };
                write!(out, "<{tag}{class}>").unwrap();
                while i < kids.len() && self.kind(kids[i]) == k {
                    let c = kids[i];
                    let box_ = if k == Kind::Todo {
                        format!(
                            "<input type=\"checkbox\"{} disabled> ",
                            if self.attr(c, "checked") == Some("true") {
                                " checked"
                            } else {
                                ""
                            }
                        )
                    } else {
                        String::new()
                    };
                    write!(out, "<li>{box_}{}", self.inline_html(c)).unwrap();
                    self.html_children(Parent::Block(c), out);
                    out.push_str("</li>");
                    i += 1;
                }
                write!(out, "</{tag}>").unwrap();
                continue;
            }
            let c = kids[i];
            let t = self.inline_html(c);
            match k {
                Kind::Heading(l) => write!(out, "<h{0}>{t}</h{0}>", l.clamp(1, 6)),
                Kind::Quote => write!(out, "<blockquote>{t}</blockquote>"),
                Kind::Code => write!(
                    out,
                    "<pre><code class=\"lang-{}\">{}</code></pre>",
                    esc(self.attr(c, "lang").unwrap_or("")),
                    esc(&self
                        .blocks
                        .get(&c)
                        .map_or(String::new(), |b| b.text.string()))
                ),
                Kind::Divider => write!(out, "<hr>"),
                _ => write!(out, "<p>{t}</p>"),
            }
            .unwrap();
            let before = out.len();
            self.html_children(Parent::Block(c), out);
            if out.len() > before {
                out.insert_str(before, "<div class=\"nest\">");
                out.push_str("</div>");
            }
            i += 1;
        }
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use crate::model::{Kind, MarkKind};
    use crate::replica::Replica;
    use crate::tree::Parent;

    #[test]
    fn kinds_render_as_markdown_and_html_with_escaping() {
        let mut r = Replica::new(1);
        let (_, h) = r.new_block(Parent::Root, 0, Kind::Heading(2));
        r.insert_text(h, 0, "Plan <A&B>");
        let (_, t) = r.new_block(Parent::Root, 1, Kind::Todo);
        r.insert_text(t, 0, "pack");
        r.set_attr(t, "checked", "true");
        let (_, q) = r.new_block(Parent::Root, 2, Kind::Quote);
        r.insert_text(q, 0, "so it goes");
        r.mark(q, 3, 5, MarkKind::Italic, None, false);
        assert_eq!(
            r.doc.render_md(),
            "## Plan <A&B>\n- [x] pack\n> so *it* goes\n"
        );
        assert_eq!(
            r.doc.render_html(),
            "<h2>Plan &lt;A&amp;B&gt;</h2><ul class=\"todo\"><li><input type=\"checkbox\" checked disabled> pack</li></ul><blockquote>so <em>it</em> goes</blockquote>"
        );
    }
}
