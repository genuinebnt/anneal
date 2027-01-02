//! The Security section (`content/security`; docs/SECURITY.md): the path, tracks, challenges and lessons with what is solved and
//! read, the owner's notes and ticked tasks, and the compiler bench ([`compile`]).
//!
//! Progress is written in place, one row per step, lesson or check, and every change is also added to `security_events`, so
//! marking a step unsolved never loses that it was solved.

pub mod compile;

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Path, State};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::types::Json as Jsonb;

use anneal_content::security::{Group, SecurityCatalog, Step};

use crate::AppState;
use crate::activity::today;
use crate::error::{ApiError, ApiResult};

const MAX_NOTE: usize = 20_000;

#[derive(Debug, Clone, Default, sqlx::FromRow)]
struct StepRow {
    solved_at: Option<DateTime<Utc>>,
    tasks: Jsonb<Vec<bool>>,
    note: String,
}

impl StepRow {
    fn view(&self) -> Value {
        json!({ "solved_at": self.solved_at, "tasks": self.tasks.0, "note": self.note })
    }
}

/// What the lists and the map need of a step; the rest comes with its own page.
fn row(s: &Step) -> Value {
    json!({
        "id": s.id, "title": s.title, "new": s.new, "topic": s.topic, "subtopic": s.subtopic, "difficulty": s.difficulty,
        "estimated": s.estimated, "priority": s.priority, "relevance": s.relevance, "platform": s.platform, "format": s.format,
        "kind": s.kind, "own": s.own, "lessons": s.lessons, "language": s.language,
        "repeats": s.repeats, "needs": s.needs, "server": s.server,
    })
}

fn group(g: &Group) -> Value {
    json!({ "id": g.id, "kind": g.kind, "number": g.number, "name": g.name, "summary": g.summary, "read": g.read, "extra": g.extra, "path": g.path, "steps": g.steps.iter().map(row).collect::<Vec<_>>() })
}

/// `GET /api/security`: everything but the steps' and lessons' own pages, with the owner's progress.
pub async fn overview(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.security;
    let lessons: Vec<Value> = cat.lessons.values().map(|l| json!({ "id": l.id, "title": l.title, "summary": l.summary, "topic": l.topic, "minutes": l.minutes(), "next": l.next, "parts": l.parts() })).collect();
    Ok(Json(json!({
        "topics": cat.topics,
        "groups": cat.groups.iter().map(group).collect::<Vec<_>>(),
        "skills": cat.skills,
        "lessons": lessons,
        "routes": cat.routes,
        "roles": cat.roles,
        "path": cat.path,
        "progress": marks(&s).await?,
    })))
}

/// `GET /api/security/progress`: what is solved, noted, read and passed, for a page that was left open while another device changed it.
pub async fn progress(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(marks(&s).await?))
}

async fn marks(s: &AppState) -> ApiResult<Value> {
    let cat = &s.catalog.security;
    let solved: Vec<(String, DateTime<Utc>)> = sqlx::query_as("SELECT step_id, solved_at FROM security_steps WHERE solved_at IS NOT NULL").fetch_all(&s.db).await?;
    let read: Vec<String> = sqlx::query_scalar("SELECT lesson_id FROM security_lessons WHERE read_at IS NOT NULL").fetch_all(&s.db).await?;
    let passed: Vec<i32> = sqlx::query_scalar("SELECT level FROM security_checks WHERE passed_at IS NOT NULL ORDER BY level").fetch_all(&s.db).await?;
    let notes: Vec<(String, String)> = sqlx::query_as("SELECT step_id, note FROM security_steps WHERE btrim(note, E' \\n\\t') <> ''").fetch_all(&s.db).await?;
    // a step that left the guide keeps its row, and is simply not shown
    let solved: HashMap<_, _> = solved.into_iter().filter(|(id, _)| cat.step(id).is_some()).collect();
    let notes: HashMap<_, _> = notes.into_iter().filter(|(id, _)| cat.step(id).is_some()).collect();
    Ok(json!({ "solved": solved, "notes": notes, "read": read.into_iter().filter(|id| cat.lessons.contains_key(id)).collect::<Vec<_>>(), "passed": passed }))
}

/// `GET /api/security/count`: how many steps are solved, for the header.
pub async fn count(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.security;
    let solved: Vec<String> = sqlx::query_scalar("SELECT step_id FROM security_steps WHERE solved_at IS NOT NULL").fetch_all(&s.db).await?;
    Ok(Json(json!({ "done": solved.iter().filter(|id| cat.step(id).is_some()).count(), "total": cat.steps().count() })))
}

fn find<'a>(cat: &'a SecurityCatalog, id: &str) -> ApiResult<(&'a Group, &'a Step)> {
    cat.step(id).ok_or_else(|| ApiError::NotFound(format!("Security step {id}")))
}

async fn step_row(db: &PgPool, id: &str) -> sqlx::Result<StepRow> {
    Ok(sqlx::query_as("SELECT solved_at, tasks, note FROM security_steps WHERE step_id = $1").bind(id).fetch_optional(db).await?.unwrap_or_default())
}

/// `GET /api/security/steps/{id}`: one challenge in full, with its state.
pub async fn step(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.security;
    let (g, st) = find(cat, &id)?;
    let snippet = st.snippet.as_ref().and_then(|k| cat.snippets.get(k));
    Ok(Json(json!({ "group": g.id, "step": st, "snippet": snippet, "state": step_row(&s.db, &id).await?.view() })))
}

