# cb-exactly-once-streaming-sinks

A stream processor reads records from a log, updates some state, and writes results to somewhere else. Machines crash. After a crash the
processor starts again from a saved position, and the question is what the *outside world* sees: is every input reflected in the output
once, or lost, or twice?

"Exactly-once" is a famously misleading name. No system makes a message *travel* exactly once; a crash always means some work runs again. What
a system can guarantee is **exactly-once effect**: after any number of crashes, the output looks as if each input had been processed once. Getting
there takes three cooperating pieces.

1. A **replayable source**: after a crash the processor can read the same records again from a position it saved.
2. A **consistent checkpoint**: the operator's state saved together with the source positions it corresponds to, so that restoring both gives
   "the state after exactly these records".
3. A **sink that tolerates replay**: either replaying overwrites rather than adds (idempotent), or the output of work that may be replayed is not
   made visible until the checkpoint that covers it has completed (transactional, two-phase commit).

This crate builds the whole pipeline as a deterministic simulation with random timing and crashes, runs four sink strategies through it, and
judges the results with a checker.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-exactly-once-streaming-sinks    # five experiments, ending in "all assertions passed"
cargo test --release -p cb-exactly-once-streaming-sinks   # 13 tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/engine.rs` | `Engine`: sources, channels, the keyed operator, barriers, checkpoints, the sink in four `Mode`s, crash and recovery. |
| `src/check.rs` | `make_input` (workload) and `judge` (the checker: missing, duplicated, inconsistent). |
| `tests/eo.rs` | 13 tests: every mode with and without crashes, a crash at every step, alignment, the cost of waiting for the checkpoint. |

## Part 1: the pipeline

```
 source partition 0 -> channel 0 \
 source partition 1 -> channel 1  >-> operator (per-key running sum) -> sink
 source partition 2 -> channel 2 /
```

Each source partition is a log of records `(partition, offset, key, value)`. The operator adds each record's value to its key's running sum
and emits an output `(record id, key, new sum)`. The operator has several input channels and takes the next item from any of them, so *the
order in which it merges partitions varies from run to run*. That matters: the same input produces different (all correct) output streams
depending on timing. A replay after a crash may merge in a different order than the run it replaces.

What survives a crash: the input logs, the **completed checkpoints**, and the sink's storage. What does not: channel contents, the operator's
state, the read positions, and any open transaction. The simulation chooses one enabled action at a time (read a record, operate on one,
write one to the sink, start a checkpoint, finish one) at random, and at random moments it crashes.

## Part 2: checkpoints and barriers

A checkpoint must capture "the state after exactly the records before these offsets". The channels make that hard: when the coordinator
decides to checkpoint, some records have been read and are sitting in channels, and the channels hold different amounts.

