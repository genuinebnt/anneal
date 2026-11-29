//! Check 1: the official encoding examples (marked DOCS, copied from the encoding guide) match byte for byte, and
//! malformed input fails with the right error.

use crate::Rng;
use crate::codec::{Message, Value};
use crate::parser::parse_proto;
use crate::wire::{WireError, get_varint, put_varint, unzigzag, zigzag};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
const DOC_PROTO: &str = r#"
syntax = "proto3";
message Test1 { int32 a = 1; }
message Test2 { string b = 2; }
message Test3 { Test1 c = 3; }
message Test4 { string d = 4; repeated int32 e = 5; }
message Test6 { map<string, int32> g = 7; }
"#;
pub fn official_vectors() -> String {
    let s = parse_proto(DOC_PROTO).unwrap();
    let check = |name: &str, m: Message, bytes: &str| {
        assert_eq!(s.encode(name, &m), hex(bytes), "DOCS {name}");
        assert_eq!(
            s.decode(name, &hex(bytes)).unwrap(),
            m,
            "DOCS {name} decode"
        );
    };
    check(
        "Test1",
        Message::default().with(1, Value::Int(150)),
        "08 96 01",
    );
    check(
        "Test2",
        Message::default().with(2, Value::Str("testing".into())),
        "12 07 74 65 73 74 69 6e 67",
    );
    check(
        "Test3",
        Message::default().with(3, Value::Msg(Message::default().with(1, Value::Int(150)))),
        "1a 03 08 96 01",
    );
    let test4 = Message::default()
        .with(4, Value::Str("hello".into()))
        .many(5, [1, 2, 3].map(Value::Int).to_vec());
    check("Test4", test4.clone(), "220568656c6c6f2a03010203");
    // DOCS: expanded records interleaved with another field, and a packed field split in two, must parse the same
    assert_eq!(
        s.decode("Test4", &hex("2801 2802 220568656c6c6f 2803"))
            .unwrap(),
        test4
    );
    assert_eq!(
        s.decode("Test4", &hex("2a020102 220568656c6c6f 2a0103"))
            .unwrap(),
        test4
    );
    let mut v = vec![];
    put_varint(&mut v, 150);
    assert_eq!(v, hex("9601"));
    v.clear();
    put_varint(&mut v, -2i64 as u64);
    assert_eq!(
        v,
        hex("fe ff ff ff ff ff ff ff ff 01"),
        "DOCS: int -2 takes ten bytes"
    );
    for (signed, encoded) in [
        (0i64, 0u64),
        (-1, 1),
        (1, 2),
        (-2, 3),
        (0x7fff_ffff, 0xffff_fffe),
        (-0x8000_0000, 0xffff_ffff),
    ] {
        assert_eq!(
            (zigzag(signed), unzigzag(encoded)),
            (encoded, signed),
            "DOCS zigzag table"
        );
    }
    // varint edges and malformed input
    let mut r = Rng(1);
    for i in 0..20_000 {
        let x = if i < 64 {
            1u64 << i
        } else {
            r.next() >> r.below(64)
        };
        let mut b = vec![];
        put_varint(&mut b, x);
        assert_eq!(b.len() as u32, (64 - x.max(1).leading_zeros()).div_ceil(7));
        let mut cursor = &b[..];
        assert_eq!(get_varint(&mut cursor), Ok(x));
        assert_eq!(
            get_varint(&mut &b[..b.len() - 1]),
            Err(WireError::Truncated)
        );
        assert_eq!(unzigzag(zigzag(x as i64)), x as i64);
    }
    assert_eq!(
        get_varint(&mut &hex("ffffffffffffffffff02")[..]),
        Err(WireError::VarintOverflow)
    );
    assert_eq!(
        get_varint(&mut &hex("8080808080808080808001")[..]),
        Err(WireError::VarintOverflow)
    );
    assert_eq!(
        s.decode("Test1", &hex("0001")),
        Err(WireError::BadFieldNumber)
    );
    assert_eq!(s.decode("Test1", &hex("0e")), Err(WireError::BadWireType));
    assert_eq!(
        s.decode("Test2", &hex("12ffffffff0f")),
        Err(WireError::Truncated),
        "a 4 GB length is refused before allocating"
    );
    assert_eq!(s.decode("Test2", &hex("1201ff")), Err(WireError::BadUtf8));
    // unknown group (field 8 holding a varint) is skipped and preserved; mismatched end is an error
    let group = hex("43 0802 44");
    assert_eq!(s.decode("Test1", &group).unwrap().unknown, group);
    assert_eq!(
        s.decode("Test1", &hex("43 3c")),
        Err(WireError::UnbalancedGroup)
    );
    assert_eq!(s.decode("Test1", &[0x43; 5000]), Err(WireError::TooDeep));
    "  official examples (150, \"testing\", submessage, packed, zigzag table, -2) match byte for byte"
        .to_string()
}
