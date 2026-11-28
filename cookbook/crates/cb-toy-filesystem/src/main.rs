//! The demo: runs every check (the same ones `cargo test` runs) and prints what each one covered, then a summary of
//! the filesystem the model test leaves behind.   Run: cargo run --release -p cb-toy-filesystem

use toy_filesystem::checks;

use toy_filesystem::{BS, DIRENT, INODE_SIZE, MAX_BLOCKS, MAX_FILE_SIZE};

fn main() {
    println!(
        "toy filesystem: block size {BS}, inode {INODE_SIZE} B, dirent {DIRENT} B, max file size {MAX_FILE_SIZE} bytes ({:.3} GiB, {MAX_BLOCKS} blocks)",
        MAX_FILE_SIZE as f64 / (1u64 << 30) as f64
    );
    let t0 = std::time::Instant::now();
    checks::feature_tests();
    println!("  features: paths, links, rename, sparse files, truncate, typed errors, clock: ok");
    checks::limits_test();
    println!(
        "  limits: direct/indirect/double-indirect boundaries, max-size write, FileTooBig, full free on truncate: ok"
    );
    let (ms, mut fs) = checks::model_test(6000);
    println!(
        "  model test: {} random ops ({} succeeded), {} fsck runs, {} remounts: filesystem == HashMap-style model",
        ms.ops, ms.ok, ms.fsck_runs, ms.remounts
    );
    assert!(ms.ok > ms.ops / 5);
    let cs = checks::crash_test(40);
    println!(
        "  crash test: {} sequences, {} ops, {} crash points (Prefix + torn/reordered Chaos), {} double-crashes in recovery; recovered pre-state {}, post-state {}, journal replays {}; never in between, fsck always clean",
        cs.sequences,
        cs.ops,
        cs.crash_points,
        cs.replay_crashes,
        cs.recovered_pre,
        cs.recovered_post,
        cs.replays
    );
    assert!(cs.recovered_pre > 0 && cs.recovered_post > 0 && cs.replays > 0);
    let (big, image) = checks::persistence_test();
    println!(
        "  persistence: {big} bytes + sparse 5 MB file survived unmount/mount on a real file ({image})"
    );
    checks::regression_tests();
    println!(
        "  regressions: repair keeps what it cannot see, cycles and huge sizes are errors, failed commits stop the mount: ok"
    );
    let (files, err) = checks::enospc_test();
    println!(
        "  ENOSPC: filled the device with {files} files -> {err:?}; fsck clean; space reusable after unlink"
    );
    let fixed = checks::fsck_test();
    println!(
        "  fsck: detected link-count, leak, orphan, free-but-used and cross-link problems; repaired {fixed} simple ones"
    );
    let mounted = checks::garbage_test();
    println!(
        "  garbage images: rejected with typed errors; {mounted}/300 randomly corrupted images mounted and survived fsck/dump/ops without panics"
    );
    // summary of the long-running model filesystem
    let s = checks::summary(&mut fs);
    let (h, m) = (s.cache_hits, s.cache_misses);
    println!(
        "summary: {} of {} blocks used ({} metadata, {} reachable data/indirect), {} inodes, journal commits {} ({} block images, {} per commit), cache hit ratio {:.1}% ({h} hits / {m} misses), {} write-backs, {:.2}s",
        s.used_blocks,
        s.total_blocks,
        s.metadata_blocks,
        s.reachable_blocks,
        s.inodes,
        s.commits,
        s.journal_images,
        s.journal_images / s.commits.max(1),
        100.0 * h as f64 / (h + m).max(1) as f64,
        s.writebacks,
        t0.elapsed().as_secs_f64()
    );
    assert!(s.clean);
    println!("all checks passed");
}
