//! The Vim tutor (`content/vim`; content/vim/README.md, "In the app"): its tracks with what is done and open, lessons to drill, the results of reps and
//! runs, infinite practice drawn toward the slowest keys, spaced review of keys and the stats.
//!
//! Only tracks with `published = true` are served; `ANNEAL_VIM_DRAFTS=1` serves the others too (the browser tests use it).
//! Results are only ever added; the per-key tables are updated in place and never emptied.

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, State};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::{Value, json};

use anneal_content::vim::{RepEnd, VimCatalog, VimLesson, VimRep, VimTrack};

use crate::AppState;
use crate::activity::today;
use crate::error::{ApiError, ApiResult};

/// Days until a key missed at par comes back, after each review passed. A miss starts again at the first.
pub const REVIEW_DAYS: [i64; 4] = [1, 3, 7, 21];
/// The weight of the newest rep in a key's moving average.
pub const EMA_ALPHA: f64 = 0.1;
/// A section test at this many stars counts as passing every lesson of the section.
const TEST_SKIPS_AT: i16 = 3;

fn drafts() -> bool {
    std::env::var("ANNEAL_VIM_DRAFTS").is_ok_and(|v| v == "1" || v == "true")
}

fn visible(t: &VimTrack, drafts: bool) -> bool {
    t.published || drafts
}

/// The best a lesson has done: from its runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Best {
    pub runs: i64,
    pub completed: bool,
    pub stars: Option<i16>,
    pub keys: Option<i32>,
    pub par: Option<i32>,
    pub ms: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State3 {
    Done,
    Open,
    Locked,
}

impl State3 {
    fn as_str(self) -> &'static str {
        match self {
            State3::Done => "done",
            State3::Open => "open",
            State3::Locked => "locked",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LessonState {
    pub state: State3,
    /// Why a lesson is locked ("after lesson 17"), or that a section test passed it.
    pub why: Option<String>,
}

/// A lesson's number for people: the part of its id after the track (`vim-basics/17` is `17`).
fn number(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(_, n)| n)
}

/// Whether each lesson is done, open or locked.
///
/// In a teaching track one lesson opens the next once it is passed (a finished run, which earns at least a star), and a
/// section's test is open as soon as the section is reached. A test passed with three stars or more passes every lesson of its
/// section and opens the next section. A practice level opens when every lesson it names in `requires` is passed; a level that
/// names none opens after the level before it.
pub fn states(cat: &VimCatalog, best: &HashMap<String, Best>) -> HashMap<String, LessonState> {
    let passed = |id: &str| best.get(id).is_some_and(|b| b.completed);
    let mut out: HashMap<String, LessonState> = HashMap::new();
    let mut passed_set: HashSet<String> = HashSet::new();
    let practice = |t: &VimTrack| t.kind == "practice";
    for t in cat.tracks.iter().filter(|t| !practice(t)) {
        let mut prev: Option<(&str, bool)> = None;
        for s in &t.sections {
            let tested = s.lessons.iter().any(|l| l.kind == "test" && best.get(&l.id).and_then(|b| b.stars).is_some_and(|n| n >= TEST_SKIPS_AT));
            let mut reached = false;
            let mut all_done = true;
            for (i, l) in s.lessons.iter().enumerate() {
                let done = passed(&l.id) || tested;
                let open_by_order = prev.is_none_or(|(_, ok)| ok);
                if i == 0 {
                    reached = done || open_by_order;
                }
                let state = if done {
                    State3::Done
                } else if open_by_order || (l.kind == "test" && reached) {
                    State3::Open
                } else {
                    State3::Locked
                };
                let why = match state {
                    State3::Locked => prev.map(|(id, _)| format!("after lesson {}", number(id))),
                    State3::Done if !passed(&l.id) => Some("passed by the section test".into()),
                    _ => None,
                };
                if done {
                    passed_set.insert(l.id.clone());
                }
                out.insert(l.id.clone(), LessonState { state, why });
                // a test taken early opens what follows only at three stars, or once the lessons before it are passed
                let opens_next = done && (l.kind != "test" || tested || all_done);
                all_done &= done;
                prev = Some((&l.id, opens_next));
            }
        }
    }
    let titles: HashMap<&str, &str> = cat.lessons().map(|(_, _, l)| (l.id.as_str(), l.title.as_str())).collect();
    for t in cat.tracks.iter().filter(|t| practice(t)) {
        let mut prev_done = true;
        for l in t.sections.iter().flat_map(|s| &s.lessons) {
            let done = passed(&l.id);
            let missing: Vec<&String> = l.requires.iter().filter(|u| !passed_set.contains(*u)).collect();
            let open = if l.requires.is_empty() { prev_done } else { missing.is_empty() };
            let state = if done {
                State3::Done
            } else if open {
                State3::Open
            } else {
                State3::Locked
            };
            let why = (state == State3::Locked).then(|| match missing.first() {
                Some(m) => format!("opens with lesson {} ({})", number(m), titles.get(m.as_str()).unwrap_or(&"")),
                None => "after the level before".into(),
            });
            out.insert(l.id.clone(), LessonState { state, why });
            prev_done = done;
        }
    }
    out
}

async fn bests(db: &sqlx::PgPool) -> sqlx::Result<HashMap<String, Best>> {
    type Row = (String, i64, bool, Option<i16>, Option<i32>, Option<i32>, Option<i32>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT lesson_id, count(*), bool_or(completed), max(stars),
                min(keys) FILTER (WHERE completed), min(par) FILTER (WHERE completed), min(ms) FILTER (WHERE completed)
         FROM vim_lesson_runs GROUP BY lesson_id",
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(id, runs, completed, stars, keys, par, ms)| (id, Best { runs, completed, stars, keys, par, ms })).collect())
}

