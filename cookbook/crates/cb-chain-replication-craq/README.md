# cb-chain-replication-craq

Replicating a key-value store across several machines raises two questions: how do the replicas stay identical, and which of them may
answer a read? The usual answers pull in different directions. Quorum systems let any replica answer but need agreement rules to be
correct. Primary-backup keeps replicas identical but sends every read to the primary, which becomes the bottleneck.

**Chain replication** (van Renesse and Schneider, OSDI 2004) arranges the replicas in a line, *head* to *tail*. A write enters at the
head and is forwarded node to node. When it reaches the tail it is committed, and an acknowledgement travels back to the head. Reads go
to the tail. Because the tail has only ever seen writes that every other replica already holds, anything the tail returns is durable on all
of them, and the whole system is linearizable with very simple recovery rules.

The weakness is the one primary-backup has: all reads hit one node. **CRAQ** (Terrace and Freedman, USENIX ATC 2009) keeps the chain and
lets *every* node answer reads. A node that holds a single, committed version answers from its own memory. A node that holds a version
it does not yet know is committed asks the tail which version is, and answers with that. This crate builds both, runs them as a
message-level simulation with random delivery and random failures, and checks every history with a linearizability checker.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-chain-replication-craq    # five experiments, ending in "all assertions passed"
cargo test --release -p cb-chain-replication-craq   # 22 tests, about 8 seconds
```

## Reading order

| File | What it holds |
|---|---|
| `src/cluster.rs` | `Cluster`: nodes with per-key version lists, FIFO links with random delivery, `write` and `read`, the master's `fail` and `join`, and `Mode` (`Classic`, `Craq`, `DirtyLocal`). |
| `src/check.rs` | `check_linearizable`: the Wing and Gong search for single-register histories, with optional unfinished writes. |
| `tests/chain.rs` | 22 tests: five for the checker, protocol steps, failure of each role, joins, and random search with failures. |

## Part 1: the protocol

Every node keeps, per key, a list of **versions** (a number, a value) and the number of the newest version it knows to be *committed*
(`clean`). A version newer than `clean` is **dirty**: this node has it, but it does not know that the tail does too.

* **Write.** The client sends it to the head, which gives it the next version number for that key (the number is per key, and only the
  head assigns it) and forwards it down the chain. Each node appends the version and forwards. The tail marks the version committed,
  answers the client, and sends an acknowledgement back. Each node that receives the acknowledgement sets `clean` to that version and
  discards older ones.
* **Read in `Classic`.** The client asks the tail, which returns its newest version. Everything the tail holds is committed.
* **Read in `Craq`.** The client asks any node. If the node's newest version is clean, it returns it. If it is dirty, the node sends a
  *version query* to the tail, which answers with its committed version number; the node returns the value of that version.

Here is one write travelling a four-node chain (experiment 1; `*` marks a dirty copy):

```
  invoked                                      n0=-  n1=-  n2=-  n3=-
  client -> head                               n0=100*  n1=-  n2=-  n3=-
  head -> n1                                   n0=100*  n1=100*  n2=-  n3=-
  n1 -> n2                                     n0=100*  n1=100*  n2=100*  n3=-
  n2 -> tail: tail commits, ack starts back    n0=100*  n1=100*  n2=100*  n3=100
  ack reaches n2                               n0=100*  n1=100*  n2=100  n3=100
  ack reaches n1                               n0=100*  n1=100  n2=100  n3=100
  ack reaches head                             n0=100  n1=100  n2=100  n3=100
```

Three things are visible here.

1. **The client is answered when the tail commits**, which is before any acknowledgement reaches the other nodes. At that moment three of
   the four nodes are dirty. This is why a CRAQ node cannot trust its own newest version: the write is already complete from the client's
   point of view while the node still thinks it is pending.
2. **The window in which a node is dirty is one round trip long**, from the write passing it to the acknowledgement coming back. A node
   that is dirty for a short time and read rarely hardly ever needs to ask.
3. **The tail is never dirty**, so reading at the tail never asks anyone.

## Part 2: why a read at a dirty node asks the tail, worked out

Take the chain n0-n1-n2-n3. The key holds `10` everywhere, committed. A client writes `20`. The write reaches n0, n1 and n2 and not yet
the tail (experiment 2):

```
  write 20 has reached n0, n1, n2              n0=20*  n1=20*  n2=20*  n3=10
