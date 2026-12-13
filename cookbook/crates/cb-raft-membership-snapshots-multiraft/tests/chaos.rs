use raft_membership_snapshots_multiraft::node::*;
use raft_membership_snapshots_multiraft::scenarios::*;

#[test]
fn random_faults_never_break_an_invariant_or_lose_an_acknowledged_write() {
    let seeds: u64 = if cfg!(debug_assertions) { 6 } else { 40 };
    for seed in 1..=seeds {
        let mut c = chaos(seed, 150, Opts::default());
        c.check_log_matching();
        assert!(c.violations.is_empty(), "seed {seed}: {:#?}", c.violations);
        assert!(c.all_led(), "seed {seed}: some range has no leader after healing");
        if let Err(e) = c.verify_ledger() {
            panic!("seed {seed}: {e}");
        }
    }
}
