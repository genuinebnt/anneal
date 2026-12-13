//! The deserializer: the tag byte says what comes next, so one `any` method drives every `deserialize_*` call.
//! Input is untrusted: lengths are checked against the bytes left, nesting is capped, and every error has a position.

use serde::de::{
    self, DeserializeSeed, EnumAccess, IntoDeserializer, MapAccess, SeqAccess, VariantAccess,
    Visitor,
};
use serde::{Deserialize, Deserializer};

use crate::format::{
    Error, MAX_DEPTH, Result, T_BYTES, T_ENUM, T_F64, T_FALSE, T_MAP, T_NONE, T_SEQ, T_SINT,
    T_SOME, T_STR, T_TRUE, T_UINT, T_UNIT,
};

struct De<'de> {
    input: &'de [u8],
    pos: usize,
    depth: usize,
}
impl<'de> De<'de> {
    fn byte(&mut self) -> Result<u8> {
        let b = *self
            .input
            .get(self.pos)
            .ok_or(Error::Eof { pos: self.pos })?;
        self.pos += 1;
        Ok(b)
    }
    fn take(&mut self, n: usize) -> Result<&'de [u8]> {
        // `checked_add`/`get` so a hostile length can never overflow or index out of range
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.input.len())
            .ok_or(Error::Eof {
                pos: self.input.len(),
            })?;
        let s = &self.input[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn varint(&mut self) -> Result<u64> {
        let (mut v, mut shift) = (0u64, 0u32);
        loop {
            let b = self.byte()?;
            if shift == 63 && b > 1 {
                return Err(Error::VarintOverflow { pos: self.pos - 1 }); // 10th byte may only carry 1 bit
            }
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
            shift += 7;
            if shift > 63 {
                return Err(Error::VarintOverflow { pos: self.pos - 1 });
            }
        }
    }
    /// A length must not exceed the bytes left (every element takes at least one byte), so a 10-byte header can never
    /// make us allocate or loop for gigabytes.
    fn len(&mut self) -> Result<usize> {
        let at = self.pos;
        let n = self.varint()?;
        if n > (self.input.len() - self.pos) as u64 {
            return Err(Error::LengthTooLarge { pos: at, len: n });
        }
        Ok(n as usize)
    }
    fn str(&mut self) -> Result<&'de str> {
        let n = self.len()?;
        let start = self.pos;
        std::str::from_utf8(self.take(n)?).map_err(|_| Error::Utf8 { pos: start })
    }
    fn any<V: Visitor<'de>>(&mut self, v: V) -> Result<V::Value> {
        let tag_pos = self.pos;
        match self.byte()? {
            T_NONE => v.visit_none(),
            T_UNIT => v.visit_unit(),
            T_FALSE => v.visit_bool(false),
            T_TRUE => v.visit_bool(true),
            T_UINT => v.visit_u64(self.varint()?),
            T_SINT => {
                let z = self.varint()?;
                v.visit_i64((z >> 1) as i64 ^ -((z & 1) as i64))
            }
            T_F64 => v.visit_f64(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            T_STR => v.visit_borrowed_str(self.str()?), // lend the input: zero-copy for `&str` and Cow fields
            T_BYTES => {
                let n = self.len()?;
                v.visit_borrowed_bytes(self.take(n)?)
            }
            T_SOME => v.visit_some(&mut *self),
            T_SEQ => {
                let left = self.len()?;
                let mut acc = Counted {
                    de: &mut *self,
                    left,
                };
                let out = v.visit_seq(&mut acc)?;
                acc.finish(out)
            }
            T_MAP => {
                let left = self.len()?;
                let mut acc = Counted {
                    de: &mut *self,
                    left,
                };
                let out = v.visit_map(&mut acc)?;
                acc.finish(out)
            }
            T_ENUM => v.visit_enum(EnumAcc { de: self }),
            tag => Err(Error::BadTag { pos: tag_pos, tag }),
        }
    }
    fn guarded<R>(&mut self, f: impl FnOnce(&mut Self) -> Result<R>) -> Result<R> {
        if self.depth >= MAX_DEPTH {
            return Err(Error::TooDeep { pos: self.pos });
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }
}

pub(crate) fn from_bytes<'de, T: Deserialize<'de>>(input: &'de [u8]) -> Result<T> {
    let mut d = De {
        input,
        pos: 0,
        depth: 0,
    };
    let v = T::deserialize(&mut d).map_err(|e| match e {
        Error::Message(msg) => Error::At { pos: d.pos, msg }, // attach the position to errors raised by serde/derive code
        other => other,
    })?;
    match input.len() - d.pos {
        0 => Ok(v),
        n => Err(Error::Trailing { pos: d.pos, n }),
    }
}

struct Counted<'a, 'de> {
    de: &'a mut De<'de>,
    left: usize,
}
impl Counted<'_, '_> {
    fn finish<T>(&self, v: T) -> Result<T> {
        // the visitor returned without consuming everything: a bug or a mismatched type; surface it
        if self.left == 0 {
            Ok(v)
        } else {
            Err(Error::UnreadItems { pos: self.de.pos })
        }
    }
}
impl<'de> SeqAccess<'de> for Counted<'_, 'de> {
    type Error = Error;
    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        seed.deserialize(&mut *self.de).map(Some)
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}
impl<'de> MapAccess<'de> for Counted<'_, 'de> {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left -= 1;
        seed.deserialize(&mut *self.de).map(Some)
    }
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value> {
        seed.deserialize(&mut *self.de)
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.left)
    }
}
struct EnumAcc<'a, 'de> {
    de: &'a mut De<'de>,
}
impl<'de> EnumAccess<'de> for EnumAcc<'_, 'de> {
    type Error = Error;
    type Variant = Self;
    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self)> {
        let idx = self.de.varint()?;
        let idx = u32::try_from(idx)
            .map_err(|_| Error::Message(format!("variant index {idx} out of range")))?;
        // the derived variant identifier accepts a u32 index, so hand it a deserializer over the integer
        let d: de::value::U32Deserializer<Error> = idx.into_deserializer();
        Ok((seed.deserialize(d)?, self))
    }
}
impl<'de> VariantAccess<'de> for EnumAcc<'_, 'de> {
    type Error = Error;
    fn unit_variant(self) -> Result<()> {
        let pos = self.de.pos;
        match self.de.byte()? {
            T_UNIT => Ok(()),
            tag => Err(Error::BadTag { pos, tag }),
        }
    }
    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value> {
        seed.deserialize(&mut *self.de)
    }
    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, v: V) -> Result<V::Value> {
        self.de.guarded(|d| d.any(v))
    }
    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        v: V,
    ) -> Result<V::Value> {
        self.de.guarded(|d| d.any(v))
    }
}

impl<'de> Deserializer<'de> for &mut De<'de> {
    type Error = Error;
    fn deserialize_any<V: Visitor<'de>>(self, v: V) -> Result<V::Value> {
        self.guarded(|d| d.any(v))
    }
    fn deserialize_option<V: Visitor<'de>>(self, v: V) -> Result<V::Value> {
        self.guarded(|d| d.any(v)) // NONE -> visit_none, SOME -> visit_some: the tags already say it
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        v: V,
    ) -> Result<V::Value> {
        v.visit_newtype_struct(self) // serializer wrote the inner value directly
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        v: V,
    ) -> Result<V::Value> {
        self.guarded(|d| d.any(v))
    }
    fn is_human_readable(&self) -> bool {
        false
    }
    // everything else is dictated by the tag byte, so one entry point serves all of them
    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit unit_struct
        seq tuple tuple_struct map struct identifier ignored_any
    }
}
