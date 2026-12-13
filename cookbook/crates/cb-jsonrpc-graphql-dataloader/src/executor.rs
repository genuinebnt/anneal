//! The executor. It walks the selection set and resolves each field for the node it is on: the root, an author or a
//! book. List items are resolved CONCURRENTLY, which is what lets the DataLoader see all their keys at once. The
//! result has exactly the shape that was asked for. Errors come back as `{"errors": [..]}` with HTTP 200.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::HeaderMap;
use futures_util::future::join_all;
use serde_json::{Map, Value, json};

use crate::data::{Author, Backend, Book, Data};
use crate::loader::Loader;
use crate::parser::{Arg, Field, parse};
#[derive(Clone)]
enum Node {
    Root,
    Author(Author),
    Book(Book),
}
struct Ctx {
    be: Arc<Backend>,
    vars: HashMap<String, Value>,
    use_loader: bool,
    books: Loader<Vec<Book>>,
    authors: Loader<Option<Author>>,
}
type Fut<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

fn arg(cx: &Ctx, f: &Field, k: &str) -> Option<Value> {
    f.args.iter().find(|(n, _)| n == k).map(|(_, a)| match a {
        Arg::Lit(v) => v.clone(),
        Arg::Var(n) => cx.vars.get(n).cloned().unwrap_or(Value::Null),
    })
}
fn int_arg(cx: &Ctx, f: &Field, k: &str) -> Result<Option<u64>, String> {
    match arg(cx, f, k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or(format!("Argument \"{k}\" of \"{}\" must be an Int", f.name)),
    }
}
fn exec<'a>(cx: &'a Ctx, node: Node, sel: &'a [Field]) -> Fut<'a> {
    Box::pin(async move {
        let mut out = Map::new();
        for f in sel {
            out.insert(
                f.alias.clone().unwrap_or(f.name.clone()),
                resolve(cx, &node, f).await?,
            );
        }
        Ok(Value::Object(out))
    })
}
async fn resolve_list(cx: &Ctx, nodes: Vec<Node>, f: &Field) -> Result<Value, String> {
    if f.sel.is_empty() {
        return Err(format!(
            "Field \"{}\" must have a selection of subfields",
            f.name
        ));
    }
    // all list items are resolved CONCURRENTLY: that is what lets a DataLoader see all their keys at once
    let items = join_all(nodes.into_iter().map(|n| exec(cx, n, &f.sel))).await;
    Ok(Value::Array(
        items.into_iter().collect::<Result<Vec<_>, _>>()?,
    ))
}
fn scalar(f: &Field, v: Value) -> Result<Value, String> {
    if !f.sel.is_empty() {
        return Err(format!(
            "Field \"{}\" must not have a selection (it is a scalar)",
            f.name
        ));
    }
    Ok(v)
}
async fn resolve(cx: &Ctx, node: &Node, f: &Field) -> Result<Value, String> {
    let tname = match node {
        Node::Root => "Query",
        Node::Author(_) => "Author",
        Node::Book(_) => "Book",
    };
    if f.name == "__typename" {
        return Ok(json!(tname));
    }
    match (node, f.name.as_str()) {
        (Node::Root, "authors") => {
            let mut all = cx.be.all_authors();
            if let Some(n) = int_arg(cx, f, "first")? {
                all.truncate(n as usize);
            }
            resolve_list(cx, all.into_iter().map(Node::Author).collect(), f).await
        }
        (Node::Root, "author") => {
            let id = int_arg(cx, f, "id")?
                .ok_or("Field \"author\" argument \"id\" of type \"Int!\" is required")?;
            match cx.be.author(id) {
                Some(a) => exec(cx, Node::Author(a), &f.sel).await,
                None => Ok(Value::Null),
            }
        }
        (Node::Author(a), "id") => scalar(f, json!(a.id)),
        (Node::Author(a), "name") => scalar(f, json!(a.name)),
        (Node::Author(a), "born") => scalar(f, json!(a.born)),
        (Node::Author(a), "bio") => scalar(f, json!(a.bio)),
        (Node::Author(a), "books") => {
            let mut bs = if cx.use_loader {
                cx.books.load(a.id).await
            } else {
                cx.be.books_for(a.id)
            }; // <- the N+1 line
            if let Some(l) = int_arg(cx, f, "limit")? {
                bs.truncate(l as usize);
            }
            resolve_list(cx, bs.into_iter().map(Node::Book).collect(), f).await
        }
        (Node::Book(b), "id") => scalar(f, json!(b.id)),
        (Node::Book(b), "title") => scalar(f, json!(b.title)),
        (Node::Book(b), "year") => scalar(f, json!(b.year)),
        (Node::Book(b), "pages") => scalar(f, json!(b.pages)),
        (Node::Book(b), "summary") => scalar(f, json!(b.summary)),
        (Node::Book(b), "author") => {
            let a = if cx.use_loader {
                cx.authors.load(b.author_id).await
            } else {
                cx.be.author(b.author_id)
            };
            match a {
                Some(a) => exec(cx, Node::Author(a), &f.sel).await,
                None => Ok(Value::Null),
            }
        }
        _ => Err(format!(
            "Cannot query field \"{}\" on type \"{tname}\"",
            f.name
        )),
    }
}

async fn run_query(d: Arc<Data>, query: &str, variables: &Value, use_loader: bool) -> Value {
    let doc = match parse(query) {
        Ok(d) => d,
        Err(e) => return json!({"errors": [{"message": e}]}),
    };
    let be = Arc::new(Backend::new(d));
    let mut vars = doc.defaults.clone();
    if let Some(o) = variables.as_object() {
        for (k, v) in o {
            vars.insert(k.clone(), v.clone());
        }
    }
    let (b1, b2) = (be.clone(), be.clone());
    let cx = Ctx {
        be: be.clone(),
        vars,
        use_loader, // loaders are created PER REQUEST: no cross-request cache
        books: Loader::new(move |ids| b1.books_for_many(ids)),
        authors: Loader::new(move |ids| b2.authors_many(ids)),
    };
    let res = exec(&cx, Node::Root, &doc.sel).await;
    let ext = json!({"backend_calls": be.calls.load(SeqCst), "loader_batches": cx.books.batches.load(SeqCst) + cx.authors.batches.load(SeqCst), "operation": doc.name});
    match res {
        Ok(data) => json!({"data": data, "extensions": ext}),
        Err(e) => json!({"data": null, "errors": [{"message": e}], "extensions": ext}),
    }
}

pub(crate) async fn graphql(
    State(d): State<Arc<Data>>,
    headers: HeaderMap,
    body: Bytes,
) -> Json<Value> {
    let Ok(req) = serde_json::from_slice::<Value>(&body) else {
        return Json(json!({"errors": [{"message": "body must be JSON"}]}));
    };
    let use_loader = headers.get("x-dataloader").and_then(|v| v.to_str().ok()) != Some("off");
    Json(
        run_query(
            d,
            req["query"].as_str().unwrap_or(""),
            &req["variables"],
            use_loader,
        )
        .await,
    )
}
