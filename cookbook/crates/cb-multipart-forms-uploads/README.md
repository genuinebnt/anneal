# cb-multipart-forms-uploads

Form posts and file uploads, parsed from scratch. An axum server reads `application/x-www-form-urlencoded` with a
strict decoder, and `multipart/form-data` with a streaming parser that never holds more than about one network chunk.
Uploads go straight to disk, under a name the server picks, with a size limit. The server does not believe the
client's filename or its Content-Type. A reqwest client builds the multipart bytes by hand, so you can see them.

This was once a single 1,250-line example file. It is now a crate with one module for each part, so you can read one
part at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what is
parsed, how memory stays bounded, and what is refused.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-multipart-forms-uploads   # run the eight sections and print the wire transcripts
cargo test --release -p cb-multipart-forms-uploads  # the same sections as tests, plus unit tests
```

The report is the same on every run. One line depends on how the bytes arrive: the largest network chunk of the
6 MB upload, and so how much the parser buffered. On loopback that is one 64 KiB chunk each time.

## Reading order

Read the modules in the order a request body meets them. Each file uses only the files above it.

| File | Part |
|---|---|
| `src/urlencoded.rs` | Strict percent-decoding, `+` as a space, repeated keys in order. |
| `src/multipart.rs` | The boundary, the part headers, and the streaming state machine. |
| `src/safety.rs` | Untrusted filenames, magic-byte sniffing, the allowed types, FNV-1a. |
| `src/server.rs` | The routes: two form parsers and the upload handler that streams to disk. |
| `src/transcript.rs` | A loopback server, and a `curl -v` style printer. |
| `src/client.rs` | Multipart bytes built by hand, a printer that shows CR LF, a helper that posts them. |

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/world.rs` | The server, its own upload folder and the client. |
| `src/checks/forms.rs` | 1: urlencoded, against axum's `Form`, malformed bodies and the body limit. |
| `src/checks/parsing.rs` | 2: a multipart upload byte by byte. 3: the same events for every chunk size. |
| `src/checks/streaming.rs` | 4: 6 MB with bounded memory. 5: 413, and no partial file left. |
| `src/checks/hostile.rs` | 6 to 8: hostile filenames, sniffing against the declared type, malformed multipart. |
| `tests/checks.rs` | The sections as tests, each on its own server and folder. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the crate and read its transcript. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there.

The binary runs every section against one server, as the single file did. A test starts its own server with its own
upload folder, so the folder checks of one section never see another section's files.

`./study.sh multipart_forms_uploads --blank` empties the bodies of the parsers, the safety checks and the server,
and keeps the checks, `client.rs` and `transcript.rs`, which the checks need to send requests.

## What is public

Only `checks`, with `World`, for the binary and the tests. The parsers and the handlers are `pub(crate)`. In a real
service use axum's `Multipart` (the `multer` crate), which this example rebuilds to show how it works.

## Dependencies

axum serves, futures-util reads the body as a stream, reqwest (with `stream`) sends the 6 MB body in chunks,
serde_json builds the answers, and tokio runs it all and writes the files. The versions match the cookbook workspace,
with the features trimmed to what this crate uses.
