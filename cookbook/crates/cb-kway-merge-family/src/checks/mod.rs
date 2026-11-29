//! The checks. The binary runs them all, in the order of the old single file, printing a line per part. `cargo test`
//! runs them too (`tests/checks.rs`). One seeded generator is threaded through every part, so the parts run in order
//! through [`run_through`], and a failed check panics with a message that names the merge.

mod applications; // part 3: external sort, LSM compaction, linked lists
mod classics; // part 4: the interview classics
mod merges; // parts 1 and 2: heap vs loser tree, the lazy adapter
mod two_way; // part 5: galloping, branchless, merge path

/// Random instances per check, as in the old file.
const N: usize = 2000;

/// The comparison counts the binary prints. A part that did not run leaves its fields at zero.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Counts {
    /// Part 1: total comparisons of the heap merge over the random instances.
    pub heap: u64,
    /// Part 1: total comparisons of the loser tree over the same instances.
    pub loser: u64,
    /// Part 1: heap comparisons on the large instance (k = 64, 32000 keys).
    pub heap_k64: u64,
    /// Part 1: loser tree comparisons on the large instance.
    pub loser_k64: u64,
    /// Part 5: (linear, galloping) comparisons on block-shaped input.
    pub blocks: (u64, u64),
    /// Part 5: (linear, galloping) comparisons on interleaved input.
    pub interleaved: (u64, u64),
}

/// Runs parts 1 to `last` (1 to 5) in order, on one generator seeded as the old file seeded it, and returns the counts.
pub fn run_through(last: u8) -> Counts {
    let r = &mut Rng(0x0008_87C0_FFEE);
    let mut counts = Counts::default();
    if last >= 1 {
        merges::heap_vs_loser_tree(r, &mut counts);
    }
    if last >= 2 {
        merges::lazy_adapter(r);
    }
    if last >= 3 {
        applications::external_sort_passes(r);
        applications::lsm_compaction(r);
        applications::linked_lists(r);
    }
    if last >= 4 {
        classics::classics(r);
    }
    if last >= 5 {
        two_way::two_way_variants(r, &mut counts);
    }
    counts
}

/// Runs every part: what the binary does.
pub fn run() -> Counts {
    run_through(5)
}

/// The seeded xorshift generator. One generator is threaded through every part, in order.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

/// k sorted lists; shapes cycle through: wide values, many duplicates, all equal. Lists may be empty.
fn gen_lists(r: &mut Rng, round: usize) -> Vec<Vec<u32>> {
    let k = 1 + r.below(9) as usize;
    let maxv = match round % 3 {
        0 => 1000,
        1 => 4,
        _ => 1, // all equal
    };
    (0..k)
        .map(|_| {
            let len = if r.below(5) == 0 {
                0
            } else {
                r.below(12) as usize
            };
            let mut v: Vec<u32> = (0..len).map(|_| r.below(maxv) as u32).collect();
            v.sort();
            v
        })
        .collect()
}

/// The oracle every merge is checked against: concatenate and sort.
fn oracle(lists: &[Vec<u32>]) -> Vec<u32> {
    let mut all: Vec<u32> = lists.iter().flatten().copied().collect();
    all.sort();
    all
}
