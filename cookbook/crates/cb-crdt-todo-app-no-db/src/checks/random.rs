//! The random runs: 1000 scenarios per list ordering, the merge laws on whole documents, and the interleaving
//! experiment with two concurrent typing runs.

use std::fmt::Write as _;

use crate::checks::sim::Sim;
use crate::doc::Doc;
use crate::ids::{Id, Rep, Rng};
use crate::registers::Policy;
use crate::seq::{Fugue, Logoot, Rga, Seq};

fn scenario<L: Seq>(seed: u64) -> (usize, usize, usize) {
    let mut rng = Rng::new(seed);
    let n = 3 + rng.below(3);
    let policy = if rng.chance(50) {
        Policy::AddWins
    } else {
        Policy::RemoveWins
    };
    let mut s = Sim::<L>::new(seed, n, policy);
    for _ in 0..60 + rng.below(80) {
        s.step();
    }
    s.drain();
    s.assert_converged("phase 1");
    s.assert_runs_ordered();
    // Deleted items become list tombstones once their delete is causally stable (watermark needs fresh reports: drain twice).
    s.drain();
    s.reps.iter_mut().for_each(|r| {
        r.gc(false);
    });
    s.reps[0].purge_stable_dead();
    s.drain();
    s.assert_converged("after purge");
    s.drain();
    // Second phase: a barrier GC on identical replicas, then more concurrent work, must still converge.
    let before = s.tombstones();
    s.reps.iter_mut().for_each(|r| {
        r.gc(true);
    });
    let after = s.tombstones();
    // Replicas collected garbage at different times above; after a common barrier the WHOLE state (items, registers, tags, list nodes,
    // counter slots), not just the rendered view, must be identical.
    for r in &s.reps[1..] {
        assert!(
            r.doc == s.reps[0].doc,
            "full state diverged after barrier GC (seed {seed}, replica {})",
            r.id
        );
    }
    for _ in 0..40 {
        s.step();
    }
    s.drain();
    s.assert_converged("phase 2 (after GC)");
    s.assert_runs_ordered();
    // Idempotence of delivery: replaying every message again changes nothing.
    let snap = s.reps[0].doc.clone();
    for a in 1..n {
        let mut m = s.reps[a].make_msg(s.reps[0].id);
        m.ops = s.reps[a]
            .log
            .values()
            .flat_map(|l| l.values().cloned())
            .collect();
        s.reps[0].receive(&m);
    }
    assert_eq!(
        snap, s.reps[0].doc,
        "replaying the whole log must be a no-op"
    );
    (before, after, s.reps[0].doc.list.visible().len())
}

/// Returns how many list tombstones the three divergent documents held, so the caller can check the laws were not tested on delete-free lists.
fn law_trial<L: Seq>(seed: u64) -> usize {
    let mut s = Sim::<L>::new(seed, 3, Policy::AddWins);
    for _ in 0..8 {
        s.reps[0].random_op();
    }
    s.drain();
    // Make two deletes causally stable, so that the divergent replicas below can purge them (that is what creates list tombstones).
    for _ in 0..2 {
        let rows = s.reps[0].doc.view(Policy::AddWins);
        if let Some(row) = rows.get(s.rng.below(rows.len())) {
            s.reps[0].delete(row.id);
        }
    }
    s.drain();
    s.drain();
    s.reps.iter_mut().for_each(|r| {
        r.gc(false);
    });
    for r in &mut s.reps {
        for _ in 0..3 + (r.rng.below(6)) {
            r.random_op();
        }
        if r.rng.chance(50) {
            r.purge_stable_dead();
        }
    }
    let [a, b, c] = [0, 1, 2].map(|i| s.reps[i].doc.clone());
    let join = |x: &Doc<L>, y: &Doc<L>| {
        let mut z = x.clone();
        z.merge(y);
        z
    };
    assert_eq!(join(&a, &a), a, "idempotent");
    assert_eq!(join(&a, &b), join(&b, &a), "commutative");
    assert_eq!(
        join(&join(&a, &b), &c),
        join(&a, &join(&b, &c)),
        "associative"
    );
    // state-merge agrees with op delivery: merged state equals the converged replica state
    let merged = join(&join(&a, &b), &c);
    s.drain();
    assert_eq!(
        merged.view(Policy::AddWins),
        s.reps[0].doc.view(Policy::AddWins),
        "state join == op delivery"
    );
    assert_eq!(
        merged.list.visible(),
        s.reps[0].doc.list.visible(),
        "state join == op delivery (list order and tombstones)"
    );
    [a, b, c]
        .iter()
        .map(|d| d.list.total() - d.list.visible().len())
        .sum()
}

