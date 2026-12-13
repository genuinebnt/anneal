//! The Vim tutor's API: published tracks only, lessons that open one another, rep and run results, per-key averages and reviews,
//! practice, stats, settings and the backup. Content: `crates/content/fixtures/runnable/vim`. Each test gets its own database.

use std::path::Path;
use std::sync::Arc;

use anneal_api::auth::AuthConfig;
use anneal_api::lsp::LspConfig;
use anneal_api::{AppState, app};
use anneal_content::Catalog;
use anneal_content::course::Course;
use anneal_runner::{Runner, RunnerConfig, Sandbox};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

fn vim_app(db: PgPool) -> Router {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/fixtures/runnable");
    let loaded = Catalog::load(&fixtures).expect("content");
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    let bustub = Course::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../courses/bustub")).expect("the BusTub course");
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join("anneal-vim");
    app(
        AppState {
            catalog: Arc::new(loaded.catalog),
            runner: Arc::new(Runner::new(RunnerConfig::new(Sandbox::Host, &work))),
            db,
            lsp: LspConfig::new("rust-analyzer", &work),
            auth: AuthConfig::disabled(),
            courses: Arc::new(vec![bustub]),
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

async fn post(app: &Router, path: &str, body: Value) -> Value {
    let (status, out) = call(app, Method::POST, path, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{path}: {out}");
    out
}

fn lesson<'a>(overview: &'a Value, id: &str) -> &'a Value {
    overview["tracks"].as_array().unwrap().iter().flat_map(|t| t["sections"].as_array().unwrap()).flat_map(|s| s["lessons"].as_array().unwrap()).find(|l| l["id"] == id).unwrap_or_else(|| panic!("no lesson {id}"))
}

fn rep(rep_id: &str, run: Option<&str>, keys: i64, ms: i64) -> Value {
    // par, the ghost and stars are the server's to work out: what the browser claims for them is ignored
    json!({ "rep_id": rep_id, "run_key": run, "source": "lesson", "done": true, "keys": keys, "par": 999, "effort": keys * 10, "par_effort": 1, "ms": ms, "first_key_ms": 400, "ghost_ms": 1, "stars": 5, "typed": ["w"] })
}

/// Plays every rep of `basics/1` and finishes the run.
async fn pass_words(app: &Router, run: &str) -> Value {
    post(app, "/api/vim/reps", rep("basics/1#1", Some(run), 1, 1500)).await;
    post(app, "/api/vim/reps", rep("basics/1#2", Some(run), 2, 1800)).await;
    // what the browser says about the run is ignored too
    post(app, "/api/vim/runs", json!({ "run_key": run, "lesson_id": "basics/1", "completed": false, "stars": 1 })).await
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn only_published_tracks_are_served_and_one_lesson_opens_the_next(db: PgPool) {
    let app = vim_app(db);
    let o = get(&app, "/api/vim").await;
    let ids: Vec<&str> = o["tracks"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["basics", "jungle"], "the unpublished track is not listed");
    let (status, _) = call(&app, Method::GET, "/api/vim/lessons/draft/1", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "nor served");

    assert_eq!(lesson(&o, "basics/1")["state"], "open");
    assert_eq!(lesson(&o, "basics/2")["state"], "open", "a section test is open with its section");
    assert_eq!(lesson(&o, "basics/3")["state"], "locked");
    assert_eq!(lesson(&o, "jungle/1")["state"], "locked");
    assert_eq!(lesson(&o, "basics/3")["browser_reps"], 2, "the unchecked rep is not a browser rep; the one with windows is");

    let l = get(&app, "/api/vim/lessons/basics/3").await;
    assert_eq!(l["lesson"]["reps"][0]["expect"], "x b\n");
    assert_eq!(l["lesson"]["reps"][0]["keys"], json!(["cw", "<Esc>"]));
    assert_eq!(l["lesson"]["reps"][1]["verify"], false, "a rep with no check is for your own Neovim");
    // a rep set up on windows runs in the browser's Neovim, which gets its set-up and its checks
    let w = &l["lesson"]["reps"][2];
    assert_eq!((w["verify"].clone(), w["screen"].clone(), w["wide"].clone()), (json!(true), json!(false), json!(false)));
    assert_eq!(w["fixtures"], json!({ "file": "scratch.txt", "windows": ["vsplit"] }));
    assert_eq!(w["checks"], json!({ "layout": ["col", [["row", ["leaf", "leaf"]], "leaf"]] }));
    assert_eq!(l["section"]["title"], "Edits");

    let run = pass_words(&app, "run-1").await;
    // 3 keys at par, 3.3 s against the ghost's 1.8 s and a goal of 10 s: four stars
    assert_eq!((run["completed"].clone(), run["stars"].clone(), run["par"].clone(), run["ghost_ms"].clone()), (json!(true), json!(4), json!(3), json!(1800)));
    let o = get(&app, "/api/vim").await;
    assert_eq!(lesson(&o, "basics/1")["state"], "done");
    assert_eq!(lesson(&o, "basics/1")["best"]["stars"], 4);
    assert_eq!(lesson(&o, "basics/1")["best"]["keys"], 3);
    assert_eq!(lesson(&o, "jungle/1")["state"], "open", "the level opens with the lesson it names");
    assert_eq!(lesson(&o, "basics/3")["state"], "locked", "the test still stands between the sections");

    // the same run sent twice is stored once
    post(&app, "/api/vim/runs", json!({ "run_key": "run-1", "lesson_id": "basics/1" })).await;
    let o = get(&app, "/api/vim").await;
    assert_eq!(lesson(&o, "basics/1")["best"]["runs"], 1);
    assert_eq!(lesson(&o, "basics/1")["best"]["stars"], 4);
    // what can be earned: one lesson's five stars per lesson with a rep that scores (basics/3's Neovim rep does not count)
    assert_eq!(o["tracks"][0]["stars_max"], 15);
    assert_eq!(o["tracks"][1]["stars_max"], 5, "a level without stars adds nothing");
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn a_key_missed_at_par_is_due_tomorrow_and_its_average_moves_by_a_tenth(db: PgPool) {
    let app = vim_app(db.clone());
    post(&app, "/api/vim/reps", rep("basics/1#2", None, 4, 2000)).await;
    post(&app, "/api/vim/reps", rep("basics/1#2", None, 2, 1000)).await;
    let (ema, samples, misses): (f32, i32, i32) = sqlx::query_as("SELECT ema_ms, samples, misses FROM vim_key_stats WHERE key = 'w'").fetch_one(&db).await.unwrap();
    assert_eq!((ema.round(), samples, misses), (1900.0, 2, 1), "2000, then 0.9 * 2000 + 0.1 * 1000");
    let (stage, due): (i16, Option<chrono::NaiveDate>) = sqlx::query_as("SELECT stage, due FROM vim_key_reviews WHERE key = 'w'").fetch_one(&db).await.unwrap();
    assert_eq!(stage, 0);
    assert_eq!(due, Some(chrono::Local::now().date_naive() + chrono::Duration::days(1)), "at par the same day does not move it");

    // a rep that is not a rep is refused; bad numbers too
    let (status, _) = call(&app, Method::POST, "/api/vim/reps", Some(rep("basics/1#9", None, 1, 1000))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::POST, "/api/vim/reps", Some(rep("basics/1#1", None, -1, 1000))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let stats = get(&app, "/api/vim/stats").await;
    assert_eq!(stats["streak"]["current"], 1);
    assert_eq!(stats["totals"]["reps"], 2);
    assert_eq!(stats["totals"]["at_par"], 1);
    assert_eq!(stats["days"][0]["rpm"], 40.0, "two reps in three seconds");
    assert!(stats["keys"].as_array().unwrap().iter().any(|k| k["key"] == "w" && k["stage"] == 0));

    let backup = get(&app, "/api/export").await;
    assert_eq!(backup["tables"]["vim_rep_results"].as_array().unwrap().len(), 2, "the results are in the backup");
    assert_eq!(backup["tables"]["vim_key_reviews"].as_array().unwrap().len(), 1);
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn practice_draws_from_passed_lessons_and_open_levels(db: PgPool) {
    let app = vim_app(db);
    let p = get(&app, "/api/vim/practice").await;
    assert_eq!(p["reps"].as_array().unwrap().len(), 0, "nothing is passed yet");
    // the fixtures have no counts lesson, so the repeat limit stays off
    assert_eq!(p["counts_learned"], false);
    pass_words(&app, "run-2").await;
    let p = get(&app, "/api/vim/practice").await;
    let ids: Vec<&str> = p["reps"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["basics/1#1", "basics/1#2", "jungle/1#1", "jungle/2#1"]);
    assert_eq!(p["reps"][3]["stars"], false, "a rep of a lesson without stars gives none");
    assert_eq!(p["reps"][2]["lesson"]["ghost_per_key"], 0.15);
    assert_eq!(p["reps"][2]["drill"], "w");
    assert_eq!(p["reps"][2]["source"], "src/lib.rs:3");
    assert_eq!(p["reps"][2]["shares"], json!([["w", 1.0]]));
    assert!(p["keys"].as_array().unwrap().iter().any(|k| k["key"] == "w" && k["samples"] == 2));
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn drill_settings_have_defaults_and_the_editor_gains_line_spacing(db: PgPool) {
    let app = vim_app(db);
    let s = get(&app, "/api/settings").await;
    assert_eq!(s["vim"]["keyboard"], "learning");
    assert_eq!(s["vim"]["relative_numbers"], true);
    assert_eq!(s["editor"]["line_height"], 1.55);
    assert_eq!((&s["vim"]["limit_repeats"], &s["vim"]["slow_hints"]), (&json!(true), &json!(true)));

    // drill settings saved before the repeat limit and the hints existed keep what was saved and get both on
    let mut old = s["vim"].clone();
    old.as_object_mut().unwrap().retain(|k, _| k != "limit_repeats" && k != "slow_hints");
    old["habits_practice"] = json!("coach");
    let (status, saved) = call(&app, Method::PUT, "/api/settings/vim", Some(old)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!((&saved["habits_practice"], &saved["limit_repeats"], &saved["slow_hints"]), (&json!("coach"), &json!(true), &json!(true)));

    let mut v = s["vim"].clone();
    v["sound"] = json!("loud");
    v["drill_size"] = json!(22);
    let (status, _) = call(&app, Method::PUT, "/api/settings/vim", Some(v.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(get(&app, "/api/settings").await["vim"]["sound"], "loud");
    v["sound"] = json!("very loud");
    let (status, _) = call(&app, Method::PUT, "/api/settings/vim", Some(v)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // editor settings saved before line spacing existed still load, at the old spacing
    let old = json!({ "font_size": 14, "font_family": "Fira Code", "vim": true });
    let (status, saved) = call(&app, Method::PUT, "/api/settings/editor", Some(old)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["line_height"], 1.55);
    let mut e = saved.clone();
    e["line_height"] = json!(1.8);
    let (status, _) = call(&app, Method::PUT, "/api/settings/editor", Some(e.clone())).await;
    assert_eq!(status, StatusCode::OK);
    e["line_height"] = json!(4.0);
    let (status, _) = call(&app, Method::PUT, "/api/settings/editor", Some(e)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn every_response_is_cross_origin_isolated_for_the_drills_neovim(db: PgPool) {
    let app = vim_app(db);
    for path in ["/api/vim", "/api/settings", "/api/no-such-thing"] {
        let res = app.clone().oneshot(Request::builder().uri(path).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(res.headers()["cross-origin-opener-policy"], "same-origin", "{path}");
        assert_eq!(res.headers()["cross-origin-embedder-policy"], "credentialless", "{path}");
    }
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn the_server_works_out_par_stars_and_the_run_and_refuses_what_it_cannot_trust(db: PgPool) {
    let app = vim_app(db.clone());
    // a Neovim-only rep, a rep typed impossibly fast, and a locked lesson are refused
    let (status, _) = call(&app, Method::POST, "/api/vim/reps", Some(rep("basics/3#2", None, 2, 2000))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a rep for your own Neovim is not recorded from the browser");
    let (status, _) = call(&app, Method::POST, "/api/vim/reps", Some(rep("basics/1#2", None, 2, 10))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "two keys in 10 ms");
    let (status, _) = call(&app, Method::POST, "/api/vim/reps", Some(rep("basics/3#1", Some("r"), 3, 2000))).await;
    assert_eq!(status, StatusCode::LOCKED, "basics/3 opens after the section test");
    let (status, _) = call(&app, Method::POST, "/api/vim/runs", Some(json!({ "run_key": "x", "lesson_id": "basics/3" }))).await;
    assert_eq!(status, StatusCode::LOCKED, "a locked lesson's run does not count");
    let l = get(&app, "/api/vim/lessons/basics/3").await;
    assert_eq!((l["state"].clone(), l["why"].clone()), (json!("locked"), json!("after lesson 2")));
    // infinite practice may not use a lesson that is only open, not passed
    let mut practice = rep("basics/1#1", None, 1, 1000);
    practice["source"] = json!("practice");
    let (status, _) = call(&app, Method::POST, "/api/vim/reps", Some(practice.clone())).await;
    assert_eq!(status, StatusCode::LOCKED);

    // par and stars come from the content, whatever the browser says
    let r = post(&app, "/api/vim/reps", rep("basics/1#2", Some("run-a"), 2, 1800)).await;
    assert_eq!((r["par"].clone(), r["ghost_ms"].clone(), r["stars"].clone()), (json!(2), json!(1000), json!(4)));
    let stored: (i32, i32, Option<i16>) = sqlx::query_as("SELECT par, ghost_ms, stars FROM vim_rep_results WHERE id = $1").bind(r["id"].as_i64().unwrap()).fetch_one(&db).await.unwrap();
    assert_eq!(stored, (2, 1000, Some(4)));
    // a run missing a rep is not complete, whatever it claims, and gives no star
    let run = post(&app, "/api/vim/runs", json!({ "run_key": "run-a", "lesson_id": "basics/1", "completed": true, "stars": 5 })).await;
    assert_eq!((run["completed"].clone(), run["stars"].clone()), (json!(false), json!(0)));
    assert_eq!(get(&app, "/api/vim").await["tracks"][0]["sections"][0]["lessons"][0]["state"], "open");

    // a lesson without stars: its reps and runs store none
    pass_words(&app, "run-b").await;
    post(&app, "/api/vim/reps", practice).await;
    let r = post(&app, "/api/vim/reps", rep("jungle/2#1", Some("run-c"), 1, 900)).await;
    assert_eq!(r["stars"], Value::Null);
    let run = post(&app, "/api/vim/runs", json!({ "run_key": "run-c", "lesson_id": "jungle/2" })).await;
    assert_eq!((run["completed"].clone(), run["stars"].clone()), (json!(true), Value::Null));
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn every_key_passed_comes_back_for_review(db: PgPool) {
    let app = vim_app(db.clone());
    post(&app, "/api/vim/reps", rep("basics/1#1", None, 1, 1500)).await;
    let (stage, due): (i16, Option<chrono::NaiveDate>) = sqlx::query_as("SELECT stage, due FROM vim_key_reviews WHERE key = 'w'").fetch_one(&db).await.unwrap();
    assert_eq!((stage, due), (0, Some(chrono::Local::now().date_naive() + chrono::Duration::days(1))), "a key passed at par comes back tomorrow");
    let due_now = get(&app, "/api/vim/practice").await["due"].as_array().unwrap().len();
    assert_eq!(due_now, 0, "not due today");
}

#[sqlx::test(migrator = "anneal_api::MIGRATOR")]
async fn a_speed_test_draws_reps_never_played_and_is_worked_out_from_its_reps(db: PgPool) {
    let app = vim_app(db);
    let s = get(&app, "/api/vim/speed").await;
    assert_eq!((s["tests"].clone(), s["available"].clone(), s["reps"].clone()), (json!([]), json!(0), json!([])), "nothing is passed yet");

    pass_words(&app, "run-1").await;
    let s = get(&app, "/api/vim/speed").await;
    let mut ids: Vec<&str> = s["reps"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    assert_eq!((s["available"].clone(), ids), (json!(2), vec!["jungle/1#1", "jungle/2#1"]), "the open levels' reps; basics/1's have been played");

    let (status, _) = call(&app, Method::POST, "/api/vim/speed", Some(json!({ "run_key": "t1", "minutes": 3 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no reps under this key");
    let mut done = rep("jungle/1#1", Some("t1"), 3, 2000);
    done["source"] = json!("practice");
    post(&app, "/api/vim/reps", done.clone()).await;
    // a rep sent twice (a save tried again) is still one edit
    post(&app, "/api/vim/reps", done).await;
    let mut skipped = rep("jungle/2#1", Some("t1"), 0, 500);
    skipped["source"] = json!("practice");
    skipped["done"] = json!(false);
    skipped["skipped"] = json!(true);
    post(&app, "/api/vim/reps", skipped).await;
    let (status, _) = call(&app, Method::POST, "/api/vim/speed", Some(json!({ "run_key": "t1", "minutes": 2 }))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "tests are 1, 3 or 5 minutes");

    let t = post(&app, "/api/vim/speed", json!({ "run_key": "t1", "minutes": 3 })).await;
    let got = |t: &Value| ["minutes", "edits", "at_par", "skipped", "keys_over", "pause_ms"].map(|k| t[k].as_i64().unwrap());
    assert_eq!(got(&t), [3, 1, 0, 1, 1, 400]);
    let again = post(&app, "/api/vim/speed", json!({ "run_key": "t1", "minutes": 5 })).await;
    assert_eq!(got(&again), got(&t), "a test is recorded once");

    let s = get(&app, "/api/vim/speed").await;
    assert_eq!((s["tests"].as_array().unwrap().len(), s["available"].clone()), (1, json!(0)));
    assert_eq!(get(&app, "/api/vim").await["speed"], json!({ "minutes": 3, "edits": 1 }));
    assert_eq!(get(&app, "/api/export").await["tables"]["vim_speed_tests"].as_array().unwrap().len(), 1, "a backup holds the tests");
}
