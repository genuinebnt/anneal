//! RECIPE 4721 (interview): parsing with a stack: valid parentheses, reverse Polish notation, a basic calculator, decode string, simplify path.
//! LEVEL: intermediate
//! Use in: coding interviews (LeetCode stack tag); any time nesting or "undo the last thing" shows up in text.   Run: cargo run --release --example stacks_parsing_questions
//! COMMON USES: parsers and calculators, bracket matching in editors, template expansion, path normalisation.
#![allow(dead_code)]
//! Read: https://www.techinterviewhandbook.org/grind75 , https://interviewing.io/rust-interview-questions , https://dev.to/seanchen1991/implementing-an-lru-cache-in-rust-33pp ,
//! https://rust-unofficial.github.io/too-many-lists/ , https://www.techinterview.org/post/3233460609/linked-list-interview-patterns/
//!
//! QUESTION BANK (a generator reads these lines; the stacks, queues and heaps set below shares one numbering)
//! Q1. Valid parentheses: are the brackets ()[]{} in a string balanced and properly nested? [Easy] [asked: very common]
//! Q4. Evaluate an expression in reverse Polish notation. [Medium] [asked: very common]
//! Q5. Basic calculator: evaluate a string with + - ( ) and spaces (including unary minus). [Hard] [asked: common]
//! Q6. Decode string: "3[a2[c]]" becomes "accaccacc". [Medium] [asked: common]
//! Q7. Simplify a Unix absolute path ("/a/./b/../../c/" becomes "/c"). [Medium] [asked: common]
//!
//! THE SET: the stacks, queues and heaps questions are split by pattern, one file each. A note such as "(Q2)"
//! means that question, in whichever file holds it:
//!   stacks_parsing_questions            parsing with a stack: Q1 Q4 Q5 Q6 Q7
//!   stacks_queues_design_questions      designing stacks and queues: Q2 Q3 Q12 Q13
//!   stacks_monotonic_deque_questions    monotonic stacks and deques: Q8 Q9 Q10 Q11
//!   heaps_top_k_merge_questions         top k and k-way merge: Q14 Q15 Q16 Q20 Q21
//!   heaps_streams_scheduling_questions  medians and scheduling: Q17 Q18 Q19 Q22
//!   stacks_queues_heaps_questions       building a heap: Q23 Q24 Q25

