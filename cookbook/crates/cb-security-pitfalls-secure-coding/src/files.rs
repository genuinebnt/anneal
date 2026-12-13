//! Paths from outside. Four popular fixes for path traversal that each fail, the fix that holds, and a
//! check-then-use race (TOCTOU) with the one system call that closes it. Unix only: symlinks and `O_NOFOLLOW`.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

pub(crate) fn vuln_join(base: &Path, user: &str) -> Option<String> {
    std::fs::read_to_string(base.join(user)).ok()
}
/// The popular "fix" number one: delete the bad substring once.
pub(crate) fn vuln_strip(base: &Path, user: &str) -> Option<String> {
    std::fs::read_to_string(base.join(user.replace("../", ""))).ok()
}
/// "Fix" number two: canonicalise, then compare STRINGS.
pub(crate) fn vuln_string_prefix(base: &Path, user: &str) -> Option<String> {
    let full = base.join(user).canonicalize().ok()?;
    full.to_str()?
        .starts_with(base.to_str()?)
        .then(|| std::fs::read_to_string(full).ok())
        .flatten()
}
/// "Fix" number three: purely lexical checks, blind to symlinks.
pub(crate) fn vuln_lexical_only(base: &Path, user: &str) -> Option<String> {
    let ok = Path::new(user)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    ok.then(|| std::fs::read_to_string(base.join(user)).ok())
        .flatten()
}
pub(crate) fn fixed_resolve(base: &Path, user: &str) -> Option<PathBuf> {
    // reject backslashes and NUL outright: on Windows `\` is a separator, and another layer may treat it as one
    if user.is_empty() || user.contains(['\\', '\0']) {
        return None;
    }
    // only ordinary names: no root, no drive prefix, no `..`
    if !Path::new(user)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return None;
    }
    // then follow symlinks and check where we REALLY end up, comparing whole components (`Path::starts_with`)
    let real = base.join(user).canonicalize().ok()?;
    real.starts_with(base.canonicalize().ok()?).then_some(real)
}

/// Check then use, with `between` standing for an attacker who runs at the worst moment (deterministic, no race needed).
pub(crate) fn vuln_checked_write(
    path: &Path,
    data: &str,
    between: impl FnOnce(),
) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::other("refusing symlink"));
    }
    between();
    std::fs::write(path, data)
}
/// One system call both checks and opens, so there is no gap. O_NOFOLLOW covers the LAST component only, and
/// it does not stop a HARD link: that is the same file under a second name.
pub(crate) fn fixed_open_no_follow(
    path: &Path,
    data: &str,
    between: impl FnOnce(),
) -> std::io::Result<()> {
    between();
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(path)?;
    f.write_all(data.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempdir::TempDir;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_link_inside_the_base_may_point_inside_it() {
        let tmp = TempDir::new();
        let base = tmp.path().join("base");
        std::fs::create_dir_all(base.join("docs")).unwrap();
        std::fs::write(base.join("docs/a.txt"), "x").unwrap();
        symlink(base.join("docs"), base.join("latest")).unwrap();
        let real = fixed_resolve(&base, "latest/a.txt").expect("stays inside");
        assert_eq!(real, base.join("docs/a.txt"));
    }

    #[test]
    fn a_linked_folder_that_leaves_the_base_is_refused() {
        let tmp = TempDir::new();
        let base = tmp.path().join("base");
        std::fs::create_dir(&base).unwrap();
        std::fs::write(tmp.path().join("outside.txt"), "secret").unwrap();
        symlink(tmp.path(), base.join("up")).unwrap();
        assert_eq!(fixed_resolve(&base, "up/outside.txt"), None);
    }
}
