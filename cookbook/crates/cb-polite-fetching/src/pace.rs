//! One host at a time. Ask [`Pace::before`] whether a request may go now, and report each answer to [`Pace::after`].
//! Time is passed in as a number, so nothing here sleeps. Every spelling of a host shares one entry. The wait never
//! comes sooner than asked, failures back off with jitter, and a refusal stops the host for good.

use std::collections::HashMap;

use crate::headers::retry_after_ms;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// the least time between the end of one request to a host and the start of the next
    pub(crate) gap_ms: u64,
    pub(crate) backoff_base_ms: u64,
    pub(crate) backoff_cap_ms: u64,
    /// a host that asks for a longer wait is left alone
    pub(crate) longest_wait_ms: u64,
    /// failures in a row before the host is left alone
    pub(crate) strikes: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stop {
    Refused(u16),
    AsksTooMuch,
    UnreadableWait,
    KeptFailing,
    /// the host text could not be read, so nothing may be sent
    BadHost,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Go {
    Now,
    NotBefore(u64),
    Stopped(Stop),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Verdict {
    Done,
    /// ask for the same page again, when the host is ready
    Retry,
    /// this page will not work; others on the host may
    SkipPage,
    StopHost(Stop),
}

/// One key for every spelling of a host: lower case, no final dot and no port. Merging ports is stricter than
/// needed, never looser. `None` if the text is not a bare host with an optional port.
fn host_key(host: &str) -> Option<String> {
    if host.contains(|c: char| {
        matches!(c, '/' | '\\' | '?' | '#' | '@') || c.is_whitespace() || c.is_control()
    }) {
        return None;
    }
    let url = reqwest::Url::parse(&format!("http://{host}/")).ok()?;
    let name = url.host_str()?.trim_end_matches('.');
    (!name.is_empty()).then(|| name.to_string())
}

#[derive(Debug, Default)]
pub(crate) struct Host {
    ready_at: u64,
    pub(crate) strikes: u32,
    stopped: Option<Stop>,
}

pub(crate) struct Pace {
    limits: Limits,
    pub(crate) hosts: HashMap<String, Host>,
    random: u64,
}

impl Pace {
    pub(crate) fn new(limits: Limits, seed: u64) -> Pace {
        Pace {
            limits,
            hosts: HashMap::new(),
            random: seed | 1,
        }
    }

    /// A number from 0 to `most`. Good enough to spread requests out; never use it for secrets.
    fn jitter(&mut self, most: u64) -> u64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        self.random % most.saturating_add(1)
    }

    pub(crate) fn before(&self, host: &str, now_ms: u64) -> Go {
        let Some(key) = host_key(host) else {
            return Go::Stopped(Stop::BadHost);
        };
        match self.hosts.get(&key) {
            Some(Host {
                stopped: Some(why), ..
            }) => Go::Stopped(*why),
            Some(h) if h.ready_at > now_ms => Go::NotBefore(h.ready_at),
            _ => Go::Now,
        }
    }

    /// Records an answer. `status` is `None` when there was no answer. Call it when the answer has arrived,
    /// and do not send another request to this host before that.
    pub(crate) fn after(
        &mut self,
        host: &str,
        now_ms: u64,
        status: Option<u16>,
        retry_after: Option<&str>,
        unix_now: i64,
    ) -> Verdict {
        let Some(key) = host_key(host) else {
            return Verdict::StopHost(Stop::BadHost);
        };
        let limits = self.limits;
        let before = self.hosts.get(&key).map_or(0, |h| h.strikes);
        // a Retry-After counts whatever the status is
        let asked = retry_after.map(|v| retry_after_ms(v, unix_now));
        let success = matches!(status, Some(200..=299 | 304));
        let failed =
            matches!(status, None | Some(408 | 429 | 500..=599)) || (asked.is_some() && !success);
        // only a plain success starts the count again
        let strikes = if failed {
            before.saturating_add(1)
        } else if success && asked.is_none() {
            0
        } else {
            before
        };
        let verdict = match (status, asked) {
            // the host has said no: asking again, or asking differently, is not the answer
            (Some(code @ (401 | 403 | 407 | 451)), _) => Verdict::StopHost(Stop::Refused(code)),
            (_, Some(None)) => Verdict::StopHost(Stop::UnreadableWait),
            // waiting less than asked would be ignoring the answer, so a long wait ends the visit
            (_, Some(Some(ms))) if ms > limits.longest_wait_ms => {
                Verdict::StopHost(Stop::AsksTooMuch)
            }
            _ if failed && strikes >= limits.strikes => Verdict::StopHost(Stop::KeptFailing),
            _ if failed => Verdict::Retry,
            _ if success => Verdict::Done,
            _ => Verdict::SkipPage,
        };
        let wait = match asked.flatten() {
            // never sooner than asked; the jitter comes on top, so that clients spread out
            Some(ms) => ms
                .max(limits.gap_ms)
                .saturating_add(self.jitter(limits.gap_ms)),
            None if failed => {
                let doubled = limits
                    .backoff_base_ms
                    .saturating_mul(1u64 << strikes.saturating_sub(1).min(20));
                self.jitter(doubled.min(limits.backoff_cap_ms))
                    .max(limits.gap_ms)
            }
            None => limits.gap_ms,
        };
        let entry = self.hosts.entry(key).or_default();
        entry.strikes = strikes;
        entry.ready_at = entry.ready_at.max(now_ms.saturating_add(wait));
        if let Verdict::StopHost(why) = verdict {
            entry.stopped.get_or_insert(why);
        }
        verdict
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        gap_ms: 1000,
        backoff_base_ms: 2000,
        backoff_cap_ms: 60_000,
        longest_wait_ms: 600_000,
        strikes: 4,
    };

    #[test]
    fn not_modified_counts_as_a_success() {
        let mut pace = Pace::new(LIMITS, 1);
        assert_eq!(pace.after("a.test", 0, Some(304), None, 0), Verdict::Done);
    }

    #[test]
    fn two_spellings_of_one_host_share_one_gap() {
        let mut pace = Pace::new(LIMITS, 1);
        pace.after("A.Test.", 100, Some(200), None, 0);
        assert_eq!(pace.before("a.test:8080", 100), Go::NotBefore(1100));
    }

    #[test]
    fn a_wait_of_zero_still_keeps_the_gap() {
        let mut pace = Pace::new(LIMITS, 1);
        pace.after("a.test", 0, Some(503), Some("0"), 0);
        let Go::NotBefore(ready) = pace.before("a.test", 0) else {
            panic!("no wait at all")
        };
        assert!(ready >= LIMITS.gap_ms, "{ready}");
    }
}
