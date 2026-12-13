//! The whole gateway under failure injection: a discrete-event simulation over a virtual 10 seconds. Requests
//! arrive at random, the balancer picks among instances the bulkhead and the breakers allow, failed attempts retry
//! within the budget and the client's deadline, and a fault plan makes instances slow and wrong for a while.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::Rng;
use crate::discovery::{Balancer, Policy};
use crate::protect::{Breaker, Permit, RetryBudget, State};

const INSTANCES: u32 = 5;
pub(crate) const BULKHEAD: u64 = 20;
const CLIENT_BUDGET: u64 = 100;
const ATTEMPT_TIMEOUT: u64 = 40;
const MAX_ATTEMPTS: u32 = 3;

struct Attempt {
    request: usize,
    instance: u32,
    permit: Permit,
    ok: bool,
}

#[derive(Clone, Copy)]
struct Request {
    arrived: u64,
    attempts: u32,
}
pub(crate) struct Faults {
    pub(crate) failing: fn(u32, u64) -> bool,
    pub(crate) use_breaker: bool,
    pub(crate) budget_percent: u64,
}

#[derive(Default)]
pub(crate) struct Report {
    pub(crate) requests: u64,
    pub(crate) ok: u64,
    pub(crate) attempts: u64,
    pub(crate) retries: u64,
    pub(crate) budget_denied: u64,
    shed: u64,
    pub(crate) max_in_flight: u64,
    pub(crate) per_instance_bad_window: Vec<u64>,
    pub(crate) breakers: Vec<(u32, u32, State)>, // opened, closed, final state
    pub(crate) ok_after_recovery: u64,
    pub(crate) requests_after_recovery: u64,
}
struct Sim {
    breakers: Vec<Breaker>,
    in_flight: Vec<u64>,
    events: BinaryHeap<Reverse<(u64, u64, usize)>>, // (finish time, seq, attempt)
    attempts: Vec<Attempt>,
    requests: Vec<Request>,
    budget: RetryBudget,
    balancer: Balancer,
    rng: Rng,
    report: Report,
}

impl Sim {
    /// Try to start one attempt for `request`; false if there is no instance or no time.
    fn start(&mut self, request: usize, now: u64, f: &Faults) -> bool {
        let remaining = (self.requests[request].arrived + CLIENT_BUDGET).saturating_sub(now);
        if remaining == 0 {
            return false;
        }
        let candidates: Vec<u32> = (0..INSTANCES)
            .filter(|&i| {
                self.in_flight[i as usize] < BULKHEAD
                    && (!f.use_breaker || self.breakers[i as usize].available(now))
            })
            .collect();
        let in_flight = &self.in_flight;
        let Some(i) = self
            .balancer
            .pick(&candidates, &|c| in_flight[c as usize], &mut self.rng)
        else {
            return false;
        };
        let permit = if f.use_breaker {
            self.breakers[i as usize]
                .acquire(now)
                .expect("an available breaker admits")
        } else {
            Permit { epoch: 0 }
        };
        let bad = (f.failing)(i, now);
        // a failing instance is slow AND wrong: most calls hang until the timeout, the rest error quickly
        let natural = if bad {
            if self.rng.below(10) < 6 { 1000 } else { 3 }
        } else {
            5 + self.rng.below(15)
        };
        let limit = ATTEMPT_TIMEOUT.min(remaining);
        let ok = !bad && natural <= limit;
        self.in_flight[i as usize] += 1;
        assert!(self.in_flight[i as usize] <= BULKHEAD);
        self.report.max_in_flight = self.report.max_in_flight.max(self.in_flight[i as usize]);
        self.report.attempts += 1;
        if (2000..4000).contains(&now) {
            self.report.per_instance_bad_window[i as usize] += 1;
        }
        self.requests[request].attempts += 1;
        let seq = self.attempts.len();
        self.events
            .push(Reverse((now + natural.min(limit), seq as u64, seq)));
        self.attempts.push(Attempt {
            request,
            instance: i,
            permit,
            ok,
        });
        true
    }
    fn finish(&mut self, id: usize, now: u64, f: &Faults) {
        let (request, i, permit, ok) = {
            let a = &self.attempts[id];
            (a.request, a.instance as usize, a.permit, a.ok)
        };
        self.in_flight[i] -= 1;
        if f.use_breaker {
            self.breakers[i].record(permit, ok, now);
        }
        let req = self.requests[request];
        assert!(
            now <= req.arrived + CLIENT_BUDGET,
            "no attempt may outlive the client's deadline"
        );
        if ok {
            self.report.ok += 1;
            self.report.ok_after_recovery += u64::from(req.arrived >= 6000);
        } else if req.attempts < MAX_ATTEMPTS && now < req.arrived + CLIENT_BUDGET {
            if self.budget.try_retry() {
                if self.start(request, now, f) {
                    self.report.retries += 1;
                }
            } else {
                self.report.budget_denied += 1;
            }
        }
    }
}
pub(crate) fn simulate(f: &Faults, seed: u64) -> Report {
    let mut s = Sim {
        breakers: (0..INSTANCES).map(|_| Breaker::new()).collect(),
        in_flight: vec![0; INSTANCES as usize],
        events: BinaryHeap::new(),
        attempts: vec![],
        requests: vec![],
        budget: RetryBudget::new(f.budget_percent, 20),
        balancer: Balancer {
            policy: Policy::PowerOfTwo,
            cursor: 0,
        },
        rng: Rng(seed),
        report: Report {
            per_instance_bad_window: vec![0; INSTANCES as usize],
            ..Default::default()
        },
    };
    for now in 0..10_000u64 {
        while s.events.peek().is_some_and(|e| e.0.0 <= now) {
            let Reverse((at, _, id)) = s.events.pop().unwrap();
            s.finish(id, at, f);
        }
        for _ in 0..s.rng.below(3) {
            s.budget.on_request();
            s.report.requests += 1;
            s.report.requests_after_recovery += u64::from(now >= 6000);
            s.requests.push(Request {
                arrived: now,
                attempts: 0,
            });
            let id = s.requests.len() - 1;
            if !s.start(id, now, f) {
                s.report.shed += 1;
            }
        }
        assert!(
            s.report.retries * 100 <= s.report.requests * f.budget_percent + 20 * 100,
            "retry budget exceeded at t={now}"
        );
    }
    while let Some(Reverse((at, _, id))) = s.events.pop() {
        s.finish(id, at, f);
    }
    assert!(
        s.in_flight.iter().all(|&n| n == 0),
        "every attempt released its bulkhead slot"
    );
    s.report.breakers = s
        .breakers
        .iter()
        .map(|b| (b.metrics.opened, b.metrics.closed, b.state))
        .collect();
    s.report
}
pub(crate) fn one_bad(i: u32, now: u64) -> bool {
    i == 2 && (2000..4000).contains(&now)
}
pub(crate) fn all_bad(_: u32, now: u64) -> bool {
    (2000..4000).contains(&now)
}
