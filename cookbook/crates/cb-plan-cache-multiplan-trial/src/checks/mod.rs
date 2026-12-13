//! The checks, one public function per section of the demo. Each prints its section of the report and panics with
//! a clear message when something is wrong. The demo binary runs them all; `cargo test` runs each one as a test
//! (`tests/checks.rs`), where the printing is captured.

mod baselines; // section 4: baselines after a bad ANALYZE
mod caching; // sections 1 to 3: fingerprints, cache correctness, invalidation
mod hints; // section 7: hints
mod trial; // section 5: the multi-plan trial
mod udfs; // section 6: UDF strategies

pub use baselines::section_baselines;
pub use caching::{section_cache_correctness, section_fingerprints, section_invalidation};
pub use hints::section_hints;
pub use trial::section_trial;
pub use udfs::section_udf;
