# Encoding and Compression

serde, base64/hex/UTF-8, varints, LZ77/Huffman, bitmaps.

Run any recipe from the `cookbook/` directory: `cargo run --release --example <name>` (the name is the file name without `.rs`). Each file starts with a header: what it shows, `LEVEL`, `COMMON USES` and `Read:` links.

5 examples. A link to a folder is an example split into a crate under `crates/`: run it with `cargo run --release -p <crate>` and check it with `cargo test -p <crate>`.

| Example | What it shows | Level | Common uses | Crates |
|---|---|---|---|---|
| [`serde_defaults`](serde_defaults.rs) | typed JSON parsing with defaults and strict rejection | simple | config/API payload parsing (serde is the default for JSON/TOML/YAML in nearly every Rust service); strict schemas reject typos early. | serde, serde-json |
| [`compression_lz77_huffman`](compression_lz77_huffman.rs) | a mini DEFLATE: LZ77 hash-chain matcher + canonical Huffman + CRC32 framing | advanced | gzip/zlib/PNG-style DEFLATE streams, HTTP Content-Encoding, backup/archive tools, columnar | std only |
| [`encodings_codecs`](encodings_codecs.rs) | from-scratch codecs: hex, base64/32, percent-encoding, UTF-8/16, varints, checksums | intermediate | base64 in JWTs, data: URLs, MIME and PEM; base32 in TOTP secrets and some content ids; | std only |
| [`serde_custom`](../../crates/cb-serde-custom/) | serde beyond derive: hand-written impls, attributes, borrowing, seeds, and a custom data format | advanced | human-friendly config values (durations, colours, sizes), versioned protocols with tagged enums, | std only |
| [`timeseries_gorilla`](../../crates/cb-timeseries-gorilla/) | Gorilla time-series compression: delta-of-delta timestamps, XOR floats, Chimp/Chimp128, an Elf-style eraser, simple8b integers, dictionary+RLE tags | advanced | the Gorilla scheme (Facebook, 2015) is the in-memory chunk format of Prometheus/VictoriaMetrics-style engines | std only |
