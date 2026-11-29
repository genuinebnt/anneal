//! The Peritext essay's examples as two-replica scenarios, plus the shared-boundary, paragraph-start and
//! deleted-anchor cases.

use std::fmt::Write as _;

use crate::model::{Id, Kind, MarkKind};
use crate::replica::Replica;
use crate::tree::Parent;

pub(crate) fn pair() -> (Replica, Replica) {
    (Replica::new(1), Replica::new(2))
}
pub(crate) fn sync(a: &mut Replica, b: &mut Replica) {
    let (la, lb) = (a.log.clone(), b.log.clone());
    la.iter().for_each(|o| b.receive(o));
    lb.iter().for_each(|o| a.receive(o));
    assert_eq!(
        a.doc.render_html(),
        b.doc.render_html(),
        "replicas must converge"
    );
}
pub(crate) fn base_doc(text: &str) -> (Replica, Replica, Id) {
    let (mut a, mut b) = pair();
    let (_, blk) = a.new_block(Parent::Root, 0, Kind::Paragraph);
    a.insert_text(blk, 0, text);
    sync(&mut a, &mut b);
    (a, b, blk)
}
pub(crate) fn html_of(r: &Replica) -> String {
    r.doc.render_html()
}
/// The numbered examples of the Peritext essay, with its sentences. (5 and 7 need colours and comments, which this model does not have.)
pub fn peritext_scenarios() -> String {
    let mut report = String::new();
    const S: &str = "The fox jumped.";
    let check = |a: &Replica, b: &Replica, want: &str, ex: &str| {
        assert_eq!(html_of(a), want, "Peritext {ex}");
        assert_eq!(html_of(b), want, "Peritext {ex} (second replica)");
    };
    // Example 1: concurrent plain-text insertions stay where they were typed.
    let (mut a, mut b, blk) = base_doc(S);
    a.insert_text(blk, 4, "quick ");
    b.insert_text(blk, 14, " over the dog");
    sync(&mut a, &mut b);
    check(
        &a,
        &b,
        "<p>The quick fox jumped over the dog.</p>",
        "example 1",
    );
    // Example 2: Alice bolds the sentence while Bob inserts a word: the new word is bold too.
    let (mut a, mut b, blk) = base_doc(S);
    a.mark(blk, 0, 15, MarkKind::Bold, None, false);
    b.insert_text(blk, 4, "brown ");
    sync(&mut a, &mut b);
    check(
        &a,
        &b,
        "<p><strong>The brown fox jumped.</strong></p>",
        "example 2",
    );
    // Example 3: overlapping bold: the union is bold.
    let (mut a, mut b, blk) = base_doc(S);
    a.mark(blk, 0, 7, MarkKind::Bold, None, false); // "The fox"
    b.mark(blk, 4, 15, MarkKind::Bold, None, false); // "fox jumped."
    sync(&mut a, &mut b);
    check(
        &a,
        &b,
        "<p><strong>The fox jumped.</strong></p>",
        "example 3",
    );
    // Example 4: overlapping bold and italic: the overlap has both.
    let (mut a, mut b, blk) = base_doc(S);
    a.mark(blk, 0, 7, MarkKind::Bold, None, false);
    b.mark(blk, 4, 15, MarkKind::Italic, None, false);
    sync(&mut a, &mut b);
    check(
        &a,
        &b,
        "<p><strong>The </strong><strong><em>fox</em></strong><em> jumped.</em></p>",
        "example 4",
    );
    // Example 6: Alice bolds all, then un-bolds "fox jumped."; Bob bolds "jumped.". "jumped." is a real conflict: either answer is
    // allowed but all replicas must pick the same one. Here Alice's un-bold has the newer stamp (it is her second op).
    let (mut a, mut b, blk) = base_doc(S);
    a.mark(blk, 0, 15, MarkKind::Bold, None, false);
    a.mark(blk, 4, 15, MarkKind::Bold, None, true);
    b.mark(blk, 8, 15, MarkKind::Bold, None, false);
    sync(&mut a, &mut b);
    check(
        &a,
        &b,
        "<p><strong>The </strong>fox jumped.</p>",
        "example 6",
    );
    // Examples 8 and 9: text typed before a span stays out; text typed after it joins bold but not a link.
    for (kind, value, want) in [
        (
            MarkKind::Bold,
            None,
            "<p>The quick <strong>fox jumped over the dog</strong>.</p>",
        ),
        (
            MarkKind::Link,
            Some("http://x"),
            "<p>The quick <a href=\"http://x\">fox jumped</a> over the dog.</p>",
        ),
    ] {
        let (mut a, mut b, blk) = base_doc(S);
        a.mark(blk, 4, 14, kind, value, false); // "fox jumped"
        sync(&mut a, &mut b);
        a.insert_text(blk, 4, "quick ");
        a.insert_text(blk, 20, " over the dog");
        sync(&mut a, &mut b);
        check(&a, &b, want, "examples 8/9");
    }
    // Essay, same section: a link and a bold span that end on the same character: later text is bold but not linked.
    // At the START of a paragraph there is no preceding character, so text typed there takes the following character's bold (never its link).
    let (mut a, mut b, blk) = base_doc("fox now");
    a.mark(blk, 0, 3, MarkKind::Bold, None, false);
    a.mark(blk, 0, 3, MarkKind::Link, Some("http://x"), false);
    sync(&mut a, &mut b);
    b.insert_text(blk, 3, "es"); // at the end boundary
    b.insert_text(blk, 0, ">"); // at the start of the paragraph
    sync(&mut a, &mut b);
    check(
        &a,
        &b,
        "<p><strong>&gt;</strong><a href=\"http://x\"><strong>fox</strong></a><strong>es</strong> now</p>",
        "shared boundary + paragraph start",
    );
    // Deleting the characters a mark is anchored to: the remaining marked text keeps its mark (anchors point at tombstones).
    let (mut a, mut b, blk) = base_doc("0123456789");
    a.mark(blk, 2, 8, MarkKind::Italic, None, false);
    sync(&mut a, &mut b);
    b.delete_text(blk, 1, 3); // removes '1','2','3' (including the first marked chars)
    a.insert_text(blk, 5, "X");
    sync(&mut a, &mut b);
    check(&a, &b, "<p>0<em>4X567</em>89</p>", "deleted anchors");
    writeln!(report,
        "  Peritext essay examples 1, 2, 3, 4, 6, 8, 9 + shared-boundary, paragraph-start and deleted-anchor cases OK"
    ).unwrap();
    report
}
