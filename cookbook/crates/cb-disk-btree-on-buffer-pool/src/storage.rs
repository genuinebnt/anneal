//! The bottom layer: a page store plus a log, behind one trait. `MemStorage` is a simulated disk that can replay a crash at
//! any point; `FileStorage` is the real thing (pread/pwrite on one file, an append-only log on another).

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Mutex;

pub const PAGE_SIZE: usize = 256;
pub type PageBuf = [u8; PAGE_SIZE];

/// Pages are numbered from 0 and allocated by growing the file; the log is a byte stream.
pub trait Storage: Send + Sync {
    fn read_page(&self, id: u64, buf: &mut PageBuf);
    fn write_page(&self, id: u64, buf: &PageBuf);
    /// Grow the page file by one zeroed page and return its id.
    fn allocate(&self) -> u64;
    fn num_pages(&self) -> u64;
    fn sync_pages(&self);
    fn log_append(&self, bytes: &[u8]);
    /// After this returns, every byte appended so far survives a crash.
    fn log_sync(&self);
    fn log_read_all(&self) -> Vec<u8>;
    fn log_truncate(&self);
}

/// What happened to the simulated disk, in order. A crash at event `i` keeps only what events `0..i` made durable.
#[derive(Clone)]
pub enum Event {
    Alloc,
    PageWrite(u64, Box<PageBuf>),
    LogAppend(Vec<u8>),
    LogSync,
    LogTruncate,
}

#[derive(Default)]
struct MemInner {
    pages: Vec<PageBuf>,
    log: Vec<u8>,
    synced: usize,
    events: Vec<Event>,
    record: bool,
    page_writes: u64,
    page_reads: u64,
}

#[derive(Default)]
pub struct MemStorage {
    inner: Mutex<MemInner>,
}

impl MemStorage {
    pub fn new() -> Self {
        Self::default()
    }
    /// Start remembering every event so `crash_at` can replay a prefix.
    pub fn recording() -> Self {
        let s = Self::default();
        s.inner.lock().unwrap().record = true;
        s
    }
    pub fn event_count(&self) -> usize {
        self.inner.lock().unwrap().events.len()
    }
    pub fn page_writes(&self) -> u64 {
        self.inner.lock().unwrap().page_writes
    }
    pub fn page_reads(&self) -> u64 {
        self.inner.lock().unwrap().page_reads
    }
    pub fn log_len(&self) -> usize {
        self.inner.lock().unwrap().log.len()
    }
    /// The disk as a crash right before event `i` would leave it. Unsynced log bytes are lost, except that `torn` of them
    /// (clamped) survive, which models a partly written tail record.
    pub fn crash_at(&self, i: usize, torn: usize) -> MemStorage {
        let g = self.inner.lock().unwrap();
        let mut out = MemInner::default();
        for ev in &g.events[..i] {
            match ev {
                Event::Alloc => out.pages.push([0; PAGE_SIZE]),
                Event::PageWrite(id, b) => out.pages[*id as usize] = **b,
                Event::LogAppend(b) => out.log.extend_from_slice(b),
                Event::LogSync => out.synced = out.log.len(),
                Event::LogTruncate => {
                    out.log.clear();
                    out.synced = 0;
                }
            }
        }
        let keep = (out.synced.saturating_add(torn)).min(out.log.len());
        out.log.truncate(keep);
        out.synced = out.log.len();
        MemStorage { inner: Mutex::new(out) }
    }
}

impl Storage for MemStorage {
    fn read_page(&self, id: u64, buf: &mut PageBuf) {
        let mut g = self.inner.lock().unwrap();
        g.page_reads += 1;
        *buf = g.pages[id as usize];
    }
    fn write_page(&self, id: u64, buf: &PageBuf) {
        let mut g = self.inner.lock().unwrap();
        g.page_writes += 1;
        g.pages[id as usize] = *buf;
        if g.record {
            g.events.push(Event::PageWrite(id, Box::new(*buf)));
        }
    }
    fn allocate(&self) -> u64 {
        let mut g = self.inner.lock().unwrap();
        g.pages.push([0; PAGE_SIZE]);
        if g.record {
            g.events.push(Event::Alloc);
        }
        g.pages.len() as u64 - 1
    }
    fn num_pages(&self) -> u64 {
        self.inner.lock().unwrap().pages.len() as u64
    }
    fn sync_pages(&self) {}
    fn log_append(&self, bytes: &[u8]) {
        let mut g = self.inner.lock().unwrap();
        g.log.extend_from_slice(bytes);
        if g.record {
            g.events.push(Event::LogAppend(bytes.to_vec()));
        }
    }
    fn log_sync(&self) {
        let mut g = self.inner.lock().unwrap();
        g.synced = g.log.len();
        if g.record {
            g.events.push(Event::LogSync);
        }
    }
    fn log_read_all(&self) -> Vec<u8> {
        self.inner.lock().unwrap().log.clone()
    }
    fn log_truncate(&self) {
        let mut g = self.inner.lock().unwrap();
        g.log.clear();
        g.synced = 0;
        if g.record {
            g.events.push(Event::LogTruncate);
        }
    }
}

/// Two files in a directory: `pages.db` (page `i` at byte `i * PAGE_SIZE`) and `wal.log`.
pub struct FileStorage {
    pages: File,
    log: Mutex<File>,
    log_path: std::path::PathBuf,
    count: Mutex<u64>,
}

impl FileStorage {
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let pages = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join("pages.db"))?;
        let log_path = dir.join("wal.log");
        let log = OpenOptions::new().read(true).append(true).create(true).open(&log_path)?;
        // Creating a file is a change to the DIRECTORY, and only an fsync of the directory makes the new name survive a crash.
        // Without it, a crash could lose `wal.log` altogether even though every record in it was synced: the crash tester
        // (cb-crash-consistency-fault-fs) found exactly that.
        File::open(dir)?.sync_all()?;
        let count = pages.metadata()?.len() / PAGE_SIZE as u64;
        Ok(Self { pages, log: Mutex::new(log), log_path, count: Mutex::new(count) })
    }
}

impl Storage for FileStorage {
    fn read_page(&self, id: u64, buf: &mut PageBuf) {
        self.pages.read_exact_at(buf, id * PAGE_SIZE as u64).expect("page read");
    }
    fn write_page(&self, id: u64, buf: &PageBuf) {
        self.pages.write_all_at(buf, id * PAGE_SIZE as u64).expect("page write");
    }
    fn allocate(&self) -> u64 {
        let mut c = self.count.lock().unwrap();
        let id = *c;
        self.pages.write_all_at(&[0; PAGE_SIZE], id * PAGE_SIZE as u64).expect("extend");
        *c += 1;
        id
    }
    fn num_pages(&self) -> u64 {
        *self.count.lock().unwrap()
    }
    fn sync_pages(&self) {
        self.pages.sync_data().expect("sync pages");
    }
    fn log_append(&self, bytes: &[u8]) {
        self.log.lock().unwrap().write_all(bytes).expect("log append");
    }
    fn log_sync(&self) {
        self.log.lock().unwrap().sync_data().expect("log sync");
    }
    fn log_read_all(&self) -> Vec<u8> {
        let mut v = Vec::new();
        File::open(&self.log_path).and_then(|mut f| f.read_to_end(&mut v)).expect("log read");
        v
    }
    fn log_truncate(&self) {
        let g = self.log.lock().unwrap();
        g.set_len(0).expect("log truncate");
        g.sync_data().expect("log sync");
    }
}
