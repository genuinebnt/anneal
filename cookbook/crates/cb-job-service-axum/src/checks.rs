//! The edge cases: shutdown, cancel and bad requests. Each runs on a single-threaded runtime, so a spawned worker
//! runs only when the check awaits and the order of events is fixed. `cargo test` runs each one as a test
//! (`tests/checks.rs`), and the binary runs them all after the scenarios.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use futures_util::FutureExt;
use serde_json::json;

use crate::app::App;
use crate::client::{call, create, spec_json};
use crate::domain::{Spec, Status};
use crate::errors::ApiError;
use crate::http::router;

/// A single-threaded runtime: a spawned worker runs only when the check awaits, so the order of events is fixed.
fn block_on<F: Future>(check: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(check)
}

fn spec(work_ms: u64) -> Spec {
    serde_json::from_str(&spec_json("edge.png", work_ms)).expect("valid spec")
}

fn add(app: &App, key: &str, work_ms: u64) -> u64 {
    let (view, _) = app.submit(key, spec(work_ms)).expect("accepted");
    view["id"].as_u64().expect("id")
}

/// What an accepted `POST .../cancel` does to the job.
fn request_cancel(app: &App, id: u64) {
    app.store().jobs[&id].cancel.send_replace(true);
}

/// Every edge case, in the order the binary runs them.
pub fn regressions() {
    edge_cursor_at_max();
    edge_giving_up_on_shutdown();
    edge_every_shutdown_caller_waits();
    edge_closed_flag_under_lock();
    edge_refused_change_keeps_clock();
    edge_submits_race_shutdown();
    edge_cancel_before_run();
    edge_cancel_wins_over_result();
    edge_cancel_waits_for_work();
    edge_error_shape();
    edge_zero_limit_refused();
    edge_sse_replays_and_ends();
}

/// A cursor at `u64::MAX` is an empty page, not a wrapped cursor that lists everything.
pub fn edge_cursor_at_max() {
    println!("== edge: a cursor at u64::MAX is an empty page");
    block_on(async {
        let app = App::new(1);
        add(&app, "k", 1); // a cursor that wrapped round to 0 would list this job
        let uri = format!("/v1/jobs?after={}", u64::MAX);
        let page = call(&router(app.clone()), "GET", &uri, &[], "").await;
        assert_eq!(page.status, StatusCode::OK);
        assert_eq!(page.json(), json!({"items": [], "next_after": null}));
        assert!(!app.inner.store.is_poisoned());
        app.shutdown().await;
    });
}

/// Dropping a shutdown future, as a timeout would, stops no job.
pub fn edge_giving_up_on_shutdown() {
    println!("== edge: giving up on shutdown stops no job");
    block_on(async {
        let app = App::new(1);
        for n in 0..3 {
            add(&app, &n.to_string(), 1);
        }
        // Poll once, then drop the future, as a timeout would.
        assert!(app.shutdown().now_or_never().is_none());
        let report = app.shutdown().await;
        assert_eq!((report.succeeded, report.unfinished), (3, 0));
    });
}

/// Every caller of shutdown waits, and a retry of a known key still gets its job.
pub fn edge_every_shutdown_caller_waits() {
    println!("== edge: every caller of shutdown waits; retries still get their job");
    block_on(async {
        let app = App::new(1);
        let id = add(&app, "k", 5);
        let mut first = std::pin::pin!(app.shutdown());
        assert!(futures_util::poll!(first.as_mut()).is_pending());
        assert!(app.shutdown().now_or_never().is_none(), "returned early");

        let http = router(app.clone());
        let retry = create(&http, "k", &spec_json("edge.png", 5)).await;
        assert_eq!(retry.status, StatusCode::OK);
        assert_eq!(retry.json()["id"].as_u64(), Some(id));
        let other = create(&http, "k", &spec_json("other.png", 5)).await;
        assert_eq!(other.error_code(), "idempotency_key_reuse");
        let new = create(&http, "new", &spec_json("edge.png", 5)).await;
        assert_eq!(new.error_code(), "shutting_down");

        let (a, b) = tokio::join!(first, app.shutdown());
        assert_eq!((a.unfinished, b.unfinished), (0, 0));
    });
}

/// The closed flag is checked under the same lock as the insert.
pub fn edge_closed_flag_under_lock() {
    println!("== edge: the closed flag is checked under the store lock");
    block_on(async {
        let app = App::new(1);
        app.shutdown().await;
        // The method that inserts, called with the lock held, must refuse by itself.
        let refused = app.store().submit("late", spec(1), || {});
        assert!(matches!(refused, Err(ApiError::ShuttingDown)));
    });
    block_on(async {
        // Through `App::submit`, which a check under one lock and an insert under another would get wrong.
        let app = App::new(1);
        let closer = Arc::new(Mutex::new(None));
        let (in_hook, slot) = (app.clone(), closer.clone());
        let hook = move || {
            // While the submit stands between the check and the insert, another thread polls shutdown once.
            let app = in_hook.clone();
            let (done, wait) = std::sync::mpsc::channel();
            let thread = std::thread::spawn(move || {
                let first_poll = app.shutdown().now_or_never();
                let _ = done.send(());
                first_poll
            });
            // A shutdown that has to wait for the submit cannot finish here, so do not wait for ever.
            let _ = wait.recv_timeout(Duration::from_millis(500));
            *slot.lock().expect("slot") = Some(thread);
        };
        assert!(app.inner.on_admit.set(Box::new(hook)).is_ok());
        let accepted = usize::from(app.submit("k", spec(1)).is_ok());
        let thread = closer.lock().expect("slot").take().expect("hook ran");
        if let Some(report) = thread.join().expect("no panic") {
            assert_eq!(
                report.total, accepted,
                "shutdown returned without an accepted job"
            );
        }
        assert_eq!(app.shutdown().await.total, accepted);
    });
}

