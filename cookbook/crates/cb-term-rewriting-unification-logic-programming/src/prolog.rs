//! Section 3: a PROLOG ENGINE. Horn clauses, SLD resolution with backtracking over an explicit binding trail, cut (a
//! cut barrier id travels up as a return value), negation as failure (`\\+`), `is` and comparisons. A depth limit
//! turns a query that would run forever into an answer marked `exceeded`.

use std::collections::HashMap;
use std::rc::Rc;

use crate::parser::{Clause, parse_program, parse_query};
use crate::terms::T::{F, V};
use crate::terms::{T, num, shift, show};

#[derive(PartialEq, Debug)]
enum Flow {
    Cont,
    Stop,
    Cut(usize),
}
struct Node {
    goal: T,
    cut: usize,
    next: GL,
}
type GL = Option<Rc<Node>>;
fn push_goal(g: T, cut: usize, next: GL) -> GL {
    Some(Rc::new(Node { goal: g, cut, next }))
}
struct Sink {
    vars: Vec<usize>,
    sols: Vec<Vec<T>>,
    limit: usize,
}
struct Eng {
    db: Vec<(Clause, usize)>,
    index: HashMap<(String, usize), Vec<usize>>,
    bind: Vec<Option<T>>,
    trail: Vec<usize>,
    cut_ids: usize,
    depth_exceeded: bool,
    max_depth: usize,
}
impl Eng {
    fn new(db: Vec<(Clause, usize)>) -> Eng {
        let mut index: HashMap<(String, usize), Vec<usize>> = HashMap::new();
        for (i, (c, _)) in db.iter().enumerate() {
            if let F(f, a) = &c.head {
                index.entry((f.clone(), a.len())).or_default().push(i);
            }
        }
        Eng {
            db,
            index,
            bind: vec![],
            trail: vec![],
            cut_ids: 0,
            depth_exceeded: false,
            max_depth: 3000,
        }
    }
    fn walk(&self, t: &T) -> T {
        let mut t = t.clone();
        while let V(v) = &t {
            match &self.bind[*v] {
                Some(n) => t = n.clone(),
                None => break,
            }
        }
        t
    }
    fn resolve(&self, t: &T) -> T {
        match self.walk(t) {
            V(v) => V(v),
            F(f, a) => F(f, a.iter().map(|x| self.resolve(x)).collect()),
        }
    }
    fn occurs(&self, v: usize, t: &T) -> bool {
        match self.walk(t) {
            V(w) => w == v,
            F(_, a) => a.iter().any(|x| self.occurs(v, x)),
        }
    }
    fn unify(&mut self, a: &T, b: &T) -> bool {
        let (a, b) = (self.walk(a), self.walk(b));
        match (a, b) {
            (V(x), V(y)) if x == y => true,
            (V(x), t) | (t, V(x)) => {
                if self.occurs(x, &t) {
                    return false;
                }
                self.bind[x] = Some(t);
                self.trail.push(x);
                true
            }
            (F(f, xs), F(g, ys)) => {
                f == g && xs.len() == ys.len() && xs.iter().zip(&ys).all(|(p, q)| self.unify(p, q))
            }
        }
    }
    fn undo(&mut self, mark: usize) {
        while self.trail.len() > mark {
            let v = self.trail.pop().unwrap();
            self.bind[v] = None;
        }
    }
    fn eval(&self, t: &T) -> Option<i64> {
        match self.walk(t) {
            F(f, a) if a.is_empty() => f.parse().ok(),
            F(f, a) if a.len() == 2 => {
                let (x, y) = (self.eval(&a[0])?, self.eval(&a[1])?);
                match f.as_str() {
                    "+" => x.checked_add(y),
                    "-" => x.checked_sub(y),
                    "*" => x.checked_mul(y),
                    "/" => x.checked_div(y),
                    "mod" => x.checked_rem(y),
                    _ => None,
                }
            }
            _ => None,
        }
    }
    fn solve(&mut self, gl: &GL, depth: usize, sink: &mut Sink) -> Flow {
        let Some(n) = gl else {
            let sol = sink.vars.iter().map(|v| self.resolve(&V(*v))).collect();
            sink.sols.push(sol);
            return if sink.sols.len() >= sink.limit {
                Flow::Stop
            } else {
                Flow::Cont
            };
        };
        let goal = self.walk(&n.goal);
        let (rest, cut) = (n.next.clone(), n.cut);
        let F(name, args) = goal else {
            return Flow::Cont;
        }; // unbound goal: fail
        match (name.as_str(), args.len()) {
            ("true", 0) => self.solve(&rest, depth, sink),
            ("fail", 0) => Flow::Cont,
            ("!", 0) => {
                let r = self.solve(&rest, depth, sink);
                if r == Flow::Stop { r } else { Flow::Cut(cut) }
            }
            (",", 2) => {
                let g = push_goal(args[0].clone(), cut, push_goal(args[1].clone(), cut, rest));
                self.solve(&g, depth, sink)
            }
            ("=", 2) => {
                let mark = self.trail.len();
                let r = if self.unify(&args[0], &args[1]) {
                    self.solve(&rest, depth, sink)
                } else {
                    Flow::Cont
                };
                self.undo(mark);
                r
            }
            ("\\=", 2) => {
                let mark = self.trail.len();
                let ok = !self.unify(&args[0], &args[1]);
                self.undo(mark);
                if ok {
                    self.solve(&rest, depth, sink)
                } else {
                    Flow::Cont
                }
            }
            ("is", 2) => {
                let Some(v) = self.eval(&args[1]) else {
                    return Flow::Cont;
                };
                let mark = self.trail.len();
                let r = if self.unify(&args[0], &num(v)) {
                    self.solve(&rest, depth, sink)
                } else {
                    Flow::Cont
                };
                self.undo(mark);
                r
            }
            ("<" | ">" | "=<" | ">=" | "=:=" | "=\\=", 2) => {
                let (Some(x), Some(y)) = (self.eval(&args[0]), self.eval(&args[1])) else {
                    return Flow::Cont;
                };
                let ok = match name.as_str() {
                    "<" => x < y,
                    ">" => x > y,
                    "=<" => x <= y,
                    ">=" => x >= y,
                    "=:=" => x == y,
                    _ => x != y,
                };
                if ok {
                    self.solve(&rest, depth, sink)
                } else {
                    Flow::Cont
                }
            }
            ("\\+", 1) => {
                self.cut_ids += 1;
                let mut sub = Sink {
                    vars: vec![],
                    sols: vec![],
                    limit: 1,
                };
                let g = push_goal(args[0].clone(), self.cut_ids, None);
                let _ = self.solve(&g, depth + 1, &mut sub);
                if sub.sols.is_empty() {
                    self.solve(&rest, depth, sink)
                } else {
                    Flow::Cont
                }
            }
            _ => {
                if depth > self.max_depth {
                    self.depth_exceeded = true;
                    return Flow::Cont;
                }
                self.cut_ids += 1;
                let me = self.cut_ids;
                let Some(cands) = self.index.get(&(name.clone(), args.len())).cloned() else {
                    return Flow::Cont;
                };
                let goal = F(name, args);
                for ci in cands {
                    let (cl, nv) = self.db[ci].clone();
                    let off = self.bind.len();
                    self.bind.extend(std::iter::repeat_n(None, nv));
                    let (head, body) = (
                        shift(&cl.head, off),
                        cl.body.iter().map(|g| shift(g, off)).collect::<Vec<_>>(),
                    );
                    let mark = self.trail.len();
                    let mut r = Flow::Cont;
                    if self.unify(&head, &goal) {
                        let gl2 = body
                            .into_iter()
                            .rev()
                            .fold(rest.clone(), |nx, g| push_goal(g, me, nx));
                        r = self.solve(&gl2, depth + 1, sink);
                    }
                    self.undo(mark);
                    self.bind.truncate(off);
                    match r {
                        Flow::Cont => {}
                        Flow::Cut(id) if id == me => return Flow::Cont, // the clause committed: skip the remaining clauses
                        other => return other,
                    }
                }
                Flow::Cont
            }
        }
    }
}
pub(crate) struct QueryResult {
    pub(crate) sols: Vec<Vec<(String, T)>>,
    pub(crate) exceeded: bool,
}
pub(crate) fn run_query(program: &str, query: &str, limit: usize) -> QueryResult {
    let mut eng = Eng::new(parse_program(program));
    let (goals, names, nvars) = parse_query(query);
    eng.bind = vec![None; nvars];
    let mut sink = Sink {
        vars: (0..names.len()).collect(),
        sols: vec![],
        limit,
    };
    let gl = goals
        .into_iter()
        .rev()
        .fold(None, |nx, g| push_goal(g, 0, nx));
    eng.solve(&gl, 0, &mut sink);
    let sols = sink
        .sols
        .into_iter()
        .map(|s| names.iter().cloned().zip(s).collect())
        .collect();
    QueryResult {
        sols,
        exceeded: eng.depth_exceeded,
    }
}
pub(crate) fn sol_strings(r: &QueryResult) -> Vec<String> {
    r.sols
        .iter()
        .map(|s| {
            s.iter()
                .map(|(n, t)| format!("{n}={}", show(t)))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MEMBER: &str = "member(X,[X|_]).\nmember(X,[_|T]) :- member(X,T).\n";

    #[test]
    fn cut_commits_to_the_first_answer() {
        let p = format!("{MEMBER}first(X) :- member(X,[a,b,c]), !.\n");
        assert_eq!(
            sol_strings(&run_query(&p, "member(X,[a,b]).", 10)),
            ["X=a", "X=b"]
        );
        assert_eq!(sol_strings(&run_query(&p, "first(X).", 10)), ["X=a"]);
    }

    #[test]
    fn negation_as_failure_and_arithmetic() {
        assert_eq!(run_query("p(a).\n", "\\+ p(b).", 5).sols.len(), 1);
        assert_eq!(run_query("p(a).\n", "\\+ p(a).", 5).sols.len(), 0);
        assert_eq!(
            sol_strings(&run_query("p(a).\n", "X is 2 + 3 * 4.", 1)),
            ["X=14"]
        );
    }
}
