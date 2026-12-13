//! The checks. The binary and the tests both run them, and a failed check panics with the old message.

use crate::Rng;
use crate::checks::workload::{check_undo_all, gen_sequence, run_actions};
use crate::command::CommandEditor;
use crate::memento::MementoEditor;
use crate::ops::{Action, Editor, Op};
use crate::piece::PieceEditor;
use crate::rope::PersistentEditor;
use crate::tree::TreeEditor;

mod demos; // the sharing demo, the branching demo and the memory report
mod model; // the oracle: every state on the line of history
mod workload; // random actions and how to replay them

pub use demos::{demo_sharing, demo_tree_branching, memory_report};

const INITIAL: &str = "the quick brown fox";

fn make(kind: usize, initial: &str) -> Box<dyn Editor> {
    match kind {
        0 => Box::new(CommandEditor::new(initial)),
        1 => Box::new(MementoEditor::new(initial)),
        2 => Box::new(PersistentEditor::new(initial)),
        3 => Box::new(PieceEditor::new(initial)),
        _ => Box::new(TreeEditor::new(initial)),
    }
}

const KINDS: usize = 5;

pub fn property_tests() {
    let (mut total_actions, mut coalesced_runs) = (0usize, 0usize);
    for seed in 1..=20_000u64 {
        let mut rng = Rng::new(seed);
        let (actions, expected) = gen_sequence(&mut rng, 40, INITIAL);
        total_actions += actions.len();
        for kind in 0..KINDS {
            let mut ed = make(kind, INITIAL);
            run_actions(ed.as_mut(), &actions, &expected);
            check_undo_all(ed.as_mut(), INITIAL);
        }
        // coalescing really happened: fewer undo steps than edits
        let edits = actions
            .iter()
            .filter(|a| matches!(a, Action::Edit(_)))
            .count();
        let mut cmd = CommandEditor::new(INITIAL);
        run_actions(&mut cmd, &actions, &expected);
        coalesced_runs += (cmd.undo.len() + cmd.redo.len() < edits) as usize;
    }
    println!(
        "20000 sequences x 5 designs ({total_actions} actions per design): all equal to the model, undo/redo identity holds"
    );
    assert!(
        coalesced_runs > 5000,
        "typing bursts must coalesce in many sequences"
    );
}

/// the tree keeps EVERY state: record the text of each node when created, then visit all of them in random order
pub fn tree_never_loses_states() {
    let (mut branches, mut checked) = (0, 0);
    for seed in 1..=2000u64 {
        let mut rng = Rng::new(seed ^ 0x7777);
        let (actions, _) = gen_sequence(&mut rng, 60, INITIAL);
        let mut t = TreeEditor::new(INITIAL);
        let mut recorded: Vec<String> = vec![INITIAL.to_owned()];
        for a in &actions {
            match a {
                Action::Edit(op) => t.edit(op),
                Action::Undo => {
                    t.undo();
                }
                Action::Redo => {
                    t.redo();
                }
                Action::Probe => {
                    if t.undo() {
                        t.redo();
                    }
                }
            }
            recorded.resize(t.nodes.len(), String::new());
            if matches!(a, Action::Edit(_)) {
                recorded[t.cur] = t.text(); // a coalesced burst keeps extending this node, so refresh it
            }
        }
        branches += t.nodes.iter().filter(|n| n.children.len() > 1).count();
        // visit every node, in a shuffled order, from wherever we currently are
        let mut order: Vec<usize> = (0..t.nodes.len()).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        for n in order {
            t.goto(n);
            assert_eq!(
                t.text(),
                recorded[n],
                "state of node {n} was lost (seed {seed})"
            );
            checked += 1;
        }
    }
    println!(
        "undo tree: {checked} states revisited across 2000 histories ({branches} branch points): none lost"
    );
    assert!(branches > 500, "undo-then-edit must create branches");
}

pub fn typing_is_one_undo_step() {
    // coalescing, concretely: typing "hello" is ONE undo step in every design
    for kind in 0..KINDS {
        let mut ed = make(kind, "");
        for (i, c) in "hello".chars().enumerate() {
            ed.edit(&Op::Insert {
                pos: i,
                text: c.to_string(),
            });
        }
        assert_eq!(ed.text(), "hello");
        assert!(
            ed.undo() && ed.text().is_empty(),
            "{}: one undo removes the whole burst",
            ed.name()
        );
        assert!(!ed.undo());
        assert!(ed.redo() && ed.text() == "hello");
    }
    println!("typing 'hello' char by char is one undo step in all five designs");
}
