//! The demo: runs every check (the same ones `cargo test` runs) in the old order and prints the report, ending with the
//! table of which technique handles which grammar class.   Run: cargo run --release -p cb-parser-generators-lr-peg-earley

use parser_generators_lr_peg_earley::checks;

fn main() {
    checks::first_follow();
    checks::lr_tables();
    checks::precedence();
    checks::conflicts();
    checks::earley_ambiguity();
    checks::earley_work();
    checks::peg_packrat();
    checks::peg_lookahead();
    let agreement = checks::engines_agree();
    checks::summary(agreement.peg_missed);
    println!(
        "all assertions passed ({} random strings x 3 engines + exhaustive and structural checks)",
        agreement.total
    );
}