// ---------------------------------------------------------------------------------------------------------------------
// Plumbing: seeded xorshift and random vector helper.
// ---------------------------------------------------------------------------------------------------------------------
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn int(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo + 1) as u64) as i32
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q1. Valid parentheses. "()[]{}" true, "(]" false, "([)]" false, "{[]}" true, "" true (vacuously). Approach: push the EXPECTED closer when you
// see an opener; on a closer, the stack top must equal it. O(n) time, O(n) space. Rust wrinkle: `Vec<char>` is the stack and `st.pop() !=
// Some(c)` handles "empty stack" and "mismatch" in one comparison (no separate is_empty check). Mistakes: forgetting the final `is_empty()`
// ("((("), popping an empty stack. Follow-ups: longest valid parentheses; minimum insertions to balance; other characters mixed in.
// ---------------------------------------------------------------------------------------------------------------------
fn is_valid(s: &str) -> bool {
    let mut st = Vec::new();
    for c in s.chars() {
        match c {
            '(' => st.push(')'),
            '[' => st.push(']'),
            '{' => st.push('}'),
            ')' | ']' | '}' => {
                if st.pop() != Some(c) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    st.is_empty()
}
fn is_valid_oracle(s: &str) -> bool {
    let mut x = s.to_string(); // repeatedly delete adjacent matched pairs until nothing changes
    loop {
        let y = x.replace("()", "").replace("[]", "").replace("{}", "");
        if y == x {
            return x.is_empty();
        }
        x = y;
    }
}
fn valid_string(r: &mut Rng, pairs: usize) -> String {
    if pairs == 0 {
        return String::new();
    }
    let inner = r.range(pairs);
    let (o, c) = [('(', ')'), ('[', ']'), ('{', '}')][r.range(3)];
    format!(
        "{o}{}{c}{}",
        valid_string(r, inner),
        valid_string(r, pairs - 1 - inner)
    )
}
fn q1() {
    for (s, want) in [
        ("()[]{}", true),
        ("(]", false),
        ("([)]", false),
        ("{[]}", true),
        ("", true),
        ("(((", false),
        (")", false),
    ] {
        assert_eq!(is_valid(s), want, "{s}");
    }
    let mut r = Rng(0x2001);
    let (mut yes, mut no) = (0, 0);
    for _ in 0..2000 {
        let s: String = if r.range(2) == 0 {
            let p = r.range(6);
            let mut v: Vec<char> = valid_string(&mut r, p).chars().collect();
            if !v.is_empty() && r.range(3) == 0 {
                let i = r.range(v.len());
                v[i] = ['(', ')', '[', ']', '{', '}'][r.range(6)]; // corrupt one bracket
            }
            v.into_iter().collect()
        } else {
            (0..r.range(10))
                .map(|_| ['(', ')', '[', ']', '{', '}'][r.range(6)])
                .collect()
        };
        let want = is_valid_oracle(&s);
        assert_eq!(is_valid(&s), want, "{s}");
        if want { yes += 1 } else { no += 1 }
    }
    assert!(yes > 200 && no > 200);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q4. Evaluate reverse Polish notation: ["2","1","+","3","*"] = 9; ["4","13","5","/","+"] = 6; division truncates toward zero. O(n) time,
// O(n) space. Approach: numbers push; an operator pops b THEN a (order matters for - and /), pushes `a op b`. Rust wrinkle: `?` on `Option`
// returns `None` for malformed input (stack underflow, bad token, divide by zero, leftovers) without panics; `i64` `/` truncates toward zero
// like the problem demands (not floor). Mistakes: `a`/`b` swapped, using floor division, forgetting to check a single value remains.
// Follow-ups: infix to RPN (shunting-yard), support functions/unary ops, overflow with checked_*.
// ---------------------------------------------------------------------------------------------------------------------
fn eval_rpn(tokens: &[String]) -> Option<i64> {
    let mut st: Vec<i64> = Vec::new();
    for tok in tokens {
        match tok.as_str() {
            op @ ("+" | "-" | "*" | "/") => {
                let (b, a) = (st.pop()?, st.pop()?);
                st.push(match op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    _ => a.checked_div(b)?,
                });
            }
            n => st.push(n.parse().ok()?),
        }
    }
    if st.len() == 1 { st.pop() } else { None }
}
#[derive(Clone)]
enum Expr {
    Num(i64),
    Bin(char, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
}
impl Expr {
    fn eval(&self) -> Option<i64> {
        match self {
            Expr::Num(n) => Some(*n),
            Expr::Neg(e) => Some(-e.eval()?),
            Expr::Bin(op, a, b) => {
                let (x, y) = (a.eval()?, b.eval()?);
                match op {
                    '+' => Some(x + y),
                    '-' => Some(x - y),
                    '*' => Some(x * y),
                    _ => x.checked_div(y),
                }
            }
        }
    }
    fn rpn(&self, out: &mut Vec<String>) {
        match self {
            Expr::Num(n) => out.push(n.to_string()),
            Expr::Neg(e) => {
                out.push("0".into());
                e.rpn(out);
                out.push("-".into());
            }
            Expr::Bin(op, a, b) => {
                a.rpn(out);
                b.rpn(out);
                out.push(op.to_string());
            }
        }
    }
}
fn rand_expr(r: &mut Rng, depth: usize, ops: &[char], neg: bool) -> Expr {
    if depth == 0 || r.range(4) == 0 {
        return Expr::Num(r.int(0, 20) as i64);
    }
    if neg && r.range(5) == 0 {
        return Expr::Neg(Box::new(rand_expr(r, depth - 1, ops, neg)));
    }
    let op = ops[r.range(ops.len())];
    Expr::Bin(
        op,
        Box::new(rand_expr(r, depth - 1, ops, neg)),
        Box::new(rand_expr(r, depth - 1, ops, neg)),
    )
}
fn q4() {
    let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(eval_rpn(&v(&["2", "1", "+", "3", "*"])), Some(9));
    assert_eq!(eval_rpn(&v(&["4", "13", "5", "/", "+"])), Some(6));
    assert_eq!(
        eval_rpn(&v(&[
            "10", "6", "9", "3", "+", "-11", "*", "/", "*", "17", "+", "5", "+"
        ])),
        Some(22)
    );
    assert_eq!(
        eval_rpn(&v(&["-7", "2", "/"])),
        Some(-3),
        "truncates toward zero"
    );
    assert_eq!(eval_rpn(&v(&["1", "0", "/"])), None);
    assert_eq!(eval_rpn(&v(&["+"])), None);
    assert_eq!(eval_rpn(&v(&["1", "2"])), None);
    let mut r = Rng(0x2004);
    let mut checked = 0;
    for _ in 0..2000 {
        let e = rand_expr(&mut r, 3, &['+', '-', '*', '/'], false);
        let mut toks = vec![];
        e.rpn(&mut toks);
        assert_eq!(eval_rpn(&toks), e.eval());
        checked += e.eval().is_some() as usize;
    }
    assert!(checked > 1000);
}

// ---------------------------------------------------------------------------------------------------------------------
// Q5. Basic calculator: evaluate "1 + (2 - (3 + 4))" with + - parentheses and spaces, including unary minus "(-2)" and "-(2+3)". No eval().
// Approach: one pass, O(n) time, O(depth) space. Keep `res` (running total of the current bracket level), `sign` (sign of the NEXT number)
// and `num`. On '(' push (res, sign) and reset; on ')' finish the number, then `res = saved_res + saved_sign * res`. Why it works: a
// bracket is just a number whose sign is decided before the bracket opened. Rust wrinkle: `Vec<(i64, i64)>` as the stack, `to_digit` for
// digits, a `match` over `char`; no recursion, so it survives 100k-deep nesting. Mistakes: flushing `num` on ')' and at the end only
// (forgetting one), treating '-' before '(' specially. Follow-ups: add * and / (precedence stack, 'Basic Calculator II'), variables, errors.
// ---------------------------------------------------------------------------------------------------------------------
fn calculate(s: &str) -> i64 {
    let mut stack: Vec<(i64, i64)> = Vec::new();
    let (mut res, mut sign, mut num) = (0i64, 1i64, 0i64);
    for c in s.chars() {
        match c {
            '0'..='9' => num = num * 10 + c.to_digit(10).unwrap() as i64,
            '+' | '-' => {
                res += sign * num;
                num = 0;
                sign = if c == '+' { 1 } else { -1 };
            }
            '(' => {
                stack.push((res, sign));
                res = 0;
                sign = 1;
                num = 0;
            }
            ')' => {
                res += sign * num;
                num = 0;
                let (prev, psign) = stack.pop().expect("unbalanced");
                res = prev + psign * res;
            }
            _ => {}
        }
    }
    res + sign * num
}
fn infix(e: &Expr, r: &mut Rng) -> String {
    let sp = |r: &mut Rng| if r.range(2) == 0 { " " } else { "" };
    match e {
        Expr::Num(n) => n.to_string(),
        Expr::Neg(inner) => match **inner {
            Expr::Num(n) => format!("(-{n})"),
            _ => format!("(-({}))", infix(inner, r)),
        },
        Expr::Bin(op, a, b) => {
            let left = infix(a, r);
            let right = infix(b, r);
            let right_is_bin = matches!(**b, Expr::Bin(..));
            let right = if right_is_bin && (*op == '-' || r.range(2) == 0) {
                format!("({right})")
            } else {
                right
            };
            let left = if matches!(**a, Expr::Bin(..)) && r.range(3) == 0 {
                format!("({left})")
            } else {
                left
            };
            format!("{left}{}{op}{}{right}", sp(r), sp(r))
        }
    }
}
fn q5() {
    assert_eq!(calculate("1 + 1"), 2);
    assert_eq!(calculate(" 2-1 + 2 "), 3);
    assert_eq!(calculate("(1+(4+5+2)-3)+(6+8)"), 23);
    assert_eq!(calculate("-(2+3)"), -5);
    assert_eq!(calculate("1-(-2)"), 3);
    assert_eq!(calculate("10-(2-(3-4))"), 7);
    let mut r = Rng(0x2005);
    for _ in 0..2000 {
        let e = rand_expr(&mut r, 5, &['+', '-'], true);
        let s = infix(&e, &mut r);
        assert_eq!(Some(calculate(&s)), e.eval(), "{s}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q6. Decode string: k[encoded] repeats `encoded` k times, nesting allowed, k may have several digits. "3[a]2[bc]" -> "aaabcbc",
// "3[a2[c]]" -> "accaccacc". Approach: ONE stack of (string_so_far, repeat_count). Digits build k; '[' pushes (current, k) and clears;
// ']' pops (prev, k) and sets current = prev + current.repeat(k). O(output length) time. Rust wrinkle: `std::mem::take(&mut cur)` moves
// the current string onto the stack and leaves an empty one in place (no clone); `String::repeat` does the repetition.
// Mistakes: single-digit counts only ("100[a]"), forgetting to reset k after '[', recursion without index bookkeeping. Follow-up: encode.
// ---------------------------------------------------------------------------------------------------------------------
fn decode_string(s: &str) -> String {
    let mut stack: Vec<(String, usize)> = Vec::new();
    let (mut cur, mut k) = (String::new(), 0usize);
    for c in s.chars() {
        match c {
            '0'..='9' => k = k * 10 + c.to_digit(10).unwrap() as usize,
            '[' => {
                stack.push((std::mem::take(&mut cur), k));
                k = 0;
            }
            ']' => {
                let (prev, rep) = stack.pop().unwrap();
                cur = prev + &cur.repeat(rep);
            }
            _ => cur.push(c),
        }
    }
    cur
}
fn gen_encoded(r: &mut Rng, depth: usize) -> (String, String) {
    let (mut enc, mut dec) = (String::new(), String::new());
    for _ in 0..1 + r.range(3) {
        if depth > 0 && r.range(2) == 0 {
            let k = 1 + r.range(12);
            let (e, d) = gen_encoded(r, depth - 1);
            enc += &format!("{k}[{e}]");
            dec += &d.repeat(k);
        } else {
            let w: String = (0..1 + r.range(3))
                .map(|_| (b'a' + r.range(4) as u8) as char)
                .collect();
            enc += &w;
            dec += &w;
        }
    }
    (enc, dec)
}
fn q6() {
    assert_eq!(decode_string("3[a]2[bc]"), "aaabcbc");
    assert_eq!(decode_string("3[a2[c]]"), "accaccacc");
    assert_eq!(decode_string("2[abc]3[cd]ef"), "abcabccdcdcdef");
    assert_eq!(decode_string("10[a]").len(), 10);
    let mut r = Rng(0x2006);
    for _ in 0..2000 {
        let (e, d) = gen_encoded(&mut r, 3);
        assert_eq!(decode_string(&e), d, "{e}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Q7. Simplify an absolute Unix path: "/home//foo/" -> "/home/foo", "/a/./b/../../c/" -> "/c", "/../" -> "/". Rules: "." = stay,
// ".." = parent (no-op at root), empty segments from "//" ignored, "..." is an ordinary name. Approach: split on '/', process with a stack
// of segment names, join. O(n) time, O(n) space. Rust wrinkle: the stack holds `&str` slices borrowed from the input (zero copying);
// `match seg { "" | "." => .., ".." => pop, s => push }` is the whole algorithm. Mistakes: popping when the stack is empty (panic in
// other languages; `Vec::pop` just returns None here), a trailing slash, treating "..." as parent. Follow-up: relative paths, symlinks.
// ---------------------------------------------------------------------------------------------------------------------
fn simplify_path(p: &str) -> String {
    let mut st: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                st.pop();
            }
            s => st.push(s),
        }
    }
    format!("/{}", st.join("/"))
}
fn simplify_oracle(p: &str) -> String {
    let mut s = format!("{p}/"); // rewrite-until-fixpoint: independent of the stack idea
    loop {
        if s.contains("//") {
            s = s.replace("//", "/");
        } else if s.contains("/./") {
            s = s.replace("/./", "/");
        } else if let Some(i) = s.find("/../") {
            if i == 0 {
                s.replace_range(0..3, "");
            } else {
                let j = s[..i].rfind('/').unwrap();
                s.replace_range(j..i + 3, "");
            }
        } else {
            break;
        }
    }
    if s.len() > 1 {
        s.pop();
    }
    s
}
fn q7() {
    assert_eq!(simplify_path("/home//foo/"), "/home/foo");
    assert_eq!(simplify_path("/a/./b/../../c/"), "/c");
    assert_eq!(simplify_path("/../"), "/");
    assert_eq!(simplify_path("/.../a"), "/.../a");
    let mut r = Rng(0x2007);
    for _ in 0..2000 {
        let segs = ["a", "b", "..", ".", "", "c", "..."];
        let mut p = String::from("/");
        for _ in 0..r.range(8) {
            p += segs[r.range(segs.len())];
            p += "/";
        }
        if r.range(3) == 0 && p.len() > 1 {
            p.pop();
        }
        assert_eq!(simplify_path(&p), simplify_oracle(&p), "{p}");
    }
}

fn main() {
    q1();
    println!("Q1: ok");
    q4();
    println!("Q4: ok");
    q5();
    println!("Q5: ok");
    q6();
    println!("Q6: ok");
    q7();
    println!("Q7: ok");
}

#[cfg(test)]
mod tests {
    use super::*;

    // every check main() runs, one test each
    #[test]
    fn q1_checks() {
        q1();
    }
    #[test]
    fn q4_checks() {
        q4();
    }
    #[test]
    fn q5_checks() {
        q5();
    }
    #[test]
    fn q6_checks() {
        q6();
    }
    #[test]
    fn q7_checks() {
        q7();
    }

    // behaviour the header promises
    #[test]
    fn stack_parsers_on_the_classic_inputs() {
        assert!(!is_valid("([)]") && is_valid("{[]}"));
        assert_eq!(calculate("-(2 + 3)"), -5);
        assert_eq!(decode_string("3[a2[c]]"), "accaccacc");
        assert_eq!(simplify_path("/../"), "/");
    }
}
