//! Crash testing: run a workload, then rebuild the file as it would be after a crash at EVERY point of its write trace, with
//! several subsets of the unsynced writes kept and the last kept write torn at several offsets. Each file is reopened and
//! must hold exactly the last committed version or the one in flight, and pass the structural checks.

use crate::tree::*;
use std::collections::BTreeMap;

pub type Model = BTreeMap<u64, u64>;

#[derive(Debug, Default)]
pub struct Report {
    pub states: usize,
    pub opened_previous: usize,
    pub opened_in_flight: usize,
}

fn contents(db: &Db) -> Model {
    db.range(0, u64::MAX).into_iter().collect()
}

/// `txns`: each is a list of (key, value) puts, where value 0 means delete.
pub fn run(txns: &[Vec<(u64, u64)>], seed: u64) -> Result<Report, String> {
    let mut db = Db::create();
    let mut versions = vec![Model::new()];
    let mut ends = vec![db.disk.trace.len()];
    for tx in txns {
        let mut m = versions.last().unwrap().clone();
        db.write(|t| {
            for (k, v) in tx {
                if *v == 0 {
                    t.delete(*k);
                    m.remove(k);
                } else {
                    t.put(*k, *v);
                    m.insert(*k, *v);
                }
            }
        });
        versions.push(m);
        ends.push(db.disk.trace.len());
    }
    let mut rng = seed | 1;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut rep = Report::default();
    for upto in ends[0]..=db.disk.trace.len() {
        // The newest commit that finished before this point, and the one that may be in flight.
        let k = ends.iter().rposition(|e| *e <= upto).unwrap();
        let masks = [0u64, u64::MAX, next(), next(), next()];
        for mask in masks {
            for tear in [0usize, 1, 8, 47, 48, 128, 255] {
                let file = db.disk.crash_at(upto, mask, tear);
                let opened = match Db::open(file) {
                    Ok(d) => d,
                    // Before the first commit completes there may be no valid meta page at all; that is "empty".
                    Err(_) if k == 0 => continue,
                    Err(e) => return Err(format!("crash at op {upto}: {e}")),
                };
                let got = contents(&opened);
                rep.states += 1;
                if got == versions[k] {
                    rep.opened_previous += 1;
                } else if k + 1 < versions.len() && got == versions[k + 1] {
                    rep.opened_in_flight += 1;
                } else {
                    return Err(format!("crash at op {upto} (mask {mask:#x}, tear {tear}): opened to neither version {k} nor {}", k + 1));
                }
                opened.check().map_err(|e| format!("crash at op {upto} (mask {mask:#x}, tear {tear}): {e}"))?;
            }
        }
    }
    Ok(rep)
}
