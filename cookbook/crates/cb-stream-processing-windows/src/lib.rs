//! RECIPE 865 (distributed): stream processing: event-time windows, watermarks, triggers, late data, aligned checkpoint barriers, exactly-once effects, stream-stream joins, backpressure.
//! LEVEL: advanced
//! Use in: understanding what a stream processor promises when data is out of order and machines crash.   Run: cargo run --release -p cb-stream-processing-windows
//! COMMON USES: Apache Flink (watermarks, allowed lateness, side outputs, aligned barriers, two-phase-commit sinks), Google Dataflow / Apache Beam (windows,
//! triggers, accumulation modes), Kafka Streams and Spark Structured Streaming (replayable offsets + state checkpoints), Heron (the CMU time-series talk);
//! real jobs: per-minute metrics rollups, user sessionization, joining impressions to clicks within a time bound, continuous alerting.
//! Course: CMU Database Group time-series talks (Twitter Heron); Chandy-Lamport itself is recipe 404.
//!
//! WHAT: records carry the time something HAPPENED (event time); the engine sees them later, in some other order (processing time). Grouping by arrival
//! gives answers that change with scheduling; grouping by event time gives one answer, but then the engine must decide when a window is complete.
//! THE MODEL (a deterministic simulator; a seeded scheduler picks one small step at a time, so every interleaving is reproducible):
//!   P partitions of a replayable log -> P sources -> bounded FIFO channels (one per source/operator pair, records routed by key) -> N parallel keyed
//!   operators, each with P input channels -> transactional sink.
//! HOW:
//! * WATERMARK W = "I expect no more records with ts <= W". A source broadcasts max_ts_seen - B - 1 (B = out-of-orderness bound); an end-of-partition source
//!   sends i64::MAX. An operator's W is the MINIMUM over its input channels, so the slowest partition holds everyone back (Flink also marks idle partitions
//!   so they do not stall W forever; not modelled here).
//! * WINDOWS [start, end): tumbling, sliding (0 < slide <= size; a record is in about size/slide windows) and session (each record opens [ts, ts+gap); windows of a key that
//!   OVERLAP merge; merely touching ones do not, whereas Flink's TimeWindow.intersects also merges touching ones: see below).
//! * LATENESS: a window is complete when W >= end-1 and its state is kept until W >= end-1+L (L = allowed lateness). A record for a window with end-1+L <= W is
//!   dropped from it; if it is dropped from all of its windows it goes to the LATE side output. A session record is judged after merging with live sessions.
//! * WHY DISORDER <= B + L IS ENOUGH FOR EXACT RESULTS: if no record is more than B+L behind the newest earlier record of its partition, then ts >= W+1-L at every operator.
//!   So its window is still live, and it cannot overlap a session that was already purged (those end at or before W+1-L). Hence: nothing dropped and final
//!   results equal a batch GROUP BY, for ANY interleaving and ANY crash schedule. Asserted on 1000 random streams.
//! * BEYOND THE BOUND results depend on the interleaving (which watermark overtook which record). The oracle therefore reads each operator's consumption trace,
//!   recomputes W by brute force, derives the dropped (record, window) pairs, and expects batch results minus exactly those. After a crash the trace is cut
//!   back to the checkpoint, so it is the history that actually took effect. For sessions beyond the bound a purged session can sit next to a later one that
//!   batch would have merged with it, so only conservation is asserted: counted + dropped == all records, count and sum per key.
//! * TRIGGERS decide when to emit a PANE: on the watermark (one on-time pane, then one per accepted late record), early every n records, or per record.
//!   ACCUMULATION: accumulating panes carry the running total (the sink overwrites); discarding panes carry only the delta (the sink adds). Session merges
//!   must RETRACT panes already emitted for the windows that disappear. (Discarding mode is limited to tumbling/sliding here.)
//! * CHECKPOINTS (Carbone et al., "asynchronous barrier snapshotting", a Chandy-Lamport relative for dataflow DAGs): each source records (offset, max_ts) and
//!   puts barrier n in all its channels. An operator that has barrier n on one channel BLOCKS that channel until it has it on all, then snapshots its state and
//!   its per-channel watermarks. No in-flight records need saving: everything before the barriers is in the state, everything after will be replayed.
//! * EXACTLY-ONCE EFFECTS: output since the last barrier stays in a pending transaction, is pre-committed with the snapshot, and is committed once ALL
//!   operators have acked. A crash can fall between "checkpoint durable" and "sink committed", so recovery re-sends the commit and the sink ignores an epoch
//!   it has applied. Records may be PROCESSED many times; their effect appears once. Output is only visible after a checkpoint: that is the latency price.
//! * WHAT BREAKS IT (run as mutations, and the checks must catch them): not blocking channels (state then contains records the restored offsets will replay:
//!   at-least-once) and a sink that applies output immediately (replayed deltas are added twice). On in-bounds input both only OVER-count: every record
//!   missing from a snapshot comes later in its partition than any watermark in that snapshot, so the B + L argument still protects it.
//! * STREAM-STREAM INTERVAL JOIN: pair (a, b) with equal key and b.ts - a.ts in [lo, hi]. Each side is buffered; the watermark evicts a once W >= a.ts+hi and b
//!   once W >= b.ts-lo, because every record still accepted has ts > W. It runs on the same runtime, so it gets the same crash testing.
//! * BACKPRESSURE: channels are bounded; a source that cannot place a record (and watermark) stalls. Alignment blocks channels, which pushes back to the
//!   sources, but cannot deadlock: a channel is blocked only after its source has already sent that barrier, so sources that still owe it can drain.
//!
//! Read: Akidau et al., "The Dataflow Model", VLDB 2015  https://www.vldb.org/pvldb/vol8/p1792-Akidau.pdf
//! Read: Carbone et al., "Lightweight Asynchronous Snapshots for Distributed Dataflows"  https://arxiv.org/abs/1506.08603
//! Read: Chandy and Lamport, "Distributed Snapshots", 1985  https://lamport.azurewebsites.net/pubs/chandy.pdf
//! Read: Flink docs, timely stream processing  https://nightlies.apache.org/flink/flink-docs-stable/docs/concepts/time/
//! Read: Flink docs, stateful stream processing and checkpoints  https://nightlies.apache.org/flink/flink-docs-stable/docs/concepts/stateful-stream-processing/
//! Read: Flink `TimeWindow.java` (`intersects`)  https://github.com/apache/flink/blob/master/flink-runtime/src/main/java/org/apache/flink/streaming/api/windowing/windows/TimeWindow.java
//!
//! TRY NEXT:
//!   - [S] In `WindowOp::on_watermark`, purge a window as soon as it has fired (ignore `lateness`). Predict which of the in-bounds and out-of-bounds checks
//!     fails first and with which window kind, then run.
//!   - [S] Make `Runtime::op_watermark` take the MAXIMUM over channels instead of the minimum. Which assertion notices, and why does a single partition hide it?
//!   - [M] Add idle-partition detection (a source that emits nothing for k steps is excluded from the minimum until it speaks again). Which exactness argument
//!     in the header no longer holds, and what does the oracle need to know?
//!   - [M] Replace the full scan in `WindowOp::on_watermark` with a timer queue ordered by firing time; session merges must delete stale timers. Compare the
//!     number of windows visited before and after.
//!   - [A] PROJECT: implement UNALIGNED checkpoints (Flink offers them): do not block, but save the records that overtake the barrier as channel state and replay
//!     them on restore. The `Mode::NoAlignment` mutation is the broken half of this; make it exact and check it with the same oracle.

// Read the modules in the order a record travels: model (what flows and what comes out), window and join (the two
// operators), sink (where committed output lands), then runtime, which moves records from the log through bounded
// channels into the operators and runs the checkpoints, the crashes and the commits.
mod join; // the stream-stream interval join operator
mod model; // records, messages, aggregates, window kinds, triggers, outputs, the Operator trait
mod runtime; // sources, channels, scheduler, aligned checkpoints, two-phase commit, crash and recovery
mod sink; // the transactional sink, idempotent by epoch
mod window; // the keyed window operator: tumbling, sliding, session, lateness, panes, retractions

pub mod checks;
