//! The Security section's API on the real content: the overview, a step and a lesson, progress that is never lost, the readiness
//! checks, the backup, and live compiling against a stand-in for Compiler Explorer. Each test gets its own database.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use anneal_api::auth::AuthConfig;
use anneal_api::lsp::LspConfig;
use anneal_api::{AppState, app};
use anneal_content::Catalog;
use anneal_runner::{Runner, RunnerConfig, Sandbox};
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

fn security_app(db: PgPool) -> Router {
    static CATALOG: OnceLock<Arc<Catalog>> = OnceLock::new();
    let catalog = CATALOG.get_or_init(|| Arc::new(Catalog::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content")).expect("content").catalog));
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("anneal-security");
    app(
        AppState {
            catalog: catalog.clone(),
            runner: Arc::new(Runner::new(RunnerConfig::new(Sandbox::Host, &work))),
            db,
            lsp: LspConfig::new("rust-analyzer", &work),
            auth: AuthConfig::disabled(),
            courses: Arc::new(vec![]),
            meaning: anneal_api::meaning::Meaning::off(),
            ai: None,
        },
        None,
    )
}

async fn call(app: &Router, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder().method(method).uri(path).header("content-type", "application/json");
    let req = req.body(body.map_or_else(Body::empty, |b| Body::from(b.to_string()))).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn get(app: &Router, path: &str) -> Value {
    let (status, body) = call(app, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

async fn put(app: &Router, path: &str, body: Value) -> Value {
    let (status, out) = call(app, Method::PUT, path, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{path}: {out}");
    out
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn the_overview_lists_everything_and_hides_nothing_it_should_not(db: PgPool) {
    let app = security_app(db);
    let o = get(&app, "/api/security").await;
    let groups = o["groups"].as_array().unwrap();
    assert_eq!(groups.iter().filter(|g| g["kind"] == "level").count(), 8);
    assert!(groups.iter().map(|g| g["steps"].as_array().unwrap().len()).sum::<usize>() > 1_000);
    assert!(groups[0]["steps"][0].get("hint").is_none(), "hints and tasks come with the step's own page");
    assert!(o["roles"].as_array().unwrap().iter().all(|r| !r["stages"][0]["items"].as_array().unwrap().is_empty()));
    assert_eq!(o["progress"], json!({ "solved": {}, "notes": {}, "read": [], "passed": [] }));

    let s = get(&app, "/api/security/steps/hello").await;
    assert_eq!((s["group"].as_str(), s["state"]["solved_at"].is_null()), (Some("L1"), true));
    assert!(!s["step"]["tasks"].as_array().unwrap().is_empty());
    assert!(get(&app, "/api/security/lessons/asm").await["html"].as_str().unwrap().contains("<pre>"));
    for path in ["/api/security/steps/nope", "/api/security/lessons/nope"] {
        assert_eq!(call(&app, Method::GET, path, None).await.0, StatusCode::NOT_FOUND);
    }
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn progress_changes_only_what_was_sent_and_keeps_its_history(db: PgPool) {
    let app = security_app(db.clone());
    let path = "/api/security/steps/hello";
    put(&app, path, json!({ "note": "check() at 0x1139" })).await;
    let solved = put(&app, path, json!({ "solved": true, "task": { "at": 1, "done": true } })).await;
    assert_eq!(solved["note"], "check() at 0x1139", "solving leaves the note alone");
    let again = put(&app, path, json!({ "solved": true })).await;
    assert_eq!(again["solved_at"], solved["solved_at"], "the first solve keeps its date");
    put(&app, "/api/security/steps/t-gdb", json!({ "note": " \n" })).await;
    assert_eq!(get(&app, "/api/security").await["progress"]["notes"], json!({ "hello": "check() at 0x1139" }), "the lists can find a note, and an empty one is none");
    assert!(get(&app, "/api/security").await["progress"]["solved"]["hello"].is_string());

    let un = put(&app, path, json!({ "solved": false })).await;
    assert_eq!((un["solved_at"].is_null(), &un["tasks"], &un["note"]), (true, &solved["tasks"], &json!("check() at 0x1139")));
    assert_eq!(un["tasks"][1], true);
    let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM security_events WHERE item = 'hello' ORDER BY id").fetch_all(&db).await.unwrap();
    assert_eq!(kinds, ["solved", "unsolved"], "one event per change");

    for bad in [json!({ "task": { "at": 50, "done": true } }), json!({ "note": "x".repeat(20_001) })] {
        assert_eq!(call(&app, Method::PUT, path, Some(bad)).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(call(&app, Method::PUT, "/api/security/steps/nope", Some(json!({ "solved": true }))).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn a_page_left_open_overwrites_nothing(db: PgPool) {
    let app = security_app(db);
    let path = "/api/security/steps/t-gdb";
    put(&app, path, json!({ "note": "A1" })).await;
    put(&app, path, json!({ "note": "A1 and more from the phone", "note_from": "A1" })).await;
    let (status, out) = call(&app, Method::PUT, path, Some(json!({ "note": "A1 desk", "note_from": "A1" }))).await;
    assert_eq!((status, out["error"].as_str()), (StatusCode::CONFLICT, Some("changed")));
    assert_eq!(get(&app, path).await["state"]["note"], "A1 and more from the phone");
    // the same text again is no conflict: the answer to the first save may have been lost
    put(&app, path, json!({ "note": "A1 and more from the phone", "note_from": "A1" })).await;

    put(&app, path, json!({ "task": { "at": 0, "done": true } })).await;
    let s = put(&app, path, json!({ "task": { "at": 1, "done": true } })).await;
    assert_eq!((&s["tasks"][0], &s["tasks"][1]), (&json!(true), &json!(true)), "each tick changes one task");
    put(&app, path, json!({ "solved": true })).await;
    assert!(get(&app, "/api/security/progress").await["solved"]["t-gdb"].is_string());
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn the_count_follows_what_is_solved(db: PgPool) {
    let app = security_app(db);
    let before = get(&app, "/api/security/count").await;
    assert_eq!(before["done"], 0);
    assert!(before["total"].as_u64().unwrap() > 1_000);
    put(&app, "/api/security/steps/hello", json!({ "solved": true })).await;
    assert_eq!(get(&app, "/api/security/count").await, json!({ "done": 1, "total": before["total"] }));
    put(&app, "/api/security/steps/hello", json!({ "solved": false })).await;
    assert_eq!(get(&app, "/api/security/count").await, before);
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn lessons_and_checks_can_be_taken_back(db: PgPool) {
    let app = security_app(db.clone());
    for on in [true, true, false, true] {
        put(&app, "/api/security/lessons/asm", json!({ "read": on })).await;
        put(&app, "/api/security/checks/3", json!({ "passed": on })).await;
    }
    let p = get(&app, "/api/security").await["progress"].clone();
    assert_eq!((&p["read"], &p["passed"]), (&json!(["asm"]), &json!([3])));
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM security_events").fetch_one(&db).await.unwrap();
    assert_eq!(n, 6, "a repeat is not an event");
    assert_eq!(call(&app, Method::PUT, "/api/security/checks/2", Some(json!({ "passed": true }))).await.0, StatusCode::NOT_FOUND, "no check stands before level 2");
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn a_backup_brings_the_progress_back(db: PgPool) {
    let app = security_app(db.clone());
    put(&app, "/api/security/steps/hello", json!({ "solved": true, "note": "kept" })).await;
    put(&app, "/api/security/lessons/asm", json!({ "read": true })).await;
    put(&app, "/api/security/checks/3", json!({ "passed": true })).await;
    let file = get(&app, "/api/export").await;
    for t in ["security_steps", "security_lessons", "security_checks", "security_events"] {
        assert!(!file["tables"][t].as_array().unwrap().is_empty(), "{t} is in the backup");
        sqlx::query(&format!("DELETE FROM {t}")).execute(&db).await.unwrap();
    }
    let (status, out) = call(&app, Method::POST, "/api/import", Some(file)).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(get(&app, "/api/security/steps/hello").await["state"]["note"], "kept");
    put(&app, "/api/security/steps/hello", json!({ "solved": false })).await; // the next event must not collide with imported ids
}

/// One test, because the address is a process-wide setting.
#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn live_compiling_asks_only_for_what_the_bench_offers(db: PgPool) {
    let seen: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
    let log = seen.clone();
    let site = Router::new().route(
        "/api/compiler/{id}/compile",
        axum::routing::post(move |axum::extract::Path(id): axum::extract::Path<String>, Json(b): Json<Value>| {
            log.lock().unwrap().push((id, b));
            async { Json(json!({ "code": 0, "asm": [{ "text": "f:", "source": null }, { "text": "        ret", "source": { "file": null, "line": 1 } }], "stderr": [] })) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, site).await.unwrap() });
    // SAFETY: no other test in this file reads this variable while it changes; the bench route reads it per request.
    unsafe { std::env::set_var("ANNEAL_COMPILER_EXPLORER", format!("http://{addr}")) };
    let app = security_app(db);

    let bench = get(&app, "/api/security/bench").await;
    assert_eq!(bench["live"], true);
    let id = bench["compilers"][0]["id"].as_str().unwrap().to_owned();
    let (status, out) = call(&app, Method::POST, "/api/security/compile", Some(json!({ "compiler": id, "flags": "-O2", "source": "int f(void) { return 1; }" }))).await;
    assert_eq!((status, out), (StatusCode::OK, json!({ "ok": true, "lines": ["f:", "        ret"], "from": [0, 1], "messages": "" })));
    for bad in [json!({ "compiler": "../../etc", "flags": "", "source": "int x;" }), json!({ "compiler": id, "flags": "", "source": " " }), json!({ "compiler": id, "flags": "x".repeat(400), "source": "int x;" })] {
        assert_eq!(call(&app, Method::POST, "/api/security/compile", Some(bad)).await.0, StatusCode::BAD_REQUEST);
    }
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "a refused build is never sent");
        assert_eq!((seen[0].0.as_str(), seen[0].1["options"]["userArguments"].as_str()), (id.as_str(), Some("-O2")));
    }
    unsafe { std::env::set_var("ANNEAL_COMPILER_EXPLORER", "http://127.0.0.1:1") };
    let (status, out) = call(&app, Method::POST, "/api/security/compile", Some(json!({ "compiler": id, "flags": "", "source": "int x;" }))).await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert!(out["message"].as_str().unwrap().contains("did not answer"), "{out}");
    unsafe { std::env::set_var("ANNEAL_COMPILER_EXPLORER", "off") };
    assert_eq!(get(&app, "/api/security/bench").await["live"], false);
}
