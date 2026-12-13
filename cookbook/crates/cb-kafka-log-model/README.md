# cb-kafka-log-model

A small, deterministic model of the ideas that make Kafka work. It is not Kafka's protocol or its IO: everything is
in memory, single-threaded and seeded, so a model checker can judge every run.

- A **partition** is an append-only log cut into segments, with a sparse offset index, retention and compaction.
- A **topic** has several partitions. The partitioner keeps one key in one partition, and the idempotent producer
  makes the broker drop retried batches.
- A **consumer group** splits the partitions among its members and commits offsets. Where it commits decides
  whether a crash loses records or redelivers them.
- **Replication** copies the leader to followers. Consumers only see data below the high watermark, so what they saw
  survives a failover.

This was once a single 1,050-line example file. It is now a crate with one module per layer, so you can read one
part of the design at a time. The behaviour and the checks are the same as before. `src/lib.rs` keeps the original
header: the design in a few paragraphs, and what to read next.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-kafka-log-model   # the demos, then the model checks on hundreds of seeds
cargo test --release -p cb-kafka-log-model  # the same checks, one test each, plus unit tests
```

The output is the same on every run.

## Reading order

| File | What it holds |
|---|---|
| `src/lib.rs` | The header, the module list, the seeded generator and the `Record` type. |
| `src/log.rs` | Segments, the sparse index, reads, retention, compaction and replaying the log as a state. |
| `src/topic.rs` | Partitions, the partitioner, the broker's dedupe state and the idempotent producer. |
| `src/group.rs` | The two assignors, the group's members and committed offsets, and one poll per delivery mode. |
| `src/replication.rs` | Followers, the in-sync replicas, the high watermark, crash and restart. |

Each module uses only the ones above it.

The checks have their own folder.

| File | What it holds |
|---|---|
| `src/checks/mod.rs` | The list of checks the binary and the tests call. |
| `src/checks/demos.rs` | Where keys land, what idempotence saves, and how a group rebalances. |
| `src/checks/model.rs` | The partition log, compaction and replication against their models, on 200 seeds each. |
| `src/checks/delivery.rs` | 300 random schedules per delivery mode, and the topic invariants every run keeps. |
| `src/main.rs` | The binary: runs the checks in order. |
| `tests/checks.rs` | One test for each check. |
| `tests/api.rs` | The public API, used the way a reader would use it. |

Unit tests sit at the bottom of the module they test.

## Why the checks live in the library

The page tells readers to `cargo run` the recipe and read its numbers. So the binary runs the checks, and the tests
run the same ones. Both can only reach the library, so the checks live in `src/checks/`. They print as they go and
panic with the old message when something is wrong.

## What is public

- `PartitionLog`, with `new`, `append`, `read`, `retain`, `compact`, `materialize`, `log_start` and `all`. Its
  segments are private: the checks reach them from inside the crate.
- `Record`, a plain record of one log entry, and `OutOfRange`, the answer to a read below the log start.
- `Assignor`, `Assignment` and `assign`: split partitions among members.
- `checks`, which the binary and the tests call.

The topic, the producer, the group, the delivery modes and replication are crate-only. They take the crate's seeded
generator or each other's state, and only the checks drive them.
