//! One function per atomic operation and ordering. Compile for each target and read the result:
//! `rustc --crate-type=lib -O --emit asm --target <triple> -o out.s orderings.rs`
use std::sync::atomic::{fence, AtomicU64, Ordering::*};

#[no_mangle] pub fn load_relaxed(a: &AtomicU64) -> u64 { a.load(Relaxed) }
#[no_mangle] pub fn load_acquire(a: &AtomicU64) -> u64 { a.load(Acquire) }
#[no_mangle] pub fn load_seqcst(a: &AtomicU64) -> u64 { a.load(SeqCst) }
#[no_mangle] pub fn store_relaxed(a: &AtomicU64, v: u64) { a.store(v, Relaxed) }
#[no_mangle] pub fn store_release(a: &AtomicU64, v: u64) { a.store(v, Release) }
#[no_mangle] pub fn store_seqcst(a: &AtomicU64, v: u64) { a.store(v, SeqCst) }
#[no_mangle] pub fn fetch_add_relaxed(a: &AtomicU64) -> u64 { a.fetch_add(1, Relaxed) }
#[no_mangle] pub fn fetch_add_seqcst(a: &AtomicU64) -> u64 { a.fetch_add(1, SeqCst) }
#[no_mangle] pub fn swap_seqcst(a: &AtomicU64, v: u64) -> u64 { a.swap(v, SeqCst) }
#[no_mangle] pub fn cas_seqcst(a: &AtomicU64, old: u64, new: u64) -> bool { a.compare_exchange(old, new, SeqCst, SeqCst).is_ok() }
#[no_mangle] pub fn cas_relaxed(a: &AtomicU64, old: u64, new: u64) -> bool { a.compare_exchange(old, new, Relaxed, Relaxed).is_ok() }
#[no_mangle] pub fn fence_acquire() { fence(Acquire) }
#[no_mangle] pub fn fence_seqcst() { fence(SeqCst) }
