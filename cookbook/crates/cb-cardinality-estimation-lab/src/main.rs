//! The binary: runs every check, in the order of the old single file. Each check prints its tables as it goes, and a
//! failed check panics, so the binary exits with an error.

use cardinality_estimation_lab::checks::*;

fn main() {
    let lab = build_lab();
    check_wander_unbiased(&lab);
    let model = check_qerror(&lab);
    check_plan_regret(&lab, &model);
    println!("\nall cardinality lab checks passed");
}
