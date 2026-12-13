//! RECIPE 4208 (database testing): testing a replicated database. A history checker (linearizability), a nemesis that
//! partitions the cluster, a quorum register under test with two planted bugs, and a shrinker that cuts a failing plan down.
//!
//! The ideas are the ones Jepsen and FoundationDB use, at a size you can read in one sitting:
//!   1. Record a HISTORY of client operations: when each started, when it returned, what it saw.
//!   2. Check the history against a MODEL (here a register) with a linearizability checker.
//!   3. Make the plan (client operations plus faults) plain DATA fixed by a seed, so a failure replays and shrinks.
//!   4. TEST THE CHECKER too: against a brute-force referee, and against histories whose verdict you know by hand.
//!
//! Read in this order: `history` (the records), `checker` (the search), `cluster` (system under test and nemesis).

pub mod checker;
pub mod cluster;
pub mod history;
