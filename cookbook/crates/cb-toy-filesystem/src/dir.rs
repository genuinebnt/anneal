//! Directories: files of 64-byte entries `[inode u32][name_len u8][name <= 59 B]`. "." and ".." are real
//! entries, so path resolution is uniform.

use crate::block::{BS, g32, p32};
use crate::device::BlockDevice;
use crate::errors::{FsError, R};
use crate::fs::Fs;
use crate::layout::{DIRENT, Inode, K_DIR, MAX_NAME, ROOT};

pub(crate) fn parse_dir(raw: &[u8]) -> R<Vec<(usize, u32, String)>> {
    if !raw.len().is_multiple_of(DIRENT) {
        return Err(FsError::Corrupt(
            "directory size is not a multiple of the entry size".into(),
        ));
    }
    let mut v = Vec::new();
    for (i, e) in raw.chunks(DIRENT).enumerate() {
        let ino = g32(e, 0);
        if ino == 0 {
            continue;
        }
        let n = e[4] as usize;
        if n == 0 || n > MAX_NAME {
            return Err(FsError::Corrupt("bad directory entry name length".into()));
        }
        let name = std::str::from_utf8(&e[5..5 + n])
            .map_err(|_| FsError::Corrupt("directory name is not UTF-8".into()))?;
        if name.contains(['/', '\0']) {
            return Err(FsError::Corrupt(
                "directory name holds a slash or a NUL".into(),
            ));
        }
        v.push((i * DIRENT, ino, name.to_string()));
    }
    Ok(v)
}
pub(crate) fn encode_entry(ino: u32, name: &str) -> [u8; DIRENT] {
    let mut e = [0u8; DIRENT];
    p32(&mut e, 0, ino);
    e[4] = name.len() as u8;
    e[5..5 + name.len()].copy_from_slice(name.as_bytes());
    e
}
fn check_name(name: &str) -> R<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains('\0') {
        return Err(FsError::Invalid("bad file name"));
    }
    if name.len() > MAX_NAME {
        return Err(FsError::NameTooLong);
    }
    Ok(())
}

impl<D: BlockDevice> Fs<D> {
    pub(crate) fn dir_raw(&mut self, dir: &Inode) -> R<Vec<u8>> {
        if dir.kind != K_DIR {
            return Err(FsError::NotDir);
        }
        // a directory has no holes, so it cannot be larger than the data area: refuse before allocating its size
        if dir.size > (self.sb.total_blocks - self.sb.data_start) * BS as u64 {
            return Err(FsError::Corrupt("directory larger than the disk".into()));
        }
        self.read_data(dir, 0, dir.size as usize)
    }
    pub(crate) fn dir_entries(&mut self, dir: u32) -> R<Vec<(usize, u32, String)>> {
        let i = self.load_inode(dir)?;
        let raw = self.dir_raw(&i)?;
        parse_dir(&raw)
    }
    pub(crate) fn lookup(&mut self, dir: u32, name: &str) -> R<Option<u32>> {
        Ok(self
            .dir_entries(dir)?
            .into_iter()
            .find(|(_, _, n)| n == name)
            .map(|(_, i, _)| i))
    }
    pub(crate) fn add_entry(&mut self, dir: u32, name: &str, ino: u32) -> R<()> {
        check_name(name)?;
        let mut d = self.load_inode(dir)?;
        let raw = self.dir_raw(&d)?;
        let slot = raw
            .chunks(DIRENT)
            .position(|e| g32(e, 0) == 0)
            .map(|s| s * DIRENT)
            .unwrap_or(raw.len());
        self.write_data(dir, &mut d, slot as u64, &encode_entry(ino, name))
    }
    pub(crate) fn remove_entry(&mut self, dir: u32, name: &str) -> R<()> {
        let off = self
            .dir_entries(dir)?
            .into_iter()
            .find(|(_, _, n)| n == name)
            .map(|(o, _, _)| o)
            .ok_or(FsError::NotFound)?;
        let mut d = self.load_inode(dir)?;
        self.write_data(dir, &mut d, off as u64, &[0u8; DIRENT])
    }
    pub(crate) fn set_entry(&mut self, dir: u32, name: &str, ino: u32) -> R<()> {
        let off = self
            .dir_entries(dir)?
            .into_iter()
            .find(|(_, _, n)| n == name)
            .map(|(o, _, _)| o)
            .ok_or(FsError::NotFound)?;
        let mut d = self.load_inode(dir)?;
        self.write_data(dir, &mut d, off as u64, &encode_entry(ino, name))
    }
    pub(crate) fn init_dir(&mut self, ino: u32, parent: u32) -> R<()> {
        let mut i = self.load_inode(ino)?;
        let mut raw = encode_entry(ino, ".").to_vec();
        raw.extend_from_slice(&encode_entry(parent, ".."));
        self.write_data(ino, &mut i, 0, &raw)
    }
    pub(crate) fn dir_is_empty(&mut self, dir: u32) -> R<bool> {
        Ok(self
            .dir_entries(dir)?
            .iter()
            .all(|(_, _, n)| n == "." || n == ".."))
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // path resolution ("." and ".." are ordinary entries, so resolution is uniform)
    // ---------------------------------------------------------------------------------------------------------------------
    fn components(path: &str) -> R<Vec<&str>> {
        if !path.starts_with('/') {
            return Err(FsError::Invalid("path must be absolute"));
        }
        Ok(path.split('/').filter(|c| !c.is_empty()).collect())
    }
    pub(crate) fn walk(&mut self, comps: &[&str]) -> R<u32> {
        let mut cur = ROOT;
        for c in comps {
            cur = self.lookup(cur, c)?.ok_or(FsError::NotFound)?;
        }
        Ok(cur)
    }
    pub(crate) fn resolve(&mut self, path: &str) -> R<u32> {
        let c = Fs::<D>::components(path)?;
        self.walk(&c)
    }
    pub(crate) fn resolve_parent(&mut self, path: &str) -> R<(u32, String)> {
        let mut c = Fs::<D>::components(path)?;
        let name = c.pop().ok_or(FsError::Invalid("the root has no parent"))?;
        check_name(name)?;
        let p = self.walk(&c)?;
        if self.load_inode(p)?.kind != K_DIR {
            return Err(FsError::NotDir);
        }
        Ok((p, name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_read_back_and_free_slots_are_skipped() {
        let mut raw = encode_entry(1, ".").to_vec();
        raw.extend_from_slice(&[0u8; DIRENT]); // a removed entry
        raw.extend_from_slice(&encode_entry(7, "notes.txt"));
        let e = parse_dir(&raw).unwrap();
        assert_eq!(
            e,
            vec![
                (0, 1, ".".to_string()),
                (2 * DIRENT, 7, "notes.txt".to_string())
            ]
        );
        assert!(
            parse_dir(&raw[..DIRENT + 1]).is_err(),
            "a torn entry is damage"
        );
    }

    #[test]
    fn names_are_checked_before_they_are_stored() {
        for bad in ["", ".", "..", "a\0b"] {
            assert_eq!(
                check_name(bad),
                Err(FsError::Invalid("bad file name")),
                "{bad:?}"
            );
        }
        assert_eq!(check_name(&"x".repeat(MAX_NAME)), Ok(()));
        assert_eq!(
            check_name(&"x".repeat(MAX_NAME + 1)),
            Err(FsError::NameTooLong)
        );
    }
}
