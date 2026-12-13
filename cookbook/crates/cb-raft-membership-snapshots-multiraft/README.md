# cb-raft-membership-snapshots-multiraft

Basic Raft (elections, replication, commit) fits on one page. A database cannot run on that page alone. It must change who is in
the cluster while serving traffic, throw away a log that would otherwise grow forever, and spread a keyspace larger than one
machine over many Raft groups. This crate builds those three things, in a simulator that checks the safety rules after every
single event, and shows each rule failing when you switch it off.

It builds on `cb-raft-consensus` (recipe 400), which covers elections and the commit rule. Read that first if Figure 8 of the Raft
paper is not fresh.

## Run it

From the `cookbook/` folder:

```sh
cargo run --release -p cb-raft-membership-snapshots-multiraft    # five experiments, ends with "all assertions passed"
cargo test --release -p cb-raft-membership-snapshots-multiraft   # 13 tests, including 40 seeded chaos runs
```

## Reading order

| File | What it holds |
|---|---|
| `src/types.rs` | `Config` (voters plus outgoing voters), log entries, messages, the range state machine, the seeded generator. |
| `src/node.rs` | One replica of one group: elections, replication, joint changes, learners, compaction, InstallSnapshot. |
| `src/cluster.rs` | Stores that host many groups, the lossy network, crashes, partitions, the client, the invariant checker. |
| `src/scenarios.rs` | The experiments: the split-brain schedule, the returning removed node, the stale client, chaos. |
| `tests/` | `basics`, `safety`, `multiraft`, `chaos`. |

## Part 1: membership change by joint consensus

### Why the obvious way fails

A cluster of three, `{1,2,3}`, wants to become `{3,4,5}`. The obvious plan is to write the new configuration into the log and let
every node switch when it sees the entry. Nodes see the entry at different moments, so for a while some nodes follow the old
rule and some the new rule. If the two rules can each find a majority without sharing a node, two leaders can exist and both can
commit.

Here is the exact schedule, run by `scenarios::disjoint_majorities`:

```text
  start        voters {1,2,3}, store 3 is leader, stores 4 and 5 are spares
  step 1       cut the network: {1,2} | {3,4,5}
  step 2       store 3 appends the configuration {3,4,5} (direct switch: it takes effect on append)
  step 3       3 needs a majority of {3,4,5}: it has 3, 4, 5. Commits. Client write to 3 is acknowledged.
  step 4       stores 1 and 2 hear nothing from 3, time out and elect store 1 (a majority of {1,2,3} is 2).
  step 5       store 1 commits a different entry at the same index.
```

The checker, which looks at every node after every event, reports it:

```text
STATE MACHINE SAFETY: range 1 index 13: store 1 committed Noop@8, another committed Config(... voters: {3, 4, 5} ...)@7
```

Two replicas disagree about a committed entry. That is the failure Raft exists to prevent, caused by nothing but a membership
change.

### The joint configuration

