//! The random workloads: write, query, flush, compact, delete, retention and four kinds of crash, checked against
//! the oracle after every operation batch.

use std::collections::BTreeSet;

use crate::checks::oracle::Oracle;
use crate::corpus::{Rng, rand_batch, rand_matchers};
use crate::disk::{EngineError, Failpoint};
use crate::engine::Engine;
use crate::matchers::{Labels, Matcher, Op};
use crate::query::{AGGS, downsample};

/// The counters the workloads keep. `Debug` prints them all.
#[derive(Default, Debug)]
pub struct WorkloadStats {
    ops: u64,
    writes: u64,
    rejected: u64,
    pub(crate) clean_crashes: u64,
    pub(crate) torn: u64,
    pub(crate) flush_crashes: u64,
    pub(crate) compact_crashes: u64,
    pub(crate) checks: u64,
    max_blocks: usize,
}

fn same_raw(a: &[(Labels, Vec<(i64, u64)>)], b: &[(Labels, Vec<(i64, u64)>)]) -> bool {
    a == b
}
fn full_check(e: &mut Engine, o: &Oracle, rng: &mut Rng, ctx: &str, st: &mut WorkloadStats) {
    let all = [Matcher::new("__name__", Op::Re, ".*").unwrap()];
    assert!(
        same_raw(
            &e.query_raw(&all, i64::MIN, i64::MAX),
            &o.query_raw(&all, i64::MIN, i64::MAX)
        ),
        "{ctx}: full scan differs"
    );
    for _ in 0..3 {
        let ms = rand_matchers(rng);
        let (a, b) = (rng.range(0, 300), rng.range(0, 300));
        let (mint, maxt) = (a.min(b), a.max(b));
        let (got, want) = (e.query_raw(&ms, mint, maxt), o.query_raw(&ms, mint, maxt));
        assert!(
            same_raw(&got, &want),
            "{ctx}: raw query {ms:?} [{mint},{maxt}] differs\n got {got:?}\nwant {want:?}"
        );
        let step = rng.range(1, 40);
        let agg = *rng.pick(&AGGS);
        let (g, w) = (e.query_range(&ms, mint, maxt + 1, step, agg), {
            o.query_raw(&ms, mint, maxt)
                .into_iter()
                .map(|(l, p)| (l, downsample(&p, mint, maxt + 1, step, agg)))
                .filter(|(_, v)| !v.is_empty())
                .collect::<Vec<_>>()
        });
        let bits = |x: &[(Labels, Vec<(i64, f64)>)]| {
            x.iter()
                .map(|(l, v)| {
                    (
                        l.clone(),
                        v.iter().map(|&(t, f)| (t, f.to_bits())).collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(bits(&g), bits(&w), "{ctx}: {agg:?} step {step} differs");
        st.checks += 1;
    }
}

pub(crate) fn run_workload(seed: u64, st: &mut WorkloadStats, ooo: &mut u64) {
    let mut rng = Rng::new(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let (mut e, mut o) = (Engine::new(usize::MAX), Oracle::new());
    let mut base = 0i64;
    let ctx_of = |i: usize| format!("seed {seed} op {i}");
    for i in 0..rng.range(20, 90) as usize {
        st.ops += 1;
        let ctx = ctx_of(i);
        match rng.below(100) {
            0..=44 => {
                base += rng.range(0, 6);
                let batch = rand_batch(&mut rng, base);
                let (r_e, r_o) = (e.write(&batch), o.write(&batch));
                assert_eq!(r_e, r_o, "{ctx}: write verdict");
                st.writes += 1;
                st.rejected += r_e.is_err() as u64;
            }
            45..=54 => {
                let upto = rng.range(0, 320);
                e.flush(upto).unwrap();
            }
            55..=62 => {
                e.compact().unwrap();
                let mut spans: Vec<(i64, i64)> =
                    e.disk.blocks.iter().map(|b| (b.mint, b.maxt)).collect();
                spans.sort();
                assert!(
                    spans.windows(2).all(|w| w[0].1 < w[1].0),
                    "{ctx}: blocks overlap after compaction {spans:?}"
                );
                assert!(
                    e.disk.blocks.iter().all(|b| b.tombstones.is_empty()),
                    "{ctx}: tombstones remain"
                );
            }
            63..=70 => {
                let ms = rand_matchers(&mut rng);
                let (a, b) = (rng.range(0, 300), rng.range(0, 300));
                e.delete(&ms, a.min(b), a.max(b));
                o.delete(&ms, a.min(b), a.max(b));
            }
            71..=73 => {
                let cutoff = o.floor.max(0) + rng.range(0, 40);
                e.apply_retention(cutoff);
                o.retention(cutoff);
            }
            74..=89 => full_check(&mut e, &o, &mut rng, &ctx, st),
            _ => {
                // crash at a random point
                *ooo += e.stats.ooo_writes;
                let kind = rng.below(4);
                match kind {
                    0 => st.clean_crashes += 1,
                    1 => {
                        e.fail = Some(Failpoint::TornWal(rng.next()));
                        let batch = rand_batch(&mut rng, base);
                        assert_eq!(
                            e.write(&batch),
                            e_result(&batch, o.floor),
                            "{ctx}: torn write verdict"
                        );
                        st.torn += 1;
                    }
                    2 => {
                        e.fail = Some(Failpoint::AfterFlushBlock);
                        let r = e.flush(rng.range(0, 320));
                        // with nothing to flush there is no block and no crash point: still a valid clean state
                        assert!(r.is_ok() || r == Err(EngineError::Crashed));
                        st.flush_crashes += 1;
                    }
                    _ => {
                        e.fail = Some(Failpoint::AfterNewBlock);
                        let r = e.compact();
                        assert!(r.is_ok() || r == Err(EngineError::Crashed));
                        st.compact_crashes += 1;
                    }
                }
                let wal_before = e.disk.wal.len();
                let disk = e.into_disk();
                e = Engine::recover(disk, usize::MAX);
                assert!(e.disk.wal.len() <= wal_before + 1_000_000);
                let parents: BTreeSet<u64> = e
                    .disk
                    .blocks
                    .iter()
                    .flat_map(|b| b.parents.iter().copied())
                    .collect();
                assert!(
                    e.disk.blocks.iter().all(|b| !parents.contains(&b.id)),
                    "{ctx}: parent block survived recovery"
                );
                full_check(
                    &mut e,
                    &o,
                    &mut rng,
                    &format!("{ctx} after crash kind {kind}"),
                    st,
                );
            }
        }
        st.max_blocks = st.max_blocks.max(e.disk.blocks.len());
    }
    *ooo += e.stats.ooo_writes;
    // idempotent recovery: crashing again right away changes nothing
    let disk = e.into_disk();
    let mut e = Engine::recover(disk, usize::MAX);
    full_check(&mut e, &o, &mut rng, &format!("seed {seed} final"), st);
    let disk2 = e.into_disk();
    let mut e2 = Engine::recover(disk2, usize::MAX);
    full_check(&mut e2, &o, &mut rng, &format!("seed {seed} final x2"), st);
}

/// Torn write helper: the batch is invisible to the oracle unless the engine rejected it before touching the log.
fn e_result(batch: &[(Labels, i64, f64)], floor: i64) -> Result<(), EngineError> {
    match batch.iter().find(|(_, t, _)| *t < floor) {
        Some((_, t, _)) => Err(EngineError::TooOld { ts: *t, floor }),
        None => Err(EngineError::Crashed),
    }
}
