use full_page_writes_pitr::engine::*;
use full_page_writes_pitr::page::*;
use full_page_writes_pitr::pitr::*;
use full_page_writes_pitr::recover::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn txn(db: &mut Db, r: &mut Rng) -> (u32, u64) {
    let xid = db.begin();
    for _ in 0..1 + r.below(3) {
        db.write(xid, r.below(db.pool.len() as u64) as usize, r.below(SLOTS as u64) as usize, Op::Add(1 + r.below(50)));
    }
    (xid, db.commit(xid))
}

fn digest(db: &Db) -> u64 {
    db.pool.iter().flat_map(|p| (0..SLOTS).map(|i| p.slot(i))).fold(0u64, |a, x| a.wrapping_mul(31).wrapping_add(x))
}

fn kb(b: u64) -> String {
    format!("{:.0} KB", b as f64 / 1024.0)
}

fn main() {
    println!("== 1. A page write torn in half ==");
    println!("page 0 is rewritten by a checkpoint and the power fails after sectors 0, 1, 2 and 4 of 8 reached the disk\n");
    for mode in [Protect::None, Protect::FullPageWrites, Protect::Doublewrite] {
        let mut db = Db::new(4, mode);
        let mut r = Rng(5);
        for _ in 0..10 {
            txn(&mut db, &mut r);
        }
        db.checkpoint().unwrap();
        let x = db.begin();
        db.write(x, 0, 2, Op::Add(100));
        db.commit(x);
        db.arm_crash(1, 0b0001_0111);
        assert_eq!(db.flush_page(0), Err(DbError::Crashed));
        let c = db.crash();
        println!("{:<16} page 0 on disk passes its checksum: {:<5}  recovery: {}", format!("{mode:?}"), c.disk.pages[0].ok(), match recover(c, mode) {
            Ok(db) => format!("ok, {} damaged pages", db.damaged_pages().len()),
            Err(e) => format!("refused: {e:?}"),
        });
    }

    println!("\n== 2. What each protection costs (4000 single-page transactions over 200 pages) ==");
    println!("{:<16} {:>12} {:>10} {:>10} {:>12} {:>12}", "mode", "ckpt every", "WAL bytes", "images", "page writes", "dw writes");
    for (mode, every) in [(Protect::None, 500), (Protect::FullPageWrites, 500), (Protect::FullPageWrites, 2000), (Protect::Doublewrite, 500)] {
        let mut db = Db::new(200, mode);
        let mut r = Rng(1);
        for i in 0..4000usize {
            txn(&mut db, &mut r);
            if i % 7 == 0 {
                db.background_write((i * 13) % 200, 1).unwrap();
            }
            if i % every == every - 1 {
                db.checkpoint().unwrap();
            }
        }
        let s = db.stats;
        println!("{:<16} {:>9} txn {:>10} {:>10} {:>12} {:>12}", format!("{mode:?}"), every, kb(s.wal_bytes), s.images, s.page_writes, s.dw_writes);
    }

    println!("\nthe spike after a checkpoint: full images per 100 transactions, checkpoint every 1000 (200 pages)");
    let mut db = Db::new(200, Protect::FullPageWrites);
    let mut r = Rng(2);
    let mut row = String::new();
    for round in 0..3 {
        db.checkpoint().unwrap();
        let mut last = db.stats.images;
        row.clear();
        for w in 0..10 {
            for _ in 0..100 {
                txn(&mut db, &mut r);
            }
            row += &format!("{:>5}", db.stats.images - last);
            last = db.stats.images;
            let _ = w;
        }
        if round == 2 {
            println!("  {row}");
        }
    }

    println!("\n== 3. A fuzzy base backup, and restoring to a point in time ==");
    let mut db = Db::new(16, Protect::FullPageWrites);
    let mut arch = Archive::new();
    let mut r = Rng(77);
    let mut commits: Vec<(u32, u64)> = vec![];
    let mut digests: Vec<(u64, u64)> = vec![]; // (commit lsn, state digest after it)
    let step = |db: &mut Db, commits: &mut Vec<(u32, u64)>, r: &mut Rng, digests: &mut Vec<(u64, u64)>| {
        let c = txn(db, r);
        commits.push(c);
        digests.push((c.1, digest(db)));
    };
    for _ in 0..30 {
        step(&mut db, &mut commits, &mut r, &mut digests);
    }
    db.checkpoint().unwrap();
    let mut b = backup_start(&mut db).unwrap();
    let mut torn_copies = 0;
    for p in 0..16 {
        for _ in 0..3 {
            step(&mut db, &mut commits, &mut r, &mut digests);
        }
        let x = db.begin();
        db.write(x, p, 0, Op::Add(1));
        let c = (x, db.commit(x));
        commits.push(c);
        digests.push((c.1, digest(&db)));
        if p % 4 == 1 {
            b.copy_page(&db, p, Some(0b0110_1101));
        } else {
            db.background_write(p, 3).unwrap();
            b.copy_page(&db, p, None);
        }
    }
    backup_stop(&mut db, &mut b);
    torn_copies += b.pages.iter().filter(|p| !p.ok()).count();
    println!("backup took {} log records to copy; {} of its 16 pages are torn copies; it must be replayed to LSN {}", b.end - b.redo, torn_copies, b.end);
    for _ in 0..10 {
        step(&mut db, &mut commits, &mut r, &mut digests);
    }
    let point = db.restore_point("before_import");
    for _ in 0..4 {
        step(&mut db, &mut commits, &mut r, &mut digests);
    }
    let bad = db.begin();
    db.write(bad, 3, 1, Op::Set(0));
    db.write(bad, 4, 1, Op::Set(0));
    let bad_commit = db.commit(bad);
    commits.push((bad, bad_commit));
    digests.push((bad_commit, digest(&db)));
    for _ in 0..6 {
        step(&mut db, &mut commits, &mut r, &mut digests);
    }
    db.wal.flush_all();
    arch.archive(&db, true);
    let now = digest(&db);
    println!("{:<34} {:>10} {:>14}", "target", "stop LSN", "state matches?");
    let at = |lsn: u64| digests.iter().rfind(|d| d.0 <= lsn).map(|d| d.1).unwrap();
    let mut check = |name: &str, t: Target, expect_lsn: u64| {
        let r = restore(&b, &mut arch, 1, &t, Protect::FullPageWrites).unwrap();
        let same = digest(&r) == at(expect_lsn);
        println!("{name:<34} {:>10} {:>14}", expect_lsn, same);
        assert!(same);
    };
    check("latest", Target::Latest, db.wal.end());
    check("named point before_import", Target::Name("before_import".into()), point);
    check("just before the bad transaction", Target::Xid { xid: bad, inclusive: false }, bad_commit - 3);
    check("the bad transaction, inclusive", Target::Xid { xid: bad, inclusive: true }, bad_commit);
    assert_ne!(at(bad_commit), at(bad_commit - 3), "the mistake changed the state");
    println!("the live database ends at digest {now}, with the mistake in it");

    println!("\n== 4. The archive lags the log; timelines keep two futures apart ==");
    let mut db2 = Db::new(16, Protect::FullPageWrites);
    let mut arch2 = Archive::new();
    let mut r = Rng(3);
    for _ in 0..8 {
        txn(&mut db2, &mut r);
    }
    db2.checkpoint().unwrap();
    let mut b2 = backup_start(&mut db2).unwrap();
    backup_stop(&mut db2, &mut b2);
    for _ in 0..30 {
        txn(&mut db2, &mut r);
    }
    arch2.archive(&db2, false);
    println!("log ends at LSN {}, archive ends at LSN {} (segments of {SEGMENT}): a disaster now loses {} records", db2.wal.end(), arch2.end(1), db2.wal.end() - arch2.end(1));
    arch2.archive(&db2, true);
    let fork = db2.restore_point("fork");
    for _ in 0..5 {
        txn(&mut db2, &mut r);
    }
    arch2.archive(&db2, true);
    let mut new = restore(&b2, &mut arch2, 1, &Target::Name("fork".into()), Protect::FullPageWrites).unwrap();
    println!("restored to the point at LSN {fork}: new timeline {}, forked from {:?}", new.tli, arch2.tl[&new.tli].parent);
    let mut r2 = Rng(99);
    for _ in 0..4 {
        txn(&mut new, &mut r2);
    }
    arch2.archive(&new, true);
    println!("timeline 1 ends at LSN {}, timeline 2 at LSN {}; their states differ: {}", arch2.end(1), arch2.end(2), digest(&db2) != digest(&new));
    let old = restore(&b2, &mut arch2, 1, &Target::Latest, Protect::FullPageWrites).unwrap();
    println!("restoring timeline 1 again still gives the old future: {}", digest(&old) == digest(&db2));
    assert_eq!(digest(&old), digest(&db2));
    println!("\nall assertions passed");
}
