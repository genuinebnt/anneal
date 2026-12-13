//! Terms, the one data type every section shares. A term is a variable (`V(n)`, numbered) or a function symbol
//! applied to arguments (`F(name, args)`); a constant is a symbol with no arguments. Lists are `cons`/`nil` and
//! numbers are symbols too. Also the helpers to build, rename apart (`shift`) and print terms.

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum T {
    V(usize),
    F(String, Vec<T>),
}
use T::{F, V};
pub(crate) fn atom(s: &str) -> T {
    F(s.into(), vec![])
}
pub(crate) fn app(s: &str, a: Vec<T>) -> T {
    F(s.into(), a)
}
pub(crate) fn nil() -> T {
    atom("[]")
}
pub(crate) fn cons(h: T, t: T) -> T {
    app(".", vec![h, t])
}
pub(crate) fn list(items: Vec<T>) -> T {
    items.into_iter().rev().fold(nil(), |t, h| cons(h, t))
}
pub(crate) fn num(n: i64) -> T {
    atom(&n.to_string())
}
pub(crate) fn vars_of(t: &T, out: &mut Vec<usize>) {
    match t {
        V(v) => {
            if !out.contains(v) {
                out.push(*v)
            }
        }
        F(_, a) => a.iter().for_each(|x| vars_of(x, out)),
    }
}
pub(crate) fn shift(t: &T, off: usize) -> T {
    match t {
        V(v) => V(v + off),
        F(f, a) => F(f.clone(), a.iter().map(|x| shift(x, off)).collect()),
    }
}
pub(crate) fn show(t: &T) -> String {
    match t {
        V(v) => format!("_{v}"),
        F(f, a) if f == "." && a.len() == 2 => {
            let mut s = String::from("[");
            let mut cur = &a[1];
            s += &show(&a[0]);
            loop {
                match cur {
                    F(g, b) if g == "." && b.len() == 2 => {
                        s += &format!(",{}", show(&b[0]));
                        cur = &b[1];
                    }
                    F(g, _) if g == "[]" => break,
                    other => {
                        s += &format!("|{}", show(other));
                        break;
                    }
                }
            }
            s + "]"
        }
        F(f, a) if a.is_empty() => f.clone(),
        F(f, a) => format!("{f}({})", a.iter().map(show).collect::<Vec<_>>().join(",")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_print_in_list_syntax() {
        assert_eq!(show(&list(vec![atom("a"), num(2)])), "[a,2]");
        assert_eq!(show(&cons(atom("a"), V(0))), "[a|_0]");
        assert_eq!(show(&app("f", vec![V(1), nil()])), "f(_1,[])");
    }

    #[test]
    fn shift_renames_every_variable_apart() {
        assert_eq!(show(&shift(&app("f", vec![V(0), V(2)]), 10)), "f(_10,_12)");
    }
}
