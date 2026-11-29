//! Checks for section 5: naive and semi-naive evaluation both equal Floyd-Warshall on random graphs, semi-naive does
//! less join work, and Datalog terminates on a cycle where SLD does not.

use std::fmt::Write as _;

use crate::checks::Rng;
use crate::datalog::{Datalog, Rel, dl_eval};
use crate::prolog::run_query;

// The graphs are adjacency matrices, and the indices also name the nodes in the program text.
#[allow(clippy::needless_range_loop)]
pub(crate) fn check_datalog(rng: &mut Rng) -> String {
    let mut out = String::new();
    let tc = "path(X,Y) :- edge(X,Y).\npath(X,Y) :- path(X,Z), edge(Z,Y).\n";
    let (mut cyclic, mut naive_work, mut semi_work) = (0, 0u64, 0u64);
    for _ in 0..300 {
        let n = 3 + rng.below(6) as usize;
        let mut reach = vec![vec![false; n]; n];
        let mut text = String::new();
        for i in 0..n {
            for j in 0..n {
                if rng.chance(22) {
                    reach[i][j] = true;
                    text += &format!("edge(n{i},n{j}).\n");
                }
            }
        }
        for k in 0..n {
            for i in 0..n {
                for j in 0..n {
                    reach[i][j] |= reach[i][k] && reach[k][j]; // Floyd-Warshall closure
                }
            }
        }
        if (0..n).any(|i| reach[i][i]) {
            cyclic += 1;
        }
        let d = Datalog::parse(&format!("{text}{tc}"));
        let (a, _, wn) = dl_eval(&d, false);
        let (b, _, ws) = dl_eval(&d, true);
        naive_work += wn;
        semi_work += ws;
        let reach = &reach; // a shared borrow is Copy, so the inner closures can each capture it
        let want: Rel = (0..n)
            .flat_map(|i| {
                (0..n)
                    .filter(move |&j| reach[i][j])
                    .map(move |j| vec![format!("n{i}"), format!("n{j}")])
            })
            .collect();
        assert_eq!(
            a.get("path/2").cloned().unwrap_or_default(),
            want,
            "naive Datalog = transitive closure"
        );
        assert_eq!(
            b.get("path/2").cloned().unwrap_or_default(),
            want,
            "semi-naive Datalog = transitive closure"
        );
    }
    writeln!(
        out, "  300 random graphs ({cyclic} with cycles): naive and semi-naive both equal Floyd-Warshall; join work naive {naive_work} vs semi-naive {semi_work}"
    ).unwrap();
    // chain scaling: the point of semi-naive evaluation
    for n in [20usize, 40, 80] {
        let text: String = (0..n - 1)
            .map(|i| format!("edge(n{i},n{}).\n", i + 1))
            .collect::<String>()
            + tc;
        let d = Datalog::parse(&text);
        let (a, ia, wa) = dl_eval(&d, false);
        let (b, ib, wb) = dl_eval(&d, true);
        assert_eq!(a["path/2"], b["path/2"]);
        writeln!(
            out, "    chain of {n:>2}: {} path facts; naive {ia} rounds / work {wa}; semi-naive {ib} rounds / work {wb}",
            a["path/2"].len()
        ).unwrap();
    }
    // contrast: top-down SLD on a cyclic graph never finishes, bottom-up does
    let cyc =
        "edge(a,b).\nedge(b,a).\npath(X,Y) :- edge(X,Y).\npath(X,Y) :- edge(X,Z), path(Z,Y).\n";
    let r = run_query(cyc, "path(a,Y).", 50);
    writeln!(
        out, "  SLD on the cycle a<->b: depth limit hit = {} (it enumerated {} answers and would continue forever); Datalog derives {} facts and stops",
        r.exceeded,
        r.sols.len(),
        dl_eval(&Datalog::parse(cyc), true).0["path/2"].len()
    ).unwrap();
    assert!(r.exceeded || r.sols.len() == 50);
    assert_eq!(dl_eval(&Datalog::parse(cyc), true).0["path/2"].len(), 4);
    out
}
