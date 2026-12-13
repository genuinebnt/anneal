# cb-pg-wire-frontend

Every PostgreSQL driver, `psql`, pgbouncer and every "Postgres-compatible" database speaks the same small binary protocol. Once you
have read it, a packet capture of a database connection stops being noise, and putting a `psql`-compatible front on your own engine
is a weekend of work. This crate implements the server side of protocol version 3, puts it in front of the tiny SQL engine from this
cookbook, and tests it with the real `psql` binary.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-pg-wire-frontend    # a byte-by-byte transcript, then real psql against the same server
cargo test --release -p cb-pg-wire-frontend   # 5 codec tests, 12 session tests, 4 psql tests (psql ones skip if psql is missing)
```

To talk to it yourself, call `Server::start("127.0.0.1:5433", Options::default())` from your own `main`, then
`psql -h 127.0.0.1 -p 5433 -U anyone -d anything`.

## Reading order

| File | What it holds |
|---|---|
| `src/msg.rs` | Byte formats. Readers for every client message; builders for every server message; unit tests with known bytes. |
| `src/session.rs` | One connection's state machine: startup, simple query, extended query, transaction status, error recovery, parameter substitution. |
| `src/engine.rs` | The `Engine` trait, and the adapter that maps the tiny engine's results and errors to rows, tags and SQLSTATE codes. |
| `src/server.rs` | TCP accept loop, a thread per connection, one thread that owns the engine. |
| `tests/session.rs` | Whole-session tests: a client script in, every reply decoded. |
| `tests/psql.rs` | The real `psql` over a socket. |

## The message format

After the first message, every message is the same shape:

```text
 tag (1 byte)   length (4 bytes, big endian, counts itself but not the tag)   body (length - 4 bytes)
```

The smallest message, `ReadyForQuery`, is six bytes: `5A 00 00 00 05 49`, which is the tag `Z`, a length of 5, and the status byte `I`
(idle). A `Query` message for `select 1` is `51 00 00 00 0D` followed by `select 1` and a zero byte (13 = 4 length bytes + 8 characters + 1 terminator).
Strings end in a zero byte. Integers are big endian.

The first message of a connection is different: it has no tag. It is a length and a 32-bit code:

| Code | Meaning | What the server does |
|---|---|---|
| `0x04D2162F` (80877103) | SSLRequest: "do you speak TLS?" | Answer one byte, `N`. The client may continue in the clear or give up. |
| `0x04D21630` (80877104) | GSSENCRequest | The same, `N`. |
| `0x04D2162E` (80877102) | CancelRequest (pid and secret) | Handled on its own connection; here the connection is closed. |
| `0x00030000` (196608) | StartupMessage, version 3.0 | Read `key\0value\0` pairs (`user`, `database`, ...) up to an empty key. |

The SSLRequest is eight known bytes (`00 00 00 08 04 D2 16 2F`), and `msg.rs` has a test that pins it.

### Why the reader checks lengths first

The length field comes from the network. `read_message` rejects any length below 4 or above 1 MiB before allocating, and reads the body
through a cursor (`Body`) that fails with an error instead of reading past the end. A test feeds it a length of 2 GB and a string with no
terminator. Without those checks a hostile client could make the server allocate gigabytes or read garbage as a string.

## The connection, step by step

```text
 client                                        server
   │── SSLRequest ────────────────────────────►│
   │◄─────────────────────────────── 'N' ──────│    (no TLS here)
   │── StartupMessage (user, database) ───────►│
   │◄── AuthenticationRequest (R) ─────────────│    cleartext password if configured, else "OK" at once
   │◄── ParameterStatus (S) × 7 ───────────────│    server_version, client_encoding, DateStyle, TimeZone, ...
   │◄── BackendKeyData (K) ────────────────────│    pid and secret, used only by CancelRequest
   │◄── ReadyForQuery (Z, 'I') ────────────────│    the server is idle; send a command
