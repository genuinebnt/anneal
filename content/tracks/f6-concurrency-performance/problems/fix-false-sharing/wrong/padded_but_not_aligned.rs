use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// One worker's counter. Worker `i` only ever touches slot `i`.
#[repr(C)]
pub struct Slot(pub AtomicU64, [u8; 56]);

/// The per-worker counters of a thread pool.
pub struct Slots {
    slots: Vec<Slot>,
}

impl Slots {
    pub fn new(workers: usize) -> Slots {
        Slots {
            slots: (0..workers)
                .map(|_| Slot(AtomicU64::new(0), [0; 56]))
                .collect(),
        }
    }

    /// Worker `i` counts `times` events.
    pub fn bump(&self, i: usize, times: u64) {
        for _ in 0..times {
            self.slots[i].0.fetch_add(1, Relaxed);
        }
    }

    /// The events counted by all workers.
    pub fn total(&self) -> u64 {
        self.slots.iter().map(|s| s.0.load(Relaxed)).sum()
    }

    /// The address of slot `i`, for the layout tests.
    pub fn address(&self, i: usize) -> usize {
        &self.slots[i] as *const Slot as usize
    }
}
