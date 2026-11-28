//! Every question's check, one test each. The checks live next to their answers (`qN` in `src/*.rs`), because the
//! binary runs them too. Each compares the answers with an oracle on seeded random trees, so a failure names the
//! question.

use binary_trees_in_rust as bt;

#[test]
fn q1_traversals_recursive_iterative_and_morris_agree() {
    bt::q1();
}

#[test]
fn q2_level_order_zigzag_and_right_view() {
    bt::q2();
}

#[test]
fn q3_max_and_min_depth() {
    bt::q3();
}

#[test]
fn q4_invert_recursive_and_iterative() {
    bt::q4();
}

#[test]
fn q5_same_symmetric_and_subtree() {
    bt::q5();
}

#[test]
fn q6_balanced_in_one_pass_matches_the_naive_check() {
    bt::q6();
}

#[test]
fn q7_diameter_and_max_path_sum() {
    bt::q7();
}

#[test]
fn q8_path_sum_one_and_two() {
    bt::q8();
}

#[test]
fn q9_validate_bst_with_bounds_not_parent_checks() {
    bt::q9();
}

#[test]
fn q10_kth_smallest_in_a_bst() {
    bt::q10();
}

#[test]
fn q11_lowest_common_ancestor_general_and_bst() {
    bt::q11();
}

#[test]
fn q12_bst_insert_and_three_delete_cases() {
    bt::q12();
}

#[test]
fn q13_serialize_and_deserialize_round_trip() {
    bt::q13();
}

#[test]
fn q14_build_from_preorder_and_inorder() {
    bt::q14();
}

#[test]
fn q15_sorted_values_to_a_balanced_bst() {
    bt::q15();
}

#[test]
fn q16_flatten_to_a_preorder_list_in_place() {
    bt::q16();
}

#[test]
fn q17_count_a_complete_tree_in_log_squared_steps() {
    bt::q17();
}

#[test]
fn q18_tree_to_circular_doubly_linked_list() {
    bt::q18();
}

#[test]
fn q19_vertical_order() {
    bt::q19();
}

#[test]
fn q20_recover_a_bst_with_two_swapped_values() {
    bt::q20();
}

#[test]
fn q21_borrow_patterns_over_option_box() {
    bt::q21();
}

#[test]
fn q22_rc_refcell_tree_matches_the_box_tree() {
    bt::q22();
}

#[test]
fn q23_weak_parent_links_find_lca_without_leaks() {
    bt::q23();
}

#[test]
fn q24_iterative_code_survives_a_100k_deep_tree() {
    bt::q24();
}