```

The transcript printed by `main.rs` shows exactly these messages from a hand-written client, with their sizes.

### Simple query

One `Query` message carries one string, which may hold several statements. The reply to a `select`:

```text
 RowDescription (T)   column names and type oids
 DataRow (D)          one per row, each cell: 4-byte length, then text; length -1 means NULL
 CommandComplete (C)  the tag, "SELECT 2"
 ReadyForQuery (Z)    once, after the whole Query message
```

A string of several statements gets one `CommandComplete` per statement and one `ReadyForQuery` at the end. The first error stops the rest.
`tests/session.rs::one_query_message_can_hold_several_statements...` sends `create; insert; select from a missing table; insert` and
expects exactly `C C E Z`: the fourth statement never runs.

### Extended query

Drivers use the extended protocol so values travel apart from the SQL text. A statement goes through:

```text
 Parse   "s1" = select id from t where name = $1    → ParseComplete (1)
 Bind    portal "" ← statement "s1", parameters ["it's"] → BindComplete (2)
 Describe portal ""                                  → RowDescription (or NoData)
 Execute portal ""                                   → DataRow ... CommandComplete
 Sync                                                → ReadyForQuery
```

Messages are not answered one by one; the client may send the whole batch and read the replies after `Sync`. This is what makes pipelining
possible. It also decides how errors work.

### Error recovery in the extended protocol

If `Execute` fails, the server sends `ErrorResponse` and then **ignores every message until `Sync`**, then replies `ReadyForQuery`. The
client has already queued messages that assumed the failed one succeeded; executing them could do the wrong thing. Skipping to `Sync` gives
both sides a point where they agree on the state again. `session.rs` keeps a `skipping` flag for this. The test sends a failing `Execute`,
two more messages and a `Sync`, and expects `1 2 E Z`, one `ReadyForQuery` for the whole batch, and a working connection afterwards.

## Parameters: values, never text

A client sends `$1 = "x' or 1=1 --"`. The server must treat it as one string value. `substitute` builds a literal for each parameter: a
value of an integer type is parsed as an integer (anything else is error `22P02`), text is wrapped in single quotes with every quote doubled,
and NULL becomes `NULL`. The parameter can therefore never end the string literal and become SQL.

```text
 sent:        select id from t where name = $1        $1 = x' or 1=1 --
 executed:    select id from t where name = 'x'' or 1=1 --'      (matches nothing)
