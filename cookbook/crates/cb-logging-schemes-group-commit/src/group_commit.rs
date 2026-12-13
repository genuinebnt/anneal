//! Part 2: group commit with real threads. A single-queue device whose fsync persists a whole batch (and can crash
//! at the n-th one), the leader / follower commit protocol on a condition variable, and a runner that drives
//! many committing threads in either mode.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) struct DevInner {
    durable: Vec<u64>,
    fsyncs: u64,
    crash_at: Option<u64>,
    crashed: bool,
    keep_batch_on_crash: bool,
}

/// A single-queue "disk": fsync takes `cost` and persists a whole batch atomically (or crashes at the configured one).
pub(crate) struct Device {
    pub(crate) inner: Mutex<DevInner>,
    cost: Duration,
}

impl Device {
    pub(crate) fn new(cost: Duration, crash_at: Option<u64>, keep_batch_on_crash: bool) -> Device {
        Device {
            inner: Mutex::new(DevInner {
                durable: vec![],
                fsyncs: 0,
                crash_at,
                crashed: false,
                keep_batch_on_crash,
            }),
            cost,
        }
    }
    fn fsync(&self, batch: &[u64]) -> Result<(), ()> {
        let mut g = self.inner.lock().unwrap();
        if g.crashed {
            return Err(());
        }
        std::thread::sleep(self.cost); // the device is busy: one fsync at a time
        g.fsyncs += 1;
        if Some(g.fsyncs) == g.crash_at {
            g.crashed = true;
            if g.keep_batch_on_crash {
                g.durable.extend_from_slice(batch); // data reached the platter but the ack never made it back
            }
            return Err(());
        }
        g.durable.extend_from_slice(batch);
        Ok(())
    }
    pub(crate) fn snapshot(&self) -> (Vec<u64>, u64) {
        let g = self.inner.lock().unwrap();
        (g.durable.clone(), g.fsyncs)
    }
}

pub(crate) struct GlState {
    pending: Vec<u64>,
    pub(crate) appended: u64,
    durable_upto: u64,
    flushing: bool,
    failed: bool,
}

pub(crate) struct GroupLog<'a> {
    pub(crate) st: Mutex<GlState>,
    cv: Condvar,
    dev: &'a Device,
    delay: Duration,
}

impl<'a> GroupLog<'a> {
    pub(crate) fn new(dev: &'a Device, delay: Duration) -> Self {
        GroupLog {
            st: Mutex::new(GlState {
                pending: vec![],
                appended: 0,
                durable_upto: 0,
                flushing: false,
                failed: false,
            }),
            cv: Condvar::new(),
            dev,
            delay,
        }
    }

    /// Append the commit record and return only when it is durable. The first waiter becomes the LEADER and fsyncs every
    /// record appended so far; followers sleep on the condition variable and are released by the leader's fsync.
    pub(crate) fn commit(&self, tx: u64) -> Result<(), ()> {
        let mut g = self.st.lock().unwrap();
        g.appended += 1;
        let my = g.appended;
        g.pending.push(tx);
        loop {
            if g.failed {
                return Err(());
            }
            if g.durable_upto >= my {
                return Ok(());
            }
            if !g.flushing {
                g.flushing = true;
                if !self.delay.is_zero() {
                    drop(g);
                    std::thread::sleep(self.delay); // commit_delay: give other committers a chance to join the batch
                    g = self.st.lock().unwrap();
                }
                let batch = std::mem::take(&mut g.pending);
                let upto = g.appended;
                drop(g);
                let r = self.dev.fsync(&batch);
                g = self.st.lock().unwrap();
                g.flushing = false;
                match r {
                    Ok(()) => g.durable_upto = upto,
                    Err(()) => g.failed = true,
                }
                self.cv.notify_all();
            } else {
                g = self.cv.wait(g).unwrap();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Mode {
    PerCommit,
    Group(Duration),
}

pub(crate) struct RunResult {
    pub(crate) acked: Vec<u64>,
    pub(crate) durable: Vec<u64>,
    pub(crate) fsyncs: u64,
    pub(crate) elapsed: Duration,
    pub(crate) total_latency: Duration,
}

pub(crate) fn run_commits(
    mode: Mode,
    threads: u64,
    per_thread: u64,
    cost: Duration,
    crash_at: Option<u64>,
    keep: bool,
) -> RunResult {
    let dev = Device::new(cost, crash_at, keep);
    let gl = GroupLog::new(
        &dev,
        if let Mode::Group(d) = mode {
            d
        } else {
            Duration::ZERO
        },
    );
    let acked = Mutex::new(Vec::new());
    let lat = Mutex::new(Duration::ZERO);
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            let (gl, dev, acked, lat) = (&gl, &dev, &acked, &lat);
            s.spawn(move || {
                for i in 0..per_thread {
                    let tx = t * 1_000_000 + i;
                    let t0 = Instant::now();
                    let r = match mode {
                        Mode::PerCommit => dev.fsync(&[tx]),
                        Mode::Group(_) => gl.commit(tx),
                    };
                    if r.is_ok() {
                        *lat.lock().unwrap() += t0.elapsed();
                        acked.lock().unwrap().push(tx); // the client is told "committed" only now
                    } else {
                        break; // device failed: this and later commits are not acknowledged
                    }
                }
            });
        }
    });
    let elapsed = start.elapsed();
    let (durable, fsyncs) = dev.snapshot();
    RunResult {
        acked: acked.into_inner().unwrap(),
        durable,
        fsyncs,
        elapsed,
        total_latency: lat.into_inner().unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_committer_pays_one_fsync_per_commit() {
        let dev = Device::new(Duration::ZERO, None, false);
        let gl = GroupLog::new(&dev, Duration::ZERO);
        for tx in 0..5 {
            gl.commit(tx).unwrap();
        }
        assert_eq!(dev.snapshot(), ((0..5).collect(), 5));
    }

    #[test]
    fn a_crash_can_make_a_batch_durable_without_acknowledging_it() {
        let dev = Device::new(Duration::ZERO, Some(2), true);
        assert!(dev.fsync(&[1]).is_ok());
        assert!(dev.fsync(&[2, 3]).is_err(), "the second fsync crashes");
        assert!(
            dev.fsync(&[4]).is_err(),
            "a crashed device takes nothing more"
        );
        assert_eq!(dev.snapshot(), (vec![1, 2, 3], 2));
    }
}
