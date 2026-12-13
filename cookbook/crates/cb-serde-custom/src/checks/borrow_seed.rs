//! Layers 3 and 4: borrowed fields point inside the input buffer, and seeds intern strings and check a schema.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use serde::de::DeserializeSeed;

use crate::attributes::Server;
use crate::borrow_seed::{InternList, Interner, Msg, Rows, within};

pub fn borrowed_demo() {
    let input = r#"{"from":"alice","subject":"hello world","to":["bob","carol"]}"#;
    let m: Msg = serde_json::from_str(input).unwrap();
    assert!(within(m.from, input) && matches!(m.subject, Cow::Borrowed(s) if within(s, input)));
    assert!(
        m.to.iter().all(|t| within(t, input)),
        "no byte of the payload was copied"
    );
    // an escape forces a copy: Cow falls back to Owned, which is exactly why it exists
    let escaped = r#"{"from":"alice","subject":"line1\nline2","to":[]}"#;
    let m: Msg = serde_json::from_str(escaped).unwrap();
    assert!(matches!(m.subject, Cow::Owned(_)) && m.subject == "line1\nline2");
    // but &str cannot fall back: the error message names the problem
    let e = serde_json::from_str::<Msg>(r#"{"from":"a\tb","subject":"s","to":[]}"#)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("invalid type: string \"a\\tb\", expected a borrowed string"),
        "{e}"
    );
    // from_reader / from_value cannot lend: DeserializeOwned means "no borrowing from the input"
    fn needs_owned<T: serde::de::DeserializeOwned>() {}
    needs_owned::<Server>();
    println!(
        "3. borrowed: from/to/subject point inside the input buffer; escapes degrade to Owned"
    );
}

pub fn seed_demo() {
    let interner = Interner(RefCell::new(HashSet::new()));
    let mut de = serde_json::Deserializer::from_str(r#"["us","eu","us","us","eu"]"#);
    let v = InternList(&interner).deserialize(&mut de).unwrap();
    de.end().unwrap();
    assert!(Rc::ptr_eq(&v[0], &v[2]) && Rc::ptr_eq(&v[0], &v[3]) && Rc::ptr_eq(&v[1], &v[4]));
    assert_eq!(interner.0.borrow().len(), 2, "5 strings, 2 allocations");
    let mut de = serde_json::Deserializer::from_str("[[1,2],[3,4]]");
    assert_eq!(
        Rows { cols: 2 }.deserialize(&mut de).unwrap(),
        vec![vec![1.0, 2.0], vec![3.0, 4.0]]
    );
    let mut de = serde_json::Deserializer::from_str("[[1,2],[3]]");
    let e = Rows { cols: 2 }
        .deserialize(&mut de)
        .unwrap_err()
        .to_string();
    assert!(e.contains("row 1 has 1 columns, schema says 2"), "{e}");
    println!(
        "4. seeds: 5 strings interned into {} allocations; schema error: {e}",
        interner.0.borrow().len()
    );
}
