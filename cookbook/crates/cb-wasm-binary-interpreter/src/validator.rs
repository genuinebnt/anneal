//! The validator: a type check of every function body before anything runs, following the spec's algorithm.
//!
//! It keeps an operand stack of `Option<ValType>`, where `None` means "unknown". After `unreachable` or `br` the stack
//! is polymorphic: any pop succeeds. A control-frame stack records the stack height at the entry of each block, and
//! `end` must leave exactly the block's result above that height. Validation up front is what lets the interpreter
//! skip type checks on every instruction.

use crate::module::{Instr, Module, load_info, num_sig, store_info};
use crate::types::{Error, FuncType, Res, ValType};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Func,
    Block,
    Loop,
    If,
}
#[derive(Clone)]
struct Frame {
    kind: Kind,
    result: Option<ValType>,
    height: usize,
    unreachable: bool,
    has_else: bool,
}
type VR = Result<(), String>;

struct V<'a> {
    m: &'a Module,
    vals: Vec<Option<ValType>>, // None = unknown type (polymorphic stack after unreachable code)
    ctrls: Vec<Frame>,
    locals: Vec<ValType>,
}

impl V<'_> {
    fn top(&self) -> Result<&Frame, String> {
        self.ctrls
            .last()
            .ok_or_else(|| "empty control stack".to_string())
    }
    fn pop(&mut self, expect: Option<ValType>) -> Result<Option<ValType>, String> {
        let fr = self.top()?;
        if self.vals.len() == fr.height {
            return if fr.unreachable {
                Ok(expect)
            } else {
                Err("operand stack underflow".into())
            };
        }
        let actual = self.vals.pop().unwrap();
        if let (Some(a), Some(e)) = (actual, expect)
            && a != e
        {
            return Err(format!("type mismatch: expected {e:?}, found {a:?}"));
        }
        Ok(actual.or(expect))
    }
    fn pop_t(&mut self, t: ValType) -> VR {
        self.pop(Some(t)).map(|_| ())
    }
    fn set_unreachable(&mut self) -> VR {
        let h = self.top()?.height;
        self.vals.truncate(h);
        self.ctrls.last_mut().unwrap().unreachable = true;
        Ok(())
    }
    /// Types a branch to `depth` must supply: nothing for a loop (it re-enters), the result otherwise.
    fn label_type(&self, depth: u32) -> Result<Option<ValType>, String> {
        let i = self
            .ctrls
            .len()
            .checked_sub(1 + depth as usize)
            .ok_or("unknown label")?;
        let f = &self.ctrls[i];
        Ok(if f.kind == Kind::Loop { None } else { f.result })
    }
    fn local(&self, i: u32) -> Result<ValType, String> {
        self.locals
            .get(i as usize)
            .copied()
            .ok_or_else(|| format!("unknown local {i}"))
    }
    fn call_sig(&mut self, ty: &FuncType) -> VR {
        for p in ty.params.iter().rev() {
            self.pop_t(*p)?;
        }
        self.vals.extend(ty.results.iter().map(|&t| Some(t)));
        Ok(())
    }
    fn step(&mut self, ins: &Instr) -> VR {
        match ins {
            Instr::Unreachable => self.set_unreachable()?,
            Instr::Nop => {}
            Instr::Block { result, .. } | Instr::Loop { result } | Instr::If { result, .. } => {
                let kind = match ins {
                    Instr::Block { .. } => Kind::Block,
                    Instr::Loop { .. } => Kind::Loop,
                    _ => {
                        self.pop_t(ValType::I32)?;
                        Kind::If
                    }
                };
                self.ctrls.push(Frame {
                    kind,
                    result: *result,
                    height: self.vals.len(),
                    unreachable: false,
                    has_else: false,
                });
            }
            Instr::Else { .. } => {
                let fr = self.top()?.clone();
                if fr.kind != Kind::If || fr.has_else {
                    return Err("else without if".into());
                }
                if let Some(t) = fr.result {
                    self.pop_t(t)?;
                }
                if self.vals.len() != fr.height {
                    return Err("values remaining on stack at else".into());
                }
                let f = self.ctrls.last_mut().unwrap();
                f.has_else = true;
                f.unreachable = false;
            }
            Instr::End => {
                let fr = self.top()?.clone();
                if let Some(t) = fr.result {
                    self.pop_t(t)?;
                }
                if self.vals.len() != fr.height {
                    return Err("values remaining on stack at end of block".into());
                }
                if fr.kind == Kind::If && !fr.has_else && fr.result.is_some() {
                    return Err("if with a result requires an else branch".into());
                }
                self.ctrls.pop();
                if let (Some(t), true) = (fr.result, fr.kind != Kind::Func) {
                    self.vals.push(Some(t)); // None here would mean "unknown type", not "no value"
                }
            }
            Instr::Br(d) => {
                if let Some(t) = self.label_type(*d)? {
                    self.pop_t(t)?;
                }
                self.set_unreachable()?;
            }
            Instr::BrIf(d) => {
                self.pop_t(ValType::I32)?;
                let lt = self.label_type(*d)?;
                if let Some(t) = lt {
                    self.pop_t(t)?;
                    self.vals.push(Some(t));
                }
            }
            Instr::BrTable(ls, d) => {
                self.pop_t(ValType::I32)?;
                let dt = self.label_type(*d)?;
                for &l in ls {
                    if self.label_type(l)? != dt {
                        return Err("br_table targets have different types".into());
                    }
                }
                if let Some(t) = dt {
                    self.pop_t(t)?;
                }
                self.set_unreachable()?;
            }
            Instr::Return => {
                if let Some(t) = self.ctrls[0].result {
                    self.pop_t(t)?;
                }
                self.set_unreachable()?;
            }
            Instr::Call(f) => {
                let ti = *self
                    .m
                    .func_types
                    .get(*f as usize)
                    .ok_or_else(|| format!("unknown function {f}"))?;
                let ty = self.m.types[ti as usize].clone();
                self.call_sig(&ty)?;
            }
            Instr::CallIndirect(t) => {
                if self.m.table.is_none() {
                    return Err("call_indirect without a table".into());
                }
                let ty = self.m.types.get(*t as usize).ok_or("unknown type")?.clone();
                self.pop_t(ValType::I32)?;
                self.call_sig(&ty)?;
            }
            Instr::Drop => {
                self.pop(None)?;
            }
            Instr::Select => {
                self.pop_t(ValType::I32)?;
                let a = self.pop(None)?;
                let b = self.pop(a)?;
                self.vals.push(b.or(a));
            }
            Instr::LocalGet(i) => {
                let t = self.local(*i)?;
                self.vals.push(Some(t));
            }
            Instr::LocalSet(i) => {
                let t = self.local(*i)?;
                self.pop_t(t)?;
            }
            Instr::LocalTee(i) => {
                let t = self.local(*i)?;
                self.pop_t(t)?;
                self.vals.push(Some(t));
            }
            Instr::GlobalGet(i) => {
                let g = self.m.globals.get(*i as usize).ok_or("unknown global")?;
                self.vals.push(Some(g.ty));
            }
            Instr::GlobalSet(i) => {
                let g = self.m.globals.get(*i as usize).ok_or("unknown global")?;
                if !g.mutable {
                    return Err("global.set on an immutable global".into());
                }
                self.pop_t(g.ty)?;
            }
            Instr::Load { op, align, .. } | Instr::Store { op, align, .. } => {
                if self.m.mem.is_none() {
                    return Err("memory instruction without a memory".into());
                }
                let is_load = matches!(ins, Instr::Load { .. });
                let (ty, size) = match is_load {
                    true => load_info(*op).map(|(t, s, _)| (t, s)),
                    false => store_info(*op),
                }
                .unwrap();
                if *align > 3 || (1u32 << align) > size {
                    return Err("alignment must not be larger than natural".into());
                }
                if is_load {
                    self.pop_t(ValType::I32)?;
                    self.vals.push(Some(ty));
                } else {
                    self.pop_t(ty)?;
                    self.pop_t(ValType::I32)?;
                }
            }
            Instr::MemorySize | Instr::MemoryGrow => {
                if self.m.mem.is_none() {
                    return Err("memory instruction without a memory".into());
                }
                if matches!(ins, Instr::MemoryGrow) {
                    self.pop_t(ValType::I32)?;
                }
                self.vals.push(Some(ValType::I32));
            }
            Instr::I32Const(_) => self.vals.push(Some(ValType::I32)),
            Instr::I64Const(_) => self.vals.push(Some(ValType::I64)),
            Instr::Num(op) => {
                let (inp, out, n) = num_sig(*op).unwrap();
                for _ in 0..n {
                    self.pop_t(inp)?;
                }
                self.vals.push(Some(out));
            }
        }
        Ok(())
    }
}