/// What to change; a field left out stays as it is.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepBody {
    solved: Option<bool>,
    /// One task ticked or not, so a page left open elsewhere can't put the others back.
    task: Option<TaskBody>,
    note: Option<String>,
    /// The note the new one was written from. When the server has another by now, nothing is saved and the answer is 409 `changed`.
    #[serde(default)]
    note_from: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskBody {
    at: usize,
    done: bool,
}

async fn event(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, kind: &str, item: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO security_events (day, kind, item) VALUES ($1, $2, $3)").bind(today()).bind(kind).bind(item).execute(&mut **tx).await?;
    Ok(())
}

/// `PUT /api/security/steps/{id}`: marks it solved or not, ticks a task, saves the note.
pub async fn put_step(State(s): State<AppState>, Path(id): Path<String>, Json(b): Json<StepBody>) -> ApiResult<Json<Value>> {
    let (_, st) = find(&s.catalog.security, &id)?;
    if b.task.as_ref().is_some_and(|t| t.at >= st.tasks.len()) {
        return Err(ApiError::BadRequest(format!("{id} has {} tasks", st.tasks.len())));
    }
    if b.note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE || n.contains('\0')) {
        return Err(ApiError::BadRequest(format!("a note holds at most {MAX_NOTE} characters")));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("INSERT INTO security_steps (step_id) VALUES ($1) ON CONFLICT DO NOTHING").bind(&id).execute(&mut *tx).await?;
    let old: StepRow = sqlx::query_as("SELECT solved_at, tasks, note FROM security_steps WHERE step_id = $1 FOR UPDATE").bind(&id).fetch_one(&mut *tx).await?;
    if b.note.as_ref().is_some_and(|n| *n != old.note && b.note_from != old.note) {
        return Err(ApiError::Changed("the note was changed elsewhere".into()));
    }
    let was = old.solved_at.is_some();
    let tasks = b.task.map(|t| {
        let mut all = old.tasks.0;
        // a task that was never touched counts as done on a solved step
        all.resize(st.tasks.len().max(all.len()), was);
        all[t.at] = t.done;
        Jsonb(all)
    });
    let now: StepRow = sqlx::query_as(
        "UPDATE security_steps SET
             solved_at = CASE WHEN $2::bool IS NULL THEN solved_at WHEN $2 THEN COALESCE(solved_at, now()) END,
             tasks = COALESCE($3, tasks), note = COALESCE($4, note), updated_at = now()
         WHERE step_id = $1 RETURNING solved_at, tasks, note",
    )
    .bind(&id)
    .bind(b.solved)
    .bind(tasks)
    .bind(b.note)
    .fetch_one(&mut *tx)
    .await?;
    if let Some(solved) = b.solved.filter(|&on| on != was) {
        event(&mut tx, if solved { "solved" } else { "unsolved" }, &id).await?;
    }
    tx.commit().await?;
    Ok(Json(now.view()))
}

/// `GET /api/security/lessons/{id}`: one lesson in full.
pub async fn lesson(State(s): State<AppState>, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let l = s.catalog.security.lessons.get(&id).ok_or_else(|| ApiError::NotFound(format!("Security lesson {id}")))?;
    Ok(Json(json!(l)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LessonBody {
    read: bool,
}

/// `PUT /api/security/lessons/{id}`: marks a lesson read or unread.
pub async fn put_lesson(State(s): State<AppState>, Path(id): Path<String>, Json(b): Json<LessonBody>) -> ApiResult<Json<Value>> {
    if !s.catalog.security.lessons.contains_key(&id) {
        return Err(ApiError::NotFound(format!("Security lesson {id}")));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("INSERT INTO security_lessons (lesson_id) VALUES ($1) ON CONFLICT DO NOTHING").bind(&id).execute(&mut *tx).await?;
    let changed = sqlx::query("UPDATE security_lessons SET read_at = CASE WHEN $2 THEN now() END, updated_at = now() WHERE lesson_id = $1 AND (read_at IS NOT NULL) <> $2")
        .bind(&id)
        .bind(b.read)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed > 0 {
        event(&mut tx, if b.read { "read" } else { "unread" }, &id).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "read": b.read })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckBody {
    passed: bool,
}

/// `PUT /api/security/checks/{level}`: the owner passes the readiness check before a level, or takes that back.
pub async fn put_check(State(s): State<AppState>, Path(level): Path<u32>, Json(b): Json<CheckBody>) -> ApiResult<Json<Value>> {
    if !s.catalog.security.path.checks.iter().any(|c| c.before == level) {
        return Err(ApiError::NotFound(format!("a readiness check before level {level}")));
    }
    let mut tx = s.db.begin().await?;
    sqlx::query("INSERT INTO security_checks (level) VALUES ($1) ON CONFLICT DO NOTHING").bind(level as i32).execute(&mut *tx).await?;
    let changed = sqlx::query("UPDATE security_checks SET passed_at = CASE WHEN $2 THEN now() END, updated_at = now() WHERE level = $1 AND (passed_at IS NOT NULL) <> $2")
        .bind(level as i32)
        .bind(b.passed)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if changed > 0 {
        event(&mut tx, if b.passed { "passed" } else { "unpassed" }, &level.to_string()).await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "passed": b.passed })))
}

/// `GET /api/security/bench`: the compiler bench's recorded output and the compilers it can run live.
pub async fn bench(State(s): State<AppState>) -> ApiResult<Json<Value>> {
    let cat = &s.catalog.security;
    let recorded = cat.compiled.as_ref().ok_or_else(|| ApiError::NotFound("the recorded compiler output".into()))?;
    Ok(Json(json!({ "recorded": recorded, "compilers": cat.compilers, "live": compile::base_url().is_some() })))
}
