//! Reverse Cuthill-McKee: a reordering that shrinks the bandwidth, so the gathers on x stay close together.

use crate::csr::Csr;

/// Returns perm with perm[old] = new. BFS from a minimum-degree node, visiting neighbours by increasing degree,
/// then REVERSE the order (the "reverse" in RCM reduces fill-in for factorisations; bandwidth is the same either way).
/// A pseudo-peripheral start (George-Liu) is better; min-degree is the cheap stand-in used here.
pub(crate) fn rcm(a: &Csr) -> Vec<usize> {
    let n = a.nrows;
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        for k in a.indptr[i]..a.indptr[i + 1] {
            let j = a.indices[k];
            if i != j {
                adj[i].push(j);
                adj[j].push(i); // symmetrise the pattern
            }
        }
    }
    for l in adj.iter_mut() {
        l.sort_unstable();
        l.dedup();
    }
    let deg: Vec<usize> = adj.iter().map(|l| l.len()).collect();
    let mut starts: Vec<usize> = (0..n).collect();
    starts.sort_by_key(|&i| (deg[i], i));
    let mut visited = vec![false; n];
    let mut order: Vec<usize> = Vec::with_capacity(n); // doubles as the BFS queue
    let mut head = 0;
    for &s in &starts {
        if visited[s] {
            continue; // another connected component: restart BFS
        }
        visited[s] = true;
        order.push(s);
        while head < order.len() {
            let u = order[head];
            head += 1;
            let mut nb: Vec<usize> = adj[u].iter().copied().filter(|&v| !visited[v]).collect();
            nb.sort_by_key(|&v| (deg[v], v));
            for v in nb {
                visited[v] = true;
                order.push(v);
            }
        }
    }
    order.reverse();
    let mut perm = vec![0usize; n];
    for (new, &old) in order.iter().enumerate() {
        perm[old] = new;
    }
    perm
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coo::Coo;

    #[test]
    fn rcm_returns_a_permutation_that_untangles_a_scrambled_path() {
        // the path 0-1-2-3-4 with its vertices renamed 0->2, 1->4, 2->0, 3->3, 4->1
        let edges = [(2, 4), (4, 0), (0, 3), (3, 1)];
        let mut ent: Vec<_> = (0..5).map(|i| (i, i, 1)).collect();
        for (u, v) in edges {
            ent.extend([(u, v, 1), (v, u, 1)]);
        }
        let a = Csr::from_coo(&Coo {
            nrows: 5,
            ncols: 5,
            ent,
        });
        let p = rcm(&a);
        let mut seen = p.clone();
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2, 3, 4], "perm[old] = new is a permutation");
        assert!(a.bandwidth() > 1);
        assert_eq!(a.permute(&p).bandwidth(), 1);
    }
}
