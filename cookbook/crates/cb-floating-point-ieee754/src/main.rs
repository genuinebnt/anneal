//! The report: runs every section's checks in order (the same ones `cargo test` runs) and prints what each found.

fn main() {
    floating_point_ieee754::checks::run(&mut |line| println!("{line}"));
    println!("all IEEE 754 checks passed");
}
