//! What the kernel says a process did: CPU time, page faults, context switches, peak memory. Works on Linux and macOS
//! (`getrusage`); no special permission needed, unlike hardware counters. On other systems `snapshot` returns `None`.
//!
//! Page faults and context switches are cheap clues. A benchmark with many involuntary context switches ran while
//! something else wanted the core. A benchmark with many page faults is paying for first-touch memory, not computing.

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub user_secs: f64,
    pub system_secs: f64,
    /// Peak resident set size in KiB.
    pub max_rss_kib: u64,
    pub minor_faults: u64,
    pub major_faults: u64,
    pub voluntary_switches: u64,
    pub involuntary_switches: u64,
}

impl std::ops::Sub for Usage {
    type Output = Usage;
    fn sub(self, o: Usage) -> Usage {
        Usage {
            user_secs: self.user_secs - o.user_secs,
            system_secs: self.system_secs - o.system_secs,
            max_rss_kib: self.max_rss_kib, // a peak does not subtract
            minor_faults: self.minor_faults - o.minor_faults,
            major_faults: self.major_faults - o.major_faults,
            voluntary_switches: self.voluntary_switches - o.voluntary_switches,
            involuntary_switches: self.involuntary_switches - o.involuntary_switches,
        }
    }
}

#[cfg(unix)]
pub fn snapshot() -> Option<Usage> {
    // SAFETY: `getrusage` writes into the struct we pass; a zeroed `rusage` is a valid value for it.
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut r) } != 0 {
        return None;
    }
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    // Linux reports ru_maxrss in KiB; macOS reports bytes.
    let rss = if cfg!(target_os = "macos") { r.ru_maxrss as u64 / 1024 } else { r.ru_maxrss as u64 };
    Some(Usage {
        user_secs: tv(r.ru_utime),
        system_secs: tv(r.ru_stime),
        max_rss_kib: rss,
        minor_faults: r.ru_minflt as u64,
        major_faults: r.ru_majflt as u64,
        voluntary_switches: r.ru_nvcsw as u64,
        involuntary_switches: r.ru_nivcsw as u64,
    })
}

#[cfg(not(unix))]
pub fn snapshot() -> Option<Usage> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn touching_fresh_memory_causes_minor_faults() {
        let before = snapshot().unwrap();
        let mut v = vec![0u8; 64 << 20]; // calloc: pages are mapped lazily, so nothing is touched yet
        for i in (0..v.len()).step_by(4096) {
            v[i] = 1; // first touch of each 4 KiB page
        }
        std::hint::black_box(&v);
        let d = snapshot().unwrap() - before;
        // 64 MiB / 4 KiB = 16384 pages. With transparent huge pages the count is far lower, so allow for it.
        assert!(d.minor_faults >= 30, "only {} minor faults", d.minor_faults);
        assert!(snapshot().unwrap().max_rss_kib >= 60 * 1024);
    }

    #[test]
    fn cpu_time_grows_with_work() {
        let a = snapshot().unwrap();
        let end = std::time::Instant::now() + std::time::Duration::from_millis(60);
        while std::time::Instant::now() < end {
            std::hint::black_box(0);
        }
        let d = snapshot().unwrap() - a;
        assert!(d.user_secs > 0.02, "user {}", d.user_secs);
    }
}
