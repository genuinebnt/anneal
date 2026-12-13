//! Reading assembly on more than one instruction set.
//!
//! The same Rust, compiled for four targets, with `rustc --emit asm`. Emitting assembly needs no linker and no run-time
//! support for the target, so the virtual machine that builds this crate (x86-64 Linux) can produce the assembly for the
//! Windows, Linux-on-ARM and Apple-silicon targets as well. It cannot run any of them.
//!
//! | Target | Why it is here |
//! |---|---|
//! | `x86_64-unknown-linux-gnu` | System V x86-64: servers and most Linux desktops |
//! | `x86_64-pc-windows-msvc` | The Windows x64 calling convention, which differs from System V |
//! | `aarch64-unknown-linux-gnu` | 64-bit ARM servers (Graviton, Ampere) |
//! | `aarch64-apple-darwin` | Apple silicon, the M-series Macs |
//!
//! The target standard libraries must be installed (`rustup target add ...`); [`available`] says which are.

pub mod handwritten;

use std::path::PathBuf;
use std::process::Command;

pub const SOURCE: &str = include_str!("../snippets/kernels.rs");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    X86Linux,
    X86Windows,
    ArmLinux,
    ArmApple,
}

pub const ALL: [Target; 4] = [Target::X86Linux, Target::X86Windows, Target::ArmLinux, Target::ArmApple];

impl Target {
    pub fn triple(self) -> &'static str {
        match self {
            Target::X86Linux => "x86_64-unknown-linux-gnu",
            Target::X86Windows => "x86_64-pc-windows-msvc",
            Target::ArmLinux => "aarch64-unknown-linux-gnu",
            Target::ArmApple => "aarch64-apple-darwin",
        }
    }

    pub fn is_arm(self) -> bool {
        matches!(self, Target::ArmLinux | Target::ArmApple)
    }
}

/// Targets whose standard library is installed, so assembly can be emitted for them.
pub fn available() -> Vec<Target> {
    let out = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into())).args(["--print", "sysroot"]).output();
    let Ok(out) = out else { return Vec::new() };
    let root = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    ALL.into_iter().filter(|t| root.join("lib/rustlib").join(t.triple()).is_dir()).collect()
}

/// `extra` is passed to rustc as codegen flags, such as `-C target-feature=+lse`.
pub fn compile(source: &str, target: Target, extra: &[&str]) -> Result<String, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("asm-reading-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (src, out) = (dir.join("lib.rs"), dir.join("lib.s"));
    std::fs::write(&src, source).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into()));
    cmd.args(["--edition", "2021", "--crate-type", "lib", "--emit", "asm", "--target", target.triple()]);
    cmd.args(["-C", "opt-level=3", "-C", "codegen-units=1", "-C", "debuginfo=0", "-C", "panic=abort"]);
    cmd.args(extra).arg("-o").arg(&out).arg(&src);
    let run = cmd.output().map_err(|e| e.to_string())?;
    let result = if run.status.success() { std::fs::read_to_string(&out).map_err(|e| e.to_string()) } else { Err(String::from_utf8_lossy(&run.stderr).into_owned()) };
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The instructions of `name`, one per line, trimmed, without labels, directives or comments. Apple targets prefix
/// symbols with an underscore, so both spellings are tried.
pub fn function(asm: &str, name: &str) -> Option<Vec<String>> {
    let labels = [format!("{name}:"), format!("_{name}:")];
    let mut lines = asm.lines().skip_while(|l| !labels.iter().any(|x| l.trim_end() == x));
    lines.next()?;
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim();
        // A label that is not a local one (`.L...` on ELF and COFF, `L...` on Apple) starts the next symbol.
        let is_label = !l.starts_with(char::is_whitespace) && t.ends_with(':') && !t.contains(' ');
        let local = t.starts_with(".L") || (t.starts_with('L') && t[1..].starts_with(|c: char| c.is_ascii_uppercase()));
        if is_label && !local {
            break;
        }
        if t.starts_with(".cfi_endproc") || t.starts_with(".Lfunc_end") || t.starts_with(".seh_endproc") || t.starts_with(".def") || t.starts_with(".subsections") {
            break;
        }
        if t.is_empty() || t.starts_with('.') || t.starts_with('#') || t.starts_with("//") || t.starts_with(';') || is_label {
            continue;
        }
        out.push(t.to_string());
    }
    Some(out)
}

/// The mnemonics (first word) of the instructions.
pub fn mnemonics(body: &[String]) -> Vec<&str> {
    body.iter().filter_map(|l| l.split_whitespace().next()).collect()
}
