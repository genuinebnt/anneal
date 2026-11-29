//! The tiny linear algebra the pipeline needs: 3-vectors, 4x4 matrices (row-major, column vectors), rotations,
//! `look_at` and a perspective projection.

pub(crate) type V3 = [f32; 3];
pub(crate) type M4 = [[f32; 4]; 4]; // row-major, column vectors: p' = M * p

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn mul(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub(crate) fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { mul(a, 1.0 / l) } else { a }
}
pub(crate) fn identity() -> M4 {
    let mut m = [[0.0; 4]; 4];
    for i in 0..4 {
        m[i][i] = 1.0;
    }
    m
}
pub(crate) fn mat_mul(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            for k in 0..4 {
                m[i][j] += a[i][k] * b[k][j];
            }
        }
    }
    m
}
pub(crate) fn mat_vec(m: &M4, v: [f32; 4]) -> [f32; 4] {
    let mut r = [0.0; 4];
    for i in 0..4 {
        for k in 0..4 {
            r[i] += m[i][k] * v[k];
        }
    }
    r
}
pub(crate) fn translate(t: V3) -> M4 {
    let mut m = identity();
    for i in 0..3 {
        m[i][3] = t[i];
    }
    m
}
pub(crate) fn scale(s: f32) -> M4 {
    let mut m = identity();
    for i in 0..3 {
        m[i][i] = s;
    }
    m
}
pub(crate) fn rot_y(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    let mut m = identity();
    m[0][0] = c;
    m[0][2] = s;
    m[2][0] = -s;
    m[2][2] = c;
    m
}
pub(crate) fn rot_x(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    let mut m = identity();
    m[1][1] = c;
    m[1][2] = -s;
    m[2][1] = s;
    m[2][2] = c;
    m
}
pub(crate) fn look_at(eye: V3, target: V3, up: V3) -> M4 {
    let f = norm(sub(target, eye));
    let s = norm(cross(f, up));
    let u = cross(s, f);
    [
        [s[0], s[1], s[2], -dot(s, eye)],
        [u[0], u[1], u[2], -dot(u, eye)],
        [-f[0], -f[1], -f[2], dot(f, eye)],
        [0.0, 0.0, 0.0, 1.0],
    ]
}
/// OpenGL-style: camera looks down -z, NDC z in [-1, 1], clip.w = -z_view.
pub(crate) fn perspective(fovy: f32, aspect: f32, n: f32, f: f32) -> M4 {
    let t = 1.0 / (fovy / 2.0).tan();
    [
        [t / aspect, 0.0, 0.0, 0.0],
        [0.0, t, 0.0, 0.0],
        [0.0, 0.0, (f + n) / (n - f), 2.0 * f * n / (n - f)],
        [0.0, 0.0, -1.0, 0.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn look_at_puts_the_eye_at_the_origin_looking_down_minus_z() {
        let v = look_at([1.0, 2.0, 3.0], [1.0, 2.0, -7.0], [0.0, 1.0, 0.0]);
        assert!(close(
            mat_vec(&v, [1.0, 2.0, 3.0, 1.0]),
            [0.0, 0.0, 0.0, 1.0]
        ));
        assert!(close(
            mat_vec(&v, [1.0, 2.0, -7.0, 1.0]),
            [0.0, 0.0, -10.0, 1.0]
        ));
    }

    #[test]
    fn perspective_maps_the_near_and_far_planes_to_minus_one_and_one() {
        let p = perspective(1.0, 1.0, 0.5, 20.0);
        for (z, ndc) in [(-0.5, -1.0), (-20.0, 1.0)] {
            let c = mat_vec(&p, [0.0, 0.0, z, 1.0]);
            assert!((c[2] / c[3] - ndc).abs() < 1e-5, "z {z}: {}", c[2] / c[3]);
        }
    }

    #[test]
    fn a_quarter_turn_about_y_takes_x_to_minus_z() {
        let r = rot_y(std::f32::consts::FRAC_PI_2);
        assert!(close(
            mat_vec(&r, [1.0, 0.0, 0.0, 1.0]),
            [0.0, 0.0, -1.0, 1.0]
        ));
    }
}
