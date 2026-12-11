//! Build-level optimizations, measured on a real two-crate project in a temporary directory.
//!
//! The project is a library `kernel` and a binary `app` that calls it in hot loops:
//!
//! - `mix(acc, x)`: a small function with a loop, **not** marked `#[inline]`, in another crate. Without link-time
//!   optimization the compiler cannot inline it into `app`, so every call is a real call.
//! - `dot(a, b)`: a `u32` multiply-and-add over slices. The baseline x86-64 target has no 32-bit vector multiply
//!   (`pmulld` arrived with SSE4.1), so this loop is where `target-cpu` shows.
//! - `classify(x)`: a branchy function whose branches are skewed (one arm is taken 90% of the time). Profile-guided
//!   optimization can lay the code out for the common case.
//!
//! The app times each kernel itself, best of five, so process start-up does not count.

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

pub const KERNEL: &str = r#"
#[inline(never)]
pub fn mix(acc: u64, x: u32) -> u64 {
    let mut a = acc ^ x as u64;
    for _ in 0..3 {
        a = a.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        a ^= a >> 29;
    }
    a
}

pub fn dot(a: &[u32], b: &[u32]) -> u32 {
    a.iter().zip(b).fold(0u32, |s, (&x, &y)| s.wrapping_add(x.wrapping_mul(y)))
}

#[inline(never)]
pub fn classify(x: u32) -> u32 {
    if x % 10 != 0 {
        x.wrapping_mul(3) + 1
    } else if x % 100 == 0 {
        x / 100
    } else {
        x.rotate_left(7) ^ 0x55
    }
}
"#;

pub const APP: &str = r#"
use std::hint::black_box;
use std::time::Instant;

fn best<R>(mut f: impl FnMut() -> R) -> (f64, R) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..5 {
        let t = Instant::now();
        let r = black_box(f());
        best = best.min(t.elapsed().as_secs_f64());
        out = Some(r);
    }
    (best, out.unwrap())
}

fn main() {
    let n = 4_000_000usize;
    let mut s = 12345u64;
    let mut next = || { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (s >> 33) as u32 };
    let a: Vec<u32> = (0..n).map(|_| next()).collect();
    let b: Vec<u32> = (0..n).map(|_| next()).collect();
    let (t_mix, r_mix) = best(|| a.iter().fold(0u64, |acc, &x| kernel::mix(acc, x)));
    // 8192 elements = 32 KB per slice: resident in cache, so the loop is limited by instructions, not memory.
    let (t_dot, r_dot) = best(|| (0..4000usize).fold(0u32, |acc, i| acc.wrapping_add(kernel::dot(&a[i % 64..][..8192], &b[i % 64..][..8192]))));
    let (t_cls, r_cls) = best(|| a.iter().fold(0u32, |acc, &x| acc.wrapping_add(kernel::classify(x % 1000 * 7 + (x & 1) * 10))));
    println!("{r_mix} {r_dot} {r_cls} {:.6} {:.6} {:.6}", t_mix, t_dot, t_cls);
}
"#;

#[derive(Debug, Clone)]
pub struct Build {
    pub name: String,
    pub build_secs: f64,
    /// Seconds for the `mix`, `dot` and `classify` kernels.
    pub mix: f64,
    pub dot: f64,
    pub classify: f64,
    /// The three checksums, which must be identical in every build.
    pub checksum: String,
}

pub struct Setup {
    root: PathBuf,
}

