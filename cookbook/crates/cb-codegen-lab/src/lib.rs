//! What the compiler does with the code you write, shown two ways at once: as facts read from the assembly and as time.
//!
//! Each module is one question about code generation. Each keeps its functions in a file under `snippets/` that is
//! compiled **twice**: into this crate, where tests check every variant against a plain reference and the demo times
//! them, and on its own through `rustc --emit asm`, where tests read the instructions. So the assembly described is the
//! code that ran.
//!
//! | Module | Question |
//! |---|---|
//! | [`bce`] | When does a bounds check cost something, and what removes it? |
//! | [`inline`] | What does `#[inline(never)]`, `#[inline(always)]` and `#[cold]` change? |
//! | [`dispatch`] | What does a trait object cost compared with a generic or an enum? |
//! | [`mono`] | How much code does a generic function make, and what is the inner-function trick? |
//! | [`builds`] | What do LTO, `target-cpu` and profile-guided optimization change, measured on a real build? |
//!
//! The instruments (`bench`, `asm`, the rank test) come from `cb-perf-measure`; read that crate first. Run
//! `cargo run --release -p cb-codegen-lab` for every table and `cargo test --release -p cb-codegen-lab` for the checks.
//! A test about the assembly is a fact about the compiler this crate was built with, and may need a new threshold when
//! the toolchain changes. Timing tests assert a direction with a wide margin.

#![allow(clippy::missing_safety_doc, clippy::needless_range_loop)]

pub mod bce;
pub mod builds;
pub mod dispatch;
pub mod inline;
pub mod mono;

use perf_measure::asm::{Facts, Options, compile, facts};

/// Compile `source` once and return the facts of each named function, in order. Panics with the compiler's message
/// if the source does not compile or a name is missing.
pub fn facts_for(source: &str, names: &[&str]) -> Vec<(String, Facts)> {
    let asm = compile(source, &Options::default()).expect("snippet must compile");
    names.iter().map(|n| (n.to_string(), facts(&asm, n).unwrap_or_else(|| panic!("no function {n} in the assembly")))).collect()
}

/// The instruction count of every function in `asm` whose label contains `needle`, for code-size comparisons.
pub fn symbol_sizes(asm: &str, needle: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut current: Option<(String, usize)> = None;
    for line in asm.lines() {
        let t = line.trim();
        let is_label = !line.starts_with(char::is_whitespace) && t.ends_with(':') && !t.starts_with('.');
        if is_label {
            if let Some(c) = current.take() {
                out.push(c);
            }
            let name = t.trim_end_matches(':').to_string();
            if name.contains(needle) {
                current = Some((name, 0));
            }
        } else if let Some(c) = current.as_mut() {
            if t.starts_with(".Lfunc_end") || t.starts_with(".cfi_endproc") {
                out.push(current.take().unwrap());
            } else if !(t.is_empty() || t.starts_with('.') || t.starts_with('#') || t.starts_with("//") || t.starts_with(';')) {
                c.1 += 1;
            }
        }
    }
    if let Some(c) = current {
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_sizes_counts_instructions_per_matching_function() {
        let asm = "foo_a:\n\tmovl\t$1, %eax\n\tretq\n.Lfunc_end0:\nbar:\n\tnop\n.Lfunc_end1:\nfoo_b:\n\tnop\n\tnop\n\tnop\n.Lfunc_end2:\n";
        assert_eq!(symbol_sizes(asm, "foo"), vec![("foo_a".to_string(), 2), ("foo_b".to_string(), 3)]);
        assert!(symbol_sizes(asm, "zzz").is_empty());
    }
}
