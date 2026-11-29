# cb-protobuf-grpc-wire-format

Protocol Buffers by hand, and the gRPC layer on top. A parser for a subset of `.proto`, a codec that reads and writes
any message from the parsed schema, the compatibility rules that follow from the wire format, and gRPC framing and
streaming over a small model of HTTP/2.

This was once a single 1,700-line example file. It is now a crate with one module per layer, so you can read one layer
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: the wire
format, the parsing rules, presence, and what to try next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-protobuf-grpc-wire-format   # run the five groups of checks and print one line each
cargo test --release -p cb-protobuf-grpc-wire-format  # the same checks, one test each, plus unit tests
```

## Reading order

Read the modules in the order bytes meet them.

| File | What it holds |
|---|---|
| `src/wire.rs` | Varints, ZigZag, tags, the five wire types, and `skip` for fields the reader does not know. |
| `src/schema.rs` | What a `.proto` file says: messages, fields, kinds, labels and reserved numbers. |
| `src/parser.rs` | The `.proto` subset parser: a tokenizer, then recursive descent. |
| `src/codec.rs` | The reflective codec: bytes to a `Message` and back, driven by the schema. |
| `src/grpc.rs` | gRPC framing (a 5-byte prefix per message), the `Deframer`, `grpc-timeout` and `grpc-message`. |
| `src/streaming.rs` | A gRPC call over one HTTP/2 stream with a flow-control window, in all four call modes. |

The checks follow the five numbered sections of the report.

| File | What it holds |
|---|---|
| `src/checks/official.rs` | 1. The examples from the official encoding guide, byte for byte, and malformed input. |
| `src/checks/random.rs` | 2. Random messages, the merge law, and fuzzing the decoder. |
| `src/checks/compat.rs` | 3. Schema evolution: what is safe, what is silently wrong, what the parser refuses. |
| `src/checks/grpc.rs` | 4. Framing under random chunkings, and 5. streaming, backpressure, deadlines and cancel. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

The modules form a chain. `schema` uses `wire`, `parser` builds a `Schema`, and `codec` uses both. On the gRPC side,
`streaming` uses `grpc`. The two halves never meet: gRPC carries bytes and does not care what is inside them.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check returns the
line the report prints, so a test can look at the numbers too.

## What is public

Most of the crate is `pub(crate)`. The public API is what a user of a protobuf library would touch:

- `parse_proto` and `Schema` (with `encode` and `decode`).
- `Message`, `Value` and `Slot`, the decoded form of any message.
- `WireError`, and the varint and ZigZag helpers.
- `frame_message`, `Deframer`, `Code` and the `grpc-timeout` helpers.
- `checks`: what the binary and the tests run.

The HTTP/2 model in `streaming.rs` stays private. It is a test bench for flow control, not an API.
