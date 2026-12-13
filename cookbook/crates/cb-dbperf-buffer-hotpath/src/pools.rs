//! Four hit paths. A page is `u64` words, 512 (4 KiB) unless `with_page` says otherwise; word `i` of a page holds the page's
//! current version for `i < 8` (the "header") and the page id elsewhere. `read_header` returns the common value of the eight
//! header words, or `TORN` if they differ. `scan_page` reads every word under the same latch and returns their sum.

use std::collections::HashMap;
use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Mutex, RwLock};

pub const WORDS: usize = 512;
pub const HEADER: usize = 8;
/// Returned by a read that saw a page mid-write.
pub const TORN: u64 = u64::MAX;

pub struct Frames {
    words: Vec<AtomicU64>, // n * page
    page: usize,
    pub n: usize,
}

impl Frames {
    pub fn new(n: usize) -> Frames {
        Frames::with_page(n, WORDS)
    }
    /// `n` frames of `page` words each.
    pub fn with_page(n: usize, page: usize) -> Frames {
        assert!(page >= HEADER);
        let words = (0..n * page).map(|i| AtomicU64::new(if i % page < HEADER { 0 } else { (i / page) as u64 })).collect();
        Frames { words, page, n }
    }
    /// The common value of the eight header words, or `TORN` if they differ.
    #[inline(always)]
    fn header_sum(&self, frame: usize) -> u64 {
        let base = frame * self.page;
        let first = self.words[base].load(Relaxed);
        let mut same = true;
        for i in 1..HEADER {
            same &= self.words[base + i].load(Relaxed) == first;
        }
        if same { first } else { TORN }
    }
    /// The wrapping sum of every word of the page: the work a scan does with a fixed page. The caller must hold the latch
    /// (or validate a version afterwards).
    #[inline(always)]
    fn page_sum(&self, frame: usize) -> u64 {
        self.words[frame * self.page..][..self.page].iter().fold(0u64, |a, w| a.wrapping_add(w.load(Relaxed)))
    }
    /// Rewrite the header so all eight words equal `v`. The caller must hold the page exclusively.
    fn write_version(&self, frame: usize, v: u64) {
        let base = frame * self.page;
        for i in 0..HEADER {
            self.words[base + i].store(v, Relaxed);
        }
    }
}

pub trait Pool: Sync {
    fn name(&self) -> &'static str;
    /// Reads page `pid`'s header: its version, or `TORN` if the eight words disagree (a bug on every path here).
    fn read_header(&self, pid: usize) -> u64;
    /// Reads every word of page `pid` under the same latch and returns the wrapping sum.
    fn scan_page(&self, pid: usize) -> u64;
    /// Replaces page `pid`'s version with `v` (writer path).
    fn write_page(&self, pid: usize, v: u64);
}

/// One mutex over the map; the pin is taken under it, the read happens after it is released.
pub struct Global {
    map: Mutex<HashMap<usize, usize>>,
    pins: Vec<AtomicU32>,
    frames: Frames,
    latch: Vec<RwLock<()>>,
}

impl Global {
    pub fn new(n: usize) -> Global {
        Global::with_page(n, WORDS)
    }
    pub fn with_page(n: usize, page: usize) -> Global {
        Global { map: Mutex::new((0..n).map(|i| (i, i)).collect()), pins: (0..n).map(|_| AtomicU32::new(0)).collect(), frames: Frames::with_page(n, page), latch: (0..n).map(|_| RwLock::new(())).collect() }
    }
    #[inline(always)]
    fn fix(&self, pid: usize, read: impl Fn(&Frames, usize) -> u64) -> u64 {
        let f = { let m = self.map.lock().unwrap(); let f = m[&pid]; self.pins[f].fetch_add(1, Acquire); f };
        let _g = self.latch[f].read().unwrap();
        let s = read(&self.frames, f);
        self.pins[f].fetch_sub(1, Release);
        s
    }
}

impl Pool for Global {
    fn name(&self) -> &'static str {
        "global mutex + map"
    }
    fn read_header(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::header_sum)
    }
    fn scan_page(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::page_sum)
    }
    fn write_page(&self, pid: usize, v: u64) {
        let f = { let m = self.map.lock().unwrap(); m[&pid] };
        let _g = self.latch[f].write().unwrap();
        self.frames.write_version(f, v);
    }
}

const PARTS: usize = 64;

/// 64 partitions of `RwLock<HashMap>`: lookups on different partitions never meet.
pub struct Partitioned {
    parts: Vec<RwLock<HashMap<usize, usize>>>,
    pins: Vec<AtomicU32>,
    frames: Frames,
    latch: Vec<RwLock<()>>,
}

