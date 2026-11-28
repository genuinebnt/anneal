//! The public operations. Each is one transaction, except that a long write is cut into several (each one is
//! atomic, the whole write is not).

use std::collections::{BTreeMap, HashSet};

use crate::block::BS;
use crate::device::BlockDevice;
use crate::errors::{FsError, R};
use crate::fs::{Fs, Kind, Node, Stat};
use crate::layout::{CHUNK_BLOCKS, K_DIR, K_FILE, MAX_FILE_SIZE, ROOT, TX_OVERHEAD};

impl<D: BlockDevice> Fs<D> {
    fn drop_inode(&mut self, ino: u32) -> R<()> {
        let mut i = self.load_inode(ino)?;
        self.free_from(&mut i, 0)?;
        self.free_inode(ino)
    }

    /// Creates an empty file and returns its inode number.
    pub fn create(&mut self, path: &str) -> R<u32> {
        self.tx(|fs| {
            let (p, name) = fs.resolve_parent(path)?;
            if fs.lookup(p, &name)?.is_some() {
                return Err(FsError::Exists);
            }
            let ino = fs.alloc_inode(K_FILE, 1)?;
            fs.add_entry(p, &name, ino)?;
            Ok(ino)
        })
    }
    /// Creates an empty directory and returns its inode number.
    pub fn mkdir(&mut self, path: &str) -> R<u32> {
        self.tx(|fs| {
            let (p, name) = fs.resolve_parent(path)?;
            if fs.lookup(p, &name)?.is_some() {
                return Err(FsError::Exists);
            }
            let ino = fs.alloc_inode(K_DIR, 2)?; // the parent's entry + its own "."
            fs.init_dir(ino, p)?;
            fs.add_entry(p, &name, ino)?;
            fs.adjust_nlink(p, 1)?; // the child's ".."
            Ok(ino)
        })
    }
    /// Writes `data` at `off`, growing the file. A long write is cut into several transactions.
    pub fn write(&mut self, path: &str, off: u64, data: &[u8]) -> R<usize> {
        let st = self.stat(path)?;
        if st.kind == Kind::Dir {
            return Err(FsError::IsDir);
        }
        if off
            .checked_add(data.len() as u64)
            .is_none_or(|e| e > MAX_FILE_SIZE)
        {
            return Err(FsError::FileTooBig); // checked up front: no partial write
        }
        let chunk = CHUNK_BLOCKS.min(self.sb.journal_blocks as u64 - 2 - TX_OVERHEAD) as usize;
        let mut pos = 0;
        while pos < data.len() {
            // end each piece on a block edge, so it never touches more than `chunk` data blocks
            let into = ((off + pos as u64) % BS as u64) as usize;
            let n = (chunk * BS - into).min(data.len() - pos);
            let (abs, piece) = (off + pos as u64, &data[pos..pos + n]);
            self.tx(|fs| {
                let ino = fs.resolve(path)?;
                let mut i = fs.load_inode(ino)?;
                fs.write_data(ino, &mut i, abs, piece)
            })?;
            pos += n;
        }
        Ok(data.len())
    }
    /// Reads up to `len` bytes at `off`. Holes read as zeros.
    pub fn read(&mut self, path: &str, off: u64, len: usize) -> R<Vec<u8>> {
        let ino = self.resolve(path)?;
        let i = self.load_inode(ino)?;
        if i.kind == K_DIR {
            return Err(FsError::IsDir);
        }
        self.read_data(&i, off, len)
    }
    /// Shrinks or grows a file to `size` bytes; shrinking frees the blocks past the end.
    pub fn truncate(&mut self, path: &str, size: u64) -> R<()> {
        if size > MAX_FILE_SIZE {
            return Err(FsError::FileTooBig);
        }
        self.tx(|fs| {
            let ino = fs.resolve(path)?;
            let mut i = fs.load_inode(ino)?;
            if i.kind == K_DIR {
                return Err(FsError::IsDir);
            }
            if size < i.size {
                if !size.is_multiple_of(BS as u64) {
                    // zero the tail of the last kept block so a later extension reads zeros
                    let blk = fs.bmap(&mut i, size / BS as u64, false)?;
                    if blk != 0 {
                        let mut b = fs.rd(blk as u64)?;
                        b[(size % BS as u64) as usize..].fill(0);
                        fs.wr(blk as u64, &b);
                    }
                }
                fs.free_from(&mut i, size.div_ceil(BS as u64))?;
            }
            i.size = size;
            i.mtime = fs.now;
            i.ctime = fs.now;
            fs.store_inode(ino, &i)
        })
    }
    /// Removes a name of a file; the last name frees the file.
    pub fn unlink(&mut self, path: &str) -> R<()> {
        self.tx(|fs| {
            let (p, name) = fs.resolve_parent(path)?;
            let ino = fs.lookup(p, &name)?.ok_or(FsError::NotFound)?;
            let i = fs.load_inode(ino)?;
            if i.kind == K_DIR {
                return Err(FsError::IsDir);
            }
            fs.remove_entry(p, &name)?;
            if i.nlink <= 1 {
                fs.drop_inode(ino)
            } else {
                fs.adjust_nlink(ino, -1)
            }
        })
    }
    /// Removes an empty directory.
    pub fn rmdir(&mut self, path: &str) -> R<()> {
        self.tx(|fs| {
            let (p, name) = fs.resolve_parent(path)?;
            let ino = fs.lookup(p, &name)?.ok_or(FsError::NotFound)?;
            if fs.load_inode(ino)?.kind != K_DIR {
                return Err(FsError::NotDir);
            }
            if !fs.dir_is_empty(ino)? {
                return Err(FsError::NotEmpty);
            }
            fs.remove_entry(p, &name)?;
            fs.adjust_nlink(p, -1)?; // its ".." is gone
            fs.drop_inode(ino)
        })
    }
    /// Gives the file `existing` a second name, `new` (a hard link). Directories cannot be linked.
    pub fn link(&mut self, existing: &str, new: &str) -> R<()> {
        self.tx(|fs| {
            let ino = fs.resolve(existing)?;
            if fs.load_inode(ino)?.kind == K_DIR {
                return Err(FsError::IsDir); // directory hard links would create cycles
            }
            let (p, name) = fs.resolve_parent(new)?;
            if fs.lookup(p, &name)?.is_some() {
                return Err(FsError::Exists);
            }
            fs.adjust_nlink(ino, 1)?;
            fs.add_entry(p, &name, ino)
        })
    }
    /// Moves `from` to `to`, replacing a file or an empty directory there.
    pub fn rename(&mut self, from: &str, to: &str) -> R<()> {
        self.tx(|fs| {
            let (sp, sn) = fs.resolve_parent(from)?;
            let sino = fs.lookup(sp, &sn)?.ok_or(FsError::NotFound)?;
            let (dp, dn) = fs.resolve_parent(to)?;
            let is_dir = fs.load_inode(sino)?.kind == K_DIR;
            if is_dir {
                let mut cur = dp; // refuse to move a directory into its own subtree
                let mut steps = 0;
                loop {
                    steps += 1;
                    if steps > fs.sb.inode_count {
                        return Err(FsError::Corrupt("'..' entries form a cycle".into()));
                    }
                    if cur == sino {
                        return Err(FsError::Invalid("cannot move a directory into itself"));
                    }
                    if cur == ROOT {
                        break;
                    }
                    cur = fs
                        .lookup(cur, "..")?
                        .ok_or_else(|| FsError::Corrupt("missing ..".into()))?;
                }
            }
            if let Some(dino) = fs.lookup(dp, &dn)? {
                if dino == sino {
                    return Ok(()); // same file (same path or two hard links): POSIX says do nothing
                }
                let din = fs.load_inode(dino)?;
                match (is_dir, din.kind == K_DIR) {
                    (false, true) => return Err(FsError::IsDir),
                    (true, false) => return Err(FsError::NotDir),
                    _ => {}
                }
                if is_dir {
                    if !fs.dir_is_empty(dino)? {
                        return Err(FsError::NotEmpty);
                    }
                    fs.remove_entry(dp, &dn)?;
                    fs.adjust_nlink(dp, -1)?;
                    fs.drop_inode(dino)?;
                } else {
                    fs.remove_entry(dp, &dn)?;
                    if din.nlink <= 1 {
                        fs.drop_inode(dino)?
                    } else {
                        fs.adjust_nlink(dino, -1)?
                    }
                }
            }
            fs.remove_entry(sp, &sn)?;
            fs.add_entry(dp, &dn, sino)?;
            if is_dir && sp != dp {
                fs.set_entry(sino, "..", dp)?;
                fs.adjust_nlink(sp, -1)?;
                fs.adjust_nlink(dp, 1)?;
            }
            Ok(())
        })
    }
    /// Kind, size, link count, blocks and times of the inode at `path`.
    pub fn stat(&mut self, path: &str) -> R<Stat> {
        let ino = self.resolve(path)?;
        let i = self.load_inode(ino)?;
        let blocks = self.file_blocks(&i)?.len();
        Ok(Stat {
            ino,
            kind: if i.kind == K_DIR {
                Kind::Dir
            } else {
                Kind::File
            },
            size: i.size,
            nlink: i.nlink,
            blocks,
            mtime: i.mtime,
            ctime: i.ctime,
        })
    }
    /// The names in a directory (without "." and ".."), sorted, with their inode numbers.
    pub fn readdir(&mut self, path: &str) -> R<Vec<(String, u32)>> {
        let ino = self.resolve(path)?;
        let mut v: Vec<_> = self
            .dir_entries(ino)?
            .into_iter()
            .filter(|(_, _, n)| n != "." && n != "..")
            .map(|(_, i, n)| (n, i))
            .collect();
        v.sort();
        Ok(v)
    }
    /// whole-tree snapshot: path -> (kind, content, link count)
    pub fn dump(&mut self) -> R<BTreeMap<String, Node>> {
        let mut out = BTreeMap::new();
        out.insert(
            "/".to_string(),
            Node {
                kind: Kind::Dir,
                data: Vec::new(),
                nlink: self.stat("/")?.nlink,
            },
        );
        let mut stack = vec!["/".to_string()];
        let mut seen = HashSet::from([ROOT]);
        // a snapshot reads files whole, so it refuses a size that only a sparse or damaged inode can have
        let largest = self.sb.total_blocks * BS as u64;
        while let Some(d) = stack.pop() {
            for (name, _) in self.readdir(&d)? {
                let p = if d == "/" {
                    format!("/{name}")
                } else {
                    format!("{d}/{name}")
                };
                let st = self.stat(&p)?;
                if st.kind == Kind::Dir {
                    if !seen.insert(st.ino) {
                        return Err(FsError::Corrupt("a directory is reachable twice".into()));
                    }
                    out.insert(
                        p.clone(),
                        Node {
                            kind: Kind::Dir,
                            data: Vec::new(),
                            nlink: st.nlink,
                        },
                    );
                    stack.push(p);
                } else {
                    if st.size > largest {
                        return Err(FsError::FileTooBig);
                    }
                    let data = self.read(&p, 0, st.size as usize)?;
                    out.insert(
                        p,
                        Node {
                            kind: Kind::File,
                            data,
                            nlink: st.nlink,
                        },
                    );
                }
            }
        }
        Ok(out)
    }
}
