//! The first two layers a request meets. ROUTE: a trie over path segments picks the longest matching prefix, so
//! `/api/users` never captures `/api/users-admin`, and the method is chosen at that node. DEADLINE: the client sends
//! its remaining budget in a header, and every hop subtracts what it spent before it forwards the rest.

use std::collections::BTreeMap;

/// One line of the route table. `method: None` matches any method.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub method: Option<&'static str>,
    pub prefix: &'static str,
    pub service: &'static str,
}

/// No route (a 404), or a route without this method (a 405).
#[derive(Debug, PartialEq)]
pub enum RouteError {
    NotFound,
    MethodNotAllowed,
}
fn segments(path: &str) -> Vec<&str> {
    path.split('?')
        .next()
        .unwrap()
        .split('/')
        .filter(|s| !s.is_empty())
        .collect()
}

#[derive(Default)]
struct Node {
    children: BTreeMap<String, Node>,
    routes: Vec<Route>,
}

/// The route table as a trie over path segments.
#[derive(Default)]
pub struct Router(Node);
impl Router {
    pub fn add(&mut self, r: Route) {
        let mut n = &mut self.0;
        for s in segments(r.prefix) {
            n = n.children.entry(s.to_string()).or_default();
        }
        n.routes.push(r);
    }
    /// The DEEPEST node with routes wins; the method is chosen there. A more specific path with the wrong method is a 405, not a fall back.
    pub fn find(&self, method: &str, path: &str) -> Result<&Route, RouteError> {
        let mut n = &self.0;
        let mut best = (!n.routes.is_empty()).then_some(n);
        for s in segments(path) {
            let Some(next) = n.children.get(s) else { break };
            n = next;
            if !n.routes.is_empty() {
                best = Some(n);
            }
        }
        let routes = &best.ok_or(RouteError::NotFound)?.routes;
        let exact = routes.iter().find(|r| r.method == Some(method));
        exact
            .or_else(|| routes.iter().find(|r| r.method.is_none()))
            .ok_or(RouteError::MethodNotAllowed)
    }
}

/// Oracle: scan all routes.
pub(crate) fn route_naive<'a>(
    routes: &'a [Route],
    method: &str,
    path: &str,
) -> Result<&'a Route, RouteError> {
    let p = segments(path);
    let depth = routes
        .iter()
        .filter(|r| p.starts_with(&segments(r.prefix)))
        .map(|r| segments(r.prefix).len())
        .max()
        .ok_or(RouteError::NotFound)?;
    let at: Vec<&Route> = routes
        .iter()
        .filter(|r| segments(r.prefix).len() == depth && p.starts_with(&segments(r.prefix)))
        .collect();
    at.iter()
        .find(|r| r.method == Some(method))
        .or_else(|| at.iter().find(|r| r.method.is_none()))
        .copied()
        .ok_or(RouteError::MethodNotAllowed)
}

// ---- 2. deadlines

/// The header that carries the remaining budget in milliseconds.
pub const DEADLINE_HEADER: &str = "x-deadline-ms";
/// Request headers, as far as this model needs them.
pub type Headers = BTreeMap<&'static str, String>;
/// Parse the incoming budget, cap it by our own maximum, subtract our own cost and what we keep to answer. `None` = do not call.
pub fn forward_budget(
    incoming: &Headers,
    max_ms: u64,
    spent_ms: u64,
    reserve_ms: u64,
) -> Option<Headers> {
    let budget = match incoming.get(DEADLINE_HEADER) {
        Some(v) => v.parse::<u64>().ok()?.min(max_ms), // a malformed header must not become "no limit"
        None => max_ms,
    };
    let left = budget.checked_sub(spent_ms.checked_add(reserve_ms)?)?;
    (left > 0).then(|| Headers::from([(DEADLINE_HEADER, left.to_string())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_string_and_empty_segments_are_ignored() {
        assert_eq!(segments("//a/b/?x=/c"), ["a", "b"]);
        assert!(segments("/").is_empty());
    }

    #[test]
    fn a_malformed_or_overflowing_budget_starts_nothing() {
        let h = Headers::from([(DEADLINE_HEADER, "-5".to_string())]);
        assert!(
            forward_budget(&h, 100, 0, 0).is_none(),
            "malformed is not 'no limit'"
        );
        assert!(
            forward_budget(&Headers::new(), 100, u64::MAX, 1).is_none(),
            "no overflow"
        );
    }
}
