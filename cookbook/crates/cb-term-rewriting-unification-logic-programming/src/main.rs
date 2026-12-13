//! The demo: runs the five sections' checks in order on one seeded generator (the same checks `cargo test` runs) and
//! prints their reports.   Run: cargo run --release -p cb-term-rewriting-unification-logic-programming

use term_rewriting_unification_logic_programming::checks::{self, Rng};
use term_rewriting_unification_logic_programming::on_big_stack;

fn real_main() {
    let mut rng = Rng::new(0x0826_C0DE_0000_0001);
    println!("== 1. unification ==");
    print!("{}", checks::unification(&mut rng));

    println!("\n== 2. term rewriting and Knuth-Bendix completion ==");
    print!("{}", checks::rewriting(&mut rng));

    println!("\n== 3. Prolog engine ==");
    print!("{}", checks::prolog(&mut rng));

    println!("\n== 4. miniKanren ==");
    print!("{}", checks::kanren(&mut rng));

    println!("\n== 5. Datalog ==");
    print!("{}", checks::datalog(&mut rng));
    println!("\nall assertions passed");
}

fn main() {
    // deep recursion in the SLD engine and the unifier: run on a thread with a big stack
    on_big_stack(real_main);
}
