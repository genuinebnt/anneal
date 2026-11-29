//! The pipeline breaker: building a shared hash table, three ways (`Mode`). Serial (one thread inserts everything),
//! Striped (64 lock-protected stripes) and Partitioned (thread-local partition buffers, then one table per partition
//! with no sharing at all).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Mutex;
use std::thread;
use std::time::Instant;

use crate::morsels::{Morsels, run_pipeline};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    Serial,
    Striped,
    Partitioned,
}

pub(crate) fn h(k: u32) -> usize {
    ((k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize
}

/// A hash table split into parts; part = h(key) % parts. Serial has 1 part, Striped 64, Partitioned 16.
pub(crate) struct PartTable<V> {
    parts: Vec<HashMap<u32, V>>,
}
impl<V: Copy> PartTable<V> {
    pub(crate) fn get(&self, k: u32) -> Option<V> {
        self.parts[h(k) % self.parts.len()].get(&k).copied()
    }
}

const STRIPES: usize = 64;
pub(crate) const PARTS: usize = 16;

/// Pipeline-breaker build. `scan` is the pipeline body: it turns a morsel into (key, value) rows via the `emit` callback.
/// Returns the table and the SERIAL seconds spent (the Amdahl term).
pub(crate) fn build_table<V: Copy + Send + Sync, F>(
    workers: usize,
    total: usize,
    morsel: usize,
    mode: Mode,
    scan: F,
) -> (PartTable<V>, f64)
where
    F: Fn(Range<usize>, &mut dyn FnMut(u32, V)) + Sync,
{
    match mode {
        Mode::Serial => {
            let locals = run_pipeline(workers, total, morsel, Vec::<(u32, V)>::new, |l, r| {
                scan(r, &mut |k, v| l.push((k, v)))
            });
            let t = Instant::now(); // everything below runs on a single thread
            let mut m = HashMap::with_capacity(locals.iter().map(Vec::len).sum());
            for (k, v) in locals.into_iter().flatten() {
                m.insert(k, v);
            }
            (PartTable { parts: vec![m] }, t.elapsed().as_secs_f64())
        }
        Mode::Striped => {
            let stripes: Vec<Mutex<HashMap<u32, V>>> =
                (0..STRIPES).map(|_| Mutex::new(HashMap::new())).collect();
            run_pipeline(
                workers,
                total,
                morsel,
                || (),
                |_, r| {
                    scan(r, &mut |k, v| {
                        stripes[h(k) % STRIPES].lock().unwrap().insert(k, v);
                    })
                },
            );
            (
                PartTable {
                    parts: stripes
                        .into_iter()
                        .map(|m| m.into_inner().unwrap())
                        .collect(),
                },
                0.0,
            )
        }
        Mode::Partitioned => {
            // Phase 1: thread-local partition buffers. Phase 2: one task per partition, built without any sharing.
            let locals = run_pipeline(
                workers,
                total,
                morsel,
                || {
                    (0..PARTS)
                        .map(|_| Vec::<(u32, V)>::new())
                        .collect::<Vec<_>>()
                },
                |l, r| scan(r, &mut |k, v| l[h(k) % PARTS].push((k, v))),
            );
            let tasks = Morsels::new(PARTS, 1);
            let built: Vec<Vec<(usize, HashMap<u32, V>)>> = thread::scope(|s| {
                let hs: Vec<_> = (0..workers)
                    .map(|_| {
                        s.spawn(|| {
                            let mut mine = vec![];
                            while let Some(p) = tasks.take() {
                                let p = p.start;
                                let mut m = HashMap::new();
                                for l in &locals {
                                    m.extend(l[p].iter().copied());
                                }
                                mine.push((p, m));
                            }
                            mine
                        })
                    })
                    .collect();
                hs.into_iter().map(|x| x.join().unwrap()).collect()
            });
            let mut parts: Vec<HashMap<u32, V>> = (0..PARTS).map(|_| HashMap::new()).collect();
            for (p, m) in built.into_iter().flatten() {
                parts[p] = m;
            }
            (PartTable { parts }, 0.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_build_mode_gives_the_same_table() {
        let scan = |r: Range<usize>, emit: &mut dyn FnMut(u32, u32)| {
            for i in r {
                if i % 3 != 0 {
                    emit(i as u32, (i * 2) as u32);
                }
            }
        };
        for mode in [Mode::Serial, Mode::Striped, Mode::Partitioned] {
            let (t, _) = build_table::<u32, _>(4, 5000, 64, mode, scan);
            for k in 0..5000u32 {
                let want = (k % 3 != 0).then_some(k * 2);
                assert_eq!(t.get(k), want, "{mode:?} key {k}");
            }
        }
    }

    #[test]
    fn only_the_serial_build_reports_serial_time() {
        let scan =
            |r: Range<usize>, emit: &mut dyn FnMut(u32, ())| r.for_each(|i| emit(i as u32, ()));
        assert_eq!(build_table::<(), _>(2, 100, 8, Mode::Striped, scan).1, 0.0);
        assert_eq!(
            build_table::<(), _>(2, 100, 8, Mode::Partitioned, scan).1,
            0.0
        );
    }
}
