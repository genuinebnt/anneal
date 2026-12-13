//! Instantiation: a validated module becomes a running [`Instance`] with its own memory, globals and table. Data and
//! element segments are copied in and the start function runs. Also the small stack and branch helpers the
//! interpreter loop uses, and [`Instance::call_export`], the way in from outside.
//!
//! The interpreter keeps ONE `u64` value stack. A callee's locals are the top of the caller's stack: the arguments
//! become locals and zero-filled extra locals follow. A label stack records, for each open block, where a branch
//! continues, the stack height and how many values a branch carries.

use crate::module::Module;
use crate::types::{Trap, Value};
use crate::{MAX_PAGES, PAGE};

#[derive(Clone, Copy)]
pub(crate) struct Label {
    pub(crate) cont: usize,   // pc to continue at after a branch to this label
    pub(crate) height: usize, // value-stack height at entry
    pub(crate) arity: u32,    // values a branch carries (0 for loops)
    pub(crate) is_loop: bool,
}

pub struct Instance<'m> {
    pub(crate) m: &'m Module,
    pub(crate) mem: Vec<u8>,
    pub(crate) globals: Vec<u64>,
    pub(crate) table: Vec<Option<u32>>,
    pub(crate) stack: Vec<u64>,
    pub(crate) labels: Vec<Label>,
    pub(crate) fuel: u64,
    pub(crate) budget: u64,
}

impl<'m> Instance<'m> {
    pub fn new(m: &'m Module) -> Result<Self, Trap> {
        let mem_pages = m.mem.map_or(0, |(min, _)| min);
        if mem_pages > MAX_PAGES {
            return Err(Trap::Instantiate(
                "memory larger than this interpreter allows",
            ));
        }
        let table_len = m.table.map_or(0, |(min, _)| min);
        if table_len > 10_000 {
            return Err(Trap::Instantiate("table too large"));
        }
        let mut inst = Instance {
            m,
            mem: vec![0; mem_pages as usize * PAGE],
            globals: m.globals.iter().map(|g| g.init).collect(),
            table: vec![None; table_len as usize],
            stack: Vec::new(),
            labels: Vec::new(),
            fuel: 0,
            budget: 2_000_000,
        };
        for (off, fs) in &m.elems {
            let off = *off as usize;
            if off + fs.len() > inst.table.len() {
                return Err(Trap::Instantiate("element segment does not fit the table"));
            }
            for (i, f) in fs.iter().enumerate() {
                inst.table[off + i] = Some(*f);
            }
        }
        for (off, bytes) in &m.data {
            let off = *off as usize;
            if off + bytes.len() > inst.mem.len() {
                return Err(Trap::Instantiate("data segment does not fit the memory"));
            }
            inst.mem[off..off + bytes.len()].copy_from_slice(bytes);
        }
        if let Some(s) = m.start {
            inst.fuel = inst.budget;
            inst.invoke(s, 0)?;
        }
        Ok(inst)
    }
    /// Sets the fuel each later call starts with: one unit per instruction executed. The default is 2,000,000.
    pub fn set_budget(&mut self, budget: u64) {
        self.budget = budget;
    }
    /// The fuel the last call left unused.
    pub fn fuel_left(&self) -> u64 {
        self.fuel
    }
    pub(crate) fn pop(&mut self) -> u64 {
        self.stack.pop().expect("validated code never underflows")
    }
    pub(crate) fn pop32(&mut self) -> u32 {
        self.pop() as u32
    }
    pub(crate) fn push32(&mut self, v: u32) {
        self.stack.push(v as u64);
    }
    /// Effective address check in u64 so `addr + offset` can never wrap around.
    pub(crate) fn ea(&self, addr: u32, offset: u32, size: u32) -> Result<usize, Trap> {
        let ea = addr as u64 + offset as u64;
        if ea + size as u64 > self.mem.len() as u64 {
            return Err(Trap::OutOfBoundsMemory);
        }
        Ok(ea as usize)
    }
    /// Branch to the label `depth` levels out: carry its arity values down to its height, pop labels, jump.
    pub(crate) fn branch(&mut self, depth: u32) -> usize {
        let idx = self.labels.len() - 1 - depth as usize;
        let l = self.labels[idx];
        let top = self.stack.len();
        let ar = l.arity as usize;
        self.stack.copy_within(top - ar..top, l.height);
        self.stack.truncate(l.height + ar);
        self.labels.truncate(if l.is_loop { idx + 1 } else { idx });
        l.cont
    }

    pub fn call_export(&mut self, name: &str, args: &[Value]) -> Result<Vec<Value>, Trap> {
        let m = self.m;
        let fidx = m
            .exports
            .iter()
            .find(|e| e.0 == name && e.1 == 0)
            .map(|e| e.2)
            .ok_or(Trap::NoSuchExport)?;
        let ty = &m.types[m.funcs[fidx as usize].type_idx as usize];
        if args.len() != ty.params.len() || args.iter().zip(&ty.params).any(|(a, p)| a.ty() != *p) {
            return Err(Trap::BadArguments);
        }
        self.stack.clear(); // a previous trap may have left garbage
        self.labels.clear();
        self.fuel = self.budget;
        self.stack.extend(args.iter().map(|a| a.raw()));
        self.invoke(fidx, 0)?;
        Ok(ty
            .results
            .iter()
            .zip(&self.stack)
            .map(|(&t, &r)| Value::from_raw(t, r))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::modules::{run, trap_module};
    use crate::decoder::decode;

    #[test]
    fn a_memory_over_the_page_cap_is_refused_at_instantiation() {
        let m = Module {
            mem: Some((MAX_PAGES + 1, None)),
            ..Module::default()
        };
        assert_eq!(
            Instance::new(&m).err(),
            Some(Trap::Instantiate(
                "memory larger than this interpreter allows"
            ))
        );
    }

    #[test]
    fn a_trap_leaves_the_instance_usable() {
        let m = decode(&trap_module()).unwrap();
        let mut i = Instance::new(&m).unwrap();
        let args = |a, b| [Value::I32(a), Value::I32(b)];
        assert_eq!(i.call_export("div_s", &args(7, 0)), Err(Trap::DivByZero));
        assert_eq!(i.call_export("div_s", &args(7, 2)), Ok(vec![Value::I32(3)]));
        assert_eq!(run(&trap_module(), "nope", &[]), Err(Trap::NoSuchExport));
    }
}
