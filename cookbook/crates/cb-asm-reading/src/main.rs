//! Side-by-side assembly of the kernels. `cargo run --release -p cb-asm-reading [function...]`.

use asm_reading::{ALL, SOURCE, Target, available, compile, function};

fn show(name: &str, variants: &[(String, Option<Vec<String>>)]) {
    println!("\n== {name} ==");
    for (label, body) in variants {
        match body {
            Some(b) => {
                println!("-- {label} ({} instructions)", b.len());
                for l in b.iter().take(24) {
                    println!("    {l}");
                }
                if b.len() > 24 {
                    println!("    ... {} more", b.len() - 24);
                }
            }
            None => println!("-- {label}: not available"),
        }
    }
}

fn main() {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let names = ["k_add", "k_index_scaled", "k_sum", "k_max_branchy", "k_clamp", "k_mul_wide", "k_popcount", "k_div_const", "k_load_relaxed", "k_load_acquire", "k_store_release", "k_store_seqcst", "k_fetch_add", "k_cas"];
    let have = available();
    for t in ALL {
        if !have.contains(&t) {
            eprintln!("skipping {}: standard library not installed", t.triple());
        }
    }
    let asm: Vec<(Target, String)> = have.iter().map(|&t| (t, compile(SOURCE, t, &[]).expect("compile"))).collect();
    for name in names.iter().filter(|n| wanted.is_empty() || wanted.iter().any(|w| w == *n)) {
        let v: Vec<_> = asm.iter().map(|(t, a)| (t.triple().to_string(), function(a, name))).collect();
        show(name, &v);
    }
    // The same function, different flags.
    let extras: [(&str, Target, &[&str]); 4] = [
        ("k_popcount", Target::X86Linux, &["-C", "target-cpu=x86-64-v2"]),
        ("k_fetch_add", Target::ArmLinux, &["-C", "target-feature=+lse"]),
        ("k_cas", Target::ArmLinux, &["-C", "target-feature=+lse"]),
        ("k_cas", Target::ArmLinux, &["-C", "target-feature=-outline-atomics"]),
    ];
    for (name, t, flags) in extras {
        if !have.contains(&t) || !(wanted.is_empty() || wanted.iter().any(|w| w == name)) {
            continue;
        }
        let a = compile(SOURCE, t, flags).expect("compile");
        show(&format!("{name} with {}", flags.join(" ")), &[(t.triple().to_string(), function(&a, name))]);
    }
    println!("\nhand-written: popcount(0xF0F0) = {}, add128((MAX, 0), (1, 0)) = {:?}", asm_reading::handwritten::popcount(0xF0F0), asm_reading::handwritten::add128((u64::MAX, 0), (1, 0)));
}
