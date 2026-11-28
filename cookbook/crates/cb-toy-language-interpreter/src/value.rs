//! Run-time values and the arithmetic, comparison and printing both back ends share: they use the SAME helpers, so
//! they cannot disagree on semantics. Every heap object holds an [`Alive`] token, which caps live objects at
//! [`MAX_LIVE`](crate::MAX_LIVE). The run-time objects of both back ends live here too: built-in functions, the
//! tree-walker's scopes and functions, classes and instances, and the VM's closures and upvalues.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::rc::Rc;

use crate::ast::{BinOp, FunDecl};
use crate::bytecode::Proto;
use crate::{MAX_LIVE, MAX_TEXT};

pub(crate) type NR = Result<Value, String>;

#[derive(Clone)]
pub(crate) enum Value {
    Nil,
    Bool(bool),
    Num(f64),
    Str(Rc<str>),
    List(Rc<List>),
    Native(&'static NativeFn),
    Func(Rc<TwFunc>),
    Class(Rc<Class>),
    Instance(Rc<Instance>),
    Closure(Rc<VmClosure>),
}

thread_local! {
    pub(crate) static LIVE: Cell<usize> = const { Cell::new(0) };
}
/// One live object. Every chain of values (list in list, closure in closure, instance in field) passes through objects
/// that hold one of these, so the limit also bounds how deeply Rust recurses when it frees such a chain.
pub(crate) struct Alive;
impl Alive {
    pub(crate) fn new() -> Result<Alive, String> {
        let live = LIVE.get() + 1;
        if live > MAX_LIVE {
            return Err("Out of memory: too many live objects.".into());
        }
        LIVE.set(live);
        Ok(Alive)
    }
}
impl Drop for Alive {
    fn drop(&mut self) {
        LIVE.set(LIVE.get().saturating_sub(1));
    }
}
pub(crate) struct List {
    pub(crate) items: RefCell<Vec<Value>>,
    pub(crate) _alive: Alive,
}

pub(crate) struct TwFunc {
    pub(crate) _alive: Alive,
    pub(crate) decl: Rc<FunDecl>,
    pub(crate) closure: Rc<Env>,
    pub(crate) is_init: bool,
}
pub(crate) struct Class {
    pub(crate) _alive: Alive,
    pub(crate) name: Rc<str>,
    pub(crate) superclass: Option<Rc<Class>>,
    pub(crate) methods: HashMap<Rc<str>, Rc<TwFunc>>,
}
impl Class {
    pub(crate) fn find_method(&self, name: &str) -> Option<Rc<TwFunc>> {
        std::iter::successors(Some(self), |c| c.superclass.as_deref())
            .find_map(|c| c.methods.get(name).cloned())
    }
}
pub(crate) struct Instance {
    pub(crate) _alive: Alive,
    pub(crate) class: Rc<Class>,
    pub(crate) fields: RefCell<HashMap<Rc<str>, Value>>,
}

/// A built-in function: its name, how many arguments it takes, and the Rust function that runs it.
pub(crate) struct NativeFn {
    pub(crate) name: &'static str,
    pub(crate) min: usize,
    pub(crate) max: usize,
    pub(crate) f: fn(&mut String, &[Value]) -> NR,
}

/// A scope of the tree-walker: its variables, newest last, and the scope it sits in. Functions close over one.
pub(crate) struct Env {
    vars: RefCell<Vec<(Rc<str>, Value)>>,
    parent: Option<Rc<Env>>,
}
impl Env {
    pub(crate) fn new(parent: Option<Rc<Env>>) -> Rc<Env> {
        Rc::new(Env {
            vars: RefCell::new(Vec::new()),
            parent,
        })
    }
    pub(crate) fn define(&self, name: Rc<str>, v: Value) {
        self.vars.borrow_mut().push((name, v));
    }
    /// The resolver guarantees `d` scopes exist; falling back to `self` is unreachable but keeps this panic-free.
    pub(crate) fn ancestor(self: &Rc<Env>, d: usize) -> &Rc<Env> {
        let mut e = self;
        for _ in 0..d {
            e = e.parent.as_ref().unwrap_or(e);
        }
        e
    }
    pub(crate) fn get(&self, name: &str) -> Option<Value> {
        self.vars
            .borrow()
            .iter()
            .rev()
            .find(|(k, _)| &**k == name)
            .map(|(_, v)| v.clone())
    }
    pub(crate) fn set(&self, name: &str, v: Value) -> bool {
        match self
            .vars
            .borrow_mut()
            .iter_mut()
            .rev()
            .find(|(k, _)| &**k == name)
        {
            Some(slot) => {
                slot.1 = v;
                true
            }
            None => false,
        }
    }
}

/// A function of the bytecode back end with the variables it captured.
pub(crate) struct VmClosure {
    pub(crate) _alive: Alive,
    pub(crate) proto: Rc<Proto>,
    pub(crate) upvalues: Vec<Rc<RefCell<Upv>>>,
}
/// Open = still lives in the VM stack at that slot; Closed = the value was moved to the heap when its scope ended.
pub(crate) enum Upv {
    Open(usize),
    Closed(Value),
}

pub(crate) fn truthy(v: &Value) -> bool {
    !matches!(v, Value::Nil | Value::Bool(false))
}
fn equals(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Nil, Value::Nil) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Num(x), Value::Num(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::List(x), Value::List(y)) => Rc::ptr_eq(x, y),
        (Value::Native(x), Value::Native(y)) => std::ptr::eq(*x, *y),
        (Value::Func(x), Value::Func(y)) => Rc::ptr_eq(x, y),
        (Value::Class(x), Value::Class(y)) => Rc::ptr_eq(x, y),
        (Value::Instance(x), Value::Instance(y)) => Rc::ptr_eq(x, y),
        (Value::Closure(x), Value::Closure(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}
fn fmt_num(n: f64) -> String {
    if n.is_nan() {
        "nan".into()
    } else if n.is_infinite() {
        if n > 0.0 { "inf".into() } else { "-inf".into() }
    } else if n == n.trunc() && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}
/// A list may hold the same list many times, so its text can be exponentially longer than the value: stop at the limit.
pub(crate) fn stringify(v: &Value) -> Result<String, String> {
    let mut out = String::new();
    write_value(&mut out, v, 0)?;
    Ok(out)
}
fn room(len: usize) -> Result<(), String> {
    if len > MAX_TEXT {
        return Err("String too long.".into());
    }
    Ok(())
}
fn write_value(out: &mut String, v: &Value, depth: usize) -> Result<(), String> {
    match v {
        Value::Nil => out.push_str("nil"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(&fmt_num(*n)),
        Value::Str(s) => {
            room(out.len() + s.len())?;
            out.push_str(s);
        }
        Value::List(_) if depth > 8 => out.push_str("[...]"), // a list that contains itself must not recurse forever
        Value::List(l) => {
            out.push('[');
            for (i, x) in l.items.borrow().iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_value(out, x, depth + 1)?;
                room(out.len())?;
            }
            out.push(']');
        }
        Value::Native(n) => {
            let _ = write!(out, "<native {}>", n.name);
        }
        Value::Func(f) => {
            let _ = write!(out, "<fn {}>", f.decl.name.name);
        }
        Value::Closure(c) => {
            let _ = write!(out, "<fn {}>", c.proto.name);
        }
        Value::Class(c) => {
            let _ = write!(out, "<class {}>", c.name);
        }
        Value::Instance(i) => {
            let _ = write!(out, "{} instance", i.class.name);
        }
    }
    room(out.len())
}
pub(crate) fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Nil => "nil",
        Value::Bool(_) => "bool",
        Value::Num(_) => "number",
        Value::Str(_) => "string",
        Value::List(_) => "list",
        Value::Native(_) => "native",
        Value::Func(_) | Value::Closure(_) => "function",
        Value::Class(_) => "class",
        Value::Instance(_) => "instance",
    }
}

