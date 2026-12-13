use dbtest_distributed::checker::{linearizable, linearizable_brute};
use dbtest_distributed::cluster::*;
use dbtest_distributed::history::{Kind::*, Rec};
use dbtest_kit::ddmin::ddmin;
use dbtest_kit::rng::Rng;

fn r(start: u64, end: u64, kind: dbtest_distributed::history::Kind) -> Rec {
    Rec { start, end, kind }
}

#[test]
fn known_verdicts_by_hand() {
    // a read that starts after a write returned must see it
    assert!(!linearizable(&[r(0, 1, Write(5)), r(2, 3, Read(0))]));
    assert!(linearizable(&[r(0, 1, Write(5)), r(2, 3, Read(5))]));
    // overlapping: either answer is fine
    assert!(linearizable(&[r(0, 5, Write(5)), r(1, 2, Read(0))]));
    assert!(linearizable(&[r(0, 5, Write(5)), r(1, 2, Read(5))]));
    // new/old inversion: a later read must not go back to the old value
    assert!(!linearizable(&[r(0, 10, Write(5)), r(1, 2, Read(5)), r(3, 4, Read(0))]));
    // reading a value nobody wrote
    assert!(!linearizable(&[r(0, 1, Read(9))]));
    assert!(linearizable(&[]));
}

#[test]
fn checker_agrees_with_the_brute_force_referee() {
    let mut rng = Rng::new(7);
    let (mut yes, mut no) = (0, 0);
    for _ in 0..4000 {
        let n = rng.range(1, 7) as usize;
        let mut h = vec![];
        let mut next = 1;
        for _ in 0..n {
            let start = rng.below(10);
            let end = start + rng.range(0, 6);
            let kind = if rng.chance(50) {
                next += 1;
                Write(next)
            } else {
                Read(rng.below(next + 1).max(if rng.chance(70) { 0 } else { 2 }))
            };
            h.push(r(start, end, kind));
        }
        let (a, b) = (linearizable(&h), linearizable_brute(&h));
        assert_eq!(a, b, "checker and referee disagree on {h:?}");
        if a { yes += 1 } else { no += 1 }
    }
    // the generator must exercise both verdicts, or the comparison proves nothing
    assert!(yes > 300 && no > 300, "yes={yes} no={no}");
}

fn verdict(plan: &[Item], v: Variant) -> bool {
    linearizable(&run(plan, v))
}

#[test]
fn correct_cluster_is_linearizable_over_many_seeds() {
    for seed in 0..3000 {
        let plan = gen_plan(seed, 12);
        assert!(verdict(&plan, Variant::Correct), "seed {seed}: {:?}", run(&plan, Variant::Correct));
    }
}

fn hunt(v: Variant) -> (u64, Vec<Item>) {
    let seed = (0..20000).find(|&s| !verdict(&gen_plan(s, 12), v)).expect("bug not found");
    (seed, gen_plan(seed, 12))
}

#[test]
fn planted_bugs_are_found_replayed_and_shrunk() {
    for v in [Variant::StaleLocalRead, Variant::WriteAckedByOne] {
        let (seed, plan) = hunt(v);
        // replay: same seed, same history, same verdict
        assert_eq!(format!("{:?}", run(&plan, v)), format!("{:?}", run(&gen_plan(seed, 12), v)));
        let min = ddmin(&plan, |p| !verdict(p, v));
        assert!(!verdict(&min, v));
        // 1-minimal: dropping any single item makes the history linearizable
        for i in 0..min.len() {
            let mut p = min.clone();
            p.remove(i);
            assert!(verdict(&p, v), "{v:?}: item {i} was not needed");
        }
        assert!(min.len() <= 6, "{v:?} shrank only to {} items: {min:?}", min.len());
        // the same minimal plan passes on the correct cluster: the plan, not the harness, is what fails
        assert!(verdict(&min, Variant::Correct));
        println!("{v:?}: seed {seed}, {} items -> {}: {min:?}", plan.len(), min.len());
    }
}
