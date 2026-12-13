use dbtest_kit::invariant::same_multiset;
use dbtest_kit::rng::Rng;
use std::collections::BTreeMap;

fn ensure(cond: bool, msg: impl FnOnce() -> String) -> Result<(), String> {
    if cond { Ok(()) } else { Err(msg()) }
}

/// Two transactions each do `x = x + 1` as two steps: read, then write. Try every interleaving of the four steps.
/// Correct: the read-modify-write is protected (here: one step). Buggy: the write uses the value read earlier.
pub fn lost_update(bug: bool) -> Result<(), String> {
    // which transaction takes each step; each transaction appears twice
    for order in [[0usize, 0, 1, 1], [0, 1, 0, 1], [0, 1, 1, 0], [1, 0, 0, 1], [1, 0, 1, 0], [1, 1, 0, 0]] {
        let mut x = 0;
        let mut read: [Option<i32>; 2] = [None, None];
        for t in order {
            if bug {
                match read[t] {
                    None => read[t] = Some(x),
                    Some(v) => x = v + 1,
                }
            } else if read[t].is_none() {
                x += 1; // the whole read-modify-write happens at the transaction's first step; the second is the commit
                read[t] = Some(0);
            }
        }
        ensure(x == 2, || format!("final x = {x}, expected 2 under interleaving {order:?}"))?;
    }
    Ok(())
}

/// Two levels. A delete writes a tombstone in the upper level. Compacting the upper level into the lower one may drop a
/// tombstone only when nothing older lies below it. Buggy: always drops it.
pub fn resurrected_delete(bug: bool) -> Result<(), String> {
    let mut lower: BTreeMap<u32, u32> = BTreeMap::from([(1, 10), (2, 20)]);
    let mut upper: BTreeMap<u32, Option<u32>> = BTreeMap::from([(1, None)]); // delete key 1
    let mut model: BTreeMap<u32, u32> = lower.clone();
    model.remove(&1);
    // compaction
    for (k, v) in std::mem::take(&mut upper) {
        match v {
            Some(v) => { lower.insert(k, v); }
            None if bug => {} // tombstone dropped, the old value stays visible
            None => { lower.remove(&k); }
        }
    }
    ensure(lower == model, || format!("after compaction {lower:?}, model {model:?}"))
}

/// `range(lo, hi)` must be half open. Buggy: closed at the top.
pub fn range_bound(bug: bool) -> Result<(), String> {
    let data: Vec<u32> = (0..10).collect();
    let mut rng = Rng::new(1);
    for _ in 0..200 {
        let (a, b) = (rng.below(11) as u32, rng.below(11) as u32);
        let (lo, hi) = (a.min(b), a.max(b));
        let got: Vec<u32> = data.iter().copied().filter(|&k| k >= lo && if bug { k <= hi } else { k < hi }).collect();
        let want: Vec<u32> = (lo..hi).collect();
        ensure(got == want, || format!("range({lo},{hi}) = {got:?}, expected {want:?}"))?;
    }
    Ok(())
}

/// Inner join on a nullable key: NULL joins nothing, not even NULL.
pub fn null_join(bug: bool) -> Result<(), String> {
    let l = [Some(1), None, Some(2)];
    let r = [None, Some(2), Some(2)];
    let mut n = 0;
    for a in l {
        for b in r {
            let eq = if bug { a == b } else { matches!((a, b), (Some(x), Some(y)) if x == y) };
            if eq { n += 1 }
        }
    }
    ensure(n == 2, || format!("{n} joined rows, expected 2 (only 2 = 2, twice)"))
}

/// SUM of a column. Buggy accumulates in i32. The oracle is i128.
pub fn sum_overflow(bug: bool) -> Result<(), String> {
    let col = vec![i32::MAX, 1, 1];
    let oracle: i128 = col.iter().map(|&x| x as i128).sum();
    let got: i128 = if bug { col.iter().fold(0i32, |a, &x| a.wrapping_add(x)) as i128 } else { col.iter().map(|&x| x as i64).sum::<i64>() as i128 };
    ensure(got == oracle, || format!("sum {got}, oracle {oracle}"))
}

/// A redo record `add 5 to the page` carries the LSN of its log record. Replay must skip records at or below the page LSN.
pub fn redo_twice(bug: bool) -> Result<(), String> {
    let log = [(1u64, 5i64), (2, 7)];
    let mut page = (0u64, 0i64); // (page LSN, value)
    let mut replay = |page: &mut (u64, i64)| {
        for &(lsn, d) in &log {
            if bug || lsn > page.0 {
                page.1 += d;
                page.0 = lsn;
            }
        }
    };
    replay(&mut page);
    let once = page;
    replay(&mut page); // the crash happened during recovery, recovery runs again
    ensure(page == once, || format!("after one replay {once:?}, after two {page:?}"))
}

