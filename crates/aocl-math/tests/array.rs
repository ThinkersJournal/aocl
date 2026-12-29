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

// Every third-batch wrapper not covered above, so a wrapper wired to the wrong symbol fails.
#[test]
fn third_batch_every_remaining_wrapper() {
    fn close(name: &str, got: &[f64], want: &[f64], tol: f64) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() <= tol, "{name}: got {got:?}, want {want:?}");
        }
    }
    fn close32(name: &str, got: &[f32], want: &[f32]) {
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() <= 1e-5, "{name}: got {got:?}, want {want:?}");
        }
    }
    let x = [0.1f64, 0.25, 0.5, 0.9];
    let xf = x.map(|v| v as f32);
    let yf = [2.0f32, 4.0, 0.25, 3.0];
    let (mut d, mut f) = ([0.0f64; 4], [0.0f32; 4]);

    array::acos(&x, &mut d).unwrap();
    close("acos", &d, &x.map(f64::acos), 1e-12);
    array::asin(&x, &mut d).unwrap();
    close("asin", &d, &x.map(f64::asin), 1e-12);

    // Reference values of erfc(x) at x.
    let erfc = [
        0.887537083981715,
        0.723673609831763,
        0.479500122186953,
        0.203091787577167,
    ];
    array::erfc(&x, &mut d).unwrap();
    close("erfc", &d, &erfc, 1e-12);
    array::erfcf(&xf, &mut f).unwrap();
    close32("erfcf", &f, &erfc.map(|v| v as f32));

    // The inverses are checked by round trip through the forward function.
    array::erfcinv(&erfc, &mut d).unwrap();
    close("erfcinv", &d, &x, 1e-10);
    array::erfinv(&erfc.map(|v| 1.0 - v), &mut d).unwrap();
    close("erfinv", &d, &x, 1e-10);
    let cdf = [
        0.539827837277029,
        0.5987063256829237,
        0.6914624612740131,
        0.8159398746532405,
    ];
    array::cdfnorm(&x, &mut d).unwrap();
    close("cdfnorm", &d, &cdf, 1e-12);
    array::cdfnorminv(&cdf, &mut d).unwrap();
    close("cdfnorminv", &d, &x, 1e-10);

    array::acosf(&xf, &mut f).unwrap();
    close32("acosf", &f, &xf.map(f32::acos));
    array::asinf(&xf, &mut f).unwrap();
    close32("asinf", &f, &xf.map(f32::asin));
    array::atanf(&xf, &mut f).unwrap();
    close32("atanf", &f, &xf.map(f32::atan));
    array::coshf(&xf, &mut f).unwrap();
    close32("coshf", &f, &xf.map(f32::cosh));
    let neg = [-1.5f32, 2.5, -0.25, 0.0];
    array::fabsf(&neg, &mut f).unwrap();
    close32("fabsf", &f, &neg.map(f32::abs));
    array::roundf(&neg, &mut f).unwrap();
    close32("roundf", &f, &neg.map(f32::round));
    array::divf(&xf, &yf, &mut f).unwrap();
    close32(
        "divf",
        &f,
        &std::array::from_fn::<f32, 4, _>(|i| xf[i] / yf[i]),
    );
    array::fminf(&xf, &yf, &mut f).unwrap();
    close32(
        "fminf",
        &f,
        &std::array::from_fn::<f32, 4, _>(|i| xf[i].min(yf[i])),
    );
}

/// Distinct values per argument, so a swapped output or parameter shows.
#[test]
fn sincos_powx_linearfrac() {
    // 11 elements: exercises both a vector body and a tail.
    let x: [f64; 11] = std::array::from_fn(|i| 0.3 + 0.17 * i as f64);
    let y: [f64; 11] = std::array::from_fn(|i| 1.1 + 0.05 * i as f64);
    let (mut a, mut b) = ([0.0; 11], [0.0; 11]);
    array::sincos(&x, &mut a, &mut b).unwrap();
    for i in 0..11 {
        assert!((a[i] - x[i].sin()).abs() < 1e-12 && (b[i] - x[i].cos()).abs() < 1e-12);
    }
    array::powx(&x, 2.5, &mut a).unwrap();
    for i in 0..11 {
        assert!((a[i] - x[i].powf(2.5)).abs() < 1e-12 * a[i].abs().max(1.0));
    }
    array::linearfrac(&x, &y, 2.0, 3.0, 5.0, 7.0, &mut a).unwrap();
    for i in 0..11 {
        let want = (2.0 * x[i] + 3.0) / (5.0 * y[i] + 7.0);
        assert!((a[i] - want).abs() < 1e-12, "{} {want}", a[i]);
    }

    let xf = x.map(|v| v as f32);
    let yf = y.map(|v| v as f32);
    let (mut c, mut d) = ([0.0f32; 11], [0.0f32; 11]);
    array::sincosf(&xf, &mut c, &mut d).unwrap();
    for i in 0..11 {
        assert!((c[i] - xf[i].sin()).abs() < 1e-5 && (d[i] - xf[i].cos()).abs() < 1e-5);
    }
    array::powxf(&xf, 2.5, &mut c).unwrap();
    for i in 0..11 {
        assert!((c[i] - xf[i].powf(2.5)).abs() < 1e-5 * c[i].abs().max(1.0));
    }
    array::linearfracf(&xf, &yf, 2.0, 3.0, 5.0, 7.0, &mut c).unwrap();
    for i in 0..11 {
        let want = (2.0 * xf[i] + 3.0) / (5.0 * yf[i] + 7.0);
        assert!((c[i] - want).abs() < 1e-5, "{} {want}", c[i]);
    }

    assert!(array::sincos(&x, &mut a, &mut b[..10]).is_err());
    assert!(array::powx(&x[..10], 2.0, &mut a).is_err());
    assert!(array::linearfrac(&x, &y[..10], 1.0, 0.0, 1.0, 0.0, &mut a).is_err());
}

/// Scalar inverse and normal-distribution functions, checked against identities.
#[test]
fn scalar_erfc_and_inverses() {
    for x in [-1.3f64, -0.2, 0.4, 1.7] {
        assert!((aocl_math::erfc(x) - (1.0 - aocl_math::erf(x))).abs() < 1e-12);
        assert!((aocl_math::erfcf(x as f32) - (1.0 - aocl_math::erff(x as f32))).abs() < 1e-5);
        assert!((aocl_math::erfinv(aocl_math::erf(x)) - x).abs() < 1e-9);
        assert!((aocl_math::erfcinv(aocl_math::erfc(x)) - x).abs() < 1e-9);
        assert!((aocl_math::cdfnorminv(aocl_math::cdfnorm(x)) - x).abs() < 1e-9);
    }
    assert!((aocl_math::cdfnorm(0.0) - 0.5).abs() < 1e-15);
    assert!((aocl_math::cdfnorm(1.0) - 0.841_344_746_068_542_9).abs() < 1e-12);
}
