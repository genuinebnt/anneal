//! RECIPE 611 (interview): binary-tree interview questions in Rust (Option<Box<Tree>>, Option<Rc<RefCell<Tree>>>, Weak parents, arenas).
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode trees), parsers/ASTs, any recursive data structure, ordered maps (BST) and tree serialisation.   Run: cargo run --release -p cb-binary-trees-in-rust
//! COMMON USES: traversals, depth/diameter/balance, BST validation and updates, LCA, serialisation, ASTs and file-system trees.
//! Read: https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/ , https://rust-unofficial.github.io/too-many-lists/ ,
//! https://interviewing.io/rust-interview-questions , https://www.techinterviewhandbook.org/grind75
//!
//! QUESTION BANK
//! Q1. Inorder, preorder and postorder traversal: recursive, iterative with an explicit stack, and Morris (O(1) space). [Easy] [asked: very common]
//! Q2. Level-order, zigzag level-order and right-side view of a binary tree. [Medium] [asked: very common]
//! Q3. Maximum depth and minimum depth of a binary tree. [Easy] [asked: very common]
//! Q4. Invert (mirror) a binary tree, recursively and iteratively. [Easy] [asked: very common]
//! Q5. Same tree, symmetric tree and subtree of another tree. [Easy] [asked: very common]
//! Q6. Is a binary tree height-balanced? Do it in one pass, O(n). [Easy] [asked: very common]
//! Q7. Diameter of a binary tree and the maximum path sum (any node to any node). [Hard] [asked: very common]
//! Q8. Path sum I (does a root-to-leaf path sum to target) and Path sum II (return all such paths). [Medium] [asked: common]
//! Q9. Validate a binary search tree (bounds, not parent-only checks; also via inorder). [Medium] [asked: very common]
//! Q10. Kth smallest element in a BST. [Medium] [asked: very common]
//! Q11. Lowest common ancestor of two nodes: general binary tree and BST. [Medium] [asked: very common]
//! Q12. Insert into and delete from a BST (three delete cases). [Medium] [asked: very common]
//! Q13. Serialize and deserialize a binary tree. [Hard] [asked: common]
//! Q14. Construct a binary tree from preorder and inorder traversals. [Medium] [asked: very common]
//! Q15. Convert a sorted array (or sorted list) to a height-balanced BST. [Easy] [asked: common]
//! Q16. Flatten a binary tree to a linked list in preorder, in place. [Medium] [asked: common]
//! Q17. Count the nodes of a complete binary tree in better than O(n) (O(log^2 n)). [Medium] [asked: common]
//! Q18. Convert a binary tree to a circular doubly linked list in inorder (reuse the pointers). [Medium] [asked: occasional]
//! Q19. Vertical order traversal of a binary tree. [Hard] [asked: common]
//! Q20. Recover a BST in which exactly two nodes were swapped. [Hard] [asked: occasional]
//! Q21. Rust: which borrow-checker patterns do recursive Option<Box<Tree>> functions use (as_ref, as_deref, map, &mut cursor)? [Medium] [asked: common]
//! Q22. Rust: LeetCode's Option<Rc<RefCell<TreeNode>>>: how do you traverse and mutate it, what is Rc::clone vs a deep copy, and why does a double borrow_mut panic? [Medium] [asked: very common]
//! Q23. Rust: how do you give tree nodes parent pointers without leaking (Rc + Weak)? [Hard] [asked: common]
//! Q24. Rust: a degenerate tree 100,000 levels deep: what overflows the stack and how do iterative versions fix it? [Medium] [asked: common]

// Read the modules in this order: corpus (the tree type, builders, oracles and random trees every question shares),
// then the questions in their order: traversals (Q1-Q4), paths_and_shapes (Q5-Q8), search_trees (Q9-Q12),
// serialize_and_rebuild (Q13-Q17), harder (Q18-Q20) and rust_ownership (Q21-Q24). The checks live apart, in
// checks/, one file per question module: each `qN()` compares the answers with an oracle on seeded random trees.
pub mod checks; // one qN() per question; the binary and the tests both run them
mod corpus; // the Option<Box<Tree>> type, builders, oracles, the arena view and random trees
mod harder; // Q18-Q20: tree to circular list, vertical order, recover a swapped BST
mod paths_and_shapes; // Q5-Q8: same/symmetric/subtree, balance, diameter and max path sum, path sums
mod rust_ownership; // Q21-Q24: borrow patterns, Rc<RefCell<_>>, Weak parents, deep trees
mod search_trees; // Q9-Q12: validate, kth smallest, LCA, insert and delete
mod serialize_and_rebuild; // Q13-Q17: serialize, build from traversals, sorted to BST, flatten, count
mod traversals; // Q1-Q4: walks, level order, depth, invert

pub use checks::{
    q1, q2, q3, q4, q5, q6, q7, q8, q9, q10, q11, q12, q13, q14, q15, q16, q17, q18, q19, q20, q21,
    q22, q23, q24,
};
