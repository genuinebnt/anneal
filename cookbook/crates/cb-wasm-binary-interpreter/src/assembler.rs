//! A small assembler, so tests can build modules without writing bytes by hand. [`Asm`] emits one function body,
//! [`ModuleBuilder`] lays out the sections. It is the encoder side of the reader's LEB128 (`uleb`, `sleb`). The opcode
//! constants at the bottom are the ones the hand-written test modules use.

pub(crate) const I32: u8 = 0x7F;
pub(crate) const I64: u8 = 0x7E;
pub(crate) const VOID: u8 = 0x40;

pub(crate) fn uleb(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}
pub(crate) fn sleb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7; // arithmetic shift
        if (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0) {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

/// Instruction emitter with chaining: `a.local_get(0).i32c(1).op(I32_ADD)`.
#[derive(Default, Clone)]
pub(crate) struct Asm(pub(crate) Vec<u8>);
impl Asm {
    pub(crate) fn op(&mut self, b: u8) -> &mut Self {
        self.0.push(b);
        self
    }
    fn imm(&mut self, b: u8, v: u32) -> &mut Self {
        self.0.push(b);
        uleb(&mut self.0, v as u64);
        self
    }
    pub(crate) fn i32c(&mut self, v: i32) -> &mut Self {
        self.0.push(0x41);
        sleb(&mut self.0, v as i64);
        self
    }
    pub(crate) fn i64c(&mut self, v: i64) -> &mut Self {
        self.0.push(0x42);
        sleb(&mut self.0, v);
        self
    }
    pub(crate) fn local_get(&mut self, i: u32) -> &mut Self {
        self.imm(0x20, i)
    }
    pub(crate) fn local_set(&mut self, i: u32) -> &mut Self {
        self.imm(0x21, i)
    }
    pub(crate) fn global_get(&mut self, i: u32) -> &mut Self {
        self.imm(0x23, i)
    }
    pub(crate) fn global_set(&mut self, i: u32) -> &mut Self {
        self.imm(0x24, i)
    }
    pub(crate) fn block(&mut self, bt: u8) -> &mut Self {
        self.op(0x02).op(bt)
    }
    pub(crate) fn loop_(&mut self, bt: u8) -> &mut Self {
        self.op(0x03).op(bt)
    }
    pub(crate) fn if_(&mut self, bt: u8) -> &mut Self {
        self.op(0x04).op(bt)
    }
    pub(crate) fn else_(&mut self) -> &mut Self {
        self.op(0x05)
    }
    pub(crate) fn end(&mut self) -> &mut Self {
        self.op(0x0B)
    }
    pub(crate) fn br(&mut self, d: u32) -> &mut Self {
        self.imm(0x0C, d)
    }
    pub(crate) fn br_if(&mut self, d: u32) -> &mut Self {
        self.imm(0x0D, d)
    }
    pub(crate) fn br_table(&mut self, ls: &[u32], d: u32) -> &mut Self {
        self.op(0x0E);
        uleb(&mut self.0, ls.len() as u64);
        for &l in ls {
            uleb(&mut self.0, l as u64);
        }
        uleb(&mut self.0, d as u64);
        self
    }
    pub(crate) fn call(&mut self, f: u32) -> &mut Self {
        self.imm(0x10, f)
    }
    pub(crate) fn call_indirect(&mut self, t: u32) -> &mut Self {
        self.imm(0x11, t).op(0)
    }
    pub(crate) fn mem(&mut self, op: u8, align: u32, offset: u32) -> &mut Self {
        self.op(op);
        uleb(&mut self.0, align as u64);
        uleb(&mut self.0, offset as u64);
        self
    }
}

fn section_bytes(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    uleb(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

#[derive(Default)]
pub(crate) struct ModuleBuilder {
    types: Vec<(Vec<u8>, Vec<u8>)>,
    funcs: Vec<(u32, Vec<u8>, Vec<u8>)>, // type, local types, body
    pub(crate) mem: Option<(u32, Option<u32>)>,
    pub(crate) table: Option<u32>,
    pub(crate) globals: Vec<(u8, bool, i64)>,
    pub(crate) exports: Vec<(String, u8, u32)>,
    pub(crate) start: Option<u32>,
    pub(crate) elems: Vec<(u32, Vec<u32>)>,
    pub(crate) data: Vec<(u32, Vec<u8>)>,
}

impl ModuleBuilder {
    pub(crate) fn type_(&mut self, p: &[u8], r: &[u8]) -> u32 {
        let t = (p.to_vec(), r.to_vec());
        match self.types.iter().position(|x| *x == t) {
            Some(i) => i as u32,
            None => {
                self.types.push(t);
                self.types.len() as u32 - 1
            }
        }
    }
    pub(crate) fn next_func(&self) -> u32 {
        self.funcs.len() as u32
    }
    /// Add a function; the final `end` is appended for you. Returns its function index.
    pub(crate) fn func(&mut self, p: &[u8], r: &[u8], locals: &[u8], body: &Asm) -> u32 {
        let t = self.type_(p, r);
        let mut b = body.0.clone();
        b.push(0x0B);
        self.funcs.push((t, locals.to_vec(), b));
        self.funcs.len() as u32 - 1
    }
    pub(crate) fn export(&mut self, name: &str, f: u32) -> &mut Self {
        self.exports.push((name.to_string(), 0, f));
        self
    }
    pub(crate) fn build(&self) -> Vec<u8> {
        let mut out = b"\0asm\x01\0\0\0".to_vec();
        let vec_of = |items: Vec<Vec<u8>>| {
            let mut v = Vec::new();
            uleb(&mut v, items.len() as u64);
            items.into_iter().for_each(|i| v.extend(i));
            v
        };
        let limits = |(min, max): (u32, Option<u32>)| {
            let mut v = vec![max.is_some() as u8];
            uleb(&mut v, min as u64);
            if let Some(x) = max {
                uleb(&mut v, x as u64);
            }
            v
        };
        let expr = |ty: u8, v: i64| {
            let mut e = vec![if ty == I32 { 0x41 } else { 0x42 }];
            sleb(&mut e, v);
            e.push(0x0B);
            e
        };
        let types = self.types.iter().map(|(p, r)| {
            let mut v = vec![0x60];
            uleb(&mut v, p.len() as u64);
            v.extend(p);
            uleb(&mut v, r.len() as u64);
            v.extend(r);
            v
        });
        section_bytes(&mut out, 1, &vec_of(types.collect()));
        let ftypes = self.funcs.iter().map(|f| {
            let mut v = Vec::new();
            uleb(&mut v, f.0 as u64);
            v
        });
        section_bytes(&mut out, 3, &vec_of(ftypes.collect()));
        if let Some(n) = self.table {
            let mut t = vec![0x70];
            t.extend(limits((n, None)));
            section_bytes(&mut out, 4, &vec_of(vec![t]));
        }
        if let Some(l) = self.mem {
            section_bytes(&mut out, 5, &vec_of(vec![limits(l)]));
        }
        if !self.globals.is_empty() {
            let gs = self.globals.iter().map(|&(t, m, v)| {
                let mut g = vec![t, m as u8];
                g.extend(expr(t, v));
                g
            });
            section_bytes(&mut out, 6, &vec_of(gs.collect()));
        }
        if !self.exports.is_empty() {
            let es = self.exports.iter().map(|(n, k, i)| {
                let mut e = Vec::new();
                uleb(&mut e, n.len() as u64);
                e.extend(n.as_bytes());
                e.push(*k);
                uleb(&mut e, *i as u64);
                e
            });
            section_bytes(&mut out, 7, &vec_of(es.collect()));
        }
        if let Some(s) = self.start {
            let mut v = Vec::new();
            uleb(&mut v, s as u64);
            section_bytes(&mut out, 8, &v);
        }
        if !self.elems.is_empty() {
            let es = self.elems.iter().map(|(off, fs)| {
                let mut e = vec![0];
                e.extend(expr(I32, *off as i64));
                uleb(&mut e, fs.len() as u64);
                fs.iter().for_each(|&f| uleb(&mut e, f as u64));
                e
            });
            section_bytes(&mut out, 9, &vec_of(es.collect()));
        }
        let codes = self.funcs.iter().map(|(_, locals, body)| {
            let mut groups: Vec<(u32, u8)> = Vec::new();
            for &l in locals {
                match groups.last_mut() {
                    Some((n, t)) if *t == l => *n += 1,
                    _ => groups.push((1, l)),
                }
            }
            let mut c = Vec::new();
            uleb(&mut c, groups.len() as u64);
            for (n, t) in groups {
                uleb(&mut c, n as u64);
                c.push(t);
            }
            c.extend(body);
            let mut e = Vec::new();
            uleb(&mut e, c.len() as u64);
            e.extend(c);
            e
        });
        section_bytes(&mut out, 10, &vec_of(codes.collect()));
        if !self.data.is_empty() {
            let ds = self.data.iter().map(|(off, bytes)| {
                let mut d = vec![0];
                d.extend(expr(I32, *off as i64));
                uleb(&mut d, bytes.len() as u64);
                d.extend(bytes);
                d
            });
            section_bytes(&mut out, 11, &vec_of(ds.collect()));
        }
        out
    }
}

// opcodes used by the hand-written tests
pub(crate) const I32_EQZ: u8 = 0x45;
pub(crate) const I32_LT_S: u8 = 0x48;
pub(crate) const I32_ADD: u8 = 0x6A;
pub(crate) const I32_SUB: u8 = 0x6B;
pub(crate) const I32_DIV_S: u8 = 0x6D;
pub(crate) const I32_DIV_U: u8 = 0x6E;
pub(crate) const I32_REM_S: u8 = 0x6F;
pub(crate) const I32_REM_U: u8 = 0x70;
pub(crate) const I32_SHL: u8 = 0x74;
pub(crate) const I32_ROTL: u8 = 0x77;
pub(crate) const I64_EQZ: u8 = 0x50;
pub(crate) const I64_ADD: u8 = 0x7C;
pub(crate) const I64_SUB: u8 = 0x7D;
pub(crate) const I64_MUL: u8 = 0x7E;
pub(crate) const I64_DIV_S: u8 = 0x7F;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128_encoders_match_the_known_vectors() {
        let mut v = Vec::new();
        uleb(&mut v, 624485);
        assert_eq!(v, [0xE5, 0x8E, 0x26]);
        v.clear();
        sleb(&mut v, -123456);
        assert_eq!(v, [0xC0, 0xBB, 0x78]);
    }

    #[test]
    fn func_appends_the_final_end() {
        let mut mb = ModuleBuilder::default();
        let f = mb.func(&[], &[], &[], &Asm::default());
        assert_eq!(f, 0);
        assert_eq!(mb.funcs[0].2, [0x0B]);
    }
}
