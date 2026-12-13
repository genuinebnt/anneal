//! NUMA placement: what can be read, modelled and measured without a second NUMA node. `cluster` measures what stands in
//! for sockets on a machine with performance and efficiency clusters.

pub mod cluster;
pub mod delegate;
pub mod sim;
pub mod topology;
