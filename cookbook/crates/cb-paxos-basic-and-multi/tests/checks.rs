//! Every scenario of the recipe, one test each. They live in `src/checks.rs`, because the binary runs them too and prints
//! what each one shows.

use paxos_basic_and_multi::checks;

#[test]
fn five_thousand_single_decree_schedules_are_safe() {
    checks::single_chaos();
}

#[test]
fn acceptors_with_amnesia_are_caught() {
    checks::amnesia_is_caught();
}

#[test]
fn the_scripted_duel_never_chooses_anything() {
    checks::scripted_livelock();
}

#[test]
fn every_policy_decides_under_contention_and_a_lone_leader_needs_one_ballot() {
    checks::contention_stats();
}

#[test]
fn multi_paxos_recovers_partially_replicated_slots_and_fills_the_hole() {
    checks::multi_scripted();
}

#[test]
fn four_hundred_multi_paxos_schedules_agree_and_lose_no_acknowledged_command() {
    checks::multi_chaos();
}
