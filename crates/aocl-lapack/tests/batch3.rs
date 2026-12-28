//! `trevc`, `ggsvd3`, `gtsvx`, `getrf2`: expected values are fixed by construction, never taken from the library.
use aocl_lapack::*;

fn close(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() < tol, "|{a} - {b}| >= {tol}");
}

#[test]
fn trevc_right_vectors_satisfy_the_eigen_equation() {
    let t = [1.0_f64, 1.0, 0.0, 2.0];
    let mut vr = [0.0; 4];
    dtrevc(EigenSide::Right, false, 2, &t, 2, &mut [], 2, &mut vr, 2).unwrap();
    for (c, lambda) in [1.0, 2.0].into_iter().enumerate() {
        let (x, y) = (vr[c], vr[2 + c]);
        assert!(x.abs() + y.abs() > 0.5);
        close(x + y, lambda * x, 1e-12);
        close(2.0 * y, lambda * y, 1e-12);
    }
    let z = Complex64::ZERO;
    let one = Complex64::ONE;
    let mut t = [one, one, z, Complex64::new(2.0, 0.0)];
    let mut vl = [z; 4];
    ztrevc(EigenSide::Left, false, 2, &mut t, 2, &mut vl, 2, &mut [], 2).unwrap();
    // left vector for eigenvalue 2 is e2
    close(vl[1].re, 0.0, 1e-12);
    assert!(vl[3].re.abs() > 0.5);
}

#[test]
fn trevc_refuses_non_schur_and_short_buffers() {
    let t = [1.0_f64, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0];
    let mut v = [0.0; 9];
    assert!(dtrevc(EigenSide::Right, false, 3, &t, 3, &mut [], 3, &mut v, 3).is_err());
    let t = [1.0_f64, 1.0, 0.0, 2.0];
    assert!(dtrevc(
        EigenSide::Right,
        false,
        2,
        &t,
        2,
        &mut [],
        2,
        &mut [0.0; 3],
        2
    )
    .is_err());
    assert!(dtrevc(
        EigenSide::Both,
        false,
        2,
        &t,
        2,
        &mut [],
        2,
        &mut [0.0; 4],
        2
    )
    .is_err());
}

#[test]
fn ggsvd3_against_identity_gives_the_singular_values() {
    let mut a = [3.0_f64, 0.0, 0.0, 4.0];
    let mut b = [1.0_f64, 0.0, 0.0, 1.0];
    let (mut al, mut be) = ([0.0; 2], [0.0; 2]);
    let (mut u, mut v, mut q) = ([0.0; 4], [0.0; 4], [0.0; 4]);
    let (k, l) = dggsvd3(
        2,
        2,
        2,
        &mut a,
        2,
        &mut b,
        2,
        &mut al,
        &mut be,
        Some((&mut u, 2)),
        Some((&mut v, 2)),
        Some((&mut q, 2)),
    )
    .unwrap();
    assert_eq!((k, l), (0, 2));
    let mut s = [al[0] / be[0], al[1] / be[1]];
    s.sort_by(f64::total_cmp);
    close(s[0], 3.0, 1e-12);
    close(s[1], 4.0, 1e-12);

    let z = Complex64::ZERO;
    let mut a = [Complex64::new(0.0, 5.0), z, z, Complex64::new(2.0, 0.0)];
    let mut b = [Complex64::ONE, z, z, Complex64::ONE];
    zggsvd3(
        2, 2, 2, &mut a, 2, &mut b, 2, &mut al, &mut be, None, None, None,
    )
    .unwrap();
    let mut s = [al[0] / be[0], al[1] / be[1]];
    s.sort_by(f64::total_cmp);
    close(s[0], 2.0, 1e-12);
    close(s[1], 5.0, 1e-12);
    assert!(zggsvd3(
        2,
        2,
        2,
        &mut a,
        2,
        &mut b,
        2,
        &mut al[..1],
        &mut be,
        None,
        None,
        None
    )
    .is_err());
}

#[test]
fn gtsvx_solves_reuses_factors_and_checks_pivots() {
    let (dl, d, du) = ([1.0_f64, 1.0], [2.0_f64, 2.0, 2.0], [1.0_f64, 1.0]);
    let b = [3.0_f64, 4.0, 3.0];
    let (mut dlf, mut df, mut duf, mut du2) = ([0.0; 2], [0.0; 3], [0.0; 2], [0.0; 1]);
    let mut ipiv = [0 as Int; 3];
    let (mut x, mut ferr, mut berr) = ([0.0; 3], [0.0; 1], [0.0; 1]);
    for factored in [false, true] {
        x = [0.0; 3];
        let c = dgtsvx(
            factored,
            Trans::No,
            3,
            1,
            &dl,
            &d,
            &du,
            &mut dlf,
            &mut df,
            &mut duf,
            &mut du2,
            &mut ipiv,
            &b,
            1,
            &mut x,
            1,
            &mut ferr,
            &mut berr,
        )
        .unwrap();
        assert!(!c.ill_conditioned && c.rcond > 0.01);
        for v in x {
            close(v, 1.0, 1e-12);
        }
    }
    for bad in [[0, 2, 3], [3, 2, 3], [1, 2, 4], [1, 2, -3]] {
        let mut p: [Int; 3] = bad;
        assert!(dgtsvx(
            true,
            Trans::No,
            3,
            1,
            &dl,
            &d,
            &du,
            &mut dlf,
            &mut df,
            &mut duf,
            &mut du2,
            &mut p,
            &b,
            1,
            &mut x,
            1,
            &mut ferr,
            &mut berr,
        )
        .is_err());
    }
}

#[test]
fn getrf2_factors_then_getrs_solves() {
    let mut a = [4.0_f64, 3.0, 6.0, 3.0];
    let mut ipiv = [0 as Int; 2];
    dgetrf2(2, 2, &mut a, 2, &mut ipiv).unwrap();
    let mut b = [7.0_f64, 9.0];
    getrs::<f64>(Trans::No, 2, &a, &ipiv, &mut b).unwrap();
    close(b[0], 1.0, 1e-12);
    close(b[1], 1.0, 1e-12);
    assert!(dgetrf2(2, 2, &mut a, 2, &mut ipiv[..1]).is_err());
}