The fix (Ongaro's thesis, chapter 4) is an intermediate configuration, `C(old,new)`, that both groups must agree to. While it is in
force, a decision needs a majority of the old voters AND a majority of the new voters. `Config::quorum` is two lines:

```rust
let majority = |set| !set.is_empty() && set.iter().filter(|i| ok(**i)).count() * 2 > set.len();
majority(&self.voters) && (self.outgoing.is_empty() || majority(&self.outgoing))
```

Take the schedule above. Store 3 appends `C(old={1,2,3}, new={3,4,5})`. To commit it, 3 needs two of `{1,2,3}`. It can reach only
itself. The entry never commits, 3 cannot acknowledge anything, and no second leader can appear because `{1,2}` and `{3,4,5}`
cannot each satisfy both majorities. `tests/safety.rs::joint_consensus_survives_the_same_schedule` runs it and the checker stays
silent.

A change then takes two committed entries. The leader appends `C(old,new)` and waits for it to commit. Then it appends the plain
`C(new)` (`Node::housekeeping`) and the change is finished. Between them the cluster can lose either side's minority and carry on.

### Rules that make it correct

| Rule | Where | What breaks without it |
|---|---|---|
| A configuration takes effect when appended, not when committed | `Node::config` reads the log's last config entry | A leader could not count the votes of its own change. |
| Only one change at a time | `propose_config` refuses until `config_committed()` | Two overlapping changes can again produce disjoint majorities. |
| The leader must have committed an entry of its own term | `propose_config` checks `term_at(commit) == term` | A new leader may not know whether the last change committed. The no-op a leader appends on election supplies this. |
| New nodes join as learners first | `add_learner`, `Cluster::change_config` | See below. |
| A leader that leaves the cluster steps down after `C(new)` commits | `apply` | It would lead a group it is not in. |

`tests/multiraft.rs::one_change_at_a_time_and_only_after_committing_in_the_term` pins the first and third rows.

### Learners: add before you count

If a new empty node is made a voter at once, the cluster has one more member to wait for and that member has nothing. In a
3-voter cluster that adds a fourth, the majority becomes 3, and until the newcomer catches up every commit needs it. A slow copy
of 50 GB stalls the cluster. So the leader first replicates to the newcomer without counting it (`learners`), and
`Cluster::change_config` waits until `matched + 3 >= last_index` before proposing the change.

### Aside: removed nodes and leader stickiness

A node that was removed may never hear the new configuration, because the leader stops contacting it. It still believes it is a
voter, times out, and starts elections with a higher term each time. A higher term in a vote request makes every node, leader
included, step down. One forgotten machine can keep a healthy cluster leaderless.

The cure is a rule on the voter's side: ignore a vote request while a leader was heard from within the minimum election
timeout (`Opts::sticky`, `Node::handle`). `scenarios::removed_node_returns` removes a node behind a partition, lets it campaign
for 400 ticks, reconnects it, and compares the leader's term:

```text
with stickiness   : leader term 6 -> 6
without stickiness: leader term 6 -> no leader     (the stranger keeps knocking the leader over)
```

Production systems add PreVote (a candidate first asks "would you vote for me" without raising its term), which also covers a
node that rejoins after a partition. This crate has the stickiness half only.

### Aside: a blank replica must not vote

A store that has just been added, or was removed and wiped, has an empty log. To such a node every candidate looks up to date.
If it votes, two old members that never learned of their removal can elect a leader together with its vote, and that leader
lacks committed entries (the checker reports `LEADER COMPLETENESS`). So a replica with no snapshot and no log refuses to vote
(`Node::is_blank`) until the leader's snapshot makes it real. The bug was found by chaos seed 1 while writing this crate.

## Part 2: log compaction and InstallSnapshot

A log that only grows is a disk-full outage on a timer. Each replica, whenever `applied - snapshot.index >= snap_threshold`,
copies its state machine into a `Snapshot { index, term, config, start, end, data }` and deletes the log up to `index`
(`Node::maybe_compact`). The snapshot carries the term of the entry at `index` (the next AppendEntries needs it for its
consistency check) and the configuration in force there (the log entry that held it is gone).

A follower that falls behind the leader's snapshot cannot be served from the log. The leader notices because
`next_index <= snapshot.index` and sends the snapshot (`send_append`). The follower (`on_snapshot`):

1. ignores it if it already committed past it;
2. keeps its own log suffix if it holds the entry at the snapshot index with the same term, because that suffix is still valid;
3. otherwise throws the log away;
4. replaces its state machine, commit index and applied index with the snapshot's.

`tests/basics.rs::a_crashed_follower_catches_up_from_a_snapshot` crashes a follower, writes 60 keys through a threshold of 16, restarts it, and
asserts that a snapshot message was sent, installed, and that the follower ends with all 60 keys.

### Worked example: indexes after compaction

```text
 leader log before:   snapshot@26   entries 27 28 29 ... 38
 applied = 38, threshold = 16   (38 - 26 >= 16)
 leader log after:    snapshot@38   (no entries)

 follower A is at 37     next = 38, and 38 <= snapshot.index (38)          -> send the snapshot
 follower B is at 38     next = 39, above the snapshot                      -> ordinary AppendEntries,
                          prev = 38 with the term taken from the snapshot
```

The second case is why a snapshot stores its term: `term_at(snapshot.index)` must still answer.

## Part 3: multi-Raft and range sharding

One Raft group replicates one log, so it scales to one machine's throughput. To scale further a database cuts its keyspace into
ranges and runs a separate Raft group for each (CockroachDB's ranges, TiKV's regions). A machine is a **store** that hosts one
replica of many ranges. In this crate `Cluster.stores[id].groups[range]` is that map, and every message carries its range id.

### A split is a log entry

To cut range 1 at key 20, the leader proposes `Split { at: 20, right: 2 }` like any command. It commits, and every replica
applies it at the same log position:

```rust
let data = self.sm.data.split_off(&at);   // keys >= 20 leave this replica's state machine
self.sm.end = at;                          // this range now owns [0, 20)
self.events.push(Event::Split { right, start: at, end, data, config });
```

The store creates a replica of range 2 from those keys, with the same voters. No coordination between replicas is needed, because
the log has already ordered the split against every write.

### The range check runs at apply time

A client looks up "key 30 is in range 1" and sends the write. Meanwhile the split commits. The write is now in range 1's log after
the split, for a key range 1 no longer owns. Checking at propose time cannot catch this, because the leader had not applied the
split when it accepted the write. So `Sm::put` checks ownership when the entry is applied, at a fixed position all replicas
share. Every replica refuses it the same way, and the client gets `WrongRange` and looks the key up again.
`tests/safety.rs::a_stale_write_is_refused_where_every_replica_agrees` does this:

```text
 40 keys written, then split at 20 -> ranges (1, [0,20)) and (2, [20, MAX))
 stale write of key 30 to range 1's old leader : WrongRange   (key 30 still holds 30)
 the same write through a fresh lookup         : Acked        (key 30 now holds 31)
```

### Why a new range starts at index 10

A replica of the new range that was down during the split never ran the `Split` entry. When range 2's leader talks to it, the
newcomer is blank. If the right-hand range's log began at index 0, the leader would stream entries from index 1 and the blank
replica would apply them to an empty state machine, missing the keys the split handed over.

So a split-created range does not start empty. It starts from a snapshot at `INIT_INDEX = 10` holding the right-hand keys. A blank
replica has last index 0, below 10, so the leader MUST send it a snapshot. (CockroachDB uses the same trick with
`RaftInitialLogIndex`; I recall the value 10 but did not check the source here.) Range 1 uses it too.
`tests/multiraft.rs::a_replica_that_was_down_for_a_split_gets_both_halves_from_snapshots` crashes a replica, splits, writes enough
to compact both ranges past the split, restarts it, and expects both ranges to arrive by snapshot, identical to the leaders'.

### Moving a range

Rebalancing is a membership change on that range's group alone. `tests/multiraft.rs::a_range_moves_to_other_stores_while_its_neighbour_stays` splits at 50
and moves the right half from stores `{1,2,3}` to `{4,5,6}` while the left half stays and keeps accepting writes.
The learner, joint and snapshot machinery above does the whole job.

## Part 4: the checker and the chaos runs

`Cluster::check` runs after every delivered message and every tick, and records any violation:

| Invariant | Meaning |
|---|---|
| Election safety | At most one leader per (range, term). |
| State machine safety | Once an entry is committed at an index on any replica, every replica commits the same entry there. |
| Leader completeness | A newly elected leader's log holds every entry committed so far. |
| Log matching (every 20 ticks) | If two logs agree on an entry's term at an index, they agree on the entry and on everything before it. |
| Replica agreement | Two replicas that applied the same prefix of one range hold the same keys and bounds. |

`scenarios::chaos` runs 150 random operations on six stores with 3% message loss: writes, one store crash at a time, single-store
partitions, splits at random keys and replica moves. It then heals, restarts everything and demands that every range has a leader
and that every acknowledged write is readable (a write that timed out may or may not be there, and the ledger allows either).
Forty seeds pass with zero violations. The runs sent about 650,000 messages and 315 splits.

## Break it yourself

Each of these is a one-line change. Make it, run `cargo test --release -p cb-raft-membership-snapshots-multiraft`, and see which
test fails. I made each change and saw the failure listed.

| Change | Where | What fails |
|---|---|---|
| `joint: false` in the options | `Opts::default()` | `joint_consensus_survives_the_same_schedule` reports a state machine safety violation. |
| Let a blank replica vote: delete `!self.is_blank() &&` | `Node::handle`, `Msg::Vote` | The chaos test fails (leader completeness or divergence). |
| Skip the range check: change `if !self.owns(key)` to `if false` | `Sm::put` | The stale write is acknowledged and replicas disagree; chaos fails. |
| `INIT_INDEX = 0` | `node.rs` | A blank replica is indistinguishable from an initial one; almost every test fails. |
| Delete a learner when it applies a config that excludes it: drop `&& self.config_at(i - 1).contains(self.id)` | `Node::apply` | New members are deleted while they catch up; chaos seed 18 loses its leader for good. |
| `sticky: false` | `removed_node_returns` | The leader's term jumps or the cluster has no leader. |

What I did **not** find: letting the leader commit an entry of an older term by counting replicas (`if self.term_at(n) == Some(self.term)`
in `advance_commit`) did not fail any test here. That is the rule behind Figure 8 of the paper (recipe 400 explains it). This crate's
random runs do not reach the schedule that needs it, so treat that line as untested here.

## Real systems, mapped

| Idea | Here | In real systems |
|---|---|---|
| Joint consensus | `Config { voters, outgoing }`, `propose_config`, `housekeeping` | etcd/raft `ConfChangeV2` with joint states and optional auto-leave; CockroachDB and TiKV run on that library or a port of it. |
| Learners | `add_learner` | etcd learner members; TiKV learner peers; CockroachDB learner replicas. |
| Snapshot and compaction | `maybe_compact`, `on_snapshot` | etcd snapshots and `raft_log_gc`; RocksDB checkpoints and Raft log truncation in TiKV and CockroachDB. |
| Range or region | `Sm { start, end, data }`, one group per range | CockroachDB range; TiKV region; YugabyteDB tablet. |
| Split as a log command | `Payload::Split` | TiKV splits through an admin command in the region's log; CockroachDB through a split trigger on the range. |
| Stale routing refused at apply | `Sm::put` | Both systems attach a range version (epoch) to requests and refuse the stale ones. |
| Initial log index above 0 | `INIT_INDEX` | CockroachDB's initial index and term for new ranges (value recalled, not verified here). |
| Stickiness and PreVote | `Opts::sticky` | etcd `CheckQuorum` and `PreVote`; TiKV enables PreVote. |

I wrote the right-hand column from memory. The containers this was built in cannot reach those projects' documentation, so
treat the names as pointers to read, not as quotations.

## Questions you should now be able to answer

1. Why does switching a cluster from `{1,2,3}` to `{3,4,5}` in one step risk two leaders? Give the schedule.
2. What does a joint configuration require for a commit, and why can it not produce two disjoint majorities?
3. Why must a new leader have committed an entry of its own term before it proposes a configuration change?
4. Why add a node as a learner before making it a voter?
5. A removed node keeps campaigning. What does it do to the cluster, and what two mechanisms stop it?
6. What does a snapshot hold besides the state, and why does each field need to be there?
7. A follower holds the entry at the snapshot's index with the right term. Should it discard its log? Why not?
8. How does a split commit atomically across replicas without any extra coordination?
9. Why is the range-ownership check done when applying a write, not when accepting it?
10. A replica missed a split. How does it end up with the right half's data?
11. Why must a blank replica refuse to vote?
12. How would you move one range from three machines to three others with no downtime?

## What this does not do

- Reads. There is no ReadIndex or lease read, so a client reads the leader's state directly after the cluster is quiet.
- Pre-vote, check-quorum, or leader transfer other than the test hook `Cluster::campaign`.
- Persistence to a real disk: the "persistent" fields survive a simulated crash because the simulator keeps them; recipe 4102
  tests real crash behaviour.
- A routing table. Clients find a range by asking the leaders, where real systems keep a meta range and cache it.
- Range merges, and splits that must also move a lock or transaction table; and multi-range transactions (see the Percolator,
  Spanner and CockroachDB recipes).
- Removed nodes learn of their removal only if they hear the committing entry; others stay as stale groups and are ignored.
