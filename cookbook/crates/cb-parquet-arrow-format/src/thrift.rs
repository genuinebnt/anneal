//! Thrift's COMPACT protocol, the encoding of every piece of Parquet metadata (the footer and each page header).
//!
//! A struct is a run of fields, each one a header byte then a value, ended by a zero byte. The header byte holds the field's
//! TYPE in its low four bits and, in its high four bits, the DELTA from the previous field's id (1 to 15). A bigger jump writes
//! delta 0 and the id as a zigzag varint after the type byte. Integers are zigzag varints, so small numbers of either sign take
//! one byte. A boolean field has no value bytes: its type nibble IS the value (1 true, 2 false). A list header is one byte with
//! the element type in the low nibble and the length in the high nibble, or 15 and a varint length when the list is longer.
//! Because ids are explicit, a reader skips fields it does not know, which is how Parquet files stay readable across versions.
//!
//! This module reads any struct into a generic tree (`Tv`) and writes a tree back out. The Parquet-specific meaning of each field
//! id lives in `meta.rs`.

use std::fmt;

#[derive(Debug)]
pub struct ThriftError(pub String);

impl fmt::Display for ThriftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "thrift: {}", self.0)
    }
}

impl std::error::Error for ThriftError {}

type Res<T> = Result<T, ThriftError>;

fn err<T>(m: &str) -> Res<T> {
    Err(ThriftError(m.to_string()))
}

/// The wire type of a value (the low nibble of a field or list header).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ty {
    BoolTrue = 1,
    BoolFalse = 2,
    I8 = 3,
    I16 = 4,
    I32 = 5,
    I64 = 6,
    Double = 7,
    Binary = 8,
    List = 9,
    Set = 10,
    Map = 11,
    Struct = 12,
}

impl Ty {
    fn from(n: u8) -> Res<Ty> {
        Ok(match n {
            1 => Ty::BoolTrue,
            2 => Ty::BoolFalse,
            3 => Ty::I8,
            4 => Ty::I16,
            5 => Ty::I32,
            6 => Ty::I64,
            7 => Ty::Double,
            8 => Ty::Binary,
            9 => Ty::List,
            10 => Ty::Set,
            11 => Ty::Map,
            12 => Ty::Struct,
            _ => return err("unknown type nibble"),
        })
    }
}

/// A decoded value. Struct fields keep their ids, in file order.
#[derive(Clone, Debug, PartialEq)]
pub enum Tv {
    Bool(bool),
    I8(i8),
    I16(i16),
    I32(i32),
    I64(i64),
    Double(f64),
    Binary(Vec<u8>),
    List(Ty, Vec<Tv>),
    Struct(Vec<(i16, Tv)>),
}

