# cb-calvin-deterministic-transactions

A distributed database that wants serializable transactions across many machines usually pays twice. Every transaction takes locks, and a
transaction that touches two machines must also run a commit protocol (two-phase commit, 2PC) so that both agree to commit or both agree
to abort. The commit protocol is slow for a reason that has nothing to do with the network: during its message rounds and its forced log
writes the transaction still holds its locks, so other transactions that want those rows wait on a decision that is already made.

Calvin (Thomson et al., SIGMOD 2012) removes the commit protocol by removing the reason for it. Machines need a commit protocol because they
may disagree: one may crash, one may find a constraint violated, one may be picked as a deadlock victim. Calvin makes disagreement
impossible. Transactions are first put into **one global order**. After that every replica and every partition executes that order with a
scheduler that cannot deviate from it, so there is nothing left to agree on. A crash is repaired by replaying the log.

This crate builds the layers in one process, checks every replica against a serial run, and then breaks determinism twice on purpose to show
what it is made of.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-calvin-deterministic-transactions    # eight experiments, ending in "all assertions passed"
cargo test --release -p cb-calvin-deterministic-transactions   # 17 tests
```

## Reading order

| File | What it holds |
|---|---|
| `src/txn.rs` | `Txn`, `Proc` (the stored procedures), `run_proc` (a pure function of the values read), `serial_execute` (the oracle). |
| `src/locks.rs` | `LockManager`: per-key FIFO queues of shared and exclusive requests; `request` and `release`. |
| `src/replica.rs` | `Replica`: partitions, the scheduler (`run_batch`), `Admission` (the right order and the two wrong ones), message counting. |
| `src/cluster.rs` | `Calvin`: sequencers, epochs, the global log. |
| `tests/calvin.rs` | 17 tests: serial equivalence, schedule independence, aborts, lag and replay, lock manager, both failure modes, restarts. |

## Part 1: the idea in one paragraph

Take a log of transactions, `T1 T2 T3 ...`. Run them one at a time, in that order, on one machine, and call the result the **serial
result**. Any other way of running the same log is correct if and only if it produces the serial result. Calvin's claim is that a
particular parallel schedule always does: *request every lock of every transaction in log order, and run a transaction when it holds all
its locks.* If two transactions conflict, the earlier in the log asked first, so it runs first, which is the serial order. If they do not
conflict, they run in whatever order the machine likes, and the order cannot matter because they touch different keys. The result is
parallel execution that is indistinguishable from serial execution, on every replica, with no communication between replicas.

Two things make that claim work, and each costs something.

1. **The lock set must be known before the transaction runs.** The scheduler asks for locks in log order, before any code runs, so a
   transaction has to *declare* its read set and write set. That rules out the interactive transaction (`BEGIN; SELECT ...; (application
   thinks) ; UPDATE ...; COMMIT`), because the application's thinking happens between messages. A Calvin transaction is a stored procedure.
2. **The procedure must be a function of the values it reads.** No clock, no random numbers, no thread timing. Two replicas that run the
   procedure on the same values must write the same values and take the same decision to abort.

## Part 2: the three layers

### Sequencing

Clients send transactions to a **sequencer**. Time is cut into epochs (10 ms in the paper). At the end of an epoch the sequencers'
batches are merged into one by a fixed rule, here by sequencer id and then arrival order, and appended to the global log.

```
submitted:  seq2:10  seq0:11  seq2:12  seq1:13   |   seq1:14  seq0:15
log:        [11, 13, 10, 12, 15, 14]                 (epoch 0 = first four, epoch 1 = last two)
```

The rule is arbitrary, and that is fine: the log does not have to be fair or sensible, only unique. What matters is that it is written down
once. In the paper the log of every replica is agreed with Paxos, which is the one place Calvin does consensus. It is consensus on a
*sequence of batches*, one decision per epoch, not one decision per transaction, which is why it is cheap. This recipe does not implement
that agreement: `Calvin.log` is a vector all replicas read, and the recipe's claims start from "the log exists and everyone has it".

Epoch boundaries do not change the result (a test cuts the same transactions into one epoch and into many and compares). They only set the
trade between latency (a transaction waits for its epoch to close) and batching (one agreement per batch).

### Deterministic locking

`LockManager` keeps, for each key, a FIFO queue of requests. A request is **granted** if it is first in the queue, or if it is shared and
every request ahead of it is shared too. Here is a trace of seven requests made in this order (this is experiment 2):

```
request T0 X(1)  -> granted        queue(1): T0:X
request T0 X(2)  -> granted        queue(2): T0:X
request T1 S(1)  -> waits          queue(1): T0:X  T1:S
request T1 S(3)  -> granted        queue(3): T1:S
request T1 X(4)  -> granted        queue(4): T1:X
request T2 S(3)  -> granted        queue(3): T1:S  T2:S        (readers share)
request T3 X(3)  -> waits          queue(3): T1:S  T2:S  T3:X (the writer waits for both)
T0 finishes: release(1) wakes T1
```

After T0 releases key 1, T1 holds everything it asked for (S(1), S(3), X(4)) and can run. T3 is still behind two readers. If a reader that
arrived *after* T3 asked for key 3, it would queue behind T3 rather than slip past it, because granting it would let a stream of readers
starve the writer. Both rules are in `request` and have tests (`lock_manager_grants_by_queue_position`,
`releasing_a_writer_grants_the_whole_run_of_readers`).

A transaction needs every one of its locks, on every partition it touches, before it runs. The scheduler tracks, for each transaction, how
many of its requests are not yet granted; when that count reaches zero the transaction joins the **ready set**. It then runs a ready
transaction, releases its locks, and the release grants other requests, which may make more transactions ready.

**Why this cannot deadlock.** A deadlock needs a cycle: A waits for B, and B waits for A. In a queue, a request waits only for requests
*ahead of it*. Every request of transaction `Tj` was issued after every request of `Ti` when `i < j`, so `Tj` is behind `Ti` in every queue
they share, never ahead. Waits only point from later transactions to earlier ones, so there is no cycle, and the oldest unfinished
transaction is never blocked. The scheduler relies on that: if the ready set is ever empty while transactions remain, it reports a
`Deadlock`, and under `LogOrder` it never does. A test floods a batch where every transaction touches the same two accounts and a
queue of 100 or more forms on each hot key without a single stall.

### Execution across partitions

Keys are spread over P partitions. For a transaction, the partitions that **read** its keys send those values to the partitions that
**write** (the active participants). Each active participant then runs the whole procedure on the full read set and applies only the
writes it owns. This is the trick that replaces the vote: every active participant decides to commit or abort from the same inputs, so
they decide the same thing. `Replica::execute` models this by reading all values and writing all results, and counts the messages that a
real run would send.

A transfer from an account on partition 0 to one on partition 1 is the smallest example. Both partitions read, both write, so each sends
one value to the other: **2 messages**. Two-phase commit for the same transfer sends prepare, vote, commit and acknowledge to the one
other participant: **4 messages**, and two forced log writes. Experiment 7 counts both over the same workload (2PC's count is computed by
formula, `4 * (participants - 1)`, not simulated):

```
multi-part %    Calvin msgs     2PC msgs         txns
0%                        0            0         4000
10%                     852         1704         4000
50%                    4116         8232         4000
100%                   8000        16000         4000
```

The exact 2:1 ratio is a property of this workload, where every multi-partition transaction has two participants. It is not a general
constant: transactions that read many partitions and write one send many Calvin messages and few 2PC ones. The real difference is not the
count. Calvin's messages are one parallel round that happens *after* the order is fixed and while no other transaction can overtake;
2PC's rounds are sequential and hold locks across them.

## Part 3: worked example, three transactions on two partitions

Accounts `a` and `b` live on partition 0, `c` lives on partition 1. All hold 100. The log is:

```
T1: Transfer a -> c, 70        reads a,c   writes a,c     (partitions 0 and 1)
T2: Transfer a -> b, 50        reads a,b   writes a,b     (partition 0 only)
T3: Add c += 5                 reads c     writes c       (partition 1 only)
```

Lock requests in log order: partition 0 sees `T1:X(a)`, `T2:X(a)`, `T2:X(b)`; partition 1 sees `T1:X(c)`, `T3:X(c)`. Then:

| Step | Holds all locks | Action |
|---|---|---|
| start | T1 (a, c granted), no one else: T2 waits behind T1 on a; T3 waits behind T1 on c | |
| 1 | T1 | Partition 0 sends `a=100` to partition 1; partition 1 sends `c=100` to partition 0. Both run the procedure: 100 >= 70, write `a=30`, `c=170`. |
| 2 | T1 releases | T2 is granted a (and b already was): ready. T3 is granted c: ready. |
| 3 | T2 and T3 run in either order | T2 reads `a=30`, needs 50, aborts: **no writes anywhere**. T3 writes `c=175`. |

Final state `a=30, b=100, c=175` whatever order T2 and T3 run in, on a replica with one partition, or with five. T2's abort is not a
vote: it comes from the value `a=30`, which is part of the log's serial history, so every replica computes it. That is what the
test `money_is_conserved_and_aborts_are_all_or_nothing` checks at scale: 400 transfers between six accounts with balances that go negative
if an abort leaks a partial write; total money stays 300 on 1, 3 and 6 partitions.

## Part 4: experiments

### Experiment 3: replicas agree with the serial run

4000 transactions (adds, sums, transfers) in 8 epochs from 4 sequencers, replayed on replicas with 1 to 16 partitions, each with a different
random choice of which ready transaction goes next:

```
partitions    committed    aborted       msgs    2PC msgs max queue
1                  3814        186          0           0        13
2                  3814        186       2796        7136        13
4                  3814        186       4295       11276        13
8                  3814        186       5126       13656        13
16                 3814        186       5528       14776        13
```

Every row equals the serial oracle: the same final map and the same outcome for every transaction, including the 186 aborts. Messages grow
with partitions (more transactions cross a boundary) but saturate, because a transaction touches at most a few partitions however many
exist. The `max queue` column is the longest lock queue seen: contention is a property of the workload, not of the partition count.

### Experiment 5: dependent transactions

Calvin needs the write set up front, so what about "add 7 to the account whose id is stored at key `idx`"? The write set depends on data.
The fix is **optimistic lock location prediction** (OLLP): the client runs a cheap *reconnaissance* read of `idx`, sees `5`, and submits a
transaction that declares `reads {idx, 5}`, `writes {5}` and carries `predicted = 5`. When the procedure runs, it re-reads `idx` under
its locks. If it still says 5 the prediction holds. If not, the procedure writes nothing and returns `Restart`, deterministically, on every
replica, and the client reconnoitres again.

```
client predicted target 5; an earlier transaction in the same epoch repointed the index to 6
outcomes [Committed, Restart]; key 5 = 100, key 6 = 200
after redoing the reconnaissance: outcomes [Committed, Restart, Committed]; key 6 = 207
```

Restarts are cheap when the data they depend on changes rarely (an index entry), and ruinous when it changes constantly (a queue head). Treat
a high restart rate as the signal that the workload does not fit Calvin.

### Experiment 6: breaking determinism

Both failure modes take the same batch of 300 transfers on 30 accounts and 20 replicas.

```
  global order differs from the log: 20/20 replicas end in a state other than the log's serial state (all still serializable)
  each partition has its own order:  20/20 replicas deadlock
