//! The native functions: print, len, str, num, type, assert, list, push, get, set, pop. Both back ends call them
//! through the same table, with the same arity check.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::value::{Alive, List, NR, NativeFn, Value, stringify, truthy, type_name};
use crate::{MAX_LIST, MAX_OUTPUT};

fn as_list(v: &Value, who: &str) -> Result<Rc<List>, String> {
    match v {
        Value::List(l) => Ok(l.clone()),
        _ => Err(format!("{who}() expects a list as its first argument.")),
    }
}
fn as_index(v: &Value, len: usize) -> Result<usize, String> {
    match v {
        Value::Num(n) if *n >= 0.0 && n.fract() == 0.0 && (*n as usize) < len => Ok(*n as usize),
        _ => Err("Index out of range.".into()),
    }
}
fn n_print(out: &mut String, a: &[Value]) -> NR {
    let text = stringify(&a[0])?;
    if out.len() + text.len() >= MAX_OUTPUT {
        return Err("Output limit exceeded.".into());
    }
    out.push_str(&text);
    out.push('\n');
    Ok(Value::Nil)
}
fn n_len(_: &mut String, a: &[Value]) -> NR {
    match &a[0] {
        Value::Str(s) => Ok(Value::Num(s.chars().count() as f64)),
        Value::List(l) => Ok(Value::Num(l.items.borrow().len() as f64)),
        _ => Err("len() expects a string or a list.".into()),
    }
}
fn n_str(_: &mut String, a: &[Value]) -> NR {
    Ok(Value::Str(Rc::from(stringify(&a[0])?)))
}
fn n_num(_: &mut String, a: &[Value]) -> NR {
    Ok(match &a[0] {
        Value::Num(n) => Value::Num(*n),
        Value::Str(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .map_or(Value::Nil, Value::Num),
        _ => Value::Nil,
    })
}
fn n_type(_: &mut String, a: &[Value]) -> NR {
    Ok(Value::Str(Rc::from(type_name(&a[0]))))
}
fn n_assert(_: &mut String, a: &[Value]) -> NR {
    if truthy(&a[0]) {
        return Ok(Value::Nil);
    }
    Err(match a.get(1) {
        Some(m) => format!("Assertion failed: {}", stringify(m)?),
        None => "Assertion failed.".into(),
    })
}
fn n_list(_: &mut String, _: &[Value]) -> NR {
    Ok(Value::List(Rc::new(List {
        items: RefCell::new(Vec::new()),
        _alive: Alive::new()?,
    })))
}
fn n_push(_: &mut String, a: &[Value]) -> NR {
    let list = as_list(&a[0], "push")?;
    let mut items = list.items.borrow_mut();
    if items.len() >= MAX_LIST {
        return Err("List too long.".into());
    }
    items.push(a[1].clone());
    Ok(Value::Nil)
}
fn n_pop(_: &mut String, a: &[Value]) -> NR {
    let list = as_list(&a[0], "pop")?;
    let last = list.items.borrow_mut().pop();
    Ok(last.unwrap_or(Value::Nil))
}
fn n_get(_: &mut String, a: &[Value]) -> NR {
    let l = as_list(&a[0], "get")?;
    let l = l.items.borrow();
    Ok(l[as_index(&a[1], l.len())?].clone())
}
fn n_set(_: &mut String, a: &[Value]) -> NR {
    let l = as_list(&a[0], "set")?;
    let mut l = l.items.borrow_mut();
    let i = as_index(&a[1], l.len())?;
    l[i] = a[2].clone();
    Ok(Value::Nil)
}
static NATIVES: [NativeFn; 11] = [
    NativeFn {
        name: "print",
        min: 1,
        max: 1,
        f: n_print,
    },
    NativeFn {
        name: "len",
        min: 1,
        max: 1,
        f: n_len,
    },
    NativeFn {
        name: "str",
        min: 1,
        max: 1,
        f: n_str,
    },
    NativeFn {
        name: "num",
        min: 1,
        max: 1,
        f: n_num,
    },
    NativeFn {
        name: "type",
        min: 1,
        max: 1,
        f: n_type,
    },
    NativeFn {
        name: "assert",
        min: 1,
        max: 2,
        f: n_assert,
    },
    NativeFn {
        name: "list",
        min: 0,
        max: 0,
        f: n_list,
    },
    NativeFn {
        name: "push",
        min: 2,
        max: 2,
        f: n_push,
    },
    NativeFn {
        name: "pop",
        min: 1,
        max: 1,
        f: n_pop,
    },
    NativeFn {
        name: "get",
        min: 2,
        max: 2,
        f: n_get,
    },
    NativeFn {
        name: "set",
        min: 3,
        max: 3,
        f: n_set,
    },
];
pub(crate) fn native_globals() -> HashMap<Rc<str>, Value> {
    NATIVES
        .iter()
        .map(|n| (Rc::from(n.name), Value::Native(n)))
        .collect()
}
pub(crate) fn check_native_arity(n: &NativeFn, argc: usize) -> Result<(), String> {
    if argc >= n.min && argc <= n.max {
        Ok(())
    } else if n.min == n.max {
        Err(format!("Expected {} arguments but got {argc}.", n.min))
    } else {
        Err(format!(
            "Expected {} to {} arguments but got {argc}.",
            n.min, n.max
        ))
    }
}
