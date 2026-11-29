//! FSCK: walk the tree from the root and compare it with the bitmaps and link counts. Simple problems are repaired.
//! If some part of the tree cannot be read, repair only marks things used: it frees nothing it could not account for.

use std::collections::{HashMap, HashSet};

use crate::device::BlockDevice;
use crate::dir::parse_dir;
use crate::errors::R;
use crate::fs::Fs;
use crate::layout::{BITS, Inode, K_DIR, K_FREE, ROOT};

impl<D: BlockDevice> Fs<D> {
    /// Claims the inode's blocks. `false`: its block tree could not be read.
    fn fsck_blocks(
        &mut self,
        ino: u32,
        i: &Inode,
        owner: &mut HashMap<u32, u32>,
        problems: &mut Vec<String>,
    ) -> bool {
        match self.file_blocks(i) {
            Err(e) => {
                problems.push(format!("inode {ino}: bad block tree ({e})"));
                return false;
            }
            Ok(bs) => {
                for b in bs {
                    if let Some(prev) = owner.insert(b, ino) {
                        problems.push(format!(
                            "block {b} is cross-linked between inodes {prev} and {ino}"
                        ));
                    }
                }
            }
        }
        true
    }
    /// Checks the whole filesystem and, with `repair`, fixes the simple problems (see the module notes).
    pub fn fsck(&mut self, repair: bool) -> R<FsckReport> {
        let sb = self.sb;
        let mut problems: Vec<String> = Vec::new();
        let mut fixes: Vec<Fix> = Vec::new();
        let mut refs: HashMap<u32, u32> = HashMap::new();
        let mut owner: HashMap<u32, u32> = HashMap::new();
        let mut reached: HashSet<u32> = HashSet::new();
        let mut seen_dirs: HashSet<u32> = HashSet::from([ROOT]);
        let mut queue = vec![(ROOT, ROOT)];
        // set when some part of the tree could not be followed: what looks unreachable may then be in use
        let mut incomplete = false;
        while let Some((d, parent)) = queue.pop() {
            let inode = match self.load_inode(d) {
                Ok(i) if i.kind == K_DIR => i,
                _ => {
                    problems.push(format!("directory inode {d} is damaged or not a directory"));
                    incomplete = true;
                    continue;
                }
            };
            reached.insert(d);
            incomplete |= !self.fsck_blocks(d, &inode, &mut owner, &mut problems);
            let entries = match self.dir_raw(&inode).and_then(|r| parse_dir(&r)) {
                Ok(e) => e,
                Err(e) => {
                    problems.push(format!("directory {d}: {e}"));
                    incomplete = true;
                    continue;
                }
            };
            let (mut dot, mut dotdot) = (false, false);
            let mut names = HashSet::new();
            for (_, e, name) in entries {
                if !names.insert(name.clone()) {
                    problems.push(format!("directory {d}: the name '{name}' is there twice"));
                }
                if e == 0 || e > sb.inode_count {
                    problems.push(format!(
                        "directory {d}: entry '{name}' has invalid inode {e}"
                    ));
                    incomplete = true;
                    continue;
                }
                // The inode itself says whether it is in use. A lost bitmap bit must not hide it: it is followed like any
                // other, and the bit is set again below.
                let child = match self.load_inode(e) {
                    Ok(c) if c.kind != K_FREE => c,
                    _ => {
                        problems.push(format!(
                            "directory {d}: entry '{name}' points to a free or damaged inode {e}"
                        ));
                        incomplete = true;
                        continue;
                    }
                };
                *refs.entry(e).or_default() += 1;
                if name == "." {
                    dot = true;
                    if e != d {
                        problems.push(format!("directory {d}: '.' points to {e}"));
                    }
                } else if name == ".." {
                    dotdot = true;
                    if e != parent {
                        problems.push(format!(
                            "directory {d}: '..' points to {e}, expected {parent}"
                        ));
                    }
                } else if child.kind == K_DIR {
                    if seen_dirs.insert(e) {
                        queue.push((e, d));
                    } else {
                        problems.push(format!("directory {e} is linked more than once (cycle or hard-linked directory)"));
                    }
                } else if reached.insert(e) {
                    incomplete |= !self.fsck_blocks(e, &child, &mut owner, &mut problems);
                }
            }
            if !dot || !dotdot {
                problems.push(format!("directory {d} lacks '.' or '..'"));
            }
        }
        // link counts
        let mut rs: Vec<u32> = reached.iter().copied().collect();
        rs.sort();
        for ino in &rs {
            let i = self.load_inode(*ino)?;
            let want = refs.get(ino).copied().unwrap_or(0);
            if i.nlink as u32 != want {
                problems.push(format!(
                    "inode {ino}: link count {} but {want} directory entries",
                    i.nlink
                ));
                fixes.push(Fix::Nlink(*ino, want.min(u16::MAX as u32) as u16));
            }
        }
        // inode bitmap vs reachability (orphans)
        for ino in 1..=sb.inode_count {
            let set = self.bit_get(sb.ibm_start, ino as u64)?;
            let r = reached.contains(&ino);
            if set && !r {
                problems.push(format!("orphan inode {ino}: allocated but not reachable"));
                fixes.push(Fix::FreeInode(ino));
            } else if !set && r {
                problems.push(format!(
                    "inode {ino} is in use but not marked in the inode bitmap"
                ));
                fixes.push(Fix::SetInodeBit(ino));
            }
        }
        // data bitmap vs reachable blocks
        for bi in 0..(sb.itable_start - sb.dbm_start) {
            let blk = self.rd(sb.dbm_start + bi)?;
            for o in 0..BITS {
                let b = bi * BITS + o;
                if b >= sb.total_blocks {
                    break;
                }
                let actual = blk[(o / 8) as usize] >> (o % 8) & 1 == 1;
                let expected = b < sb.data_start || owner.contains_key(&(b as u32));
                if expected && !actual {
                    problems.push(format!("block {b} is in use but marked free"));
                    fixes.push(Fix::SetBlockBit(b));
                } else if !expected && actual {
                    problems.push(format!("block {b} is marked used but unreachable (leak)"));
                    fixes.push(Fix::ClearBlockBit(b));
                }
            }
        }
        let mut fixed = 0;
        if repair {
            if incomplete {
                // only fixes that cannot lose anything: marking something as used
                fixes.retain(|f| matches!(f, Fix::SetInodeBit(_) | Fix::SetBlockBit(_)));
            }
            // a fix dirties at most two blocks (freeing an inode: its table block and the inode bitmap)
            for chunk in fixes.chunks(((sb.journal_blocks as usize - 2) / 2).min(16)) {
                self.tx(|fs| {
                    for f in chunk {
                        match *f {
                            Fix::Nlink(i, n) => {
                                let mut ino = fs.load_inode(i)?;
                                ino.nlink = n;
                                fs.store_inode(i, &ino)?;
                            }
                            Fix::FreeInode(i) => fs.free_inode(i)?,
                            Fix::SetInodeBit(i) => fs.bit_put(sb.ibm_start, i as u64, true)?,
                            Fix::SetBlockBit(b) => fs.bit_put(sb.dbm_start, b, true)?,
                            Fix::ClearBlockBit(b) => fs.bit_put(sb.dbm_start, b, false)?,
                        }
                    }
                    Ok(())
                })?;
                fixed += chunk.len();
            }
        }
        Ok(FsckReport {
            problems,
            fixed,
            inodes: reached.len(),
            blocks: owner.len(),
        })
    }
}

#[derive(Clone, Copy, Debug)]
enum Fix {
    Nlink(u32, u16),
    FreeInode(u32),
    SetInodeBit(u32),
    SetBlockBit(u64),
    ClearBlockBit(u64),
}
/// What fsck found and fixed, and how much of the tree it reached.
#[derive(Debug)]
pub struct FsckReport {
    pub problems: Vec<String>,
    pub fixed: usize,
    pub inodes: usize,
    pub blocks: usize,
}
impl FsckReport {
    /// No problem found.
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }
}
