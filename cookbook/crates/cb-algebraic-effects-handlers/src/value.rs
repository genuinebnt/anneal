//! What all three implementations share: values (generic over `R`, how each one represents a resumption),
//! environments, primitives, printing, the `World` (output and the perform budget) and `Obs`, everything
//! observable about a run.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::syntax::{Name, Op, T};

pub(crate) enum Val<R> {
    Int(i64),
    Nil,
    Cons(Rc<(Val<R>, Val<R>)>),
    Fun(Rc<FunVal<R>>),
    Resume(Rc<R>),
}
impl<R> Clone for Val<R> {
    fn clone(&self) -> Self {
        match self {
            Val::Int(k) => Val::Int(*k),
            Val::Nil => Val::Nil,
            Val::Cons(c) => Val::Cons(c.clone()),
            Val::Fun(f) => Val::Fun(f.clone()),
            Val::Resume(r) => Val::Resume(r.clone()),
        }
    }
}
pub(crate) struct FunVal<R> {
    me: Option<Name>,
    param: Name,
    pub(crate) body: T,
    env: Env<R>,
}
pub(crate) type Env<R> = Option<Rc<Binding<R>>>;
pub(crate) struct Binding<R> {
    name: Name,
    value: Val<R>,
    next: Env<R>,
}
pub(crate) fn bind_var<R>(env: &Env<R>, name: &Name, value: Val<R>) -> Env<R> {
    Some(Rc::new(Binding {
        name: name.clone(),
        value,
        next: env.clone(),
    }))
}
pub(crate) fn find<R>(env: &Env<R>, x: &str) -> Result<Val<R>, String> {
    let mut cur = env;
    while let Some(b) = cur {
        if &*b.name == x {
            return Ok(b.value.clone());
        }
        cur = &b.next;
    }
    Err(format!("unbound variable {x}"))
}
pub(crate) fn closure<R>(me: Option<&Name>, param: &Name, body: &T, env: &Env<R>) -> Val<R> {
    Val::Fun(Rc::new(FunVal {
        me: me.cloned(),
        param: param.clone(),
        body: body.clone(),
        env: env.clone(),
    }))
}
/// The environment in which a function body runs.
pub(crate) fn call_env<R>(f: &Rc<FunVal<R>>, arg: Val<R>) -> Env<R> {
    let mut env = f.env.clone();
    if let Some(me) = &f.me {
        env = bind_var(&env, me, Val::Fun(f.clone()));
    }
    bind_var(&env, &f.param, arg)
}
pub(crate) fn int<R>(v: &Val<R>) -> Result<i64, String> {
    match v {
        Val::Int(k) => Ok(*k),
        _ => Err("type error: integer expected".into()),
    }
}
pub(crate) fn prim<R>(o: Op, a: &Val<R>, b: &Val<R>) -> Result<Val<R>, String> {
    let (a, b) = (int(a)?, int(b)?);
    Ok(Val::Int(match o {
        Op::Add => a.wrapping_add(b),
        Op::Sub => a.wrapping_sub(b),
        Op::Mul => a.wrapping_mul(b),
        Op::Lt => i64::from(a < b),
    }))
}
pub(crate) fn cons<R>(h: Val<R>, t: Val<R>) -> Val<R> {
    Val::Cons(Rc::new((h, t)))
}
pub(crate) fn append<R>(a: &Val<R>, b: Val<R>) -> Result<Val<R>, String> {
    let mut items = vec![];
    let mut cur = a;
    loop {
        match cur {
            Val::Nil => break,
            Val::Cons(c) => {
                items.push(c.0.clone());
                cur = &c.1;
            }
            _ => return Err("type error: list expected".into()),
        }
    }
    Ok(items.into_iter().rev().fold(b, |t, h| cons(h, t)))
}
/// Some(None) = empty list, Some(Some((head, tail))) = non-empty.
pub(crate) type ListView<R> = Option<(Val<R>, Val<R>)>;
pub(crate) fn view<R>(v: &Val<R>) -> Result<ListView<R>, String> {
    match v {
        Val::Nil => Ok(None),
        Val::Cons(c) => Ok(Some((c.0.clone(), c.1.clone()))),
        _ => Err("type error: list expected".into()),
    }
}
pub(crate) fn render<R>(v: &Val<R>) -> String {
    match v {
        Val::Int(k) => k.to_string(),
        Val::Nil | Val::Cons(_) => {
            let mut items = vec![];
            let mut cur = v;
            while let Val::Cons(c) = cur {
                items.push(render(&c.0));
                cur = &c.1;
            }
            let tail = if matches!(cur, Val::Nil) {
                String::new()
            } else {
                format!(" . {}", render(cur))
            };
            format!("[{}{tail}]", items.join(" "))
        }
        Val::Fun(_) => "<fn>".into(),
        Val::Resume(_) => "<continuation>".into(),
    }
}

/// Output and a budget on `perform`, which bounds the exponential blow-up multi-shot handlers can cause. All three implementations
/// evaluate in the same order, so they run out at exactly the same point.
#[derive(Default)]
pub(crate) struct World {
    pub(crate) log: RefCell<Vec<String>>,
    pub(crate) performs: Cell<usize>,
}
const PERFORM_BUDGET: usize = 3000;
impl World {
    pub(crate) fn print<R>(&self, v: &Val<R>) {
        self.log.borrow_mut().push(render(v));
    }
    pub(crate) fn count_perform(&self) -> Result<(), String> {
        self.performs.set(self.performs.get() + 1);
        if self.performs.get() > PERFORM_BUDGET {
            Err("perform budget exhausted".into())
        } else {
            Ok(())
        }
    }
}
pub(crate) fn unhandled(op: &str) -> String {
    format!("unhandled effect {op}")
}

/// Everything observable about a run: the three implementations must agree on all of it. A plain record, so its
/// fields are public.
#[derive(Debug, PartialEq, Clone)]
pub struct Obs {
    pub result: Result<String, String>,
    pub log: Vec<String>,
    pub performs: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    type V = Val<()>;

    #[test]
    fn lists_render_with_brackets_and_pairs_with_a_dot() {
        let list: V = cons(Val::Int(1), cons(Val::Int(2), Val::Nil));
        assert_eq!(render(&list), "[1 2]");
        assert_eq!(render(&cons::<()>(Val::Int(1), Val::Int(2))), "[1 . 2]");
    }

    #[test]
    fn the_perform_budget_stops_runaway_handlers() {
        let w = World::default();
        for _ in 0..PERFORM_BUDGET {
            assert!(w.count_perform().is_ok());
        }
        assert_eq!(
            w.count_perform(),
            Err("perform budget exhausted".to_string())
        );
    }
}
