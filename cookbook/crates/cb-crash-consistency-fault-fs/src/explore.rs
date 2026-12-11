//! Crash-state enumeration. For a crash after the first `i` operations, what could the disk hold?
//!
//! DURABLE operations are the ones a completed sync covers: `fsync(file)` covers that inode's earlier writes and truncates,
//! `fsync(dir)` covers the directory's earlier creates, renames and unlinks. Everything else is merely SUBMITTED. The two models
//! differ in what may have reached the disk among those:
//!
//! * `Strict`: any subset, in any combination (the POSIX minimum: the OS and the disk may reorder and delay freely). A write
//!   larger than a sector is split into sector-sized pieces that persist independently (a torn write).
//! * `Ordered`: only a PREFIX of the trace, like a filesystem that writes everything in program order (ext4 `data=ordered`
//!   behaves close to this for common patterns). Programs that are correct only under this model are one kernel upgrade from
//!   data loss, which is the point of the comparison.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::trace::{Ino, Op, Trace};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Model {
    Strict,
    Ordered,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub model: Model,
    /// A write persists in pieces of this many bytes, aligned to file offsets that are multiples of it.
    pub sector: usize,
    /// Up to this many unsynced operations, every subset is tried; beyond it, singles, all-but-one and random subsets.
    pub exhaustive_up_to: usize,
    pub samples: usize,
    pub seed: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config { model: Model::Strict, sector: 512, exhaustive_up_to: 8, samples: 24, seed: 1 }
    }
}

/// What the recovery check concluded about one disk state.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Fine,
    /// Recovery worked and the data is consistent, but it lost `acked - recovered` operations the program had acknowledged.
    DurabilityLoss { acked: usize, recovered: usize },
}

