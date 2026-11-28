//! The router (methods, `:param` and `*rest` segments, 404 and 405 with `Allow`) and the middleware chain. An `App`
//! is a router with its middleware and its metrics.

use std::sync::Arc;

use crate::metrics::Metrics;
use crate::parser::Request;
use crate::response::Response;

pub(crate) struct Params(Vec<(String, String)>);

impl Params {
    pub(crate) fn get(&self, k: &str) -> &str {
        self.0
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }
}

pub(crate) type Handler = Arc<dyn Fn(&Request, &Params) -> Response + Send + Sync>;
type Next<'a> = &'a dyn Fn(&Request) -> Response;
pub(crate) type Middleware = Arc<dyn Fn(&Request, Next) -> Response + Send + Sync>;

enum Seg {
    Lit(String),
    Param(String),
    Rest(String),
}

struct Route {
    method: &'static str,
    segs: Vec<Seg>,
    handler: Handler,
}

impl Route {
    fn matches(&self, path: &[&str]) -> Option<Params> {
        let mut out = Vec::new();
        for (i, s) in self.segs.iter().enumerate() {
            match s {
                Seg::Lit(l) => {
                    if path.get(i) != Some(&l.as_str()) {
                        return None;
                    }
                }
                Seg::Param(n) => match path.get(i) {
                    Some(v) if !v.is_empty() => out.push((n.clone(), v.to_string())),
                    _ => return None,
                },
                Seg::Rest(n) => {
                    out.push((n.clone(), path.get(i..)?.join("/")));
                    return Some(Params(out));
                }
            }
        }
        (path.len() == self.segs.len()).then_some(Params(out))
    }
}

#[derive(Default)]
pub(crate) struct Router {
    routes: Vec<Route>,
}

impl Router {
    /// Patterns: `/users/:id/posts/:pid`, `/static/*path` (the rest of the path).
    pub(crate) fn add(
        &mut self,
        method: &'static str,
        pattern: &str,
        f: impl Fn(&Request, &Params) -> Response + Send + Sync + 'static,
    ) {
        let segs = pattern
            .trim_start_matches('/')
            .split('/')
            .map(|s| match s.chars().next() {
                Some(':') => Seg::Param(s[1..].to_string()),
                Some('*') => Seg::Rest(s[1..].to_string()),
                _ => Seg::Lit(s.to_string()),
            })
            .collect();
        self.routes.push(Route {
            method,
            segs,
            handler: Arc::new(f),
        });
    }

    fn dispatch(&self, req: &Request) -> Response {
        let segs: Vec<&str> = req.path.trim_start_matches('/').split('/').collect();
        let mut allowed: Vec<&str> = Vec::new();
        for r in &self.routes {
            if let Some(p) = r.matches(&segs) {
                if r.method == req.method || (req.method == "HEAD" && r.method == "GET") {
                    return (r.handler)(req, &p);
                }
                allowed.push(r.method);
            }
        }
        if allowed.is_empty() {
            Response::text(404, format!("no route for {}\n", req.path))
        } else {
            Response::text(405, "method not allowed\n").header("Allow", allowed.join(", "))
        }
    }
}

fn run_chain(mws: &[Middleware], req: &Request, endpoint: Next) -> Response {
    match mws.split_first() {
        None => endpoint(req),
        Some((m, rest)) => m(req, &|r: &Request| run_chain(rest, r, endpoint)),
    }
}

pub(crate) struct App {
    pub(crate) router: Router,
    pub(crate) mws: Vec<Middleware>,
    pub(crate) metrics: Arc<Metrics>,
}

impl App {
    pub(crate) fn handle(&self, req: &Request) -> Response {
        run_chain(&self.mws, req, &|r: &Request| self.router.dispatch(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(r: &Router, method: &str, path: &str) -> Response {
        let req = Request {
            method: method.into(),
            path: path.into(),
            minor: 1,
            ..Default::default()
        };
        r.dispatch(&req)
    }

    #[test]
    fn params_rest_segments_404_and_405() {
        let mut r = Router::default();
        r.add("GET", "/u/:id", |_, p| {
            Response::text(200, format!("u{}", p.get("id")))
        });
        r.add("GET", "/files/*path", |_, p| {
            Response::text(200, p.get("path").to_string())
        });
        assert_eq!(get(&r, "GET", "/u/7").status, 200);
        assert_eq!(
            get(&r, "GET", "/u/").status,
            404,
            "an empty :param does not match"
        );
        assert_eq!(
            get(&r, "HEAD", "/files/a/b").status,
            200,
            "HEAD is served by the GET route"
        );
        let wrong = get(&r, "DELETE", "/u/7");
        assert_eq!(wrong.status, 405);
        assert!(wrong.has_header("Allow", "GET"));
    }

    #[test]
    fn middleware_runs_outside_in() {
        let mut r = Router::default();
        r.add("GET", "/", |_, _| Response::text(200, "x"));
        let tag = |name: &'static str| -> Middleware {
            Arc::new(move |req, next| next(req).header("X-Tag", name))
        };
        let app = App {
            router: r,
            mws: vec![tag("outer"), tag("inner")],
            metrics: Arc::new(Metrics::new()),
        };
        let resp = app.handle(&Request {
            method: "GET".into(),
            path: "/".into(),
            ..Default::default()
        });
        // the inner middleware adds its header first, on the way back out
        assert_eq!(resp.header_values("X-Tag"), ["inner", "outer"]);
    }
}
