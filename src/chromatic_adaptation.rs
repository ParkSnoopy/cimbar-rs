//! Port of chromatic_adaptation/{adaptation_transform.h,color_correction.h}.
//!
//! Matrices are row-major `[[f32; 3]; 3]` (cv::Matx<float,3,3>). Product/inverse arithmetic is done
//! in f32 in the same operation order as cv::Matx. The Moore-Penrose pseudo-inverse is computed in
//! f64 (C++ uses OpenCV's float SVD), so results can differ from C++ in the last f32 digits.

pub type Mat3 = [[f32; 3]; 3];

/// adaptation_transform::bradford
pub fn bradford() -> Mat3 {
    [
        [0.8951000, 0.2664000, -0.1614000],
        [-0.7502000, 1.7135000, 0.0367000],
        [0.0389000, -0.0685000, 1.0296000],
    ]
}

/// adaptation_transform::von_kries
pub fn von_kries() -> Mat3 {
    [
        [0.4002400, 0.7076000, -0.0808100],
        [-0.2263000, 1.1653200, 0.0457000],
        [0.0000000, 0.0000000, 0.9182200],
    ]
}

// cv::Matx<float,3,3> * cv::Matx<float,3,1>
fn mul_vec(a: &Mat3, v: [f32; 3]) -> [f32; 3] {
    let mut out = [0f32; 3];
    for i in 0..3 {
        let mut s = a[i][0] * v[0];
        for k in 1..3 {
            s += a[i][k] * v[k];
        }
        out[i] = s;
    }
    out
}

// cv::Matx<float,3,3> * cv::Matx<float,3,3>
fn mul_mat(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let mut s = a[i][0] * b[0][j];
            for k in 1..3 {
                s += a[i][k] * b[k][j];
            }
            out[i][j] = s;
        }
    }
    out
}

// cv::Matx<float,3,3>::inv() (Matx_FastInvOp<_Tp,3,3>). Returns zeros when singular, like cv::Matx.
fn inv3(a: &Mat3) -> Mat3 {
    let det = a[0][0] * (a[1][1] * a[2][2] - a[2][1] * a[1][2])
        - a[0][1] * (a[1][0] * a[2][2] - a[2][0] * a[1][2])
        + a[0][2] * (a[1][0] * a[2][1] - a[2][0] * a[1][1]);
    if det == 0.0 {
        return [[0.0; 3]; 3];
    }
    let d = 1.0f32 / det;
    [
        [
            (a[1][1] * a[2][2] - a[1][2] * a[2][1]) * d,
            (a[0][2] * a[2][1] - a[0][1] * a[2][2]) * d,
            (a[0][1] * a[1][2] - a[0][2] * a[1][1]) * d,
        ],
        [
            (a[1][2] * a[2][0] - a[1][0] * a[2][2]) * d,
            (a[0][0] * a[2][2] - a[0][2] * a[2][0]) * d,
            (a[0][2] * a[1][0] - a[0][0] * a[1][2]) * d,
        ],
        [
            (a[1][0] * a[2][1] - a[1][1] * a[2][0]) * d,
            (a[0][1] * a[2][0] - a[0][0] * a[2][1]) * d,
            (a[0][0] * a[1][1] - a[0][1] * a[1][0]) * d,
        ],
    ]
}

// Eigen decomposition of a symmetric 3x3 matrix (cyclic Jacobi). Returns (eigenvalues, eigenvectors as columns of v).
fn jacobi_eigen3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..64 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off == 0.0 {
            break;
        }
        for (p, q) in [(0usize, 1usize), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let akp = a[k][p];
                let akq = a[k][q];
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let apk = a[p][k];
                let aqk = a[q][k];
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for k in 0..3 {
                let vkp = v[k][p];
                let vkq = v[k][q];
                v[k][p] = c * vkp - s * vkq;
                v[k][q] = s * vkp + c * vkq;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}

/// color_correction::get_adaptation_matrix<AT>(actual, desired)
pub fn get_adaptation_matrix(transform: &Mat3, actual: (f32, f32, f32), desired: (f32, f32, f32)) -> Mat3 {
    let m1 = mul_vec(transform, [actual.0, actual.1, actual.2]);
    let m2 = mul_vec(transform, [desired.0, desired.1, desired.2]);

    let mut d = [[0f32; 3]; 3];
    for i in 0..3 {
        d[i][i] = m2[i] / m1[i];
    }
    mul_mat(&mul_mat(&inv3(transform), &d), transform)
}

/// color_correction::get_moore_penrose_lsm(actual, desired); both are Nx3 (one RGB triple per row).
pub fn get_moore_penrose_lsm(actual: &[[f32; 3]], desired: &[[f32; 3]]) -> Mat3 {
    assert_eq!(actual.len(), desired.len());
    // y = actual^T (3xN), x = desired^T (3xN); result = x * pinv(y).
    // With M = y*y^T = V diag(l) V^T, pinv(y) = y^T * V diag(1/l) V^T.
    let mut m = [[0f64; 3]; 3];
    for row in actual {
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] as f64 * row[j] as f64;
            }
        }
    }
    let (l, v) = jacobi_eigen3(m);

    // cv::SVD::backSubst drops singular values below FLT_EPSILON * sum(w)
    let w: [f64; 3] = [l[0].max(0.0).sqrt(), l[1].max(0.0).sqrt(), l[2].max(0.0).sqrt()];
    let threshold = (w[0] + w[1] + w[2]) * f32::EPSILON as f64;
    let mut inv_m = [[0f64; 3]; 3];
    for k in 0..3 {
        if w[k] > threshold {
            let il = 1.0 / l[k];
            for i in 0..3 {
                for j in 0..3 {
                    inv_m[i][j] += il * v[i][k] * v[j][k];
                }
            }
        }
    }

    let mut out = [[0f32; 3]; 3];
    for r in 0..3 {
        for s in 0..3 {
            let mut acc = 0f64;
            for (a, d) in actual.iter().zip(desired.iter()) {
                // pinv(y)[n][s] = sum_c y[c][n] * inv_m[c][s]
                let p: f64 = (0..3).map(|c| a[c] as f64 * inv_m[c][s]).sum();
                acc += d[r] as f64 * p;
            }
            out[r][s] = acc as f32;
        }
    }
    out
}