#[derive(Clone, Debug)]
pub struct Failure {
    /// Crash happened before this operation of the trace.
    pub crash_before: usize,
    pub acked: usize,
    /// The submitted-but-unsynced operations that did NOT reach the disk in this state.
    pub lost: Vec<String>,
    pub persisted_unsynced: usize,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct Report {
    pub crash_points: usize,
    pub states_generated: usize,
    pub states_checked: usize,
    pub failures: Vec<Failure>,
    pub failure_count: usize,
    pub durability_losses: usize,
    pub first_loss: Option<Failure>,
}

impl Report {
    pub fn clean(&self) -> bool {
        self.failure_count == 0 && self.durability_losses == 0
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// The directory the disk would hold: names, and inodes with their bytes.
#[derive(Default, Clone)]
pub struct Disk {
    names: BTreeMap<String, Ino>,
    inodes: BTreeMap<Ino, Vec<u8>>,
}

impl Disk {
    fn apply(&mut self, op: &Op) {
        match op {
            Op::Create { path, ino } => {
                self.inodes.entry(*ino).or_default();
                self.names.insert(path.clone(), *ino);
            }
            Op::Write { ino, off, data } => {
                let f = self.inodes.entry(*ino).or_default();
                let end = *off as usize + data.len();
                if f.len() < end {
                    f.resize(end, 0); // a hole reads as zeros
                }
                f[*off as usize..end].copy_from_slice(data);
            }
            Op::Truncate { ino, len } => self.inodes.entry(*ino).or_default().resize(*len as usize, 0),
            Op::Rename { from, to } => {
                if let Some(ino) = self.names.remove(from) {
                    self.names.insert(to.clone(), ino);
                }
            }
            Op::Unlink { path } => {
                self.names.remove(path);
            }
            Op::Fsync { .. } | Op::FsyncDir | Op::Marker(_) => {}
        }
    }

    /// What a program that lists the directory and reads each file would see.
    pub fn files(&self) -> BTreeMap<&str, &[u8]> {
        self.names.iter().map(|(n, i)| (n.as_str(), self.inodes.get(i).map(|v| v.as_slice()).unwrap_or(&[]))).collect()
    }

    pub fn write_to(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        for (name, data) in self.files() {
            std::fs::write(dir.join(name), data)?;
        }
        Ok(())
    }

    fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.files().hash(&mut h);
        h.finish()
    }
}

/// The trace with each write cut into sector pieces, each remembering the original operation's index.
fn split(trace: &Trace, sector: usize) -> Vec<(Op, usize)> {
    let mut out = Vec::new();
    for (i, op) in trace.ops.iter().enumerate() {
        match op {
            Op::Write { ino, off, data } if data.len() > 1 => {
                let (mut at, end) = (*off, *off + data.len() as u64);
                while at < end {
                    let cut = ((at / sector as u64 + 1) * sector as u64).min(end);
                    let piece = data[(at - off) as usize..(cut - off) as usize].to_vec();
                    out.push((Op::Write { ino: *ino, off: at, data: piece }, i));
                    at = cut;
                }
            }
            _ => out.push((op.clone(), i)),
        }
    }
    out
}

static DIRS: AtomicU64 = AtomicU64::new(0);

/// Try every crash point. `check(dir, acked)` runs recovery on a directory holding one possible post-crash disk and says
/// whether the result is right; `acked` is how many markers the program had emitted before the crash.
pub fn explore(trace: &Trace, cfg: &Config, mut check: impl FnMut(&Path, usize) -> Result<Verdict, String>) -> Report {
    let ops = split(trace, cfg.sector);
    let n = ops.len();
    let mut rng = Rng(cfg.seed | 1);
    let mut rep = Report::default();
    let mut seen: BTreeSet<(u64, usize)> = BTreeSet::new();
    let first = ops.iter().position(|(_, orig)| *orig >= trace.start).unwrap_or(n);
    let mut durable: Vec<bool> = (0..n).map(|j| j < first).collect(); // the starting state is on disk
    let work = std::env::temp_dir().join(format!("anneal_crash_{}_{}", std::process::id(), DIRS.fetch_add(1, Ordering::Relaxed)));
    for i in first..=n {
        // Ops before `i` that a completed sync covers.
        if i > 0 {
            match &ops[i - 1].0 {
                Op::Fsync { ino } => {
                    for j in 0..i {
                        if matches!(&ops[j].0, Op::Write { ino: x, .. } | Op::Truncate { ino: x, .. } if x == ino) {
                            durable[j] = true;
                        }
                    }
                }
                Op::FsyncDir => {
                    for j in 0..i {
                        if ops[j].0.is_name_op() {
                            durable[j] = true;
                        }
                    }
                }
                _ => {}
            }
        }
        rep.crash_points += 1;
        let acked = ops[..i].iter().filter(|(o, _)| matches!(o, Op::Marker(_))).count();
        let free: Vec<usize> = (0..i).filter(|&j| ops[j].0.persistable() && !durable[j]).collect();
        let mut subsets: Vec<Vec<usize>> = Vec::new(); // indices of the free ops that persisted
        match cfg.model {
            Model::Ordered => {
                // A prefix of the whole trace persisted: it must contain every durable op, so it ends at or after the last one.
                let last_durable = (0..i).filter(|&j| durable[j] && ops[j].0.persistable()).max();
                let from = last_durable.map_or(0, |j| j + 1);
                for p in from..=i {
                    subsets.push(free.iter().copied().filter(|&j| j < p).collect());
                }
            }
            Model::Strict if free.len() <= cfg.exhaustive_up_to => {
                for mask in 0u32..(1 << free.len()) {
                    subsets.push(free.iter().enumerate().filter(|(b, _)| mask >> b & 1 == 1).map(|(_, &j)| j).collect());
                }
            }
            Model::Strict => {
                subsets.push(vec![]);
                subsets.push(free.clone());
                for k in 0..free.len() {
                    subsets.push(vec![free[k]]);
                    subsets.push(free.iter().copied().filter(|&j| j != free[k]).collect());
                }
                for _ in 0..cfg.samples {
                    subsets.push(free.iter().copied().filter(|_| rng.next() & 1 == 1).collect());
                }
            }
        }
        for persisted in subsets {
            rep.states_generated += 1;
            let keep: BTreeSet<usize> = persisted.iter().copied().collect();
            let mut disk = Disk::default();
            for j in 0..i {
                if ops[j].0.persistable() && (durable[j] || keep.contains(&j)) {
                    disk.apply(&ops[j].0);
                }
            }
            if !seen.insert((disk.fingerprint(), acked)) {
                continue;
            }
            rep.states_checked += 1;
            let dir: PathBuf = work.clone();
            let _ = std::fs::remove_dir_all(&dir);
            disk.write_to(&dir).expect("materialize the crash state");
            let result = check(&dir, acked);
            let describe = |message: String| Failure {
                crash_before: ops.get(i).map_or(trace.ops.len(), |o| o.1),
                acked,
                lost: free
                    .iter()
                    .filter(|j| !keep.contains(j))
                    .map(|&j| ops[j].0.describe())
                    .fold(Vec::<String>::new(), |mut v, d| {
                        if v.last() != Some(&d) && !v.contains(&d) {
                            v.push(d);
                        }
                        v
                    }),
                persisted_unsynced: keep.len(),
                message,
            };
            match result {
                Ok(Verdict::Fine) => {}
                Ok(Verdict::DurabilityLoss { acked: a, recovered: r }) => {
                    rep.durability_losses += 1;
                    if rep.first_loss.is_none() {
                        rep.first_loss = Some(describe(format!("acknowledged {a} operations, recovered {r}")));
                    }
                }
                Err(m) => {
                    rep.failure_count += 1;
                    if rep.failures.len() < 3 {
                        rep.failures.push(describe(m));
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    rep
}
