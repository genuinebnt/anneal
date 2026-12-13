//! JSON-RPC 2.0 on `POST /rpc`. A request has `jsonrpc`, `method`, maybe `params` (array or object) and maybe `id`.
//! No `id` means a notification: it gets no response, even on error, and a batch of only notifications is answered
//! with 204 and no body. The error codes are the specification's: -32700 parse, -32600 invalid request, -32601
//! method not found, -32602 invalid params, -32603 internal.

use axum::body::{Body, Bytes};
use axum::response::Response;
use serde_json::{Value, json};
fn rpc_err(id: Value, code: i64, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "error": {"code": code, "message": msg}, "id": id})
}
fn dispatch(method: &str, params: Option<&Value>) -> Result<Value, (i64, &'static str)> {
    let nums = |p: Option<&Value>| -> Option<Vec<f64>> {
        p?.as_array()?.iter().map(Value::as_f64).collect()
    };
    match method {
        "subtract" => {
            let (a, b) = match params {
                Some(Value::Array(_)) => {
                    let n = nums(params).ok_or((-32602, "Invalid params"))?;
                    if n.len() != 2 {
                        return Err((-32602, "Invalid params"));
                    }
                    (n[0], n[1])
                }
                Some(Value::Object(o)) => (
                    o.get("minuend")
                        .and_then(Value::as_f64)
                        .ok_or((-32602, "Invalid params"))?,
                    o.get("subtrahend")
                        .and_then(Value::as_f64)
                        .ok_or((-32602, "Invalid params"))?,
                ),
                _ => return Err((-32602, "Invalid params")),
            };
            Ok(json!((a - b) as i64))
        }
        "sum" => Ok(json!(
            nums(params)
                .ok_or((-32602, "Invalid params"))?
                .iter()
                .sum::<f64>() as i64
        )),
        "get_data" => Ok(json!(["hello", 5])),
        "update" | "notify_hello" | "notify_sum" => Ok(Value::Null),
        "crash" => Err((-32603, "Internal error")),
        _ => Err((-32601, "Method not found")),
    }
}
fn handle_one(v: &Value) -> Option<Value> {
    let Some(o) = v.as_object() else {
        return Some(rpc_err(Value::Null, -32600, "Invalid Request"));
    };
    let id = o.get("id").cloned();
    let id_ok = matches!(
        id,
        None | Some(Value::Null) | Some(Value::String(_)) | Some(Value::Number(_))
    );
    let params_ok = matches!(
        o.get("params"),
        None | Some(Value::Array(_)) | Some(Value::Object(_))
    );
    let method = o.get("method").and_then(Value::as_str);
    if o.get("jsonrpc") != Some(&json!("2.0")) || method.is_none() || !params_ok || !id_ok {
        return Some(rpc_err(
            if id_ok {
                id.unwrap_or(Value::Null)
            } else {
                Value::Null
            },
            -32600,
            "Invalid Request",
        ));
    }
    let res = dispatch(method.unwrap(), o.get("params"));
    let id = id?; // no "id" member => notification => no response, even on error
    Some(match res {
        Ok(r) => json!({"jsonrpc": "2.0", "result": r, "id": id}),
        Err((c, m)) => rpc_err(id, c, m),
    })
}
pub(crate) async fn rpc(body: Bytes) -> Response {
    let reply = match serde_json::from_slice::<Value>(&body) {
        Err(_) => Some(rpc_err(Value::Null, -32700, "Parse error")),
        Ok(Value::Array(a)) if a.is_empty() => {
            Some(rpc_err(Value::Null, -32600, "Invalid Request"))
        }
        Ok(Value::Array(a)) => {
            let r: Vec<Value> = a.iter().filter_map(handle_one).collect();
            if r.is_empty() {
                None
            } else {
                Some(Value::Array(r))
            }
        }
        Ok(v) => handle_one(&v),
    };
    match reply {
        Some(v) => Response::builder()
            .status(200)
            .header("content-type", "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => Response::builder().status(204).body(Body::empty()).unwrap(), // nothing to say: notifications only
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_gets_no_answer_even_on_error() {
        assert_eq!(
            handle_one(&json!({"jsonrpc": "2.0", "method": "nope"})),
            None
        );
        let call = json!({"jsonrpc": "2.0", "method": "sum", "params": [1, 2], "id": 7});
        assert_eq!(
            handle_one(&call),
            Some(json!({"jsonrpc": "2.0", "result": 3, "id": 7}))
        );
    }

    #[test]
    fn an_id_must_be_a_string_a_number_or_null() {
        let bad = json!({"jsonrpc": "2.0", "method": "sum", "params": [1], "id": [1]});
        assert_eq!(handle_one(&bad).unwrap()["error"]["code"], -32600);
        let old = json!({"jsonrpc": "1.0", "method": "sum", "params": [1], "id": 1});
        assert_eq!(
            handle_one(&old).unwrap()["id"],
            1,
            "the id is echoed when it is valid"
        );
        assert_eq!(
            dispatch("sum", Some(&json!(["x"]))),
            Err((-32602, "Invalid params"))
        );
    }
}
