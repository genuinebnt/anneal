//! The input language: a small table of types (finite integers and algebraic data types), values, patterns with
//! bindings, ranges and or-patterns, and arms with an optional guard.

// ---------------------------------------------------------------- types, values, patterns

/// A type is an index into `TYPES`: either a finite integer type or an algebraic data type.
pub(crate) type TyId = usize;
pub(crate) enum TyDef {
    /// an integer type with the inclusive domain lo..=hi
    Int(i64, i64),
    /// constructors: (name, argument types). Constructor 0 is never recursive, so every type has a small value.
    Adt(&'static [(&'static str, &'static [TyId])]),
}
pub(crate) const BOOL: TyId = 0;
pub(crate) const RGB: TyId = 1;
pub(crate) const INT: TyId = 2;
pub(crate) const OPT: TyId = 3;
pub(crate) const LIST: TyId = 4;
pub(crate) const PAIR: TyId = 5;
pub(crate) const TREE: TyId = 6;
pub(crate) const BYTE: TyId = 7;
pub(crate) const TYPES: &[TyDef] = &[
    TyDef::Adt(&[("F", &[]), ("T", &[])]),
    TyDef::Adt(&[("Red", &[]), ("Green", &[]), ("Blue", &[])]),
    TyDef::Int(0, 7),
    TyDef::Adt(&[("None", &[]), ("Some", &[RGB])]),
    TyDef::Adt(&[("Nil", &[]), ("Cons", &[BOOL, LIST])]),
    TyDef::Adt(&[("Pair", &[OPT, INT])]),
    TyDef::Adt(&[("Leaf", &[]), ("Node", &[TREE, BOOL, TREE])]),
    TyDef::Int(0, 255),
];
pub(crate) fn ctors(t: TyId) -> &'static [(&'static str, &'static [TyId])] {
    match &TYPES[t] {
        TyDef::Adt(c) => c,
        TyDef::Int(..) => panic!("type {t} is an integer type"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    C(usize, Vec<Value>),
    I(i64),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pat {
    Wild,
    /// binds the matched value to a variable number
    Bind(usize),
    Ctor(usize, Vec<Pat>),
    /// inclusive; a literal is lo == hi
    Range(i64, i64),
    Or(Vec<Pat>),
}

/// A guard is an arbitrary but deterministic predicate of the arm's bindings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Guard {
    pub(crate) salt: u64,
}
pub(crate) type Bindings = Vec<(usize, Value)>;
impl Guard {
    pub(crate) fn holds(self, b: &Bindings) -> bool {
        fn mix(h: u64, v: &Value) -> u64 {
            match v {
                Value::I(k) => h.wrapping_mul(31).wrapping_add(*k as u64 + 1),
                Value::C(c, a) => a
                    .iter()
                    .fold(h.wrapping_mul(37).wrapping_add(*c as u64 + 1), mix),
            }
        }
        let mut sorted: Vec<&(usize, Value)> = b.iter().collect();
        sorted.sort_by_key(|x| x.0); // the order in which a matcher found the bindings must not matter
        (sorted.iter().fold(self.salt, |h, (_, v)| mix(h, v)) >> 1) % 3 != 0
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Arm {
    pub(crate) pat: Pat,
    pub(crate) guard: Option<Guard>,
}
pub(crate) type Outcome = Option<(usize, Bindings)>;
pub(crate) fn sorted(o: Outcome) -> Outcome {
    o.map(|(a, mut b)| {
        b.sort_by_key(|x| x.0);
        (a, b)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guard_ignores_the_order_bindings_were_found_in() {
        let (a, b) = ((1, Value::I(4)), (2, Value::C(1, vec![])));
        for salt in 0..50 {
            let g = Guard { salt };
            assert_eq!(
                g.holds(&vec![a.clone(), b.clone()]),
                g.holds(&vec![b.clone(), a.clone()])
            );
        }
    }

    #[test]
    fn constructor_zero_is_never_recursive() {
        // so every type has a small value, and the brute-force universe at depth 0 is never empty
        for (t, def) in TYPES.iter().enumerate() {
            if let TyDef::Adt(_) = def {
                assert!(!ctors(t)[0].1.contains(&t), "type {t}");
            }
        }
    }
}
