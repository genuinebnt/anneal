//! The report: runs every check in order (the same ones `cargo test` runs) and prints what each one found.

fn main() {
    decimal_fixed_point_money::checks::run(&mut |line| println!("{line}"));
    println!("all money checks passed");
}
