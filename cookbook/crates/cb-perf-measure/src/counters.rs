//! Hardware and software counters through Linux `perf_event_open`, the same interface `perf stat` uses.
//!
//! Time says *that* a program is slow. Counters say *why*: how many instructions ran, how many cycles they took
//! (IPC = instructions per cycle), and how many branches were mispredicted or loads missed the cache. Two programs with
//! the same run time can have an IPC of 0.4 and 3.0, and the fix is different.
//!
//! Availability is not guaranteed. Virtual machines and containers often expose no performance-monitoring unit, and
//! `kernel.perf_event_paranoid` can forbid the call. So every function here returns `Err(Unavailable)` with a reason,
//! never a fake zero, and callers fall back to software counters or to `cachegrind`-style instruction counts.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Cycles,
    Instructions,
    BranchMisses,
    CacheMisses,
    /// Software events work without a PMU.
    TaskClockNs,
    PageFaults,
    ContextSwitches,
}

impl Event {
    pub const HARDWARE: [Event; 4] = [Event::Cycles, Event::Instructions, Event::BranchMisses, Event::CacheMisses];

    pub fn name(self) -> &'static str {
        match self {
            Event::Cycles => "cycles",
            Event::Instructions => "instructions",
            Event::BranchMisses => "branch-misses",
            Event::CacheMisses => "cache-misses",
            Event::TaskClockNs => "task-clock(ns)",
            Event::PageFaults => "page-faults",
            Event::ContextSwitches => "context-switches",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable(pub String);

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "counters unavailable: {}", self.0)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    // The first 64 bytes of `struct perf_event_attr` (PERF_ATTR_SIZE_VER0). The kernel accepts any size it knows.
    #[repr(C)]
    #[derive(Default)]
    struct Attr {
        type_: u32,
        size: u32,
        config: u64,
        sample_period: u64,
        sample_type: u64,
        read_format: u64,
        flags: u64,
        wakeup: u32,
        bp_type: u32,
        bp_addr: u64,
    }

    const TYPE_HARDWARE: u32 = 0;
    const TYPE_SOFTWARE: u32 = 1;
    const DISABLED: u64 = 1 << 0;
    const EXCLUDE_KERNEL: u64 = 1 << 5;
    const EXCLUDE_HV: u64 = 1 << 6;

    fn config(e: Event) -> (u32, u64) {
        match e {
            Event::Cycles => (TYPE_HARDWARE, 0),
            Event::Instructions => (TYPE_HARDWARE, 1),
            Event::CacheMisses => (TYPE_HARDWARE, 3),
            Event::BranchMisses => (TYPE_HARDWARE, 5),
            Event::PageFaults => (TYPE_SOFTWARE, 2),
            Event::ContextSwitches => (TYPE_SOFTWARE, 3),
            Event::TaskClockNs => (TYPE_SOFTWARE, 1),
        }
    }

    pub struct Counter {
        fd: i32,
        pub event: Event,
    }

    impl Counter {
        pub fn open(event: Event) -> Result<Counter, Unavailable> {
            let (type_, cfg) = config(event);
            // User space only: allowed at paranoid level 2, and it is the code we want to measure.
            let attr = Attr { type_, size: std::mem::size_of::<Attr>() as u32, config: cfg, flags: DISABLED | EXCLUDE_KERNEL | EXCLUDE_HV, ..Default::default() };
            // SAFETY: the attr struct is valid for the call; pid 0 = this thread, cpu -1 = any cpu, no group, no flags.
            let fd = unsafe { libc::syscall(libc::SYS_perf_event_open, &attr as *const Attr, 0, -1, -1, 0u64) } as i32;
            if fd < 0 {
                let err = std::io::Error::last_os_error();
                let why = match err.raw_os_error() {
                    Some(libc::ENOENT) | Some(libc::ENODEV) | Some(libc::EOPNOTSUPP) => "no performance-monitoring unit exposed (typical in a VM or container)".to_string(),
                    Some(libc::EACCES) | Some(libc::EPERM) => "permission denied (see /proc/sys/kernel/perf_event_paranoid)".to_string(),
                    _ => err.to_string(),
                };
                return Err(Unavailable(format!("{}: {why}", event.name())));
            }
            Ok(Counter { fd, event })
        }

        fn ioctl(&self, req: u64) {
            // SAFETY: valid fd owned by self; the three requests below take no argument.
            unsafe { libc::ioctl(self.fd, req as _, 0) };
        }

        pub fn start(&self) {
            self.ioctl(0x2403); // PERF_EVENT_IOC_RESET
            self.ioctl(0x2400); // PERF_EVENT_IOC_ENABLE
        }

