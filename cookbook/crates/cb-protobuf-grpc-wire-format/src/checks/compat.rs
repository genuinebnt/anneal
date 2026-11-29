//! Check 3: schema evolution. Two versions of a schema read each other's bytes, and the results follow the
//! compatibility rules in the header: what is safe, what is silently wrong, and what the parser refuses.

use crate::codec::{Message, Slot, Value};
use crate::parser::parse_proto;

pub fn compatibility() -> String {
    let v1 =
        parse_proto("message User { int32 id = 1; string name = 2; int64 score = 3; }").unwrap();
    let v2 = parse_proto("message User { string display_name = 2; int64 score = 3; int32 id = 1; repeated string mail = 4; optional bool admin = 5; }").unwrap();
    let new = Message::default()
        .with(1, Value::Int(7))
        .with(2, Value::Str("ada".into()))
        .with(3, Value::Int(5_000_000_000))
        .many(4, vec![Value::Str("a@x".into()), Value::Str("b@x".into())])
        .with(5, Value::Bool(false));
    let wire = v2.encode("User", &new);
    // old reader, new data: renamed and reordered fields are invisible; new fields become unknown and SURVIVE a rewrite
    let mut old_view = v1.decode("User", &wire).unwrap();
    assert_eq!(old_view.get(2), Some(&Value::Str("ada".into())));
    assert!(!old_view.unknown.is_empty());
    old_view
        .fields
        .insert(2, Slot::One(Value::Str("ada l.".into()))); // an old service edits the record
    let back = v2.decode("User", &v1.encode("User", &old_view)).unwrap();
    assert_eq!(
        back,
        new.clone().with(2, Value::Str("ada l.".into())),
        "an old intermediary loses nothing"
    );
    assert_eq!(
        back.get(5),
        Some(&Value::Bool(false)),
        "explicit presence: false was SENT and is distinguishable from unset"
    );
    // new reader, old data: missing fields are simply absent
    let from_old = v2
        .decode(
            "User",
            &v1.encode("User", &Message::default().with(1, Value::Int(1))),
        )
        .unwrap();
    assert_eq!((from_old.fields.len(), from_old.get(5)), (1, None));
    assert!(
        v1.encode("User", &Message::default().with(1, Value::Int(0)))
            .is_empty(),
        "implicit presence: zero is not sent"
    );

    // type changes: write with one declaration, read with another
    let one = |ty: &str| parse_proto(&format!("message M {{ {ty} x = 1; }}")).unwrap();
    let reread = |from: &str, v: Value, to: &str| {
        let bytes = one(from).encode("M", &Message::default().with(1, v));
        one(to).decode("M", &bytes).unwrap()
    };
    let read = |from: &str, v: Value, to: &str| reread(from, v, to).get(1).cloned();
    assert_eq!(read("int32", Value::Int(-5), "int64"), Some(Value::Int(-5)));
    assert_eq!(
        read("int64", Value::Int((1 << 32) + 7), "int32"),
        Some(Value::Int(7)),
        "compatible but TRUNCATED"
    );
    assert_eq!(
        read("int32", Value::Int(-1), "uint32"),
        Some(Value::Uint(u64::from(u32::MAX)))
    );
    assert_eq!(
        read("uint32", Value::Uint(2), "bool"),
        Some(Value::Bool(true))
    );
    assert_eq!(
        read("sint32", Value::Int(-1), "int32"),
        Some(Value::Int(1)),
        "INCOMPATIBLE: parses fine, wrong number"
    );
    assert_eq!(
        read("int32", Value::Int(150), "sint32"),
        Some(Value::Int(75))
    );
    assert_eq!(
        read("string", Value::Str("é".into()), "bytes"),
        Some(Value::Bytes("é".as_bytes().to_vec()))
    );
    assert_eq!(
        read("fixed32", Value::Bits32(7), "sfixed32"),
        Some(Value::Int(7))
    );
    let mismatch = reread("fixed32", Value::Bits32(7), "int32");
    assert!(
        mismatch.get(1).is_none() && !mismatch.unknown.is_empty(),
        "a wire type change reads as the default"
    );
    // singular -> repeated is readable both ways for strings; for a repeated scalar read as singular, expanded: last wins
    let rep = one("repeated string");
    let two = rep.encode(
        "M",
        &Message::default().many(1, vec![Value::Str("a".into()), Value::Str("b".into())]),
    );
    assert_eq!(
        one("string").decode("M", &two).unwrap().get(1),
        Some(&Value::Str("b".into()))
    );
    let packed = one("repeated int32").encode(
        "M",
        &Message::default().many(1, vec![Value::Int(1), Value::Int(2)]),
    );
    assert!(
        one("int32").decode("M", &packed).unwrap().get(1).is_none(),
        "PACKED data does not fit a singular int field"
    );

    for (bad, why) in [
        (
            "message M { reserved 2, 9 to 11; int32 x = 10; }",
            "reserved",
        ),
        ("message M { reserved \"old\"; int32 old = 1; }", "reserved"),
        (
            "message M { int32 a = 1; int32 b = 1; }",
            "duplicate field number",
        ),
        ("message M { int32 a = 0; }", "illegal field number"),
        ("message M { int32 a = 19500; }", "illegal field number"),
        ("message M { map<double, int32> m = 1; }", "illegal map key"),
        ("message M { Missing a = 1; }", "unknown type"),
        ("enum E { A = 1; }", "first proto3 enum"),
        ("message M { int32 a = 1 }", "expected"),
        ("message M { /* ", "unterminated"),
    ] {
        let err = parse_proto(bad).unwrap_err();
        assert!(err.contains(why), "{bad}: {err}");
    }
    "  compatibility: rename/reorder/add safe, unknown fields survive; int32->sint32 silently wrong; reserved numbers enforced"
        .to_string()
}
