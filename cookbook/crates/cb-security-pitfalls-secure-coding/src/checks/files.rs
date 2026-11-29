//! The attacks on [`crate::files`]: five ways out of a base folder, and a file swapped between the check and the write.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use crate::files::*;
use crate::tempdir::TempDir;
pub fn path_traversal() {
    let tmp = TempDir::new();
    let mode = std::fs::metadata(tmp.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "the scratch directory is private");
    let (base, sibling) = (tmp.path().join("public"), tmp.path().join("public-private"));
    for d in [&base, &sibling, &base.join("docs")] {
        std::fs::create_dir(d).unwrap();
    }
    std::fs::write(base.join("docs/a.txt"), "public text").unwrap();
    std::fs::write(tmp.path().join("secret.txt"), "TOP SECRET").unwrap();
    std::fs::write(sibling.join("key"), "SIBLING SECRET").unwrap();
    symlink(tmp.path().join("secret.txt"), base.join("shortcut")).unwrap();
    let secret = Some("TOP SECRET".to_string());
    let absolute = tmp.path().join("secret.txt").to_str().unwrap().to_string();

    assert_eq!(vuln_join(&base, "../secret.txt"), secret, "attack: dot-dot");
    assert_eq!(
        vuln_join(&base, &absolute),
        secret,
        "attack: an absolute argument REPLACES the base in Path::join"
    );
    assert_eq!(
        vuln_strip(&base, "....//secret.txt"),
        secret,
        "attack: stripping once creates a new ../"
    );
    assert_eq!(
        vuln_string_prefix(&base, "../public-private/key"),
        Some("SIBLING SECRET".into()),
        "attack: sibling shares the string prefix"
    );
    assert_eq!(
        vuln_lexical_only(&base, "shortcut"),
        secret,
        "attack: a symlink inside the base points outside"
    );

    for attack in [
        "../secret.txt",
        &absolute,
        "....//secret.txt",
        "../public-private/key",
        "shortcut",
        "docs/../../secret.txt",
        "..\\secret.txt",
        "docs\\..\\..\\x",
        "a\0b",
        "",
        "..",
    ] {
        assert!(
            fixed_resolve(&base, attack).is_none(),
            "{attack:?} must be refused"
        );
    }
    let ok = fixed_resolve(&base, "docs/a.txt").unwrap();
    assert_eq!(std::fs::read_to_string(ok).unwrap(), "public text");
}

pub fn toctou() {
    let tmp = TempDir::new();
    let (victim, spool) = (tmp.path().join("victim.conf"), tmp.path().join("spool"));
    std::fs::write(&victim, "original").unwrap();
    let swap = || {
        let _ = std::fs::remove_file(&spool);
        symlink(&victim, &spool).unwrap();
    };
    std::fs::write(&spool, "").unwrap();
    vuln_checked_write(&spool, "attacker data", swap).unwrap();
    assert_eq!(
        std::fs::read_to_string(&victim).unwrap(),
        "attacker data",
        "attack: swapped after the check"
    );
    std::fs::write(&victim, "original").unwrap();
    assert!(fixed_open_no_follow(&spool, "attacker data", swap).is_err());
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "original");
    // creating a NEW file: create_new (O_CREAT|O_EXCL) fails on anything already there, symlinks included
    let create = |p: &Path| {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
    };
    assert!(create(&spool).is_err() && create(&tmp.path().join("fresh")).is_ok());
}
