//! Input for the checks: seeded logs of out-of-order records (with or without stragglers), and random scenarios that
//! pick a window kind, bounds, a trigger, channel sizes and a crash rate.

use crate::model::{Accumulation, Kind, Rec, Trigger};
use crate::runtime::{Config, Mode, Rng, Runtime};
use crate::window::WindowOp;

/// `partitions` logs of records whose event time is at most `disorder` behind the newest earlier record of the same partition.
/// With `stragglers`, about 1 record in 12 is delayed much further.
pub(crate) fn gen_log(
    rng: &mut Rng,
    partitions: usize,
    per_partition: usize,
    keys: u64,
    disorder: i64,
    stragglers: Option<i64>,
) -> Vec<Vec<Rec>> {
    let mut id = 0;
    let origin = rng.range(-300, 300); // negative event times exercise euclidean window alignment
    (0..partitions)
        .map(|_| {
            let mut front = origin + rng.range(0, 20);
            let n = rng.below(per_partition as u64 + 1) as usize;
            (0..n)
                .map(|_| {
                    front += if rng.below(15) == 0 {
                        rng.range(10, 60)
                    } else {
                        rng.range(0, 3)
                    }; // occasional gaps separate sessions
                    let mut delay = rng.range(0, disorder);
                    if let Some(extra) = stragglers
                        && rng.below(12) == 0
                    {
                        delay = disorder + rng.range(1, extra);
                    }
                    id += 1;
                    Rec {
                        id,
                        stream: rng.below(2) as u8,
                        key: rng.below(keys) as u32,
                        ts: front - delay,
                        val: rng.range(-100, 100),
                    }
                })
                .collect()
        })
        .collect()
}
/// How far behind its partition's running maximum the latest straggler is.
pub(crate) fn max_disorder(log: &[Vec<Rec>]) -> i64 {
    log.iter()
        .map(|p| {
            p.iter()
                .fold((i64::MIN, 0), |(seen, worst), r| {
                    let seen = seen.max(r.ts);
                    (seen, i64::max(worst, seen - r.ts))
                })
                .1
        })
        .max()
        .unwrap_or(0)
}

pub(crate) struct Scenario {
    pub(crate) log: Vec<Vec<Rec>>,
    pub(crate) cfg: Config,
    pub(crate) kind: Kind,
    pub(crate) lateness: i64,
    pub(crate) trigger: Trigger,
    pub(crate) accumulation: Accumulation,
}
pub(crate) fn scenario(rng: &mut Rng, in_bounds: bool) -> Scenario {
    let kind = match rng.below(3) {
        0 => Kind::Tumbling {
            size: rng.range(1, 25),
        },
        1 => {
            let size = rng.range(2, 30);
            Kind::Sliding {
                size,
                slide: rng.range(1, size),
            }
        }
        _ => Kind::Session {
            gap: rng.range(1, 15),
        },
    };
    let (bound, lateness) = (
        rng.range(0, 12),
        if rng.below(2) == 0 {
            0
        } else {
            rng.range(1, 12)
        },
    );
    let trigger = [
        Trigger::OnWatermark,
        Trigger::EarlyEvery(1 + rng.below(4)),
        Trigger::PerRecord,
    ][rng.below(3) as usize];
    let accumulation = if !matches!(kind, Kind::Session { .. }) && rng.below(2) == 0 {
        Accumulation::Discarding
    } else {
        Accumulation::Accumulating
    };
    let partitions = 1 + rng.below(4) as usize;
    let log = if in_bounds {
        gen_log(
            rng,
            partitions,
            60,
            1 + partitions as u64 * 2,
            bound + lateness,
            None,
        )
    } else {
        gen_log(
            rng,
            partitions,
            60,
            1 + partitions as u64 * 2,
            bound + lateness,
            Some(60),
        )
    };
    let cfg = Config {
        ops: 1 + rng.below(3) as usize,
        bound,
        capacity: 2 + rng.below(7) as usize,
        mode: Mode::ExactlyOnce,
        checkpoint_every: 3 + rng.below(60),
        crash_every: 30 + rng.below(250),
        max_crashes: 8,
        op_speed: 1 + rng.below(6),
    };
    Scenario {
        log,
        cfg,
        kind,
        lateness,
        trigger,
        accumulation,
    }
}
pub(crate) fn run_windows(sc: &Scenario, seed: u64) -> Runtime<'_, WindowOp> {
    let mut rt = Runtime::new(
        sc.cfg,
        &sc.log,
        WindowOp::new(sc.kind, sc.lateness, sc.trigger, sc.accumulation),
    );
    rt.run(&mut Rng::new(seed));
    rt
}
