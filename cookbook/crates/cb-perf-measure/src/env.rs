//! The state of the machine that decides how much a benchmark can be trusted, and pinning a thread to one core.
//!
//! A benchmark result is a fact about the program *and* the machine. The probe lists what it could read and what to do
//! about each finding. Linux reads `/sys` and `/proc`; macOS and Windows have no such files, so the probe says which tool
//! to use instead.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub name: &'static str,
    pub value: String,
    /// What this means for a benchmark; `None` when the setting is fine.
    pub advice: Option<&'static str>,
}

#[cfg(target_os = "linux")]
fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

pub fn logical_cpus() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

#[cfg(target_os = "linux")]
pub fn probe() -> Vec<Finding> {
    let mut out = vec![Finding { name: "logical cpus", value: logical_cpus().to_string(), advice: None }];
    match read("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor") {
        Some(g) => {
            let advice = (g != "performance").then_some("the governor can change the clock mid-run; use `performance` while benchmarking");
            out.push(Finding { name: "cpu governor", value: g, advice });
        }
        None => out.push(Finding { name: "cpu governor", value: "not exposed (virtual machine or container?)".into(), advice: Some("you cannot control the clock here; repeat runs and trust only large differences") }),
    }
    if let Some(v) = read("/sys/devices/system/cpu/intel_pstate/no_turbo") {
        let on = v == "0";
        out.push(Finding { name: "intel turbo", value: if on { "on".into() } else { "off".into() }, advice: on.then_some("turbo makes the first seconds faster than the rest; disable it for steady numbers") });
    }
    if let Some(v) = read("/sys/devices/system/cpu/smt/active") {
        out.push(Finding { name: "smt (hyper-threads)", value: v.clone(), advice: (v == "1").then_some("a busy sibling thread shares your core's execution units; pin to one thread of each core") });
    }
    if let Some(v) = read("/proc/sys/kernel/perf_event_paranoid") {
        let n: i32 = v.parse().unwrap_or(2);
        out.push(Finding { name: "perf_event_paranoid", value: v, advice: (n > 2).then_some("hardware counters are blocked for unprivileged users") });
    }
    if let Some(v) = read("/proc/sys/kernel/randomize_va_space") {
        out.push(Finding { name: "aslr", value: v.clone(), advice: (v != "0").then_some("address layout changes per run, which can shift cache and alignment effects between runs") });
    }
    if let Some(l) = read("/proc/loadavg") {
        let one: f64 = l.split_whitespace().next().and_then(|x| x.parse().ok()).unwrap_or(0.0);
        out.push(Finding { name: "load average (1 min)", value: format!("{one:.2}"), advice: (one > logical_cpus() as f64 * 0.5).then_some("the machine is busy; other processes will add noise") });
    }
    out
}

#[cfg(target_os = "macos")]
pub fn probe() -> Vec<Finding> {
    vec![
        Finding { name: "logical cpus", value: logical_cpus().to_string(), advice: None },
        Finding { name: "frequency and counters", value: "not readable from files".into(), advice: Some("use Instruments (Time Profiler, CPU Counters) and `powermetrics`; Apple silicon has no way to pin a thread to a core, only a QoS class") },
    ]
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn probe() -> Vec<Finding> {
    vec![
        Finding { name: "logical cpus", value: logical_cpus().to_string(), advice: None },
        Finding { name: "frequency and counters", value: "not read by this crate".into(), advice: Some("use Windows Performance Recorder and Analyzer (ETW) or VTune; set the power plan to High performance") },
    ]
}

/// Pins the calling thread to one logical cpu. Returns the cpu it ended up on (`sched_getcpu`) so a test can check.
/// Linux only; elsewhere returns `Err` with the reason.
#[cfg(target_os = "linux")]
pub fn pin_to_cpu(cpu: usize) -> Result<usize, String> {
    if cpu >= libc::CPU_SETSIZE as usize {
        return Err(format!("cpu {cpu} is beyond the {} a cpu set can hold", libc::CPU_SETSIZE));
    }
    // SAFETY: cpu_set_t is plain data; CPU_ZERO/SET only touch it; sched_setaffinity(0, ..) means this thread.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_ZERO(&mut set);
        libc::CPU_SET(cpu, &mut set);
        if libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // The thread moves at its next scheduling point; yield once so `sched_getcpu` sees the new core.
        libc::sched_yield();
        Ok(libc::sched_getcpu() as usize)
    }
}

