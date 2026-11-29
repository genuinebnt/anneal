//! A tree-walking interpreter over the typed HIR. It is the *oracle* for the
//! stage-2 VM: both must print the same output and trap in the same situations.
//!
//! Semantics worth knowing (also in `docs/LANGUAGE.md`):
//! * Integers are 64-bit and **trap** on overflow (no wrapping), division by zero,
//!   and `i64::MIN / -1`.
//! * Arrays are references (aliasing is visible); structs, enums and tuples behave
//!   like values (copy-on-write through `Rc::make_mut`).
//! * `len(str)` counts UTF-8 bytes; `chars(s)` splits into one-scalar strings.
//! * Output is buffered while the program runs and written to the sink at the end
//!   (including on error), because the interpreter runs on a big-stack thread.
//! * Limits: recursion depth and a step budget ("fuel") turn runaway programs into errors.

use crate::sema::hir::*;
use crate::sema::types::DefId;
use crate::source::Span;
use std::collections::HashMap;
use std::fmt;
use std::io::Write;

// Reading order: this file (errors, limits, the entry point), value, calls, eval,
// matching, builtins. Each child file adds its own `impl Interp` block.
mod builtins; // println, len, to_str, ...
mod calls; // frames, the depth limit, consts
mod eval; // the expression evaluator, fuel, places
mod matching; // patterns at run time
mod value; // values, equality, operators and their traps

use value::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeErrorKind {
    Overflow,
    DivZero,
    Bounds,
    EmptyPop,
    Panic,
    AssertFail,
    DepthLimit,
    FuelExhausted,
    /// A bug (type confusion, unchecked program); never produced for a program that checks.
    Internal,
}

#[derive(Clone, Debug)]
pub struct TraceFrame {
    pub function: String,
    /// Where this function was called (for `main`, its own definition).
    pub call_site: Span,
    /// The call was inlined by the optimiser (only the VM at `-O3` reports this).
    pub inlined: bool,
}

#[derive(Clone, Debug)]
pub struct RuntimeError {
    pub kind: RuntimeErrorKind,
    pub message: String,
    /// The offending expression.
    pub span: Option<Span>,
    /// Innermost frame first.
    pub trace: Vec<TraceFrame>,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "runtime error: {}", self.message)?;
        let n = self.trace.len();
        for (i, fr) in self.trace.iter().enumerate() {
            if n > 12 && i == 6 {
                write!(f, "\n  ... {} more frames ...", n - 12)?;
            }
            if n > 12 && i >= 6 && i < n - 6 {
                continue;
            }
            write!(f, "\n  at {}", fr.function)?;
        }
        Ok(())
    }
}

impl RuntimeError {
    /// The error as the CLI prints it for both back ends: the [`fmt::Display`]
    /// text, the `-->` location of the failing expression, and one note per
    /// frame the optimiser inlined (those frames have no machine frame of
    /// their own, so the call site is the only evidence of the call).
    pub fn render(&self, file: &crate::source::SourceFile) -> String {
        let loc = |s: Span| {
            let lc = file.line_col_chars(s.start as usize);
            format!("{}:{}:{}", file.name, lc.line + 1, lc.col + 1)
        };
        let mut out = self.to_string();
        if let Some(s) = self.span {
            out.push_str(&format!("\n  --> {}", loc(s)));
        }
        for fr in self.trace.iter().filter(|f| f.inlined) {
            out.push_str(&format!(
                "\n  note: `{}` was inlined from {}",
                fr.function,
                loc(fr.call_site)
            ));
        }
        out
    }
}

impl std::error::Error for RuntimeError {}

#[derive(Clone, Copy, Debug)]
pub struct RunOptions {
    pub max_depth: usize,
    pub fuel: u64,
}

impl Default for RunOptions {
    fn default() -> Self {
        RunOptions {
            max_depth: 10_000,
            fuel: 200_000_000,
        }
    }
}

enum Flow {
    Break(Option<Value>),
    Continue,
    Return(Value),
    Err(Box<RuntimeError>),
}

type R<T> = Result<T, Flow>;

fn fail(kind: RuntimeErrorKind, message: impl Into<String>, span: Span) -> Flow {
    Flow::Err(Box::new(RuntimeError {
        kind,
        message: message.into(),
        span: Some(span),
        trace: vec![],
    }))
}

fn internal(message: &str) -> Flow {
    Flow::Err(Box::new(RuntimeError {
        kind: RuntimeErrorKind::Internal,
        message: format!("internal error: {message}"),
        span: None,
        trace: vec![],
    }))
}

enum ConstState {
    Running,
    Done(Value),
}

