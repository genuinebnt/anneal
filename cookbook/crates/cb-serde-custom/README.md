# cb-serde-custom

Serde beyond `#[derive]`, in five layers. Each one gives you more control than the last, and each one is checked.

1. Hand-written `Serialize` and `Deserialize`, for types whose wire form is not their fields: a duration written as
   `"1h30m"`, a colour as `"#rrggbb"`, a set of flags as a list of names.
2. The attribute toolbox of the derive, and the error message each attribute produces.
3. Borrowed fields: a `&str` or `Cow<str>` that points into the input instead of copying it.
4. `DeserializeSeed`: a parse that carries state, such as a string pool or a schema known only at runtime.
5. A whole data format, "tiny": a `Serializer` and a `Deserializer` for a compact binary encoding that works with any
   derived type. Then a fuzzer throws malformed bytes at it.

This was once a single 1,490-line example file. It is now a crate with one module per layer, so you can read them one
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the five
layers, where each is used, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-serde-custom   # every check, one line of report per layer
cargo test --release -p cb-serde-custom  # the same checks, one test each, plus unit tests
```

## Reading order

Read the layers in order. Layer 5 uses the types of layer 1, so the hand-written impls are tested in a binary format
too.

| File | Layer |
|---|---|
| `src/impls.rs` | 1. `HumanDuration`, `Color` and `Perms` with their own `Serialize`, `Deserialize` and `Visitor`. |
| `src/attributes.rs` | 2. `with`, `serialize_with`, `default`, `alias`, `flatten`, `deny_unknown_fields` and four enum tagging styles. |
| `src/borrow_seed.rs` | 3 and 4. Borrowed fields, an interning seed, and a seed that checks a column count. |
| `src/format/mod.rs` | 5. The wire tags of "tiny" and its error type, where every error knows its byte offset. |
| `src/format/serializer.rs` | 5. `to_bytes`: tags, varints, length prefixes, and one helper for every compound type. |
| `src/format/deserializer.rs` | 5. `from_bytes`: one `any` method driven by the tag byte, with guards for hostile input. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks, in the order the binary runs them. |
| `src/corpus/mod.rs` | The seeded generator and a nested `Item` that touches every part of the serde data model. |
| `src/checks/impls.rs` | Layer 1: 2000 random round trips, the wire forms, the error messages. |
| `src/checks/attributes.rs` | Layer 2: each attribute does what it says, and each failure says why. |
| `src/checks/borrow_seed.rs` | Layers 3 and 4: pointer-range checks, interning, the schema error. |
| `src/checks/format.rs` | Layer 5a: exact bytes, then 2000 random items through "tiny" and JSON. |
| `src/checks/fuzz.rs` | Layer 5b: truncations, byte flips, noise and targeted attacks never panic. |
| `tests/checks.rs` | One test for each check. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain: `attributes` uses the types of `impls`, and `format` uses neither. Only the corpus and the
checks need everything.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and
the tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check seeds
its own generator, so the tests can run in any order.

## What is public

Every layer is `pub(crate)`: visible to the other layers and the checks, not to the outside world. The public API is
`checks`, one function per check.

The tuple structs of layer 1 (`HumanDuration(u64)`, `Color(u8, u8, u8)`, `Perms(u8)`) open their fields to the crate.
The value is the whole point of each type, and the checks build hundreds of them by hand.
