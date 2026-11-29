//! Server metrics: counters, gauges and the latency histogram, rendered in the Prometheus text format.

use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicI64, AtomicU64};

use crate::histogram::{Histogram, LE_US};

pub(crate) struct Metrics {
    pub(crate) accepted: AtomicU64,
    pub(crate) rejected: AtomicU64,
    pub(crate) active: AtomicI64,
    pub(crate) queued: AtomicI64,
    pub(crate) requests: AtomicU64,
    class: [AtomicU64; 6], // index = status / 100
    pub(crate) handler_panics: AtomicU64,
    pub(crate) worker_panics: AtomicU64,
    pub(crate) reused: AtomicU64, // requests served on an already-used connection
    pub(crate) idle_closed: AtomicU64,
    pub(crate) bytes_out: AtomicU64,
    pub(crate) latency: Histogram,
}

impl Metrics {
    pub(crate) fn new() -> Metrics {
        Metrics {
            accepted: AtomicU64::new(0),
            rejected: AtomicU64::new(0),
            active: AtomicI64::new(0),
            queued: AtomicI64::new(0),
            requests: AtomicU64::new(0),
            class: Default::default(),
            handler_panics: AtomicU64::new(0),
            worker_panics: AtomicU64::new(0),
            reused: AtomicU64::new(0),
            idle_closed: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            latency: Histogram::new(),
        }
    }
    pub(crate) fn count_response(&self, status: u16) {
        self.requests.fetch_add(1, SeqCst);
        self.class[(status / 100).min(5) as usize].fetch_add(1, SeqCst);
    }
    /// Prometheus text exposition format (counters, gauges and a cumulative histogram).
    pub(crate) fn render(&self) -> String {
        let mut s = String::new();
        let mut metric = |name: &str, help: &str, kind: &str, v: i64| {
            s.push_str(&format!(
                "# HELP {name} {help}\n# TYPE {name} {kind}\n{name} {v}\n"
            ));
        };
        metric(
            "http_connections_accepted_total",
            "Connections accepted.",
            "counter",
            self.accepted.load(SeqCst) as i64,
        );
        metric(
            "http_connections_rejected_total",
            "Connections shed with 503 (queue full).",
            "counter",
            self.rejected.load(SeqCst) as i64,
        );
        metric(
            "http_connections_active",
            "Connections currently open.",
            "gauge",
            self.active.load(SeqCst),
        );
        metric(
            "http_queue_depth",
            "Connections waiting for a worker.",
            "gauge",
            self.queued.load(SeqCst),
        );
        metric(
            "http_requests_total",
            "Requests answered.",
            "counter",
            self.requests.load(SeqCst) as i64,
        );
        metric(
            "http_requests_reused_total",
            "Requests served on a reused keep-alive connection.",
            "counter",
            self.reused.load(SeqCst) as i64,
        );
        metric(
            "http_handler_panics_total",
            "Handler panics turned into 500.",
            "counter",
            self.handler_panics.load(SeqCst) as i64,
        );
        metric(
            "http_idle_closed_total",
            "Idle keep-alive connections closed.",
            "counter",
            self.idle_closed.load(SeqCst) as i64,
        );
        metric(
            "http_response_bytes_total",
            "Bytes written.",
            "counter",
            self.bytes_out.load(SeqCst) as i64,
        );
        s.push_str("# HELP http_responses_total Responses by status class.\n# TYPE http_responses_total counter\n");
        for c in 1..=5 {
            s.push_str(&format!(
                "http_responses_total{{class=\"{c}xx\"}} {}\n",
                self.class[c].load(SeqCst)
            ));
        }
        s.push_str("# HELP http_request_duration_us Handler latency in microseconds.\n# TYPE http_request_duration_us histogram\n");
        for (le, n) in LE_US.iter().zip(self.latency.cumulative()) {
            s.push_str(&format!(
                "http_request_duration_us_bucket{{le=\"{le}\"}} {n}\n"
            ));
        }
        s.push_str(&format!(
            "http_request_duration_us_bucket{{le=\"+Inf\"}} {}\n",
            self.latency.count()
        ));
        s.push_str(&format!(
            "http_request_duration_us_sum {}\nhttp_request_duration_us_count {}\n",
            self.latency.sum.load(SeqCst),
            self.latency.count()
        ));
        s
    }
}

/// Reads a metric line `name value` from Prometheus text (unlabelled series only).
pub(crate) fn metric_value(text: &str, name: &str) -> Option<i64> {
    text.lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(' ')?.trim().parse().ok())
}
