//! PART A, POINTER SWIZZLING: a child reference in a B+tree node holds either a page id or a direct reference to the
//! frame that caches the child, so a hot traversal never touches a hash table.

pub(crate) mod hash_pool; // the baseline: hash table + CLOCK on every access
pub(crate) mod node; // swips, nodes, the disk, the bulk loader
pub(crate) mod swizzle_pool; // swizzling with a cooling FIFO
pub(crate) mod tree; // the Pool trait and the tree operations both pools share

pub use hash_pool::HashPool;
pub use node::{Disk, Node, Swip, build_tree};
pub use swizzle_pool::SwizzlePool;
pub use tree::{Pool, PoolStats, get, scan, update};
