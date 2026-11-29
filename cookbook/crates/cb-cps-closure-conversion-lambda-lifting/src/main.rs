//! The report: every demo and check in the old order, on a big stack.
//! Run: cargo run --release -p cb-cps-closure-conversion-lambda-lifting

use cps_closure_conversion_lambda_lifting::checks::{self, Rng};

fn main() {
    checks::on_check_stack(|| {
        print!("{}", checks::demo_pipeline());
        print!("{}", checks::demo_hygiene());
        print!("{}", checks::demo_tail_calls());
        print!("{}", checks::demo_checkpoint());
        let mut rng = Rng::new(checks::SEED);
        print!("{}", checks::check_free_vars(&mut rng));
        print!("{}", checks::random_programs(&mut rng));
        println!("all CPS / closure conversion / lifting checks passed");
    });
}
