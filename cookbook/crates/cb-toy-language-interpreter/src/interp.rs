//! Back end A: the tree-walking interpreter over environments (`Rc<Env>` chains), with a call stack of names and
//! lines for traces, a call-depth limit (`Stack overflow.`) and a step FUEL limit, so a runaway script is an
//! error, not a hang.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::MAX_CALL_DEPTH;
use crate::ast::{ClassDecl, Expr, FnKind, Name, Stmt, UnOp};
use crate::errors::{Ev, RtErr, fuel_msg};
use crate::natives::{check_native_arity, native_globals};
use crate::value::{Alive, Class, Env, Instance, TwFunc, Value, arith, negate, truthy};

enum Flow {
    Next,
    Break,
    Continue,
    Return(Value),
}
struct Frame {
    name: Rc<str>,
    call_line: u32,
}

pub(crate) struct Interp {
    globals: HashMap<Rc<str>, Value>,
    pub(crate) out: String,
    fuel: u64,
    steps: u64,
    line: u32,
    frames: Vec<Frame>,
}

impl Interp {
    pub(crate) fn new(fuel: u64) -> Interp {
        Interp {
            globals: native_globals(),
            out: String::new(),
            fuel,
            steps: 0,
            line: 1,
            frames: vec![Frame {
                name: Rc::from("script"),
                call_line: 0,
            }],
        }
    }
    /// Build an error whose trace lists `[line N] in f()` from the innermost call outwards.
    fn rt(&self, line: u32, msg: impl Into<String>) -> RtErr {
        let n = self.frames.len();
        let trace = (0..n)
            .rev()
            .map(|i| {
                let l = if i == n - 1 {
                    line
                } else {
                    self.frames[i + 1].call_line
                };
                if i == 0 {
                    format!("[line {l}] in script")
                } else {
                    format!("[line {l}] in {}()", self.frames[i].name)
                }
            })
            .collect();
        RtErr {
            msg: msg.into(),
            trace,
        }
    }
    fn tick(&mut self) -> Ev<()> {
        self.steps += 1;
        if self.steps > self.fuel {
            return Err(self.rt(self.line, fuel_msg(self.fuel)));
        }
        Ok(())
    }
    pub(crate) fn run(&mut self, prog: &[Stmt]) -> Ev<()> {
        let root = Env::new(None);
        for s in prog {
            self.exec(s, &root)?;
        }
        Ok(())
    }

    fn exec_block(&mut self, ss: &[Stmt], env: &Rc<Env>) -> Ev<Flow> {
        for s in ss {
            match self.exec(s, env)? {
                Flow::Next => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Next)
    }
    fn declare(&mut self, n: &Name, v: Value, env: &Rc<Env>) {
        if n.depth.get().is_some() {
            env.define(n.name.clone(), v);
        } else {
            self.globals.insert(n.name.clone(), v);
        }
    }
    fn exec(&mut self, s: &Stmt, env: &Rc<Env>) -> Ev<Flow> {
        self.tick()?;
        match s {
            Stmt::Expr(e) => {
                self.eval(e, env)?;
            }
            Stmt::Var(n, init) => {
                let v = match init {
                    Some(e) => self.eval(e, env)?,
                    None => Value::Nil,
                };
                self.declare(n, v, env);
            }
            Stmt::Block(ss) => return self.exec_block(ss, &Env::new(Some(env.clone()))),
            Stmt::If(c, t, e) => {
                if truthy(&self.eval(c, env)?) {
                    return self.exec(t, env);
                } else if let Some(e) = e {
                    return self.exec(e, env);
                }
            }
            Stmt::While(c, body, incr) => {
                while truthy(&self.eval(c, env)?) {
                    match self.exec(body, env)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::Next | Flow::Continue => {}
                    }
                    if let Some(i) = incr {
                        self.eval(i, env)?; // `continue` lands here, so the increment is never skipped
                    }
                }
            }
            Stmt::Break(_) => return Ok(Flow::Break),
            Stmt::Continue(_) => return Ok(Flow::Continue),
            Stmt::Return(_, v) => {
                let v = match v {
                    Some(e) => self.eval(e, env)?,
                    None => Value::Nil,
                };
                return Ok(Flow::Return(v));
            }
            Stmt::Fun(d) => {
                let alive = Alive::new().map_err(|m| self.rt(d.name.span.line, m))?;
                let f = Value::Func(Rc::new(TwFunc {
                    _alive: alive,
                    decl: d.clone(),
                    closure: env.clone(),
                    is_init: false,
                }));
                self.declare(&d.name, f, env);
            }
            Stmt::Class(c) => self.exec_class(c, env)?,
        }
        Ok(Flow::Next)
    }
    fn exec_class(&mut self, c: &ClassDecl, env: &Rc<Env>) -> Ev<()> {
        let superclass = match &c.superclass {
            None => None,
            Some(n) => match self.lookup(n, env)? {
                Value::Class(k) => Some(k),
                _ => return Err(self.rt(n.span.line, "Superclass must be a class.")),
            },
        };
        // Methods close over an environment holding `super` (if any); binding later adds `this` on top.
        let method_env = match &superclass {
            Some(k) => {
                let e = Env::new(Some(env.clone()));
                e.define(Rc::from("super"), Value::Class(k.clone()));
                e
            }
            None => env.clone(),
        };
        let line = c.name.span.line;
        let mut methods = HashMap::new();
        for m in &c.methods {
            let alive = Alive::new().map_err(|e| self.rt(line, e))?;
            methods.insert(
                m.name.name.clone(),
                Rc::new(TwFunc {
                    _alive: alive,
                    decl: m.clone(),
                    closure: method_env.clone(),
                    is_init: m.kind == FnKind::Initializer,
                }),
            );
        }
        let class = Value::Class(Rc::new(Class {
            _alive: Alive::new().map_err(|e| self.rt(line, e))?,
            name: c.name.name.clone(),
            superclass,
            methods,
        }));
        self.declare(&c.name, class, env);
        Ok(())
    }