```

A client reads at n1. n1's newest version is `20` and it is dirty. Three possible answers:

| n1 answers | What can go wrong |
|---|---|
| `20` | The tail does not hold `20`, so the write has not completed. A second client who reads at n3 right afterwards gets `10`. The first client saw the new value and the second, who started later, saw the old one: a history no single order explains. The checker finds this (experiment 5, `DirtyLocal`). |
| `10` (its previous version, with no question asked) | Possible only if n1 kept it, but n1 cannot know whether `20` has committed by now. If it has, and the write was already answered to a client, a later read returning `10` is stale. |
| whatever the tail says is committed | Correct. The tail commits in the order of the chain, so its answer is a version that exists everywhere upstream. |

n1 therefore asks. The query reaches the tail, which has not yet seen `20`, and answers *version 1*. n1 returns the value of version 1,
which is `10`. After the write commits the same read returns `20` with no question asked: n1 is clean again.

```
  read at n1 (dirty) asked the tail (1 version query) and returned Some(10)
  after the write commits, the same read returns Some(20) with no query (1 total)
```

The version query is tiny (a key and a number) and does not read the value at the tail, so even the dirty case costs much less than
sending the read to the tail. It is also the only point where CRAQ's read path touches another node, which is why it still scales.

One detail: when the reply arrives, the node looks up the version the tail named. It might have been discarded if a newer commit's
acknowledgement arrived in between. Then the node returns its newest clean version, which is at least as new and has also committed. A test
(`ack drops the committed version itself`, below) shows what happens if that retention is wrong.

## Part 3: who serves the reads

Experiment 3 sends a mixed workload (4000 operations, 20 keys, 5 nodes) in `Classic` and in `Craq`, with 1%, 10% and 50% writes:

```
mode     writes      queries      reads served per node      busiest
Classic  1%                0         [0, 0, 0, 0, 3966]         100%
Classic  10%               0         [0, 0, 0, 0, 3599]         100%
Classic  50%               0         [0, 0, 0, 0, 2032]         100%
Craq     1%                1  [795, 795, 793, 792, 791]          20%
Craq     10%              34  [720, 729, 716, 714, 720]          20%
Craq     50%            1541  [415, 401, 376, 431, 409]          21%
```

* In `Classic` the tail answers every read, so adding replicas adds durability and no read capacity.
* In `Craq` each of five nodes answers about a fifth. With 5 nodes the busiest node's share falls from 100% to about 20%, which is
  five times the read throughput if reads are the bottleneck.
* The `queries` column is the price. At 1% writes a version query is almost never needed (1 in about 3960 reads). At 50% writes about three reads
  in four need one, so each of those is an extra round trip to the tail. The simulator delivers only three messages per client operation, so
  many writes are in flight at once and the dirty window is long; a faster network relative to the clients would show fewer queries. The tail's work is small, but a write-heavy workload gives CRAQ
  little over the classic design; the paper's own advice is that CRAQ shines for read-mostly workloads.

These counts are *reads served*, not a throughput measurement: the simulator has no clock, so it shows who does the work, not how fast.

## Part 4: failures

The **master** (a coordination service such as ZooKeeper in the paper, assumed reliable here and not implemented) notices a dead
node, removes it from the chain, and tells its neighbours. Messages in flight to or from the dead node are lost (here: its link queues are
dropped, so no message from a dead node can arrive late; a real network needs configuration epochs to get this property). The
survivors then repair the gap by rules that depend on where the node stood.

| Node that died | What the survivors do |
|---|---|
| **Middle** | Its predecessor `p` has a new successor `s`. `p` resends every version it holds that is not committed. `s` ignores versions it already has. If `s` already knows one is committed, `s` sends the acknowledgement again, because the acknowledgement path through the dead node may have been lost. |
| **Tail** | Its predecessor becomes the tail. Nothing is downstream of it now, so it commits every version it holds: it answers the clients waiting for those writes and sends acknowledgements back. |
| **Head** | The next node becomes the head and continues the version numbers from the newest it has seen. A write that was still on its way to the old head is lost; the client never got an answer and retries. |

In every case any reads that were waiting for the old tail's version reply are asked again of the new tail.

A worked example for the middle case (the test `a_lost_acknowledgement_is_regenerated`): chain n0-n1-n2-n3, one write. The write commits at
n3. n2 receives the acknowledgement, becomes clean, and sends one to n1. At that moment n1 dies and the message is lost. n0 still holds
the version as dirty and would stay so forever. After the reconfiguration n0's successor is n2. n0 resends the version, n2 sees it already
committed, and answers with the acknowledgement. n0 becomes clean. Without that rule (the third row of the table below) the test fails.

**A join** adds a node at the tail. It receives a copy of the old tail's state (instantaneous here; the paper streams it while writes
continue), and the old tail starts forwarding to it. Writes still in flight to the old tail arrive after the join, are forwarded and committed
at the new tail. A version query that arrives at a node that is no longer the tail is passed on to the real one.

Experiment 4 kills a head, a middle node and a tail in the middle of a workload:

```
  lose the head   chain [1, 2, 3, 4]: 57/80 operations completed, linearizable true, replicas identical true
  lose the middle chain [0, 1, 3, 4]: 79/80 operations completed, linearizable true, replicas identical true
  lose the tail   chain [0, 1, 2, 3]: 80/80 operations completed, linearizable true, replicas identical true
