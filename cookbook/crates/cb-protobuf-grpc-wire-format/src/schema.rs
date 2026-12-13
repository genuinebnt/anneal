//! The schema: what a parsed `.proto` file says about each message. Field kinds, labels (singular, `optional`,
//! `repeated`, oneof members) and the reserved numbers. Names and declared types live here, never on the wire.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::wire::{I32, I64, LEN, VARINT};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    Int32,
    Int64,
    Uint32,
    Uint64,
    Sint32,
    Sint64,
    Bool,
    Enum,
    Fixed32,
    Sfixed32,
    Float,
    Fixed64,
    Sfixed64,
    Double,
    Str,
    Bytes,
    Message(String),
}
impl Kind {
    pub(crate) fn parse(s: &str) -> Option<Kind> {
        use Kind::*;
        Some(match s {
            "int32" => Int32,
            "int64" => Int64,
            "uint32" => Uint32,
            "uint64" => Uint64,
            "sint32" => Sint32,
            "sint64" => Sint64,
            "bool" => Bool,
            "fixed32" => Fixed32,
            "sfixed32" => Sfixed32,
            "float" => Float,
            "fixed64" => Fixed64,
            "sfixed64" => Sfixed64,
            "double" => Double,
            "string" => Str,
            "bytes" => Bytes,
            _ => return None,
        })
    }
    pub(crate) fn wire(&self) -> u8 {
        use Kind::*;
        match self {
            Int32 | Int64 | Uint32 | Uint64 | Sint32 | Sint64 | Bool | Enum => VARINT,
            Fixed32 | Sfixed32 | Float => I32,
            Fixed64 | Sfixed64 | Double => I64,
            Str | Bytes | Message(_) => LEN,
        }
    }
    pub(crate) fn packable(&self) -> bool {
        self.wire() != LEN
    }
}
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Label {
    Implicit,
    Explicit,
    Repeated,
    Map { key: Kind, value: Kind },
}
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) label: Label,
    pub(crate) oneof: Option<String>,
}
#[derive(Debug, Default)]
pub(crate) struct MessageDesc {
    pub(crate) fields: BTreeMap<u32, Field>,
    pub(crate) reserved_numbers: HashSet<u32>,
    pub(crate) reserved_names: HashSet<String>,
}
#[derive(Debug, Default)]
pub struct Schema {
    pub(crate) messages: HashMap<String, MessageDesc>,
    pub(crate) enums: HashSet<String>,
}
