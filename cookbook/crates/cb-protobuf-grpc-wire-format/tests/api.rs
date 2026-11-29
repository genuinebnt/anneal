//! The public API, used the way a reader would: parse a schema, encode a message, read it back, frame it for gRPC.

use protobuf_grpc_wire_format::{Deframer, Message, Value, WireError, frame_message, parse_proto};

const PROTO: &str = "message Point { int32 x = 1; sint32 y = 2; string label = 3; }";

#[test]
fn a_message_round_trips_through_the_schema() {
    let s = parse_proto(PROTO).unwrap();
    let p = Message::default()
        .with(1, Value::Int(150))
        .with(2, Value::Int(-1))
        .with(3, Value::Str("a".into()));
    let bytes = s.encode("Point", &p);
    // 150 is the encoding guide's first example: 08 96 01. sint32 -1 is ZigZag 1. Then a 1-byte string.
    assert_eq!(bytes, [0x08, 0x96, 0x01, 0x10, 0x01, 0x1a, 0x01, b'a']);
    assert_eq!(s.decode("Point", &bytes), Ok(p));
}

#[test]
fn bad_bytes_are_errors_not_panics() {
    let s = parse_proto(PROTO).unwrap();
    assert_eq!(s.decode("Point", &[0x08]), Err(WireError::Truncated));
    assert_eq!(
        s.decode("Point", &[0x1a, 0x05, b'a']),
        Err(WireError::Truncated)
    );
}

#[test]
fn a_framed_message_comes_back_from_the_deframer() {
    let s = parse_proto(PROTO).unwrap();
    let bytes = s.encode("Point", &Message::default().with(1, Value::Int(3)));
    let framed = frame_message(&bytes);
    let mut d = Deframer::default();
    let (a, b) = framed.split_at(3);
    assert!(
        d.push(a).unwrap().is_empty(),
        "the 5-byte prefix is not complete yet"
    );
    let got = d.push(b).unwrap();
    assert_eq!(
        s.decode("Point", &got[0]).unwrap().get(1),
        Some(&Value::Int(3))
    );
}
