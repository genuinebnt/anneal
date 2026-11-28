//! A fault-injecting device for the crash tests: a memory disk with a volatile write cache. After `arm(Some(k))`,
//! the device crashes on the k-th write from now. `post_crash_image` then says what the platter holds: every
//! write in order (`Prefix`), or the unsynced writes shuffled, dropped and torn (`Chaos`, seeded).

use crate::block::{BS, Block};
use crate::device::{BlockDevice, MemDisk};
use crate::errors::{FsError, R};

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub(crate) fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { (self.next() >> 11) % n }
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}

/// What a crash does to writes that were issued but not yet made durable by a `sync`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum CrashMode {
    /// every issued write reached the platter, in order (a pure "power cut between two write calls")
    Prefix,
    /// unsynced writes are shuffled, each is dropped, applied, or TORN (random 512-byte sectors only); seeded
    Chaos(u64),
}

/// Memory disk + volatile write cache. With `arm(Some(k))`, after `k` more writes the next write or sync fails with `Crashed`
/// (and every later call too).
pub(crate) struct FaultDevice {
    durable: MemDisk,
    pub(crate) pending: Vec<(u64, Box<Block>)>,
    pub(crate) writes: u64,
    crash_after: Option<u64>,
    crashed: bool,
}
impl FaultDevice {
    pub(crate) fn new(blocks: u64) -> FaultDevice {
        FaultDevice::from_image(vec![0; blocks as usize * BS])
    }
    pub(crate) fn from_image(img: Vec<u8>) -> FaultDevice {
        FaultDevice {
            durable: MemDisk::from_image(img),
            pending: Vec::new(),
            writes: 0,
            crash_after: None,
            crashed: false,
        }
    }
    pub(crate) fn arm(&mut self, k: Option<u64>) {
        self.writes = 0;
        self.crash_after = k;
    }
    /// The disk contents after a power cut, according to `mode`.
    pub(crate) fn post_crash_image(&self, mode: CrashMode) -> Vec<u8> {
        let mut img = self.durable.data.clone();
        match mode {
            CrashMode::Prefix => {
                for (n, b) in &self.pending {
                    img[*n as usize * BS..(*n as usize + 1) * BS].copy_from_slice(&b[..]);
                }
            }
            CrashMode::Chaos(seed) => {
                let mut rng = Rng::new(seed ^ (self.writes << 20) ^ self.pending.len() as u64);
                let mut order: Vec<usize> = (0..self.pending.len()).collect();
                for i in (1..order.len()).rev() {
                    order.swap(i, rng.below(i as u64 + 1) as usize);
                }
                for i in order {
                    let (n, b) = &self.pending[i];
                    let base = *n as usize * BS;
                    match rng.below(10) {
                        0..=3 => {}
                        4..=7 => img[base..base + BS].copy_from_slice(&b[..]),
                        _ => {
                            for s in 0..BS / 512 {
                                if rng.chance(50) {
                                    img[base + s * 512..base + (s + 1) * 512]
                                        .copy_from_slice(&b[s * 512..(s + 1) * 512]);
                                }
                            }
                        }
                    }
                }
            }
        }
        img
    }
    /// everything issued so far, as if no crash happened
    pub(crate) fn snapshot(&self) -> Vec<u8> {
        self.post_crash_image(CrashMode::Prefix)
    }
}
impl BlockDevice for FaultDevice {
    fn num_blocks(&self) -> u64 {
        self.durable.num_blocks()
    }
    fn read_block(&mut self, n: u64, buf: &mut Block) -> R<()> {
        if self.crashed {
            return Err(FsError::Crashed);
        }
        if let Some((_, b)) = self.pending.iter().rev().find(|(m, _)| *m == n) {
            buf.copy_from_slice(&b[..]);
            return Ok(());
        }
        self.durable.read_block(n, buf)
    }
    fn write_block(&mut self, n: u64, buf: &Block) -> R<()> {
        if self.crashed || self.crash_after.is_some_and(|k| self.writes >= k) {
            self.crashed = true;
            return Err(FsError::Crashed);
        }
        if n >= self.num_blocks() {
            return Err(FsError::Io(format!("write past end: block {n}")));
        }
        self.writes += 1;
        self.pending.push((n, Box::new(*buf)));
        Ok(())
    }
    fn sync(&mut self) -> R<()> {
        // the cut can also come just before a sync: only then is a whole group of writes still in doubt
        if self.crashed || self.crash_after.is_some_and(|k| self.writes >= k) {
            self.crashed = true;
            return Err(FsError::Crashed);
        }
        for (n, b) in self.pending.drain(..) {
            self.durable.write_block(n, &b)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sync_makes_writes_survive_every_kind_of_crash() {
        let mut d = FaultDevice::new(4);
        d.write_block(1, &[1; BS]).unwrap();
        d.sync().unwrap();
        d.write_block(2, &[2; BS]).unwrap();
        for seed in 0..20 {
            let img = d.post_crash_image(CrashMode::Chaos(seed));
            assert!(
                img[BS..2 * BS].iter().all(|b| *b == 1),
                "synced block lost (seed {seed})"
            );
        }
        let img = d.post_crash_image(CrashMode::Prefix);
        assert!(
            img[2 * BS..3 * BS].iter().all(|b| *b == 2),
            "Prefix keeps every issued write"
        );
    }

    #[test]
    fn an_armed_device_stops_after_k_writes() {
        let mut d = FaultDevice::new(4);
        d.arm(Some(2));
        d.write_block(0, &[1; BS]).unwrap();
        d.write_block(1, &[1; BS]).unwrap();
        assert_eq!(d.write_block(2, &[1; BS]), Err(FsError::Crashed));
        let mut b = [0; BS];
        assert_eq!(
            d.read_block(0, &mut b),
            Err(FsError::Crashed),
            "and stays down"
        );
    }
}
