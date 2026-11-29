//! The public API, used the way a reader would use it: write an LP, solve it, read the duals, branch for integers.

use linear_programming_simplex::{BnB, Lp, Outcome, Rule, branch_and_bound, rhs_range, solve};

/// max 3x + 5y  s.t.  x <= 4,  2y <= 12,  3x + 2y <= 18
fn textbook() -> Lp {
    Lp::new(
        vec![vec![1.0, 0.0], vec![0.0, 2.0], vec![3.0, 2.0]],
        vec![4.0, 12.0, 18.0],
        vec![3.0, 5.0],
    )
}

#[test]
fn both_rules_find_the_textbook_optimum() {
    for rule in [Rule::Dantzig, Rule::Bland] {
        let s = solve(&textbook(), rule)
            .optimal()
            .expect("bounded and feasible");
        assert!((s.obj() - 36.0).abs() < 1e-9, "{rule:?}");
        assert!((s.x()[0] - 2.0).abs() < 1e-9 && (s.x()[1] - 6.0).abs() < 1e-9);
        assert!(s.iters() > 0);
    }
}

#[test]
fn strong_duality_on_the_textbook_lp() {
    let s = solve(&textbook(), Rule::Bland).optimal().unwrap();
    let b = [4.0, 12.0, 18.0];
    let by: f64 = s.y().iter().zip(b).map(|(y, b)| y * b).sum();
    assert!((by - s.obj()).abs() < 1e-9, "b.y = c.x");
    let dual = solve(&textbook().dual(), Rule::Bland).optimal().unwrap();
    assert!(
        (dual.obj() + 36.0).abs() < 1e-9,
        "the dual, written as a max, has optimum -36"
    );
}

#[test]
fn the_shadow_price_holds_over_the_rhs_range() {
    let s = solve(&textbook(), Rule::Bland).optimal().unwrap();
    let (lo, hi) = rhs_range(&s, 2);
    assert!(lo < 0.0 && hi > 0.0);
    let moved = Lp::new(
        vec![vec![1.0, 0.0], vec![0.0, 2.0], vec![3.0, 2.0]],
        vec![4.0, 12.0, 18.0 + hi / 2.0],
        vec![3.0, 5.0],
    );
    let t = solve(&moved, Rule::Bland).optimal().unwrap();
    assert!((t.obj() - (s.obj() + s.y()[2] * hi / 2.0)).abs() < 1e-9);
}

#[test]
fn unbounded_and_infeasible_are_outcomes_not_panics() {
    let unbounded = Lp::new(vec![vec![-1.0]], vec![1.0], vec![1.0]);
    assert!(matches!(solve(&unbounded, Rule::Bland), Outcome::Unbounded));
    let infeasible = Lp::new(vec![vec![1.0]], vec![-1.0], vec![1.0]);
    assert!(matches!(
        solve(&infeasible, Rule::Bland),
        Outcome::Infeasible
    ));
}

#[test]
fn branch_and_bound_solves_a_small_knapsack() {
    // values 5, 4, 3; weights 4, 3, 2; capacity 5: the best is items 2 and 3 (value 7); each x_j <= 1
    let a = vec![
        vec![4.0, 3.0, 2.0],
        vec![1.0, 0.0, 0.0],
        vec![0.0, 1.0, 0.0],
        vec![0.0, 0.0, 1.0],
    ];
    let lp = Lp::new(a, vec![5.0, 1.0, 1.0, 1.0], vec![5.0, 4.0, 3.0]);
    let mut st = BnB::new();
    branch_and_bound(&lp, &mut st);
    let (obj, x) = st.best().expect("x = 0 is feasible");
    assert_eq!(*obj, 7.0);
    assert_eq!(x, &vec![0.0, 1.0, 1.0]);
    assert_eq!(
        st.nodes(),
        1,
        "the relaxation is already integral, so nothing is branched"
    );
}
