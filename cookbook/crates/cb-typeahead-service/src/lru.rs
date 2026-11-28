//! The LRU cache: an index-linked list in a Vec, O(1) get, put and evict, no unsafe and no Rc. `retain` drops just
//! the entries a change can affect.

use std::collections::HashMap;
use std::sync::Arc;

use crate::index::Hit;

const NIL: usize = usize::MAX;
pub(crate) type CKey = (String, usize);

struct Slot {
    key: CKey,
    val: Arc<Vec<Hit>>,
    prev: usize,
    next: usize,
}

/// LRU on an index-linked list in a Vec: O(1) get/put/evict, no unsafe, no Rc.
pub(crate) struct Lru {
    cap: usize,
    map: HashMap<CKey, usize>,
    slots: Vec<Slot>,
    free: Vec<usize>,
    head: usize,
    tail: usize,
}

impl Lru {
    pub(crate) fn new(cap: usize) -> Lru {
        Lru {
            cap,
            map: HashMap::new(),
            slots: Vec::new(),
            free: Vec::new(),
            head: NIL,
            tail: NIL,
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
    fn unlink(&mut self, i: usize) {
        let (p, n) = (self.slots[i].prev, self.slots[i].next);
        if p != NIL {
            self.slots[p].next = n;
        } else {
            self.head = n;
        }
        if n != NIL {
            self.slots[n].prev = p;
        } else {
            self.tail = p;
        }
    }
    fn push_front(&mut self, i: usize) {
        self.slots[i].prev = NIL;
        self.slots[i].next = self.head;
        if self.head != NIL {
            let h = self.head;
            self.slots[h].prev = i;
        }
        self.head = i;
        if self.tail == NIL {
            self.tail = i;
        }
    }
    pub(crate) fn get(&mut self, k: &CKey) -> Option<Arc<Vec<Hit>>> {
        let &i = self.map.get(k)?;
        self.unlink(i);
        self.push_front(i);
        Some(self.slots[i].val.clone())
    }
    pub(crate) fn put(&mut self, k: CKey, v: Arc<Vec<Hit>>) {
        if self.cap == 0 {
            return;
        }
        if let Some(&i) = self.map.get(&k) {
            self.slots[i].val = v;
            self.unlink(i);
            self.push_front(i);
            return;
        }
        if self.map.len() >= self.cap {
            let t = self.tail;
            self.remove_slot(t);
        }
        let slot = Slot {
            key: k.clone(),
            val: v,
            prev: NIL,
            next: NIL,
        };
        let i = match self.free.pop() {
            Some(i) => {
                self.slots[i] = slot;
                i
            }
            None => {
                self.slots.push(slot);
                self.slots.len() - 1
            }
        };
        self.map.insert(k, i);
        self.push_front(i);
    }
    fn remove_slot(&mut self, i: usize) {
        self.unlink(i);
        let key = self.slots[i].key.clone();
        self.map.remove(&key);
        self.slots[i].val = Arc::new(Vec::new());
        self.free.push(i);
    }
    /// Drops every entry for which `keep` is false; returns how many were dropped.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&CKey) -> bool) -> usize {
        let dead: Vec<usize> = self
            .map
            .iter()
            .filter(|(k, _)| !keep(k))
            .map(|(_, &i)| i)
            .collect();
        for &i in &dead {
            self.remove_slot(i);
        }
        dead.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(q: &str) -> CKey {
        (q.to_string(), 5)
    }

    #[test]
    fn retain_drops_only_the_entries_it_is_asked_to() {
        let mut lru = Lru::new(8);
        for q in ["ru", "rus", "py", "ja"] {
            lru.put(key(q), Arc::new(Vec::new()));
        }
        let dropped = lru.retain(|(q, _)| !q.starts_with('r'));
        assert_eq!((dropped, lru.len()), (2, 2));
        assert!(lru.get(&key("py")).is_some() && lru.get(&key("ru")).is_none());
        lru.put(key("ru"), Arc::new(Vec::new()));
        assert_eq!(lru.len(), 3, "a freed slot is reused");
    }

    #[test]
    fn a_cache_of_capacity_zero_stores_nothing() {
        let mut lru = Lru::new(0);
        lru.put(key("a"), Arc::new(Vec::new()));
        assert!(lru.get(&key("a")).is_none());
        assert_eq!(lru.len(), 0);
    }
}
