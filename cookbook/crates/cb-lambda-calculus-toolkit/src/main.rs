//! The report: every check in the old order, on one seeded generator, on a big stack.
//! Run: cargo run --release -p cb-lambda-calculus-toolkit

use lambda_calculus_toolkit::checks::{self, Rng};

fn main() {
    // deep terms and recursion: run on a generous stack
    checks::on_check_stack(|| {
        let mut r = Rng::new(checks::SEED);
        print!("{}", checks::demo_substitution());
        print!("{}", checks::parse_print(&mut r));
        print!("{}", checks::alpha_and_db(&mut r));
        print!("{}", checks::demo_strategies());
        print!("{}", checks::named_vs_db(&mut r));
        print!("{}", checks::church_rosser(&mut r));
        print!("{}", checks::machines(&mut r));
        print!("{}", checks::encodings());
        print!("{}", checks::cbv_and_fix());
        print!("{}", checks::combinators(&mut r));
        println!("all lambda calculus checks passed");
    });
}
