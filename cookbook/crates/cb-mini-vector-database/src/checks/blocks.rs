//! The building blocks on their own: bitmaps against `BTreeSet`, the filter printer and parser, and recovery from
//! a log cut at every byte.

use std::collections::BTreeSet;

use crate::bitmap::Bitmap;
use crate::checks::support::{Logical, logical, random_filter, random_meta, test_schema};
use crate::config::Config;
use crate::db::{Db, Disk};
use crate::error::DbError;
use crate::filter::{CmpOp, Filter};
use crate::filter_parser::Parser;
use crate::schema::{Meta, Metric, Value};
use crate::util::Rng;

// ============================================================ verification: building blocks ============================================================
pub fn test_bitmap(rng: &mut Rng) {
    for _ in 0..500 {
        let n = rng.below(200);
        let mk = |rng: &mut Rng| {
            let s: BTreeSet<usize> = (0..n).filter(|_| rng.chance(0.4)).collect();
            let mut b = Bitmap::empty(n);
            s.iter().for_each(|&i| b.set(i));
            (b, s)
        };
        let ((a, sa), (b, sb)) = (mk(rng), mk(rng));
        let check = |x: &Bitmap, s: BTreeSet<usize>| {
            assert!(
                x.iter().eq(s.iter().copied())
                    && x.count() == s.len()
                    && (0..n + 3).all(|i| x.get(i) == s.contains(&i))
            )
        };
        let (mut and, mut or, mut diff, mut not) = (a.clone(), a.clone(), a.clone(), a.clone());
        and.and_assign(&b);
        or.or_assign(&b);
        diff.andnot_assign(&b);
        not.not_assign();
        check(&and, &sa & &sb);
        check(&or, &sa | &sb);
        check(&diff, &sa - &sb);
        check(&not, (0..n).filter(|i| !sa.contains(i)).collect());
        check(&Bitmap::full(n), (0..n).collect());
    }
}

pub fn test_filter_language(rng: &mut Rng) {
    let schema = test_schema(2, Metric::L2);
    for _ in 0..3000 {
        let f = random_filter(rng, 0);
        f.type_check(&schema).unwrap();
        let text = f.to_string();
        assert_eq!(
            Parser::parse(&text).as_ref(),
            Ok(&f),
            "round trip of {text}"
        );
    }
    // precedence: or < and < not
    let eq = |n: i64| Filter::Cmp("price".into(), CmpOp::Eq, Value::Int(n));
    assert_eq!(
        Parser::parse("price = 1 or not price = 2 and price = 3"),
        Ok(Filter::Or(vec![
            eq(1),
            Filter::And(vec![Filter::Not(Box::new(eq(2))), eq(3)])
        ]))
    );
    for text in [
        "",
        "price",
        "price =",
        "price == 1",
        "(price = 1",
        "price = 1)",
        "price in",
        "price in [1,",
        "price in 1..\"a\"",
        "and = 1",
        "price = 99999999999999999999",
        "cat = \"open",
        "price ~ 1",
        "price = 1 price = 2",
        "é = 1",
    ] {
        assert!(
            matches!(Parser::parse(text), Err(DbError::FilterSyntax { .. })),
            "should be a syntax error: {text:?}"
        );
    }
    for text in [
        "nope = 1",
        "price = \"a\"",
        "live > true",
        "title = \"x\"",
        "cat in 1..2",
        "cat in [1]",
    ] {
        assert!(
            matches!(
                Parser::parse(text).unwrap().type_check(&schema),
                Err(DbError::Schema(_))
            ),
            "should be a type error: {text}"
        );
    }
    for deep in ["(".repeat(100_000), "not ".repeat(100_000)] {
        assert!(
            Parser::parse(&deep).is_err(),
            "deep nesting must fail cleanly, not overflow the stack"
        );
    }
    let long = vec!["price = 1"; 20_000].join(" and ");
    assert!(
        Parser::parse(&long)
            .unwrap()
            .matches(&Meta::from([("price".into(), Value::Int(1))]))
    );
    // random input must never panic
    let alphabet: Vec<char> = "abcinot ()[],.=!<>\"\\-0123456789é".chars().collect();
    for _ in 0..5000 {
        let s: String = (0..rng.below(30))
            .map(|_| alphabet[rng.below(alphabet.len())])
            .collect();
        let _ = Parser::parse(&s);
    }
}

pub fn test_wal_cuts(rng: &mut Rng) {
    let cfg = Config {
        flush_at: 6,
        flat_threshold: 4,
        max_segments: 2,
        ..Config::default()
    };
    let db = Db::new(cfg.clone());
    // (wal length after the acknowledgement, state at that moment)
    let mut acked: Vec<(usize, Logical)> = vec![(0, Logical::new())];
    let mark = |db: &Db, acked: &mut Vec<(usize, Logical)>| {
        let len = db.inner.read().unwrap().disk.wal.len();
        acked.push((len, logical(db)));
    };
    db.create_collection("c", test_schema(3, Metric::L2))
        .unwrap();
    mark(&db, &mut acked);
    for _ in 0..40 {
        let id = rng.below(12) as u64;
        if rng.chance(0.25) {
            db.delete("c", id).unwrap();
        } else {
            db.upsert(
                "c",
                id,
                &[rng.gauss(), rng.gauss(), rng.gauss()],
                random_meta(rng),
            )
            .unwrap();
        }
        mark(&db, &mut acked);
    }
    let wal = db.into_disk().wal;
    for cut in 0..=wal.len() {
        let back = Db::open(
            Disk {
                snapshot: None,
                wal: wal[..cut].to_vec(),
            },
            cfg.clone(),
        )
        .unwrap_or_else(|e| panic!("cut at {cut}: {e}"));
        let want = &acked.iter().rev().find(|a| a.0 <= cut).unwrap().1;
        assert_eq!(
            &logical(&back),
            want,
            "cut at byte {cut} must give exactly the acknowledged prefix"
        );
        let kept = back.into_disk().wal.len();
        assert!(
            kept <= cut && acked.iter().any(|a| a.0 == kept),
            "the torn tail must be removed"
        );
    }
    // a damaged payload byte in the FIRST frame, with history after it, is not a torn tail
    let mut bad = wal.clone();
    bad[12] ^= 1;
    assert_eq!(
        Db::open(
            Disk {
                snapshot: None,
                wal: bad
            },
            cfg
        )
        .err(),
        Some(DbError::Corrupt(
            "checksum mismatch in the middle of the wal"
        ))
    );
    println!(
        "wal: recovery checked at all {} cut points ({} acknowledged states); mid-log damage reported",
        wal.len() + 1,
        acked.len()
    );
}
