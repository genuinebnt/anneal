//! The hand-written demo queries: one for each rewrite the page talks about, plus one that must NOT be rewritten.

use crate::qgm::{Kind, Op, QBox, Table, base, cmp, col, eq, kc, quant, select};

pub(crate) fn demos() -> Vec<(&'static str, QBox)> {
    use Kind::*;
    use Table::*;
    let view_merge = {
        let v = select(
            vec![quant(2, ForEach, vec![], base(E))],
            vec![cmp(Op::Lt, col(2, 2), kc(4))],
            vec![col(2, 0), col(2, 1)],
            false,
        );
        select(
            vec![
                quant(1, ForEach, vec![], v),
                quant(3, ForEach, vec![], base(D)),
            ],
            vec![
                eq(col(1, 1), col(3, 0)),
                eq(col(3, 0), kc(2)),
                cmp(Op::Lt, kc(1), kc(2)),
            ],
            vec![col(1, 0)],
            false,
        )
    };
    let contradiction = select(
        vec![
            quant(1, ForEach, vec![], base(E)),
            quant(2, ForEach, vec![], base(D)),
        ],
        vec![
            eq(col(1, 1), kc(1)),
            eq(col(1, 1), col(2, 0)),
            eq(col(2, 0), kc(2)),
        ],
        vec![col(1, 0)],
        false,
    );
    let outer = select(
        vec![
            quant(1, ForEach, vec![], base(E)),
            quant(2, LeftOuter, vec![eq(col(1, 1), col(2, 0))], base(D)),
        ],
        vec![cmp(Op::Lt, col(2, 2), kc(3))],
        vec![col(1, 0), col(2, 2)],
        false,
    );
    let fk = select(
        vec![
            quant(1, ForEach, vec![], base(E)),
            quant(2, ForEach, vec![], base(D)),
        ],
        vec![eq(col(1, 1), col(2, 0))],
        vec![col(1, 0)],
        false,
    );
    let exists = select(
        vec![
            quant(1, ForEach, vec![], base(E)),
            quant(2, Exists, vec![eq(col(2, 0), col(1, 1))], base(D)),
        ],
        vec![],
        vec![col(1, 0), col(1, 2)],
        false,
    );
    let selfjoin = select(
        vec![
            quant(1, ForEach, vec![], base(E)),
            quant(2, ForEach, vec![], base(E)),
        ],
        vec![eq(col(1, 0), col(2, 0)), cmp(Op::Lt, col(1, 2), kc(3))],
        vec![col(1, 0), col(2, 2)],
        false,
    );
    let distinct = select(
        vec![quant(1, ForEach, vec![], base(E))],
        vec![],
        vec![col(1, 0), col(1, 2)],
        true,
    );
    let pushpull = {
        let v = select(
            vec![quant(2, ForEach, vec![], base(E))],
            vec![eq(col(2, 1), kc(2))],
            vec![col(2, 1)],
            true,
        );
        select(
            vec![
                quant(1, ForEach, vec![], v),
                quant(3, ForEach, vec![], base(D)),
            ],
            vec![eq(col(1, 0), col(3, 0)), cmp(Op::Lt, col(1, 0), kc(4))],
            vec![col(3, 1)],
            false,
        )
    };
    let notexists = select(
        vec![
            quant(1, ForEach, vec![], base(D)),
            quant(2, NotExists, vec![eq(col(2, 1), col(1, 0))], base(E)),
        ],
        vec![],
        vec![col(1, 0)],
        false,
    );
    vec![
        (
            "view merging + constant folding + transitive closure",
            view_merge,
        ),
        (
            "contradiction detection (e.d=1 AND e.d=d.k AND d.k=2)",
            contradiction,
        ),
        (
            "outer-join simplification (null-rejecting WHERE on the D side)",
            outer,
        ),
        ("foreign-key join elimination (D is never read)", fk),
        ("EXISTS -> join -> FK join elimination", exists),
        ("self-join elimination on the key", selfjoin),
        ("DISTINCT elimination (head contains the key)", distinct),
        (
            "pull-up + transitive closure + pushdown through a DISTINCT view",
            pushpull,
        ),
        (
            "NOT EXISTS stays an anti-semi-join (no unsound rewrite)",
            notexists,
        ),
    ]
}
