//! The demo: runs every check and demo (the same ones `cargo test` runs) in the old order, on a thread with a big stack
//! because the free monad recurses on the host stack.   Run: cargo run --release -p cb-algebraic-effects-handlers

use algebraic_effects_handlers::{checks, on_check_stack};

fn main() {
    on_check_stack(|| {
        checks::demo_effects();
        let trace = checks::demo_scheduler();
        checks::demo_composition_order();
        checks::demo_one_shot();
        let mut rng = checks::Rng::new(0x0813_EFFE_C75A_11D5);
        checks::demo_resumable_parser(&mut rng);
        checks::demo_rust_async(&trace);
        checks::test_agreement(&mut rng);
        checks::test_state_laws(&mut rng);
        println!("all algebraic effect checks passed");
    });
}
