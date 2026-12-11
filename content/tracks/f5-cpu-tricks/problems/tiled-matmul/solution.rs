const TILE: usize = 32;

/// `c = a * b` for row-major `n` x `n` matrices.
pub fn matmul(a: &[f32], b: &[f32], n: usize) -> Vec<f32> {
    let mut c = vec![0.0f32; n * n];
    for ii in (0..n).step_by(TILE) {
        for kk in (0..n).step_by(TILE) {
            for jj in (0..n).step_by(TILE) {
                for i in ii..(ii + TILE).min(n) {
                    for k in kk..(kk + TILE).min(n) {
                        let aik = a[i * n + k];
                        let crow = &mut c[i * n + jj..i * n + (jj + TILE).min(n)];
                        let brow = &b[k * n + jj..k * n + (jj + TILE).min(n)];
                        for (cv, bv) in crow.iter_mut().zip(brow) {
                            *cv += aik * bv;
                        }
                    }
                }
            }
        }
    }
    c
}
