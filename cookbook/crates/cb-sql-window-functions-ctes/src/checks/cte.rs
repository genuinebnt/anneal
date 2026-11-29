//! Checks for CTEs: materialised == inlined == a hand-written oracle (with the base-table scans counted), and
//! recursive CTEs against Warshall's closure, a parent-chain depth oracle and naive evaluation.

use std::collections::{HashMap, HashSet};

use crate::checks::Rng;
use crate::cte::{Env, IRow, Query, recursive_cte, with_ctes};

pub fn check_cte() -> Vec<String> {
    let mut report = Vec::new();
    let mut rng = Rng(0xC7E0_0724_0003_1111);
    let (mut mat_scans, mut inl_scans) = (0, 0);
    for _ in 0..100 {
        let rows: Vec<IRow> = (0..rng.below(30))
            .map(|i| vec![i as i64, rng.below(4) as i64, rng.below(10) as i64])
            .collect();
        // WITH big AS (SELECT * FROM t WHERE v > 4)
        // SELECT a.id, b.id FROM big a JOIN big b ON a.g = b.g          -- the CTE is referenced twice
        let defs = [(
            "big",
            Query::FilterGt(Box::new(Query::Scan("t".into())), 2, 4),
        )];
        let main = Query::Project(
            Box::new(Query::JoinEq(
                Box::new(Query::Scan("big".into())),
                Box::new(Query::Scan("big".into())),
                1,
                1,
            )),
            vec![0, 3],
        );
        let mut env = Env::default();
        env.tables.insert("t".into(), rows.clone());
        let mut a = with_ctes(&defs, &main, &mut env, true);
        mat_scans += env.base_scans;
        env.base_scans = 0;
        let mut b = with_ctes(&defs, &main, &mut env, false);
        inl_scans += env.base_scans;
        let mut want: Vec<IRow> = vec![];
        for x in rows.iter().filter(|r| r[2] > 4) {
            for y in rows.iter().filter(|r| r[2] > 4 && r[1] == x[1]) {
                want.push(vec![x[0], y[0]]);
            }
        }
        a.sort();
        b.sort();
        want.sort();
        assert_eq!(a, want);
        assert_eq!(b, want);
    }
    report.push(format!(
        "non-recursive CTE referenced twice: materialised == inlined == oracle on 100 tables; base-table scans {mat_scans} (materialised) vs {inl_scans} (inlined)"
    ));
    assert_eq!(inl_scans, 2 * mat_scans);
    report
}

fn closure_oracle(n: usize, edges: &[(usize, usize)]) -> HashSet<IRow> {
    let mut reach = vec![vec![false; n]; n];
    for &(a, b) in edges {
        reach[a][b] = true;
    }
    for k in 0..n {
        for i in 0..n {
            for j in 0..n {
                if reach[i][k] && reach[k][j] {
                    reach[i][j] = true;
                }
            }
        }
    }
    let reach = &reach;
    (0..n)
        .flat_map(|i| {
            (0..n)
                .filter(move |&j| reach[i][j])
                .map(move |j| vec![i as i64, j as i64])
        })
        .collect()
}