struct Interp<'a> {
    prog: &'a Program,
    out: Vec<u8>,
    fuel: u64,
    max_depth: usize,
    frames: Vec<TraceFrame>,
    locals: Vec<Value>,
    base: u32,
    consts: HashMap<DefId, ConstState>,
}

/// Run `main` with default limits, writing program output to `out`.
pub fn run(prog: &Program, out: &mut dyn Write) -> Result<(), RuntimeError> {
    run_with(prog, out, &RunOptions::default())
}

pub fn run_with(
    prog: &Program,
    out: &mut dyn Write,
    opts: &RunOptions,
) -> Result<(), RuntimeError> {
    let opts = *opts;
    let joined = std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(768 * 1024 * 1024)
            .spawn_scoped(s, || {
                let mut it = Interp {
                    prog,
                    out: Vec::new(),
                    fuel: opts.fuel,
                    max_depth: opts.max_depth,
                    frames: Vec::new(),
                    locals: Vec::new(),
                    base: 0,
                    consts: HashMap::new(),
                };
                let res = it.run_main();
                (it.out, res)
            })
            .map(|h| h.join())
    });
    let (buf, res) = match joined {
        Ok(Ok(x)) => x,
        _ => {
            return Err(RuntimeError {
                kind: RuntimeErrorKind::Internal,
                message: "interpreter thread failed".into(),
                span: None,
                trace: vec![],
            });
        }
    };
    if out.write_all(&buf).and_then(|_| out.flush()).is_err() {
        return Err(RuntimeError {
            kind: RuntimeErrorKind::Internal,
            message: "could not write program output".into(),
            span: None,
            trace: vec![],
        });
    }
    res
}

fn bounds(idx: i64, len: usize, span: Span) -> Flow {
    fail(
        RuntimeErrorKind::Bounds,
        format!("index out of bounds: the length is {len} but the index is {idx}"),
        span,
    )
}

#[cfg(test)]
mod tests {
    use super::{RunOptions, RuntimeErrorKind, run_with};

    /// Check `src`, run it, and return (output, error kind if it failed).
    fn run(src: &str, opts: RunOptions) -> (String, Option<RuntimeErrorKind>) {
        let an = crate::analyze(src, &Default::default());
        assert!(!an.has_errors(), "{:?}", an.diagnostics);
        let mut out = Vec::new();
        let res = run_with(&an.hir, &mut out, &opts);
        (String::from_utf8(out).unwrap(), res.err().map(|e| e.kind))
    }

    fn ok(src: &str) -> String {
        let (out, err) = run(src, RunOptions::default());
        assert_eq!(err, None, "output so far: {out}");
        out
    }

    #[test]
    fn arrays_alias_but_structs_are_values() {
        let arrays = "fn main() { let a = [1]; let mut b = a; b[0] = 9; println(to_str(a[0])); }";
        assert_eq!(ok(arrays), "9\n");
        let structs = "struct P { x: int }\n\
                       fn main() { let p = P { x: 1 }; let mut q = p; q.x = 2; println(to_str(p.x)); }";
        assert_eq!(ok(structs), "1\n");
    }

    #[test]
    fn len_counts_utf8_bytes() {
        assert_eq!(ok("fn main() { println(to_str(len(\"é\"))); }"), "2\n");
    }

    #[test]
    fn arithmetic_traps_and_output_before_the_trap_is_kept() {
        let div = "fn div(a: int, b: int) -> int { a / b }\n";
        let zero = format!("{div}fn main() {{ println(\"before\"); println(to_str(div(1, 0))); }}");
        assert_eq!(
            run(&zero, RunOptions::default()),
            ("before\n".to_string(), Some(RuntimeErrorKind::DivZero))
        );
        let min =
            format!("{div}fn main() {{ println(to_str(div(-9223372036854775807 - 1, -1))); }}");
        assert_eq!(
            run(&min, RunOptions::default()).1,
            Some(RuntimeErrorKind::Overflow)
        );
    }

    #[test]
    fn limits_turn_runaway_programs_into_errors() {
        let spin = "fn main() { loop {} }";
        let fuel = RunOptions {
            fuel: 10_000,
            ..RunOptions::default()
        };
        assert_eq!(run(spin, fuel).1, Some(RuntimeErrorKind::FuelExhausted));
        let deep =
            "fn down(n: int) -> int { down(n + 1) }\nfn main() { println(to_str(down(0))); }";
        let depth = RunOptions {
            max_depth: 50,
            ..RunOptions::default()
        };
        assert_eq!(run(deep, depth).1, Some(RuntimeErrorKind::DepthLimit));
    }
}
