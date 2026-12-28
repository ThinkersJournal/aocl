//! Caller-supplied pivot arrays with out-of-range values must be refused, and real ones accepted.
use aocl_lapack::*;

macro_rules! refused {
    ($e:expr) => {
        assert!(matches!($e, Err(Error::InvalidArgument(_))), stringify!($e))
    };
}

const LU_BAD: [[Int; 2]; 4] = [[1, 200_000_000], [0, 2], [-1, -1], [3, 2]];
const BK_BAD: [[Int; 2]; 6] = [
    [1, 200_000_000],
    [0, 2],
    [-3, -3],
    [-1, 2],
    [1, -1],
    [Int::MIN, Int::MIN],
];

macro_rules! typed {
    ($name:ident, $t:ty, $one:expr, $zero:expr, $getrs:ident, $getri:ident, $sytrf:ident, $sytrs:ident, $sytri:ident) => {
        #[test]
        fn $name() {
            let (o, z): ($t, $t) = ($one, $zero);
            let a = [o, z, z, o];
            let mut m = a;
            let mut b = [o, z];
            for p in LU_BAD {
                refused!(getrs::<$t>(Trans::No, 2, &a, &p, &mut b));
                refused!(getri::<$t>(2, &mut m, &p));
            }
            for p in BK_BAD {
                refused!($sytrs(Uplo::Upper, 2, 1, &a, 2, &p, &mut b, 1));
                refused!($sytri(Uplo::Upper, 2, &mut m, 2, &p));
            }
            // [[0,1],[1,0]] forces a 2x2 pivot block: its negative pair must still be accepted.
            for uplo in [Uplo::Upper, Uplo::Lower] {
                let mut f = [z, o, o, z];
                let mut p = [0 as Int; 2];
                $sytrf(uplo, 2, &mut f, 2, &mut p).unwrap();
                assert!(p[0] < 0 && p[0] == p[1], "{p:?}");
                let mut x = [o, z];
                $sytrs(uplo, 2, 1, &f, 2, &p, &mut x, 1).unwrap();
                assert_eq!(x, [z, o]);
                $sytri(uplo, 2, &mut f, 2, &p).unwrap();
            }
        }
    };
}
typed!(pivots_f64, f64, 1.0, 0.0, getrs, getri, dsytrf, dsytrs, dsytri);
typed!(pivots_f32, f32, 1.0, 0.0, getrs, getri, ssytrf, ssytrs, ssytri);
typed!(
    pivots_c64,
    Complex64,
    Complex64::ONE,
    Complex64::ZERO,
    getrs,
    getri,
    zsytrf,
    zsytrs,
    zsytri
);
typed!(
    pivots_c32,
    Complex32,
    Complex32::ONE,
    Complex32::ZERO,
    getrs,
    getri,
    csytrf,
    csytrs,
    csytri
);

#[test]
fn pivots_hermitian_and_band() {
    let (o, z) = (Complex64::ONE, Complex64::ZERO);
    let (o32, z32) = (Complex32::ONE, Complex32::ZERO);
    let (a, a32) = ([o, z, z, o], [o32, z32, z32, o32]);
    let (mut m, mut m32) = (a, a32);
    let (mut b, mut b32) = ([o, z], [o32, z32]);
    for p in BK_BAD {
        refused!(zhetrs(Uplo::Upper, 2, 1, &a, 2, &p, &mut b, 1));
        refused!(chetrs(Uplo::Upper, 2, 1, &a32, 2, &p, &mut b32, 1));
        refused!(zhetri(Uplo::Upper, 2, &mut m, 2, &p));
        refused!(chetri(Uplo::Upper, 2, &mut m32, 2, &p));
        refused!(hetrs_generic(&a, &p));
    }
    let ab = [0.0_f64; 8];
    let mut x = [1.0_f64, 1.0];
    for p in LU_BAD {
        refused!(<f64 as Scalar>::gbtrs(
            Layout::RowMajor,
            Trans::No,
            2,
            1,
            1,
            1,
            &ab,
            4,
            &p,
            &mut x,
            1
        ));
    }
}

fn hetrs_generic(a: &[Complex64], p: &[Int]) -> Result<()> {
    let mut b = [Complex64::ONE, Complex64::ZERO];
    <Complex64 as ComplexScalar>::hetrs(Layout::RowMajor, Uplo::Upper, 2, 1, a, 2, p, &mut b, 1)
}
