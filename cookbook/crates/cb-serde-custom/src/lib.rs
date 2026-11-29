//! RECIPE 451 (encoding): serde beyond derive: hand-written impls, attributes, borrowing, seeds, and a custom data format
//! LEVEL: advanced
//! Use in: wire formats, config schemas, protocol codecs, zero-copy parsers.   Run: cargo run --release -p cb-serde-custom

//!
//! WHAT: five layers of serde control, each asserted: (1) hand-written `Serialize`/`Deserialize` with a `Visitor` for types
//! whose wire form differs from their fields (`"1h30m"`, `"#rrggbb"` or a 3-tuple, a flag set as a list of names);
//! (2) the attribute toolbox (`with`, `serialize_with`, `flatten`, `untagged`, `tag/content`, `deny_unknown_fields`,
//! `default`, `skip_serializing_if`, `rename_all`, `alias`) including the error messages each one produces;
//! (3) BORROWED deserialisation (`&str`, `Cow<str>` + `#[serde(borrow)]`) checked by pointer-range;
//! (4) `DeserializeSeed` for context-dependent parsing (string interning, shape validation);
//! (5) a COMPLETE custom data format: a `Serializer` and `Deserializer` for a compact self-describing binary format
//! (varint ints, length-prefixed strings, tagged enums) that works with derived impls on nested types.
//! WHY: serde separates the data MODEL (29 types) from the data FORMAT; once you implement either side by hand you see
//! the whole contract. HOW: the format is ~300 lines; the demos round-trip 2000 random values and fuzz malformed input.
//!
//! COMMON USES: human-friendly config values (durations, colours, sizes), versioned protocols with tagged enums,
//! zero-copy log/record parsing, interning repeated strings while decoding, internal RPC/storage codecs
//! (bincode, postcard, rmp-serde are exactly this shape), strict validation that reports the offending byte.
//!
//! Read: serde.rs: Custom serialization https://serde.rs/custom-serialization.html ; Deserializer lifetimes https://serde.rs/lifetimes.html
//! Read: Implementing a Serializer https://serde.rs/impl-serializer.html ; Implementing a Deserializer https://serde.rs/impl-deserializer.html
//! Read: Container/field attributes https://serde.rs/attributes.html ; Enum representations https://serde.rs/enum-representations.html

// Read the modules in the order the header lists the layers: impls (hand-written Serialize/Deserialize), attributes
// (the derive's toolbox), borrow_seed (borrowed input and DeserializeSeed), then format (a whole data format: the
// tags and errors, the serializer, the deserializer). The values the checks generate are in corpus/.
mod attributes; // with, serialize_with, flatten, tagging, deny_unknown_fields, default, alias
mod borrow_seed; // zero-copy &str and Cow fields, interning and schema checks with a seed
mod format; // "tiny": a compact self-describing binary format, both directions
mod impls; // HumanDuration, Color and Perms: a wire form that differs from the fields

mod corpus; // the seeded generator and the nested Item the format checks round-trip

pub mod checks;