/// A refused start and a second finish leave the logical clock alone.
pub fn edge_refused_change_keeps_clock() {
    println!("== edge: a refused change leaves the clock alone");
    block_on(async {
        let app = App::new(1);
        let id = add(&app, "k", 1);
        request_cancel(&app, id);
        let before = app.store().clock;
        assert!(app.mark_running(id).is_none());
        assert_eq!(app.store().clock, before, "a refused start");
        app.shutdown().await;
        let before = app.store().clock;
        app.finish(id, Ok("again".into()), None);
        assert_eq!(app.store().clock, before, "a second finish");
    });
}

/// A stress run: submits race with shutdown on several threads, 50 times. Prints nothing.
pub fn edge_submits_race_shutdown() {
    let threads = tokio::runtime::Runtime::new().expect("runtime");
    for _ in 0..50 {
        let app = App::new(4);
        threads.block_on(async {
            let submits: Vec<_> = (0..20)
                .map(|n| {
                    let app = app.clone();
                    tokio::spawn(async move { app.submit(&n.to_string(), spec(0)).is_ok() })
                })
                .collect();
            tokio::task::yield_now().await;
            let report = app.shutdown().await;
            let mut accepted = 0;
            for submit in submits {
                accepted += usize::from(submit.await.expect("no panic"));
            }
            assert_eq!((report.total, report.unfinished), (accepted, 0));
        });
    }
}

/// A job cancelled before it runs never starts.
pub fn edge_cancel_before_run() {
    println!("== edge: a job cancelled before it runs never starts");
    block_on(async {
        // A free slot and a cancel are both ready when each worker first runs.
        let app = App::new(64);
        for n in 0..64 {
            let id = add(&app, &n.to_string(), 1);
            request_cancel(&app, id);
        }
        assert_eq!(app.shutdown().await.cancelled, 64);
        let store = app.store();
        let mut events = store.jobs.values().flat_map(|j| &j.events);
        assert!(events.all(|e| e.name != "job.started"));
    });
    block_on(async {
        // A cancel that lands between getting a slot and starting.
        let app = App::new(1);
        let id = add(&app, "k", 1);
        request_cancel(&app, id);
        assert!(app.mark_running(id).is_none());
        app.shutdown().await;
    });
}

/// An accepted cancel wins over a result that is already there.
pub fn edge_cancel_wins_over_result() {
    println!("== edge: an accepted cancel wins over a result that is already there");
    block_on(async {
        let app = App::new(1);
        let id = add(&app, "k", 1);
        drop(app.mark_running(id).expect("queued"));
        request_cancel(&app, id);
        app.finish(id, Ok("too-late".into()), None);
        let job = app.store().jobs[&id].view();
        assert_eq!(job["status"], "cancelled");
        assert!(job["output"].is_null());
        app.shutdown().await;
    });
}

/// A cancelled job is reported only after its work is gone.
pub fn edge_cancel_waits_for_work() {
    println!("== edge: cancelled is reported only after the work is gone");
    block_on(async {
        let app = App::new(1);
        let id = add(&app, "k", 10_000);
        while app.store().jobs[&id].status != Status::Running {
            tokio::task::yield_now().await;
        }
        request_cancel(&app, id);
        assert_eq!(app.shutdown().await.cancelled, 1);
        assert!(!app.store().jobs[&id].outlived_by_work);
    });
}

/// Unknown routes and rejected requests use the API's error shape.
pub fn edge_error_shape() {
    println!("== edge: unknown routes and rejected requests use the error shape");
    block_on(async {
        let http = router(App::new(1));
        let huge = "x".repeat(3_000_000); // over axum's default body limit of 2 MB
        for (method, uri, body, status, code) in [
            ("GET", "/nope", "", 404, "no_route"),
            ("DELETE", "/v1/jobs", "", 405, "method_not_allowed"),
            ("GET", "/v1/jobs/%FF", "", 404, "job_not_found"),
            ("POST", "/v1/jobs/%FF/cancel", "", 404, "job_not_found"),
            ("GET", "/v1/jobs/%FF/events", "", 404, "job_not_found"),
            ("POST", "/v1/jobs", huge.as_str(), 413, "bad_body"),
            (
                "POST",
                "/v1/jobs",
                r#"["a.png",1,1,"png",20]"#,
                422,
                "invalid_json",
            ),
        ] {
            let reply = call(&http, method, uri, &[("idempotency-key", "k")], body).await;
            assert_eq!(reply.status.as_u16(), status, "{method} {uri}");
            assert_eq!(reply.error_code(), code, "{method} {uri}");
            assert!(reply.headers.contains_key("x-request-id"));
        }
    });
}

/// A limit of zero is refused, not a queue that never moves.
pub fn edge_zero_limit_refused() {
    println!("== edge: a limit of zero is refused, not a queue that never moves");
    assert!(std::panic::catch_unwind(|| App::new(0)).is_err());
}

/// SSE replays the log and ends; it does not follow a running job.
pub fn edge_sse_replays_and_ends() {
    println!("== edge: SSE replays and ends; it does not follow");
    block_on(async {
        let app = App::new(1);
        let id = add(&app, "k", 10_000);
        let uri = format!("/v1/jobs/{id}/events");
        let replay = call(&router(app.clone()), "GET", &uri, &[], "").await;
        assert!(replay.body.contains("event: job.queued"));
        assert!(!app.store().jobs[&id].status.is_terminal());
        request_cancel(&app, id);
        app.shutdown().await;
    });
}
