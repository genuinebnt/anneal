//! The routes. `/rpc` and `/graphql` are the two API styles; the two REST endpoints serve the same data as whole
//! objects, for the comparison: one request for the authors, then one more per author for the books.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use crate::data::Data;
use crate::executor::graphql;
use crate::jsonrpc::rpc;

// ---- REST over the same data (for the comparison)
async fn rest_authors(State(d): State<Arc<Data>>) -> Json<Value> {
    Json(Value::Array(
        d.authors
            .iter()
            .map(|a| json!({"id": a.id, "name": a.name, "born": a.born, "bio": a.bio}))
            .collect(),
    ))
}
async fn rest_author_books(State(d): State<Arc<Data>>, Path(id): Path<u64>) -> Json<Value> {
    Json(Value::Array(d.books.iter().filter(|b| b.author_id == id).map(|b| json!({"id": b.id, "title": b.title, "year": b.year, "pages": b.pages, "summary": b.summary, "author_id": b.author_id})).collect()))
}

/// Every route, over one copy of the data.
pub(crate) fn app(data: Arc<Data>) -> Router {
    Router::new()
        .route("/rpc", post(rpc))
        .route("/graphql", post(graphql))
        .route("/rest/authors", get(rest_authors))
        .route("/rest/authors/{id}/books", get(rest_author_books))
        .with_state(data)
}
