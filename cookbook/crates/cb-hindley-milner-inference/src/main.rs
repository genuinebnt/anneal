//! The report: principal types, rejections with their spans, then the fuzz on one seeded generator.
//! Run: cargo run --release -p cb-hindley-milner-inference

use hindley_milner_inference::checks::{self, Rng};

fn main() {
    print!("{}", checks::principal_types());
    print!("{}", checks::rejections());
    checks::runs();
    print!("{}", checks::fuzz(&mut Rng::new(checks::SEED)));
    println!("all assertions passed");
}
