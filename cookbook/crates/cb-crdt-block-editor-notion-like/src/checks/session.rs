//! The scripted session: three people edit one page while one of them is offline.

use std::fmt::Write as _;

use crate::checks::net::Net;
use crate::doc::Op;
use crate::model::{Kind, MarkKind};
use crate::tree::Parent;

pub fn session() -> String {
    let mut report = String::new();
    writeln!(
        report,
        "Scripted session: Alice, Bob and Carol edit one page while Carol is offline"
    )
    .unwrap();
    let mut net = Net::new(3, 1);
    let (ops, title) = net.reps[0].new_block(Parent::Root, 0, Kind::Heading(1));
    let mut all = ops;
    all.extend(net.reps[0].insert_text(title, 0, "Trip plan"));
    let (o, list1) = net.reps[0].new_block(Parent::Root, 1, Kind::Bullet);
    all.extend(o);
    all.extend(net.reps[0].insert_text(list1, 0, "Book flights"));
    let (o, list2) = net.reps[0].new_block(Parent::Root, 2, Kind::Todo);
    all.extend(o);
    all.extend(net.reps[0].insert_text(list2, 0, "Pack bags"));
    net.broadcast(0, all);
    net.flush();
    // Carol goes offline: her edits are queued (not delivered) until the end.
    net.side = Some(vec![false, false, true]);
    let o = net.reps[2].insert_text(list1, 12, " (cheap!)");
    net.broadcast(2, o);
    let o: Vec<Op> = net.reps[2]
        .mark(list1, 0, 4, MarkKind::Bold, None, false)
        .into_iter()
        .collect();
    net.broadcast(2, o);
    let (o, sub) = net.reps[2].new_block(Parent::Block(list1), 0, Kind::Bullet);
    net.broadcast(2, o);
    let o = net.reps[2].insert_text(sub, 0, "Check airline sites");
    net.broadcast(2, o);
    // Alice and Bob: Alice moves the todo under the heading's list, Bob links a word and checks the todo.
    let o = vec![net.reps[0].move_block(list2, Parent::Block(list1), 0)];
    net.broadcast(0, o);
    let o: Vec<Op> = net.reps[1]
        .mark(
            list1,
            5,
            12,
            MarkKind::Link,
            Some("https://example.com/flights"),
            false,
        )
        .into_iter()
        .collect();
    net.broadcast(1, o);
    let o = vec![net.reps[1].set_attr(list2, "checked", "true")];
    net.broadcast(1, o);
    for _ in 0..40 {
        net.deliver_one();
    }
    writeln!(
        report,
        "--- Alice's view while Carol is offline (Markdown):\n{}",
        net.reps[0].doc.render_md()
    )
    .unwrap();
    net.flush();
    assert_eq!(net.reps[0].doc.render_md(), net.reps[2].doc.render_md());
    writeln!(
        report,
        "--- after Carol reconnects (Markdown, identical on all three):\n{}",
        net.reps[2].doc.render_md()
    )
    .unwrap();
    writeln!(report, "--- HTML:\n{}", net.reps[1].doc.render_html()).unwrap();
    assert!(net.reps[0].doc.render_md().contains("**Book**"));
    assert!(
        net.reps[0]
            .doc
            .render_md()
            .contains("[flights](https://example.com/flights)")
    );
    report
}
