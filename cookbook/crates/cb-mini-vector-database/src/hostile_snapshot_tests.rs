//! Snapshots that pass the checksum. The checksum catches accidents, but a buggy or hostile writer can produce a file with a
//! correct checksum and wrong structure. `Db::restore` must answer with an error (or a valid database), never panic or loop.
use crate::{Config, Db, execute};
use std::panic::{AssertUnwindSafe, catch_unwind};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn db() -> Db {
    let db = Db::new(Config::default());
    assert_eq!(execute(&db, "CREATE v dim=4 metric=l2 fields=tag:keyword,n:int"), "+OK");
    for i in 0..400u32 {
        let (a, b) = ((i % 13) as f32, (i % 7) as f32);
        let line = format!("INSERT v {i} [{a},{b},{},{}] tag=\"t{}\" n={i}", a * b, i % 5, i % 3);
        assert_eq!(execute(&db, &line), "+OK", "{line}");
    }
    assert!(execute(&db, "FLUSH v").starts_with(':'));
    db
}

#[test]
fn bytes_that_pass_the_checksum_never_panic_restore() {
    let d = db();
    let good = d.snapshot_bytes().unwrap();
    assert!(Db::restore(&good, Config::default()).is_ok());
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let (mut ok, mut err) = (0, 0);
    for _ in 0..3000 {
        let mut b = good.clone();
        let body = b.len() - 4;
        for _ in 0..1 + next() % 3 {
            let at = (next() as usize) % body;
            b[at] = next() as u8;
        }
        let crc = crc32(&b[..body]);
        let n = b.len();
        b[n - 4..].copy_from_slice(&crc.to_le_bytes());
        match catch_unwind(AssertUnwindSafe(|| {
            // a restored database must also be usable, not just constructible
            Db::restore(&b, Config::default()).map(|db| {
                let _ = execute(&db, "SEARCH v [1,1,1,1] TOP 5");
                let _ = execute(&db, "COUNT v");
            })
        })) {
            Ok(Ok(())) => ok += 1,
            Ok(Err(_)) => err += 1,
            Err(_) => panic!("restore or the first queries panicked"),
        }
    }
    println!("checksum-correct mutations: {ok} accepted, {err} rejected");
    assert!(err > 300, "ok {ok} err {err}");
}
