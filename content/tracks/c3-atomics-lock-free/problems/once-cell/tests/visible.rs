use solution::*;

#[test]
fn empty_get() {
    check!(r#"fresh cell"#, Once::<u32>::new().get().copied(), None);
}

#[test]
fn init_then_get() {
    check!(
        r#"get_or_init(|| 5), then get"#,
        {
            let c = Once::new();
            let a = *c.get_or_init(|| 5);
            (a, c.get().copied())
        },
        (5, Some(5))
    );
}

#[test]
fn second_init_ignored() {
    check!(
        r#"get_or_init(|| 1), get_or_init(|| 2)"#,
        {
            let c = Once::new();
            c.get_or_init(|| 1);
            *c.get_or_init(|| 2)
        },
        1
    );
}

#[test]
fn same_reference() {
    check!(
        r#"two calls return the same address"#,
        {
            let c = Once::new();
            let a = c.get_or_init(|| String::from("x")) as *const String;
            let b = c.get_or_init(|| String::from("y")) as *const String;
            a == b
        },
        true
    );
}

#[test]
fn into_inner() {
    check!(
        r#"init, into_inner; and an empty one"#,
        {
            let c = Once::new();
            c.get_or_init(|| "v".to_string());
            (c.into_inner(), Once::<u8>::new().into_inner())
        },
        (Some("v".to_string()), None)
    );
}

#[test]
fn miri_racers_share_one_value() {
    // Small enough for Miri, which runs it again under many thread schedules and reports any data race.
    let c = std::sync::Arc::new(Once::new());
    let hs: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|s| {
            let c = c.clone();
            std::thread::spawn(move || c.get_or_init(|| s.to_string()).clone())
        })
        .collect();
    let got: Vec<String> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    let stored = c.get().cloned().unwrap();
    check!(
        "two threads race get_or_init, one storing a and one b",
        got.iter().all(|g| *g == stored),
        true
    );
}
