//! The serializer: every value becomes a tag byte and its payload. Structs and tuples are sequences without field
//! names, integers are LEB128 varints, signed ones zigzag-encoded.

use serde::Serialize;
use serde::ser::{
    SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

use crate::format::{
    Error, Result, T_BYTES, T_ENUM, T_F64, T_FALSE, T_MAP, T_NONE, T_SEQ, T_SINT, T_SOME, T_STR,
    T_TRUE, T_UINT, T_UNIT,
};

pub(crate) struct Ser {
    out: Vec<u8>,
}
impl Ser {
    fn varint(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.out.push(v as u8 | 0x80);
            v >>= 7;
        }
        self.out.push(v as u8);
    }
    fn header(&mut self, tag: u8, len: usize) {
        self.out.push(tag);
        self.varint(len as u64);
    }
}
/// One helper type implements all the compound traits: seq, tuple, struct, map and their enum variants are all
/// "a header was written, now write the children" here.
pub(crate) struct Compound<'a>(&'a mut Ser);

pub(crate) fn to_bytes<T: Serialize + ?Sized>(v: &T) -> Result<Vec<u8>> {
    let mut s = Ser { out: Vec::new() };
    v.serialize(&mut s)?;
    Ok(s.out)
}

impl<'a> Serializer for &'a mut Ser {
    type Ok = ();
    type Error = Error;
    type SerializeSeq = Compound<'a>;
    type SerializeTuple = Compound<'a>;
    type SerializeTupleStruct = Compound<'a>;
    type SerializeTupleVariant = Compound<'a>;
    type SerializeMap = Compound<'a>;
    type SerializeStruct = Compound<'a>;
    type SerializeStructVariant = Compound<'a>;

    // binary formats should say so: types like Color/HumanDuration then pick their compact representation
    fn is_human_readable(&self) -> bool {
        false
    }
    fn serialize_bool(self, v: bool) -> Result<()> {
        self.out.push(if v { T_TRUE } else { T_FALSE });
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<()> {
        self.serialize_i64(v.into())
    }
    fn serialize_i16(self, v: i16) -> Result<()> {
        self.serialize_i64(v.into())
    }
    fn serialize_i32(self, v: i32) -> Result<()> {
        self.serialize_i64(v.into())
    }
    fn serialize_i64(self, v: i64) -> Result<()> {
        self.out.push(T_SINT);
        self.varint(((v << 1) ^ (v >> 63)) as u64); // zigzag: small magnitudes stay small, sign in the low bit
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<()> {
        self.serialize_u64(v.into())
    }
    fn serialize_u16(self, v: u16) -> Result<()> {
        self.serialize_u64(v.into())
    }
    fn serialize_u32(self, v: u32) -> Result<()> {
        self.serialize_u64(v.into())
    }
    fn serialize_u64(self, v: u64) -> Result<()> {
        self.out.push(T_UINT);
        self.varint(v);
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<()> {
        self.serialize_f64(v.into())
    }
    fn serialize_f64(self, v: f64) -> Result<()> {
        self.out.push(T_F64);
        self.out.extend_from_slice(&v.to_le_bytes());
        Ok(())
    }
    fn serialize_char(self, v: char) -> Result<()> {
        self.serialize_str(v.encode_utf8(&mut [0; 4]))
    }
    fn serialize_str(self, v: &str) -> Result<()> {
        self.header(T_STR, v.len());
        self.out.extend_from_slice(v.as_bytes());
        Ok(())
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<()> {
        self.header(T_BYTES, v.len());
        self.out.extend_from_slice(v);
        Ok(())
    }
    fn serialize_none(self) -> Result<()> {
        self.out.push(T_NONE);
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Result<()> {
        self.out.push(T_SOME);
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<()> {
        self.out.push(T_UNIT);
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<()> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(self, _: &'static str, idx: u32, _: &'static str) -> Result<()> {
        self.out.push(T_ENUM);
        self.varint(idx.into());
        self.serialize_unit()
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> Result<()> {
        v.serialize(self) // transparent: a newtype costs nothing on the wire
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        idx: u32,
        _: &'static str,
        v: &T,
    ) -> Result<()> {
        self.out.push(T_ENUM);
        self.varint(idx.into());
        v.serialize(self)
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Compound<'a>> {
        // a length prefix needs the length up front; streaming unknown-length sequences would need a terminator
        let len = len.ok_or(Error::Unsupported("sequences of unknown length"))?;
        self.header(T_SEQ, len);
        Ok(Compound(self))
    }
    fn serialize_tuple(self, len: usize) -> Result<Compound<'a>> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Compound<'a>> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        idx: u32,
        _: &'static str,
        len: usize,
    ) -> Result<Compound<'a>> {
        self.out.push(T_ENUM);
        self.varint(idx.into());
        self.serialize_seq(Some(len))
    }
    fn serialize_map(self, len: Option<usize>) -> Result<Compound<'a>> {
        let len = len.ok_or(Error::Unsupported("maps of unknown length"))?;
        self.header(T_MAP, len);
        Ok(Compound(self))
    }
    fn serialize_struct(self, _: &'static str, len: usize) -> Result<Compound<'a>> {
        // structs are positional sequences: field names are NOT written. Consequence: `skip_serializing_if` and
        // `flatten` are incompatible with this format, and field order is part of the wire contract.
        self.serialize_seq(Some(len))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        idx: u32,
        _: &'static str,
        len: usize,
    ) -> Result<Compound<'a>> {
        self.serialize_tuple_variant("", idx, "", len)
    }
}
// All seven compound traits do the same thing here (write the child with no extra framing), so one macro stamps them out.
macro_rules! compound {
    ($($tr:ident :: $m:ident),*) => {$(
        impl $tr for Compound<'_> {
            type Ok = ();
            type Error = Error;
            fn $m<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<()> {
                v.serialize(&mut *self.0)
            }
            fn end(self) -> Result<()> {
                Ok(())
            }
        }
    )*};
}
compound!(
    SerializeSeq::serialize_element,
    SerializeTuple::serialize_element,
    SerializeTupleStruct::serialize_field,
    SerializeTupleVariant::serialize_field
);
// struct fields carry a name we deliberately drop; maps have separate key and value calls
impl SerializeStruct for Compound<'_> {
    type Ok = ();
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, _name: &'static str, v: &T) -> Result<()> {
        v.serialize(&mut *self.0)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}
impl SerializeStructVariant for Compound<'_> {
    type Ok = ();
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, _name: &'static str, v: &T) -> Result<()> {
        v.serialize(&mut *self.0)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}
impl SerializeMap for Compound<'_> {
    type Ok = ();
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Result<()> {
        k.serialize(&mut *self.0)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<()> {
        v.serialize(&mut *self.0)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}
