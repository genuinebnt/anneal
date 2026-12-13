//! Writes 10,000 records one way and prints how many system calls the wrapper counted, so that `strace -c` can be run on the
//! same binary and compared: `strace -f -c -e trace=write,writev target/release/examples/count per`.
use io_amortization::syscalls::*;

fn main() {
    let way = match std::env::args().nth(1).as_deref() {
        Some("per") => WriteWay::PerRecord,
        Some("buf8") => WriteWay::Buffered8K,
        Some("buf64") => WriteWay::Buffered64K,
        Some("vec") => WriteWay::Vectored64,
        _ => WriteWay::OneBigWrite,
    };
    let path = std::env::temp_dir().join("cb-io-count");
    let calls = write_records(&path, 10_000, way).unwrap();
    std::fs::remove_file(path).ok();
    println!("{way:?}: counted {calls} calls");
}
