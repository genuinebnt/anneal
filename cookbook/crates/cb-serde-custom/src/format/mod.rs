//! Layer 5: a complete custom data format, "tiny" (compact, self-describing, binary). This module holds the wire tags
//! and the error type. The serializer is in `serializer.rs`, the deserializer in `deserializer.rs`.

use std::fmt::Display;

use serde::{de, ser};

// Every value starts with a one-byte TAG so the decoder can implement `deserialize_any` (self-describing: no schema
// needed to walk the bytes). Structs and tuples are sequences WITHOUT field names, which is what makes it compact;
// enums are (variant INDEX varint, payload). Integers are LEB128 varints (signed ones zigzag-encoded).
//
//   NONE=0  FALSE=1  TRUE=2  UINT=3 varint  SINT=4 zigzag-varint  F64=5 8-byte LE  STR=6 len bytes  BYTES=7 len bytes
//   SOME=8 value  SEQ=9 len values  MAP=10 len (key value)*  ENUM=11 index payload  UNIT=12

mod deserializer; // from_bytes: the Deserializer, with depth and length guards
mod serializer; // to_bytes: the Serializer and its compound helper

pub(crate) use deserializer::from_bytes;
pub(crate) use serializer::to_bytes;

// The wire tags. The checks build malformed input from them, so most are visible to the crate.
pub(crate) const T_NONE: u8 = 0;
const T_FALSE: u8 = 1;
pub(crate) const T_TRUE: u8 = 2;
pub(crate) const T_UINT: u8 = 3;
pub(crate) const T_SINT: u8 = 4;
const T_F64: u8 = 5;
pub(crate) const T_STR: u8 = 6;
const T_BYTES: u8 = 7;
pub(crate) const T_SOME: u8 = 8;
pub(crate) const T_SEQ: u8 = 9;
const T_MAP: u8 = 10;
pub(crate) const T_ENUM: u8 = 11;
pub(crate) const T_UNIT: u8 = 12;
const MAX_DEPTH: usize = 64; // untrusted input must not be able to overflow our stack

/// Every decode error carries the byte offset where it was detected, so a corrupt file can be diagnosed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub(crate) enum Error {
    #[error("{0}")]
    Message(String),
    #[error("at byte {pos}: {msg}")]
    At { pos: usize, msg: String },
    #[error("at byte {pos}: unexpected end of input")]
    Eof { pos: usize },
    #[error("at byte {pos}: invalid tag {tag}")]
    BadTag { pos: usize, tag: u8 },
    #[error("at byte {pos}: invalid UTF-8")]
    Utf8 { pos: usize },
    #[error("at byte {pos}: varint too long")]
    VarintOverflow { pos: usize },
    #[error("at byte {pos}: length {len} exceeds remaining input")]
    LengthTooLarge { pos: usize, len: u64 },
    #[error("at byte {pos}: nesting deeper than {MAX_DEPTH}")]
    TooDeep { pos: usize },
    #[error("at byte {pos}: {n} trailing bytes after value")]
    Trailing { pos: usize, n: usize },
    #[error("at byte {pos}: sequence has unread elements")]
    UnreadItems { pos: usize },
    #[error("unsupported: {0}")]
    Unsupported(&'static str),
}
impl ser::Error for Error {
    fn custom<T: Display>(m: T) -> Self {
        Error::Message(m.to_string())
    }
}
impl de::Error for Error {
    fn custom<T: Display>(m: T) -> Self {
        Error::Message(m.to_string())
    }
}
pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_use_seven_bits_per_byte() {
        assert_eq!(to_bytes(&127u8).unwrap(), [T_UINT, 0x7f]);
        assert_eq!(to_bytes(&128u8).unwrap(), [T_UINT, 0x80, 0x01]);
        assert_eq!(to_bytes(&u64::MAX).unwrap().len(), 1 + 10);
    }

    #[test]
    fn structs_are_written_without_field_names() {
        #[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
        struct P {
            longfieldname: u8,
        }
        let b = to_bytes(&P { longfieldname: 1 }).unwrap();
        assert_eq!(b, [T_SEQ, 1, T_UINT, 1]);
        assert_eq!(from_bytes::<P>(&b).unwrap(), P { longfieldname: 1 });
    }

    #[test]
    fn nesting_past_the_depth_limit_is_an_error() {
        let deep = [T_SOME; MAX_DEPTH + 10];
        let r = from_bytes::<serde::de::IgnoredAny>(&deep);
        assert!(matches!(r, Err(Error::TooDeep { .. })), "{r:?}");
    }
}
