//! 2-D / 3-D real transforms checked against the complex DFT of the same data, and by round trip.
use aocl_fft::*;

macro_rules! check {
    ($t:ty, $dims:expr, $tol:expr, $fwd:expr, $inv:expr, $full:expr) => {{
        let dims: &[usize] = &$dims;
        let total: usize = dims.iter().product();
        let last = dims[dims.len() - 1];
        let half = total / last * (last / 2 + 1);
        // asymmetric data, so a transposed or swapped dimension shows
        let data: Vec<$t> = (0..total)
            .map(|i| ((i * i) % 17) as $t - 0.3 * i as $t)
            .collect();
        let mut input = data.clone();
        let mut spec = vec![[0.0 as $t; 2]; half];
        $fwd(&mut input, &mut spec).unwrap();
        let mut full: Vec<[$t; 2]> = data.iter().map(|&v| [v, 0.0]).collect();
        $full(&mut full);
        for (row, chunk) in spec.chunks(last / 2 + 1).enumerate() {
            for (k, c) in chunk.iter().enumerate() {
                let want = full[row * last + k];
                assert!(
                    (c[0] - want[0]).abs() < $tol && (c[1] - want[1]).abs() < $tol,
                    "{dims:?} {row} {k}"
                );
            }
        }
        let mut back = vec![0.0 as $t; total];
        $inv(&mut spec, &mut back).unwrap();
        for (b, d) in back.iter().zip(&data) {
            assert!((b / total as $t - d).abs() < $tol, "{dims:?} round trip");
        }
    }};
}

#[test]
fn real_2d_and_3d_match_the_complex_dft() {
    check!(
        f64,
        [3, 5],
        1e-9,
        |i: &mut [f64], o: &mut [[f64; 2]]| r2c_2d(3, 5, i, o),
        |i: &mut [[f64; 2]], o: &mut [f64]| c2r_2d(3, 5, i, o),
        |d: &mut [[f64; 2]]| dft_2d_inplace(Direction::Forward, 3, 5, d).unwrap()
    );
    check!(
        f64,
        [2, 3, 4],
        1e-9,
        |i: &mut [f64], o: &mut [[f64; 2]]| r2c_3d(2, 3, 4, i, o),
        |i: &mut [[f64; 2]], o: &mut [f64]| c2r_3d(2, 3, 4, i, o),
        |d: &mut [[f64; 2]]| dft_3d_inplace(Direction::Forward, 2, 3, 4, d).unwrap()
    );
    check!(
        f32,
        [4, 6],
        1e-2,
        |i: &mut [f32], o: &mut [[f32; 2]]| r2c_2d_f32(4, 6, i, o),
        |i: &mut [[f32; 2]], o: &mut [f32]| c2r_2d_f32(4, 6, i, o),
        |d: &mut [[f32; 2]]| dft_2d_inplace_f32(Direction::Forward, 4, 6, d).unwrap()
    );
    check!(
        f32,
        [2, 3, 5],
        1e-2,
        |i: &mut [f32], o: &mut [[f32; 2]]| r2c_3d_f32(2, 3, 5, i, o),
        |i: &mut [[f32; 2]], o: &mut [f32]| c2r_3d_f32(2, 3, 5, i, o),
        |d: &mut [[f32; 2]]| dft_3d_inplace_f32(Direction::Forward, 2, 3, 5, d).unwrap()
    );
}

#[test]
fn short_buffers_and_overflow_are_refused() {
    let mut r = vec![0.0f64; 15];
    let mut c = vec![[0.0f64; 2]; 9];
    assert!(r2c_2d(3, 5, &mut r[..14], &mut c).is_err());
    assert!(r2c_2d(3, 5, &mut r, &mut c[..8]).is_err());
    assert!(c2r_2d(3, 5, &mut c[..8], &mut r).is_err());
    assert!(c2r_2d(3, 5, &mut c, &mut r[..14]).is_err());
    assert!(r2c_3d(usize::MAX, 2, 2, &mut r, &mut c).is_err());
    assert!(r2c_2d(0, 5, &mut r[..0], &mut c[..0]).is_ok());
}
