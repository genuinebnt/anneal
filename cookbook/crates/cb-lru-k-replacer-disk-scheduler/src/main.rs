//! The binary: runs every check, in the order of the old single file. Each check prints its lines as it goes, and a
//! failed check panics, so the binary exits with an error.

use lru_k_replacer_disk_scheduler::checks::*;

fn main() {
    check_replacer();
    check_scheduler();
    check_pool_semantics();
    check_hit_ratio();
    let (ratio, writes, _) = check_concurrency();
    assert!(writes > 5000 && ratio > 0.0);
    println!("all LRU-K / disk scheduler / buffer pool checks passed");
}
