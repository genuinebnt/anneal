//! The demo: runs every check (the same ones `cargo test` runs) and prints what they found, then the comparison table.
//!   Run: cargo run --release -p cb-expression-parsing-three-ways

use std::time::Instant;

use expression_parsing_three_ways::on_check_stack;

use expression_parsing_three_ways::checks::{
    bench, check_depth_and_size, check_error_spans, check_fuzz, check_random, check_recovery,
    check_tables, demo,
};

fn main() {
    // Big stack: the reference evaluator, `full` and Drop are recursive on purpose (they are not what we are testing).
    let t0 = Instant::now();
    on_check_stack(|| {
        print!("{}", demo());
        check_tables();
        println!("\n-- precedence/associativity tables: 21 examples x 4 methods agree");
        println!("{}", check_error_spans());
        println!();
        print!("{}", check_recovery());
        let (ok, err) = check_random(5000);
        println!(
            "\nrandom: 5000 grammar-generated expressions parse identically in 4 methods, round-trip, eval == RPN ({ok} evaluated, {err} same-error)"
        );
        assert!(ok > 1500, "too few successful evaluations to be meaningful");
        let (total, acc, rej) = check_fuzz(5000);
        println!(
            "fuzz: {total} mutated strings, no panics, 4 methods agree ({acc} accepted, {rej} rejected, spans in range)"
        );
        assert_eq!(total, 20_000);
        println!("{}", check_depth_and_size());
        print!("{}", bench());
    });
    println!("\nall assertions passed in {:.2?}", t0.elapsed());
}
