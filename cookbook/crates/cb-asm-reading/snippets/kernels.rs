// Fourteen small functions. Each isolates one thing that differs between instruction sets. They are compiled for four
// targets with `rustc --emit asm`; nothing here is run on those targets, so this file is also valid on the host.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[no_mangle]
pub fn k_add(a: u64, b: u64) -> u64 {
    a.wrapping_add(b)
}

#[no_mangle]
pub fn k_index_scaled(v: &[u32], i: usize) -> u32 {
    v[i]
}

#[no_mangle]
pub fn k_sum(v: &[u32]) -> u32 {
    v.iter().fold(0u32, |a, &b| a.wrapping_add(b))
}

#[no_mangle]
pub fn k_max_branchy(a: i64, b: i64) -> i64 {
    if a > b { a } else { b }
}

#[no_mangle]
pub fn k_clamp(x: i32, lo: i32, hi: i32) -> i32 {
    x.max(lo).min(hi)
}

#[no_mangle]
pub fn k_mul_wide(a: u64, b: u64) -> u128 {
    a as u128 * b as u128
}

#[no_mangle]
pub fn k_popcount(x: u64) -> u32 {
    x.count_ones()
}

#[no_mangle]
pub fn k_div_const(x: u32) -> u32 {
    x / 10
}

#[no_mangle]
pub fn k_load_relaxed(a: &AtomicU32) -> u32 {
    a.load(Ordering::Relaxed)
}

#[no_mangle]
pub fn k_load_acquire(a: &AtomicU32) -> u32 {
    a.load(Ordering::Acquire)
}

#[no_mangle]
pub fn k_store_release(a: &AtomicU32, v: u32) {
    a.store(v, Ordering::Release)
}

#[no_mangle]
pub fn k_store_seqcst(a: &AtomicU32, v: u32) {
    a.store(v, Ordering::SeqCst)
}

#[no_mangle]
pub fn k_fetch_add(a: &AtomicU64, v: u64) -> u64 {
    a.fetch_add(v, Ordering::Relaxed)
}

#[no_mangle]
pub fn k_cas(a: &AtomicU32, old: u32, new: u32) -> bool {
    a.compare_exchange(old, new, Ordering::AcqRel, Ordering::Acquire).is_ok()
}
