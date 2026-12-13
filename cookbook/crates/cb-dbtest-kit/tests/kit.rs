use dbtest_kit::*;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
enum M {
    Put(u8, u8),
    Del(u8),
    Get(u8),
}
impl Op for M {
    fn generate(rng: &mut Rng, _: usize) -> M {
        let k = rng.below(6) as u8;
        match rng.below(3) {
            0 => M::Put(k, rng.below(100) as u8),
            1 => M::Del(k),
            _ => M::Get(k),
        }
    }
}

/// A "database" with a planted bug: deleting a key that was put twice leaves the first value behind.
#[derive(Default)]
struct Buggy {
    stack: Vec<(u8, u8)>,
}
impl Buggy {
    fn put(&mut self, k: u8, v: u8) {
        self.stack.push((k, v));
    }
    fn del(&mut self, k: u8) {
        if let Some(i) = self.stack.iter().rposition(|e| e.0 == k) {
            self.stack.remove(i); // BUG: removes only the newest version
        }
    }
    fn get(&self, k: u8) -> Option<u8> {
        self.stack.iter().rev().find(|e| e.0 == k).map(|e| e.1)
    }
}

fn run(ops: &[M]) -> Result<(), String> {
    let (mut sut, mut model) = (Buggy::default(), BTreeMap::new());
    for (i, op) in ops.iter().enumerate() {
        match op {
            M::Put(k, v) => {
                sut.put(*k, *v);
                model.insert(*k, *v);
            }
            M::Del(k) => {
                sut.del(*k);
                model.remove(k);
            }
            M::Get(k) => {
                if sut.get(*k) != model.get(k).copied() {
                    return Err(format!("step {i}: get({k}) = {:?}, model says {:?}", sut.get(*k), model.get(k)));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn model_runner_finds_and_shrinks_a_planted_bug() {
    let f = run_model::<M>(0..200, 60, run).expect_err("the planted bug must be found");
    // minimal: put twice, delete, get: four operations at most
    assert!(f.minimal.len() <= 4, "shrunk to {:?}", f.minimal);
    assert!(f.original_len == 60 && f.minimal.len() < 10);
    assert!(matches!(f.minimal.last(), Some(M::Get(_))));
}

#[test]
fn ddmin_is_one_minimal() {
    // fails when the input holds both 3 and 7, in that order
    let fails = |xs: &[u32]| xs.iter().position(|&x| x == 3).zip(xs.iter().rposition(|&x| x == 7)).is_some_and(|(a, b)| a < b);
    let input: Vec<u32> = (0..50).collect();
    assert_eq!(ddmin(&input, fails), vec![3, 7]);
}

#[test]
fn rng_is_reproducible() {
    let a: Vec<u64> = (0..5).map({ let mut r = Rng::new(9); move |_| r.next_u64() }).collect();
    let b: Vec<u64> = (0..5).map({ let mut r = Rng::new(9); move |_| r.next_u64() }).collect();
    assert_eq!(a, b);
}

#[test]
fn fault_injectors() {
    use std::io::Write;
    let mut w = faults::FailAfter::new(Vec::new(), 5);
    assert_eq!(w.write(b"abcdefgh").unwrap(), 5); // short write
    assert!(w.write(b"x").is_err());
    assert!(w.flush().is_err());
    assert_eq!(faults::torn_write(&[0; 4], &[1; 4], 2), vec![1, 1, 0, 0]);
    assert!(invariant::strictly_sorted(&[1, 2, 2]).is_err());
    assert!(invariant::same_multiset(&[1, 2, 2], &[2, 1, 2]).is_ok());
    assert_eq!(invariant::q_error(10.0, 100.0), 10.0);
}
