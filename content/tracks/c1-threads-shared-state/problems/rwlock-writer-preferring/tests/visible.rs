use solution::*;

#[test]
fn many_readers_at_once() {
    check!(
        r#"three read guards together"#,
        {
            let l = RwLock::new(5);
            let a = l.read();
            let b = l.read();
            let c = l.read();
            *a + *b + *c
        },
        15
    );
}

#[test]
fn writer_excludes_readers() {
    check!(
        r#"write guard alive: try_read and try_write fail"#,
        {
            let l = RwLock::new(0);
            let w = l.write();
            let r = (l.try_read().is_none(), l.try_write().is_none());
            drop(w);
            r
        },
        (true, true)
    );
}

#[test]
fn readers_exclude_writer() {
    check!(
        r#"read guard alive: try_write fails, try_read works"#,
        {
            let l = RwLock::new(0);
            let r = l.read();
            let out = (l.try_write().is_none(), l.try_read().is_some());
            drop(r);
            out
        },
        (true, true)
    );
}

#[test]
fn write_then_read() {
    check!(
        r#"mutation is visible"#,
        {
            let l = RwLock::new(vec![1]);
            l.write().push(2);
            let v = l.read().clone();
            v
        },
        vec![1, 2]
    );
}

#[test]
fn released_on_drop() {
    check!(
        r#"all guards dropped"#,
        {
            let l = RwLock::new(1);
            {
                let _a = l.read();
                let _b = l.read();
            }
            {
                let mut w = l.write();
                *w += 1;
            }
            let v = *l.read();
            v
        },
        2
    );
}

#[test]
fn miri_writer_and_reader_threads() {
    // Small enough for Miri, which runs it under many thread schedules and reports any data race or any
    // reference that breaks the aliasing rules.
    let l = std::sync::Arc::new(RwLock::new(Vec::new()));
    let writer = {
        let l = l.clone();
        std::thread::spawn(move || {
            for i in 0..3 {
                l.write().push(i);
            }
        })
    };
    let reader = {
        let l = l.clone();
        std::thread::spawn(move || {
            let mut longest = 0;
            while longest < 3 {
                longest = longest.max(l.read().len());
                std::thread::yield_now();
            }
            longest
        })
    };
    writer.join().unwrap();
    let seen = reader.join().unwrap();
    // Two threads read at once, each holding a reference into the value.
    let readers: Vec<_> = (0..2)
        .map(|_| {
            let l = l.clone();
            std::thread::spawn(move || {
                let g = l.read();
                let v: &Vec<i32> = &g;
                std::thread::yield_now();
                v.iter().sum::<i32>()
            })
        })
        .collect();
    let sums: Vec<i32> = readers.into_iter().map(|h| h.join().unwrap()).collect();
    check!(
        "a writer pushes 0, 1, 2 while a reader watches; then two readers at once",
        (seen, sums),
        (3, vec![3, 3])
    );
}
