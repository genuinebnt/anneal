//! Shape 3: corruption testing. Flip one bit anywhere in any file; the store must never panic and never return a value
//! that was never written for that key ("no phantom data"). An error or a lost tail is acceptable; a wrong answer is not.
use dbtest_kit::{Rng, faults};
use dbtest_storage::TempDir;
use mini_kv_store::Store;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn a_flipped_bit_is_never_returned_as_data() {
    let mut history: BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>> = BTreeMap::new(); // every value ever written, per key
    let src = TempDir::new("corrupt-src");
    {
        let mut s = Store::open(src.path(), 200).unwrap();
        let mut r = Rng::new(5);
        for i in 0..80u32 {
            let k = format!("key{:02}", r.below(15)).into_bytes();
            let v = format!("value-{i}-{}", "x".repeat(r.below(20) as usize)).into_bytes();
            history.entry(k.clone()).or_default().insert(v.clone());
            s.put(&k, &v).unwrap();
        }
    }
    let files: Vec<_> = std::fs::read_dir(src.path()).unwrap().map(|e| e.unwrap().path()).collect();
    assert!(files.len() >= 2, "the workload should leave tables and a log");
    let (mut errors, mut ok) = (0, 0);
    let mut r = Rng::new(77);
    for trial in 0..300 {
        let d = TempDir::new("corrupt");
        for f in &files {
            std::fs::copy(f, d.path().join(f.file_name().unwrap())).unwrap();
        }
        let victim = d.path().join(r.pick(&files).file_name().unwrap());
        let mut bytes = std::fs::read(&victim).unwrap();
        faults::flip_bit(&mut bytes, &mut r);
        std::fs::write(&victim, &bytes).unwrap();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
            let mut s = Store::open(d.path(), 200).map_err(|e| e.to_string())?;
            for (k, vals) in &history {
                if let Some(v) = s.get(k).map_err(|e| e.to_string())? {
                    assert!(vals.contains(&v), "trial {trial}: phantom value for {k:?}: {v:?}");
                }
            }
            Ok(())
        }));
        match outcome {
            Err(_) => panic!("trial {trial}: the store panicked on a corrupt file"),
            Ok(Err(_)) => errors += 1,
            Ok(Ok(())) => ok += 1,
        }
    }
    // checksums should turn most flips into errors; a few land in padding or unused bytes
    assert!(errors > 100, "only {errors} of 300 corruptions were noticed ({ok} passed silently)");
}
