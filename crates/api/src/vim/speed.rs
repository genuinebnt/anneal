//! Speed tests: edits a minute on reps never played, against the clock.
//!
//! The browser posts each rep as a practice rep under the test's `run_key`; when the time runs out it asks for the test to be
//! recorded, and the numbers are worked out here from those reps.

use axum::Json;
use axum::extract::State;
use chrono::{DateTime, NaiveDate, Utc};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{State3, bad, bests, counts_learned, drafts, pool_rep, states, visible};
use crate::AppState;
use crate::activity::today;
use crate::error::ApiResult;

/// The lengths a test can have, in minutes.
const LENGTHS: [i16; 3] = [1, 3, 5];
/// The most reps one test is sent: more than anyone edits in the longest one.
const POOL_SENT: usize = 240;

#[derive(Serialize, sqlx::FromRow)]
pub struct Test {
    minutes: i16,
    day: NaiveDate,
    at: DateTime<Utc>,
    edits: i32,
    at_par: i32,
    skipped: i32,
    keys_over: i32,
    pause_ms: Option<i32>,
}

const COLUMNS: &str = "minutes, day, at, edits, at_par, skipped, keys_over, pause_ms";

/// `GET /api/vim/speed`: every test taken, oldest first, and reps to draw the next one from: browser reps never played, of
/// passed lessons and open practice levels in published tracks (so they use only keys already taught), in random order.
pub async fn speed(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.vim;
    let st = states(cat, &bests(&s.db).await?);
    let drafts = drafts();
    let played: Vec<String> = sqlx::query_scalar("SELECT DISTINCT rep_id FROM vim_rep_results").fetch_all(&s.db).await?;
    let played: std::collections::HashSet<&str> = played.iter().map(String::as_str).collect();
    let mut pool = Vec::new();
    for (t, sec, l) in cat.lessons().filter(|(t, _, _)| visible(t, drafts)) {
        let ok = match st.get(&l.id).map(|x| x.state) {
            Some(State3::Done) => true,
            Some(State3::Open) => t.kind == "practice",
            _ => false,
        };
        if ok {
            pool.extend(l.reps.iter().filter(|r| r.verify && !played.contains(r.id.as_str())).map(|r| (t, sec, l, r)));
        }
    }
    let available = pool.len();
    let sent = available.min(POOL_SENT);
    // the first `sent` places of a shuffle
    for i in 0..sent {
        let j = i + OsRng.next_u32() as usize % (available - i);
        pool.swap(i, j);
    }
    let reps: Vec<Value> = pool[..sent].iter().map(|&(t, sec, l, r)| pool_rep(t, sec, l, r)).collect();
    let tests: Vec<Test> = sqlx::query_as(&format!("SELECT {COLUMNS} FROM vim_speed_tests ORDER BY id")).fetch_all(&s.db).await?;
    Ok(Json(json!({ "tests": tests, "reps": reps, "available": available, "counts_learned": counts_learned(&st) })))
}

#[derive(Deserialize)]
pub struct FinishBody {
    run_key: String,
    minutes: i16,
}

/// `POST /api/vim/speed`: records a test whose time ran out, from the reps stored under its key. Asking again for a key
/// already recorded returns what was recorded.
pub async fn finish(State(s): State<AppState>, Json(b): Json<FinishBody>) -> ApiResult<Json<Test>> {
    if !LENGTHS.contains(&b.minutes) {
        return Err(bad("a test is 1, 3 or 5 minutes"));
    }
    if b.run_key.is_empty() || b.run_key.len() > 80 {
        return Err(bad("run_key is 1 to 80 characters"));
    }
    type Totals = (i64, i64, i64, i64, Option<f64>);
    let (edits, at_par, skipped, keys_over, pause): Totals = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE done AND NOT skipped), count(*) FILTER (WHERE done AND NOT skipped AND keys <= par),
                count(*) FILTER (WHERE skipped), coalesce(sum(greatest(keys - par, 0)) FILTER (WHERE done AND NOT skipped), 0),
                avg(first_key_ms) FILTER (WHERE done AND NOT skipped)::float8
         FROM (SELECT DISTINCT ON (rep_id) done, skipped, keys, par, first_key_ms FROM vim_rep_results
               WHERE run_key = $1 AND source = 'practice' ORDER BY rep_id, id DESC) latest",
    )
    .bind(&b.run_key)
    .fetch_one(&s.db)
    .await?;
    if edits == 0 && skipped == 0 {
        return Err(bad("no reps were recorded for this test"));
    }
    let int = |n: i64| i32::try_from(n).unwrap_or(i32::MAX);
    sqlx::query(
        "INSERT INTO vim_speed_tests (run_key, day, minutes, edits, at_par, skipped, keys_over, pause_ms)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (run_key) DO NOTHING",
    )
    .bind(&b.run_key)
    .bind(today())
    .bind(b.minutes)
    .bind(int(edits))
    .bind(int(at_par))
    .bind(int(skipped))
    .bind(int(keys_over))
    .bind(pause.map(|p| p.round() as i32))
    .execute(&s.db)
    .await?;
    let test = sqlx::query_as(&format!("SELECT {COLUMNS} FROM vim_speed_tests WHERE run_key = $1")).bind(&b.run_key).fetch_one(&s.db).await?;
    Ok(Json(test))
}