#[cfg(not(target_os = "linux"))]
pub fn pin_to_cpu(_cpu: usize) -> Result<usize, String> {
    Err("thread pinning by cpu number is Linux only (macOS has QoS classes, Windows has SetThreadAffinityMask)".into())
}

/// A macOS quality-of-service class: the only say a program has in which cores of Apple silicon run a thread. It is a hint
/// to the scheduler, not a pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Qos {
    /// Scheduled for latency: performance cores first.
    UserInteractive,
    /// What a thread has if nobody says anything.
    Default,
    /// Long work the user can wait for.
    Utility,
    /// Maintenance: kept to the efficiency cores.
    Background,
}

impl Qos {
    pub fn name(self) -> &'static str {
        match self {
            Qos::UserInteractive => "user-interactive",
            Qos::Default => "default",
            Qos::Utility => "utility",
            Qos::Background => "background",
        }
    }
}

/// Gives the calling thread a quality-of-service class. macOS only; elsewhere returns `Err` with the reason.
pub fn set_qos(q: Qos) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use libc::qos_class_t::*;
        let class = match q {
            Qos::UserInteractive => QOS_CLASS_USER_INTERACTIVE,
            Qos::Default => QOS_CLASS_DEFAULT,
            Qos::Utility => QOS_CLASS_UTILITY,
            Qos::Background => QOS_CLASS_BACKGROUND,
        };
        // SAFETY: changes only the calling thread's scheduling class; 0 is the relative priority within the class.
        match unsafe { libc::pthread_set_qos_class_self_np(class, 0) } {
            0 => Ok(()),
            e => Err(std::io::Error::from_raw_os_error(e).to_string()),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(format!("the {} class is a macOS quality of service; use pin_to_cpu on Linux", q.name()))
    }
}

/// The logical cpu the calling thread is on now (it may move at any time). `None` where this crate cannot ask.
pub fn current_cpu() -> Option<usize> {
    #[cfg(target_os = "linux")]
    // SAFETY: sched_getcpu has no preconditions.
    return usize::try_from(unsafe { libc::sched_getcpu() }).ok();
    #[cfg(target_os = "macos")]
    {
        let mut cpu = 0usize;
        // SAFETY: writes one size_t to `cpu`.
        (unsafe { libc::pthread_cpu_number_np(&mut cpu) } == 0).then_some(cpu)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    None
}

/// The cpus this process may run on (respects cgroup and taskset limits).
#[cfg(target_os = "linux")]
pub fn allowed_cpus() -> Vec<usize> {
    // SAFETY: as above.
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        if libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut set) != 0 {
            return Vec::new();
        }
        (0..libc::CPU_SETSIZE as usize).filter(|&i| libc::CPU_ISSET(i, &set)).collect()
    }
}

#[cfg(not(target_os = "linux"))]
pub fn allowed_cpus() -> Vec<usize> {
    (0..logical_cpus()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_always_reports_cpus_and_never_panics() {
        let p = probe();
        assert!(p.iter().any(|f| f.name == "logical cpus" && f.value.parse::<usize>().unwrap() >= 1));
        for f in &p {
            assert!(!f.value.is_empty());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_has_no_pinning_but_takes_a_qos_class_and_says_which_cpu() {
        let err = pin_to_cpu(0).unwrap_err();
        assert!(err.contains("Linux only") && err.contains("QoS"), "{err}");
        // On a fresh thread: a class cannot be raised back once lowered for the test runner's threads.
        std::thread::spawn(|| {
            for q in [Qos::UserInteractive, Qos::Default, Qos::Utility, Qos::Background] {
                assert_eq!(set_qos(q), Ok(()), "{}", q.name());
                assert!(current_cpu().is_some_and(|c| c < logical_cpus()));
            }
        })
        .join()
        .unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinning_moves_the_thread_to_the_requested_cpu() {
        let cpus = allowed_cpus();
        assert!(!cpus.is_empty());
        // Do it on a fresh thread so the test runner's own threads keep their affinity.
        let target = *cpus.last().unwrap();
        let got = std::thread::spawn(move || pin_to_cpu(target)).join().unwrap();
        assert_eq!(got, Ok(target));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn pinning_to_a_cpu_that_does_not_exist_fails() {
        let r = std::thread::spawn(|| pin_to_cpu(100_000)).join().unwrap();
        assert!(r.is_err());
    }
}
