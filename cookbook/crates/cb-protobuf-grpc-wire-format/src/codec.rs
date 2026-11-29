//! The reflective codec: encode and decode any message of a [`Schema`](crate::schema::Schema) without generated
//! code. Any field order is accepted, unknown fields are kept and re-emitted, a repeated singular scalar means last one
//! wins, repeated singular messages merge, and packed and expanded repeated fields are both accepted.

use std::collections::BTreeMap;

use crate::schema::{Kind, Label, MessageDesc, Schema};
use crate::wire::{
    LEN, MAX_DEPTH, WireError, get_tag, get_varint, put_tag, put_varint, skip, take, unzigzag,
    zigzag,
};

/// Floats are kept as raw bits so that NaN round-trips and `Eq`/`Ord` are lawful.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Int(i64),
    Uint(u64),
    Bool(bool),
    Bits32(u32),
    Bits64(u64),
    Str(String),
    Bytes(Vec<u8>),
    Msg(Message),
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Slot {
    One(Value),
    Many(Vec<Value>),
    Map(BTreeMap<Value, Value>),
}
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Message {
    pub(crate) fields: BTreeMap<u32, Slot>,
    pub(crate) unknown: Vec<u8>, // complete records, in arrival order
}
impl Message {
    pub fn with(mut self, n: u32, v: Value) -> Self {
        self.fields.insert(n, Slot::One(v));
        self
    }
    pub fn many(mut self, n: u32, v: Vec<Value>) -> Self {
        self.fields.insert(n, Slot::Many(v));
        self
    }
    pub fn get(&self, n: u32) -> Option<&Value> {
        match self.fields.get(&n) {
            Some(Slot::One(v)) => Some(v),
            _ => None,
        }
    }
}
impl Schema {
    pub(crate) fn desc(&self, name: &str) -> &MessageDesc {
        &self.messages[name]
    }
    pub(crate) fn default_of(&self, k: &Kind) -> Value {
        use Kind::*;
        match k {
            Int32 | Int64 | Sint32 | Sint64 | Sfixed32 | Sfixed64 | Enum => Value::Int(0),
            Uint32 | Uint64 => Value::Uint(0),
            Bool => Value::Bool(false),
            Fixed32 | Float => Value::Bits32(0),
            Fixed64 | Double => Value::Bits64(0),
            Str => Value::Str(String::new()),
            Bytes => Value::Bytes(vec![]),
            Message(_) => Value::Msg(Default::default()),
        }
    }
    /// Payload only (no tag).
    fn put_value(&self, out: &mut Vec<u8>, kind: &Kind, v: &Value) {
        let mut delimited = |bytes: &[u8]| {
            put_varint(out, bytes.len() as u64);
            out.extend_from_slice(bytes);
        };
        match (kind, v) {
            (Kind::Str, Value::Str(s)) => delimited(s.as_bytes()),
            (Kind::Bytes, Value::Bytes(b)) => delimited(b),
            (Kind::Message(name), Value::Msg(m)) => delimited(&self.encode(name, m)),
            (Kind::Sint32 | Kind::Sint64, Value::Int(i)) => put_varint(out, zigzag(*i)),
            (Kind::Sfixed32, Value::Int(i)) => out.extend((*i as i32).to_le_bytes()),
            (Kind::Sfixed64, Value::Int(i)) => out.extend(i.to_le_bytes()),
            // negative int32 is SIGN EXTENDED to 64 bits: always ten bytes
            (Kind::Int32 | Kind::Int64 | Kind::Enum, Value::Int(i)) => put_varint(out, *i as u64),
            (Kind::Uint32 | Kind::Uint64, Value::Uint(u)) => put_varint(out, *u),
            (Kind::Bool, Value::Bool(b)) => put_varint(out, u64::from(*b)),
            (Kind::Fixed32 | Kind::Float, Value::Bits32(b)) => out.extend(b.to_le_bytes()),
            (Kind::Fixed64 | Kind::Double, Value::Bits64(b)) => out.extend(b.to_le_bytes()),
            (k, v) => panic!("value {v:?} does not fit kind {k:?}"),
        }
    }
    fn put_record(&self, out: &mut Vec<u8>, number: u32, kind: &Kind, v: &Value) {
        put_tag(out, number, kind.wire());
        self.put_value(out, kind, v);
    }
    pub fn encode(&self, name: &str, m: &Message) -> Vec<u8> {
        let mut out = vec![];
        for (&number, slot) in &m.fields {
            let field = &self.desc(name).fields[&number];
            match slot {
                Slot::One(v) => {
                    if !(field.label == Label::Implicit
                        && !matches!(field.kind, Kind::Message(_))
                        && *v == self.default_of(&field.kind))
                    {
                        self.put_record(&mut out, number, &field.kind, v);
                    }
                }
                Slot::Many(vs) if field.kind.packable() => {
                    if !vs.is_empty() {
                        let mut packed = vec![];
                        vs.iter()
                            .for_each(|v| self.put_value(&mut packed, &field.kind, v));
                        put_tag(&mut out, number, LEN);
                        put_varint(&mut out, packed.len() as u64);
                        out.extend(packed);
                    }
                }
                Slot::Many(vs) => vs
                    .iter()
                    .for_each(|v| self.put_record(&mut out, number, &field.kind, v)),
                Slot::Map(entries) => {
                    let Label::Map { key, value } = &field.label else {
                        panic!("not a map")
                    };
                    for (k, v) in entries {
                        let mut entry = vec![];
                        self.put_record(&mut entry, 1, key, k);
                        self.put_record(&mut entry, 2, value, v);
                        put_tag(&mut out, number, LEN);
                        put_varint(&mut out, entry.len() as u64);
                        out.extend(entry);
                    }
                }
            }
        }
        out.extend_from_slice(&m.unknown);
        out
    }
    fn get_value(&self, buf: &mut &[u8], kind: &Kind, depth: u32) -> Result<Value, WireError> {
        use Kind::*;
        Ok(match kind {
            // truncate to the declared width, exactly like a C cast
            Int32 | Enum => Value::Int(i64::from(get_varint(buf)? as i32)),
            Int64 => Value::Int(get_varint(buf)? as i64),
            Uint32 => Value::Uint(u64::from(get_varint(buf)? as u32)),
            Uint64 => Value::Uint(get_varint(buf)?),
            Sint32 => Value::Int(i64::from(
                unzigzag(u64::from(get_varint(buf)? as u32)) as i32
            )),
            Sint64 => Value::Int(unzigzag(get_varint(buf)?)),
            Bool => Value::Bool(get_varint(buf)? != 0),
            Fixed32 | Float => Value::Bits32(u32::from_le_bytes(take(buf, 4)?.try_into().unwrap())),
            Sfixed32 => Value::Int(i64::from(i32::from_le_bytes(
                take(buf, 4)?.try_into().unwrap(),
            ))),
            Fixed64 | Double => {
                Value::Bits64(u64::from_le_bytes(take(buf, 8)?.try_into().unwrap()))
            }
            Sfixed64 => Value::Int(i64::from_le_bytes(take(buf, 8)?.try_into().unwrap())),
            Str | Bytes | Message(_) => {
                let n = get_varint(buf)?;
                let bytes = take(buf, n)?;
                match kind {
                    Str => Value::Str(
                        String::from_utf8(bytes.to_vec()).map_err(|_| WireError::BadUtf8)?,
                    ),
                    Message(name) => {
                        let mut m = crate::Message::default();
                        self.decode_into(name, bytes, &mut m, depth + 1)?;
                        Value::Msg(m)
                    }
                    _ => Value::Bytes(bytes.to_vec()),
                }
            }
        })
    }
    /// Parsing INTO an existing message is exactly protobuf's merge.
    fn decode_into(
        &self,
        name: &str,
        mut buf: &[u8],
        m: &mut Message,
        depth: u32,
    ) -> Result<(), WireError> {
        if depth > MAX_DEPTH {
            return Err(WireError::TooDeep);
        }
        let desc = self.desc(name);
        while !buf.is_empty() {
            let record_start = buf;
            let (number, wire) = get_tag(&mut buf)?;
            let field = desc.fields.get(&number).filter(|f| match f.label {
                Label::Map { .. } => wire == LEN,
                Label::Repeated => wire == f.kind.wire() || (wire == LEN && f.kind.packable()),
                _ => wire == f.kind.wire(),
            });
            let Some(field) = field else {
                skip(&mut buf, number, wire, depth)?;
                m.unknown
                    .extend_from_slice(&record_start[..record_start.len() - buf.len()]);
                continue;
            };
            if let Some(group) = &field.oneof {
                // the last member wins: setting one clears the others
                m.fields
                    .retain(|n, _| *n == number || desc.fields[n].oneof.as_ref() != Some(group));
            }
            match &field.label {
                Label::Map { key, value } => {
                    let n = get_varint(&mut buf)?;
                    let mut entry = take(&mut buf, n)?;
                    let (mut k, mut v) = (self.default_of(key), self.default_of(value));
                    while !entry.is_empty() {
                        match get_tag(&mut entry)? {
                            (1, w) if w == key.wire() => {
                                k = self.get_value(&mut entry, key, depth + 1)?
                            }
                            (2, w) if w == value.wire() => {
                                v = self.get_value(&mut entry, value, depth + 1)?
                            }
                            (n, w) => skip(&mut entry, n, w, depth)?,
                        }
                    }
                    let Slot::Map(map) = m
                        .fields
                        .entry(number)
                        .or_insert_with(|| Slot::Map(BTreeMap::new()))
                    else {
                        unreachable!()
                    };
                    map.insert(k, v);
                }
                Label::Repeated => {
                    let packed = wire == LEN && field.kind.packable();
                    let mut values = vec![];
                    if packed {
                        let n = get_varint(&mut buf)?;
                        let mut run = take(&mut buf, n)?;
                        while !run.is_empty() {
                            values.push(self.get_value(&mut run, &field.kind, depth)?);
                        }
                    } else {
                        values.push(self.get_value(&mut buf, &field.kind, depth)?);
                    }
                    if !values.is_empty() {
                        let Slot::Many(list) =
                            m.fields.entry(number).or_insert_with(|| Slot::Many(vec![]))
                        else {
                            unreachable!()
                        };
                        list.extend(values);
                    }
                }
                _ => {
                    if let (Kind::Message(sub), Some(Slot::One(Value::Msg(existing)))) =
                        (&field.kind, m.fields.get_mut(&number))
                    {
                        let n = get_varint(&mut buf)?;
                        let bytes = take(&mut buf, n)?;
                        self.decode_into(sub, bytes, existing, depth + 1)?;
                    } else {
                        let v = self.get_value(&mut buf, &field.kind, depth)?;
                        // implicit presence: an explicit default on the wire still means "default", stored as absent
                        if field.label == Label::Implicit
                            && !matches!(field.kind, Kind::Message(_))
                            && v == self.default_of(&field.kind)
                        {
                            m.fields.remove(&number);
                        } else {
                            m.fields.insert(number, Slot::One(v));
                        }
                    }
                }
            }
        }
        Ok(())
    }
    pub fn decode(&self, name: &str, buf: &[u8]) -> Result<Message, WireError> {
        let mut m = Message::default();
        self.decode_into(name, buf, &mut m, 0)?;
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_proto;

    #[test]
    fn a_repeated_singular_scalar_means_last_one_wins() {
        let s = parse_proto("message M { int32 a = 1; }").unwrap();
        // field 1 = 5, then field 1 = 9
        assert_eq!(
            s.decode("M", &[0x08, 5, 0x08, 9]).unwrap().get(1),
            Some(&Value::Int(9))
        );
    }

    #[test]
    fn unknown_fields_are_kept_and_written_back() {
        let s = parse_proto("message M { int32 a = 1; }").unwrap();
        let bytes = [0x08, 1, 0x10, 42]; // field 2 is not in the schema
        let m = s.decode("M", &bytes).unwrap();
        assert_eq!(m.unknown, [0x10, 42]);
        assert_eq!(s.encode("M", &m), bytes);
    }

    #[test]
    fn an_implicit_presence_default_is_not_sent() {
        let s = parse_proto("message M { int32 a = 1; optional int32 b = 2; }").unwrap();
        let m = Message::default()
            .with(1, Value::Int(0))
            .with(2, Value::Int(0));
        assert_eq!(
            s.encode("M", &m),
            [0x10, 0],
            "only the optional zero is on the wire"
        );
    }
}
