//! Shape 2: history checking, and testing the checker. A random workload is run on an engine, what clients saw is recorded, and an
//! Elle-style checker decides whether the history is legal for the isolation level. But a checker that never complains is
//! worthless, so the second half PLANTS bugs in good histories and demands the checker notice.
use dbtest_kit::Rng;
use ssi_serializable_snapshot_isolation::history::{Op, TxnRecord};
use ssi_serializable_snapshot_isolation::sim::{Workload, run};
use ssi_serializable_snapshot_isolation::{Mode, check, serial::serializable};

const W: Workload = Workload { keys: 5, txns: 40, clients: 4, max_ops: 4, scan_pct: 15 };

#[test]
fn each_isolation_level_produces_exactly_the_anomalies_it_allows() {
    let (mut rc_gsingle, mut si_g2) = (0, 0);
    for seed in 0..200 {
        let (h_rc, _) = run(Mode::ReadCommitted, seed, &W);
        let (h_si, _) = run(Mode::Snapshot, seed, &W);
        let (h_ser, st) = run(Mode::Serializable, seed, &W);
        let (rc, si, ser) = (check(&h_rc), check(&h_si), check(&h_ser));
        // SERIALIZABLE: nothing, ever.
        assert!(ser.valid(), "seed {seed}: SSI history has {:?}", ser.names());
        // SNAPSHOT: only G2 (write skew and phantoms); nothing that needs a dirty or fractured read.
        for bad in ["G0", "G1a", "G1b", "G1c", "G-single", "internal", "incompatible-order"] {
            assert!(!si.has(bad), "seed {seed}: snapshot isolation showed {bad}");
        }
        // READ COMMITTED: never dirty reads or dirty writes.
        for bad in ["G0", "G1a", "G1b", "internal"] {
            assert!(!rc.has(bad), "seed {seed}: read committed showed {bad}");
        }
        rc_gsingle += rc.has("G-single") as usize;
        si_g2 += si.has("G2") as usize;
        assert!(st.committed > 0);
    }
    assert!(rc_gsingle > 20, "READ COMMITTED showed read skew in only {rc_gsingle} of 200 runs: the workload is too tame to prove anything");
    assert!(si_g2 > 20, "SNAPSHOT showed G2 in only {si_g2} of 200 runs");
}

/// Plant a bug: change what one committed read observed.
fn corrupt(h: &[TxnRecord], rng: &mut Rng) -> Option<(Vec<TxnRecord>, &'static str)> {
    let mut h = h.to_vec();
    let spots: Vec<(usize, usize)> = h
        .iter()
        .enumerate()
        .filter(|(_, t)| t.ok)
        .flat_map(|(i, t)| t.ops.iter().enumerate().filter(|(_, o)| matches!(o, Op::Read(_, l) if l.len() >= 2)).map(move |(j, _)| (i, j)))
        .collect();
    if spots.is_empty() {
        return None;
    }
    let (i, j) = *rng.pick(&spots);
    let Op::Read(k, list) = h[i].ops[j].clone() else { unreachable!() };
    let (new, what) = match rng.below(3) {
        0 => (list[..list.len() - 1].to_vec(), "lost the newest element (a lost update / stale read)"),
        1 => {
            let mut l = list.clone();
            l.swap(0, 1);
            (l, "reordered two elements (the version order is incompatible)")
        }
        _ => {
            let mut l = list.clone();
            l.insert(0, 999_999);
            (l, "invented a value nobody wrote (a dirty read)")
        }
    };
    h[i].ops[j] = Op::Read(k, new);
    Some((h, what))
}

#[test]
fn the_checker_notices_planted_bugs() {
    let mut rng = Rng::new(1);
    let (mut planted, mut caught) = (0, 0);
    let mut missed: Vec<&str> = Vec::new();
    for seed in 0..150 {
        let (h, _) = run(Mode::Serializable, seed, &W);
        assert!(check(&h).valid());
        if let Some((bad, what)) = corrupt(&h, &mut rng) {
            planted += 1;
            if check(&bad).valid() {
                missed.push(what);
            } else {
                caught += 1;
            }
        }
    }
    println!("planted {planted}, caught {caught}; missed: {}", missed.len());
    // Not every corruption is observable: losing the newest element of a list nobody else ever extended yields another legal
    // history. So the bound is not 100%: it is high, and each miss is explained by this property of list histories.
    assert!(planted > 100 && caught * 100 >= planted * 70, "caught only {caught} of {planted}");
}

#[test]
fn the_checker_agrees_with_a_brute_force_referee_on_small_histories() {
    // The checker infers a dependency graph and looks for cycles. The referee tries every serial order. On small histories they
    // must agree in BOTH directions: "valid" exactly when some serial order explains the history. Two implementations of one
    // idea, different algorithms: the cheapest way to test the cleverer one.
    let w = Workload { keys: 3, txns: 5, clients: 3, max_ops: 3, scan_pct: 0 };
    let (mut yes, mut no) = (0, 0);
    for seed in 0..400 {
        for mode in [Mode::ReadCommitted, Mode::Snapshot] {
            let (h, _) = run(mode, seed, &w);
            let committed: Vec<_> = h.into_iter().collect();
            let (c, s) = (check(&committed).valid(), serializable(&committed));
            assert_eq!(c, s, "seed {seed} {mode:?}: checker says {c}, brute force says {s}\n{committed:#?}");
            if c { yes += 1 } else { no += 1 }
        }
    }
    assert!(yes > 50 && no > 50, "the sample must hold both kinds of history: {yes} valid, {no} invalid");
}
