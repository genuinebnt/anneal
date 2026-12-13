//! The demo document: its flat block list, its normalised Markdown and its HTML.

use std::fmt::Write as _;

use crate::ast::Span;
use crate::checks::properties::round_trip;
use crate::flat::{Mark, Piece, RowKind, to_flat};
use crate::html::to_html;
use crate::parse::parse;
use crate::printer::to_markdown;

/// Returns the three views of the demo document, as the binary prints them.
pub fn demo() -> String {
    let mut out = String::new();
    let src = "# Release *notes*\n\n> **Heads up:** read the [guide][g].\n\n- [x] parser\n- [ ] printer with `code`\n\n  1. nested\n\n```rust\nfn main() {}\n```\n\n[g]: /guide \"The guide\"\n";
    let doc = parse(src).0;
    let _ = writeln!(
        out,
        "--- flat block list (id, depth, type, text with marks):"
    );
    for row in to_flat(&doc) {
        let text: String = row
            .text
            .iter()
            .map(|r| {
                let marks: Vec<&str> = r
                    .marks
                    .iter()
                    .map(|m| match m.1 {
                        Mark::Emph(_) => "i",
                        Mark::Strong(_) => "b",
                        Mark::Link { .. } => "link",
                        Mark::Image { .. } => "img",
                    })
                    .collect();
                match &r.piece {
                    Piece::Text(t) => format!(
                        "{t:?}{}",
                        if marks.is_empty() {
                            String::new()
                        } else {
                            format!("{{{}}}", marks.join(","))
                        }
                    ),
                    other => format!("{other:?}"),
                }
            })
            .collect::<Vec<_>>()
            .join(" + ");
        let kind = match &row.kind {
            RowKind::Item { list, task, .. } => format!(
                "{}{}",
                if list.ordered { "numbered" } else { "bullet" },
                task.map_or("", |t| if t { " [x]" } else { " [ ]" })
            ),
            k => format!("{k:?}"),
        };
        let _ = writeln!(
            out,
            "  {:>2} {}{kind}: {text}",
            row.id,
            "  ".repeat(row.depth)
        );
    }
    let _ = writeln!(
        out,
        "--- normalised Markdown:\n{}--- HTML:\n{}",
        to_markdown(&doc),
        to_html(&doc)
    );
    assert_eq!(doc[0].span, Span { start: 0, end: 17 });
    assert_eq!(
        &src[doc[3].span.start..doc[3].span.end],
        "```rust\nfn main() {}\n```"
    );
    round_trip(src).unwrap();
    out
}
