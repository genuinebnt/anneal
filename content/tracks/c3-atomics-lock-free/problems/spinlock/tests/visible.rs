use solution::*;

#[test]
fn lock_and_read() {
    check!(
        r#"lock a 5"#,
        {
            let l = SpinLock::new(5);
            let g = l.lock();
            let v = *g;
            v
        },
        5
    );
}

#[test]
fn mutate_through_guard() {
    check!(
        r#"add 1 twice"#,
        {
            let l = SpinLock::new(1);
            {
                *l.lock() += 1;
            }
            {
                *l.lock() += 1;
            }
            let v = *l.lock();
            v
        },
        3
    );
}

#[test]
fn try_lock_fails_while_held() {
    check!(
        r#"try_lock while a guard lives"#,
        {
            let l = SpinLock::new(0);
            let g = l.lock();
            let busy = l.try_lock().is_none();
            drop(g);
            let again = l.try_lock().is_some();
            (busy, again)
        },
        (true, true)
    );
}

#[test]
fn drop_releases() {
    check!(
        r#"lock, drop, lock again"#,
        {
            let l = SpinLock::new(String::new());
            l.lock().push('a');
            l.lock().push('b');
            let v = l.lock().clone();
            v
        },
        "ab".to_string()
    );
}

#[test]
fn into_inner() {
    check!(
        r#"value comes back"#,
        SpinLock::new(vec![1, 2]).into_inner(),
        vec![1, 2]
    );
}

#[test]
fn miri_two_threads_share_a_counter() {
    // Small enough for Miri, which runs it again under many thread schedules and reports any data race.
    let l = std::sync::Arc::new(SpinLock::new(0u64));
    let hs: Vec<_> = (0..2)
        .map(|_| {
            let l = l.clone();
            std::thread::spawn(move || {
                for _ in 0..5 {
                    *l.lock() += 1;
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let total = *l.lock();
    check!("2 threads x 5 increments of a plain u64", total, 10);
}