pub(crate) fn arith(op: BinOp, l: &Value, r: &Value) -> NR {
    use BinOp::*;
    match (op, l, r) {
        (Eq, _, _) => Ok(Value::Bool(equals(l, r))),
        (Ne, _, _) => Ok(Value::Bool(!equals(l, r))),
        (Add, Value::Str(a), Value::Str(b)) => {
            room(a.len() + b.len())?;
            Ok(Value::Str(Rc::from(format!("{a}{b}"))))
        }
        (Add, Value::Num(_), Value::Num(_)) => num_op(op, l, r),
        (Add, _, _) => Err("Operands must be two numbers or two strings.".into()),
        _ => num_op(op, l, r),
    }
}
fn num_op(op: BinOp, l: &Value, r: &Value) -> NR {
    use BinOp::*;
    let (Value::Num(a), Value::Num(b)) = (l, r) else {
        return Err("Operands must be numbers.".into());
    };
    let (a, b) = (*a, *b);
    Ok(match op {
        Add => Value::Num(a + b),
        Sub => Value::Num(a - b),
        Mul => Value::Num(a * b),
        Div | Rem if b == 0.0 => return Err("Division by zero.".into()),
        Div => Value::Num(a / b),
        Rem => Value::Num(a % b),
        Lt => Value::Bool(a < b),
        Le => Value::Bool(a <= b),
        Gt => Value::Bool(a > b),
        Ge => Value::Bool(a >= b),
        Eq | Ne => Value::Bool(false), // handled in `arith`
    })
}
pub(crate) fn negate(v: &Value) -> NR {
    match v {
        Value::Num(n) => Ok(Value::Num(-n)),
        _ => Err("Operand must be a number.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_print_without_a_fraction() {
        assert_eq!(fmt_num(3.0), "3");
        assert_eq!(fmt_num(-0.5), "-0.5");
        assert_eq!(fmt_num(1e15), "1000000000000000");
        assert_eq!(fmt_num(f64::INFINITY), "inf");
    }

    #[test]
    fn only_nil_and_false_are_falsy() {
        assert!(!truthy(&Value::Nil) && !truthy(&Value::Bool(false)));
        assert!(truthy(&Value::Num(0.0)) && truthy(&Value::Str("".into())));
    }

    #[test]
    fn division_by_zero_is_an_error_not_infinity() {
        assert!(arith(BinOp::Div, &Value::Num(1.0), &Value::Num(0.0)).is_err());
    }
}
