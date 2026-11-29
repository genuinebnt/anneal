//! PART B, VMCACHE: the MMU translates page ids, and one state word per page decides what is resident, who holds a
//! latch, and whether an optimistic read saw a stable page.

pub(crate) mod cache; // the cache: latches, faults, the clock, optimistic reads
pub(crate) mod page; // the state word and the checksummed test pages

pub use cache::VmCache;
pub use page::{PageData, verify_page};