```

Operations that do not complete are those that were queued for the dead node. They are not errors: the checker treats an unfinished write
as one that may or may not have happened, and the client retries.

## Part 5: how the protocol is tested

Examples would not find a protocol bug here, because the bugs are in interleavings. The tests instead generate a random workload (writes
and reads at random nodes, with random delivery order, and in some tests random node failures and joins), then give the **history** to a
checker.

A history is a list of operations with their invocation and response times. It is *linearizable* if the operations can be put in one order
that respects real time (if A responded before B began, A comes first) and in which every read returns the latest earlier write. The
checker (`check.rs`) searches for such an order depth first, remembering states it has already failed from. It is exponential in the
number of concurrent operations, which is why each test uses two keys and about 36 operations, and why it checks each key separately.

The checker has its own tests, because a checker that accepts everything proves nothing:

| History | Verdict |
|---|---|
| write, then read of that value | accepted |
| read overlapping a write returns either value | accepted |
| write finished, then a read that starts later returns nothing | rejected |
| read returns the new value and finishes; a read that started after it returns the old one | rejected (new-then-old) |
| unfinished write, read sees it, later read does not | rejected: once seen, it stays seen |

`DirtyLocal` is the protocol with the version query removed. In 150 random schedules of experiment 5, 51 histories are not
linearizable, and the first is found at seed 1:

```
  Classic     150 random schedules with failures: 0 not linearizable
  Craq        150 random schedules with failures: 0 not linearizable
  DirtyLocal  150 random schedules: 51 not linearizable (first: seed 1)
