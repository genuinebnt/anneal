//! The report: builds every index on seeded data, checks it against brute force (the same checks `cargo test` runs),
//! and prints how much work each query did.

fn main() {
    spatial_search_structures::checks::run(&mut |line| println!("{line}"));
    println!("OK");
}
