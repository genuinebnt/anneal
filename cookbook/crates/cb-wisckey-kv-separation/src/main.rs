use wisckey_kv_separation::db::*;
use wisckey_kv_separation::lsm::Config;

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

fn mb(b: u64) -> String {
    format!("{:.1} MB", b as f64 / 1e6)
}

fn main() {
    let cfg = Config::bench();

    println!("== 1. Write amplification: 30 MB of random-key puts, three value sizes ==");
    println!("{:<8} {:<14} {:>11} {:>11} {:>11} {:>7} {:>7} {:>7}", "value", "store", "tables", "value log", "total", "WA", "levels", "tree");
    for vsize in [128usize, 1024, 4096] {
        let n = 30_000_000 / (vsize as u64 + 8);
        for (name, threshold) in [("inline (LSM)", usize::MAX), ("WiscKey", 0)] {
            let mut r = Rng(3);
            let mut db = Db::new(Options { threshold, lsm: cfg });
            let mut user = 0u64;
            for _ in 0..n {
                db.put(r.below(1 << 40), &vec![r.next() as u8; vsize], false);
                user += 8 + vsize as u64;
            }
            db.flush();
            let (t, l) = db.bytes_written();
            println!("{:<8} {:<14} {:>11} {:>11} {:>11} {:>6.1}x {:>7} {:>11}", format!("{vsize} B"), name, mb(t), mb(l), mb(t + l), (t + l) as f64 / user as f64, 1 + db.lsm.levels.len(), mb(db.lsm.table_bytes()));
        }
    }

    println!("\n== 2. What a point read costs ==");
    for (name, threshold) in [("inline (LSM)", usize::MAX), ("WiscKey", 0)] {
        let mut r = Rng(5);
        let mut db = Db::new(Options { threshold, lsm: cfg });
        let n = 20_000u64;
        for k in 0..n {
            db.put(k * 7919 % (1 << 40), &[k as u8; 1024], false);
        }
        db.flush();
        let before = db.io.vlog_blocks_read;
        for _ in 0..5000 {
            let k = r.below(n);
            assert!(db.get(k * 7919 % (1 << 40)).unwrap().is_some());
        }
        println!("{name:<14} value-log blocks read per get: {:.2}", (db.io.vlog_blocks_read - before) as f64 / 5000.0);
    }
    println!("(the tree lookup is in addition, and the WiscKey tree is a fraction of the size, so more of it stays in memory)");

    println!("\n== 3. A 200-key range scan, 1 KB values, 20,000 keys ==");
    println!("{:<30} {:>10} {:>10}", "", "unsorted", "sorted");
    for (name, threshold, sequential) in [("inline (LSM)", usize::MAX, false), ("WiscKey, loaded in key order", 0, true), ("WiscKey, loaded at random", 0, false)] {
        let mut r = Rng(9);
        let mut db = Db::new(Options { threshold, lsm: cfg });
        let mut keys: Vec<u64> = (0..20_000).collect();
        if !sequential {
            for i in (1..keys.len()).rev() {
                keys.swap(i, r.below(i as u64 + 1) as usize);
            }
        }
        for k in keys {
            db.put(k, &[k as u8; 1024], false);
        }
        db.flush();
        let (_, a) = db.scan(5000, 200, ScanMode::Plain).unwrap();
        let (_, b) = db.scan(5000, 200, ScanMode::Sorted).unwrap();
        println!("{name:<30} {a:>10} {b:>10}  read requests to the value log");
    }

    println!("\n== 4. Garbage collection: 20,000 keys of 1 KB, 100,000 overwrites ==");
    println!("{:<22} {:>10} {:>12} {:>14} {:>10} {:>12}", "workload", "user data", "log written", "gc copied/freed", "log size", "live data");
    for (name, hot) in [("uniform keys", false), ("90% on 10% of keys", true)] {
        let mut r = Rng(11);
        let mut db = Db::new(Options { threshold: 0, lsm: cfg });
        let (keys, rec) = (20_000u64, 1024 + 17);
        let mut user = 0;
        for _ in 0..keys {
            // the first pass writes every key once, in order
        }
        for k in 0..keys {
            db.put(k, &[k as u8; 1024], false);
            user += 1032;
        }
        for i in 0..100_000u64 {
            let k = if hot && r.below(10) < 9 { r.below(keys / 10) } else { r.below(keys) };
            db.put(k, &[i as u8; 1024], false);
            user += 1032;
            if i % 2000 == 1999 {
                db.flush();
                while db.vlog.size() > 2 * keys * rec && db.tail < db.lsm.flushed_head {
                    db.gc_chunk(1 << 20, None).unwrap();
                }
            }
        }
        db.flush();
        let (_, log) = db.bytes_written();
        println!("{name:<22} {:>10} {:>12} {:>7}/{:<6} {:>10} {:>12}", mb(user), mb(log), mb(db.io.gc_copied), mb(db.io.gc_freed), mb(db.vlog.size()), mb(db.live_log_bytes()));
        assert!(db.vlog.size() < 3 * db.live_log_bytes());
    }
    println!("(the value log holds at most about twice the live data because collection runs when it exceeds that)");

    println!("\n== 5. Crash and recovery ==");
    let mut r = Rng(1);
    // a 64 KB memtable: a flush point comes after every few thousand pointers
    let mut db = Db::new(Options { threshold: 0, lsm: Config { mem_limit: 64 << 10, ..cfg } });
    for k in 0..30_000u64 {
        db.put(k, &[k as u8; 1024], true);
    }
    for k in 0..300u64 {
        db.put(k, b"unflushed", true);
    }
    let end = db.vlog.end();
    let c = db.crash(r.below(100) + 1);
    let mut db = Db::recover(c);
    println!("log was {}; replayed {} from the last flush point ({:.1}% of it)", mb(end), mb(db.io.replayed_bytes), 100.0 * db.io.replayed_bytes as f64 / end as f64);
    assert_eq!(db.get(7).unwrap().unwrap(), b"unflushed");
    assert_eq!(db.get(20_000).unwrap().unwrap(), vec![(20_000u64 % 256) as u8; 1024]);
    println!("\nall assertions passed");
}
