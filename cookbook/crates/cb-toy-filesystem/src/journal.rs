//! Transactions and the write-ahead journal (ext3 `data=journal` style, one transaction at a time).
//!
//! COMMIT = write [header: seq, target block numbers] + [block images], sync, write [commit record: seq +
//! crc32 over header and images], sync, then CHECKPOINT the images to their home locations, sync, and mark the
//! journal clean. Recovery on mount replays a header with a matching, checksummed commit record and discards
//! anything else.

use crate::block::{Block, crc32, crc32_extend, g32, g64, p32, p64, zero_block};
use crate::device::BlockDevice;
use crate::errors::{FsError, R};
use crate::fs::Fs;
use crate::layout::{CMAGIC, JMAGIC, Super};

impl<D: BlockDevice> Fs<D> {
    /// Reads the superblock and replays/discards the journal (writes to the device only if a valid transaction is found).
    pub(crate) fn replay_journal(dev: &mut D) -> R<(Super, u64, u64)> {
        if dev.num_blocks() == 0 {
            return Err(FsError::BadMagic);
        }
        let mut b = zero_block();
        dev.read_block(0, &mut b)?;
        let sb = Super::decode(&b)?;
        if dev.num_blocks() < sb.total_blocks {
            return Err(FsError::BadGeometry(
                "device is smaller than the superblock claims".into(),
            ));
        }
        let j = sb.journal_start;
        let cap = sb.journal_blocks as u64 - 2;
        let mut h = zero_block();
        dev.read_block(j, &mut h)?;
        if g32(&h[..], 0) != JMAGIC {
            return Ok((sb, 0, 0)); // never written (or garbage): treat as an empty journal
        }
        let seq = g64(&h[..], 8);
        let count = g32(&h[..], 16) as u64;
        if count == 0 {
            return Ok((sb, seq, 0));
        }
        let mut replayed = 0;
        if count <= cap {
            let mut c = zero_block();
            dev.read_block(j + 1 + count, &mut c)?;
            let mut crc = crc32(&h[..]);
            let mut images = Vec::new();
            for i in 0..count {
                let mut img = zero_block();
                dev.read_block(j + 1 + i, &mut img)?;
                crc = crc32_extend(crc, &img[..]);
                images.push(img);
            }
            let valid = g32(&c[..], 0) == CMAGIC && g64(&c[..], 8) == seq && g32(&c[..], 16) == crc;
            let targets: Vec<u64> = (0..count as usize)
                .map(|i| g32(&h[..], 32 + 4 * i) as u64)
                .collect();
            if valid
                && targets
                    .iter()
                    .all(|t| *t >= j + sb.journal_blocks as u64 && *t < sb.total_blocks)
            {
                for (t, img) in targets.iter().zip(images.iter()) {
                    dev.write_block(*t, img)?;
                }
                dev.sync()?;
                replayed = 1;
            }
        }
        // mark the journal clean but remember the sequence number (a stale commit record can never match a later seq)
        let mut clean = zero_block();
        p32(&mut clean[..], 0, JMAGIC);
        p64(&mut clean[..], 8, seq);
        dev.write_block(j, &clean)?;
        dev.sync()?;
        Ok((sb, seq, replayed))
    }

