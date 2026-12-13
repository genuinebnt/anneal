# Testing a replicated database (recipe 4208)

A linearizability checker, a seeded nemesis and a quorum register with two planted bugs. Everything is a pure function of a
seed, so a failure is a number that replays and shrinks.

Run: `cargo test --release -p cb-dbtest-distributed -- --nocapture`

Reading order: `src/history.rs` (what is recorded), `src/checker.rs` (the search and its referee), `src/cluster.rs` (the
system, the plan, the nemesis), `tests/distributed.rs`.

## What each test teaches

- **Known verdicts by hand.** Before trusting a checker, feed it histories whose answer you can see: a read after a finished
  write must see it, overlapping operations may go either way, a read must not go back to an old value (new/old inversion).
- **The checker against a brute-force referee.** 4000 random small histories, every permutation tried, verdicts must match.
  The test also asserts both verdicts occur often, because a generator that makes only legal histories proves nothing.
  This is the pattern for any clever algorithm: pair it with a slow, obviously correct one.
- **The correct cluster over 3000 seeds.** No failures, otherwise the harness is wrong, not the system.
- **Planted bugs.** `StaleLocalRead` (read from the local replica) and `WriteAckedByOne` (ack before the quorum has it) must
  each be found from a seed, replay identically, and shrink with `ddmin` to a plan that is 1-minimal (every item needed)
  and passes on the correct cluster. Both shrink to three items: an isolation, a write, a read.

## Why plans are data

The plan stores every random choice inside its items, so deleting an item does not shift later choices. The DST recipe
(`cb-deterministic-simulation-testing`) names this limit: with one generator driving the whole world, removing an event
shifts later draws. Choose which suits you: a world driven by one RNG is easier to write, a plan of data shrinks better.

## Real systems (from memory, UNVERIFIED)

- **Jepsen** runs real databases under a nemesis (partitions, clock skew, kills), records a history and checks it with
  Knossos (linearizability search, the same idea as `checker.rs`) or Elle (finds anomalies from transaction dependencies).
- **FoundationDB** runs the whole cluster in one simulated process with injected faults; TigerBeetle's VOPR does the same.
- **etcd** and **CockroachDB** run Jepsen-style and randomized tests in CI.
- Indeterminate operations (timeouts that may have happened) are modelled by Jepsen as "info" operations that may linearize
  at any point after their start. This recipe records only definite results.

## Questions

1. Add `NoWriteBack` (reads do not write back what they saw). Why can this not fail in this simulator, and what would you
   need to change (non atomic writes) to expose it?
2. Make the checker accept operations with no end (timeouts). Which line decides whether such an operation may go first?
3. The checker is exponential in the worst case. What bounds it here, and what does Elle do instead?

## What this does not do

One key, one register, atomic quorum writes, no real network. Run the full simulator for Raft in
`cb-deterministic-simulation-testing`; this recipe is the smaller version for learning the shape.