/// A record is `len, payload, checksum`. Reading a prefix of the bytes must never return a record unless it is complete.
pub fn torn_record(bug: bool) -> Result<(), String> {
    fn encode(p: &[u8]) -> Vec<u8> {
        let mut v = vec![p.len() as u8];
        v.extend_from_slice(p);
        v.push(p.iter().fold(0u8, |a, &b| a.wrapping_add(b)));
        v
    }
    fn decode(b: &[u8], check: bool) -> Option<Vec<u8>> {
        let n = *b.first()? as usize;
        let p = b.get(1..1 + n.min(b.len() - 1))?.to_vec();
        if check {
            let c = *b.get(1 + n)?;
            if c != p.iter().fold(0u8, |a, &x| a.wrapping_add(x)) || p.len() != n { return None; }
        }
        Some(p)
    }
    let rec = encode(b"hello world");
    for cut in 0..rec.len() {
        if let Some(p) = decode(&rec[..cut], !bug) {
            return Err(format!("prefix of {cut} bytes decoded as {:?}", String::from_utf8_lossy(&p)));
        }
    }
    Ok(())
}

/// A store acknowledges `put` and has a volatile and a durable copy. A crash keeps only the durable copy.
pub fn ack_before_sync(bug: bool) -> Result<(), String> {
    for n in 1..6u32 {
        let (mut volatile, mut durable) = (vec![], vec![]);
        let mut acked = vec![];
        for k in 0..n {
            volatile.push(k);
            if !bug { durable = volatile.clone(); } // fsync before the ack
            acked.push(k);
        }
        // crash after the last ack
        for k in &acked {
            ensure(durable.contains(k), || format!("key {k} was acknowledged but lost in the crash (n = {n})"))?;
        }
    }
    Ok(())
}

/// Slots are reused after free. A handle carries a generation; buggy handles carry only the slot index.
pub fn slot_reuse(bug: bool) -> Result<(), String> {
    struct Slots { data: Vec<(u32, &'static str)> } // (generation, value)
    impl Slots {
        fn get(&self, slot: usize, generation: u32, check: bool) -> Option<&'static str> {
            let (g, v) = self.data[slot];
            if !check || g == generation { Some(v) } else { None }
        }
    }
    let mut s = Slots { data: vec![(1, "row A")] };
    let handle = (0usize, 1u32);
    s.data[0] = (2, "row B"); // A freed, slot reused for B
    let got = s.get(handle.0, handle.1, !bug);
    ensure(got.is_none(), || format!("stale handle read {got:?}"))
}

/// Binary search over `u8` indexes. `(lo + hi) / 2` overflows for lo + hi > 255.
pub fn midpoint(bug: bool) -> Result<(), String> {
    for len in [1usize, 2, 100, 200, 255] {
        let xs: Vec<u8> = (0..len as u32).map(|i| i as u8).collect();
        for want in 0..len {
            let (mut lo, mut hi) = (0u8, len as u8);
            let mut found = None;
            let mut guard = 0;
            while lo < hi && guard < 20 {
                guard += 1;
                let mid = if bug { lo.wrapping_add(hi) / 2 } else { lo + (hi - lo) / 2 };
                if xs[mid as usize] == want as u8 { found = Some(mid); break; }
                if xs[mid as usize] < want as u8 { lo = mid + 1 } else { hi = mid }
            }
            ensure(found == Some(want as u8), || format!("len {len}: searching {want} found {found:?}"))?;
        }
    }
    Ok(())
}

/// Index keys are bytes compared as bytes. Integers need an order-preserving encoding: big-endian with the sign bit flipped.
pub fn key_encoding(bug: bool) -> Result<(), String> {
    let enc = |x: i64| -> [u8; 8] { if bug { x.to_be_bytes() } else { ((x as u64) ^ (1 << 63)).to_be_bytes() } };
    let xs = [i64::MIN, -1000, -1, 0, 1, 1000, i64::MAX];
    for a in xs {
        for b in xs {
            ensure(a.cmp(&b) == enc(a).cmp(&enc(b)), || format!("{a} vs {b}: values {:?}, bytes {:?}", a.cmp(&b), enc(a).cmp(&enc(b))))?;
        }
    }
    Ok(())
}

/// A read-through cache in front of a map. `delete` must invalidate.
pub fn stale_cache(bug: bool) -> Result<(), String> {
    let mut store: BTreeMap<u32, u32> = BTreeMap::new();
    let mut cache: BTreeMap<u32, u32> = BTreeMap::new();
    let mut model = store.clone();
    let mut rng = Rng::new(3);
    for _ in 0..500 {
        let k = rng.below(6) as u32;
        match rng.below(3) {
            0 => { let v = rng.below(100) as u32; store.insert(k, v); cache.remove(&k); model.insert(k, v); }
            1 => { store.remove(&k); if !bug { cache.remove(&k); } model.remove(&k); }
            _ => {
                let got = match cache.get(&k) { Some(&v) => Some(v), None => { let v = store.get(&k).copied(); if let Some(v) = v { cache.insert(k, v); } v } };
                ensure(got == model.get(&k).copied(), || format!("get({k}) = {got:?}, model {:?}", model.get(&k)))?;
            }
        }
    }
    Ok(())
}

/// Splitting a full sorted page of keys in two with a separator. Buggy: the separator key is dropped instead of kept
/// as the first key of the right page.
pub fn bad_split(bug: bool) -> Result<(), String> {
    for n in 2..40u32 {
        let page: Vec<u32> = (0..n).collect();
        let mid = page.len() / 2;
        let (left, right) = page.split_at(mid);
        let right: Vec<u32> = if bug { right[1..].to_vec() } else { right.to_vec() };
        let mut all = left.to_vec();
        all.extend(&right);
        same_multiset(&all, &page).map_err(|e| format!("split of {n} keys: {e}"))?;
    }
    Ok(())
}