/// color_correction
#[derive(Clone, Debug, PartialEq)]
pub struct ColorCorrection {
    m: Mat3,
    active: bool,
}

impl Default for ColorCorrection {
    fn default() -> Self {
        ColorCorrection { m: [[0.0; 3]; 3], active: false }
    }
}

impl ColorCorrection {
    pub fn new(m: Mat3) -> Self {
        ColorCorrection { m, active: true }
    }

    pub fn update(&mut self, m: Mat3) {
        self.m = m;
        self.active = true;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn transform(&self, r: f32, g: f32, b: f32) -> (f32, f32, f32) {
        let t = mul_vec(&self.m, [r, g, b]);
        (t[0], t[1], t[2])
    }

    pub fn mat(&self) -> Mat3 {
        self.m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_mat_close(actual: &Mat3, expected: [[f32; 3]; 3], tol: f32) {
        for i in 0..3 {
            for j in 0..3 {
                assert!(
                    (actual[i][j] - expected[i][j]).abs() <= tol,
                    "[{i}][{j}]: {} vs {}",
                    actual[i][j],
                    expected[i][j]
                );
            }
        }
    }

    // color_correctionTest/testTransform
    #[test]
    fn test_transform() {
        let mat = get_adaptation_matrix(&von_kries(), (192.0, 255.0, 255.0), (255.0, 255.0, 255.0));
        assert_mat_close(
            &mat,
            [
                [1.0655777, 0.2109226, -0.013239831],
                [0.023168325, 0.98723376, -0.0046780901],
                [0.0, 0.0, 1.0],
            ],
            1e-5,
        );

        let c = ColorCorrection::new(mat).transform(180.0, 98.0, 255.0);
        assert!((c.0 as f64 - 209.09822971).abs() <= 1.0);
        assert!((c.1 as f64 - 99.72629027).abs() <= 1.0);
        assert!((c.2 as f64 - 255.0).abs() <= 1.0);
    }

    fn desired5() -> Vec<[f32; 3]> {
        vec![
            [0.0, 255.0, 0.0],
            [0.0, 255.0, 255.0],
            [255.0, 255.0, 0.0],
            [255.0, 0.0, 255.0],
            [255.0, 255.0, 255.0],
        ]
    }

    // color_correctionTest/testComputeMoorePenrose
    #[test]
    fn test_compute_moore_penrose() {
        let actual = [
            [0.0, 142.31060606, 0.0],
            [0.0, 148.75, 148.75],
            [148.75, 148.75, 0.0],
            [148.75, 0.0, 148.75],
            [255.0, 255.0, 255.0],
        ];
        let mat = get_moore_penrose_lsm(&actual, &desired5());
        assert_mat_close(
            &mat,
            [
                [1.5223049, -0.10023587, -0.19198087],
                [-0.20533442, 1.6441474, -0.20533434],
                [-0.19198078, -0.10023584, 1.5223049],
            ],
            1e-4,
        );
    }

    // color_correctionTest/testComputeMoorePenrose.2
    #[test]
    fn test_compute_moore_penrose_2() {
        let actual = [
            [14.58901515, 115.74431818, 39.88320707],
            [19.34027778, 124.4375, 115.37152778],
            [140.70486111, 137.45833333, 65.50694444],
            [131.59722222, 41.22222222, 104.84027778],
            [171.625, 163.625, 158.875],
        ];
        let mat = get_moore_penrose_lsm(&actual, &desired5());
        assert_mat_close(
            &mat,
            [
                [2.0261116, -0.21691091, -0.19806443],
                [-0.43822661, 2.4562523, -0.41700464],
                [-0.55769891, -1.1443435, 3.4819376],
            ],
            1e-3,
        );
    }

    #[test]
    fn default_is_inactive() {
        let cc = ColorCorrection::default();
        assert!(!cc.active());
        let mut cc = cc;
        cc.update(bradford());
        assert!(cc.active());
    }
}
