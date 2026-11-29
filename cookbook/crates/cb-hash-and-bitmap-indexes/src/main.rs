//! The binary: runs every check, in the order of the old single file, with one seeded generator passed from check to
//! check. Each check prints its lines as it goes, and a failed check panics, so the binary exits with an error.

use hash_and_bitmap_indexes::checks::*;
use hash_and_bitmap_indexes::{Rng, SEED};

fn main() {
    let mut rng = Rng::new(SEED);
    check_extendible(&mut rng);
    check_linear(&mut rng);
    check_growth(&mut rng);

    println!();
    check_wah(&mut rng);
    check_queries(&mut rng);
    check_compression(&mut rng);
    println!("ok");
}
