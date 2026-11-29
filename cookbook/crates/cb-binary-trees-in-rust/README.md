# cb-binary-trees-in-rust

Twenty-four binary-tree interview questions, answered in Rust. Each answer is checked against a simple oracle on
thousands of seeded random trees.

This was once a single 2,000-line example file. It is now a crate, so you can read one group of questions at a time.
The answers and the checks are the same as before. `src/lib.rs` keeps the original header with the full question
bank.

Why a crate and not one file per topic? Every question uses the same plumbing: the tree type, the LeetCode-style
builder, the oracle traversals and the random trees. That is about 300 lines. As separate files, each topic would need
its own copy. As a crate, the plumbing lives once, in `src/corpus/`.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-binary-trees-in-rust    # run every question's check, one "Qn: ok" line each
cargo test --release -p cb-binary-trees-in-rust   # the same checks, one test each, plus unit tests
```

## Reading order

Start with the plumbing. It is short, and every question uses it.

| File | What it holds |
|---|---|
| `src/corpus/tree.rs` | The tree type `Option<Box<Tree>>` with an iterative `Drop`, the level-order builder `t(&[3, 9, 20, N, N, 15, 7])`, the recursive traversals used as oracles, and the index (arena) view. |
| `src/corpus/random.rs` | A seeded xorshift generator and random trees: balanced or skewed, with repeated or all-different values. |

Then the questions, in the order of the question bank. Each file holds the answers, with the question and its
approach in the comment above them.

| File | Questions |
|---|---|
| `src/traversals.rs` | Q1-Q4: inorder, preorder and postorder (recursive, with a stack, Morris), level order, depth, invert. |
| `src/paths_and_shapes.rs` | Q5-Q8: same, symmetric and subtree, height balance, diameter and maximum path sum, path sums. |
| `src/search_trees.rs` | Q9-Q12: validate a BST, kth smallest, lowest common ancestor, insert and delete. |
| `src/serialize_and_rebuild.rs` | Q13-Q17: serialize and deserialize, build from two traversals, sorted values to a balanced BST, flatten, count a complete tree. |
| `src/harder.rs` | Q18-Q20: a tree to a circular doubly linked list, vertical order, recover a BST with two swapped values. |
| `src/rust_ownership.rs` | Q21-Q24: borrow patterns, LeetCode's `Option<Rc<RefCell<TreeNode>>>`, `Weak` parent links, a 100,000-level tree. |

The checks have their own files, one for each question file, so you can read a question and then its check.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, and the random BSTs several of them use. |
| `src/checks/traversals.rs` | The checks of Q1-Q4. Each `qN()` compares the answers with an oracle on hand-written cases and on thousands of seeded random trees. |
| `src/checks/paths_and_shapes.rs` | The checks of Q5-Q8. |
| `src/checks/search_trees.rs` | The checks of Q9-Q12. |
| `src/checks/serialize_and_rebuild.rs` | The checks of Q13-Q17. |
| `src/checks/harder.rs` | The checks of Q18-Q20. |
| `src/checks/rust_ownership.rs` | The checks of Q21-Q24. |
| `tests/checks.rs` | One test for each question's check. |
| `src/main.rs` | The binary: runs every check and prints one line per question. |

Unit tests sit at the bottom of the module they test.

The modules form a chain. The question files use only `corpus`. The checks use the corpus and the answers, and
later checks reuse earlier answers as oracles: Q22 checks the `Rc<RefCell<_>>` versions against the `Box` versions
from Q1 to Q12, for example.

## Study it

`./study.sh binary_trees_in_rust --blank` copies the crate and turns the bodies of the answers into `todo!()`. It keeps
`src/corpus/` and `src/checks/`, so `cargo test` tells you which answers you still have to write.

## What is public

Only the checks are public: the `checks` module and `q1` to `q24`, which the binary and the tests call. Everything
else is private to its module, or `pub(crate)` when a check or a later module uses it.
