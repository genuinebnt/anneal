//! The two random tests: the filesystem against the model (with fsck runs and remounts), and a crash at every
//! write boundary (and again during recovery), which must leave the state from before or after, never between.

use crate::checks::generate::{GenCfg, gen_op, new_mem_fs};
use crate::checks::model::{Model, apply_op};
use crate::device::MemDisk;
use crate::fault::{CrashMode, FaultDevice, Rng};
use crate::fs::Fs;
use crate::layout::Geometry;

/// What the model test did.
#[derive(Default)]
pub struct ModelStats {
    pub ops: u64,
    pub ok: u64,
    pub fsck_runs: u64,
    pub remounts: u64,
}
/// Runs `n_ops` random operations on the filesystem and on the model, and compares them: every result, every read,
/// the whole tree every 100 steps, fsck every 250 and an unmount and mount every 1500. Returns the counts and the
/// filesystem, for [`summary`].
pub fn model_test(n_ops: usize) -> (ModelStats, Fs<MemDisk>) {
    let mut fs = new_mem_fs(4096, 512);
    let mut model = Model::default();
    let mut rng = Rng::new(0xC0FFEE);
    let cfg = GenCfg {
        max_len: 30_000,
        max_off: 60_000,
        deep_offsets: true,
    };
    let mut st = ModelStats::default();
    for step in 0..n_ops {
        let op = gen_op(&mut rng, &model, &cfg, true);
        let (mr, mread) = model.apply(&op);
        let (fr, fread) = apply_op(&mut fs, &op);
        assert_eq!(
            mr.is_ok(),
            fr.is_ok(),
            "step {step}: {op:?}: model {mr:?} vs fs {fr:?}"
        );
        assert_eq!(mread, fread.0, "read mismatch at step {step}: {op:?}");
        st.ops += 1;
        st.ok += mr.is_ok() as u64;
        if step % 100 == 99 {
            assert_eq!(
                fs.dump().unwrap(),
                model.dump(),
                "tree mismatch at step {step}"
            );
        }
        if step % 250 == 249 {
            let rep = fs.fsck(false).unwrap();
            assert!(rep.is_clean(), "fsck after step {step}: {:?}", rep.problems);
            st.fsck_runs += 1;
        }
        if step % 1500 == 1499 {
            let (stats, hits, misses, wb) = (
                fs.stats.clone(),
                fs.cache.hits,
                fs.cache.misses,
                fs.cache.writebacks,
            );
            fs = Fs::mount(fs.into_device()).unwrap(); // unmount + mount: everything must come back from disk
            fs.stats = stats;
            fs.cache.hits = hits;
            fs.cache.misses = misses;
            fs.cache.writebacks = wb;
            assert_eq!(fs.dump().unwrap(), model.dump());
            st.remounts += 1;
        }
    }
    assert_eq!(fs.dump().unwrap(), model.dump());
    assert!(fs.fsck(false).unwrap().is_clean());
    (st, fs)
}