```

* **A different global order** (`Admission::Permuted`) is still a serial order, just not the log's. Each replica ends in a *valid* state
  (a test checks that it equals the serial run of its own permutation) but replicas with different permutations disagree. Nothing would
  warn you: every replica passes its own consistency check. This is why the rule is "log order" and not merely "some order".
* **Per-partition orders** (`Admission::PerPartitionPermuted`) is worse. Transaction X can be first on partition 0 and second on
  partition 1 while Y is the opposite. X holds partition 0's lock and waits for partition 1's, Y does the reverse, and the batch stops.
  The scheduler's `Deadlock` error appears. This is the failure that a distributed lock manager without a global order has to detect and
  break by aborting someone, and the reason 2PC systems need deadlock detectors.

## Asides

**Why a "pure function" and not "deterministic" in general.** `run_proc` takes the values and returns outcome and writes. Anything else
it might consult (the wall clock, `RANDOM()`, an auto-increment, the iteration order of a hash map) is a hidden input that differs per replica.
Real systems handle these by having the sequencer stamp the input into the log: a timestamp chosen once per batch, a random seed, a
sequence number. The log carries the nondeterminism so the replicas do not have to.

**Reads without writing.** A read-only transaction still needs its shared locks to see a consistent state. The paper also supports
reading older snapshots without locks; this recipe does not.

**Where the throughput goes.** A single-key `Add` on a hot account has no distributed cost at all, and Calvin's gain is in the transactions
that would have run 2PC. On a workload with few multi-partition transactions it is no better than a plain partitioned store, and the
sequencing latency (waiting for the epoch to close and agree) makes each transaction slower. The design trades latency for throughput on
contended, multi-partition workloads.

**Replication is the same mechanism.** A replica in another datacenter runs the same log and arrives at the same state, with no
cross-datacenter transaction protocol. That is the paper's main pitch: because replicas never talk to each other about a transaction,
replicating across regions costs only the log's agreement, and a replica can lag, catch up (`catch_up` takes an epoch to stop at) or be
rebuilt by replaying from the start. Three tests cover lag, replay and different partition counts.

**Aborts are part of the history.** A transfer that aborts is still in the log, and its abort is reproduced by every replay. Changing the
procedure's code later changes what a replay computes, so a real system versions its stored procedures with the log.

## Real systems, mapped

Everything in this table is from memory and **UNVERIFIED** against the sources, since the container reads only this repository.

| This recipe | Calvin paper and systems |
|---|---|
| `Calvin::seal_epoch` | The sequencer layer: epochs of about 10 ms, batches replicated with Paxos or asynchronously, merged by a fixed rule. |
| `LockManager` and `Admission::LogOrder` | The scheduler's deterministic lock manager: a single thread that requests locks in log order, with workers executing transactions that hold theirs. |
| `Proc` with declared sets | Transactions as stored procedures with read and write sets known in advance; the paper's TPC-C order-entry transaction needs OLLP for the secondary index lookups. |
| `Proc::Indirect` | OLLP: reconnaissance query, then restart if the prediction fails. |
| `Replica::execute` message count | The "active participants" model: all participants read locally, broadcast reads, and the writers run the procedure. |
| FaunaDB | A commercial database built on Calvin's design for its transaction log (UNVERIFIED how much remains of the original). |
| Not here | Disk-resident data (the paper prefetches during the lock wait), checkpointing for fast recovery, the Paxos log, fault tolerance of a partition, read-only snapshot queries. |

## Break it yourself

Each row is one edit to the source, then `cargo test --release --no-fail-fast`, with the failing tests listed. Every edit was run and
reverted (the files were diffed against a saved copy afterwards).

| Edit | Tests that fail |
|---|---|
| A shared request is granted even when an exclusive request holds or waits (S compatible with everything) | 9 tests: serial equivalence, the lock manager tests, replay, lag, schedule independence, restarts |
| A shared request is granted when only *granted* entries are shared, so a reader jumps a waiting writer | 5: `lock_manager_grants_by_queue_position`, serial equivalence, replay, epoch boundaries, schedule independence |
| `release` grants only the next waiter and not the run of readers behind it | 8: it also stalls batches, so `per_partition_orders_can_deadlock` and the permutation tests fail |
| Reads take no lock (only writes are locked) | 8: stale reads give wrong writes, so serial equivalence fails everywhere |
| The scheduler requests locks in reverse log order | 4: serial equivalence, restarts, epoch boundaries |
| Outcomes are stored in execution order instead of log order | 3 |
| The insufficient-funds check is removed | `money_is_conserved_and_aborts_are_all_or_nothing` (negative balances) |
| The OLLP prediction check is removed | 2: both restart tests |
| Sequencer batches are merged in reverse order | `the_log_orders_by_epoch_then_sequencer_then_arrival` only |
| A write on a replica with more than six partitions is off by one | `every_replica_equals_the_serial_run_of_the_log` and `replicas_with_different_partition_counts_and_lag_converge` |

The sequencer-order edit is caught by only one test because the other tests compare a replica with the serial run of *the same log*, and
the log is whatever the sequencers produced. A change to the merge rule is a different valid history, not a replica error. That is the
point of the sequencing layer, and it is also why its rule needs its own test.

## Questions you should now be able to answer

1. Why can a Calvin transaction not be `BEGIN ... SELECT ... UPDATE ... COMMIT` driven from the application? What does a developer write instead?
2. Two transactions touch disjoint keys. The scheduler runs them in different orders on two replicas. Why is that not a divergence?
3. A transfer aborts for insufficient funds on one partition. How do the other partitions know to abort, with no vote?
4. Why does requesting every lock of a transaction at once, in log order, rule out deadlock? What changes if two partitions
   request in different orders (experiment 6)?
5. Where does Calvin still need consensus, and how often?
6. A transaction's write set depends on a value it reads. What does the client do, and when does that stop being a good idea?
7. A replica is down for an hour. What exactly does it do to catch up, and why does it need no help from the other replicas?
8. Where do a timestamp and a random number come from inside a transaction, if the procedure must be a pure function?

## What this does not do

* **The agreement on the log.** There is one `Vec` of transactions. Epoch replication across datacenters (Paxos or async) is not built.
* **Real concurrency.** The scheduler is single-threaded and picks a random ready transaction to model timing. It shows the order does
  not matter; it does not show throughput, and the message counts are counted, not sent.
* **Failure of a partition.** A partition that dies loses nothing here because nothing dies. The paper recovers from checkpoint plus log.
* **Disk and cache misses.** The paper's scheduler delays a transaction to prefetch cold data while earlier ones run; here all data is in memory.
* **Snapshot reads, secondary indexes, range locks.** Only point keys are locked, so range scans and phantoms are not modelled.
* **Latency.** Epoch length, agreement latency and queueing are not measured.
* **2PC is a formula.** Its message counts come from `4 * (participants - 1)`, not from a simulated protocol.
