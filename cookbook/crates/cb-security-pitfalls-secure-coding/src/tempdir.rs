//! The private scratch folder the file and command checks work in. It is made with mode 0o700, so other users cannot
//! read it or plant files in it, and it is removed on drop.

use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// A private scratch directory, removed on drop.
pub(crate) struct TempDir(PathBuf);
impl TempDir {
    pub(crate) fn new() -> Self {
        // the checks run as parallel tests in one process: a counter keeps two directories made in the same
        // nanosecond apart
        static MADE: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let n = MADE.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("cb-security-{}-{nanos}-{n}", std::process::id()));
        // fails if the name already exists; 0o700 keeps other users out
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&p)
            .expect("fresh directory");
        TempDir(p.canonicalize().unwrap())
    }
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn two_scratch_folders_never_share_a_name_and_both_are_private() {
        let (a, b) = (TempDir::new(), TempDir::new());
        assert_ne!(a.path(), b.path());
        let mode = std::fs::metadata(a.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        let kept = a.path().to_path_buf();
        drop(a);
        assert!(!kept.exists(), "removed on drop");
    }
}
