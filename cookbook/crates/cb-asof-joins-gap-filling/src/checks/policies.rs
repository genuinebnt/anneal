//! The order and duplicate policies, and the table of ASOF match rates against tolerance on an irregular sensor.

use std::collections::BTreeMap;

use crate::asof::{AsofCfg, Dir, asof_merge};
use crate::checks::random::{Rng, rand_events};
use crate::events::{DupPolicy, Ev, NormErr, OrderPolicy, normalize};

pub fn test_policies(rng: &mut Rng) {
    let rows = vec![
        Ev {
            ts: 5,
            key: 1,
            val: 1.0,
        },
        Ev {
            ts: 3,
            key: 1,
            val: 2.0,
        },
        Ev {
            ts: 5,
            key: 1,
            val: 3.0,
        },
        Ev {
            ts: 5,
            key: 2,
            val: 4.0,
        },
    ];
    assert_eq!(
        normalize(&rows, OrderPolicy::Reject, DupPolicy::Keep),
        Err(NormErr::OutOfOrder { index: 1 })
    );
    assert_eq!(
        normalize(&rows, OrderPolicy::Sort, DupPolicy::Error),
        Err(NormErr::Duplicate { ts: 5, key: 1 })
    );
    let last = normalize(&rows, OrderPolicy::Sort, DupPolicy::Last).unwrap();
    assert_eq!(
        last,
        vec![
            Ev {
                ts: 3,
                key: 1,
                val: 2.0
            },
            Ev {
                ts: 5,
                key: 1,
                val: 3.0
            },
            Ev {
                ts: 5,
                key: 2,
                val: 4.0
            }
        ]
    );
    let mean = normalize(&rows, OrderPolicy::Sort, DupPolicy::Mean).unwrap();
    assert_eq!(
        mean[1],
        Ev {
            ts: 5,
            key: 1,
            val: 2.0
        }
    );
    for _ in 0..2000 {
        let rows = rand_events(rng, 30, 10, 3);
        let kept = normalize(&rows, OrderPolicy::Sort, DupPolicy::Keep).unwrap();
        assert_eq!(kept.len(), rows.len());
        assert!(kept.windows(2).all(|w| w[0].ts <= w[1].ts));
        // stability: for equal ts the original relative order is preserved
        for ts in 0..=10 {
            let orig: Vec<Ev> = rows.iter().copied().filter(|e| e.ts == ts).collect();
            let now: Vec<Ev> = kept.iter().copied().filter(|e| e.ts == ts).collect();
            assert_eq!(orig, now);
        }
        for d in [DupPolicy::First, DupPolicy::Last, DupPolicy::Mean] {
            let n = normalize(&rows, OrderPolicy::Sort, d).unwrap();
            let mut seen = std::collections::HashSet::new();
            assert!(
                n.iter().all(|e| seen.insert((e.ts, e.key))),
                "{d:?}: duplicates remain"
            );
            let distinct: std::collections::HashSet<_> =
                rows.iter().map(|e| (e.ts, e.key)).collect();
            assert_eq!(n.len(), distinct.len());
        }
        let naive_last: BTreeMap<(i64, u32), u64> = kept
            .iter()
            .map(|e| ((e.ts, e.key), e.val.to_bits()))
            .collect();
        let got: BTreeMap<(i64, u32), u64> = normalize(&rows, OrderPolicy::Sort, DupPolicy::Last)
            .unwrap()
            .iter()
            .map(|e| ((e.ts, e.key), e.val.to_bits()))
            .collect();
        assert_eq!(got, naive_last);
    }
    println!("order/duplicate policies (reject, stable sort, first/last/mean/error): ok");
}

pub fn test_tolerance_table(rng: &mut Rng) {
    // irregular sensor (jittered 1s sampling with dropouts) aligned to a regular 1s grid by a backward asof with tolerance
    let sensor: Vec<Ev> = {
        let mut t = 0;
        (0..2000)
            .map(|_| {
                t += if rng.chance(8) { rng.range(2, 30) } else { 1 } * 1000 + rng.range(-120, 120);
                Ev {
                    ts: t,
                    key: 0,
                    val: 1.0,
                }
            })
            .collect()
    };
    let grid: Vec<Ev> = (1..=(sensor.last().unwrap().ts / 1000))
        .map(|s| Ev {
            ts: s * 1000,
            key: 0,
            val: 0.0,
        })
        .collect();
    println!("\nirregular sensor -> regular 1 s grid, backward asof: match rate vs tolerance");
    println!("  {:>10} {:>10}", "tolerance", "matched");
    let mut prev = 0;
    for tol in [
        Some(0),
        Some(100),
        Some(500),
        Some(1000),
        Some(2000),
        Some(10_000),
        None,
    ] {
        let cfg = AsofCfg {
            dir: Dir::Backward,
            tolerance: tol,
            allow_exact: true,
            dup: DupPolicy::Last,
            skip_nan: false,
        };
        let m = asof_merge(&grid, &sensor, &cfg).iter().flatten().count();
        println!(
            "  {:>10} {:>9.1}%",
            tol.map_or("inf".into(), |t| format!("{t} ms")),
            100.0 * m as f64 / grid.len() as f64
        );
        assert!(m >= prev, "a larger tolerance can only add matches");
        prev = m;
    }
    assert_eq!(
        prev,
        grid.len()
            - asof_merge(
                &grid,
                &sensor,
                &AsofCfg {
                    dir: Dir::Backward,
                    tolerance: None,
                    allow_exact: true,
                    dup: DupPolicy::Last,
                    skip_nan: false
                }
            )
            .iter()
            .filter(|m| m.is_none())
            .count()
    );
}
