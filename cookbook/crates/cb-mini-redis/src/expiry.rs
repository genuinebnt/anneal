//! Stage 7, expiry. Keys with a deadline sit in [`Expires`](crate::engine::Expires): a Vec plus a position map,
//! so picking a random key is O(1). Expiry is LAZY (every lookup checks the deadline first) and ACTIVE (a sampling cycle on the
//! timer). An expired key is logged as an explicit DEL, so replaying the log never needs a clock.

use std::time::{Duration, Instant};

use crate::engine::{Engine, R, int};
use crate::protocol::B;

impl Engine {
    /// LAZY expiry: every access path calls this first, so an expired key is never observable.
    pub(crate) fn expire_if_needed(&mut self, key: &[u8]) -> bool {
        if !self.loading && self.expires.get(key).is_some_and(|t| t <= self.now) {
            self.delete_expired(key);
            return true;
        }
        false
    }

    /// Expiry is replicated to the AOF as an explicit DEL, so replay never has to agree with a wall clock.
    pub(crate) fn delete_expired(&mut self, key: &[u8]) {
        self.map.remove(key);
        self.expires.remove(key);
        self.touch(key);
        self.stats.expired += 1;
        self.log.push(vec![b"DEL".to_vec(), key.to_vec()]);
    }

    /// ACTIVE expiry, the Redis algorithm: sample 20 random keys that have a TTL, delete the expired ones, and repeat
    /// while more than 25% of the sample was expired (the keyspace is then probably full of garbage). The bound on
    /// iterations/time stops a huge expiry storm from stalling the single executor thread.
    pub(crate) fn active_expire_cycle(
        &mut self,
        max_rounds: u32,
        budget: Option<Duration>,
    ) -> usize {
        self.now = self.clock.now_ms();
        let (start, mut deleted) = (Instant::now(), 0);
        for _ in 0..max_rounds {
            let n = self.expires.len().min(20);
            if n == 0 {
                break;
            }
            let mut hit = 0;
            for _ in 0..n {
                if self.expires.len() == 0 {
                    break;
                }
                let i = self.rng.below(self.expires.len() as u64) as usize;
                let (k, t) = self.expires.items[i].clone();
                if t <= self.now {
                    self.delete_expired(&k);
                    hit += 1;
                }
            }
            deleted += hit;
            if hit * 4 <= n || budget.is_some_and(|b| start.elapsed() > b) {
                break;
            }
        }
        deleted
    }

    pub(crate) fn touch(&mut self, key: &[u8]) {
        self.dirty += 1;
        if let Some(ws) = self.watchers.get(key) {
            self.dirty_clients.extend(ws.iter().copied());
        }
    }

    /// call after every real mutation of `key`: bump dirty/watchers, drop the key if the aggregate became empty
    pub(crate) fn after_write(&mut self, key: &[u8]) {
        self.touch(key);
        if self.map.get(key).is_some_and(|v| v.is_empty()) {
            self.map.remove(key);
            self.expires.remove(key);
        }
    }

    pub(crate) fn propagate(&mut self, rec: Vec<B>) {
        self.custom = true;
        self.log.push(rec);
    }

    pub(crate) fn set_expire_at(&mut self, key: &[u8], at: i64) -> R {
        self.expire_if_needed(key);
        if !self.map.contains_key(key) {
            return int(0);
        }
        // while replaying, a past deadline is only stored: later records were written while the key was alive
        if at <= self.now as i64 && !self.loading {
            self.map.remove(key);
            self.expires.remove(key);
            self.touch(key);
            self.propagate(vec![b"DEL".to_vec(), key.to_vec()]);
        } else {
            self.expires.set(key, at.max(0) as u64);
            self.touch(key);
            self.propagate(vec![
                b"PEXPIREAT".to_vec(),
                key.to_vec(),
                at.to_string().into_bytes(),
            ]);
        }
        int(1)
    }
}

#[cfg(test)]
mod tests {
    use crate::checks::Direct;
    use crate::clock::ManualClock;
    use crate::config::Config;
    use crate::protocol::Frame;

    #[test]
    fn an_expired_key_is_never_seen_even_before_it_is_reclaimed() {
        let clock = ManualClock::new(1_000_000);
        let mut d = Direct::open(Config::default(), &clock).unwrap();
        d.ask(1, "SET k v PX 100");
        clock.advance(99);
        assert_eq!(d.ask(1, "GET k"), Frame::bulk("v"));
        clock.advance(1);
        assert_eq!(d.ask(1, "GET k"), Frame::Null, "lazy expiry on lookup");
        assert_eq!(
            d.ask(1, "DBSIZE"),
            Frame::Int(0),
            "the lookup also removed it"
        );
    }
}
