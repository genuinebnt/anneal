//! The public API, used the way a reader would: Markdown to HTML, Markdown to normalised Markdown, and the round trip.

use markdown_block_parser::checks::round_trip;
use markdown_block_parser::{normalize, to_html};

#[test]
fn markdown_becomes_html() {
    assert_eq!(
        to_html("# Hi\n\n- a\n- *b*\n"),
        "<h1>Hi</h1>\n<ul>\n<li>a</li>\n<li><em>b</em></li>\n</ul>\n"
    );
}

#[test]
fn reference_links_print_as_inline_links() {
    assert_eq!(normalize("[a][r]\n\n[r]: /u\n"), "[a](/u)\n");
}

#[test]
fn printing_keeps_the_meaning_of_a_document() {
    let src = "Title\n---\n\n> quote with `code`\n\n1. one\n2. two\n";
    assert_eq!(to_html(&normalize(src)), to_html(src));
    assert_eq!(round_trip(src), Ok(()));
}
