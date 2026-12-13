//! Stage 5, DEFUNCTIONALISATION (Reynolds), applied after CPS: each lambda becomes a constructor and one `apply`
//! dispatches on it. The continuation constructors are the frames of an abstract machine, and because they are plain
//! data a running computation can be saved as text, loaded and resumed.

use crate::closure::{C, Closed, close_program};
use crate::cps::is_cps;
use crate::lang::{E, Name};

/// First-order values: numbers and constructors. No code, no environments, so they can be compared, hashed, printed and parsed.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Data {
    Int(i64),
    Con(usize, Vec<Data>),
}
impl Data {
    pub(crate) fn int(&self) -> i64 {
        match self {
            Data::Int(k) => *k,
            Data::Con(..) => panic!("integer expected"),
        }
    }
    fn write(&self, out: &mut String) {
        match self {
            Data::Int(k) => out.push_str(&format!("{k} ")),
            Data::Con(tag, fields) => {
                out.push_str(&format!("( {tag} "));
                fields.iter().for_each(|f| f.write(out));
                out.push_str(") ");
            }
        }
    }
    fn read(toks: &mut std::str::SplitWhitespace) -> Option<Option<Data>> {
        match toks.next()? {
            ")" => Some(None),
            "(" => {
                let tag = toks.next()?.parse().ok()?;
                let mut fields = vec![];
                while let Some(f) = Data::read(toks)? {
                    fields.push(f);
                }
                Some(Some(Data::Con(tag, fields)))
            }
            n => Some(Some(Data::Int(n.parse().ok()?))),
        }
    }
}
/// One arm of `apply`: `apply(Fk{captured..}, params..) = body`.
/// The defunctionalised program is the closure-converted one with a different reading: the label is a CONSTRUCTOR, and `Call` is `apply`.
pub(crate) struct Defun {
    pub(crate) arms: Closed,
}
pub(crate) enum Step {
    Apply(Data, Vec<Data>),
    Halt(Data),
}
impl Defun {
    /// Requires CPS input, so that every right-hand side is straight-line code ending in `apply` or `halt`.
    pub(crate) fn from_cps(e: &E) -> Defun {
        assert!(is_cps(e));
        Defun {
            arms: close_program(e),
        }
    }
    fn data(&self, c: &C, locals: &[(Name, Data)], me: Option<&Data>) -> Data {
        match c {
            C::Int(k) => Data::Int(*k),
            C::Local(x) => locals
                .iter()
                .rev()
                .find(|(n, _)| n == x)
                .expect("local")
                .1
                .clone(),
            C::Env(i) => match me {
                Some(Data::Con(_, fields)) => fields[*i].clone(),
                _ => panic!("no scrutinee"),
            },
            C::Itself => me.expect("inside apply").clone(),
            C::Prim(o, a, b) => Data::Int(o.apply(
                self.data(a, locals, me).int(),
                self.data(b, locals, me).int(),
            )),
            C::MakeClosure(tag, a) => {
                Data::Con(*tag, a.iter().map(|x| self.data(x, locals, me)).collect())
            }
            C::If(..) | C::Call(..) | C::Let(..) | C::Halt(_) => {
                panic!("not first order straight-line code")
            }
        }
    }
    fn body(&self, mut term: &C, mut locals: Vec<(Name, Data)>, me: Option<&Data>) -> Step {
        loop {
            match term {
                C::Let(x, d, b) => {
                    let v = self.data(d, &locals, me);
                    locals.push((x.clone(), v));
                    term = b;
                }
                C::If(c, t, f) => {
                    term = if self.data(c, &locals, me).int() != 0 {
                        t
                    } else {
                        f
                    }
                }
                C::Halt(a) => return Step::Halt(self.data(a, &locals, me)),
                C::Call(f, a) => {
                    return Step::Apply(
                        self.data(f, &locals, me),
                        a.iter().map(|x| self.data(x, &locals, me)).collect(),
                    );
                }
                other => panic!("not in tail form: {other:?}"),
            }
        }
    }
    /// The one and only `apply` function.
    pub(crate) fn apply(&self, f: &Data, args: Vec<Data>) -> Step {
        let Data::Con(tag, _) = f else {
            panic!("applying a number")
        };
        let arm = &self.arms.codes[*tag];
        assert_eq!(arm.params.len(), args.len());
        self.body(
            &arm.body,
            arm.params.iter().cloned().zip(args).collect(),
            Some(f),
        )
    }
    pub(crate) fn start(&self) -> Step {
        self.body(&self.arms.main, vec![], None)
    }
    /// Drive the machine. With `checkpoint`, after every k-th step the WHOLE machine state is serialised to text and rebuilt from it.
    pub(crate) fn run(&self, checkpoint: Option<usize>) -> (i64, usize, usize) {
        let mut step = self.start();
        let (mut steps, mut largest) = (0, 0);
        loop {
            match step {
                Step::Halt(v) => return (v.int(), steps, largest),
                Step::Apply(f, args) => {
                    steps += 1;
                    let (f, args) = match checkpoint {
                        Some(k) if steps % k == 0 => {
                            let text = save(&f, &args);
                            largest = largest.max(text.len());
                            load(&text).expect("a saved state loads")
                        }
                        _ => (f, args),
                    };
                    step = self.apply(&f, args);
                }
            }
        }
    }
    /// The generated program as readable source.
    pub(crate) fn listing(&self) -> Vec<String> {
        self.arms
            .codes
            .iter()
            .enumerate()
            .map(|(i, c)| {
                format!(
                    "F{i} {{ {} }}  applied to ({})",
                    c.captured.join(", "),
                    c.params.join(", ")
                )
            })
            .collect()
    }
}
pub(crate) fn save(f: &Data, args: &[Data]) -> String {
    let mut s = String::new();
    f.write(&mut s);
    args.iter().for_each(|a| a.write(&mut s));
    s
}
pub(crate) fn load(text: &str) -> Option<(Data, Vec<Data>)> {
    let mut toks = text.split_whitespace();
    let mut items = vec![];
    while let Some(d) = Data::read(&mut toks) {
        items.push(d?);
    }
    let mut it = items.into_iter();
    Some((it.next()?, it.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cps::cps_program;
    use crate::names::{Fresh, unique};
    use crate::parser::parse;

    fn fact(n: i64) -> Defun {
        let fresh = Fresh::default();
        let p = parse(&format!(
            "(letrec fact (n) (if (< n 1) 1 (* n (fact (- n 1)))) (fact {n}))"
        ));
        Defun::from_cps(&cps_program(&unique(&p, &fresh), &fresh))
    }

    #[test]
    fn a_saved_state_loads_back_to_the_same_state() {
        let Step::Apply(f, a) = fact(5).start() else {
            panic!("halted at once")
        };
        let text = save(&f, &a);
        let (f2, a2) = load(&text).unwrap();
        assert_eq!(save(&f2, &a2), text);
    }

    #[test]
    fn saving_and_loading_at_every_step_changes_nothing() {
        let d = fact(10);
        assert_eq!(d.run(None).0, 3_628_800);
        assert_eq!(d.run(Some(1)).0, 3_628_800);
        assert!(load("( 1 2").is_none());
    }
}