```

## Asides

**Linearizable versus the weaker choice CRAQ also offers.** The paper lets a client ask for *eventual* reads that return the node's newest
version without the query (and bounded staleness reads). That is `DirtyLocal`, and it is allowed only because the client asked.

**Why version numbers per key and not per chain.** A per-key number is enough to order the writes to that key, and the head, as the only
assigner, never races. A new head after a failure continues from the newest version it has seen. This is safe because any version beyond
that was held by no survivor, so nobody can have observed it.

**Why the tail answers clients.** Committing is the moment the write becomes durable at every replica. Answering earlier, at the head, would
tell a client a write is done while the tail could still return the old value (the "write answered at the head" row below).

**Throughput of writes.** Every write passes through every node, so write throughput is that of one node, and write latency grows with the
chain's length. CRAQ and chain replication spend write latency to buy read throughput and simple recovery. Many systems split data over many
chains (each key range gets its own chain, with the nodes arranged so that each machine is the head of one chain, a middle of another
and the tail of a third) to spread the write load. This recipe builds one chain.

**Why messages from dead nodes are dropped.** If a node declared dead could still deliver an old write, a stale message could reach a
chain that has already moved on. Real systems give every configuration a number and discard messages from an older one.

## Real systems, mapped

Everything in this table is from memory and **UNVERIFIED** against the sources, since the container reads only this repository.

| This recipe | In the papers and systems |
|---|---|
| `Cluster::write`, `Msg::Write`, `Msg::Ack` | Chain replication's `update` and `ack`; "sent" list of each node. |
| Tail answers clients, `Mode::Classic` | The OSDI 2004 design: queries and update replies both go through the tail. |
| `Mode::Craq`, `VerQuery` and `VerReply` | CRAQ's apportioned queries: clean/dirty object versions and a version query to the tail. |
| `Cluster::fail` | Chain reconfiguration by a master: failure of head, middle or tail, with the predecessor's resend and the tail's takeover. |
| `Cluster::join` | Adding a replica at the tail, with state transfer. |
| The `master` as methods on `Cluster` | A coordination service such as ZooKeeper or Chubby. |
| Per-key versions | CRAQ's object versions; its sub-chains and multi-key transactions are in the paper but not here. |
| Not here | Multiple chains and consistent hashing, geo-aware chain placement, the wide-area read optimisation, multi-key operations, configuration epochs, state transfer during writes. |

Systems built on chain replication or its lineage include FAWN-KV, Hibari and Azure's stream storage layer (UNVERIFIED how closely each follows
the protocol).

## Break it yourself

Each row is one edit to `src/cluster.rs`, then `cargo test --release --no-fail-fast`. Every edit was run and reverted (the files were
diffed against a saved copy afterwards). Two edits were not caught on the first try, and a test was added for each; both rows now show
the test that catches them.

| Edit | Tests that fail |
|---|---|
| No resend of uncommitted versions after a reconfiguration | `losing_a_middle_node_is_repaired_by_resending` |
| The new tail does not commit what it holds | `craq_is_linearizable_through_failures_and_joins` (a write that only reached the old tail's predecessor never completes or is lost) |
| A duplicate write already known committed is not acknowledged again | `a_lost_acknowledgement_is_regenerated` (added after this edit survived) |
| Acknowledgements are not forwarded toward the head | 5: nodes stay dirty forever |
| The write is answered at the head, before the tail commits | 5: both linearizability suites and `nodes_are_dirty_while_the_write_is_in_flight` |
| Reads waiting for the old tail are not asked again after a failure | `a_read_waiting_for_a_failed_tail_is_asked_again` (added after this edit survived) |
| An acknowledgement discards the committed version itself (`>` instead of `>=`) | 9 tests: the version reply cannot find its version |
| A dirty node answers from its newest version without asking | 3: the read test and both CRAQ suites |
| The version reply is ignored and the newest version returned | the two CRAQ linearizability suites |
| The head numbers versions from `clean + 1` instead of `latest + 1` | 4 tests: versions collide |
| `join` copies no state to the new node | the two linearizability suites that include failures and joins |

## Questions you should now be able to answer

1. Why is a read at the tail always safe, and what must be true of every node upstream of it?
2. A CRAQ node holds a dirty version and a client reads. What does it do, and what does the answer cost?
3. The client has just been told its write succeeded. Which nodes may still be dirty, and why does that not break a read at one of them?
4. The node after a failed middle node never got an acknowledgement. Which message regenerates it, and from whom?
5. The tail fails with writes it never committed sitting on its predecessor. What does the predecessor do on becoming the tail?
6. Why is the head, not the tail, the one that assigns version numbers? What happens to a version that only the old head had?
7. Reads get five times faster with five nodes at 1% writes. What happens to that factor as the write fraction grows, and why?
8. What does it mean that a checker "accepts an unfinished write as optional", and why must it?

## What this does not do

* **Multiple chains.** Everything lives on one chain, so write throughput is one node's.
* **The master.** `fail` and `join` are method calls; no failure detector, no agreement on who the master is, no configuration numbers.
* **Network faults other than crashes.** Messages are lost only with their crashed endpoint, never reordered within a link, duplicated or
  delayed past a reconfiguration; no partitions, no slow nodes.
* **Online state transfer.** A joining node gets its state in one instant.
* **Real concurrency, timing or throughput.** One thread; the counts show who does the work and not how long it takes.
* **Multi-key operations, sub-chains, CRAQ's eventual or bounded reads.** Only single-key linearizable reads and writes.
* **Durability.** A node that crashes loses its memory; nothing is written to disk.
