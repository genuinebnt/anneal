//! The registry and the Prometheus text format. The registry hands out counters by name and label set, and caps
//! the series per metric so a user id cannot grow it without bound. Exposition writes the text format with its
//! escaping; a strict parser reads it back, so the checks can round-trip hostile label values.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::instruments::{Counter, Histogram};

pub type Labels = Vec<(String, String)>;
pub(crate) const OVERFLOW: &str = "__overflow__";
struct Family {
    help: String,
    series: BTreeMap<Labels, Arc<Counter>>,
}

/// Counter families only: gauges and histograms expose the same way, one sample line per value.
pub struct Registry {
    families: Mutex<BTreeMap<String, Family>>,
    max_series: usize,
    pub(crate) overflowed: Counter,
}
fn valid_name(s: &str, colon: bool) -> bool {
    !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || (colon && c == ':'))
}

impl Registry {
    pub fn new(max_series: usize) -> Self {
        Registry {
            families: Mutex::default(),
            max_series,
            overflowed: Counter::default(),
        }
    }
    /// Get-or-create. Callers should keep the returned handle: the hot path is then one atomic add, no lock.
    pub fn counter(&self, name: &str, help: &str, labels: &[(&str, &str)]) -> Arc<Counter> {
        assert!(
            valid_name(name, true) && labels.iter().all(|(k, _)| valid_name(k, false)),
            "bad metric or label name"
        );
        let mut key: Labels = labels
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        key.sort(); // {a,b} and {b,a} are the same series
        assert!(
            key.windows(2).all(|w| w[0].0 != w[1].0),
            "repeated label name"
        );
        let mut families = self.families.lock().unwrap();
        let family = families.entry(name.to_string()).or_insert_with(|| Family {
            help: help.to_string(),
            series: BTreeMap::new(),
        });
        if !family.series.contains_key(&key) && family.series.len() >= self.max_series {
            self.overflowed.add(1);
            key.iter_mut().for_each(|(_, v)| *v = OVERFLOW.to_string());
        }
        family.series.entry(key).or_default().clone()
    }
    pub fn expose(&self) -> String {
        let mut out = String::new();
        for (name, family) in self.families.lock().unwrap().iter() {
            out += &format!(
                "# HELP {name} {}\n# TYPE {name} counter\n",
                escape(&family.help, false)
            );
            for (labels, c) in &family.series {
                out += &sample_line(name, labels, c.get() as f64);
            }
        }
        out
    }
}

/// HELP text escapes backslash and newline; label VALUES also escape the double quote.
pub(crate) fn escape(s: &str, quote: bool) -> String {
    let s = s.replace('\\', "\\\\").replace('\n', "\\n");
    if quote { s.replace('"', "\\\"") } else { s }
}
fn sample_line(name: &str, labels: &Labels, value: f64) -> String {
    let inner: Vec<String> = labels
        .iter()
        .map(|(k, v)| format!("{k}=\"{}\"", escape(v, true)))
        .collect();
    let braces = if inner.is_empty() {
        String::new()
    } else {
        format!("{{{}}}", inner.join(","))
    };
    let value = if value == f64::INFINITY {
        "+Inf".to_string()
    } else {
        value.to_string()
    };
    format!("{name}{braces} {value}\n")
}
pub fn expose_histogram(name: &str, help: &str, h: &Histogram) -> String {
    let mut out = format!(
        "# HELP {name} {}\n# TYPE {name} histogram\n",
        escape(help, false)
    );
    let cum = h.cumulative();
    for (i, &c) in cum.iter().enumerate() {
        let le = h.bounds.get(i).map_or("+Inf".to_string(), f64::to_string);
        out += &sample_line(
            &format!("{name}_bucket"),
            &vec![("le".into(), le)],
            c as f64,
        );
    }
    out += &sample_line(&format!("{name}_sum"), &vec![], h.sum.get());
    out += &sample_line(
        &format!("{name}_count"),
        &vec![],
        *cum.last().unwrap() as f64,
    );
    out
}

/// A strict parser for the sample lines this file writes (no timestamps, no exemplars).
pub(crate) fn parse_sample(line: &str) -> Option<(String, Labels, f64)> {
    let end = line.find(['{', ' '])?;
    let (name, mut rest) = line.split_at(end);
    if !valid_name(name, true) {
        return None;
    }
    let mut labels = vec![];
    if let Some(mut body) = rest.strip_prefix('{') {
        loop {
            let (key, after) = body.split_once("=\"")?;
            if !valid_name(key, false) {
                return None;
            }
            let mut value = String::new();
            let mut chars = after.char_indices();
            let close = loop {
                match chars.next()? {
                    (i, '"') => break i,
                    (_, '\\') => value.push(match chars.next()?.1 {
                        'n' => '\n',
                        c @ ('\\' | '"') => c,
                        _ => return None,
                    }),
                    (_, c) => value.push(c),
                }
            };
            labels.push((key.to_string(), value));
            body = &after[close + 1..];
            if let Some(next) = body.strip_prefix(',') {
                body = next;
            } else {
                rest = body.strip_prefix('}')?;
                break;
            }
        }
    }
    let value = rest.strip_prefix(' ')?;
    let value = if value == "+Inf" {
        f64::INFINITY
    } else {
        value.parse().ok()?
    };
    Some((name.to_string(), labels, value))
}
pub fn parse_exposition(text: &str) -> BTreeMap<(String, Labels), f64> {
    let mut out = BTreeMap::new();
    // split on '\n' only: a raw '\r' is legal inside a label value
    for line in text
        .split('\n')
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (name, labels, v) =
            parse_sample(line).unwrap_or_else(|| panic!("unparseable line {line:?}"));
        assert!(
            out.insert((name, labels), v).is_none(),
            "duplicate series {line:?}"
        );
    }
    out
}

/// Increase over a series of scrapes of one counter. A drop means the process restarted and began again from 0.
pub fn increase(samples: &[u64]) -> u64 {
    samples
        .windows(2)
        .map(|w| if w[1] >= w[0] { w[1] - w[0] } else { w[1] })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_order_does_not_make_a_new_series() {
        let reg = Registry::new(10);
        reg.counter("x", "x", &[("a", "1"), ("b", "2")]).add(1);
        reg.counter("x", "x", &[("b", "2"), ("a", "1")]).add(1);
        assert_eq!(
            reg.expose().lines().filter(|l| !l.starts_with('#')).count(),
            1
        );
    }

    #[test]
    fn names_follow_the_prometheus_rules() {
        assert!(
            valid_name("job:rate5m", true) && !valid_name("job:rate5m", false),
            "colons only in metric names"
        );
        assert!(!valid_name("5xx", true) && !valid_name("", true));
    }

    #[test]
    fn a_sample_line_round_trips_an_escaped_value() {
        let labels: Labels = vec![("p".into(), "a\"b\\c\nd".into())];
        let line = sample_line("m", &labels, f64::INFINITY);
        assert_eq!(
            parse_sample(line.trim_end()),
            Some(("m".into(), labels, f64::INFINITY))
        );
    }
}
