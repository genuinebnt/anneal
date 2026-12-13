//! RECIPE 4109 (database): the log is the database, disaggregated log storage as in Aurora and Neon.
//! LEVEL: advanced
//! Use in: understanding why Aurora ships only redo records over the network, what "4 of 6" buys, how a database recovers in seconds
//! without replaying a log, and how a stale primary is stopped from writing.   Run: cargo run --release -p cb-disaggregated-log-storage
//!
//! WHAT: a storage volume of six segments in three zones and a compute node (the primary) that writes to it.
//! * `segment.rs`: one segment. It stores redo records (out of order, possibly twice), advances a Segment Complete LSN (SCL) over
//!   the gap-free prefix, builds any page as of any LSN by replaying the page's records on its newest image, coalesces images in the
//!   background, garbage collects below a floor, and refuses writers whose epoch is older than one it has seen.
//! * `volume.rs`: the protocol. A write is durable at 4 acks of 6. The Volume Complete LSN (VCL) is the gap-free durable prefix; the
//!   Volume Durable LSN (VDL) is the highest consistency point (CPL, the end of a mini-transaction) at or below it. Segments fill
//!   each other's gaps by gossip. Recovery reads three segments (3 + 4 > 6, so it must see every durable record), fixes the VDL,
//!   truncates what lies above it, bumps the epoch so the old primary can no longer reach a write quorum, and repairs.
//!
//! The records carry a non-idempotent `Add`, so any bug that applies a record twice or out of order changes a page, and the tests
//! compare every page at every LSN against an oracle that replays the acknowledged operations in order.
//!
//! COMMON USES: Amazon Aurora (MySQL and Postgres), Neon (safekeepers and pageservers), AlloyDB, Azure Hyperscale (Socrates), and
//! PolarDB all separate compute from a log-structured storage service built on this idea.
//! Read: https://www.amazon.science/publications/amazon-aurora-design-considerations-for-high-throughput-cloud-native-relational-databases
//! (Verbitski et al., SIGMOD 2017), https://neon.tech/docs/introduction/architecture-overview and
//! https://www.microsoft.com/en-us/research/publication/socrates-the-new-sql-server-in-the-cloud/
#![allow(clippy::doc_lazy_continuation)] // the header above is the page's text, kept as it was

pub mod segment;
pub mod volume;
