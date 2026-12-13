# cb-tls-handshake-x509-der

Three layers of TLS, built bottom up. A strict ASN.1 DER codec. X.509 certificates, issued and parsed by hand, with
chain validation. And a model of the TLS 1.3 handshake whose key schedule matches the RFC 8448 trace byte for byte.

This was once a single 2,300-line example file. It is now a crate with one module per layer, so you can read one layer
at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original header: what each layer
does, and which parts are toys (the signature and the key exchange) and why.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-tls-handshake-x509-der   # run every check and print the certificates and the keys
cargo test --release -p cb-tls-handshake-x509-der  # the same checks, one test each, plus unit tests
```

## Reading order

Read the modules bottom up. Each layer uses only the layers below it.

| File | What it holds |
|---|---|
| `src/crypto.rs` | SHA-256, HMAC and HKDF, which every layer above uses. |
| `src/der.rs` | (a) The DER value type, the encoder, and the strict decoder. |
| `src/time.rs` | UTCTime and GeneralizedTime, to and from Unix seconds. |
| `src/x509.rs` | (b) Names, certificates, the toy signature, `issue` and `parse_cert`. |
| `src/chain.rs` | (b) Host-name matching and chain validation against an injected clock. |
| `src/key_schedule.rs` | (c) The toy key exchange, HKDF-Expand-Label, the secrets and the transcript hash. |
| `src/messages.rs` | (c) Handshake message framing, and building and parsing each message. |
| `src/handshake.rs` | (c) A full handshake between a client and a server, with a man in the middle. |

The checks have their own folders.

| File | What it holds |
|---|---|
| `src/corpus/pki.rs` | The PKI every check starts from: a root, an intermediate and a leaf. |
| `src/corpus/random_der.rs` | A seeded generator of random DER values. |
| `src/checks/der.rs` | Known encodings, non-DER inputs rejected, random round trips. |
| `src/checks/x509.rs` | Time and names, the three certificates, every chain rule, every bit flip of the leaf. |
| `src/checks/tls.rs` | The key schedule against RFC 8448, then handshakes: success, failures, tampering. |
| `src/checks/fuzz.rs` | 30,000 random and mutated inputs for the decoder and the certificate parser. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |
| `src/main.rs` | The demo binary. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and see every check pass. So the binary has to run the checks, and the
tests have to run the same ones. Both can only reach the library, so `src/checks/` lives there. Each check returns the
line or lines it reports.

Every check builds its own PKI with `build_pki`. That is cheap and deterministic, so the checks do not depend on each
other and can run in any order.

## What is public

Most of the crate is `pub(crate)`. The public API is the part that is real, not a toy:

- `Der`, `DerError`, `encode` and `decode`: the DER codec.
- `sha256`, `hmac_sha256`, `hkdf_extract`, `hkdf_expand` and `hex`.
- `hostname_matches`: the wildcard rules.
- `checks`: what the binary and the tests run.

The certificates, the handshake and the key exchange stay private. Their signatures and key exchange are toys that
anyone can forge, so they should never look like an API.

A few items are never read, such as `Sha256::resume` (kept identical to the recipe it was copied from) and the fields
of `HsError` (read only through `Debug`, which the report prints). Each one is marked `#[expect(dead_code)]` with its
reason, so the compiler still warns about anything else that goes unused.