impl Partitioned {
    pub fn new(n: usize) -> Partitioned {
        Partitioned::with_page(n, WORDS)
    }
    pub fn with_page(n: usize, page: usize) -> Partitioned {
        let mut parts: Vec<HashMap<usize, usize>> = (0..PARTS).map(|_| HashMap::new()).collect();
        for i in 0..n {
            parts[i % PARTS].insert(i, i);
        }
        Partitioned { parts: parts.into_iter().map(RwLock::new).collect(), pins: (0..n).map(|_| AtomicU32::new(0)).collect(), frames: Frames::with_page(n, page), latch: (0..n).map(|_| RwLock::new(())).collect() }
    }
    #[inline(always)]
    fn fix(&self, pid: usize, read: impl Fn(&Frames, usize) -> u64) -> u64 {
        let f = self.lookup(pid);
        self.pins[f].fetch_add(1, Acquire);
        let _g = self.latch[f].read().unwrap();
        let s = read(&self.frames, f);
        self.pins[f].fetch_sub(1, Release);
        s
    }
    fn lookup(&self, pid: usize) -> usize {
        self.parts[pid % PARTS].read().unwrap()[&pid]
    }
}

impl Pool for Partitioned {
    fn name(&self) -> &'static str {
        "partitioned map, atomic pin"
    }
    fn read_header(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::header_sum)
    }
    fn scan_page(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::page_sum)
    }
    fn write_page(&self, pid: usize, v: u64) {
        let f = self.lookup(pid);
        let _g = self.latch[f].write().unwrap();
        self.frames.write_version(f, v);
    }
}

const EXCL: u64 = 1 << 63;

/// A state word per page id: bit 63 exclusive, low bits the reader count. Pin with CAS, no table. All pages resident.
pub struct PinWord {
    state: Vec<AtomicU64>,
    frames: Frames,
}

impl PinWord {
    pub fn new(n: usize) -> PinWord {
        PinWord::with_page(n, WORDS)
    }
    pub fn with_page(n: usize, page: usize) -> PinWord {
        PinWord { state: (0..n).map(|_| AtomicU64::new(0)).collect(), frames: Frames::with_page(n, page) }
    }
    #[inline(always)]
    fn fix(&self, pid: usize, read: impl Fn(&Frames, usize) -> u64) -> u64 {
        let st = &self.state[pid];
        loop {
            let s = st.load(Relaxed);
            if s & EXCL == 0 && st.compare_exchange_weak(s, s + 1, Acquire, Relaxed).is_ok() {
                break;
            }
            std::hint::spin_loop();
        }
        let sum = read(&self.frames, pid);
        st.fetch_sub(1, Release);
        sum
    }
}

impl Pool for PinWord {
    fn name(&self) -> &'static str {
        "pin word per page (CAS)"
    }
    fn read_header(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::header_sum)
    }
    fn scan_page(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::page_sum)
    }
    fn write_page(&self, pid: usize, v: u64) {
        let st = &self.state[pid];
        loop {
            // Take exclusive only when no reader holds the page.
            if st.compare_exchange_weak(0, EXCL, Acquire, Relaxed).is_ok() {
                break;
            }
            std::hint::spin_loop();
        }
        self.frames.write_version(pid, v);
        st.store(0, Release);
    }
}

/// A version word per page: odd while a writer is inside. Readers write nothing: read the version, read the page, read the
/// version again, and retry if it moved or was odd.
pub struct Optimistic {
    version: Vec<AtomicU64>,
    frames: Frames,
    pub retries: AtomicU64,
}

impl Optimistic {
    pub fn new(n: usize) -> Optimistic {
        Optimistic::with_page(n, WORDS)
    }
    pub fn with_page(n: usize, page: usize) -> Optimistic {
        Optimistic { version: (0..n).map(|_| AtomicU64::new(0)).collect(), frames: Frames::with_page(n, page), retries: AtomicU64::new(0) }
    }
    #[inline(always)]
    fn fix(&self, pid: usize, read: impl Fn(&Frames, usize) -> u64) -> u64 {
        let v = &self.version[pid];
        loop {
            let v1 = v.load(Acquire);
            if v1 & 1 == 0 {
                let sum = read(&self.frames, pid);
                fence(Acquire);
                if v.load(Relaxed) == v1 {
                    return sum;
                }
            }
            self.retries.fetch_add(1, Relaxed);
            std::hint::spin_loop();
        }
    }
}

impl Pool for Optimistic {
    fn name(&self) -> &'static str {
        "optimistic version (no writes)"
    }
    fn read_header(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::header_sum)
    }
    fn scan_page(&self, pid: usize) -> u64 {
        self.fix(pid, Frames::page_sum)
    }
    fn write_page(&self, pid: usize, val: u64) {
        let v = &self.version[pid];
        loop {
            let s = v.load(Relaxed);
            if s & 1 == 0 && v.compare_exchange_weak(s, s + 1, Acquire, Relaxed).is_ok() {
                // The odd version must be visible before any new word. `Acquire` on the exchange orders what follows
                // after the load it did, not after the store of the odd version; x86-64 keeps that order anyway, Arm
                // need not.
                fence(Release);
                self.frames.write_version(pid, val);
                v.store(s + 2, Release);
                return;
            }
            std::hint::spin_loop();
        }
    }
}