pub fn validate(m: &Module) -> Res<()> {
    let e = |msg: &str| {
        Err(Error {
            offset: 0,
            msg: msg.to_string(),
        })
    };
    if m.func_types.iter().any(|&t| t as usize >= m.types.len()) {
        return e("function refers to unknown type");
    }
    if m.mem
        .is_some_and(|(min, max)| min > 65536 || max.is_some_and(|x| x > 65536))
    {
        return e("memory size must be at most 65536 pages");
    }
    for (_, kind, idx) in &m.exports {
        let n = match kind {
            0 => m.funcs.len(),
            1 => m.table.is_some() as usize,
            2 => m.mem.is_some() as usize,
            3 => m.globals.len(),
            _ => return e("unknown export kind"),
        };
        if *idx as usize >= n {
            return e("export index out of range");
        }
    }
    if let Some(s) = m.start {
        match m.func_types.get(s as usize) {
            Some(&t)
                if m.types[t as usize]
                    == (FuncType {
                        params: vec![],
                        results: vec![],
                    }) => {}
            _ => return e("start function must exist and have type [] -> []"),
        }
    }
    if !m.elems.is_empty() && m.table.is_none() {
        return e("element segment without a table");
    }
    if m.elems
        .iter()
        .flat_map(|(_, fs)| fs)
        .any(|&f| f as usize >= m.funcs.len())
    {
        return e("element refers to unknown function");
    }
    if !m.data.is_empty() && m.mem.is_none() {
        return e("data segment without a memory");
    }
    for f in &m.funcs {
        let ty = &m.types[f.type_idx as usize];
        let mut v = V {
            m,
            vals: vec![],
            ctrls: vec![],
            locals: ty.params.iter().chain(&f.locals).copied().collect(),
        };
        v.ctrls.push(Frame {
            kind: Kind::Func,
            result: ty.results.first().copied(),
            height: 0,
            unreachable: false,
            has_else: false,
        });
        for (pc, ins) in f.body.iter().enumerate() {
            v.step(ins).map_err(|msg| Error {
                offset: f.offs[pc],
                msg,
            })?;
        }
        if !v.ctrls.is_empty() {
            return Err(Error {
                offset: *f.offs.last().unwrap_or(&0),
                msg: "unterminated block".into(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::{Asm, I32, I32_ADD, ModuleBuilder};
    use crate::decoder::decode;

    fn check(results: &[u8], body: impl Fn(&mut Asm) -> &mut Asm) -> Res<()> {
        let mut a = Asm::default();
        body(&mut a);
        let mut mb = ModuleBuilder::default();
        mb.func(&[], results, &[], &a);
        validate(&decode(&mb.build()).unwrap())
    }

    #[test]
    fn an_add_with_nothing_on_the_stack_is_rejected() {
        let e = check(&[I32], |a| a.op(I32_ADD)).unwrap_err();
        assert!(e.msg.contains("underflow"), "{e:?}");
    }

    #[test]
    fn after_unreachable_the_stack_is_polymorphic() {
        // the same add is fine once the code cannot be reached: pops of an unknown stack succeed
        assert_eq!(check(&[I32], |a| a.op(0x00).op(I32_ADD)), Ok(()));
    }
}
