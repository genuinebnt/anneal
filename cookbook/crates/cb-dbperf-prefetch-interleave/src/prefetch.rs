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

/// Addressing forms and hints of the AArch64 `prfm`, to compare in one loop. `REGISTER` is what `prefetch` does.
pub const NONE: u8 = 0;
/// `prfm pldl1keep, [address]`: the address is computed by an ordinary instruction first.
pub const REGISTER: u8 = 1;
/// `prfm pldl1keep, [base, offset]`: the add is folded into the prefetch.
pub const OFFSET: u8 = 2;
/// `prfm pldl1keep, [base, index, lsl #3]`: the add and the scaling are folded in (8-byte units, the only shift `prfm` has).
pub const SCALED: u8 = 3;
/// `prfm pldl2keep, [address]`: fill the second-level cache, not the first.
pub const L2: u8 = 4;
/// `prfm pldl1strm, [address]`: the line will be used once.
pub const STREAM: u8 = 5;

/// Prefetches element `index` of the array at `base` in form `F`. Elements must be a multiple of 8 bytes. On other targets
/// every form but `NONE` is `prefetch`.
#[inline(always)]
pub fn prefetch_form<const F: u8, T>(base: *const T, index: usize) {
    const { assert!(std::mem::size_of::<T>() % 8 == 0) };
    if F == NONE {
        return;
    }
    let address = base.wrapping_add(index);
    #[cfg(target_arch = "aarch64")]
    {
        let offset = index * std::mem::size_of::<T>();
        // SAFETY: every `prfm` form is a hint: it cannot fault, writes nothing and changes no flags.
        unsafe {
            match F {
                REGISTER => std::arch::asm!("prfm pldl1keep, [{a}]", a = in(reg) address, options(nostack, preserves_flags, readonly)),
                OFFSET => std::arch::asm!("prfm pldl1keep, [{b}, {o}]", b = in(reg) base, o = in(reg) offset, options(nostack, preserves_flags, readonly)),
                SCALED => std::arch::asm!("prfm pldl1keep, [{b}, {i}, lsl #3]", b = in(reg) base, i = in(reg) offset / 8, options(nostack, preserves_flags, readonly)),
                L2 => std::arch::asm!("prfm pldl2keep, [{a}]", a = in(reg) address, options(nostack, preserves_flags, readonly)),
                STREAM => std::arch::asm!("prfm pldl1strm, [{a}]", a = in(reg) address, options(nostack, preserves_flags, readonly)),
                _ => unreachable!("unknown prefetch form"),
            }
        }
    }
    #[cfg(not(target_arch = "aarch64"))]
    prefetch(address);
}
