//! The disk and its scheduler. A worker thread owns the disk and drains a channel of requests in batches: stable-sorted
//! by page id, with back-to-back writes to one page coalesced. Each request carries a one-shot channel that is the
//! caller's future. Dropping the scheduler drains the queue before the thread is joined.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crate::{PAGE_SIZE, Page, make_page};

/// An in-memory disk of pages, with read and write counters.
pub struct Disk {
    pages: Mutex<Vec<Page>>,
    reads: AtomicU64,
    writes: AtomicU64,
}

impl Disk {
    pub fn with_pages(n: u64) -> Arc<Disk> {
        Arc::new(Disk {
            pages: Mutex::new((0..n).map(|i| make_page(i, 0)).collect()),
            reads: 0.into(),
            writes: 0.into(),
        })
    }
    pub fn read(&self, id: u64) -> Page {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.pages
            .lock()
            .unwrap()
            .get(id as usize)
            .copied()
            .unwrap_or([0; PAGE_SIZE])
    }
    pub fn write(&self, id: u64, p: &Page) {
        self.writes.fetch_add(1, Ordering::Relaxed);
        let mut v = self.pages.lock().unwrap();
        if v.len() <= id as usize {
            v.resize(id as usize + 1, [0; PAGE_SIZE]);
        }
        v[id as usize] = *p;
    }
}

enum Request {
    Read {
        page: u64,
        done: Sender<Page>,
    },
    Write {
        page: u64,
        data: Page,
        done: Sender<()>,
    },
    Shutdown,
}

impl Request {
    fn page(&self) -> u64 {
        match self {
            Request::Read { page, .. } | Request::Write { page, .. } => *page,
            Request::Shutdown => u64::MAX,
        }
    }
}

#[derive(Default)]
pub(crate) struct SchedStats {
    pub(crate) requests: AtomicU64,
    pub(crate) batches: AtomicU64,
    pub(crate) coalesced: AtomicU64,
}

/// Hands requests to the worker thread that owns the disk. Each `schedule_*` returns the receiver end of a one-shot
/// channel: the caller's future.
pub struct DiskScheduler {
    tx: Option<Sender<Request>>,
    worker: Option<JoinHandle<()>>,
    pub(crate) stats: Arc<SchedStats>,
}

impl DiskScheduler {
    pub fn new(disk: Arc<Disk>) -> Self {
        let (tx, rx) = mpsc::channel();
        let stats = Arc::new(SchedStats::default());
        let s = stats.clone();
        let worker = thread::spawn(move || Self::run(rx, disk, s));
        DiskScheduler {
            tx: Some(tx),
            worker: Some(worker),
            stats,
        }
    }
    fn run(rx: Receiver<Request>, disk: Arc<Disk>, stats: Arc<SchedStats>) {
        loop {
            let Ok(first) = rx.recv() else { return };
            let mut batch = vec![first];
            while let Ok(r) = rx.try_recv() {
                batch.push(r); // everything queued while we were busy forms one batch
            }
            let stop = batch.iter().any(|r| matches!(r, Request::Shutdown));
            batch.retain(|r| !matches!(r, Request::Shutdown));
            stats.batches.fetch_add(1, Ordering::Relaxed);
            stats
                .requests
                .fetch_add(batch.len() as u64, Ordering::Relaxed);
            // Stable sort: disk order across pages, submission order within one page (read-your-writes holds).
            batch.sort_by_key(Request::page);
            let mut pending: Vec<Sender<()>> = Vec::new();
            let mut i = 0;
            while i < batch.len() {
                match &batch[i] {
                    Request::Read { page, done } => {
                        let _ = done.send(disk.read(*page));
                    }
                    Request::Write { page, data, done } => {
                        pending.push(done.clone());
                        let same_next = matches!(batch.get(i + 1), Some(Request::Write { page: p2, .. }) if p2 == page);
                        if same_next {
                            stats.coalesced.fetch_add(1, Ordering::Relaxed); // superseded by the next write
                        } else {
                            disk.write(*page, data);
                            pending.drain(..).for_each(|d| {
                                let _ = d.send(());
                            });
                        }
                    }
                    Request::Shutdown => unreachable!(),
                }
                i += 1;
            }
            if stop {
                return;
            }
        }
    }
    pub fn schedule_read(&self, page: u64) -> Receiver<Page> {
        let (done, fut) = mpsc::channel();
        self.tx
            .as_ref()
            .unwrap()
            .send(Request::Read { page, done })
            .unwrap();
        fut
    }
    pub fn schedule_write(&self, page: u64, data: Page) -> Receiver<()> {
        let (done, fut) = mpsc::channel();
        self.tx
            .as_ref()
            .unwrap()
            .send(Request::Write { page, data, done })
            .unwrap();
        fut
    }
}

impl Drop for DiskScheduler {
    fn drop(&mut self) {
        // Shutdown goes behind all queued requests, so they complete before the worker exits.
        let _ = self.tx.as_ref().unwrap().send(Request::Shutdown);
        self.tx = None;
        self.worker.take().unwrap().join().unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{check_page, make_page};

    #[test]
    fn a_read_queued_after_a_write_sees_it() {
        let disk = Disk::with_pages(4);
        let s = DiskScheduler::new(disk.clone());
        let w = s.schedule_write(1, make_page(1, 7));
        let r = s.schedule_read(1);
        w.recv().unwrap();
        assert_eq!(check_page(&r.recv().unwrap(), 1), 7);
    }

    #[test]
    fn dropping_the_scheduler_finishes_every_queued_write() {
        let disk = Disk::with_pages(4);
        let s = DiskScheduler::new(disk.clone());
        for v in 1..=50 {
            let _ = s.schedule_write(3, make_page(3, v));
        }
        drop(s);
        assert_eq!(check_page(&disk.read(3), 3), 50);
        assert!(
            disk.writes.load(Ordering::Relaxed) <= 50,
            "coalescing never adds writes"
        );
    }

    #[test]
    fn a_page_past_the_end_reads_as_zeroes_and_grows_the_disk_on_write() {
        let disk = Disk::with_pages(1);
        assert_eq!(disk.read(9), [0; PAGE_SIZE]);
        disk.write(9, &make_page(9, 1));
        assert_eq!(check_page(&disk.read(9), 9), 1);
    }
}
