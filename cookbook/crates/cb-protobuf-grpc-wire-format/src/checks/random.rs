//! Check 2: random messages round-trip, the merge law parse(a ++ b) == merge(parse(a), parse(b)) holds, and random or
//! mutated bytes never panic the decoder.

use std::collections::HashSet;

use crate::Rng;
use crate::codec::{Message, Slot, Value};
use crate::parser::parse_proto;
use crate::schema::{Field, Kind, Label, Schema};
use crate::wire::{LEN, MAX_FIELD, WireError, put_tag, put_varint};

const FULL_PROTO: &str = r#"
syntax = "proto3";
/* every kind this codec supports */
enum Color { NONE = 0; RED = 1; }
message Leaf { sint64 id = 1; string tag = 2; }
message All {
  int32 a = 1; int64 b = 2; uint32 c = 3; uint64 d = 4; sint32 e = 5; sint64 f = 6; bool g = 7;
  fixed32 h = 8; sfixed32 i = 9; float j = 10; fixed64 k = 11; sfixed64 l = 12; double m = 13;
  string n = 14; bytes o = 15; Leaf p = 16; Color q = 17;
  optional int32 maybe = 18;
  repeated sint32 rs = 19; repeated string rn = 20; repeated Leaf rm = 21; repeated double rd = 22;
  map<string, int64> by_name = 23; map<uint32, Leaf> by_id = 24;
  oneof choice { int32 as_int = 25; string as_text = 26; Leaf as_leaf = 27; }
  All child = 536870911; // the largest legal field number
}
"#;
fn random_value(s: &Schema, k: &Kind, r: &mut Rng, depth: u32) -> Value {
    use Kind::*;
    let raw = match r.below(5) {
        0 => 0,
        1 => u64::MAX,
        2 => 1u64 << r.below(64),
        _ => r.next() >> r.below(64),
    };
    match k {
        Int32 | Sint32 | Sfixed32 | Enum => Value::Int(i64::from(raw as i32)),
        Int64 | Sint64 | Sfixed64 => Value::Int(raw as i64),
        Uint32 => Value::Uint(u64::from(raw as u32)),
        Uint64 => Value::Uint(raw),
        Bool => Value::Bool(raw & 1 == 1),
        Fixed32 | Float => Value::Bits32(raw as u32),
        Fixed64 | Double => Value::Bits64(raw),
        Str => Value::Str(
            (0..r.below(6))
                .map(|_| ['a', 'é', '€', '"', '\0', '𝄞'][r.below(6) as usize])
                .collect(),
        ),
        Bytes => Value::Bytes((0..r.below(6)).map(|_| r.next() as u8).collect()),
        Message(name) => Value::Msg(random_message(s, name, r, depth + 1)),
    }
}
/// A random message in CANONICAL form (what the decoder produces): no implicit defaults, no empty lists or maps.
fn random_message(s: &Schema, name: &str, r: &mut Rng, depth: u32) -> Message {
    let mut m = Message::default();
    let mut used_oneof = HashSet::new();
    let mut order: Vec<(&u32, &Field)> = s.desc(name).fields.iter().collect();
    let shift = r.below(order.len() as u64) as usize;
    order.rotate_left(shift);
    for (&n, f) in order {
        if r.below(3) != 0 || (depth >= 3 && matches!(f.kind, Kind::Message(_))) {
            continue;
        }
        if f.oneof
            .as_ref()
            .is_some_and(|g| !used_oneof.insert(g.clone()))
        {
            continue;
        }
        let slot = match &f.label {
            Label::Repeated => Slot::Many(
                (0..1 + r.below(4))
                    .map(|_| random_value(s, &f.kind, r, depth))
                    .collect(),
            ),
            Label::Map { key, value } => {
                if depth >= 3 {
                    continue;
                }
                Slot::Map(
                    (0..1 + r.below(3))
                        .map(|_| {
                            (
                                random_value(s, key, r, depth),
                                random_value(s, value, r, depth),
                            )
                        })
                        .collect(),
                )
            }
            label => {
                let v = random_value(s, &f.kind, r, depth);
                if *label == Label::Implicit
                    && !matches!(f.kind, Kind::Message(_))
                    && v == s.default_of(&f.kind)
                {
                    continue;
                }
                Slot::One(v)
            }
        };
        m.fields.insert(n, slot);
    }
    m
}
/// The documented MergeFrom, written independently of the wire decoder, as an oracle.
pub(crate) fn merge(s: &Schema, name: &str, into: &mut Message, from: &Message) {
    let desc = s.desc(name);
    for (&n, slot) in &from.fields {
        let f = &desc.fields[&n];
        if let Some(group) = &f.oneof {
            into.fields
                .retain(|k, _| *k == n || desc.fields[k].oneof.as_ref() != Some(group));
        }
        match (into.fields.get_mut(&n), slot) {
            (Some(Slot::Many(a)), Slot::Many(b)) => a.extend(b.iter().cloned()),
            (Some(Slot::Map(a)), Slot::Map(b)) => a.extend(b.clone()), // a repeated key replaces the whole value
            (Some(Slot::One(Value::Msg(a))), Slot::One(Value::Msg(b))) => {
                let Kind::Message(sub) = &f.kind else {
                    unreachable!()
                };
                merge(s, sub, a, b);
            }
            _ => drop(into.fields.insert(n, slot.clone())),
        }
    }
    into.unknown.extend_from_slice(&from.unknown);
}
pub fn random_and_fuzz() -> String {
    let s = parse_proto(FULL_PROTO).unwrap();
    let mut r = Rng(2);
    let mut corpus = vec![];
    let mut total = 0;
    for _ in 0..3000 {
        let m = random_message(&s, "All", &mut r, 0);
        let bytes = s.encode("All", &m);
        assert_eq!(s.decode("All", &bytes).unwrap(), m);
        total += bytes.len();
        corpus.push((m, bytes));
    }
    for pair in corpus.windows(2) {
        let concatenated = [pair[0].1.clone(), pair[1].1.clone()].concat();
        let mut want = pair[0].0.clone();
        merge(&s, "All", &mut want, &pair[1].0);
        assert_eq!(
            s.decode("All", &concatenated).unwrap(),
            want,
            "parse(a ++ b) == merge(parse(a), parse(b))"
        );
    }
    // fuzz: any bytes may be rejected, none may panic; whatever is accepted must be stable under re-encoding
    let (mut accepted, mut rejected) = (0, 0);
    for i in 0..60_000 {
        let input: Vec<u8> = if i % 3 == 0 {
            (0..r.below(80)).map(|_| r.next() as u8).collect()
        } else {
            let mut b = corpus[r.below(3000) as usize].1.clone();
            for _ in 0..1 + r.below(4) {
                if b.is_empty() {
                    break;
                }
                let at = r.below(b.len() as u64) as usize;
                match r.below(4) {
                    0 => b[at] ^= 1 << r.below(8),
                    1 => b.truncate(at),
                    2 => b.insert(at, r.next() as u8),
                    _ => drop(b.remove(at)),
                }
            }
            b
        };
        match s.decode("All", &input) {
            Ok(m) => {
                accepted += 1;
                // not necessarily the same bytes (order and defaults are normalised), but a fixed point after one pass
                let once = s.encode("All", &m);
                let again = s.decode("All", &once).expect("our own output must parse");
                assert_eq!(s.encode("All", &again), once);
            }
            Err(_) => rejected += 1,
        }
    }
    assert!(accepted > 1000 && rejected > 1000);
    // a hand-made deeply nested message is refused instead of overflowing the stack
    let mut deep = vec![];
    for _ in 0..300 {
        let mut outer = vec![];
        put_tag(&mut outer, MAX_FIELD as u32, LEN);
        put_varint(&mut outer, deep.len() as u64);
        outer.extend(&deep);
        deep = outer;
    }
    assert_eq!(s.decode("All", &deep), Err(WireError::TooDeep));
    format!(
        "  3000 random messages ({total} bytes) round-tripped; merge law held on 2999 pairs; fuzz: {accepted} accepted, {rejected} rejected, 0 panics"
    )
}
