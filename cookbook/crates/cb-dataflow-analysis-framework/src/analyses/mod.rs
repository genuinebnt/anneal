//! The six analyses, in the order of the header's table: forward and backward, may and must, then two lattices that
//! are not bit vectors.

mod const_prop; // 5. constant propagation
mod exprs; // 3 and 4. available and very busy expressions
mod liveness; // 2. live variables
mod reaching_defs; // 1. reaching definitions
mod sign; // 6. sign analysis

pub(crate) use const_prop::{ConstProp, Cp, CpEnv};
pub(crate) use exprs::{AvailExprs, ExprInfo, VeryBusy};
pub(crate) use liveness::{Liveness, mask};
pub(crate) use reaching_defs::ReachingDefs;
pub(crate) use sign::{Sign, SignEnv, sign_bit};
