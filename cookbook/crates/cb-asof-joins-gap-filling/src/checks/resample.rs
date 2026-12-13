//! Resampling against the oracle with every fill rule, and one small series printed with each rule.

use crate::checks::random::Rng;
use crate::resample::{Fill, resample, resample_oracle};

pub fn test_resample(rng: &mut Rng) {
    for case in 0..3000 {
        let mut series: Vec<(i64, f64)> = (0..rng.below(20))
            .map(|_| {
                (
                    rng.range(-5, 55),
                    if rng.chance(20) {
                        f64::NAN
                    } else {
                        rng.range(-8, 8) as f64
                    },
                )
            })
            .collect();
        series.sort_by_key(|p| p.0);
        let step = rng.range(1, 9);
        let start = rng.range(-3, 10);
        let end = start + rng.range(0, 60);
        for fill in [
            Fill::Null,
            Fill::Zero,
            Fill::Ffill,
            Fill::LastObs,
            Fill::Linear,
        ] {
            let (got, want) = (
                resample(&series, start, end, step, fill),
                resample_oracle(&series, start, end, step, fill),
            );
            let bits = |v: &[(i64, Option<f64>)]| {
                v.iter()
                    .map(|&(t, x)| (t, x.map(f64::to_bits)))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                bits(&got),
                bits(&want),
                "resample case {case} {fill:?} step {step} [{start},{end})"
            );
        }
    }
    let s = [(1, 10.0), (2, 20.0), (14, 40.0), (15, f64::NAN)];
    let show = |f| {
        resample(&s, 0, 20, 5, f)
            .iter()
            .map(|p| p.1)
            .collect::<Vec<_>>()
    };
    println!("resample [(1,10),(2,20),(14,40),(15,NaN)] into 4 buckets of 5:");
    for f in [
        Fill::Null,
        Fill::Zero,
        Fill::Ffill,
        Fill::LastObs,
        Fill::Linear,
    ] {
        println!("  {f:<8?} {:?}", show(f));
    }
    assert_eq!(show(Fill::Null), vec![Some(15.0), None, Some(40.0), None]);
    assert_eq!(
        show(Fill::Ffill),
        vec![Some(15.0), Some(15.0), Some(40.0), Some(40.0)]
    );
    assert_eq!(
        show(Fill::LastObs),
        vec![Some(15.0), Some(20.0), Some(40.0), Some(40.0)],
        "last RAW observation (20), not the bucket mean (15)"
    );
    assert_eq!(
        show(Fill::Linear),
        vec![Some(15.0), Some(27.5), Some(40.0), None]
    );
    println!("resample (5 fill rules, NaN ignored) vs oracle on 3000 cases: ok");
}
