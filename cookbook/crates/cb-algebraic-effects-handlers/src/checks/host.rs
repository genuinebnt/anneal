//! The host as the outermost handler. A resumable parser: the machine suspends for every character and Rust
//! feeds it chunk by chunk. Then the same scheduler with Rust futures, where the executor plays the handler.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use crate::checks::Rng;
use crate::machine;
use crate::syntax::parse;
use crate::value::Val;

/// Sums comma-separated numbers, asking for one character code at a time; a negative code means end of input.
const SUMMER: &str = "(rec go total (fn cur (let c (perform next 0)
    (if (< c 0) (+ total cur)
      (if (< c 48) ((go (+ total cur)) 0)
        ((go total) (+ (* cur 10) (- c 48))))))) ((go 0) 0))";
/// Feed one chunk; the machine is left suspended at its next request.
fn feed(m: &mut machine::Machine, chunk: &str) {
    for byte in chunk.bytes() {
        m.resume(Val::Int(i64::from(byte)));
        match m.run() {
            Ok(machine::Stop::Suspended(op, _)) => assert_eq!(&*op, "next"),
            _ => panic!("the parser stopped early"),
        }
    }
}
fn finish(m: &mut machine::Machine) -> i64 {
    m.resume(Val::Int(-1));
    match m.run() {
        Ok(machine::Stop::Done(Val::Int(n))) => n,
        _ => panic!("expected a final number"),
    }
}
fn start_parser() -> machine::Machine {
    let mut m = machine::Machine::new(&parse(SUMMER), false);
    assert!(matches!(m.run(), Ok(machine::Stop::Suspended(..))));
    m
}
pub fn demo_resumable_parser(rng: &mut Rng) {
    println!(
        "== resumable parser: input arrives in chunks, the parse is a suspended machine in between =="
    );
    for case in 0..300 {
        let numbers: Vec<i64> = (0..1 + rng.below(8))
            .map(|_| rng.below(10_000) as i64)
            .collect();
        let text: String = numbers
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mut m = start_parser();
        let mut at = 0;
        while at < text.len() {
            let end = (at + 1 + rng.below(6)).min(text.len());
            feed(&mut m, &text[at..end]);
            at = end;
        }
        assert_eq!(
            finish(&mut m),
            numbers.iter().sum::<i64>(),
            "case {case}: {text}"
        );
    }
    // multi-shot at host level: keep the parse of a common prefix and continue it in two different ways
    let mut prefix = start_parser();
    feed(&mut prefix, "100,20");
    let (mut a, mut b) = (prefix.fork(), prefix.fork());
    feed(&mut a, ",3");
    feed(&mut b, "7");
    let (a, b, original) = (finish(&mut a), finish(&mut b), finish(&mut prefix));
    println!(
        "  300 random inputs in random chunks are summed correctly; prefix \"100,20\" + \",3\" = {a}, + \"7\" = {b}, + nothing = {original}"
    );
    assert_eq!((a, b, original), (123, 307, 120));
}

/// Pending exactly once: the Rust spelling of `(perform yield 0)`.
struct Yield(bool);
impl Future for Yield {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if std::mem::replace(&mut self.0, true) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
async fn rust_worker(id: i64, n: i64, log: Rc<RefCell<Vec<String>>>) {
    for left in (1..=n).rev() {
        log.borrow_mut().push((id * 10 + left).to_string());
        Yield(false).await;
    }
}
pub fn demo_rust_async(in_language: &[String]) {
    println!("== the same schedule with Rust futures: the executor plays the handler ==");
    let log = Rc::new(RefCell::new(vec!["0".to_string()]));
    let mut queue: VecDeque<Pin<Box<dyn Future<Output = ()>>>> = VecDeque::new();
    queue.push_back(Box::pin(rust_worker(1, 3, log.clone())));
    queue.push_back(Box::pin(rust_worker(2, 2, log.clone())));
    let mut cx = Context::from_waker(Waker::noop());
    let mut polls = 0;
    while let Some(mut task) = queue.pop_front() {
        polls += 1;
        if task.as_mut().poll(&mut cx).is_pending() {
            queue.push_back(task); // resume later; there is no way to also keep a copy and resume it twice
        }
    }
    println!("  trace {} after {polls} polls", log.borrow().join(" "));
    assert_eq!(*log.borrow(), in_language);
}
