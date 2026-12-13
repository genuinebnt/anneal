//! What the checks share: f64 oracles, the kinds of test vector (huge, tiny, zero, one-hot, antipodal ...), and an
//! `assert_close` that names what it compared.

use crate::Rng;

pub(crate) fn dot_f64(a: &[f32], b: &[f32]) -> (f64, f64) {
    let mut s = 0.0f64;
    let mut abs = 0.0f64;
    for (x, y) in a.iter().zip(b) {
        let p = *x as f64 * *y as f64;
        s += p;
        abs += p.abs();
    }
    (s, abs)
}
pub(crate) fn l2_f64(a: &[f32], b: &[f32]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (*x as f64 - *y as f64).powi(2))
        .sum()
}
pub(crate) fn cos_f64(a: &[f32], b: &[f32]) -> f64 {
    let (d, _) = dot_f64(a, b);
    let (na, nb) = (dot_f64(a, a).0, dot_f64(b, b).0);
    if na == 0.0 || nb == 0.0 {
        1.0
    } else {
        1.0 - d / (na.sqrt() * nb.sqrt())
    }
}

// ---------- test data ----------
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mag {
    Normal,
    Huge,
    Tiny,
    HugeTiny,
    Zero,
    OneHot,
    Antipodal,
}
pub(crate) fn make_pair(rng: &mut Rng, dim: usize, mag: Mag) -> (Vec<f32>, Vec<f32>) {
    let mut v = |s: f32| -> Vec<f32> { (0..dim).map(|_| rng.gauss() * s).collect() };
    match mag {
        Mag::Normal => (v(1.0), v(1.0)),
        Mag::Huge => (v(1e15), v(1e15)),
        Mag::Tiny => (v(1e-15), v(1e-15)),
        Mag::HugeTiny => (v(1e15), v(1e-15)),
        Mag::Zero => (vec![0.0; dim], v(1.0)),
        Mag::OneHot => {
            let mut a = vec![0.0; dim];
            let mut b = vec![0.0; dim];
            a[0] = 3.0;
            b[dim - 1] = 4.0;
            (a, b)
        }
        Mag::Antipodal => {
            let a = v(1.0);
            let b = a.iter().map(|x| -x).collect();
            (a, b)
        }
    }
}

pub(crate) const EPS: f64 = f32::EPSILON as f64;
pub(crate) fn assert_close(what: &str, got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got:e}, want {want:e}, tol {tol:e}"
    );
}
