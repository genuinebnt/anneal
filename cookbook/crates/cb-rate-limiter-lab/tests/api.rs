//! The public API, used the way a reader would use it: pick a limiter, feed it times, read the decisions.

use rate_limiter_lab::{
    ConcurrencyLimiter, FixedWindow, Gcra, KeyedLimiter, Limiter, TokenBucket, lineup,
};

#[test]
fn every_limiter_in_the_lineup_admits_the_burst_at_one_instant() {
    for mut l in lineup() {
        let admitted = (0..50).filter(|_| l.check(1_000)).count();
        assert_eq!(admitted, 10, "{}", l.name());
    }
}

#[test]
fn a_limiter_is_usable_behind_the_trait_object() {
    let mut limiters: Vec<Box<dyn Limiter>> = vec![
        Box::new(FixedWindow::new(2, 1000)),
        Box::new(Gcra::new(2, 500)),
    ];
    for l in &mut limiters {
        assert!(l.check(0) && l.check(0));
        assert!(!l.check(0), "{} let a third request through", l.name());
    }
}

#[test]
fn keyed_limiter_gives_each_key_its_own_quota() {
    let mut keyed = KeyedLimiter::new(|| TokenBucket::new(1, 100), 1000);
    assert!(keyed.check(7, 0));
    assert!(!keyed.check(7, 0));
    assert!(keyed.check(8, 0), "another key has its own bucket");
    assert_eq!(keyed.len(), 2);
}

#[test]
fn a_permit_frees_its_slot_when_dropped() {
    let cl = ConcurrencyLimiter::new(1, 1, 1);
    let permit = cl.try_acquire().expect("the first request gets the slot");
    assert!(cl.try_acquire().is_none(), "the slot is taken");
    drop(permit);
    assert!(cl.try_acquire().is_some(), "dropping the permit freed it");
}
