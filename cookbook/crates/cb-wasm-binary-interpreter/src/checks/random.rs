//! The randomised checks: a differential test of random expressions against Rust, and a fuzzer that feeds mutated
//! modules through the whole pipeline (decode, validate, instantiate, run) and asserts that nothing panics or hangs.

use crate::assembler::{Asm, I32, I64, ModuleBuilder};
use crate::corpus::Rng;
use crate::corpus::modules::{
    GCD_WASM, factorial_module, fib_iter_module, fib_rec_module, memory_module, table_module,
    trap_module,
};
use crate::corpus::random_expr::{emit32, emit64, eval32, eval64, gen32, gen64};
use crate::decoder::decode;
use crate::instance::Instance;
use crate::types::Value;
use crate::validator::validate;

/// Returns (cases, trapping cases).
pub fn differential(cases: usize, seed: u64) -> (usize, usize) {
    let mut r = Rng(seed);
    let mut traps = 0;
    for case in 0..cases {
        let want64 = r.below(3) == 0;
        let (e32, e64) = if want64 {
            (None, Some(gen64(&mut r, 4)))
        } else {
            (Some(gen32(&mut r, 4)), None)
        };
        let mut a = Asm::default();
        match (&e32, &e64) {
            (Some(e), _) => emit32(e, &mut a),
            (_, Some(e)) => emit64(e, &mut a),
            _ => unreachable!(),
        }
        let mut mb = ModuleBuilder::default();
        let f = mb.func(
            &[I32, I32, I32, I64, I64],
            &[if want64 { I64 } else { I32 }],
            &[],
            &a,
        );
        mb.export("f", f);
        let bytes = mb.build();
        let module = decode(&bytes).unwrap_or_else(|e| panic!("case {case}: decode {e:?}"));
        validate(&module).unwrap_or_else(|e| panic!("case {case}: validate {e:?}"));
        let mut inst = Instance::new(&module).unwrap();
        for _ in 0..2 {
            let p = (
                [r.interesting32(), r.interesting32(), r.interesting32()],
                [r.interesting64(), r.interesting64()],
            );
            let args = [
                Value::I32(p.0[0]),
                Value::I32(p.0[1]),
                Value::I32(p.0[2]),
                Value::I64(p.1[0]),
                Value::I64(p.1[1]),
            ];
            let got = inst.call_export("f", &args);
            let want = match (&e32, &e64) {
                (Some(e), _) => eval32(e, &p).map(|v| vec![Value::I32(v)]),
                (_, Some(e)) => eval64(e, &p).map(|v| vec![Value::I64(v)]),
                _ => unreachable!(),
            };
            assert_eq!(got, want, "case {case} args {args:?}");
            traps += got.is_err() as usize;
        }
    }
    (cases * 2, traps)
}

fn mutate(r: &mut Rng, corpus: &[Vec<u8>]) -> Vec<u8> {
    let header = b"\0asm\x01\0\0\0";
    match r.below(5) {
        0 => (0..r.below(80)).map(|_| r.next() as u8).collect(),
        1 => {
            let mut v = header.to_vec();
            v.extend((0..r.below(120)).map(|_| r.next() as u8));
            v
        }
        _ => {
            let mut v = corpus[r.below(corpus.len())].clone();
            for _ in 0..1 + r.below(4) {
                match r.below(4) {
                    0 if !v.is_empty() => {
                        let i = r.below(v.len());
                        v[i] = r.next() as u8;
                    }
                    1 if !v.is_empty() => {
                        let n = r.below(v.len());
                        v.truncate(n);
                    }
                    2 => {
                        let i = r.below(v.len() + 1);
                        v.insert(i, r.next() as u8);
                    }
                    _ if !v.is_empty() => {
                        let i = r.below(v.len());
                        v.remove(i);
                    }
                    _ => {}
                }
            }
            v
        }
    }
}

/// How far the fuzzer's inputs got through the pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuzzCounts {
    /// Inputs that decoded into a module.
    pub decoded: usize,
    /// Decoded modules that also validated.
    pub valid: usize,
    /// Exported functions called on the modules that instantiated.
    pub ran: usize,
    /// Calls that ended in a trap (including running out of fuel).
    pub traps: usize,
}

/// Feed hostile bytes through the whole pipeline; nothing may panic, hang or allocate wildly.
pub fn fuzz(n: usize) -> FuzzCounts {
    let corpus = vec![
        factorial_module(),
        GCD_WASM.to_vec(),
        fib_iter_module(),
        fib_rec_module(),
        trap_module(),
        memory_module(),
        table_module(),
    ];
    let mut rng = Rng(0xF00D);
    let (mut decoded, mut valid, mut ran, mut traps) = (0, 0, 0, 0);
    for _ in 0..n {
        let bytes = mutate(&mut rng, &corpus);
        let Ok(m) = decode(&bytes) else { continue };
        decoded += 1;
        if validate(&m).is_err() {
            continue;
        }
        valid += 1;
        let Ok(mut inst) = Instance::new(&m) else {
            continue;
        };
        inst.budget = 20_000;
        for (name, kind, idx) in &m.exports {
            if *kind != 0 {
                continue;
            }
            let ty = &m.types[m.func_types[*idx as usize] as usize];
            let args: Vec<Value> = ty
                .params
                .iter()
                .map(|&t| Value::from_raw(t, rng.next() >> 40))
                .collect();
            ran += 1;
            traps += inst.call_export(name, &args).is_err() as usize;
        }
    }
    assert!(
        decoded > 0 && valid > 0 && ran > 0,
        "the fuzzer must reach deep stages"
    );
    FuzzCounts {
        decoded,
        valid,
        ran,
        traps,
    }
}
