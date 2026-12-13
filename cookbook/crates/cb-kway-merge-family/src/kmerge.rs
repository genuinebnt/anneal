//! Part 2: a lazy `Iterator` adapter that merges k sorted iterators, generic over `Ord`.
//!
//! Ties go to the lower source index, because the index is part of the heap key. So the merge is stable: equal keys come
//! out in source order. Nothing is read before it is needed, so the sources may even be infinite.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

struct Entry<T>(T, usize);
impl<T: Ord> PartialEq for Entry<T> {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl<T: Ord> Eq for Entry<T> {}
impl<T: Ord> PartialOrd for Entry<T> {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl<T: Ord> Ord for Entry<T> {
    fn cmp(&self, o: &Self) -> Ordering {
        self.0.cmp(&o.0).then(self.1.cmp(&o.1)) // key first, then source index = stability
    }
}

/// Lazy k-way merge. Memory is O(k) no matter how long the sources are.
pub struct KMerge<I: Iterator>
where
    I::Item: Ord,
{
    iters: Vec<I>,
    heap: BinaryHeap<Reverse<Entry<I::Item>>>,
}

pub fn kmerge<I>(sources: impl IntoIterator<Item = I>) -> KMerge<I>
where
    I: Iterator,
    I::Item: Ord,
{
    let mut iters: Vec<I> = sources.into_iter().collect();
    let mut heap = BinaryHeap::new();
    for (i, it) in iters.iter_mut().enumerate() {
        if let Some(x) = it.next() {
            heap.push(Reverse(Entry(x, i)));
        }
    }
    KMerge { iters, heap }
}

impl<I: Iterator> Iterator for KMerge<I>
where
    I::Item: Ord,
{
    type Item = I::Item;
    fn next(&mut self) -> Option<I::Item> {
        let Reverse(Entry(item, s)) = self.heap.pop()?;
        if let Some(n) = self.iters[s].next() {
            self.heap.push(Reverse(Entry(n, s)));
        }
        Some(item)
    }
}

/// Key-only ordering with a payload: lets tests observe tie order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tagged {
    pub(crate) key: u32,
    pub(crate) tag: u32,
}

impl PartialEq for Tagged {
    fn eq(&self, o: &Self) -> bool {
        self.key == o.key
    }
}

impl Eq for Tagged {}
impl PartialOrd for Tagged {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Tagged {
    fn cmp(&self, o: &Self) -> Ordering {
        self.key.cmp(&o.key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_sources_and_empty_sources_merge_to_nothing() {
        assert_eq!(kmerge(Vec::<std::vec::IntoIter<u8>>::new()).count(), 0);
        assert_eq!(
            kmerge([Vec::<u8>::new().into_iter(), Vec::new().into_iter()]).count(),
            0
        );
    }

    #[test]
    fn tagged_compares_by_key_only() {
        let (a, b) = (Tagged { key: 3, tag: 0 }, Tagged { key: 3, tag: 1 });
        assert_eq!(a.cmp(&b), Ordering::Equal);
        assert!(a.tag != b.tag);
    }
}