/// What the crash test did.
#[derive(Default)]
pub struct CrashStats {
    pub sequences: u64,
    pub ops: u64,
    pub crash_points: u64,
    pub recovered_pre: u64,
    pub recovered_post: u64,
    pub replays: u64,
    pub replay_crashes: u64,
}
/// For `seqs` random sequences of operations: cuts the power at every write boundary of every operation (in order,
/// and torn or reordered), and again while recovery runs. Every cut must recover to the state from before the
/// operation or after it, with fsck clean.
pub fn crash_test(seqs: u64) -> CrashStats {
    let geo = Geometry {
        total_blocks: 256,
        inode_count: 64,
        journal_blocks: 64,
    };
    let mut cs = CrashStats::default();
    let cfg = GenCfg {
        max_len: 9000,
        max_off: 70_000,
        deep_offsets: false,
    };
    for s in 0..seqs {
        let mut rng = Rng::new(7000 + s);
        let mut fs = Fs::format(FaultDevice::new(256), &geo).unwrap();
        let mut model = Model::default();
        cs.sequences += 1;
        for _ in 0..14 {
            let op = gen_op(&mut rng, &model, &cfg, false);
            let _ = model.apply(&op);
            let pre_img = fs.cache.dev.snapshot();
            let pre = fs.dump().unwrap();
            fs.cache.dev.arm(None);
            let (r, _) = apply_op(&mut fs, &op);
            let n = fs.cache.dev.writes;
            let post = fs.dump().unwrap();
            if r.is_err() {
                assert_eq!(pre, post, "a failed operation must leave no trace: {op:?}");
                assert_eq!(n, 0);
            }
            cs.ops += 1;
            for mode in [CrashMode::Prefix, CrashMode::Chaos(s * 31 + 5)] {
                for k in 0..=n {
                    let mut f2 = Fs::mount(FaultDevice::from_image(pre_img.clone())).unwrap();
                    f2.cache.dev.arm(Some(k));
                    let _ = apply_op(&mut f2, &op);
                    let img = f2.cache.dev.post_crash_image(mode);
                    cs.crash_points += 1;
                    // crash again while the recovery itself is running (first few boundaries only)
                    if k % 4 == 0 {
                        let mut d = FaultDevice::from_image(img.clone());
                        let probe_writes = {
                            let mut p = FaultDevice::from_image(img.clone());
                            let _ = Fs::<FaultDevice>::replay_journal(&mut p);
                            p.writes
                        };
                        // up to `probe_writes` itself: then the last sync is cut, with everything before it in doubt
                        for rk in 0..=probe_writes {
                            d.arm(Some(rk));
                            let _ = Fs::<FaultDevice>::replay_journal(&mut d);
                            // in order, and also reordered, dropped and torn: only the latter can lose a block that
                            // was written before one that survived
                            let cuts = [CrashMode::Prefix]
                                .into_iter()
                                .chain((0..4).map(|i| CrashMode::Chaos(s * 977 + rk * 31 + i)));
                            for cut in cuts {
                                let img2 = d.post_crash_image(cut);
                                let mut f4 = Fs::mount(FaultDevice::from_image(img2))
                                    .expect("mount after crash during replay");
                                let st = f4.dump().unwrap();
                                assert!(
                                    st == pre || st == post,
                                    "crash during replay broke atomicity: {op:?} k={k} rk={rk} {cut:?}"
                                );
                                assert!(
                                    f4.fsck(false).unwrap().is_clean(),
                                    "fsck after crash during replay: {op:?} k={k} rk={rk} {cut:?}"
                                );
                                cs.replay_crashes += 1;
                            }
                            d = FaultDevice::from_image(img.clone());
                        }
                    }
                    let mut f3 = Fs::mount(FaultDevice::from_image(img)).unwrap_or_else(|e| {
                        panic!("mount failed after crash: {e} ({op:?}, k={k}, {mode:?})")
                    });
                    cs.replays += f3.stats.replayed;
                    let rep = f3.fsck(false).unwrap();
                    assert!(
                        rep.is_clean(),
                        "fsck after crash {op:?} k={k} {mode:?}: {:?}",
                        rep.problems
                    );
                    let st = f3.dump().unwrap();
                    if st == post && st != pre {
                        cs.recovered_post += 1;
                    } else if st == pre {
                        cs.recovered_pre += 1;
                    } else {
                        panic!(
                            "ATOMICITY VIOLATION: {op:?} crash after {k}/{n} writes in {mode:?}: state is neither before nor after"
                        );
                    }
                }
            }
        }
    }
    cs
}

/// The numbers in the demo's last line, read from the filesystem the model test leaves behind.
pub struct Summary {
    pub total_blocks: u64,
    pub used_blocks: u64,
    pub metadata_blocks: u64,
    /// Data and pointer blocks reachable from the root (fsck's count).
    pub reachable_blocks: usize,
    /// Inodes reachable from the root (fsck's count).
    pub inodes: usize,
    pub commits: u64,
    pub journal_images: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub writebacks: u64,
    pub clean: bool,
}

/// Reads the usage, journal and cache counters of `fs`, and runs fsck on it.
pub fn summary(fs: &mut Fs<MemDisk>) -> Summary {
    let free = fs.free_blocks().unwrap();
    let rep = fs.fsck(false).unwrap();
    Summary {
        total_blocks: fs.sb.total_blocks,
        used_blocks: fs.sb.total_blocks - free,
        metadata_blocks: fs.sb.data_start,
        reachable_blocks: rep.blocks,
        inodes: rep.inodes,
        commits: fs.stats.commits,
        journal_images: fs.stats.journal_images,
        cache_hits: fs.cache.hits,
        cache_misses: fs.cache.misses,
        writebacks: fs.cache.writebacks,
        clean: rep.is_clean(),
    }
}