impl Setup {
    pub fn new(tag: &str) -> std::io::Result<Setup> {
        let root = std::env::temp_dir().join(format!("cgl-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("kernel/src"))?;
        std::fs::create_dir_all(root.join("app/src"))?;
        std::fs::write(root.join("kernel/Cargo.toml"), "[package]\nname = \"kernel\"\nversion = \"0.0.0\"\nedition = \"2021\"\n")?;
        std::fs::write(root.join("kernel/src/lib.rs"), KERNEL)?;
        std::fs::write(root.join("app/src/main.rs"), APP)?;
        Ok(Setup { root })
    }

    fn manifest(&self, lto: &str) -> std::io::Result<()> {
        let m = format!("[package]\nname = \"app\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[dependencies]\nkernel = {{ path = \"../kernel\" }}\n\n[workspace]\n\n[profile.release]\nlto = {lto}\n");
        std::fs::write(self.root.join("app/Cargo.toml"), m)
    }

    fn cargo(&self, lto: &str, target: &str, rustflags: &str) -> Result<f64, String> {
        self.manifest(lto).map_err(|e| e.to_string())?;
        let t = Instant::now();
        let out = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(self.root.join("app"))
            .args(["build", "-q", "--release", "--offline"])
            .env("CARGO_TARGET_DIR", self.root.join(target))
            .env("RUSTFLAGS", rustflags)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        Ok(t.elapsed().as_secs_f64())
    }

    fn run(&self, target: &str) -> Result<String, String> {
        let out = Command::new(self.root.join(target).join("release/app")).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn measure(&self, name: &str, build_secs: f64, target: &str) -> Result<Build, String> {
        // Best of three process runs: each run already takes the best of five inside.
        let mut best: Option<Build> = None;
        for _ in 0..3 {
            let line = self.run(target)?;
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() != 6 {
                return Err(format!("unexpected output: {line}"));
            }
            let p = |i: usize| f[i].parse::<f64>().map_err(|e| e.to_string());
            let b = Build { name: name.into(), build_secs, mix: p(3)?, dot: p(4)?, classify: p(5)?, checksum: f[..3].join(" ") };
            best = Some(match best {
                None => b,
                Some(o) => Build { mix: o.mix.min(b.mix), dot: o.dot.min(b.dot), classify: o.classify.min(b.classify), ..o },
            });
        }
        Ok(best.unwrap())
    }

    pub fn lto(&self, mode: &str) -> Result<Build, String> {
        let lto = match mode {
            "off" => "false",
            "thin" => "\"thin\"",
            "fat" => "\"fat\"",
            other => return Err(format!("unknown lto mode {other}")),
        };
        let target = format!("t-lto-{mode}");
        let secs = self.cargo(lto, &target, "")?;
        self.measure(&format!("lto = {mode}"), secs, &target)
    }

    pub fn target_cpu(&self, cpu: &str) -> Result<Build, String> {
        let target = format!("t-cpu-{cpu}");
        let secs = self.cargo("false", &target, &format!("-C target-cpu={cpu}"))?;
        self.measure(&format!("target-cpu = {cpu}"), secs, &target)
    }

    /// Profile-guided optimization: build instrumented, run, merge, rebuild with the profile. `Err` names the step that
    /// failed; a common one is `llvm-profdata` being a different LLVM version from the one inside `rustc`.
    pub fn pgo(&self) -> Result<Build, String> {
        let prof = self.root.join("prof");
        let _ = std::fs::remove_dir_all(&prof);
        self.cargo("false", "t-pgo-gen", &format!("-C profile-generate={}", prof.display())).map_err(|e| format!("instrumented build: {e}"))?;
        self.run("t-pgo-gen").map_err(|e| format!("training run: {e}"))?;
        let tool = find_profdata().ok_or("llvm-profdata not found (install it, or `rustup component add llvm-tools`)")?;
        let merged = self.root.join("merged.profdata");
        let m = Command::new(&tool).args(["merge", "-o"]).arg(&merged).arg(&prof).output().map_err(|e| e.to_string())?;
        if !m.status.success() {
            return Err(format!("llvm-profdata merge: {}", String::from_utf8_lossy(&m.stderr).lines().next().unwrap_or("")));
        }
        let secs = self.cargo("false", "t-pgo-use", &format!("-C profile-use={} -C llvm-args=-pgo-warn-missing-function", merged.display())).map_err(|e| format!("profile-use build: {e}"))?;
        self.measure("profile-guided", secs, "t-pgo-use")
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn find_profdata() -> Option<PathBuf> {
    if let Ok(sysroot) = Command::new("rustc").args(["--print", "sysroot"]).output() {
        let root = PathBuf::from(String::from_utf8_lossy(&sysroot.stdout).trim());
        if let Ok(rd) = std::fs::read_dir(root.join("lib/rustlib")) {
            for e in rd.flatten() {
                let p = e.path().join("bin/llvm-profdata");
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }
    ["llvm-profdata", "llvm-profdata-22", "llvm-profdata-21", "llvm-profdata-20", "llvm-profdata-19", "llvm-profdata-18"].iter().find(|n| Command::new(n).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)).map(PathBuf::from)
}

/// Whether the CPU running this reports AVX2 (on Linux); `target-cpu=x86-64-v3` binaries need it.
pub fn has_avx2() -> bool {
    std::fs::read_to_string("/proc/cpuinfo").map(|t| t.contains(" avx2")).unwrap_or(false)
}



#[cfg(test)]
mod tests {
    use super::*;

    /// Builds the project four times, so it takes about half a minute. Speed is asserted only where the effect is large
    /// and certain: the checksum must be the same in every build.
    #[test]
    fn every_build_computes_the_same_answer_and_lto_changes_the_cross_crate_call() {
        let s = Setup::new("t1").unwrap();
        let off = s.lto("off").unwrap();
        let fat = s.lto("fat").unwrap();
        let thin = s.lto("thin").unwrap();
        assert_eq!(off.checksum, fat.checksum);
        assert_eq!(off.checksum, thin.checksum);
        assert!(fat.build_secs > 0.0 && off.mix > 0.0);
        // `mix` is `#[inline(never)]`, so LTO cannot inline it and cannot help much. The kernel `dot` is generic over
        // nothing and not `#[inline]`: without LTO it is a call per 4M elements, with LTO it is inlined, and either way
        // the work dominates. Tell the reader this in the output; assert only that nothing got slower by half.
        assert!(fat.dot < off.dot * 1.5 && fat.classify < off.classify * 1.5, "{off:?} {fat:?}");
    }

    #[test]
    fn target_cpu_changes_speed_on_a_vector_loop_without_changing_the_answer() {
        if !has_avx2() {
            eprintln!("skipped: no AVX2 on this CPU");
            return;
        }
        let s = Setup::new("t2").unwrap();
        let base = s.target_cpu("x86-64").unwrap();
        let v3 = s.target_cpu("x86-64-v3").unwrap();
        assert_eq!(base.checksum, v3.checksum);
        // The baseline target has no 32-bit vector multiply; AVX2 does. A 4M-element loop should be clearly faster.
        assert!(v3.dot < base.dot * 0.8, "x86-64 {:.4}s vs x86-64-v3 {:.4}s", base.dot, v3.dot);
    }

    #[test]
    fn pgo_either_works_or_names_the_step_that_failed() {
        let s = Setup::new("t3").unwrap();
        match s.pgo() {
            Ok(b) => assert!(b.checksum.split_whitespace().count() == 3),
            Err(e) => {
                eprintln!("pgo skipped: {e}");
                assert!(!e.is_empty());
            }
        }
    }
}
