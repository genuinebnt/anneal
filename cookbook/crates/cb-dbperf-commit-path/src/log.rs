//! A write-ahead log file with two commit strategies. `commit` returns only after the record is written
//! and the sync call (`sync`) has returned for a call that covers it.

use crate::record::{encode, Checksum};
use crate::sync::Sync;
use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub enum Mode {
    /// Every commit writes and syncs under one lock.
    SyncEach,
    /// One thread (the leader) writes and syncs everything queued; the rest wait. `window` is how long a leader
    /// waits before it takes the queue, to let more commits join.
    Group { window: Duration },
}

struct St {
    buf: Vec<u8>,
    next_lsn: u64,
    flushed: u64,
    flushing: bool,
    off: u64,
}

pub struct Log {
    file: File,
    mode: Mode,
    sync: Sync,
    st: Mutex<St>,
    cv: Condvar,
    pub syncs: AtomicU64,
    pub bytes: AtomicU64,
}

impl Log {
    /// `prealloc` bytes of zeros are written and synced first, so later `fdatasync` calls have no size change to record.
    pub fn create(path: &Path, mode: Mode, prealloc: u64) -> std::io::Result<Log> {
        Log::create_synced(path, mode, prealloc, Sync::Std)
    }

    /// `create` with the call a commit waits for chosen by the caller. Anything but `Sync::Std` may not be durable.
    pub fn create_synced(path: &Path, mode: Mode, prealloc: u64, sync: Sync) -> std::io::Result<Log> {
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(path)?;
        if prealloc > 0 {
            let z = vec![0u8; 1 << 20];
            let mut off = 0u64;
            while off < prealloc {
                let n = (prealloc - off).min(z.len() as u64) as usize;
                file.write_all_at(&z[..n], off)?;
                off += n as u64;
            }
            file.sync_all()?;
        }
        Ok(Log {
            file,
            mode,
            sync,
            st: Mutex::new(St { buf: Vec::new(), next_lsn: 1, flushed: 0, flushing: false, off: 0 }),
            cv: Condvar::new(),
            syncs: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
        })
    }

    fn flush(&self, data: &[u8], off: u64) {
        self.file.write_all_at(data, off).expect("log write");
        self.sync.run(&self.file).expect("log sync");
        self.syncs.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(data.len() as u64, Ordering::Relaxed);
    }

    pub fn commit(&self, payload: &[u8]) -> u64 {
        let mut st = self.st.lock().unwrap();
        let lsn = st.next_lsn;
        st.next_lsn += 1;
        encode(&mut st.buf, lsn, payload, Checksum::Slice8);
        match self.mode {
            Mode::SyncEach => {
                let data = std::mem::take(&mut st.buf);
                let off = st.off;
                st.off += data.len() as u64;
                self.flush(&data, off);
                st.flushed = lsn;
                lsn
            }
            Mode::Group { window } => loop {
                if st.flushed >= lsn {
                    return lsn;
                }
                if st.flushing {
                    st = self.cv.wait(st).unwrap();
                    continue;
                }
                st.flushing = true;
                if !window.is_zero() {
                    drop(st);
                    std::thread::sleep(window);
                    st = self.st.lock().unwrap();
                }
                let data = std::mem::take(&mut st.buf);
                let upto = st.next_lsn - 1;
                let off = st.off;
                st.off += data.len() as u64;
                drop(st);
                self.flush(&data, off);
                st = self.st.lock().unwrap();
                st.flushed = upto;
                st.flushing = false;
                self.cv.notify_all();
            },
        }
    }

    pub fn flushed_lsn(&self) -> u64 {
        self.st.lock().unwrap().flushed
    }

    /// Read the whole log file back (for recovery tests).
    pub fn read_all(&self) -> Vec<u8> {
        let len = self.file.metadata().unwrap().len() as usize;
        let mut v = vec![0u8; len];
        self.file.read_exact_at(&mut v, 0).unwrap();
        v
    }
}
