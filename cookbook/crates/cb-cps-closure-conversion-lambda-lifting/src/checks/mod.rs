//! The checks, one function per section of the report, in the order the binary prints them. `cargo test` runs each one
//! as a test (`tests/checks.rs`). Each returns the text it reports and panics with a message that names the program
//! when a stage gets it wrong.

mod demos; // one program through every stage, hygiene, tail calls, a saved computation
mod generate; // the seeded generator and random typed programs
mod random; // every stage on random programs, free variables against an oracle

pub use demos::{demo_checkpoint, demo_hygiene, demo_pipeline, demo_tail_calls};
pub use generate::Rng;
pub use random::{check_free_vars, random_programs};

/// The seed the report uses for its random programs.
pub const SEED: u64 = 0x0814_C0DE_9E37_79B9;

/// The stack the checks need. The machines keep `Rc` environments, and freeing a long continuation chain recurses
/// inside `Drop`.
pub const CHECK_STACK: usize = 512 << 20;

/// Runs `f` on a thread with a [`CHECK_STACK`]-sized stack. A panic inside `f` is raised again here, so a failed check
/// fails its test (and the binary).
pub fn on_check_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let worker = std::thread::Builder::new()
        .stack_size(CHECK_STACK)
        .spawn(f)
        .expect("spawn");
    match worker.join() {
        Ok(v) => v,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
