//! The report: runs every experiment in order (the same ones `cargo test` runs) and prints its tables and cwnd plots.

fn main() {
    tcp_congestion_control_sim::checks::run(&mut |line| println!("{line}"));
    println!("tcp_congestion_control_sim: all checks passed");
}
