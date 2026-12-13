//! Pages: first-touch faults, TLB reach, huge pages, and `mmap` against `read`. Unix only.
//!
//! Memory the kernel hands out is not backed until it is touched. The first touch of each 4 KiB page is a **page fault**:
//! the kernel zeroes a physical page and maps it, which costs microseconds, thousands of times a plain load. Every later
//! access needs the virtual-to-physical translation, which the **TLB** caches. A program that touches more pages than the
//! TLB holds pays a page-table walk on each access. A **huge page** (2 MiB) covers 512 times as much with one entry.

use perf_measure::rng::Rng;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

pub const PAGE: usize = 4096;

/// An anonymous private mapping, unmapped when dropped.
pub struct Map {
    base: *mut libc::c_void,
    base_len: usize,
    ptr: *mut u8,
    len: usize,
}

// SAFETY: the mapping is plain memory owned by this value; nothing is shared.
unsafe impl Send for Map {}

impl Map {
    /// `populate` asks the kernel to back every page up front. `huge` asks for transparent huge pages with `madvise`; the
    /// kernel may decline, and [`huge_bytes`] says whether it did.
    pub fn new(len: usize, populate: bool, huge: bool) -> Result<Map, String> {
        let mut flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS;
        #[cfg(target_os = "linux")]
        if populate {
            flags |= libc::MAP_POPULATE;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = populate;
        // A huge page must start on a 2 MiB boundary, so a huge request maps 2 MiB extra and uses the aligned part.
        const HUGE: usize = 2 << 20;
        let base_len = if huge { len + HUGE } else { len };
        // SAFETY: an anonymous mapping with no address hint; the result is checked against MAP_FAILED.
        let base = unsafe { libc::mmap(std::ptr::null_mut(), base_len, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0) };
        if base == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let ptr = if huge { ((base as usize + HUGE - 1) & !(HUGE - 1)) as *mut u8 } else { base as *mut u8 };
        #[cfg(target_os = "linux")]
        if huge {
            // SAFETY: the range lies inside the mapping just made.
            unsafe { libc::madvise(ptr as *mut libc::c_void, len, libc::MADV_HUGEPAGE) };
        }
        Ok(Map { base, base_len, ptr, len })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` and `len` describe a live read-write mapping owned by `self`.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: unmapping exactly the range `new` mapped.
        unsafe { libc::munmap(self.base, self.base_len) };
    }
}

/// Bytes of this process backed by transparent huge pages, from `/proc/self/smaps_rollup` (Linux; 0 elsewhere).
pub fn huge_bytes() -> u64 {
    let Ok(text) = std::fs::read_to_string("/proc/self/smaps_rollup") else { return 0 };
    text.lines()
        .find(|l| l.starts_with("AnonHugePages:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |kib| kib * 1024)
}

#[derive(Debug, Clone, Copy)]
pub struct Touch {
    pub first_ns_per_page: f64,
    pub second_ns_per_page: f64,
    pub faults: u64,
}

/// Writes one byte per page twice and times each pass. The first pass pays a fault per page; the second does not.
pub fn touch_twice(pages: usize) -> Result<Touch, String> {
    let mut m = Map::new(pages * PAGE, false, false)?;
    let before = perf_measure::rusage::snapshot();
    let s = m.as_mut_slice();
    let t0 = Instant::now();
    for p in 0..pages {
        s[p * PAGE] = 1;
    }
    let first = t0.elapsed();
    let after = perf_measure::rusage::snapshot();
    let t1 = Instant::now();
    for p in 0..pages {
        s[p * PAGE] = 2;
    }
    let second = t1.elapsed();
    std::hint::black_box(&s);
    let faults = match (before, after) {
        (Some(b), Some(a)) => (a - b).minor_faults,
        _ => 0,
    };
    Ok(Touch { first_ns_per_page: first.as_nanos() as f64 / pages as f64, second_ns_per_page: second.as_nanos() as f64 / pages as f64, faults })
}

/// A pointer chase with one node per page, in a mapping of `pages` pages. The chain is one random cycle over the pages, so
/// each step needs a translation for a different page.
///
/// Where in its page a node sits matters. Cache sets are chosen by address bits 6 to 16, and the page number supplies bits
/// 12 and up, so nodes at the same offset in every page pile into a few sets and miss for lack of ways, which looks like a
/// slow TLB. The line offset `(p + p / 32) % 64` pairs with the page bits so that 2,048 consecutive pages use 2,048 distinct
/// sets. The first version used `p % 64` and measured 80 ns per step at 4,096 pages with huge pages and with small ones:
/// the same wrong answer from both, which is how the mistake showed.
pub struct PageRing {
    map: Map,
    pages: usize,
}

impl PageRing {
    pub fn new(pages: usize, huge: bool, seed: u64) -> Result<PageRing, String> {
        let mut map = Map::new(pages * PAGE, false, huge)?;
        let next = crate::chase::single_cycle(pages, seed);
        let s = map.as_mut_slice();
        for (p, &n) in next.iter().enumerate() {
            let off = slot(p);
            s[off..off + 8].copy_from_slice(&(n as u64).to_le_bytes());
        }
        Ok(PageRing { map, pages })
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    /// Bytes of this ring backed by huge pages (Linux), read while the ring is alive.
    pub fn huge_bytes(&self) -> u64 {
        huge_bytes()
    }

    #[inline(never)]
    pub fn walk(&mut self, steps: usize) -> u64 {
        let s = self.map.as_mut_slice();
        let mut at = 0usize;
        for _ in 0..steps {
            let off = slot(at);
            at = u64::from_le_bytes(s[off..off + 8].try_into().unwrap()) as usize;
        }
        at as u64
    }
}

fn slot(p: usize) -> usize {
    p * PAGE + ((p + p / 32) % 64) * 64
}

/// Writes `len` bytes of a known pattern to a file, for the `read` against `mmap` comparison.
pub fn write_file(path: &Path, len: usize) -> std::io::Result<()> {
    let mut f = File::create(path)?;
    let mut r = Rng(3);
    let mut buf = vec![0u8; 1 << 20];
    let mut left = len;
    while left > 0 {
        for b in buf.iter_mut() {
            *b = r.next_u64() as u8;
        }
        let n = left.min(buf.len());
        f.write_all(&buf[..n])?;
        left -= n;
    }
    f.sync_all()
}

/// The sum of all bytes of the file, read into a 1 MiB buffer with `read(2)`. The data is copied into the buffer.
pub fn sum_by_read(path: &Path) -> std::io::Result<u64> {
    let mut f = File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut s = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(s);
        }
        s += buf[..n].iter().map(|&b| b as u64).sum::<u64>();
    }
}

/// The same sum through a read-only `mmap` of the file. Nothing is copied, but each page of the file is mapped into the
/// process on first touch, a minor fault per page unless `populate` maps them all up front.
pub fn sum_by_mmap(path: &Path, populate: bool) -> std::io::Result<u64> {
    use std::os::fd::AsRawFd;
    let f = File::open(path)?;
    let len = f.metadata()?.len() as usize;
    let mut flags = libc::MAP_PRIVATE;
    #[cfg(target_os = "linux")]
    if populate {
        flags |= libc::MAP_POPULATE;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = populate;
    // SAFETY: a read-only private mapping of a file we hold open; the result is checked against MAP_FAILED.
    let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, flags, f.as_raw_fd(), 0) };
    if p == libc::MAP_FAILED {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: the mapping is `len` readable bytes and stays alive until `munmap` below. The file must not be truncated
    // while mapped, and this function owns the only handle to it.
    let s = unsafe { std::slice::from_raw_parts(p as *const u8, len) };
    let sum = s.iter().map(|&b| b as u64).sum::<u64>();
    // SAFETY: unmapping exactly what was mapped; `s` is not used afterwards.
    unsafe { libc::munmap(p, len) };
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_is_zeroed_and_writable() {
        let mut m = Map::new(PAGE * 4, false, false).unwrap();
        assert!(m.as_mut_slice().iter().all(|&b| b == 0));
        m.as_mut_slice()[PAGE * 4 - 1] = 9;
        assert_eq!(m.as_mut_slice()[PAGE * 4 - 1], 9);
        assert_eq!(m.len(), PAGE * 4);
    }

    #[test]
    fn the_first_touch_faults_about_once_per_page() {
        let t = touch_twice(2000).unwrap();
        if cfg!(target_os = "linux") {
            assert!(t.faults >= 1800, "{} faults for 2000 pages", t.faults); // other test threads may add more
        }
        assert!(t.first_ns_per_page > 0.0 && t.second_ns_per_page > 0.0);
    }

    #[test]
    fn the_page_ring_is_one_cycle() {
        let mut r = PageRing::new(300, false, 5).unwrap();
        assert_eq!(r.pages(), 300);
        assert_eq!(r.walk(300), 0);
        assert_ne!(r.walk(299), 0);
    }

    #[test]
    fn read_and_mmap_agree() {
        let path = std::env::temp_dir().join(format!("mh-test-{}", std::process::id()));
        write_file(&path, 3 * (1 << 20) + 123).unwrap();
        let a = sum_by_read(&path).unwrap();
        let b = sum_by_mmap(&path, false).unwrap();
        let c = sum_by_mmap(&path, true).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(a, b);
        assert_eq!(a, c);
        assert!(a > 0);
    }
}
