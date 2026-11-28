//! A flag that publishes a plain value, with the ordering as a parameter: Release/Acquire is sound, Relaxed races.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Slot {
    ready: AtomicBool,
    value: UnsafeCell<u32>,
}

unsafe impl Sync for Slot {}

impl Slot {
    pub const fn new() -> Self {
        Slot { ready: AtomicBool::new(false), value: UnsafeCell::new(0) }
    }

    pub fn publish(&self, v: u32, order: Ordering) {
        unsafe { *self.value.get() = v };
        self.ready.store(true, order);
    }

    pub fn read(&self, order: Ordering) -> Option<u32> {
        self.ready.load(order).then(|| unsafe { *self.value.get() })
    }
}

impl Default for Slot {
    fn default() -> Self {
        Slot::new()
    }
}
