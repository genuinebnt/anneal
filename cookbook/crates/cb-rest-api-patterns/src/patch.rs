//! PATCH formats, written by hand: JSON Merge Patch (RFC 7396) and JSON Patch (RFC 6902) over JSON Pointers (RFC 6901).
//!
//! A JSON Patch runs on a COPY of the document: the caller commits it only when every operation succeeded. It is limited
//! in operations, growth and nesting depth, because a few `copy` operations could otherwise double the document until
//! memory runs out, or nest it until the stack overflows.

use serde_json::{Value, json};

pub fn merge_patch(target: &mut Value, patch: &Value) {
    if let Value::Object(p) = patch {
        if !target.is_object() {
            *target = json!({});
        }
        let t = target.as_object_mut().unwrap();
        for (k, v) in p {
            if v.is_null() {
                t.remove(k);
            } else {
                merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
    } else {
        *target = patch.clone();
    }
}

fn unescape(s: &str) -> String {
    s.replace("~1", "/").replace("~0", "~")
}
fn split_ptr(p: &str) -> Result<(String, String), String> {
    if p.is_empty() {
        return Ok((String::new(), String::new()));
    }
    if !p.starts_with('/') {
        return Err(format!("invalid pointer `{p}`"));
    }
    let i = p.rfind('/').unwrap();
    Ok((p[..i].to_string(), unescape(&p[i + 1..])))
}
/// RFC 6901: digits only, without a leading zero (`str::parse` alone would also take `+1` and `01`).
fn array_index(s: &str) -> Result<usize, String> {
    let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match s.parse() {
        Ok(i) if digits && (s == "0" || !s.starts_with('0')) => Ok(i),
        _ => Err(format!("bad array index `{s}`")),
    }
}
fn ptr_add(doc: &mut Value, path: &str, v: Value) -> Result<(), String> {
    if path.is_empty() {
        *doc = v;
        return Ok(());
    }
    let (parent, last) = split_ptr(path)?;
    match doc
        .pointer_mut(&parent)
        .ok_or(format!("parent of `{path}` does not exist"))?
    {
        Value::Object(m) => {
            m.insert(last, v);
            Ok(())
        }
        Value::Array(a) => {
            if last == "-" {
                a.push(v);
                return Ok(());
            }
            let i = array_index(&last)?;
            if i > a.len() {
                return Err(format!("index {i} out of range"));
            }
            a.insert(i, v);
            Ok(())
        }
        _ => Err(format!("parent of `{path}` is a scalar")),
    }
}
fn ptr_remove(doc: &mut Value, path: &str) -> Result<Value, String> {
    if path.is_empty() {
        return Err("the whole document cannot be removed".into());
    }
    let (parent, last) = split_ptr(path)?;
    match doc
        .pointer_mut(&parent)
        .ok_or(format!("parent of `{path}` does not exist"))?
    {
        Value::Object(m) => m.remove(&last).ok_or(format!("`{path}` does not exist")),
        Value::Array(a) => {
            let i = array_index(&last)?;
            if i >= a.len() {
                return Err(format!("index {i} out of range"));
            }
            Ok(a.remove(i))
        }
        _ => Err(format!("parent of `{path}` is a scalar")),
    }
}
pub const MAX_PATCH_OPS: usize = 32;
pub const MAX_PATCH_GROWTH: usize = 64 * 1024; // bytes of JSON
pub const MAX_DOC_DEPTH: usize = 32;

/// True if arrays and objects are nested at most `left` deep. It recurses no deeper than that, so any input is safe.
fn within_depth(v: &Value, left: usize) -> bool {
    match v {
        Value::Array(a) => left > 0 && a.iter().all(|x| within_depth(x, left - 1)),
        Value::Object(m) => left > 0 && m.values().all(|x| within_depth(x, left - 1)),
        _ => true,
    }
}

/// Apply every operation to a COPY; the caller only commits on Ok (all-or-nothing).
pub fn json_patch(doc: &Value, ops: &Value) -> Result<Value, (usize, String)> {
    let mut d = doc.clone();
    let ops = ops
        .as_array()
        .ok_or((0, "patch must be an array".to_string()))?;
    if ops.len() > MAX_PATCH_OPS {
        return Err((0, format!("more than {MAX_PATCH_OPS} operations")));
    }
    // checked after every operation: one `copy` can at most double the document before it is caught
    let max_len = doc.to_string().len() + MAX_PATCH_GROWTH;
    for (i, op) in ops.iter().enumerate() {
        let e = |m: String| (i, m);
        let s = |k: &str| op.get(k).and_then(Value::as_str).map(str::to_string);
        let path = s("path").ok_or(e("missing `path`".into()))?;
        match s("op").as_deref() {
            Some("add") => ptr_add(
                &mut d,
                &path,
                op.get("value")
                    .cloned()
                    .ok_or(e("missing `value`".into()))?,
            )
            .map_err(e)?,
            Some("remove") => {
                ptr_remove(&mut d, &path).map_err(e)?;
            }
            Some("replace") => {
                let v = op
                    .get("value")
                    .cloned()
                    .ok_or(e("missing `value`".into()))?;
                *d.pointer_mut(&path)
                    .ok_or(e(format!("`{path}` does not exist")))? = v;
            }
            Some("move") => {
                let from = s("from").ok_or(e("missing `from`".into()))?;
                // after the removal an array index would name the NEXT element, so this must be refused up front
                if path.starts_with(&format!("{from}/")) {
                    return Err(e("cannot move a value into itself".into()));
                }
                let v = ptr_remove(&mut d, &from).map_err(e)?;
                ptr_add(&mut d, &path, v).map_err(e)?;
            }
            Some("copy") => {
                let from = s("from").ok_or(e("missing `from`".into()))?;
                let v = d
                    .pointer(&from)
                    .cloned()
                    .ok_or(e(format!("`{from}` does not exist")))?;
                ptr_add(&mut d, &path, v).map_err(e)?;
            }
            Some("test") => {
                // without this, a missing value and a missing target would compare equal
                let want = op.get("value").ok_or(e("missing `value`".into()))?;
                if d.pointer(&path) != Some(want) {
                    return Err(e(format!("test failed at `{path}`")));
                }
            }
            other => return Err(e(format!("unknown op {other:?}"))),
        }
        // depth first: writing out (like cloning and comparing) recurses once per level. One operation on a document within
        // the limit at most adds a request value (serde_json parses at most 128 levels) or doubles the depth.
        if !within_depth(&d, MAX_DOC_DEPTH) {
            return Err(e("the document is nested too deeply".into()));
        }
        if d.to_string().len() > max_len {
            return Err(e("the document grew too much".into()));
        }
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_indexes_are_digits_without_a_leading_zero() {
        assert_eq!(array_index("0"), Ok(0));
        assert_eq!(array_index("12"), Ok(12));
        for bad in ["", "01", "+1", "-1", "1.0", " 1"] {
            assert!(array_index(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn pointers_unescape_tilde_one_then_tilde_zero() {
        assert_eq!(
            split_ptr("/a~1b/m~0n").unwrap(),
            ("/a~1b".into(), "m~n".into())
        );
        assert!(split_ptr("no-slash").is_err());
    }

    #[test]
    fn a_move_into_its_own_child_is_refused() {
        let doc = json!({"a": {"b": 1}});
        let r = json_patch(
            &doc,
            &json!([{"op": "move", "from": "/a", "path": "/a/b/c"}]),
        );
        assert_eq!(r.unwrap_err().1, "cannot move a value into itself");
    }

    #[test]
    fn copying_a_value_into_itself_hits_the_depth_limit() {
        let mut ops = vec![json!({"op": "add", "path": "/x", "value": [[]]})];
        let mut levels = 2;
        for _ in 0..6 {
            ops.push(json!({"op": "copy", "from": "/x", "path": format!("/x{}/-", "/0".repeat(levels - 1))}));
            levels *= 2;
        }
        let r = json_patch(&json!({}), &Value::Array(ops));
        assert_eq!(r.unwrap_err().1, "the document is nested too deeply");
    }
}
