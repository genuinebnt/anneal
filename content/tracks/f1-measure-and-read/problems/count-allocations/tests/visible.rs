use solution::*;

#[test]
fn vec_new_does_not_allocate() {
    let (_, n) = measure(|| Vec::<u8>::new());
    check!(
        r#"measure(|| Vec::<u8>::new())"#,
        n,
        Allocs { count: 0, bytes: 0 }
    );
}

#[test]
fn with_capacity_is_one_allocation() {
    let (_, n) = measure(|| Vec::<u64>::with_capacity(10));
    check!(
        r#"measure(|| Vec::<u64>::with_capacity(10))"#,
        n,
        Allocs {
            count: 1,
            bytes: 80
        }
    );
}

#[test]
fn box_counts_its_size() {
    let (_, n) = measure(|| Box::new([7u8; 100]));
    check!(
        r#"measure(|| Box::new([0u8; 100]))"#,
        n,
        Allocs {
            count: 1,
            bytes: 100
        }
    );
}

#[test]
fn a_string_copy_is_one_allocation() {
    let (_, n) = measure(|| String::from("hello"));
    check!(
        r#"measure(|| String::from("hello"))"#,
        n,
        Allocs { count: 1, bytes: 5 }
    );
}

#[test]
fn the_result_comes_back() {
    let (r, n) = measure(|| 6 * 7);
    check!(r#"measure(|| 6 * 7)"#, (r, n.count), (42, 0));
}

#[test]
fn allocations_outside_are_not_counted() {
    let keep: Vec<Box<u64>> = (0..1000).map(Box::new).collect();
    let (_, n) = measure(|| ());
    drop(keep);
    check!(r#"1000 allocations before an empty measure"#, n.count, 0);
}
