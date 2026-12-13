//! The order of the items: one trait, `Seq`, implemented three ways. In every case the visible order is a pure function
//! of the set of nodes, so merge is set union.

use std::fmt::Debug;

use crate::codec::{R, W};
use crate::ids::{Id, Res, Rng};

pub(crate) trait Seq: Clone + Default + Debug + PartialEq {
    type Node: Clone + Debug;
    const NAME: &'static str;
    /// Local insert at a visible index; returns the node to broadcast.
    fn local_insert(&mut self, id: Id, idx: usize, rng: &mut Rng) -> Self::Node;
    /// Idempotent remote integrate (causal delivery guarantees the node's references exist).
    fn integrate(&mut self, n: &Self::Node);
    fn tombstone(&mut self, id: Id, dot: Id) -> bool;
    fn visible(&self) -> Vec<Id>;
    fn contains(&self, id: Id) -> bool;
    fn merge(&mut self, o: &Self);
    fn gc(&mut self, stable: &dyn Fn(Id) -> bool, barrier: bool) -> usize;
    fn total(&self) -> usize;
    fn encode(&self, w: &mut W);
    fn decode(r: &mut R) -> Res<Self>;
}

mod logoot; // Logoot/LSEQ position ids
mod tree; // RGA and Fugue on one tree type

pub(crate) use logoot::Logoot;
pub(crate) use tree::{Fugue, Rga};
