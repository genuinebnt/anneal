//! The binary: runs every check, in the order of the old single file. Each check prints its lines or table as it goes,
//! and a failed check panics, so the binary exits with an error.

use storage_models_nsm_dsm_pax::checks::*;

fn main() {
    let lab = build_layouts();
    let costs = check_oracle(&lab);
    check_winners(&costs);
    check_materialisation(&lab);
    check_dictionary(&lab);
    println!("\nall storage-model checks passed");
}
