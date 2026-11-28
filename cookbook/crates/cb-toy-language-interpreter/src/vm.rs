//! Back end B, part two: the stack VM. Open upvalues point into the stack and are closed (copied to the heap) when
//! their variable goes out of scope. Fuel and the call-depth limit work as in the tree-walker.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::MAX_CALL_DEPTH;
use crate::bytecode::{Op, Proto, const_name};
use crate::errors::{Ev, RtErr, fuel_msg};
use crate::natives::{check_native_arity, native_globals};
use crate::value::{Alive, Upv, Value, VmClosure, arith, negate, truthy};

struct CallFrame {
    closure: Rc<VmClosure>,
    ip: usize,
    base: usize,
}
pub(crate) struct Vm {
    stack: Vec<Value>,
    frames: Vec<CallFrame>,
    globals: HashMap<Rc<str>, Value>,
    open: Vec<Rc<RefCell<Upv>>>,
    pub(crate) out: String,
    fuel: u64,
    steps: u64,
}

impl Vm {
    pub(crate) fn new(fuel: u64) -> Vm {
        Vm {
            stack: vec![],
            frames: vec![],
            globals: native_globals(),
            open: vec![],
            out: String::new(),
            fuel,
            steps: 0,
        }
    }
    fn pop(&mut self) -> Value {
        self.stack.pop().unwrap_or(Value::Nil) // the compiler keeps the stack balanced; Nil is only a panic-free fallback
    }
    fn peek(&self) -> Value {
        self.stack.last().cloned().unwrap_or(Value::Nil)
    }
    /// Error with a trace: every frame's saved `ip` points just past its current instruction, so `lines[ip - 1]` is where it is.
    fn err(&mut self, ip: usize, msg: impl Into<String>) -> RtErr {
        if let Some(f) = self.frames.last_mut() {
            f.ip = ip;
        }
        let n = self.frames.len();
        let trace = (0..n)
            .rev()
            .map(|i| {
                let f = &self.frames[i];
                let line = f
                    .closure
                    .proto
                    .lines
                    .get(f.ip.wrapping_sub(1))
                    .copied()
                    .unwrap_or(0);
                if i == 0 {
                    format!("[line {line}] in script")
                } else {
                    format!("[line {line}] in {}()", f.closure.proto.name)
                }
            })
            .collect();
        RtErr {
            msg: msg.into(),
            trace,
        }
    }
    fn capture(&mut self, slot: usize) -> Rc<RefCell<Upv>> {
        for u in &self.open {
            if matches!(&*u.borrow(), Upv::Open(s) if *s == slot) {
                return u.clone();
            }
        }
        let u = Rc::new(RefCell::new(Upv::Open(slot)));
        self.open.push(u.clone());
        u
    }
    /// Close every open upvalue at or above `from`: copy the stack value into the upvalue so it outlives the frame/scope.
    fn close_upvalues(&mut self, from: usize) {
        let stack = &self.stack;
        self.open.retain(|u| {
            let mut b = u.borrow_mut();
            let slot = match &*b {
                Upv::Open(s) => *s,
                Upv::Closed(_) => return false,
            };
            if slot >= from {
                *b = Upv::Closed(stack[slot].clone());
                false
            } else {
                true
            }
        });
    }
    pub(crate) fn run(&mut self, script: Rc<Proto>) -> Ev<()> {
        let alive = Alive::new().map_err(|m| self.err(0, m))?;
        let closure = Rc::new(VmClosure {
            _alive: alive,
            proto: script,
            upvalues: vec![],
        });
        self.stack.push(Value::Closure(closure.clone()));
        self.frames.push(CallFrame {
            closure,
            ip: 0,
            base: 0,
        });
        self.exec()
    }
    fn exec(&mut self) -> Ev<()> {
        let (mut closure, mut ip, mut base) = match self.frames.last() {
            Some(f) => (f.closure.clone(), f.ip, f.base),
            None => return Ok(()),
        };
        loop {
            self.steps += 1;
            if self.steps > self.fuel {
                return Err(self.err(ip, fuel_msg(self.fuel)));
            }
            let op = closure.proto.code[ip];
            ip += 1;
            match op {
                Op::Const(i) => self.stack.push(closure.proto.consts[i].clone()),
                Op::Nil => self.stack.push(Value::Nil),
                Op::True => self.stack.push(Value::Bool(true)),
                Op::False => self.stack.push(Value::Bool(false)),
                Op::Pop => {
                    self.pop();
                }
                Op::GetLocal(s) => self.stack.push(self.stack[base + s].clone()),
                Op::SetLocal(s) => self.stack[base + s] = self.peek(),
                Op::GetGlobal(i) => {
                    let name = const_name(&closure.proto, i);
                    match self.globals.get(&name) {
                        Some(v) => self.stack.push(v.clone()),
                        None => return Err(self.err(ip, format!("Undefined variable '{name}'."))),
                    }
                }
                Op::DefGlobal(i) => {
                    let v = self.pop();
                    self.globals.insert(const_name(&closure.proto, i), v);
                }
                Op::SetGlobal(i) => {
                    let name = const_name(&closure.proto, i);
                    if !self.globals.contains_key(&name) {
                        return Err(self.err(ip, format!("Undefined variable '{name}'.")));
                    }
                    self.globals.insert(name, self.peek());
                }
                Op::GetUpvalue(i) => {
                    let v = match &*closure.upvalues[i].borrow() {
                        Upv::Open(s) => self.stack[*s].clone(),
                        Upv::Closed(v) => v.clone(),
                    };
                    self.stack.push(v);
                }
                Op::SetUpvalue(i) => {
                    let v = self.peek();
                    match &mut *closure.upvalues[i].borrow_mut() {
                        Upv::Open(s) => self.stack[*s] = v,
                        Upv::Closed(c) => *c = v,
                    }
                }
                Op::Bin(b) => {
                    let (r, l) = (self.pop(), self.pop());
                    match arith(b, &l, &r) {
                        Ok(v) => self.stack.push(v),
                        Err(m) => return Err(self.err(ip, m)),
                    }
                }
                Op::Not => {
                    let v = self.pop();
                    self.stack.push(Value::Bool(!truthy(&v)));
                }
                Op::Neg => {
                    let v = self.pop();
                    match negate(&v) {
                        Ok(v) => self.stack.push(v),
                        Err(m) => return Err(self.err(ip, m)),
                    }
                }
                Op::Jump(t) => ip = t,
                Op::JumpIfFalse(t) => {
                    if !truthy(&self.peek()) {
                        ip = t;
                    }
                }
                Op::Loop(t) => ip = t,
                Op::Closure(i) => {
                    let proto = closure.proto.protos[i].clone();
                    let upvalues = proto
                        .upvals
                        .iter()
                        .map(|&(is_local, idx)| {
                            if is_local {
                                self.capture(base + idx)
                            } else {
                                closure.upvalues[idx].clone()
                            }
                        })
                        .collect();
                    let alive = match Alive::new() {
                        Ok(alive) => alive,
                        Err(m) => return Err(self.err(ip, m)),
                    };
                    self.stack.push(Value::Closure(Rc::new(VmClosure {
                        _alive: alive,
                        proto,
                        upvalues,
                    })));
                }
                Op::CloseUpvalue => {
                    self.close_upvalues(self.stack.len().saturating_sub(1));
                    self.pop();
                }
                Op::Call(argc) => {
                    let callee = self.stack[self.stack.len() - 1 - argc].clone();
                    match callee {
                        Value::Closure(c) => {
                            if c.proto.arity != argc {
                                return Err(self.err(
                                    ip,
                                    format!("Expected {} arguments but got {argc}.", c.proto.arity),
                                ));
                            }
                            if self.frames.len() > MAX_CALL_DEPTH {
                                return Err(self.err(ip, "Stack overflow."));
                            }
                            if let Some(f) = self.frames.last_mut() {
                                f.ip = ip;
                            }
                            base = self.stack.len() - 1 - argc;
                            self.frames.push(CallFrame {
                                closure: c.clone(),
                                ip: 0,
                                base,
                            });
                            closure = c;
                            ip = 0;
                        }
                        Value::Native(n) => {
                            if let Err(m) = check_native_arity(n, argc) {
                                return Err(self.err(ip, m));
                            }
                            let args = self.stack.split_off(self.stack.len() - argc);
                            self.pop();
                            match (n.f)(&mut self.out, &args) {
                                Ok(v) => self.stack.push(v),
                                Err(m) => return Err(self.err(ip, m)),
                            }
                        }
                        _ => return Err(self.err(ip, "Can only call functions and classes.")),
                    }
                }
                Op::Return => {
                    let result = self.pop();
                    self.close_upvalues(base);
                    self.stack.truncate(base);
                    self.frames.pop();
                    let Some(f) = self.frames.last() else {
                        return Ok(());
                    };
                    (closure, ip, base) = (f.closure.clone(), f.ip, f.base);
                    self.stack.push(result);
                }
            }
        }
    }
}
