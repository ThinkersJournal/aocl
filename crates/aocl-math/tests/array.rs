use aocl_math::array;

#[test]
fn exp_matches_scalar_within_tolerance() {
    let src: Vec<f64> = (0..37).map(|i| i as f64 * 0.1 - 1.5).collect();
    let mut dst = vec![0.0; src.len()];
    array::exp(&src, &mut dst).unwrap();
    for (x, y) in src.iter().zip(&dst) {
        assert!(
            (y - aocl_math::exp(*x)).abs() <= 1e-12 * y.abs().max(1.0),
            "{x}: {y}"
        );
    }
}

#[test]
fn f32_add_and_empty() {
    let (a, b) = ([1.0f32, 2.0, 3.0], [10.0f32, 20.0, 30.0]);
    let mut c = [0.0f32; 3];
    array::addf(&a, &b, &mut c).unwrap();
    assert_eq!(c, [11.0, 22.0, 33.0]);
    array::sin(&[], &mut []).unwrap();
}

#[test]
fn length_mismatch_is_rejected_before_the_library() {
    let mut dst = [0.0f64; 2];
    assert!(array::exp(&[1.0, 2.0, 3.0], &mut dst).is_err());
    assert!(array::mul(&[1.0], &[1.0, 2.0], &mut [0.0]).is_err());
}

#[test]
fn second_batch_matches_scalar() {
    let x = [0.5f64, 1.0, 2.0, 8.0];
    let y = [3.0f64, 0.25, 2.0, 1.0];
    let mut d = [0.0f64; 4];
    aocl_math::array::sub(&x, &y, &mut d).unwrap();
    for i in 0..4 {
        assert_eq!(d[i], x[i] - y[i]);
    }
    aocl_math::array::fmax(&x, &y, &mut d).unwrap();
    for i in 0..4 {
        assert_eq!(d[i], x[i].max(y[i]));
    }
    aocl_math::array::pow(&x, &y, &mut d).unwrap();
    for i in 0..4 {
        assert!((d[i] - x[i].powf(y[i])).abs() <= 1e-12 * x[i].powf(y[i]).abs());
    }
    aocl_math::array::cbrt(&x, &mut d).unwrap();
    for i in 0..4 {
        assert!((d[i] - x[i].cbrt()).abs() <= 1e-12 * x[i].cbrt().abs());
    }
    aocl_math::array::log10(&x, &mut d).unwrap();
    for i in 0..4 {
        assert!((d[i] - x[i].log10()).abs() <= 1e-12);
    }
}

#[test]
fn third_batch_matches_scalar() {
    let x = [0.1f64, 0.25, 0.5, 0.9];
    let y = [2.0f64, 4.0, 0.5, 3.0];
    let mut d = [0.0f64; 4];
    aocl_math::array::div(&x, &y, &mut d).unwrap();
    for i in 0..4 {
        assert!((d[i] - x[i] / y[i]).abs() <= 1e-15);
    }
    aocl_math::array::fmin(&x, &y, &mut d).unwrap();
    for i in 0..4 {
        assert_eq!(d[i], x[i].min(y[i]));
    }
    aocl_math::array::atan(&x, &mut d).unwrap();
    for i in 0..4 {
        assert!((d[i] - x[i].atan()).abs() <= 1e-12);
    }
    aocl_math::array::cosh(&x, &mut d).unwrap();
    for i in 0..4 {
        assert!((d[i] - x[i].cosh()).abs() <= 1e-12);
    }
    let neg = [-1.5f64, 2.5, -0.25, 0.0];
    aocl_math::array::fabs(&neg, &mut d).unwrap();
    assert_eq!(d, [1.5, 2.5, 0.25, 0.0]);
    aocl_math::array::round(&neg, &mut d).unwrap();
    assert_eq!(d, [-2.0, 3.0, -0.0, 0.0]);
}