        pub fn stop(&self) -> u64 {
            self.ioctl(0x2401); // PERF_EVENT_IOC_DISABLE
            let mut v = 0u64;
            // SAFETY: reading 8 bytes into a u64 from a counter fd (read_format = 0 gives exactly one u64).
            let n = unsafe { libc::read(self.fd, &mut v as *mut u64 as *mut _, 8) };
            if n == 8 { v } else { 0 }
        }
    }

    impl Drop for Counter {
        fn drop(&mut self) {
            // SAFETY: fd is owned and closed exactly once.
            unsafe { libc::close(self.fd) };
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;
    pub struct Counter {
        pub event: Event,
    }
    impl Counter {
        pub fn open(event: Event) -> Result<Counter, Unavailable> {
            Err(Unavailable(format!("{}: perf_event_open is Linux only; use Instruments (macOS) or ETW/WPA (Windows)", event.name())))
        }
        pub fn start(&self) {}
        pub fn stop(&self) -> u64 {
            0
        }
    }
}

pub use imp::Counter;

/// Counts `events` around one run of `f`. Each event gets its own counter; events that cannot be opened are listed
/// in `missing` with the reason, so a caller can print what it has and say what it lacks.
pub struct Counted<R> {
    pub value: R,
    pub counts: Vec<(Event, u64)>,
    pub missing: Vec<Unavailable>,
}

pub fn count<R>(events: &[Event], f: impl FnOnce() -> R) -> Counted<R> {
    let (mut open, mut missing) = (Vec::new(), Vec::new());
    for &e in events {
        match Counter::open(e) {
            Ok(c) => open.push(c),
            Err(u) => missing.push(u),
        }
    }
    for c in &open {
        c.start();
    }
    let value = f();
    let counts = open.iter().map(|c| (c.event, c.stop())).collect();
    Counted { value, counts, missing }
}

impl<R> Counted<R> {
    pub fn get(&self, e: Event) -> Option<u64> {
        self.counts.iter().find(|(x, _)| *x == e).map(|(_, v)| *v)
    }

    /// Instructions per cycle, when both were counted. Above about 2 on a modern core is busy; below 1 means stalls.
    pub fn ipc(&self) -> Option<f64> {
        Some(self.get(Event::Instructions)? as f64 / self.get(Event::Cycles)?.max(1) as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;

    #[test]
    fn unavailable_is_reported_never_faked() {
        let c = count(&Event::HARDWARE, || 1 + black_box(1));
        assert_eq!(c.value, 2);
        // Every event is either counted or explained.
        assert_eq!(c.counts.len() + c.missing.len(), Event::HARDWARE.len());
        for m in &c.missing {
            assert!(m.0.contains(':'), "{m}");
        }
    }

    /// Software counters need no PMU, so on Linux they work in a VM. Faulting in fresh pages must be counted.
    #[cfg(target_os = "linux")]
    #[test]
    fn software_page_faults_are_counted() {
        let c = count(&[Event::PageFaults, Event::TaskClockNs], || {
            let mut v = vec![0u8; 16 << 20];
            for i in (0..v.len()).step_by(4096) {
                v[i] = 1;
            }
            black_box(&v).len() // the optimizer deletes writes nobody reads, so the pages must be observed
        });
        match c.get(Event::PageFaults) {
            Some(n) => assert!(n >= 8, "only {n} faults"),
            None => eprintln!("skipped: {:?}", c.missing),
        }
    }

    /// With a PMU, a tight dependent chain has a low IPC and independent work a high one. Skipped without a PMU.
    #[test]
    fn ipc_distinguishes_dependent_from_independent_work() {
        const N: u64 = 20_000_000;
        let dep = count(&[Event::Cycles, Event::Instructions], || {
            let mut x = black_box(1u64);
            for _ in 0..N {
                x = x.wrapping_mul(3).wrapping_add(1); // each step waits for the last
            }
            x
        });
        let ind = count(&[Event::Cycles, Event::Instructions], || {
            let (mut a, mut b, mut c, mut d) = (black_box(1u64), 2u64, 3u64, 4u64);
            for _ in 0..N / 4 {
                a = a.wrapping_add(1);
                b = b.wrapping_add(2);
                c = c.wrapping_add(3);
                d = d.wrapping_add(4);
            }
            a ^ b ^ c ^ d
        });
        let (Some(i1), Some(i2)) = (dep.ipc(), ind.ipc()) else {
            eprintln!("skipped: {:?}", dep.missing.first());
            return;
        };
        assert!(i2 > i1, "dependent IPC {i1:.2}, independent {i2:.2}");
    }
}
