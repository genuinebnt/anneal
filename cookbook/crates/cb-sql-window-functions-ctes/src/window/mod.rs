//! WINDOW FUNCTIONS: ranking, offsets, FIRST/LAST_VALUE and aggregates over a frame, with PARTITION BY and ORDER BY.

pub(crate) mod fast; // sort, partition, frame, evaluate
pub(crate) mod naive; // the reference, straight from the definition
mod segtree; // MIN/MAX over any range in O(log n)
pub(crate) mod spec; // keys, bounds, frames, specs, functions

pub use fast::window_fast;
pub use naive::window_naive;
pub use spec::{Bound, Frame, Mode, OrderKey, WFn, WindowSpec};
