use solution::*;

#[allow(unused_imports)]
use std::time::Duration;

#[allow(dead_code)]
pub fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
        .block_on(f)
}

#[allow(unused_imports)]
use axum::body::{to_bytes, Body};
#[allow(unused_imports)]
use axum::http::{HeaderMap, Request};
#[allow(unused_imports)]
use axum::Router;
#[allow(unused_imports)]
use serde_json::{json, Value};
#[allow(unused_imports)]
use tower::ServiceExt;

#[allow(dead_code)]
pub struct Reply {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: String,
}

#[allow(dead_code)]
impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| Value::String(self.body.clone()))
    }

    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
    }

    /// (status, error code)
    pub fn error(&self) -> (u16, String) {
        (
            self.status,
            self.json()["error"]["code"]
                .as_str()
                .unwrap_or("<no error code>")
                .to_string(),
        )
    }
}

#[allow(dead_code)]
pub fn failure(status: u16, code: &str) -> (u16, String) {
    (status, code.to_string())
}

#[allow(dead_code)]
pub async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Reply {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(Body::from(body.to_string())).unwrap();
    let exchange = async {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1 << 22).await.unwrap();
        Reply {
            status,
            headers,
            body: String::from_utf8_lossy(&bytes).into_owned(),
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(3600), exchange)
        .await
        .expect("the response did not finish")
}

#[allow(dead_code)]
pub async fn get(app: &Router, uri: &str) -> Reply {
    send(app, "GET", uri, &[], "").await
}

#[allow(dead_code)]
pub async fn post_job(app: &Router, key: &str, body: &str) -> Reply {
    send(app, "POST", "/v1/jobs", &[("idempotency-key", key)], body).await
}

#[allow(dead_code)]
pub fn job_json(source: &str, work_ms: u64) -> String {
    json!({"source": source, "width": 10, "height": 20, "work_ms": work_ms}).to_string()
}

#[allow(dead_code)]
pub fn spec(source: &str, work_ms: u64) -> Spec {
    Spec {
        source: source.to_string(),
        width: 10,
        height: 20,
        format: "png".to_string(),
        work_ms,
    }
}

#[allow(unused_imports)]
use std::future::Future;
#[allow(unused_imports)]
use std::pin::Pin;
#[allow(unused_imports)]
use std::sync::atomic::{AtomicUsize, Ordering};
#[allow(unused_imports)]
use std::sync::{Arc, Mutex};
#[allow(unused_imports)]
use tokio::time::{sleep, Instant};

#[allow(dead_code)]
pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[allow(dead_code)]
pub async fn settle() {
    sleep(ms(1)).await;
}

#[allow(dead_code)]
pub struct Alive(pub Arc<AtomicUsize>);

#[allow(dead_code)]
impl Drop for Alive {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[allow(dead_code)]
/// The work the tests give the service. It takes `work_ms` of virtual time, and the source says how it ends:
/// `bad..` returns an error, `panic..` and `payload..` panic, `early..` panics before there is a future.
#[derive(Clone)]
pub struct Probe {
    pub zero: Instant,
    /// (virtual ms, source) of every call, in order.
    pub calls: Arc<Mutex<Vec<(u64, String)>>>,
    pub finished: Arc<Mutex<Vec<String>>>,
    /// Work futures that exist now, and the most there ever were.
    pub alive: Arc<AtomicUsize>,
    pub peak: Arc<AtomicUsize>,
}

#[allow(dead_code)]
pub type Work = Pin<Box<dyn Future<Output = Result<String, String>> + Send>>;

#[allow(dead_code)]
#[allow(clippy::new_without_default)]
impl Probe {
    pub fn new() -> Self {
        Probe {
            zero: Instant::now(),
            calls: Default::default(),
            finished: Default::default(),
            alive: Default::default(),
            peak: Default::default(),
        }
    }

    pub fn work(&self) -> impl Fn(Spec) -> Work + Send + Sync + 'static + use<> {
        let probe = self.clone();
        move |spec: Spec| -> Work {
            let at = probe.zero.elapsed().as_millis() as u64;
            probe.calls.lock().unwrap().push((at, spec.source.clone()));
            if spec.source.starts_with("early") {
                panic!("no decoder for {}", spec.source);
            }
            let now = probe.alive.fetch_add(1, Ordering::SeqCst) + 1;
            probe.peak.fetch_max(now, Ordering::SeqCst);
            let alive = Alive(probe.alive.clone());
            let finished = probe.finished.clone();
            Box::pin(async move {
                let _alive = alive;
                sleep(ms(spec.work_ms)).await;
                if spec.source.starts_with("panic") {
                    panic!("decoder crashed on {}", spec.source);
                }
                if spec.source.starts_with("payload") {
                    std::panic::panic_any(7u8);
                }
                finished.lock().unwrap().push(spec.source.clone());
                if spec.source.starts_with("bad") {
                    return Err(format!("{} is not an image", spec.source));
                }
                Ok(format!("done {}", spec.source))
            })
        }
    }