The protocol (from Chandy and Lamport's snapshot algorithm, as Flink uses it):

1. The coordinator records the **read position of every source** (say partition 0 at 17, partition 1 at 12, partition 2 at 20) and puts a
   **barrier** marker into every channel right after the records already in it. These positions are the checkpoint's offsets.
2. The operator reads each channel. When a barrier arrives on channel `c`, it **stops reading channel c**: anything behind the barrier belongs to
   the *next* checkpoint. It keeps reading the other channels, whose barriers have not arrived yet.
3. When barriers have arrived on **all** channels (alignment), the operator has applied exactly the records before each recorded
   offset. It snapshots its state, forwards the barrier to the sink, and resumes all channels.
4. The sink, on the barrier, does its part (below) and acknowledges. When the operator snapshot and the sink acknowledgement are both in,
   the coordinator **completes** the checkpoint by writing `(id, offsets, state)` durably.

Worked example, two channels. Channel 0 holds `r1 r2 B r5` and channel 1 holds `r3 B r6 r7`, with the barrier `B` marking the checkpoint's cut. The
operator takes `r1`, `r3`, `r2` in some order. It reaches `B` on channel 1 first and blocks it: `r6` and `r7` stay unread. It continues on
channel 0, reaches `B` there, and is now aligned: the state includes `r1 r2 r3` and nothing else, which is what the offsets say. If it had *not* blocked
channel 1, it would have applied `r6` before the barrier on channel 0 arrived, and the snapshot would contain `r6` while the saved offset for
partition 1 says `r6` has not been read. After a crash it would read `r6` again and count it twice.

The engine checks this on every checkpoint: the snapshot must equal the sum of the inputs before the recorded offsets (the sums commute, so the
check does not depend on merge order). Over 100 runs, **aligned barriers: 0 violations; with alignment turned off: 544**.

## Part 3: four sinks

Everything above is shared. The strategies differ in what the sink does with an output and what recovery does with the sink.

| `Mode` | Source position after a crash | Sink |
|---|---|---|
| `AtMostOnce` | The position committed when a record was *read* (like a consumer's auto-commit) | Appends each output at once |
| `AtLeastOnce` | The last completed checkpoint | Appends each output at once |
| `Idempotent` | The last completed checkpoint | Upserts by record id: a replay overwrites |
| `TwoPhase` | The last completed checkpoint | Writes into a transaction; commits it when the checkpoint completes |

**At-most-once** commits the offset before the work is done. A crash loses whatever was read and not yet processed (and rolls the state
back to the last checkpoint while the offset stays ahead, so effects that were in the state are lost too).

**At-least-once** commits the offset after the work, via the checkpoint. A crash replays from the checkpoint, and every output written since the
checkpoint is written again.

**Idempotent**: the output's key is the record id, so a replay writes the same key again and replaces the value. No duplicate can exist. This is
the cheapest approach and the one that fits a database table or key-value store, and it has two limits.

* It needs a key that is a function of the input position. Aggregates whose grouping changes on replay, outputs appended to a log, and external
  actions (send an email, charge a card) have no such key.
* It does nothing about **what readers see in between**. After a crash the table holds values the first run computed past the checkpoint. A
  reader who looked then saw them. The replay may compute *different* values for the same ids, because the merge order differs, and the table is
  overwritten. The final table is right, and the reader's earlier view was wrong: a **retraction**.

**Two-phase** is the transactional answer, and the next section walks through it.

### Two-phase commit tied to the checkpoint

The sink buffers outputs in an **open transaction**. Then:

* **On the barrier** (pre-commit): the sink makes the open transaction durable as *prepared transaction n*, and acknowledges. Readers still see
  nothing of it.
* **When checkpoint n completes** (the coordinator has written it durably): the coordinator tells the sink, which **commits** prepared transaction n, and
  its outputs become visible.
* **On recovery**: let `done` be the id of the last completed checkpoint. Every prepared transaction with id `<= done` belongs to a checkpoint that
  completed, so its outputs are final: **commit** it. Any other prepared transaction belongs to a checkpoint that never completed, whose records
  will be replayed: **abort** it. The open transaction is volatile and vanishes.

Why that works: a crash can fall in only a few places, and each has one right answer.

| Crash happens... | State on disk | Recovery | Why correct |
|---|---|---|---|
| before the barrier reaches the sink | open transaction only (lost) | replay from checkpoint `n-1` | outputs after `n-1` were never visible |
| after pre-commit, before the checkpoint is written | prepared `n`, last checkpoint is `n-1` | **abort** `n`, replay from `n-1` | replay recreates `n`'s outputs; committing too would duplicate them |
| after the checkpoint is written, before the commit message | prepared `n`, last checkpoint is `n` | **commit** `n`, resume after `n`'s offsets | the checkpoint says those records are done; without this they would be lost |
| after the commit | committed | resume after `n` | nothing to do |

The one fact the protocol depends on is that **the checkpoint's durable write is the commit point of the whole transaction.** Recovery decides
by looking at that one record. This is two-phase commit with the checkpoint coordinator as the transaction coordinator and no vote to take: pre-commit
cannot fail except by a crash, and a crash is handled by the table.

Experiment 3 crashes one two-phase run, at every step number from 1 to 227 (the failure-free run takes 222), and judges each:

```
recoveries that committed a prepared transaction: 11; that aborted one: 9; runs that were not exactly-once: 0
```

Both branches of the recovery rule ran (11 commits, 9 aborts) and every run came out exactly once. The test also crashes twice in quick succession,
at every third step, with gaps of 1, 2 and 7 steps.

## Part 4: judging a sink

`judge` does not compare with one expected stream, because there isn't one: timing changes the merge order, and so the sums. It checks properties
instead.

* **Missing**: inputs with no output. **Duplicated**: outputs beyond the first for the same input.
* **Inconsistent**: the outputs of a key must be the running sums of *some* order of that key's inputs. For a key, sort its outputs by sum;
  consecutive differences must equal the values of the inputs they name, the first difference from zero, and when nothing is missing the last sum
  must be the key's total. This is the check that tells "correct for some failure-free run" from "assembled from pieces of two runs".

The checker is tested on constructed damage: a dropped output, a repeated one, a changed value.

## Part 5: the results

Experiment 1, no crashes, checkpoint every 25 steps (all strategies are correct; the difference is when output becomes visible):

```
mode            outputs    steps    ckpts exactly once visible delay
AtMostOnce          120      423        9         true         26.6
AtLeastOnce         120      423        9         true         26.6
Idempotent          120      423        9         true         26.6
TwoPhase            120      423        9         true         58.1
```

(Visible delay is the mean number of steps from the operator producing an output to a reader being able to see it. 26.6 is scheduling latency in this
simulation. The two-phase sink adds the wait for the checkpoint.)

Experiment 2, 300 runs per mode, up to 6 crashes each, two hot keys, a reader looking at the sink often:

```
mode           crashes     lossy  duplicated  inconsistent  retractions     delay
AtMostOnce        1278       296           0           295            0       8.7
AtLeastOnce       1565         0         296             0          293      16.8
Idempotent        1565         0           0             0          293      16.8
TwoPhase          1565         0           0             0            0      58.1
```

Columns count runs out of 300. Reading it:

* **AtMostOnce**: nearly every run lost records and, because state rolled back while offsets did not, the sums are inconsistent. No duplicates.
* **AtLeastOnce**: nothing lost, sums consistent (state came from the checkpoint), but 296 runs contain duplicates. The retractions are the
  same effect seen by a reader: the replay wrote a different value for an id that was already visible.
* **Idempotent**: no duplicates, no loss, consistent in the end, and 293 runs in which a reader saw a value that later changed. The workload is
  deliberately hard (two keys fed by three partitions, so merge order decides the sums, and a reader that looks on half of all steps).
  With keys that are not shared between partitions replays would reproduce the same values and retractions would mostly vanish.
* **TwoPhase**: exactly-once, zero retractions, and the longest delay.

Experiment 4 varies the checkpoint interval for the two-phase sink (60 runs per row, up to 3 crashes):

```
interval    visible delay records replayed  checkpoints
5                    50.9             37.6         13.1
10                   50.6             38.2         12.2
25                   53.4             41.1         10.1
50                   70.2             48.7          7.1
100                 114.0             62.6          4.0
```

A long interval hurts twice: output waits longer to be committed, and a crash replays more records. A very short interval stops helping
(the delay flattens near 50 steps, where the cost is the alignment and acknowledgement round itself) while every checkpoint costs real work in a
real system: snapshotting state, forcing the sink's prepare. Choosing the interval is choosing how much latency to give up to be exactly-once.

## Asides

**What "exactly-once" does not cover.** It covers the *effect on the state and the sink*. If the operator calls an external service, that call can run
again on replay, and a transactional sink cannot undo it. That is why such calls need their own idempotency key.

**Transactions that outlive a checkpoint.** A prepared transaction is a held resource (in Kafka, a transaction has a timeout). If the job is down longer
than the sink's timeout, the sink aborts the prepared transaction itself, and the commit at recovery fails, leaving a hole. Real deployments size the
timeout with the worst recovery time in mind. This recipe has no timeouts.

**Why the state and offsets must be checkpointed together.** Offsets alone (at-least-once) replay records into restored state that already includes
some of them. State alone replays nothing. Together the pair is a state the pipeline was really in, which is why the mutation "offsets taken at
completion instead of at the barrier" breaks even runs without crashes.

**Atomic offsets in the sink is the other known design.** When the sink is a database, write each batch's outputs *and* the source offsets in one
database transaction. Recovery reads the offsets from the sink. No separate checkpoint is needed for the output, and the transaction is the commit. Kafka
Streams does the equivalent with its changelog and committed offsets in one Kafka transaction. This recipe builds the checkpoint design.

**Idempotence and nondeterminism.** If the operator were deterministic in the order of its inputs (a single partition, or events sorted by a key before
they are applied), replays would reproduce the same values and the idempotent sink would show no retractions. The nondeterminism here comes from
merging channels in arrival order, which is what real operators do.

**Unaligned checkpoints.** Waiting for alignment delays the operator behind a slow channel. Newer versions of Flink can snapshot the in-flight
records instead of waiting for alignment. This recipe has only the aligned form.

## Real systems, mapped

Everything in this table is from memory and **UNVERIFIED** against the sources, since the container reads only this repository.

| This recipe | In real systems |
|---|---|
| `trigger`, barriers, `operate` aligning channels | Flink's checkpoint barriers and barrier alignment (Carbone et al., "Lightweight Asynchronous Snapshots for Distributed Dataflows"). |
| `Checkpoint { offsets, state }` | A Flink checkpoint: operator state plus source offsets (Kafka offsets in the Kafka source), stored in a durable state backend. |
| `Mode::TwoPhase`: pre-commit, commit, abort on recovery | Flink's `TwoPhaseCommitSinkFunction` (`beginTransaction`, `preCommit`, `commit`, `abort`) and the Kafka exactly-once sink built on Kafka transactions and `read_committed` consumers. |
| `Mode::Idempotent` | Writes keyed by primary key into a database or key-value store; Spark Structured Streaming's guidance for idempotent sinks. |
| `Mode::AtLeastOnce`, `AtMostOnce` | Flink's `AT_LEAST_ONCE`; Kafka consumers with auto-commit before processing. |
| `judge` | Jepsen-style checking of what a system shows against what was sent. |
| Not here | A job manager and its failure, unaligned checkpoints, parallel operators with key-partitioned state and rescaling, state backends, transaction timeouts, retries of the commit, watermarks and event time. |

## Break it yourself

Each row is one edit to `src/engine.rs`, then `cargo test --release --no-fail-fast`. Every edit was run and reverted (the files were diffed against a saved
copy afterwards). Every one was caught.

| Edit | Tests that fail |
|---|---|
| The operator does not block a channel after its barrier (no alignment) | 7: alignment, both random-crash suites, the crash-at-every-step sweep |
| Recovery never commits prepared transactions | 3: the random-crash suite and both crash sweeps (output is lost) |
| Recovery commits every prepared transaction, including ones from an unfinished checkpoint | 4: duplicates |
| The sink commits at pre-commit instead of waiting for the checkpoint | 4: a crash after pre-commit replays output that is already visible |
| The checkpoint records the read positions at completion instead of at the barrier | 6, including the no-crash suite |
| The checkpoint stores no operator state | 5 |
| Two-phase recovery resumes from the eagerly committed offsets | 4 |
| The checkpoint completes without waiting for the sink's acknowledgement | 11: output of the window is lost when a crash falls before the sink prepared it |
| A lost commit message is never recovered (prepared transactions stay prepared) | 5 |

## Questions you should now be able to answer

1. What is the difference between "the message is delivered once" and "the effect is exactly-once"? Which one can a system guarantee?
2. Why must the checkpoint hold both the state and the source offsets, and what goes wrong with either alone?
3. Channel 1's barrier arrived before channel 0's. What does the operator do with the records behind channel 1's barrier, and why?
4. The sink has prepared transaction 7 and the job crashes. How does recovery decide whether to commit or abort it?
5. Why is the checkpoint's durable write, and not the sink's commit, the point at which transaction 7 is decided?
6. An idempotent sink never duplicates. What can still go wrong for a reader, and for which kinds of output is idempotence impossible?
7. Why does the two-phase sink show output later than the other sinks, and what do you tune to reduce that?
8. A job is down for longer than the sink's transaction timeout. Which guarantee is in danger?

## What this does not do

* **A single process.** Parallel operators, key-partitioned state, rescaling, and a job manager that can itself fail are not modelled. The coordinator
  and the checkpoint store are assumed reliable and durable.
* **No time.** Steps are not wall-clock; delays are in scheduler steps and show relative cost only.
* **No transaction timeouts, commit retries or failures of the sink.** The sink is durable, prepare always succeeds, and commit is a local move.
* **No external side effects.** Outputs go only to the sink.
* **Aligned barriers only.** Unaligned checkpoints and savepoints are not built.
* **Event time.** No watermarks or windows. The operator is a running sum per key.
