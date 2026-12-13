//! Checks for section 3: the list library (`append`, `member`, `reverse`, `perm`, `max`) and path counting on random
//! DAGs, against brute-force oracles in Rust on 500 random program and query pairs.

use std::fmt::Write as _;

use crate::checks::Rng;
use crate::prolog::{run_query, sol_strings};
use crate::terms::T::F;

pub(crate) const LISTS: &str = "
append([],L,L).
append([H|T],L,[H|R]) :- append(T,L,R).
member(X,[X|_]).
member(X,[_|T]) :- member(X,T).
reverse(L,R) :- rev(L,[],R).
rev([],A,A).
rev([H|T],A,R) :- rev(T,[H|A],R).
select(X,[X|T],T).
select(X,[H|T],[H|R]) :- select(X,T,R).
perm([],[]).
perm(L,[H|T]) :- select(H,L,R), perm(R,T).
len([],0).
len([_|T],N) :- len(T,M), N is M+1.
max(X,Y,X) :- X >= Y, !.
max(_,Y,Y).
absent(X,L) :- \\+ member(X,L).
";

pub(crate) fn list_text(v: &[i64]) -> String {
    format!(
        "[{}]",
        v.iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}
fn perms_of(v: &[i64]) -> Vec<Vec<i64>> {
    if v.is_empty() {
        return vec![vec![]];
    }
    let mut out = vec![];
    for i in 0..v.len() {
        let mut rest = v.to_vec();
        let x = rest.remove(i);
        for mut p in perms_of(&rest) {
            p.insert(0, x);
            out.push(p);
        }
    }
    out
}
// The path-count oracle indexes its tables by node number, the same numbers the program text uses.
#[allow(clippy::needless_range_loop)]
pub(crate) fn check_prolog(rng: &mut Rng) -> String {
    let mut out = String::new();
    let mut programs = 0;
    let mut solutions_checked = 0usize;
    // type A: path counting on random DAGs (SLD yields one solution per PATH, so counts must match a DP)
    for _ in 0..250 {
        let n = 4 + rng.below(5) as usize;
        let mut edges = vec![];
        let mut text = String::new();
        for i in 0..n {
            for j in i + 1..n {
                if rng.chance(35) {
                    edges.push((i, j));
                    text += &format!("edge(n{i},n{j}).\n");
                }
            }
        }
        text += "path(X,Y) :- edge(X,Y).\npath(X,Y) :- edge(X,Z), path(Z,Y).\n";
        let mut cnt = vec![vec![0usize; n]; n];
        for x in (0..n).rev() {
            for y in 0..n {
                cnt[x][y] = edges.iter().filter(|(a, b)| *a == x && *b == y).count()
                    + edges
                        .iter()
                        .filter(|(a, _)| *a == x)
                        .map(|(_, z)| cnt[*z][y])
                        .sum::<usize>();
            }
        }
        let a = rng.below(n as u64) as usize;
        let r = run_query(&text, &format!("path(n{a},Y)."), 100_000);
        assert!(!r.exceeded);
        let mut got = vec![0usize; n];
        for s in &r.sols {
            let F(name, _) = &s[0].1 else { panic!() };
            got[name[1..].parse::<usize>().unwrap()] += 1;
        }
        assert_eq!(
            got, cnt[a],
            "solution multiplicities must equal path counts (start n{a})\n{text}"
        );
        let b = rng.below(n as u64) as usize;
        let r = run_query(&text, &format!("path(n{a},n{b})."), 100_000);
        assert_eq!(r.sols.len(), cnt[a][b]);
        solutions_checked += r.sols.len() + got.iter().sum::<usize>();
        programs += 1;
    }
    // type B: list relations against brute force
    for _ in 0..250 {
        let n = rng.below(6) as usize;
        let mut v: Vec<i64> = (0..n).map(|_| rng.below(5) as i64).collect();
        if rng.chance(50) {
            v.sort();
            v.dedup();
        }
        let l = list_text(&v);
        match rng.below(6) {
            0 => {
                let r = run_query(LISTS, &format!("append(X,Y,{l})."), 1000);
                let want: Vec<String> = (0..=v.len())
                    .map(|k| format!("X={}, Y={}", list_text(&v[..k]), list_text(&v[k..])))
                    .collect();
                assert_eq!(sol_strings(&r), want);
                solutions_checked += want.len();
            }
            1 => {
                let r = run_query(LISTS, &format!("member(X,{l})."), 1000);
                let want: Vec<String> = v.iter().map(|x| format!("X={x}")).collect();
                assert_eq!(sol_strings(&r), want);
                solutions_checked += want.len();
            }
            2 => {
                let r = run_query(LISTS, &format!("reverse({l},R)."), 10);
                let mut rv = v.clone();
                rv.reverse();
                assert_eq!(sol_strings(&r), vec![format!("R={}", list_text(&rv))]);
                solutions_checked += 1;
            }
            3 => {
                let mut u = v.clone();
                u.sort();
                u.dedup();
                u.truncate(5);
                let r = run_query(LISTS, &format!("perm({},P).", list_text(&u)), 1000);
                let mut want: Vec<String> = perms_of(&u)
                    .iter()
                    .map(|p| format!("P={}", list_text(p)))
                    .collect();
                let mut got = sol_strings(&r);
                want.sort();
                got.sort();
                assert_eq!(got, want);
                solutions_checked += want.len();
            }
            4 => {
                let (x, y) = (rng.below(20) as i64, rng.below(20) as i64);
                let r = run_query(LISTS, &format!("max({x},{y},Z)."), 10);
                assert_eq!(
                    sol_strings(&r),
                    vec![format!("Z={}", x.max(y))],
                    "cut must commit to the first clause (exactly one answer)"
                );
                let z = rng.below(6) as i64;
                let r = run_query(LISTS, &format!("absent({z},{l})."), 10);
                assert_eq!(
                    r.sols.len(),
                    usize::from(!v.contains(&z)),
                    "negation as failure"
                );
                let r = run_query(LISTS, &format!("len({l},N)."), 10);
                assert_eq!(sol_strings(&r), vec![format!("N={}", v.len())]);
                solutions_checked += 3;
            }
            _ => {
                // select enumerates every way to remove one element
                let r = run_query(LISTS, &format!("select(X,{l},R)."), 1000);
                let want: Vec<String> = (0..v.len())
                    .map(|i| {
                        let mut rest = v.clone();
                        let x = rest.remove(i);
                        format!("X={x}, R={}", list_text(&rest))
                    })
                    .collect();
                assert_eq!(sol_strings(&r), want);
                solutions_checked += want.len();
            }
        }
        programs += 1;
    }
    writeln!(
        out, "  {programs} random program/query pairs agree with brute-force oracles ({solutions_checked} answers compared, order included where Prolog fixes it)"
    ).unwrap();
    out
}
