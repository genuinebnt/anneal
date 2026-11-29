//! The driver: source to [`Outcome`] on either back end. The front end (scan, parse, resolve) is shared.

use crate::MAX_DIAGS;
use crate::ast::Stmt;
use crate::compiler::compile;
use crate::errors::Diag;
use crate::interp::Interp;
use crate::lexer::scan;
use crate::parser::Parser;
use crate::resolver::Resolver;
use crate::value::LIVE;
use crate::vm::Vm;

/// Which back end runs the program.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Backend {
    /// Back end A: the tree-walking interpreter.
    Tree,
    /// Back end B: the bytecode compiler and the stack VM.
    Vm,
}
/// What one run produced.
#[derive(Default, Debug)]
pub struct Outcome {
    /// Everything the script printed.
    pub out: String,
    /// The run-time error with its stack trace, when the run failed.
    pub error: Option<String>,
    /// One line per compile-time error. Nothing runs when there is one.
    pub compile_errors: Vec<String>,
    /// One line per warning. Warnings do not stop the run.
    pub warnings: Vec<String>,
    /// The bytecode back end was given a program with classes, which it does not support.
    pub unsupported: bool,
}

/// Front end shared by both back ends. Returns the AST, or all diagnostics (sorted by position) if any is an error.
pub(crate) fn front_end(src: &str) -> Result<(Vec<Stmt>, Vec<Diag>), Vec<Diag>> {
    let (toks, mut diags) = scan(src);
    let mut p = Parser::new(toks);
    let prog = p.program();
    diags.extend(p.diags);
    if diags.is_empty() {
        let mut r = Resolver::new();
        r.stmts(&prog);
        diags.extend(r.diags);
    }
    diags.sort_by_key(|d| d.span.start);
    if diags.iter().any(|d| !d.warn) {
        diags.retain(|d| !d.warn);
    }
    diags.truncate(MAX_DIAGS);
    if diags.iter().any(|d| !d.warn) {
        Err(diags)
    } else {
        Ok((prog, diags))
    }
}

/// The front end's verdict on `src`: `Err` with every error, sorted by position, or `Ok` with the warnings.
pub fn diagnose(src: &str) -> Result<Vec<Diag>, Vec<Diag>> {
    front_end(src).map(|(_, warnings)| warnings)
}

/// Runs `src` on `backend`, stopping after `fuel` steps.
pub fn run_source(src: &str, backend: Backend, fuel: u64) -> Outcome {
    LIVE.set(0); // objects leaked by an earlier script's cycles do not count against this one
    let (prog, diags) = match front_end(src) {
        Ok(ok) => ok,
        Err(diags) => {
            let shorts = diags
                .iter()
                .filter(|d| !d.warn)
                .map(|d| d.short(src))
                .collect();
            return Outcome {
                compile_errors: shorts,
                ..Default::default()
            };
        }
    };
    let mut o = Outcome {
        warnings: diags.iter().map(|d| d.short(src)).collect(),
        ..Default::default()
    };
    match backend {
        Backend::Tree => {
            let mut it = Interp::new(fuel);
            let r = it.run(&prog);
            o.out = it.out;
            o.error = r.err().map(|e| e.text());
        }
        Backend::Vm => match compile(&prog) {
            Err(_) => o.unsupported = true,
            Ok(proto) => {
                let mut vm = Vm::new(fuel);
                let r = vm.run(proto);
                o.out = vm.out;
                o.error = r.err().map(|e| e.text());
            }
        },
    }
    o
}