/// The best stars of every rep played, by rep id.
async fn rep_stars(db: &sqlx::PgPool) -> sqlx::Result<HashMap<String, i16>> {
    let rows: Vec<(String, Option<i16>)> = sqlx::query_as("SELECT rep_id, max(stars) FROM vim_rep_results WHERE done AND NOT skipped GROUP BY rep_id").fetch_all(db).await?;
    Ok(rows.into_iter().map(|(id, s)| (id, s.unwrap_or(0))).collect())
}

fn best_json(b: Option<&Best>) -> Value {
    match b {
        Some(b) if b.runs > 0 => json!({ "runs": b.runs, "completed": b.completed, "stars": b.stars, "keys": b.keys, "par": b.par, "ms": b.ms }),
        _ => Value::Null,
    }
}

fn lesson_row(l: &VimLesson, st: Option<&LessonState>, best: Option<&Best>, reps: &HashMap<String, i16>) -> Value {
    let state = st.map_or(State3::Locked, |s| s.state);
    json!({
        "id": l.id,
        "n": number(&l.id),
        "title": l.title,
        "kind": l.kind,
        "new_keys": l.new_keys,
        "phase": l.phase,
        "drills": l.drills,
        "stars_on": l.stars,
        "reps": l.reps.len(),
        "browser_reps": l.reps.iter().filter(|r| r.browser).count(),
        "ghost_per_key": l.ghost_per_key,
        "state": state.as_str(),
        "why": st.and_then(|s| s.why.clone()),
        "best": best_json(best),
        // the best stars of each rep, for the practice map (null: not played)
        "rep_stars": l.reps.iter().map(|r| reps.get(&r.id).copied()).collect::<Vec<_>>(),
    })
}

