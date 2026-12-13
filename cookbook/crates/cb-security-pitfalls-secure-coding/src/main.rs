//! The report: runs every vulnerable/fixed pair in order and prints one line for each.   Run: cargo run --release -p cb-security-pitfalls-secure-coding

use security_pitfalls_secure_coding::checks;

fn main() {
    for (name, check) in checks::PAIRS {
        check();
        println!("  [attack works on vulnerable, inert on fixed] {name}");
    }
    println!("all 16 vulnerable/fixed pairs verified");
}