#[allow(clippy::needless_range_loop)] // `i` is the employee id that goes into the result, not just a position
pub fn check_recursive_cte() -> Vec<String> {
    let mut report = Vec::new();
    let mut rng = Rng(0x2EC0_0724_0004_2222);
    let (mut naive_work, mut semi_work) = (0usize, 0usize);
    // 1. Transitive closure on random (cyclic) graphs:
    //   WITH RECURSIVE reach(a,b) AS (SELECT a,b FROM edge UNION SELECT r.a, e.b FROM reach r JOIN edge e ON r.b = e.a)
    for _ in 0..300 {
        let n = 1 + rng.below(10) as usize;
        let edges: Vec<(usize, usize)> = (0..rng.below(25))
            .map(|_| (rng.below(n as u64) as usize, rng.below(n as u64) as usize))
            .collect();
        let mut adj: HashMap<i64, Vec<i64>> = HashMap::new();
        for &(a, b) in &edges {
            adj.entry(a as i64).or_default().push(b as i64);
        }
        let step = |delta: &[IRow]| -> Vec<IRow> {
            delta
                .iter()
                .flat_map(|r| {
                    adj.get(&r[1])
                        .into_iter()
                        .flatten()
                        .map(move |&z| vec![r[0], z])
                })
                .collect()
        };
        let base: Vec<IRow> = edges
            .iter()
            .map(|&(a, b)| vec![a as i64, b as i64])
            .collect();
        let (semi, s1) = recursive_cte(base.clone(), &step, true, true, 1000).unwrap();
        let (naive, s2) = recursive_cte(base, &step, true, false, 1000).unwrap();
        let want = closure_oracle(n, &edges);
        assert_eq!(
            semi.iter().cloned().collect::<HashSet<_>>(),
            want,
            "semi-naive closure"
        );
        assert_eq!(semi.len(), want.len(), "UNION must not emit duplicates");
        assert_eq!(
            naive.iter().cloned().collect::<HashSet<_>>(),
            want,
            "naive closure"
        );
        semi_work += s1.step_input_rows;
        naive_work += s2.step_input_rows;
    }
    report.push(format!(
        "transitive closure on 300 random cyclic graphs: semi-naive == naive == Warshall; rows fed to the recursive term: semi-naive {semi_work}, naive {naive_work}"
    ));
    assert!(semi_work < naive_work);

    // 2. Org chart with UNION ALL: employees (id, mgr); WITH RECURSIVE chain(id, lvl) AS (SELECT 0,0 UNION ALL SELECT e.id, c.lvl+1 FROM emp e JOIN chain c ON e.mgr = c.id)
    for _ in 0..200 {
        let n = 1 + rng.below(40) as usize;
        let mgr: Vec<usize> = (0..n)
            .map(|i| {
                if i == 0 {
                    0
                } else {
                    rng.below(i as u64) as usize
                }
            })
            .collect();
        let mut kids: HashMap<i64, Vec<i64>> = HashMap::new();
        for i in 1..n {
            kids.entry(mgr[i] as i64).or_default().push(i as i64);
        }
        let step = |delta: &[IRow]| -> Vec<IRow> {
            delta
                .iter()
                .flat_map(|r| {
                    kids.get(&r[0])
                        .into_iter()
                        .flatten()
                        .map(move |&k| vec![k, r[1] + 1])
                })
                .collect()
        };
        let (got, _) = recursive_cte(vec![vec![0, 0]], &step, false, true, 1000).unwrap();
        let depth = |mut i: usize| {
            let mut d = 0;
            while i != 0 {
                i = mgr[i];
                d += 1;
            }
            d
        };
        let mut got = got;
        got.sort();
        let want: Vec<IRow> = (0..n).map(|i| vec![i as i64, depth(i) as i64]).collect();
        assert_eq!(got, want, "org chart levels");
    }
    // 3. Number series: WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM s WHERE n < 50) SELECT * FROM s
    let step = |delta: &[IRow]| -> Vec<IRow> {
        delta
            .iter()
            .filter(|r| r[0] < 50)
            .map(|r| vec![r[0] + 1])
            .collect()
    };
    let (series, st) = recursive_cte(vec![vec![1]], &step, false, true, 100).unwrap();
    assert_eq!(series, (1..=50).map(|i| vec![i]).collect::<Vec<_>>());
    report.push(format!(
        "org chart levels (200 random trees, UNION ALL) == parent-chain oracle; series 1..=50 in {} iterations",
        st.iterations
    ));
    // 4. UNION ALL over a cycle never converges: the guard fires.
    let cyc =
        |delta: &[IRow]| -> Vec<IRow> { delta.iter().map(|r| vec![(r[0] + 1) % 3]).collect() };
    let e = recursive_cte(vec![vec![0]], &cyc, false, true, 50).unwrap_err();
    report.push(format!("cycle with UNION ALL: {e}"));
    let (ok, _) = recursive_cte(vec![vec![0]], &cyc, true, true, 50).unwrap();
    assert_eq!(
        ok.len(),
        3,
        "the same recursion with UNION stops after visiting 3 nodes"
    );
    report
}