    fn lookup(&mut self, n: &Name, env: &Rc<Env>) -> Ev<Value> {
        self.line = n.span.line;
        match n.depth.get() {
            Some(d) => Ok(env.ancestor(d).get(&n.name).unwrap_or(Value::Nil)),
            None => match self.globals.get(&n.name) {
                Some(v) => Ok(v.clone()),
                None => Err(self.rt(n.span.line, format!("Undefined variable '{}'.", n.name))),
            },
        }
    }
    fn eval(&mut self, e: &Expr, env: &Rc<Env>) -> Ev<Value> {
        self.tick()?;
        match e {
            Expr::Nil => Ok(Value::Nil),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Num(n) => Ok(Value::Num(*n)),
            Expr::Str(s) => Ok(Value::Str(s.clone())),
            Expr::Var(n) => self.lookup(n, env),
            Expr::This(n) => self.lookup(n, env),
            Expr::Assign(n, v) => {
                let value = self.eval(v, env)?;
                self.line = n.span.line;
                match n.depth.get() {
                    Some(d) => {
                        env.ancestor(d).set(&n.name, value.clone());
                    }
                    None if self.globals.contains_key(&n.name) => {
                        self.globals.insert(n.name.clone(), value.clone());
                    }
                    None => {
                        return Err(
                            self.rt(n.span.line, format!("Undefined variable '{}'.", n.name))
                        );
                    }
                }
                Ok(value)
            }
            Expr::Unary(op, x, sp) => {
                let v = self.eval(x, env)?;
                self.line = sp.line;
                match op {
                    UnOp::Neg => negate(&v).map_err(|m| self.rt(sp.line, m)),
                    UnOp::Not => Ok(Value::Bool(!truthy(&v))),
                }
            }
            Expr::Binary(l, op, r, sp) => {
                let a = self.eval(l, env)?;
                let b = self.eval(r, env)?;
                self.line = sp.line;
                arith(*op, &a, &b).map_err(|m| self.rt(sp.line, m))
            }
            Expr::Logical(l, is_and, r) => {
                let a = self.eval(l, env)?;
                if truthy(&a) == *is_and {
                    self.eval(r, env)
                } else {
                    Ok(a)
                } // short-circuit
            }
            Expr::Call(c, args, sp) => {
                let callee = self.eval(c, env)?;
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval(a, env)?);
                }
                self.line = sp.line;
                self.call(callee, vals, sp.line)
            }
            Expr::Get(o, name, sp) => {
                let obj = self.eval(o, env)?;
                self.line = sp.line;
                let Value::Instance(inst) = obj else {
                    return Err(self.rt(sp.line, "Only instances have properties."));
                };
                if let Some(v) = inst.fields.borrow().get(name) {
                    return Ok(v.clone());
                }
                match inst.class.find_method(name) {
                    Some(m) => bind(&m, Value::Instance(inst.clone()))
                        .map(Value::Func)
                        .map_err(|e| self.rt(sp.line, e)),
                    None => Err(self.rt(sp.line, format!("Undefined property '{name}'."))),
                }
            }
            Expr::Set(o, name, v, sp) => {
                let obj = self.eval(o, env)?;
                self.line = sp.line;
                let Value::Instance(inst) = obj else {
                    return Err(self.rt(sp.line, "Only instances have fields."));
                };
                let value = self.eval(v, env)?;
                inst.fields.borrow_mut().insert(name.clone(), value.clone());
                Ok(value)
            }
            Expr::Super(n, method, sp) => {
                self.line = sp.line;
                let d = n.depth.get().unwrap_or(0);
                let sup = env.ancestor(d).get("super");
                let this = if d > 0 {
                    env.ancestor(d - 1).get("this")
                } else {
                    None
                };
                let (Some(Value::Class(sup)), Some(this)) = (sup, this) else {
                    return Err(self.rt(sp.line, "Invalid use of 'super'."));
                };
                match sup.find_method(method) {
                    Some(m) => bind(&m, this)
                        .map(Value::Func)
                        .map_err(|e| self.rt(sp.line, e)),
                    None => Err(self.rt(sp.line, format!("Undefined property '{method}'."))),
                }
            }
        }
    }

    fn call(&mut self, callee: Value, args: Vec<Value>, line: u32) -> Ev<Value> {
        match callee {
            Value::Func(f) => self.call_function(&f, args, line),
            Value::Native(n) => {
                check_native_arity(n, args.len()).map_err(|m| self.rt(line, m))?;
                (n.f)(&mut self.out, &args).map_err(|m| self.rt(line, m))
            }
            Value::Class(k) => {
                let alive = Alive::new().map_err(|m| self.rt(line, m))?;
                let inst = Value::Instance(Rc::new(Instance {
                    _alive: alive,
                    class: k.clone(),
                    fields: RefCell::new(HashMap::new()),
                }));
                match k.find_method("init") {
                    Some(init) => {
                        let bound = bind(&init, inst.clone()).map_err(|m| self.rt(line, m))?;
                        self.call_function(&bound, args, line)?;
                    }
                    None if args.is_empty() => {}
                    None => {
                        return Err(self.rt(
                            line,
                            format!("Expected 0 arguments but got {}.", args.len()),
                        ));
                    }
                }
                Ok(inst)
            }
            _ => Err(self.rt(line, "Can only call functions and classes.")),
        }
    }
    fn call_function(&mut self, f: &Rc<TwFunc>, args: Vec<Value>, line: u32) -> Ev<Value> {
        if args.len() != f.decl.params.len() {
            return Err(self.rt(
                line,
                format!(
                    "Expected {} arguments but got {}.",
                    f.decl.params.len(),
                    args.len()
                ),
            ));
        }
        if self.frames.len() > MAX_CALL_DEPTH {
            return Err(self.rt(line, "Stack overflow."));
        }
        let env = Env::new(Some(f.closure.clone()));
        for (p, v) in f.decl.params.iter().zip(args) {
            env.define(p.name.clone(), v);
        }
        self.frames.push(Frame {
            name: f.decl.name.name.clone(),
            call_line: line,
        });
        let flow = self.exec_block(&f.decl.body, &env)?;
        self.frames.pop();
        if f.is_init {
            return Ok(f.closure.get("this").unwrap_or(Value::Nil)); // `init` always returns the instance
        }
        Ok(match flow {
            Flow::Return(v) => v,
            _ => Value::Nil,
        })
    }
}

/// Method binding = a copy of the function whose closure has one extra scope holding `this`.
fn bind(m: &Rc<TwFunc>, this: Value) -> Result<Rc<TwFunc>, String> {
    let alive = Alive::new()?;
    let env = Env::new(Some(m.closure.clone()));
    env.define(Rc::from("this"), this);
    Ok(Rc::new(TwFunc {
        _alive: alive,
        decl: m.decl.clone(),
        closure: env,
        is_init: m.is_init,
    }))
}
