//! What a run is told: which planted bug is on (`Bugs`), how many replicas, clients and operations (`Config`), and the
//! environment drawn from the tape at the start of each run (`World`).

#[derive(Clone, Copy, Debug, Default)]
pub struct Bugs {
    /// A read returns after the first phase, without writing the value it found back to a majority.
    pub(crate) no_write_back: bool,
    /// Timestamps are bare counters: two clients can pick the same timestamp for different values.
    pub(crate) no_tiebreak: bool,
    /// A replica acknowledges a store before it has reached the disk.
    pub(crate) ack_before_persist: bool,
    /// A majority is `n / 2`, not `n / 2 + 1`.
    pub(crate) small_quorum: bool,
    /// A replica applies a store even when its timestamp is older than the one it holds.
    pub(crate) stale_overwrite: bool,
    /// A read returns the first reply's value instead of the one with the highest timestamp.
    pub(crate) first_reply: bool,
    /// A write returns after the first phase, before the value is stored anywhere.
    pub(crate) early_write_ack: bool,
}

impl Bugs {
    pub(crate) const NAMES: [&'static str; 7] = [
        "no_write_back",
        "no_tiebreak",
        "ack_before_persist",
        "small_quorum",
        "stale_overwrite",
        "first_reply",
        "early_write_ack",
    ];
    pub fn only(i: usize) -> Bugs {
        let mut b = Bugs::default();
        match i {
            0 => b.no_write_back = true,
            1 => b.no_tiebreak = true,
            2 => b.ack_before_persist = true,
            3 => b.small_quorum = true,
            4 => b.stale_overwrite = true,
            5 => b.first_reply = true,
            _ => b.early_write_ack = true,
        }
        b
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub replicas: usize,
    pub clients: usize,
    pub ops_per_client: usize,
    pub bugs: Bugs,
    /// Iterate a `HashMap` where the order matters. Only for showing why a simulator must not: the run stops being a function of its seed.
    pub hazard_hash_order: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            replicas: 3,
            clients: 3,
            ops_per_client: 12,
            bugs: Bugs::default(),
            hazard_hash_order: false,
        }
    }
}

/// The environment of one run, drawn from the tape: every seed is a different world.
#[derive(Clone, Debug)]
pub(crate) struct World {
    pub(crate) drop_permille: u64,
    pub(crate) dup_permille: u64,
    pub(crate) min_delay: u64,
    pub(crate) max_delay: u64,
    pub(crate) disk_delay: u64,
    pub(crate) crashes: u64,
    pub(crate) partitions: u64,
    /// Partitions that outlast a client's patience (360 ms of retries), so that some operations are given up on.
    pub(crate) long_partitions: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_turns_on_exactly_the_named_bug() {
        for (i, name) in Bugs::NAMES.iter().enumerate() {
            let text = format!("{:?}", Bugs::only(i));
            assert_eq!(text.matches("true").count(), 1, "{text}");
            assert!(text.contains(&format!("{name}: true")), "{text}");
        }
        assert!(!format!("{:?}", Bugs::default()).contains("true"));
    }
}