```

Two tests check it: one over raw protocol bytes, and one with real `psql`'s `\bind`.

A real database never builds SQL text at all: it binds the value to a node in the parsed tree. This server rebuilds a string because the
tiny engine only accepts text. The quoting rule keeps that safe, and the limits are stated at the end of this page.

## Transaction status

The last byte of every `ReadyForQuery` tells the client the server's state, and clients use it to decide whether to roll back:

| Byte | State | Entered by |
|---|---|---|
| `I` | idle | start; `COMMIT`, `ROLLBACK` |
| `T` | in a transaction | `BEGIN` |
| `E` | in a failed transaction | any error while in `T` |

In `E`, every statement except `ROLLBACK` or `COMMIT` is refused with SQLSTATE `25P02` ("current transaction is aborted, commands ignored
until end of transaction block"). `COMMIT` in `E` is answered with the tag `ROLLBACK`, as PostgreSQL does. The test runs
`create; begin; (error); insert; rollback; insert` and checks the status bytes come out `I I T E E I I`.

The tiny engine has no transactions, so this is the **protocol half only**: nothing is undone by `ROLLBACK`.

## Errors

An `ErrorResponse` is a list of single-byte field codes and strings: `S` severity, `V` severity again (unlocalised), `C` the five-character
SQLSTATE, `M` the message. Clients branch on `C`, not on the text. The adapter maps the engine's error kinds:

| Engine error | SQLSTATE | Meaning |
|---|---|---|
| parse | `42601` | syntax error |
| type | `42804` | datatype mismatch |
| unknown table | `42P01` | undefined table |
| table exists | `42P07` | duplicate table |
| divide by zero | `22012` | |
| overflow and other runtime | `22003` | numeric value out of range |
| bind arity or protocol misuse | `08P01` | protocol violation |
| no such statement | `26000` | invalid SQL statement name |
| in a failed transaction | `25P02` | |
| wrong password | `28P01` | invalid password (FATAL: the server then closes the connection) |

The first two characters are the class (`42` is syntax or access rule, `22` is data exception, `08` is connection), which is what a driver's
retry logic uses.

## Asides

**Why one thread owns the database.** The engine is single threaded, and a connection thread must not touch it directly. Each statement
is sent over a channel to one engine thread, which runs statements one at a time. This is the simplest correct design, and it is the shape
of every single-writer embedded database behind a network server.

**Why cleartext passwords are a toy.** The server asks for the password in the clear. Real servers use SCRAM-SHA-256, a challenge and
response in which the password never crosses the wire, over TLS. `psql` works with the cleartext request, which is why the test can use it.

**What `psql` shows you.** Run with `-At` the output is the raw cells separated by `|`, which is a direct view of the `DataRow` messages.
The table format (`-A` removed) is drawn by `psql` from `RowDescription`'s names and the cells.

## Real systems, mapped

| Idea here | In real systems |
|---|---|
| Tag-and-length messages, the startup special case | The PostgreSQL protocol itself, version 3 since 7.4. Everything compatible implements it. |
| Extended protocol with `Sync` | libpq's pipeline mode and every driver's prepared statements. |
| Skip to `Sync` after an error | The documented server behaviour; pgbouncer and pgcat must track it to proxy correctly. |
| SSLRequest answered `N` or `S` | Clients with `sslmode=prefer` try TLS first, then fall back. Neon's proxy uses the same first message to route by SNI. |
| `ReadyForQuery` status byte | pgbouncer's transaction pooling releases a server connection only when it sees `I`. |
| An engine behind the protocol | CockroachDB, YugabyteDB, QuestDB, Materialize and others put their own engines behind this. |

The right column is from memory and is not checked against those projects' sources.

## Break it yourself

Make each change, run `cargo test --release -p cb-pg-wire-frontend`, and see what fails. I made each and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| Stop skipping messages after an error: change `_ if self.skipping => {}` to `_ if false => {}` | `Session::run` | `an_error_in_the_extended_protocol_skips_to_sync_then_recovers`. |
| Paste unspecified-type parameters raw: replace the `0 => ...quote(s)` arm with `0 => s.to_string()` | `substitute` | The `\bind` injection test with real `psql` fails (a parse error instead of an empty result). |
| Never enter the failed-transaction state: remove `self.status = b'E';` | `Session::fail` | `a_failed_transaction_refuses_everything_until_rollback`. |

## Questions you should now be able to answer

1. How does a message start, and why does the startup message not look like the others?
2. What does a server answer to an SSLRequest, and what does a client do next?
3. A `Query` holds three statements and the second fails. What does the client receive?
4. Why does the extended protocol skip to `Sync` after an error?
5. How does a parameter reach the server, and why can it not inject SQL?
6. What do the three `ReadyForQuery` status bytes mean, and who uses them?
7. Why is a connection pooler's job hard for the extended protocol?
8. Which part of an `ErrorResponse` does a driver branch on?
9. How would a malicious length field hurt a naive server?

## What this does not do

- TLS, SCRAM or MD5 authentication, and `CancelRequest` (the connection is just closed).
- Binary formats, `COPY`, `LISTEN/NOTIFY`, portals with a row limit (`Execute` always returns every row).
- Real transactions (the engine has none; only the protocol side is modelled).
- Parameter type inference: an unspecified parameter that parses as an integer is an integer, anything else text. A real server infers the type from context.
- Prepared statements are not parsed at `Parse` time, so a syntax error in a prepared statement shows at `Execute`, not at `Parse` as in PostgreSQL.
- `Describe` of a statement runs a `SELECT` once with `NULL` for each parameter to learn its columns, and answers `NoData` for anything else.
- SQL this engine does not support: the protocol works, but the language is the tiny engine's subset.
