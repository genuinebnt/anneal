//! The scenarios the binary walks through: create and replay, request ids, a job's lifecycle, pagination, cancel,
//! SSE replay, a panicking job, the concurrency limit and graceful shutdown. Each step asserts what it shows.

use std::sync::atomic::Ordering::SeqCst;

use axum::http::StatusCode;

use crate::app::App;
use crate::client::{call, create, spec_json, wait_all_terminal, wait_status};
use crate::domain::ShutdownReport;
use crate::http::router;

/// Runs the scenarios on a multi-threaded runtime, as the binary does.
pub fn run_scenarios() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime.block_on(scenarios());
}

async fn scenarios() {
    // Logs go to stderr so the stdout transcript stays readable; try_init because a host may have set one already.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_writer(std::io::stderr)
        .try_init();
    // Deliberate panics are part of the demo; report them through tracing instead of the default noisy hook.
    // Only the deliberate ones: any other panic, such as a failed assert, keeps the default report.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let text = info.payload().downcast_ref::<String>();
        if text.is_some_and(|t| t.starts_with("decoder crashed")) {
            tracing::warn!("panic caught by worker isolation: {info}")
        } else {
            default_hook(info)
        }
    }));

    let state = App::new(3);
    let app = router(state.clone());

    println!("== create, idempotent replay, errors");
    let first = create(&app, "key-1", &spec_json("cat.png", 30)).await;
    assert_eq!(first.status, StatusCode::CREATED);
    let id1 = first.json()["id"].as_u64().unwrap();
    assert_eq!(
        first.headers["location"],
        format!("/v1/jobs/{id1}").as_str()
    );
    let replay = create(&app, "key-1", &spec_json("cat.png", 30)).await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.headers["idempotent-replayed"], "true");
    assert_eq!(replay.json()["id"].as_u64(), Some(id1));
    assert_eq!(
        state.store().jobs.len(),
        1,
        "a retry must not create a second job"
    );
    let reuse = create(&app, "key-1", &spec_json("dog.png", 30)).await;
    assert_eq!(
        (reuse.status, reuse.error_code().as_str()),
        (StatusCode::CONFLICT, "idempotency_key_reuse")
    );
    let nokey = call(&app, "POST", "/v1/jobs", &[], &spec_json("cat.png", 30)).await;
    assert_eq!(
        (nokey.status, nokey.error_code().as_str()),
        (StatusCode::BAD_REQUEST, "missing_idempotency_key")
    );
    let bad = create(
        &app,
        "key-bad",
        r#"{"source":"","width":0,"height":9000,"format":"gif"}"#,
    )
    .await;
    assert_eq!(
        (bad.status, bad.error_code().as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "validation_failed")
    );
    assert_eq!(
        bad.json()["error"]["details"].as_array().unwrap().len(),
        4,
        "all problems reported at once"
    );
    let junk = create(&app, "key-junk", "{not json").await;
    assert_eq!(
        (junk.status, junk.error_code().as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, "invalid_json")
    );
    assert_eq!(
        state.store().jobs.len(),
        1,
        "invalid requests must not leave jobs behind"
    );

    println!("== request ids");
    let echoed = call(
        &app,
        "GET",
        "/v1/jobs/999",
        &[("x-request-id", "trace-abc")],
        "",
    )
    .await;
    assert_eq!(echoed.headers["x-request-id"], "trace-abc");
    assert_eq!(echoed.error_code(), "job_not_found");
    assert!(!echoed.headers["x-request-id"].is_empty(), "echoed");
    let generated = call(&app, "GET", "/v1/jobs/not-a-number", &[], "").await;
    assert!(
        generated.headers["x-request-id"]
            .to_str()
            .unwrap()
            .starts_with("req-")
    );

    println!("== get a job through its lifecycle");
    let done = wait_status(&app, id1, "succeeded").await;
    assert_eq!(done["output"], "cat.png_640x480.webp");
    assert!(
        done["created_at"].as_u64() < done["updated_at"].as_u64(),
        "logical clock moves forward"
    );
    let got = call(&app, "GET", &format!("/v1/jobs/{id1}"), &[], "").await;
    assert_eq!(got.json()["status"], "succeeded");

    println!("== pagination across pages (stable order)");
    for n in 0..6 {
        let r = create(
            &app,
            &format!("page-{n}"),
            &spec_json(&format!("img{n}.png"), 5),
        )
        .await;
        assert_eq!(r.status, StatusCode::CREATED);
    }
    let (mut seen, mut after, mut pages) = (vec![], 0u64, 0);
    loop {
        let uri = format!("/v1/jobs?limit=3&after={after}");
        let page = call(&app, "GET", &uri, &[], "").await.json();
        pages += 1;
        seen.extend(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|j| j["id"].as_u64().unwrap()),
        );
        match page["next_after"].as_u64() {
            Some(next) => after = next,
            None => break,
        }
    }
    assert_eq!((pages, seen.len()), (3, 7), "7 jobs, 3 per page");
    assert!(
        seen.windows(2).all(|w| w[0] < w[1]),
        "ids strictly increasing, no duplicates, no gaps"
    );
    let badq = call(&app, "GET", "/v1/jobs?limit=abc", &[], "").await;
    assert_eq!(badq.error_code(), "bad_query");
    wait_all_terminal(&state).await;

    println!("== cancel a running job, then cancel a finished one");
    let long = create(&app, "long", &spec_json("huge.png", 5_000))
        .await
        .json()["id"]
        .as_u64()
        .unwrap();
    wait_status(&app, long, "running").await;
    let cancel = call(&app, "POST", &format!("/v1/jobs/{long}/cancel"), &[], "").await;
    assert_eq!(cancel.status, StatusCode::ACCEPTED);
    wait_status(&app, long, "cancelled").await;
    let again = call(&app, "POST", &format!("/v1/jobs/{long}/cancel"), &[], "").await;
    assert_eq!(
        (again.status, again.error_code().as_str()),
        (StatusCode::CONFLICT, "not_cancellable")
    );
    let finished = call(&app, "POST", &format!("/v1/jobs/{id1}/cancel"), &[], "").await;
    assert_eq!(
        (finished.status, finished.error_code().as_str()),
        (StatusCode::CONFLICT, "not_cancellable")
    );
    assert_eq!(
        state.inner.in_flight.load(SeqCst),
        0,
        "cancelled job released its slot"
    );

    println!("== SSE replay with and without Last-Event-ID");
    let full = call(&app, "GET", &format!("/v1/jobs/{id1}/events"), &[], "").await;
    assert_eq!(full.headers["content-type"], "text/event-stream");
    for needle in [
        "id: 1",
        "event: job.queued",
        "id: 2",
        "event: job.started",
        "id: 3",
        "event: job.succeeded",
    ] {
        assert!(full.body.contains(needle), "missing {needle}");
    }
    let resumed = call(
        &app,
        "GET",
        &format!("/v1/jobs/{id1}/events"),
        &[("last-event-id", "2")],
        "",
    )
    .await;
    assert!(!resumed.body.contains("id: 1") && !resumed.body.contains("id: 2"));
    assert!(resumed.body.contains("id: 3") && resumed.body.contains("job.succeeded"));
    let cancelled_log = call(&app, "GET", &format!("/v1/jobs/{long}/events"), &[], "").await;
    assert!(cancelled_log.body.contains("event: job.cancelled"));
    assert_eq!(
        call(&app, "GET", "/v1/jobs/4242/events", &[], "")
            .await
            .error_code(),
        "job_not_found"
    );

    println!("== a panicking job fails; the others still succeed");
    let ids: Vec<u64> = {
        let mut v = vec![];
        for (k, src) in [
            ("p-a", "ok-a.png"),
            ("p-b", "panic-me.png"),
            ("p-c", "ok-c.png"),
            ("p-d", "bad.corrupt"),
        ] {
            v.push(
                create(&app, k, &spec_json(src, 10)).await.json()["id"]
                    .as_u64()
                    .unwrap(),
            );
        }
        v
    };
    let outcomes = [
        wait_status(&app, ids[0], "succeeded").await,
        wait_status(&app, ids[1], "failed").await,
        wait_status(&app, ids[2], "succeeded").await,
        wait_status(&app, ids[3], "failed").await,
    ];
    assert!(
        outcomes[1]["error"]
            .as_str()
            .unwrap()
            .contains("decoder crashed on panic-me.png")
    );
    assert!(
        outcomes[3]["error"]
            .as_str()
            .unwrap()
            .contains("not a valid image")
    );
    let after_panic = create(&app, "after-panic", &spec_json("fine.png", 5))
        .await
        .json()["id"]
        .as_u64()
        .unwrap();
    wait_status(&app, after_panic, "succeeded").await; // the service (and its permits) survived

    println!("== concurrency never exceeds the limit (limit = 2, 8 jobs)");
    let limited = App::new(2);
    let limited_router = router(limited.clone());
    for n in 0..8 {
        create(
            &limited_router,
            &format!("c-{n}"),
            &spec_json("burst.png", 60),
        )
        .await;
    }
    wait_all_terminal(&limited).await;
    let peak = limited.inner.max_in_flight.load(SeqCst);
    println!("  peak in flight: {peak}");
    assert!(
        (1..=2).contains(&peak),
        "peak {peak} exceeded the limit of 2"
    );
    assert_eq!(
        limited.inner.permits.available_permits(),
        2,
        "all permits returned"
    );

    println!("== graceful shutdown drains running jobs");
    let draining = App::new(2);
    let draining_router = router(draining.clone());
    for n in 0..4 {
        create(
            &draining_router,
            &format!("d-{n}"),
            &spec_json("last.png", 80),
        )
        .await;
    }
    let report = draining.shutdown().await; // returns only after queued + running jobs finished
    println!("  report: {report:?}");
    assert_eq!(
        report,
        ShutdownReport {
            total: 4,
            succeeded: 4,
            failed: 0,
            cancelled: 0,
            unfinished: 0
        }
    );
    let late = create(&draining_router, "late", &spec_json("late.png", 5)).await;
    assert_eq!(
        (late.status, late.error_code().as_str()),
        (StatusCode::SERVICE_UNAVAILABLE, "shutting_down")
    );
    let read_after = call(&draining_router, "GET", "/v1/jobs", &[], "").await;
    assert_eq!(
        read_after.status,
        StatusCode::OK,
        "reads still work while draining"
    );

    let main_report = state.shutdown().await;
    assert_eq!(main_report.unfinished, 0);
    println!("  main app: {main_report:?}");
}