    pub fn calls(&self) -> Vec<(u64, String)> {
        self.calls.lock().unwrap().clone()
    }

    pub fn called(&self) -> Vec<String> {
        self.calls().into_iter().map(|c| c.1).collect()
    }

    pub fn alive(&self) -> usize {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn peak(&self) -> usize {
        self.peak.load(Ordering::SeqCst)
    }
}

#[allow(dead_code)]
pub fn service(limit: usize) -> (JobService, Probe) {
    let probe = Probe::new();
    (JobService::new(limit, probe.work()), probe)
}

#[allow(dead_code)]
/// Submits a new job and returns its id.
pub fn add(service: &JobService, source: &str, work_ms: u64) -> u64 {
    service
        .submit(source, spec(source, work_ms))
        .expect("accepted")
        .0
        .id
}

#[allow(dead_code)]
pub fn job(service: &JobService, id: u64) -> JobView {
    service.store().get(id).expect("the job exists")
}

#[allow(dead_code)]
pub fn status(service: &JobService, id: u64) -> Status {
    job(service, id).status
}

#[allow(dead_code)]
/// (status, output, error)
pub fn ending(service: &JobService, id: u64) -> (Status, Option<String>, Option<String>) {
    let j = job(service, id);
    (j.status, j.output, j.error)
}

#[allow(dead_code)]
pub fn history(service: &JobService, id: u64) -> Vec<&'static str> {
    service
        .store()
        .events(id, 0)
        .expect("the job exists")
        .iter()
        .map(|e| e.name)
        .collect()
}

#[test]
fn a_job_runs_and_succeeds() {
    run(async {
        let (s, _) = service(2);
        let id = add(&s, "cat", 50);
        settle().await;
        check!("while the work runs", status(&s, id), Status::Running);
        sleep(ms(60)).await;
        check!(
            "afterwards",
            ending(&s, id),
            (Status::Succeeded, Some("done cat".to_string()), None)
        );
        check!(
            "history",
            history(&s, id),
            vec!["job.queued", "job.started", "job.succeeded"]
        );
    });
}

#[test]
fn only_a_few_at_a_time() {
    run(async {
        let (s, p) = service(2);
        for name in ["a", "b", "c", "d", "e"] {
            add(&s, name, 10);
        }
        sleep(ms(100)).await;
        check!("most at once", p.peak(), 2);
        let want: Vec<(u64, String)> = [(0, "a"), (0, "b"), (10, "c"), (10, "d"), (20, "e")]
            .map(|(t, n)| (t, n.to_string()))
            .into();
        check!("(start ms, source)", p.calls(), want);
    });
}

#[test]
fn an_error_fails_the_job() {
    run(async {
        let (s, _) = service(1);
        let id = add(&s, "bad.corrupt", 5);
        sleep(ms(10)).await;
        check!(
            "job",
            ending(&s, id),
            (
                Status::Failed,
                None,
                Some("bad.corrupt is not an image".to_string())
            )
        );
    });
}

#[test]
fn a_panic_fails_only_that_job() {
    run(async {
        let (s, _) = service(1);
        let broken = add(&s, "panic.png", 5);
        let fine = add(&s, "fine", 5);
        sleep(ms(50)).await;
        check!(
            "the panicking job",
            ending(&s, broken),
            (
                Status::Failed,
                None,
                Some("worker panicked: decoder crashed on panic.png".to_string())
            )
        );
        check!("the one after it", status(&s, fine), Status::Succeeded);
    });
}

#[test]
fn over_http() {
    run(async {
        let (s, p) = service(1);
        let app = router(s);
        let r = post_job(&app, "k", &job_json("web", 30)).await;
        check!(
            "POST answers while the job has yet to run",
            (r.status, r.json()["status"].clone()),
            (201, json!("queued"))
        );
        post_job(&app, "k", &job_json("web", 30)).await;
        sleep(ms(100)).await;
        check!(
            "the job",
            get(&app, "/v1/jobs/1").await.json()["output"].clone(),
            json!("done web")
        );
        check!("a retry runs nothing", p.called(), vec!["web".to_string()]);
    });
}
