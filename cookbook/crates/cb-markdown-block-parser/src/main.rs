//! The demo: runs every check (the same ones `cargo test` runs) and prints what they counted, then shows one document
//! as a flat block list, as normalised Markdown and as HTML.   Run: cargo run --release -p cb-markdown-block-parser

use markdown_block_parser::checks::{
    demo, fuzz_never_panics, pathological_inputs, round_trip_property, spec_examples,
};

fn main() {
    println!("Spec examples");
    let n = spec_examples();
    println!("  {n} spec 0.31.2 examples render exactly");
    println!("Round trip");
    let (blocks, rows) = round_trip_property();
    println!(
        "  parse(print(parse(x))) == parse(x), fixed-point printing and lossless flat form on 2000 random documents ({blocks} top blocks, {rows} flat rows)"
    );
    println!("Fuzz");
    let bytes_total = fuzz_never_panics();
    println!(
        "  20000 random byte strings ({bytes_total} bytes): no panic, spans in range, flat form lossless"
    );
    println!("No quadratic blowup");
    let (families, growth, worst) = pathological_inputs();
    println!(
        "  {families} pathological families at 8k and 32k bytes: steps per byte grow at most {growth:.2}x ({worst})"
    );
    print!("{}", demo());
    println!("OK");
}
