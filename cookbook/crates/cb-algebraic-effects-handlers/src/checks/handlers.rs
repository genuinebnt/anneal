//! Handlers written in the language itself: exceptions, state, generators, nondeterminism, a cooperative
//! scheduler, why handler order matters, and one-shot against multi-shot continuations.

use crate::checks::run_all;
use crate::machine;
use crate::syntax::parse;

/// State by parameter passing: the handler turns the computation into a function of the current state. Returns [result . final-state].
pub(crate) fn with_state(body: &str, init: i64) -> String {
    format!(
        "((handle {body} (return x (fn s (cons x s))) (get u k (fn s ((k s) s))) (put v k (fn s ((k 0) v)))) {init})"
    )
}
/// All outcomes of all choices, depth first.
pub(crate) fn all_choices(body: &str) -> String {
    format!("(handle {body} (return x (cons x nil)) (choose u k (++ (k 0) (k 1))) (fail u k nil))")
}
/// `(pick n)` chooses a number in 1..=n out of binary choices; `(guard c)` fails unless c.
const PICK: &str = "(rec pick n (if (< n 2) (if (< n 1) (perform fail 0) 1) (if (perform choose 0) n (pick (- n 1))))";

pub fn demo_effects() {
    println!("== one `perform`, many meanings ==");
    let show_run = |label: &str, src: &str, want: &str| {
        let o = run_all(&parse(src));
        let got = o.result.clone().unwrap_or_else(|e| format!("error: {e}"));
        println!(
            "  {label:<52} -> {got}{}",
            if o.log.is_empty() {
                String::new()
            } else {
                format!("   printed {}", o.log.join(" "))
            }
        );
        assert_eq!(got, want, "{src}");
    };
    // exceptions: never resume
    let body = "(+ 1 (+ (print 2) (perform raise 40)))";
    show_run(
        "exception: the clause drops k",
        &format!("(handle {body} (return x x) (raise m k (+ m 100)))"),
        "140",
    );
    show_run(
        "same body, but resume with a default instead",
        &format!("(handle {body} (return x x) (raise m k (k 7)))"),
        "10",
    );
    show_run("no handler at all", body, "error: unhandled effect raise");
    show_run(
        "state: counter",
        &with_state(
            "(let a (perform get 0) (let _ (perform put (+ a 5)) (* (perform get 0) 2)))",
            1,
        ),
        "[12 . 6]",
    );
    // generators
    let produce = "(rec go n (if (< 4 n) 0 (let _ (perform yield (* n n)) (go (+ n 1)))) (go 1))";
    show_run(
        "generator: collect every yield",
        &format!("(handle {produce} (return x nil) (yield v k (cons v (k 0))))"),
        "[1 4 9 16]",
    );
    // pull-style: the handler hands the continuation to the consumer, who decides when (and whether) to go on
    let pull = format!(
        "(let g (handle {produce} (return x nil) (yield v k (cons v k))) (match g 0 first more (match (more 0) 0 second rest (+ (* first 100) second))))"
    );
    show_run("generator: pull two values, abandon the rest", &pull, "104");
    // nondeterminism: every resume explores one branch; the handler appends the answers
    let triples = format!(
        "{PICK} (let a (pick 8) (let b (pick 8) (let c (pick 10)
           (if (< a b)
             (let diff (- (+ (* a a) (* b b)) (* c c))
               (if (< diff 0) (perform fail 0) (if (< 0 diff) (perform fail 0) (cons a (cons b (cons c nil))))))
             (perform fail 0))))))"
    );
    let mut brute = vec![];
    for a in 1..=8 {
        for b in a + 1..=8 {
            brute.extend(
                (1..=10)
                    .filter(|c| a * a + b * b == c * c)
                    .map(|c| format!("[{a} {b} {c}]")),
            );
        }
    }
    show_run(
        "nondeterminism: Pythagorean triples (a<=8, c<=10)",
        &all_choices(&triples),
        &format!("[{}]", brute.join(" ")),
    );
}

pub fn demo_scheduler() -> Vec<String> {
    println!("== async/await-style cooperative scheduler as a handler ==");
    // A queue entry is a function of a dummy that yields "a function of the rest of the queue".
    // `task` wraps a thread in the scheduling handler; `run` starts the next entry.
    // `count` takes the list [id left] because functions have one parameter
    let src = "
    (rec run q (match q 0 next others ((next 0) others))
    (rec task thread
        (handle (thread 0)
            (return x (fn q (run q)))
            (yield u k (fn q (run (++ q (cons (fn d (k 0)) nil)))))
            (spawn child k (fn q ((k 0) (++ q (cons (fn d (task child)) nil))))))
    (rec count spec
        (match spec 0 id more (match more 0 left unused
            (if (< 0 left)
                (let _ (print (+ (* id 10) left)) (let _ (perform yield 0) (count (cons id (cons (- left 1) nil)))))
                0)))
    (let worker (fn id (fn n (fn d (count (cons id (cons n nil))))))
    (let main (fn d
        (let _ (perform spawn ((worker 1) 3))
        (let _ (perform spawn ((worker 2) 2))
        (print 0))))
    (run (cons (fn d (task main)) nil)))))))";
    let o = run_all(&parse(src));
    println!("  result {:?}, trace {}", o.result, o.log.join(" "));
    assert_eq!(o.result, Ok("0".into()));
    assert_eq!(
        o.log,
        ["0", "13", "22", "12", "21", "11"],
        "round-robin interleaving of two workers"
    );
    o.log
}

pub fn demo_composition_order() {
    println!("== the order of handlers is part of the meaning ==");
    let body = "(let _ (if (perform choose 0) (perform put (+ (perform get 0) 1)) (perform put (+ (perform get 0) 10))) (perform get 0))";
    let global = run_all(&parse(&with_state(&all_choices(body), 0)))
        .result
        .expect("runs");
    let local = run_all(&parse(&all_choices(&with_state(body, 0))))
        .result
        .expect("runs");
    println!("  state outside choice (one store, survives backtracking) : {global}");
    println!("  choice outside state (each branch gets its own store)   : {local}");
    assert_eq!(global, "[[10 11] . 11]");
    assert_eq!(local, "[[10 . 10] [1 . 1]]");
}

pub fn demo_one_shot() {
    println!("== one-shot vs multi-shot continuations (machine c) ==");
    let once = with_state(
        "(let a (perform get 0) (let _ (perform put (+ a 1)) (perform get 0)))",
        41,
    );
    let twice = all_choices("(+ (if (perform choose 0) 1 2) 10)");
    for (label, src) in [
        ("state (each k used once)", &once),
        ("choice (k used twice)", &twice),
    ] {
        let p = parse(src);
        let (multi, ms) = machine::run_with(&p, false);
        let (single, ss) = machine::run_with(&p, true);
        println!(
            "  {label:<26} multi-shot {:<8} ({} captures, {} frames copied)   one-shot {}",
            multi.result.clone().unwrap(),
            ms.captures,
            ms.frames_copied,
            single.result.clone().unwrap_or_else(|e| e)
        );
        assert_eq!(ss.frames_copied, 0, "one-shot resume moves the segment");
        if label.starts_with("state") {
            assert_eq!(single, multi);
        } else {
            assert_eq!(single.result, Err("continuation resumed twice".into()));
        }
        assert!(ms.frames_copied > 0);
    }
}
