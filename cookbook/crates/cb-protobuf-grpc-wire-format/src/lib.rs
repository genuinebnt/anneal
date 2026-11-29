//! RECIPE 914 (networking): Protocol Buffers wire format by hand (schema parser, reflective codec, compatibility rules) and the gRPC framing layer
//! LEVEL: advanced
//! Use in: debugging "why did this field come back as 0", reviewing .proto changes, writing codecs or proxies, understanding gRPC streaming.   Run: cargo run --release -p cb-protobuf-grpc-wire-format
//! COMMON USES: gRPC services, Kafka payloads with a schema registry, on-disk records; `prost` and `protobuf` generate typed code for what this file does reflectively.
//!
//! WIRE FORMAT: a message is a flat sequence of (tag, payload). tag = varint(field_number << 3 | wire_type). Wire types: 0 VARINT,
//! 1 I64, 2 LEN, 3/4 SGROUP/EGROUP (deprecated, still skippable), 5 I32. NAMES AND DECLARED TYPES ARE NOT ON THE WIRE, only numbers
//! and these five shapes. Every compatibility rule follows from that:
//!   - rename or reorder declarations: bytes identical. Change a NUMBER: a different field.
//!   - int32/int64/uint32/uint64/bool share the VARINT encoding: interchangeable, but values are TRUNCATED to the reader's width.
//!   - sint32/sint64 use ZigZag: NOT compatible with int32 (same shape, different meaning: silently wrong numbers).
//!   - a different wire type for a known number is treated like an unknown field: the reader sees the default.
//!   - reusing a deleted number is silent corruption; declare it `reserved`.
//! PARSING RULES a codec must honour: any field order; unknown fields are KEPT and re-emitted (an old proxy must not strip new
//! data); a repeated singular scalar means LAST ONE WINS; repeated singular message occurrences MERGE; packed and expanded
//! repeated encodings must both be accepted; in a oneof the last member wins; hence parse(a ++ b) == merge(parse(a), parse(b)).
//! PRESENCE: a proto3 scalar without `optional` has IMPLICIT presence: the default (0, "", false) is not sent, so "unset" and "zero"
//! are indistinguishable. `optional`, oneof members and message fields have EXPLICIT presence.
//! DECODER SAFETY: lengths are checked against the remaining input before allocating; nesting depth is capped.
//! gRPC: each message is [compressed flag: 1 byte][length: 4 bytes big endian][bytes]. These are carried in HTTP/2 DATA frames whose
//! boundaries are UNRELATED to message boundaries. The status travels in TRAILERS (`grpc-status`, percent-encoded `grpc-message`),
//! the deadline in `grpc-timeout`. HTTP/2 itself is abstracted here: frames are enum values on in-memory queues, with ONE per-stream
//! flow-control window (no HPACK, no connection window, no TLS).
//! SIMPLIFICATIONS: proto3 subset (no imports, packages, services, field options or well-known types); enums decode as open int32.
//! The hex vectors marked DOCS were copied from the official encoding guide (first link).
//! Read: https://protobuf.dev/programming-guides/encoding/ and https://protobuf.dev/programming-guides/proto3/#updating
//! Read: https://github.com/grpc/grpc/blob/master/doc/PROTOCOL-HTTP2.md and https://httpwg.org/specs/rfc9113.html#FlowControl
//!
//! TRY NEXT:
//!   - [S] In `Schema::decode_into` make a repeated singular message REPLACE instead of merge. Which test fails first?
//!   - [S] Stop re-emitting unknown fields in `encode`. Predict which compatibility test breaks and what the user-visible bug would be.
//!   - [M] Add `json_name`-style printing (proto3 JSON mapping: int64 as string, bytes as base64) and round-trip it.
//!   - [M] Add a connection-level flow-control window shared by two streams and show how one stalled reader can starve the other if the connection window is not replenished.
//!   - [A] PROJECT: generate Rust structs from the parsed schema and check byte-for-byte equality against this reflective codec on 10000 random messages (and against `prost` if you add it).
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

// Read the modules in the order bytes meet them: wire (varints, tags, skipping), schema and parser (what a `.proto`
// file says), codec (bytes <-> messages, driven by the schema), then grpc (length-prefixed framing) and streaming (a
// call over a flow-controlled HTTP/2 stream). The checks follow the five numbered sections of the report.
mod codec; // the reflective codec: encode and decode any message of a schema
mod grpc; // gRPC framing, grpc-timeout and grpc-message
mod parser; // the .proto subset parser
mod schema; // messages, fields, kinds and labels
mod streaming; // a gRPC call over one flow-controlled HTTP/2 stream
mod wire; // varints, ZigZag, tags, wire types, skip

pub mod checks;

pub use codec::{Message, Slot, Value};
pub use grpc::{Code, Deframer, encode_timeout, frame_message, parse_timeout};
pub use parser::parse_proto;
pub use schema::Schema;
pub use wire::{WireError, get_varint, put_varint, unzigzag, zigzag};

/// A small seeded generator (SplitMix64), so every random check and every simulated network delay is reproducible.
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
