use solution::*;

#[test]
fn lifo_order() {
    check!(
        r#"push 1, 2, 3; pop three"#,
        {
            let s = Stack::new(4);
            s.push(1).unwrap();
            s.push(2).unwrap();
            s.push(3).unwrap();
            (s.pop(), s.pop(), s.pop(), s.pop())
        },
        (Some(3), Some(2), Some(1), None)
    );
}

#[test]
fn full_gives_value_back() {
    check!(
        r#"capacity 2, third push"#,
        {
            let s = Stack::new(2);
            s.push(10).unwrap();
            s.push(20).unwrap();
            s.push(30)
        },
        Err(30)
    );
}

#[test]
fn pop_frees_a_slot() {
    check!(
        r#"fill, pop, push again"#,
        {
            let s = Stack::new(2);
            s.push(1).unwrap();
            s.push(2).unwrap();
            let a = s.pop();
            let ok = s.push(3).is_ok();
            (a, ok, s.pop(), s.pop(), s.pop())
        },
        (Some(2), true, Some(3), Some(1), None)
    );
}

#[test]
fn empty_pop() {
    check!(r#"new stack"#, Stack::new(3).pop(), None);
}

#[test]
fn pack_roundtrip() {
    check!(
        r#"tag and index survive packing"#,
        unpack(pack(7, 9)),
        (7, 9)
    );
}

#[test]
fn miri_values_cross_threads_through_two_slots() {
    // Small enough for Miri, which runs it under many thread schedules and lets a Relaxed load return an
    // older store when nothing orders it: each popped value must be the one pushed into that slot.
    let s = std::sync::Arc::new(Stack::new(2));
    let producer = {
        let s = s.clone();
        std::thread::spawn(move || {
            for v in 1..=6u64 {
                while s.push(v).is_err() {
                    std::thread::yield_now();
                }
            }
        })
    };
    let mut got = Vec::new();
    while got.len() < 6 {
        match s.pop() {
            Some(v) => got.push(v),
            None => std::thread::yield_now(),
        }
    }
    producer.join().unwrap();
    got.sort();
    check!(
        "6 values through a pool of 2 slots, sorted",
        got,
        vec![1, 2, 3, 4, 5, 6]
    );
}
