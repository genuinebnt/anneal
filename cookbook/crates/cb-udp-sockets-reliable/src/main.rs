//! The report: Part 1 on real loopback sockets, then Part 2's three protocols over a simulated lossy channel (the same
//! checks `cargo test` runs).

fn main() {
    udp_sockets_reliable::checks::run(&mut |line| println!("{line}"));
    println!("udp_sockets_reliable: all checks passed");
}
