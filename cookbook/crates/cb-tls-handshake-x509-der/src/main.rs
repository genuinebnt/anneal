//! The demo: runs every check bottom up (the same ones `cargo test` runs) and prints what each one found: the three
//! certificates, the derived traffic secrets and how each tampering failed.   Run: cargo run --release -p cb-tls-handshake-x509-der

use tls_handshake_x509_der::checks;

fn main() {
    println!("{}", checks::der_round_trips());
    println!("{}", checks::time_and_names());
    println!("{}", checks::key_schedule());
    checks::certificates().iter().for_each(|l| println!("{l}"));
    println!("{}", checks::chain_validation());
    println!("{}", checks::bit_flips());
    checks::handshakes().iter().for_each(|l| println!("{l}"));
    println!("{}", checks::fuzz());
    println!("tls_handshake_x509_der: all checks passed");
}
