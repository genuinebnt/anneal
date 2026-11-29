//! The B+tree pages and the disk they live on.
//!
//! A child reference is a [`Swip`]: one word that holds EITHER the child's page id (unswizzled) OR, with the top bit
//! set, the index of the frame that caches it (swizzled). [`Disk::write`] refuses a page that still holds a swizzled
//! swip, because a memory reference must never be persisted. [`build_tree`] bulk-loads keys 0, 2, 4, ...

/// Children per inner node.
const FANOUT: usize = 32;
/// Keys per leaf.
const LEAF_CAP: usize = 32;
const TAG: u64 = 1 << 63;

/// A child reference: a page id, or (top bit set) the frame that caches the child.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Swip(u64);
/// What a [`Swip`] points at.
pub(crate) enum Target {
    /// Swizzled: the index of the frame that caches the child.
    Frame(usize),
    /// Unswizzled: the child's page id on disk.
    Page(u64),
}
impl Swip {
    pub(crate) fn page(pid: u64) -> Swip {
        debug_assert!(pid & TAG == 0);
        Swip(pid)
    }
    pub(crate) fn frame(f: usize) -> Swip {
        Swip(f as u64 | TAG)
    }
    pub(crate) fn get(self) -> Target {
        if self.0 & TAG != 0 {
            Target::Frame((self.0 & !TAG) as usize)
        } else {
            Target::Page(self.0)
        }
    }
    pub(crate) fn is_swizzled(self) -> bool {
        self.0 & TAG != 0
    }
}

/// A B+tree page.
#[derive(Clone, Debug)]
pub enum Node {
    /// `keys[i]` is the smallest key reachable through `children[i + 1]`.
    Inner { keys: Vec<u64>, children: Vec<Swip> },
    /// Sorted keys and their values.
    Leaf { keys: Vec<u64>, vals: Vec<u64> },
}

/// The pages on "disk", with read and write counters.
pub struct Disk {
    pub(crate) pages: Vec<Node>,
    reads: u64,
    pub(crate) writes: u64,
}
impl Disk {
    pub(crate) fn read(&mut self, pid: u64) -> Node {
        self.reads += 1;
        self.pages[pid as usize].clone()
    }
    pub(crate) fn write(&mut self, pid: u64, n: &Node) {
        if let Node::Inner { children, .. } = n {
            assert!(
                children.iter().all(|c| !c.is_swizzled()),
                "a memory reference would be persisted in page {pid}"
            );
        }
        self.writes += 1;
        self.pages[pid as usize] = n.clone();
    }
}

/// Bulk load keys 0, 2, 4, .. (odd keys are guaranteed misses). Returns the disk and the root page id.
pub fn build_tree(n: u64) -> (Disk, u64) {
    let mut pages: Vec<Node> = vec![];
    let mut level: Vec<(u64, u64)> = vec![]; // (smallest key, pid)
    for chunk in (0..n).collect::<Vec<_>>().chunks(LEAF_CAP) {
        level.push((chunk[0] * 2, pages.len() as u64));
        pages.push(Node::Leaf {
            keys: chunk.iter().map(|i| i * 2).collect(),
            vals: chunk.iter().map(|i| i * 10).collect(),
        });
    }
    while level.len() > 1 {
        let mut up = vec![];
        for chunk in level.chunks(FANOUT) {
            up.push((chunk[0].0, pages.len() as u64));
            pages.push(Node::Inner {
                keys: chunk[1..].iter().map(|c| c.0).collect(),
                children: chunk.iter().map(|c| Swip::page(c.1)).collect(),
            });
        }
        level = up;
    }
    let root = level[0].1;
    (
        Disk {
            pages,
            reads: 0,
            writes: 0,
        },
        root,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swip_holds_either_a_page_id_or_a_frame() {
        assert!(matches!(Swip::page(41).get(), Target::Page(41)));
        assert!(matches!(Swip::frame(7).get(), Target::Frame(7)));
        assert!(Swip::frame(0).is_swizzled() && !Swip::page(0).is_swizzled());
    }

    #[test]
    #[should_panic(expected = "a memory reference would be persisted")]
    fn the_disk_refuses_a_swizzled_swip() {
        let (mut disk, root) = build_tree(100);
        let node = Node::Inner {
            keys: vec![],
            children: vec![Swip::frame(3)],
        };
        disk.write(root, &node);
    }

    #[test]
    fn the_bulk_loader_stores_even_keys_with_ten_times_their_index() {
        let (mut disk, root) = build_tree(LEAF_CAP as u64 * FANOUT as u64 + 1);
        let Node::Inner { children, .. } = disk.read(root) else {
            panic!("two levels")
        };
        assert_eq!(
            children.len(),
            2,
            "1025 keys: 33 leaves, two inner nodes, one root"
        );
        let Node::Leaf { keys, vals } = disk.read(0) else {
            panic!("page 0 is the first leaf")
        };
        assert_eq!((keys[3], vals[3]), (6, 30));
    }
}
