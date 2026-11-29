//! The report: runs every check in the old order and prints what each one found.
//! Run: cargo run --release -p cb-stream-processing-windows

use stream_processing_windows::checks;

fn main() {
    print!("{}", checks::assigners_and_session_retraction());
    print!("{}", checks::event_vs_processing_time());
    println!();
    print!("{}", checks::in_bounds());
    print!("{}", checks::out_of_bounds());
    print!("{}", checks::mutations());
    print!("{}", checks::interval_join());
    print!("{}", checks::latency_completeness());
    print!("{}", checks::backpressure());
    println!("\nall stream_processing_windows checks passed");
}
