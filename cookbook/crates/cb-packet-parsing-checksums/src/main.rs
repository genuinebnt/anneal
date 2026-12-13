//! The demo: runs every check in order (the same ones `cargo test` runs) and prints what each one found, including a
//! tcpdump-style summary of the synthetic capture and its flow table.   Run: cargo run --release -p cb-packet-parsing-checksums

fn main() {
    packet_parsing_checksums::checks::run(&mut |line| println!("{line}"));
    println!("packet_parsing_checksums: all checks passed");
}