/// `GET /api/vim`: the tracks with their sections and lessons, what is done and open, and today's suggestions.
pub async fn overview(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.vim;
    let best = bests(&s.db).await?;
    let reps = rep_stars(&s.db).await?;
    let st = states(cat, &best);
    let drafts = drafts();
    let tracks: Vec<Value> = cat
        .tracks
        .iter()
        .filter(|t| visible(t, drafts))
        .map(|t| {
            let lessons: Vec<&VimLesson> = t.sections.iter().flat_map(|sec| &sec.lessons).collect();
            let done = lessons.iter().filter(|l| st.get(&l.id).is_some_and(|x| x.state == State3::Done)).count();
            let stars: i64 = if t.kind == "practice" {
                lessons.iter().flat_map(|l| &l.reps).filter_map(|r| reps.get(&r.id)).map(|&n| i64::from(n)).sum()
            } else {
                lessons.iter().filter_map(|l| best.get(&l.id).and_then(|b| b.stars)).map(i64::from).sum()
            };
            let stars_max: usize = if t.kind == "practice" { lessons.iter().map(|l| l.reps.len() * 5).sum() } else { lessons.iter().filter(|l| l.stars).count() * 5 };
            json!({
                "id": t.id,
                "title": t.title,
                "kind": t.kind,
                "summary": t.summary,
                "engine": t.engine,
                "published": t.published,
                "practice_for": t.practice_for,
                "lessons": lessons.len(),
                "exercises": lessons.iter().map(|l| l.reps.len()).sum::<usize>(),
                "done": done,
                "stars": stars,
                "stars_max": stars_max,
                "next": lessons.iter().find(|l| st.get(&l.id).is_some_and(|x| x.state == State3::Open)).map(|l| json!({ "id": l.id, "n": number(&l.id), "title": l.title, "new_keys": l.new_keys })),
                "sections": t.sections.iter().map(|sec| json!({
                    "id": sec.id,
                    "title": sec.title,
                    "summary": sec.summary,
                    "lessons": sec.lessons.iter().map(|l| lesson_row(l, st.get(&l.id), best.get(&l.id), &reps)).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let due: i64 = sqlx::query_scalar("SELECT count(*) FROM vim_key_reviews WHERE due <= $1").bind(today()).fetch_one(&s.db).await?;
    let totals: (i64, Option<i64>, Option<f64>) = sqlx::query_as("SELECT count(*) FILTER (WHERE done AND NOT skipped), sum(ms) FILTER (WHERE done AND NOT skipped)::bigint, avg(first_key_ms) FILTER (WHERE done AND NOT skipped)::float8 FROM vim_rep_results").fetch_one(&s.db).await?;
    let profile = cat.profile.as_ref().map(|p| {
        let leader = p.get("leader").and_then(Value::as_str).unwrap_or("Space");
        let leader_keys = p.get("modes").and_then(Value::as_object).map_or(0, |m| m.values().filter_map(Value::as_array).flatten().filter(|k| k.get("keys").and_then(Value::as_str).is_some_and(|k| k.starts_with(leader))).count());
        json!({ "name": p.get("name"), "leader": leader, "leader_keys": leader_keys })
    });
    Ok(Json(json!({
        "tracks": tracks,
        "today": { "due_keys": due },
        "totals": { "reps": totals.0, "epm": edits_a_minute(totals.0, totals.1.unwrap_or(0)), "pause_ms": totals.2.map(|p| p.round() as i64) },
        "profile": profile,
    })))
}

/// Reps done a minute, to one decimal place.
fn edits_a_minute(reps: i64, ms: i64) -> Option<f64> {
    (ms > 0).then(|| (reps as f64 * 60_000.0 / ms as f64 * 10.0).round() / 10.0)
}

fn rep_json(r: &VimRep) -> Value {
    let (expect, target) = match &r.end {
        RepEnd::Text(t) => (Some(t.as_str()), None),
        RepEnd::Cursor(c) => (None, Some(*c)),
        RepEnd::Goal => (None, None),
    };
    json!({ "id": r.id, "goal": r.goal, "start": r.start, "cursor": r.cursor, "expect": expect, "target": target, "par": r.par, "verify": r.verify, "browser": r.browser, "stars": r.stars, "keys": r.keys, "file": r.file, "drill": r.drill, "source": r.source })
}

/// `GET /api/vim/lessons/{*id}`: one lesson or level, every rep, where it sits, and what comes after it.
pub async fn lesson(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.vim;
    let drafts = drafts();
    let (t, sec, l) = cat.lesson(&id).filter(|(t, _, _)| visible(t, drafts)).ok_or_else(|| ApiError::NotFound(format!("Vim lesson {id}")))?;
    let best = bests(&s.db).await?;
    let reps = rep_stars(&s.db).await?;
    let st = states(cat, &best);
    let order: Vec<&VimLesson> = t.sections.iter().flat_map(|x| &x.lessons).collect();
    let at = order.iter().position(|x| x.id == l.id).unwrap_or(0);
    let next = order.get(at + 1).map(|n| lesson_row(n, st.get(&n.id), best.get(&n.id), &reps));
    Ok(Json(json!({
        "track": { "id": t.id, "title": t.title, "kind": t.kind },
        "section": { "id": sec.id, "title": sec.title },
        "lesson": {
            "id": l.id,
            "n": number(&l.id),
            "title": l.title,
            "kind": l.kind,
            "new_keys": l.new_keys,
            "guided": l.guided,
            "why": l.why,
            "config_note": l.config_note,
            "stars_on": l.stars,
            "phase": l.phase,
            "requires": l.requires,
            "drills": l.drills,
            "ghost_pause": l.ghost_pause,
            "ghost_per_key": l.ghost_per_key,
            "reps": l.reps.iter().map(rep_json).collect::<Vec<_>>(),
        },
        "state": st.get(&l.id).map_or("locked", |x| x.state.as_str()),
        "best": best_json(best.get(&l.id)),
        "rep_stars": l.reps.iter().map(|r| reps.get(&r.id).copied()).collect::<Vec<_>>(),
        "next": next,
    })))
}

#[derive(Deserialize)]
pub struct RepBody {
    rep_id: String,
    run_key: Option<String>,
    source: String,
    done: bool,
    #[serde(default)]
    skipped: bool,
    keys: i32,
    par: i32,
    effort: i32,
    par_effort: i32,
    ms: i32,
    first_key_ms: Option<i32>,
    ghost_ms: i32,
    stars: Option<i16>,
    #[serde(default)]
    stopped: i32,
    #[serde(default)]
    typed: Vec<String>,
}

const HOUR_MS: i32 = 3_600_000;

fn bad(msg: &str) -> ApiError {
    ApiError::BadRequest(msg.into())
}

/// `POST /api/vim/reps`: records one rep, and moves its keys' averages and reviews.
pub async fn post_rep(State(s): State<AppState>, Json(b): Json<RepBody>) -> ApiResult<Json<Value>> {
    let (lesson, rep) = s.catalog.vim.rep(&b.rep_id).ok_or_else(|| ApiError::NotFound(format!("Vim rep {}", b.rep_id)))?;
    if !matches!(b.source.as_str(), "lesson" | "practice") {
        return Err(bad("source is lesson or practice"));
    }
    if [b.keys, b.par, b.effort, b.par_effort, b.ghost_ms, b.stopped].iter().any(|n| !(0..=100_000).contains(n)) || !(0..=HOUR_MS).contains(&b.ms) || b.first_key_ms.is_some_and(|f| !(0..=HOUR_MS).contains(&f)) {
        return Err(bad("keys, effort and times must be positive and under an hour"));
    }
    if b.stars.is_some_and(|n| !(0..=5).contains(&n)) || b.typed.len() > 5_000 || b.typed.iter().any(|k| k.len() > 32) || b.run_key.as_ref().is_some_and(|k| k.is_empty() || k.len() > 80) {
        return Err(bad("stars are 0 to 5, and at most 5,000 typed keys of up to 32 characters"));
    }
    let day = today();
    let mut tx = s.db.begin().await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO vim_rep_results (rep_id, lesson_id, run_key, source, day, done, skipped, keys, par, effort, par_effort, ms, first_key_ms, ghost_ms, stars, stopped, typed)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17) RETURNING id",
    )
    .bind(&rep.id)
    .bind(&lesson.id)
    .bind(&b.run_key)
    .bind(&b.source)
    .bind(day)
    .bind(b.done)
    .bind(b.skipped)
    .bind(b.keys)
    .bind(b.par)
    .bind(b.effort)
    .bind(b.par_effort)
    .bind(b.ms)
    .bind(b.first_key_ms)
    .bind(b.ghost_ms)
    .bind(b.stars)
    .bind(b.stopped)
    .bind(sqlx::types::Json(&b.typed))
    .fetch_one(&mut *tx)
    .await?;
    let over = b.skipped || (b.done && b.keys > b.par);
    if b.done && !b.skipped {
        for key in &rep.keys {
            sqlx::query(
                "INSERT INTO vim_key_stats (key, ema_ms, samples, misses) VALUES ($1, $2, 1, $3)
                 ON CONFLICT (key) DO UPDATE SET ema_ms = vim_key_stats.ema_ms * (1 - $4) + $2 * $4, samples = vim_key_stats.samples + 1,
                     misses = vim_key_stats.misses + $3, updated_at = now()",
            )
            .bind(key)
            .bind(f64::from(b.ms) as f32)
            .bind(i32::from(over))
            .bind(EMA_ALPHA as f32)
            .execute(&mut *tx)
            .await?;
        }
    }
    if b.done || b.skipped {
        for key in &rep.keys {
            review(&mut tx, key, over, day).await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({ "id": id })))
}

/// The next review of a key after a rep: a miss schedules it (again) for tomorrow; a rep at par on or after the day it is due
/// moves it to the next interval, and after the last one it is learned. A rep at par before it is due changes nothing.
pub fn next_review(current: Option<(i16, Option<NaiveDate>)>, over: bool, day: NaiveDate) -> Option<(i16, Option<NaiveDate>, bool)> {
    let after = |stage: i16| REVIEW_DAYS.get(stage as usize).map(|&d| day + chrono::Duration::days(d));
    match (current, over) {
        (None, false) => None,
        (current, true) => Some((0, after(0), current.is_some())),
        (Some((stage, Some(due))), false) if due <= day => {
            let stage = stage + 1;
            Some((stage, after(stage), false))
        }
        (Some(_), false) => None,
    }
}

async fn review(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, key: &str, over: bool, day: NaiveDate) -> sqlx::Result<()> {
    let current: Option<(i16, Option<NaiveDate>)> = sqlx::query_as("SELECT stage, due FROM vim_key_reviews WHERE key = $1").bind(key).fetch_optional(&mut **tx).await?;
    if let Some((stage, due, lapse)) = next_review(current, over, day) {
        sqlx::query(
            "INSERT INTO vim_key_reviews (key, stage, due, lapses, last_day) VALUES ($1, $2, $3, 0, $5)
             ON CONFLICT (key) DO UPDATE SET stage = $2, due = $3, lapses = vim_key_reviews.lapses + $4, last_day = $5, updated_at = now()",
        )
        .bind(key)
        .bind(stage)
        .bind(due)
        .bind(i32::from(lapse))
        .bind(day)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct RunBody {
    run_key: String,
    lesson_id: String,
    completed: bool,
    stars: Option<i16>,
    reps: i32,
    done_reps: i32,
    keys: i32,
    par: i32,
    ms: i32,
    ghost_ms: i32,
    goal_ms: i32,
}

/// `POST /api/vim/runs`: records a finished run of a lesson or level (its reps were sent one by one), and returns what it opened.
pub async fn post_run(State(s): State<AppState>, Json(b): Json<RunBody>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.vim;
    let (t, _, l) = cat.lesson(&b.lesson_id).ok_or_else(|| ApiError::NotFound(format!("Vim lesson {}", b.lesson_id)))?;
    if b.run_key.is_empty() || b.run_key.len() > 80 {
        return Err(bad("run_key is 1 to 80 characters"));
    }
    if [b.reps, b.done_reps, b.keys, b.par, b.ghost_ms, b.goal_ms].iter().any(|n| !(0..=1_000_000).contains(n)) || !(0..=10 * HOUR_MS).contains(&b.ms) || b.done_reps > b.reps {
        return Err(bad("counts and times must be positive"));
    }
    let stars = if l.stars { b.stars.map(|n| n.clamp(0, 5)) } else { None };
    sqlx::query(
        "INSERT INTO vim_lesson_runs (run_key, lesson_id, day, completed, stars, reps, done_reps, keys, par, ms, ghost_ms, goal_ms)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT (run_key) DO NOTHING",
    )
    .bind(&b.run_key)
    .bind(&l.id)
    .bind(today())
    .bind(b.completed)
    .bind(stars)
    .bind(b.reps)
    .bind(b.done_reps)
    .bind(b.keys)
    .bind(b.par)
    .bind(b.ms)
    .bind(b.ghost_ms)
    .bind(b.goal_ms)
    .execute(&s.db)
    .await?;
    let best = bests(&s.db).await?;
    let reps = rep_stars(&s.db).await?;
    let st = states(cat, &best);
    let order: Vec<&VimLesson> = t.sections.iter().flat_map(|x| &x.lessons).collect();
    let at = order.iter().position(|x| x.id == l.id).unwrap_or(0);
    Ok(Json(json!({
        "best": best_json(best.get(&l.id)),
        "state": st.get(&l.id).map_or("locked", |x| x.state.as_str()),
        "next": order.get(at + 1).map(|n| lesson_row(n, st.get(&n.id), best.get(&n.id), &reps)),
    })))
}

/// `GET /api/vim/practice`: what infinite practice draws from (every browser rep of a passed lesson and of an open practice
/// level, in published tracks), each key's moving average, and the keys due for review.
pub async fn practice(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.vim;
    let best = bests(&s.db).await?;
    let st = states(cat, &best);
    let drafts = drafts();
    let mut pool = Vec::new();
    for (t, sec, l) in cat.lessons().filter(|(t, _, _)| visible(t, drafts)) {
        let ok = match st.get(&l.id).map(|x| x.state) {
            Some(State3::Done) => true,
            Some(State3::Open) => t.kind == "practice",
            _ => false,
        };
        if !ok {
            continue;
        }
        for r in l.reps.iter().filter(|r| r.browser) {
            let mut v = rep_json(r);
            v["lesson"] = json!({ "id": l.id, "n": number(&l.id), "title": l.title, "track": t.title, "section": sec.title, "ghost_pause": l.ghost_pause, "ghost_per_key": l.ghost_per_key });
            pool.push(v);
        }
    }
    let stats: Vec<(String, f32, i32, i32)> = sqlx::query_as("SELECT key, ema_ms, samples, misses FROM vim_key_stats ORDER BY key").fetch_all(&s.db).await?;
    let due: Vec<(String, i16, Option<NaiveDate>)> = sqlx::query_as("SELECT key, stage, due FROM vim_key_reviews WHERE due <= $1 ORDER BY due, key").bind(today()).fetch_all(&s.db).await?;
    Ok(Json(json!({
        "reps": pool,
        "keys": stats.into_iter().map(|(key, ema, n, misses)| json!({ "key": key, "ema_ms": ema.round() as i64, "samples": n, "misses": misses })).collect::<Vec<_>>(),
        "due": due.into_iter().map(|(key, stage, due)| json!({ "key": key, "stage": stage, "due": due })).collect::<Vec<_>>(),
        "alpha": EMA_ALPHA,
    })))
}

/// The day streak: days in a row with a rep done, ending today (or yesterday, while today is still open), and the longest.
pub fn streak(days: &[NaiveDate], today: NaiveDate) -> (i64, i64) {
    let set: HashSet<NaiveDate> = days.iter().copied().collect();
    let mut sorted: Vec<NaiveDate> = set.iter().copied().collect();
    sorted.sort();
    let (mut best, mut run, mut prev) = (0, 0, None::<NaiveDate>);
    for d in &sorted {
        run = if prev.is_some_and(|p| *d - p == chrono::Duration::days(1)) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(*d);
    }
    let one = chrono::Duration::days(1);
    let mut day = if set.contains(&today) { today } else { today - one };
    let mut current = 0;
    while set.contains(&day) {
        current += 1;
        day -= one;
    }
    (current, best)
}

/// `GET /api/vim/stats`: edits a minute and the pause before the first key, day by day; the day streak; every lesson's best
/// stars; and each key's moving average and review stage.
pub async fn stats(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    type Day = (NaiveDate, i64, i64, Option<i64>, Option<f64>, i64);
    let days: Vec<Day> = sqlx::query_as(
        "SELECT day, count(*) FILTER (WHERE done AND NOT skipped), count(*) FILTER (WHERE done AND NOT skipped AND keys <= par),
                sum(ms) FILTER (WHERE done AND NOT skipped)::bigint, avg(first_key_ms) FILTER (WHERE done AND NOT skipped)::float8, sum(ms)::bigint
         FROM vim_rep_results GROUP BY day ORDER BY day",
    )
    .fetch_all(&s.db)
    .await?;
    let played: Vec<NaiveDate> = days.iter().filter(|d| d.1 > 0).map(|d| d.0).collect();
    let (current, longest) = streak(&played, today());
    let cat = &s.catalog.vim;
    let best = bests(&s.db).await?;
    let drafts = drafts();
    let lessons: Vec<Value> = cat
        .lessons()
        .filter(|(t, _, _)| visible(t, drafts) && t.kind != "practice")
        .map(|(t, _, l)| json!({ "id": l.id, "n": number(&l.id), "title": l.title, "track": t.id, "stars_on": l.stars, "best": best_json(best.get(&l.id)) }))
        .collect();
    type Key = (String, f32, i32, i32, Option<i16>, Option<NaiveDate>);
    let keys: Vec<Key> =
        sqlx::query_as("SELECT k.key, k.ema_ms, k.samples, k.misses, r.stage, r.due FROM vim_key_stats k LEFT JOIN vim_key_reviews r USING (key) ORDER BY k.key").fetch_all(&s.db).await?;
    let (reps, at_par, ms): (i64, i64, i64) = days.iter().fold((0, 0, 0), |(a, b, c), d| (a + d.1, b + d.2, c + d.5));
    Ok(Json(json!({
        "days": days.iter().map(|(day, reps, at_par, ms, pause, _)| json!({ "day": day, "reps": reps, "at_par": at_par, "epm": edits_a_minute(*reps, ms.unwrap_or(0)), "pause_ms": pause.map(|p| p.round() as i64) })).collect::<Vec<_>>(),
        "streak": { "current": current, "longest": longest },
        "totals": { "reps": reps, "at_par": at_par, "ms": ms },
        "lessons": lessons,
        "keys": keys.into_iter().map(|(key, ema, n, misses, stage, due)| json!({ "key": key, "ema_ms": ema.round() as i64, "samples": n, "misses": misses, "stage": stage, "due": due })).collect::<Vec<_>>(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn a_missed_key_comes_back_after_one_three_seven_and_twenty_one_days() {
        let day = d("2026-11-01");
        assert_eq!(next_review(None, false, day), None, "a key never missed has no review");
        assert_eq!(next_review(None, true, day), Some((0, Some(d("2026-11-02")), false)));
        let mut cur = (0, Some(d("2026-11-02")));
        assert_eq!(next_review(Some(cur), false, day), None, "at par before the day it is due changes nothing");
        let mut on = d("2026-11-02");
        for (stage, gap) in [(1, 3), (2, 7), (3, 21)] {
            let (s, due, lapse) = next_review(Some(cur), false, on).unwrap();
            assert_eq!((s, due, lapse), (stage, Some(on + chrono::Duration::days(gap)), false));
            cur = (s, due);
            on = due.unwrap();
        }
        assert_eq!(next_review(Some(cur), false, on), Some((4, None, false)), "after the fourth review the key is learned");
        assert_eq!(next_review(Some((2, Some(d("2026-12-01")))), true, day), Some((0, Some(d("2026-11-02")), true)), "a miss restarts it");
    }

    #[test]
    fn the_streak_counts_days_in_a_row_up_to_today_or_yesterday() {
        let t = d("2026-11-10");
        assert_eq!(streak(&[], t), (0, 0));
        assert_eq!(streak(&[d("2026-11-08"), d("2026-11-09")], t), (2, 2));
        assert_eq!(streak(&[d("2026-11-01"), d("2026-11-02"), d("2026-11-03"), d("2026-11-10")], t), (1, 3));
        assert_eq!(streak(&[d("2026-11-07")], t), (0, 1));
    }

    fn catalog() -> VimCatalog {
        let root = std::env::temp_dir().join(format!("anneal-vim-states-{}", std::process::id()));
        let w = |p: &str, t: &str| {
            let path = root.join("vim/tracks").join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, t).unwrap();
        };
        let rep = "[[rep]]\ngoal = \"g\"\nstart = \"ab\\n\"\ncursor = [1, 1]\ntarget = [1, 2]\npar = \"l\"\n";
        w("basics/_track.toml", "title = \"B\"\nkind = \"teaches\"\npublished = true\n");
        w("basics/01-a/_section.toml", "title = \"A\"\n");
        w("basics/01-a/01-x.toml", &format!("id = \"basics/1\"\ntitle = \"x\"\nkind = \"learn\"\n{rep}"));
        w("basics/01-a/02-y.toml", &format!("id = \"basics/2\"\ntitle = \"y\"\nkind = \"learn\"\n{rep}"));
        w("basics/01-a/03-t.toml", &format!("id = \"basics/3\"\ntitle = \"t\"\nkind = \"test\"\n{rep}"));
        w("basics/02-b/_section.toml", "title = \"B\"\n");
        w("basics/02-b/04-z.toml", &format!("id = \"basics/4\"\ntitle = \"z\"\nkind = \"learn\"\n{rep}"));
        w("jungle/_track.toml", "title = \"J\"\nkind = \"practice\"\n");
        w("jungle/01-a/_section.toml", "title = \"A\"\n");
        w("jungle/01-a/01-l.toml", &format!("id = \"jungle/1\"\ntitle = \"l\"\nkind = \"practice\"\nrequires = [\"basics/2\"]\n{rep}"));
        w("jungle/01-a/02-m.toml", &format!("id = \"jungle/2\"\ntitle = \"m\"\nkind = \"practice\"\n{rep}"));
        let mut issues = Vec::new();
        let loaded = anneal_content::Catalog::load(&{
            std::fs::create_dir_all(root.join("tracks")).unwrap();
            root.clone()
        })
        .unwrap();
        issues.extend(loaded.issues);
        assert!(issues.is_empty(), "{issues:?}");
        std::fs::remove_dir_all(&root).ok();
        loaded.catalog.vim
    }

    fn state(st: &HashMap<String, LessonState>, id: &str) -> &'static str {
        st[id].state.as_str()
    }

    #[test]
    fn a_passed_lesson_opens_the_next_and_a_test_is_open_with_its_section() {
        let cat = catalog();
        let none = HashMap::new();
        let st = states(&cat, &none);
        assert_eq!([state(&st, "basics/1"), state(&st, "basics/2"), state(&st, "basics/3"), state(&st, "basics/4")], ["open", "locked", "open", "locked"]);
        assert_eq!(st["basics/2"].why.as_deref(), Some("after lesson 1"));
        assert_eq!([state(&st, "jungle/1"), state(&st, "jungle/2")], ["locked", "locked"]);

        let passed = Best { runs: 1, completed: true, stars: Some(1), ..Best::default() };
        let best: HashMap<String, Best> = [("basics/1".to_owned(), passed.clone()), ("basics/2".to_owned(), passed.clone())].into();
        let st = states(&cat, &best);
        assert_eq!([state(&st, "basics/2"), state(&st, "basics/3"), state(&st, "basics/4")], ["done", "open", "locked"]);
        assert_eq!([state(&st, "jungle/1"), state(&st, "jungle/2")], ["open", "locked"], "a level opens with the lessons it names");

        // a test at three stars passes its whole section and opens the next one
        let test = Best { runs: 1, completed: true, stars: Some(3), ..Best::default() };
        let st = states(&cat, &[("basics/3".to_owned(), test)].into());
        assert_eq!([state(&st, "basics/1"), state(&st, "basics/2"), state(&st, "basics/4")], ["done", "done", "open"]);
        assert_eq!(st["basics/1"].why.as_deref(), Some("passed by the section test"));

        // at fewer stars a test taken early passes only itself
        let early = Best { runs: 1, completed: true, stars: Some(2), ..Best::default() };
        let st = states(&cat, &[("basics/3".to_owned(), early)].into());
        assert_eq!([state(&st, "basics/2"), state(&st, "basics/3"), state(&st, "basics/4")], ["locked", "done", "locked"]);
    }
}