impl Tv {
    pub fn field(&self, id: i16) -> Option<&Tv> {
        match self {
            Tv::Struct(fs) => fs.iter().find(|(i, _)| *i == id).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Tv::I8(v) => Some(*v as i64),
            Tv::I16(v) => Some(*v as i64),
            Tv::I32(v) => Some(*v as i64),
            Tv::I64(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Tv::Binary(b) => Some(b),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&[Tv]> {
        match self {
            Tv::List(_, v) => Some(v),
            _ => None,
        }
    }
    fn ty(&self) -> Ty {
        match self {
            Tv::Bool(true) => Ty::BoolTrue,
            Tv::Bool(false) => Ty::BoolFalse,
            Tv::I8(_) => Ty::I8,
            Tv::I16(_) => Ty::I16,
            Tv::I32(_) => Ty::I32,
            Tv::I64(_) => Ty::I64,
            Tv::Double(_) => Ty::Double,
            Tv::Binary(_) => Ty::Binary,
            Tv::List(..) => Ty::List,
            Tv::Struct(_) => Ty::Struct,
        }
    }
}

pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

pub fn write_struct(out: &mut Vec<u8>, fields: &[(i16, Tv)]) {
    let mut last = 0i16;
    for (id, v) in fields {
        let t = v.ty() as u8;
        let delta = id - last;
        if (1..=15).contains(&delta) {
            out.push((delta as u8) << 4 | t);
        } else {
            out.push(t);
            put_varint(out, zigzag(*id as i64));
        }
        last = *id;
        write_value(out, v);
    }
    out.push(0);
}

fn write_value(out: &mut Vec<u8>, v: &Tv) {
    match v {
        Tv::Bool(_) => {} // carried by the header nibble
        Tv::I8(x) => out.push(*x as u8),
        Tv::I16(x) => put_varint(out, zigzag(*x as i64)),
        Tv::I32(x) => put_varint(out, zigzag(*x as i64)),
        Tv::I64(x) => put_varint(out, zigzag(*x)),
        Tv::Double(x) => out.extend_from_slice(&x.to_le_bytes()),
        Tv::Binary(b) => {
            put_varint(out, b.len() as u64);
            out.extend_from_slice(b);
        }
        Tv::List(t, items) => {
            let et = if *t == Ty::BoolTrue || *t == Ty::BoolFalse { 2 } else { *t as u8 };
            if items.len() < 15 {
                out.push((items.len() as u8) << 4 | et);
            } else {
                out.push(0xF0 | et);
                put_varint(out, items.len() as u64);
            }
            for it in items {
                match it {
                    Tv::Bool(b) => out.push(if *b { 1 } else { 2 }),
                    Tv::Struct(fs) => write_struct(out, fs),
                    other => write_value(out, other),
                }
            }
        }
        Tv::Struct(fs) => write_struct(out, fs),
    }
}

pub struct Reader<'a> {
    pub buf: &'a [u8],
    pub pos: usize,
    depth: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0, depth: 0 }
    }
    fn byte(&mut self) -> Res<u8> {
        let b = *self.buf.get(self.pos).ok_or_else(|| ThriftError("unexpected end".into()))?;
        self.pos += 1;
        Ok(b)
    }
    fn varint(&mut self) -> Res<u64> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let b = self.byte()?;
            v |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return err("varint too long");
            }
        }
    }
    fn bytes(&mut self, n: usize) -> Res<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(|| ThriftError("length overflows".into()))?;
        let s = self.buf.get(self.pos..end).ok_or_else(|| ThriftError("unexpected end".into()))?;
        self.pos += n;
        Ok(s)
    }

    /// Read one struct (after its opening: the caller is at the first field header).
    pub fn read_struct(&mut self) -> Res<Tv> {
        // nested structs and lists recurse: bound the depth so hostile bytes cannot overflow the stack (an abort, not a panic)
        if self.depth >= 64 {
            return err("structures nest too deeply");
        }
        self.depth += 1;
        let r = self.read_struct_body();
        self.depth -= 1;
        r
    }

    fn read_struct_body(&mut self) -> Res<Tv> {
        let mut fields = Vec::new();
        let mut last = 0i16;
        loop {
            let h = self.byte()?;
            if h == 0 {
                return Ok(Tv::Struct(fields));
            }
            let t = Ty::from(h & 0x0F)?;
            let delta = (h >> 4) as i16;
            let id = if delta == 0 { unzigzag(self.varint()?) as i16 } else { last.wrapping_add(delta) };
            last = id;
            let v = self.read_value(t)?;
            fields.push((id, v));
        }
    }

    fn read_value(&mut self, t: Ty) -> Res<Tv> {
        Ok(match t {
            Ty::BoolTrue => Tv::Bool(true),
            Ty::BoolFalse => Tv::Bool(false),
            Ty::I8 => Tv::I8(self.byte()? as i8),
            Ty::I16 => Tv::I16(unzigzag(self.varint()?) as i16),
            Ty::I32 => Tv::I32(unzigzag(self.varint()?) as i32),
            Ty::I64 => Tv::I64(unzigzag(self.varint()?)),
            Ty::Double => Tv::Double(f64::from_le_bytes(self.bytes(8)?.try_into().unwrap())),
            Ty::Binary => {
                let n = self.varint()? as usize;
                Tv::Binary(self.bytes(n)?.to_vec())
            }
            Ty::List | Ty::Set => {
                if self.depth >= 64 {
                    return err("lists nest too deeply");
                }
                let h = self.byte()?;
                let mut n = (h >> 4) as usize;
                if n == 15 {
                    n = self.varint()? as usize;
                }
                let et = h & 0x0F;
                let t = if et == 2 { Ty::BoolFalse } else { Ty::from(et)? };
                let mut items = Vec::with_capacity(n.min(1 << 16));
                self.depth += 1;
                for _ in 0..n {
                    let item = match t {
                        Ty::BoolTrue | Ty::BoolFalse => self.byte().map(|b| Tv::Bool(b == 1)),
                        _ => self.read_value(t),
                    };
                    match item {
                        Ok(v) => items.push(v),
                        Err(e) => {
                            self.depth -= 1;
                            return Err(e);
                        }
                    }
                }
                self.depth -= 1;
                Tv::List(t, items)
            }
            Ty::Map => return err("maps are not used by the metadata this module reads"),
            Ty::Struct => self.read_struct()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zigzag_keeps_small_numbers_of_either_sign_short() {
        for (v, bytes) in [(0i64, 1), (-1, 1), (63, 1), (-64, 1), (64, 2), (i64::MAX, 10), (i64::MIN, 10)] {
            let mut out = Vec::new();
            put_varint(&mut out, zigzag(v));
            assert_eq!(out.len(), bytes, "{v}");
            assert_eq!(unzigzag(Reader::new(&out).varint().unwrap()), v);
        }
    }

    #[test]
    fn a_known_struct_has_the_documented_bytes() {
        // field 1: i32 = 5 ; field 3: bool true ; field 20: binary "hi" (delta 17 > 15: type byte then zigzag id)
        let mut out = Vec::new();
        write_struct(&mut out, &[(1, Tv::I32(5)), (3, Tv::Bool(true)), (20, Tv::Binary(b"hi".to_vec()))]);
        assert_eq!(out, vec![0x15, 0x0A, 0x21, 0x08, 0x28, 0x02, b'h', b'i', 0x00]);
    }

    #[test]
    fn nested_structs_lists_and_long_lists_round_trip() {
        let long = Tv::List(Ty::I32, (0..40).map(Tv::I32).collect());
        let tree = vec![
            (1, Tv::I64(-123456789012)),
            (2, Tv::List(Ty::Struct, vec![Tv::Struct(vec![(1, Tv::Binary(b"a".to_vec())), (4, Tv::Double(2.5))]), Tv::Struct(vec![])])),
            (9, long),
            (10, Tv::List(Ty::Binary, vec![Tv::Binary(b"x".to_vec()), Tv::Binary(vec![])])),
        ];
        let mut out = Vec::new();
        write_struct(&mut out, &tree);
        let mut r = Reader::new(&out);
        assert_eq!(r.read_struct().unwrap(), Tv::Struct(tree));
        assert_eq!(r.pos, out.len());
    }

    #[test]
    fn truncated_input_is_an_error_not_a_panic() {
        let mut out = Vec::new();
        write_struct(&mut out, &[(1, Tv::Binary(vec![7; 30]))]);
        for cut in 0..out.len() {
            assert!(Reader::new(&out[..cut]).read_struct().is_err(), "cut at {cut}");
        }
    }
}
