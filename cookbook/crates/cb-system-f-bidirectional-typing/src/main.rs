//! The report: every check in the old order, on one seeded generator, on a big stack.
//! Run: cargo run --release -p cb-system-f-bidirectional-typing

use system_f_bidirectional_typing::checks::{self, Rng};

fn main() {
    checks::on_check_stack(|| {
        let mut r = Rng::new(checks::SEED);
        print!("{}", checks::demo_and_suites());
        print!("{}", checks::parse_roundtrip(&mut r));
        print!("{}", checks::subtyping(&mut r));
        print!("{}", checks::preservation(&mut r));
        print!("{}", checks::differential(&mut r));
        print!("{}", checks::free_theorems(&mut r));
        print!("{}", checks::liskov(&mut r));
        println!("all System F / bidirectional checks passed");
    });
}
