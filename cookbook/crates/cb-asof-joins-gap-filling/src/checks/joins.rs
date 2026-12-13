//! The ASOF joins against the oracle on random cases and on a hand-written trades/quotes example, then the window and
//! interval joins against theirs.

use crate::asof::{AsofCfg, Dir, asof_bsearch, asof_merge, asof_oracle};
use crate::checks::random::{Rng, rand_events};
use crate::events::{DupPolicy, Ev, OrderPolicy, normalize};
use crate::window::{Iv, interval_join, interval_oracle, window_join, window_oracle};

pub fn test_asof(rng: &mut Rng) {
    let (mut total, mut matched) = (0u64, 0u64);
    for case in 0..3000 {
        let left = normalize(
            &rand_events(rng, 25, 40, 3),
            OrderPolicy::Sort,
            DupPolicy::Keep,
        )
        .unwrap();
        let right = normalize(
            &rand_events(rng, 25, 40, 3),
            OrderPolicy::Sort,
            DupPolicy::Keep,
        )
        .unwrap();
        let cfg = AsofCfg {
            dir: [Dir::Backward, Dir::Forward, Dir::Nearest][rng.below(3) as usize],
            tolerance: [None, Some(0), Some(1), Some(3), Some(10)][rng.below(5) as usize],
            allow_exact: rng.chance(70),
            dup: [DupPolicy::First, DupPolicy::Last][rng.below(2) as usize],
            skip_nan: rng.chance(50),
        };
        let want = asof_oracle(&left, &right, &cfg);
        assert_eq!(
            asof_merge(&left, &right, &cfg),
            want,
            "case {case} merge {cfg:?}\nL {left:?}\nR {right:?}"
        );
        assert_eq!(
            asof_bsearch(&left, &right, &cfg),
            want,
            "case {case} bsearch {cfg:?}"
        );
        // the binary-search join does not care about left order
        let mut shuffled = left.clone();
        for i in (1..shuffled.len()).rev() {
            shuffled.swap(i, rng.below(i as u64 + 1) as usize);
        }
        assert_eq!(
            asof_bsearch(&shuffled, &right, &cfg),
            asof_oracle(&shuffled, &right, &cfg),
            "case {case} unsorted left"
        );
        total += want.len() as u64;
        matched += want.iter().flatten().count() as u64;
    }
    // hand-written example: trades joined to the latest quote of the same symbol
    let quotes = [
        Ev {
            ts: 100,
            key: 1,
            val: 10.0,
        },
        Ev {
            ts: 200,
            key: 1,
            val: 11.0,
        },
        Ev {
            ts: 150,
            key: 2,
            val: 50.0,
        },
    ];
    let quotes = normalize(&quotes, OrderPolicy::Sort, DupPolicy::Keep).unwrap();
    let trades = [
        Ev {
            ts: 99,
            key: 1,
            val: 0.0,
        },
        Ev {
            ts: 100,
            key: 1,
            val: 0.0,
        },
        Ev {
            ts: 199,
            key: 1,
            val: 0.0,
        },
        Ev {
            ts: 205,
            key: 2,
            val: 0.0,
        },
        Ev {
            ts: 260,
            key: 1,
            val: 0.0,
        },
    ];
    let base = AsofCfg {
        dir: Dir::Backward,
        tolerance: None,
        allow_exact: true,
        dup: DupPolicy::Last,
        skip_nan: false,
    };
    let show = |cfg: &AsofCfg| {
        asof_merge(&trades, &quotes, cfg)
            .iter()
            .map(|m| m.map(|i| quotes[i].val))
            .collect::<Vec<_>>()
    };
    println!(
        "trades at [99,100,199 (sym1), 205 (sym2), 260 (sym1)] joined to quotes sym1@100=10 sym1@200=11 sym2@150=50:"
    );
    println!("  backward                : {:?}", show(&base));
    println!(
        "  backward, exact excluded: {:?}",
        show(&AsofCfg {
            allow_exact: false,
            ..base
        })
    );
    println!(
        "  backward, tolerance 60  : {:?}",
        show(&AsofCfg {
            tolerance: Some(60),
            ..base
        })
    );
    println!(
        "  forward                 : {:?}",
        show(&AsofCfg {
            dir: Dir::Forward,
            ..base
        })
    );
    println!(
        "  nearest                 : {:?}",
        show(&AsofCfg {
            dir: Dir::Nearest,
            ..base
        })
    );
    assert_eq!(
        show(&base),
        vec![None, Some(10.0), Some(10.0), Some(50.0), Some(11.0)]
    );
    assert_eq!(
        show(&AsofCfg {
            tolerance: Some(60),
            ..base
        }),
        vec![None, Some(10.0), None, Some(50.0), Some(11.0)]
    );
    assert_eq!(
        show(&AsofCfg {
            dir: Dir::Nearest,
            ..base
        })[2],
        Some(11.0),
        "199 is closer to 200 than to 100"
    );
    println!(
        "asof merge == bsearch == oracle on 3000 random cases ({matched}/{total} left rows matched)"
    );
}

pub fn test_window_and_interval(rng: &mut Rng) {
    for case in 0..3000 {
        let left = normalize(
            &rand_events(rng, 20, 40, 3),
            OrderPolicy::Sort,
            DupPolicy::Keep,
        )
        .unwrap();
        let right = normalize(
            &rand_events(rng, 25, 40, 3),
            OrderPolicy::Sort,
            DupPolicy::Keep,
        )
        .unwrap();
        let (a, b) = (rng.range(0, 6), rng.range(0, 6));
        assert_eq!(
            window_join(&left, &right, a, b),
            window_oracle(&left, &right, a, b),
            "window case {case} [-{a},+{b}]"
        );
        let mk = |rng: &mut Rng| -> Vec<Iv> {
            (0..rng.below(14))
                .map(|_| {
                    let s = rng.range(0, 30);
                    Iv {
                        key: rng.below(3) as u32,
                        start: s,
                        end: s + rng.range(0, 8),
                    } // length 0 allowed: overlaps nothing
                })
                .collect()
        };
        let (l, r) = (mk(rng), mk(rng));
        assert_eq!(
            interval_join(&l, &r),
            interval_oracle(&l, &r),
            "interval case {case}"
        );
    }
    println!(
        "window join and interval join (incl. empty and equal-start intervals) vs O(n*m) oracle on 3000 cases: ok"
    );
}
