//! A portable prefetch hint. It never faults and never changes a program's result, so a wrong address is harmless.

#[inline(always)]
pub fn prefetch<T>(p: *const T) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::x86_64::_mm_prefetch(p as *const i8, std::arch::x86_64::_MM_HINT_T0);
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        // `prfm pldl1keep` is the AArch64 prefetch-for-load into L1. ClickHouse's source notes that a form that folds the index
        // scaling into the instruction was slower than none on one Arm core, so the address is kept in a register here.
        std::arch::asm!("prfm pldl1keep, [{0}]", in(reg) p, options(nostack, preserves_flags, readonly));
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let _ = p;
}
