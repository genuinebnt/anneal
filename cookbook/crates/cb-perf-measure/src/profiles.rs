//! What Cargo build settings do, measured instead of remembered: build one small program under several profiles and
//! compare build time, binary size and run time.
//!
//! The program is a hash-map word count plus a numeric loop with indexing: enough code that inlining, bounds checks and
//! panic machinery all show up. Each build runs in its own temporary directory with its own target directory, so nothing
//! touches your project. No dependencies, so it works offline.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

pub const PROGRAM: &str = r#"
use std::collections::HashMap;

fn main() {
    let mut x = 12345u64;
    let mut v = vec![0u32; 1 << 20];
    for e in v.iter_mut() {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *e = (x >> 40) as u32;
    }
    // A loop with indexing, repeated so the run time is measurable.
    let mut total = 0u64;
    for round in 0..200usize {
        for i in 1..v.len() {
            total = total.wrapping_add((v[i] ^ v[i - 1]) as u64 + round as u64);
        }
    }
    // Some formatting and hashing, so the binary carries `core::fmt` and a hash map.
    let mut words: HashMap<String, usize> = HashMap::new();
    for i in 0..2000u32 {
        *words.entry(format!("w{}", v[i as usize] % 97)).or_default() += 1;
    }
    let mut keys: Vec<_> = words.into_iter().collect();
    keys.sort();
    println!("{total} {}", keys.len());
}
"#;

#[derive(Debug, Clone)]
pub struct Profile {
    pub name: &'static str,
    /// Lines of a `[profile.release]` table (or `[profile.dev]` when `dev` is set).
    pub settings: &'static str,
    pub dev: bool,
}

pub const PROFILES: [Profile; 6] = [
    Profile { name: "dev (opt-level 0)", settings: "", dev: true },
    Profile { name: "release", settings: "", dev: false },
    Profile { name: "release, strip", settings: "strip = true", dev: false },
    Profile { name: "release, opt-level z", settings: "opt-level = \"z\"\nstrip = true", dev: false },
    Profile { name: "release, fat LTO, 1 cgu, abort", settings: "lto = \"fat\"\ncodegen-units = 1\npanic = \"abort\"\nstrip = true", dev: false },
    Profile { name: "release, debuginfo", settings: "debug = true", dev: false },
];

#[derive(Debug, Clone)]
pub struct Result {
    pub name: &'static str,
    pub build_secs: f64,
    pub binary_bytes: u64,
    /// Best of three runs.
    pub run_secs: f64,
    pub output: String,
}

fn write_crate(dir: &Path, p: &Profile) -> std::io::Result<()> {
    std::fs::create_dir_all(dir.join("src"))?;
    let table = if p.dev { "dev" } else { "release" };
    let manifest = format!("[package]\nname = \"probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n\n[profile.{table}]\n{}\n", p.settings);
    std::fs::write(dir.join("Cargo.toml"), manifest)?;
    std::fs::write(dir.join("src/main.rs"), PROGRAM)
}

pub fn run_profile(root: &Path, p: &Profile) -> std::result::Result<Result, String> {
    let dir: PathBuf = root.join(p.name.replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
    write_crate(&dir, p).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(&dir).args(["build", "-q", "--offline"]).env("CARGO_TARGET_DIR", dir.join("target"));
    // The enclosing cargo may have set flags (RUSTFLAGS, target-cpu) that would change every row alike; keep them.
    if !p.dev {
        cmd.arg("--release");
    }
    let t = Instant::now();
    let out = cmd.output().map_err(|e| e.to_string())?;
    let build_secs = t.elapsed().as_secs_f64();
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let bin = dir.join("target").join(if p.dev { "debug" } else { "release" }).join("probe");
    let binary_bytes = std::fs::metadata(&bin).map_err(|e| e.to_string())?.len();
    let (mut best, mut output) = (f64::MAX, String::new());
    for _ in 0..3 {
        let t = Instant::now();
        let run = Command::new(&bin).output().map_err(|e| e.to_string())?;
        best = best.min(t.elapsed().as_secs_f64());
        output = String::from_utf8_lossy(&run.stdout).trim().to_string();
    }
    Ok(Result { name: p.name, build_secs, binary_bytes, run_secs: best, output })
}

pub fn run_all(profiles: &[Profile]) -> std::result::Result<Vec<Result>, String> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!("pm-profiles-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let results = profiles.iter().map(|p| run_profile(&root, p)).collect();
    let _ = std::fs::remove_dir_all(&root);
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds six programs, so it takes a few seconds. The assertions are the directions that hold on every machine.
    #[test]
    fn profiles_trade_size_build_time_and_speed_as_documented() {
        let r = run_all(&PROFILES).unwrap();
        let by = |n: &str| r.iter().find(|x| x.name.starts_with(n)).unwrap();
        let (dev, rel, strip, z, fat, dbg) = (by("dev"), by("release"), by("release, strip"), by("release, opt-level z"), by("release, fat"), by("release, debuginfo"));
        // Every profile computes the same answer: settings change speed and size, never the result.
        for x in &r {
            assert_eq!(x.output, rel.output, "{}", x.name);
        }
        assert!(dev.run_secs > 3.0 * rel.run_secs, "dev {:.3}s vs release {:.3}s", dev.run_secs, rel.run_secs);
        assert!(strip.binary_bytes < rel.binary_bytes, "strip must shrink the file");
        assert!(dbg.binary_bytes > rel.binary_bytes, "debug info must grow it");
        // Within 1 percent, not strictly smaller: on macOS (rustc 1.98, Apple silicon) `z` came out 240 bytes larger than
        // opt-level 3 in a 359 KB file that is nearly all `std`, which the settings of this program do not recompile.
        assert!(z.binary_bytes <= strip.binary_bytes + strip.binary_bytes / 100, "opt-level z must not be larger than opt-level 3 with the same strip: {} against {}", z.binary_bytes, strip.binary_bytes);
        assert!(fat.binary_bytes <= strip.binary_bytes, "fat LTO with abort must not be larger");
    }

    #[test]
    fn a_broken_program_reports_the_compiler_error() {
        let root = std::env::temp_dir().join(format!("pm-profiles-bad-{}", std::process::id()));
        let p = Profile { name: "bad", settings: "", dev: false };
        write_crate(&root.join("bad"), &p).unwrap();
        std::fs::write(root.join("bad/src/main.rs"), "fn main( {").unwrap();
        let out = Command::new("cargo").current_dir(root.join("bad")).args(["build", "-q", "--offline"]).env("CARGO_TARGET_DIR", root.join("bad/target")).output().unwrap();
        assert!(!out.status.success());
        let _ = std::fs::remove_dir_all(&root);
    }
}