    pub(crate) fn tx<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        if self.poisoned {
            return Err(FsError::Poisoned);
        }
        if self.in_tx {
            return Err(FsError::Invalid("nested transaction"));
        }
        self.in_tx = true;
        self.now = self.clock.now();
        let r = f(self);
        self.in_tx = false;
        match r {
            Ok(v) => {
                self.commit()?;
                Ok(v)
            }
            Err(e) => {
                self.cache.discard_dirty(); // abort: nothing reached the device
                Err(e)
            }
        }
    }

    pub(crate) fn commit(&mut self) -> R<()> {
        let dirty = self.cache.dirty_list();
        if dirty.is_empty() {
            return Ok(());
        }
        let cap = self.sb.journal_blocks as usize - 2;
        if dirty.len() > cap {
            self.cache.discard_dirty();
            return Err(FsError::TxTooBig);
        }
        let n = dirty.len() as u64;
        // a header may hold any number, even u64::MAX: only equality with the commit record matters
        let seq = self.jseq.wrapping_add(1);
        if let Err(e) = self.write_through_journal(seq, &dirty) {
            // Some of the writes may be on the disk and some not, and a failed sync may have lost writes that the cache
            // already counts as clean. Going on could overwrite a committed transaction in the journal before it is home.
            self.poisoned = true;
            self.cache.discard_dirty();
            return Err(e);
        }
        self.jseq = seq;
        self.stats.commits += 1;
        self.stats.journal_images += n;
        Ok(())
    }

    fn write_through_journal(&mut self, seq: u64, dirty: &[(u64, Box<Block>)]) -> R<()> {
        let j = self.sb.journal_start;
        let n = dirty.len() as u64;
        let mut h = zero_block();
        p32(&mut h[..], 0, JMAGIC);
        p64(&mut h[..], 8, seq);
        p32(&mut h[..], 16, n as u32);
        for (i, (t, _)) in dirty.iter().enumerate() {
            p32(&mut h[..], 32 + 4 * i, *t as u32);
        }
        let mut crc = crc32(&h[..]);
        for (_, img) in dirty {
            crc = crc32_extend(crc, &img[..]);
        }
        let dev = &mut self.cache.dev;
        dev.write_block(j, &h)?;
        for (i, (_, img)) in dirty.iter().enumerate() {
            dev.write_block(j + 1 + i as u64, img)?;
        }
        dev.sync()?; // barrier 1: header + images are durable before the commit record exists
        let mut c = zero_block();
        p32(&mut c[..], 0, CMAGIC);
        p64(&mut c[..], 8, seq);
        p32(&mut c[..], 16, crc);
        dev.write_block(j + 1 + n, &c)?;
        dev.sync()?; // barrier 2: the transaction is now COMMITTED (it will be replayed after a crash)
        self.cache.flush_dirty()?; // checkpoint: write-back to the home locations
        self.cache.dev.sync()?;
        let mut clean = zero_block();
        p32(&mut clean[..], 0, JMAGIC);
        p64(&mut clean[..], 8, seq);
        self.cache.dev.write_block(j, &clean)?;
        self.cache.dev.sync()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::new_mem_fs;
    use crate::device::MemDisk;

    /// Writes a one-block transaction for `target` into the journal by hand, as a commit that crashed before its
    /// checkpoint would leave it. `good` decides whether the commit record's checksum matches.
    fn journal_one_block(dev: &mut MemDisk, sb: &Super, target: u64, image: &Block, good: bool) {
        let mut h = zero_block();
        p32(&mut h[..], 0, JMAGIC);
        p64(&mut h[..], 8, 77);
        p32(&mut h[..], 16, 1);
        p32(&mut h[..], 32, target as u32);
        let crc = crc32_extend(crc32(&h[..]), &image[..]);
        let mut c = zero_block();
        p32(&mut c[..], 0, CMAGIC);
        p64(&mut c[..], 8, 77);
        p32(&mut c[..], 16, if good { crc } else { crc ^ 1 });
        let j = sb.journal_start;
        dev.write_block(j, &h).unwrap();
        dev.write_block(j + 1, image).unwrap();
        dev.write_block(j + 2, &c).unwrap();
    }

    #[test]
    fn mount_replays_a_committed_transaction_and_discards_a_torn_one() {
        for good in [true, false] {
            let fs = new_mem_fs(256, 16);
            let sb = fs.sb;
            let mut dev = fs.into_device();
            let target = sb.total_blocks - 1; // a free data block: the tree does not care what it holds
            journal_one_block(&mut dev, &sb, target, &[0xAB; crate::block::BS], good);
            let fs = Fs::mount(dev).unwrap();
            assert_eq!(fs.stats.replayed, good as u64);
            let mut dev = fs.into_device();
            let mut b = zero_block();
            dev.read_block(target, &mut b).unwrap();
            assert_eq!(b[0], if good { 0xAB } else { 0 }, "good = {good}");
            let (_, seq, again) = Fs::replay_journal(&mut dev).unwrap();
            assert_eq!((seq, again), (77, 0), "the journal is clean after recovery");
        }
    }

    #[test]
    fn a_failed_operation_leaves_nothing_in_the_cache() {
        let mut fs = new_mem_fs(256, 16);
        let commits = fs.stats.commits;
        assert_eq!(fs.create("/missing/f"), Err(FsError::NotFound));
        assert!(fs.cache.dirty_list().is_empty());
        assert_eq!(
            fs.stats.commits, commits,
            "an aborted transaction commits nothing"
        );
    }
}
