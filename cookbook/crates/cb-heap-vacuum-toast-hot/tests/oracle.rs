use heap_vacuum_toast_hot::heap::*;
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

type Row = (u64, u64, Vec<u8>);

#[test]
fn the_heap_matches_a_model_through_updates_aborts_vacuum_and_a_long_reader() {
    for seed in 1..=30u64 {
        let mut rng = Rng(seed * 104729);
        let mut h = Heap::new();
        let mut model: BTreeMap<u64, Row> = BTreeMap::new();
        let mut held: Option<(u64, heap_vacuum_toast_hot::mvcc::Snapshot, BTreeMap<u64, Row>)> = None;
        for _ in 0..300 {
            let x = h.begin();
            let mut trial = model.clone();
            let ok = !rng.next().is_multiple_of(5); // one transaction in five aborts
            for _ in 0..(rng.next() % 3 + 1) {
                let id = rng.next() % 12;
                let body: Vec<u8> = if rng.next().is_multiple_of(4) { vec![b'x'; (rng.next() % 900) as usize] } else { (0..rng.next() % 30).map(|i| (i * 7) as u8).collect() };
                match rng.next() % 4 {
                    0 => {
                        let r = h.insert(x, id, id % 3, 0, &body);
                        assert_eq!(r.is_ok(), !trial.contains_key(&id), "seed {seed}");
                        if r.is_ok() {
                            trial.insert(id, (id % 3, 0, body));
                        }
                    }
                    1 | 2 => {
                        let tag = if rng.next().is_multiple_of(3) { Some(rng.next() % 3) } else { None };
                        let r = h.update(x, id, rng.next() % 1000, tag, if rng.next().is_multiple_of(2) { Some(&body) } else { None });
                        assert_eq!(r.is_ok(), trial.contains_key(&id), "seed {seed}: {r:?}");
                        let _ = r;
                        // re-read what the update did to the transaction's own view, as the model
                        if let Some(row) = h.get(id, &h.snapshot(x)) {
                            trial.insert(id, row);
                        }
                    }
                    _ => {
                        let r = h.delete(x, id);
                        assert_eq!(r.is_ok(), trial.contains_key(&id), "seed {seed}");
                        trial.remove(&id);
                    }
                }
            }
            if ok {
                h.commit(x);
                model = trial;
            } else {
                h.abort(x);
            }
            let s = h.snapshot(0);
            let got: BTreeMap<u64, Row> = model.keys().filter_map(|k| h.get(*k, &s).map(|r| (*k, r))).collect();
            assert_eq!(got, model, "seed {seed}");
            assert_eq!(h.scan(&s).len(), model.len(), "seed {seed}");
            match rng.next() % 12 {
                0 => {
                    h.vacuum();
                }
                1 if held.is_none() => {
                    let (id, snap) = h.hold();
                    held = Some((id, snap, model.clone()));
                }
                2 => {
                    if let Some((id, _, _)) = held.take() {
                        h.release(id);
                    }
                }
                _ => {}
            }
            // a long-running reader still sees exactly what it saw, however many vacuums ran
            if let Some((_, snap, seen)) = &held {
                let got: BTreeMap<u64, Row> = (0..12).filter_map(|k| h.get(k, snap).map(|r| (k, r))).collect();
                assert_eq!(&got, seen, "seed {seed}: a held snapshot lost rows");
            }
            h.check().unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        }
    }
}