/// Two replicas concurrently type a run of `len` characters between the same two neighbours. Returns true if the final
/// order interleaves the runs (a run is not contiguous). `backward` = each new character is inserted at the SAME index.
fn interleave_trial<L: Seq>(seed: u64, backward: bool, len: usize) -> bool {
    let mut rng = Rng::new(seed);
    let (mut base, mut a, mut b) = (L::default(), L::default(), L::default());
    let (x, y) = ((0, 1), (0, 2));
    let nx = base.local_insert(x, 0, &mut rng);
    let ny = base.local_insert(y, 1, &mut rng);
    for l in [&mut a, &mut b] {
        l.integrate(&nx);
        l.integrate(&ny);
    }
    let run = |l: &mut L, rep: Rep, rng: &mut Rng| -> (Vec<Id>, Vec<L::Node>) {
        let ids: Vec<Id> = (0..len as u64).map(|k| (rep, k + 1)).collect();
        let nodes = ids
            .iter()
            .enumerate()
            .map(|(k, id)| l.local_insert(*id, if backward { 1 } else { 1 + k }, rng))
            .collect();
        (ids, nodes)
    };
    let (ra, na) = run(&mut a, 1, &mut rng);
    let (rb, nb) = run(&mut b, 2, &mut rng);
    na.iter().for_each(|n| b.integrate(n));
    nb.iter().for_each(|n| a.integrate(n));
    assert_eq!(a.visible(), b.visible(), "{}: replicas diverged", L::NAME);
    let vis = a.visible();
    let contiguous = |r: &Vec<Id>| {
        let p: Vec<usize> = r
            .iter()
            .map(|i| vis.iter().position(|x| x == i).unwrap())
            .collect();
        p.iter().max().unwrap() - p.iter().min().unwrap() == len - 1
    };
    !(contiguous(&ra) && contiguous(&rb))
}
fn interleave_stats<L: Seq>() -> (usize, usize) {
    let (mut fwd, mut bwd) = (0, 0);
    for seed in 0..300 {
        fwd += interleave_trial::<L>(seed, false, 3 + (seed as usize % 4)) as usize;
        bwd += interleave_trial::<L>(seed, true, 3 + (seed as usize % 4)) as usize;
    }
    (fwd, bwd)
}

fn run_all<L: Seq>(report: &mut String) {
    let t = std::time::Instant::now();
    let (mut before, mut after, mut len) = (0, 0, 0);
    for seed in 0..1000 {
        let (b, a, l) = scenario::<L>(seed * 7919 + 13);
        before += b;
        after += a;
        len += l;
    }
    let law_tombstones: usize = (0..300).map(|seed| law_trial::<L>(seed + 5)).sum();
    assert!(
        law_tombstones > 100,
        "merge laws must be exercised on lists that contain deletes, got {law_tombstones} tombstones"
    );
    writeln!(report,
        "  {:<7} 1000 scenarios converged (3-5 replicas, loss/dup/reorder/partition); merge laws x300 OK; tombstones before/after barrier GC: {before}/{after}; avg list len {:.1}; {:?}",
        L::NAME,
        len as f64 / 1000.0,
        t.elapsed()
    ).unwrap();
    assert!(after <= before && before > 0, "GC must not add tombstones");
}

/// 1000 random scenarios and 300 merge-law trials for each list ordering. Each line ends with the time it took.
pub fn strong_eventual_consistency() -> String {
    let mut report = String::new();
    run_all::<Rga>(&mut report);
    run_all::<Logoot>(&mut report);
    run_all::<Fugue>(&mut report);
    report
}

/// Two concurrent typing runs, 300 trials per direction and ordering: Fugue never interleaves, RGA and Logoot do.
pub fn interleaving() -> String {
    let mut report = String::new();
    writeln!(
        report,
        "Interleaving of two concurrent typing runs (300 trials each, forward / backward typing)"
    )
    .unwrap();
    let (rf, rb) = interleave_stats::<Rga>();
    let (lf, lb) = interleave_stats::<Logoot>();
    let (ff, fb) = interleave_stats::<Fugue>();
    writeln!(
        report,
        "  RGA    interleaved: forward {rf:3}  backward {rb:3}"
    )
    .unwrap();
    writeln!(
        report,
        "  Logoot interleaved: forward {lf:3}  backward {lb:3}"
    )
    .unwrap();
    writeln!(
        report,
        "  Fugue  interleaved: forward {ff:3}  backward {fb:3}"
    )
    .unwrap();
    assert_eq!((ff, fb), (0, 0), "Fugue must keep every run contiguous");
    assert!(rb > 0, "RGA is known to interleave backward typing");
    assert!(lf + lb > 0, "Logoot with random allocation interleaves");
    report
}
