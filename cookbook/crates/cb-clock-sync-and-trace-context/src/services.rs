//! A five-service system that propagates trace context: each service parses the incoming headers, opens a
//! child span, calls its downstream services in stages, and reports its span to the collector when it finishes.
//! An invalid `traceparent` starts a new trace, as the spec asks. Spans reach the collector in completion order.

use crate::Rng;
use crate::trace_context::{TraceParent, TraceState};

#[derive(Debug, Clone)]
pub(crate) struct Span {
    pub(crate) trace_id: u128,
    pub(crate) span_id: u64,
    pub(crate) parent: Option<u64>,
    pub(crate) svc: &'static str,
    pub(crate) start: u64,
    pub(crate) end: u64,
    pub(crate) flags: u8,
    pub(crate) tracestate_in: Vec<String>,
}

pub(crate) struct World {
    pub(crate) rng: Rng,
    pub(crate) spans: Vec<Span>,
    pub(crate) restarts: u32,
}

impl World {
    fn stages(&mut self, svc: &str) -> Vec<Vec<&'static str>> {
        match svc {
            "frontend" => vec![vec!["auth", "orders"]], // auth runs in parallel with orders
            "orders" => {
                let n = self.rng.range(1, 2) as usize;
                vec![vec!["inventory"; n], vec!["payments"]]
            }
            "payments" => vec![vec!["fraud"]],
            _ => vec![],
        }
    }

    /// Handle one request. `traceparent`/`tracestate` are the incoming headers. Returns the end time.
    pub(crate) fn handle(
        &mut self,
        svc: &'static str,
        traceparent: Option<&str>,
        tracestate: Option<&str>,
        arrive: u64,
    ) -> u64 {
        let (trace_id, parent, flags) = match traceparent.map(TraceParent::parse) {
            Some(Ok(tp)) => (tp.trace_id, Some(tp.parent_id), tp.flags),
            invalid => {
                if invalid.is_some() {
                    self.restarts += 1; // spec: an invalid traceparent means "start a new trace"
                }
                (self.rng.nonzero_u128(), None, self.rng.chance(50) as u8) // head-based sampling decision
            }
        };
        let mut state = tracestate
            .and_then(|h| TraceState::parse(h).ok())
            .unwrap_or_default();
        let tracestate_in = state.keys().iter().map(|k| k.to_string()).collect();
        let span_id = self.rng.nonzero_u64();
        state.set_front(svc, &format!("{span_id:016x}"));

        let mut t = arrive + self.rng.range(1, 4);
        for stage in self.stages(svc) {
            let mut stage_end = t;
            for callee in stage {
                let out = TraceParent {
                    version: 0,
                    trace_id,
                    parent_id: span_id,
                    flags,
                }
                .to_string();
                let net = self.rng.range(1, 3);
                let done = self.handle(callee, Some(&out), Some(&state.header()), t + net);
                stage_end = stage_end.max(done + net);
            }
            t = stage_end + self.rng.range(0, 2);
        }
        let end = t + self.rng.range(1, 4);
        if flags & 1 == 1 {
            // Collector only keeps sampled traces; spans arrive in completion order, children before parents.
            self.spans.push(Span {
                trace_id,
                span_id,
                parent,
                svc,
                start: arrive,
                end,
                flags,
                tracestate_in,
            });
        }
        end
    }
}
