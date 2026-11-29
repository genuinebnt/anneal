//! The report: the kernel's programs, holes, then the differential tests on one seeded generator, all on one big
//! thread (the hole store is per thread, as in the original).
//! Run: cargo run --release -p cb-dependent-types-nbe

use dependent_types_nbe::checks::{self, Rng};

fn main() {
    checks::on_check_stack(|| {
        let mut r = Rng::new(checks::SEED);
        print!("{}", checks::test_programs());
        print!("{}", checks::test_holes_and_scope());
        print!("{}", checks::test_nbe_vs_naive(&mut r));
        print!("{}", checks::test_conversion(&mut r));
        println!("all dependent type checks passed");
    });
}
