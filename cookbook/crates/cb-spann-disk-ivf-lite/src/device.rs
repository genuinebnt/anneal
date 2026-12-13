//! The simulated block device: it counts requests (seeks) and the 4 KiB blocks they touch, and models a latency from
//! them. `model_blocks` predicts the same count from the layout alone, so the two can be checked against each other.

use std::cell::Cell;
pub(crate) const BLOCK: usize = 4096;
pub(crate) struct Device {
    data: Vec<u8>,
    pub(crate) blocks_read: Cell<u64>,
    pub(crate) requests: Cell<u64>,
}

impl Device {
    pub(crate) fn new(data: Vec<u8>) -> Self {
        Device {
            data,
            blocks_read: Cell::new(0),
            requests: Cell::new(0),
        }
    }
    /// One request for [off, off+len): costs one seek plus every block it touches.
    /// An empty range issues no request (an empty posting list is skipped, matching `model_blocks`).
    pub(crate) fn read(&self, off: usize, len: usize) -> &[u8] {
        if len == 0 {
            return &[];
        }
        let (first, last) = (off / BLOCK, (off + len - 1) / BLOCK);
        self.blocks_read
            .set(self.blocks_read.get() + (last - first + 1) as u64);
        self.requests.set(self.requests.get() + 1);
        &self.data[off..off + len]
    }
    pub(crate) fn reset(&self) {
        self.blocks_read.set(0);
        self.requests.set(0);
    }
    pub(crate) fn latency_us(&self) -> f64 {
        self.requests.get() as f64 * 80.0
            + (self.blocks_read.get() - self.requests.get().min(self.blocks_read.get())) as f64
                * 8.0
    }
    pub(crate) fn size_bytes(&self) -> usize {
        self.data.len()
    }
}

/// What the layout model predicts for a request, independent of the device code.
pub(crate) fn model_blocks(off: usize, len: usize) -> u64 {
    if len == 0 {
        0
    } else {
        ((off % BLOCK + len).div_ceil(BLOCK)) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_costs_one_request_and_every_block_it_touches() {
        let dev = Device::new(vec![0u8; 4 * BLOCK]);
        dev.read(BLOCK - 10, 20); // straddles a block boundary
        assert_eq!((dev.requests.get(), dev.blocks_read.get()), (1, 2));
        dev.read(2 * BLOCK, BLOCK); // exactly one aligned block
        assert_eq!((dev.requests.get(), dev.blocks_read.get()), (2, 3));
        dev.read(0, 0); // an empty range issues no request
        assert_eq!(dev.requests.get(), 2);
        assert_eq!(
            dev.latency_us(),
            2.0 * 80.0 + 8.0,
            "80 us per seek, 8 us per extra block"
        );
    }

    #[test]
    fn the_layout_model_agrees_with_the_device() {
        for (off, len) in [
            (0, 1),
            (BLOCK - 1, 2),
            (5, 3 * BLOCK),
            (BLOCK, BLOCK),
            (7, 0),
        ] {
            let dev = Device::new(vec![0u8; 5 * BLOCK]);
            dev.read(off, len);
            assert_eq!(
                dev.blocks_read.get(),
                model_blocks(off, len),
                "off {off} len {len}"
            );
        }
    }
}
