//! Safe wrappers for AOCL-LAPACK (libFLAME) via the LAPACKE C interface.
//!
//! Comprehensive linear-solver coverage across `f32`, `f64`, `Complex32`,
//! and `Complex64`:
//! - General LU: `gesv`, `getrf`, `getrs`, `getri`.
//! - Cholesky (positive-definite): `posv`, `potrf`, `potrs`, `potri`.
//! - Symmetric indefinite (Bunch-Kaufman): `sysv`, `sytrf`, `sytrs`.
//! - Hermitian indefinite (complex only): `hesv`, `hetrf`, `hetrs`.
//! - General banded: `gbsv`, `gbtrf`, `gbtrs`.
//! - Tridiagonal: `gtsv`, `ptsv`.
//! - Least squares: `gels`.
//!
//! Plus factorizations:
//! - QR: `geqrf`. LQ: `gelqf`.

#![allow(
    clippy::too_many_arguments,
    reason = "wrappers mirror the C API's argument lists"
)]
#![warn(missing_debug_implementations)]
#![cfg_attr(docsrs, feature(doc_cfg))]

pub use aocl_error::{Error, Result};

/// The library's integer type: 32-bit under LP64, 64-bit with the `ilp64` feature (pivots, ranks, `info` and every
/// dimension argument are this type). Under LP64 it is `i32`, so the public API is unchanged there.
#[cfg(not(feature = "ilp64"))]
pub type Int = i32;
/// The library's integer type: 32-bit under LP64, 64-bit with the `ilp64` feature.
#[cfg(feature = "ilp64")]
pub type Int = i64;
use aocl_lapack_sys as sys;
use aocl_types::sealed::Sealed;
pub use aocl_types::{Complex32, Complex64, Layout, Trans, Uplo};

use std::os::raw::c_char;

// LAPACKE's `matrix_layout` argument is a C `int` even in ILP64 builds (only `lapack_int` widens), so it stays `i32`.
const ROW_MAJOR: i32 = 101;
const COL_MAJOR: i32 = 102;

fn layout_raw(l: Layout) -> i32 {
    match l {
        Layout::RowMajor => ROW_MAJOR,
        Layout::ColMajor => COL_MAJOR,
    }
}

fn uplo_char(u: Uplo) -> c_char {
    match u {
        Uplo::Upper => b'U' as c_char,
        Uplo::Lower => b'L' as c_char,
    }
}

fn trans_char(t: Trans) -> c_char {
    match t {
        Trans::No => b'N' as c_char,
        Trans::T => b'T' as c_char,
        Trans::C => b'C' as c_char,
    }
}

fn map_info(component: &'static str, info: Int) -> Result<()> {
    use std::cmp::Ordering;
    match info.cmp(&0) {
        Ordering::Equal => Ok(()),
        Ordering::Less => Err(Error::Status {
            component,
            code: info as i64,
            message: format!("argument {} had an illegal value", -info),
        }),
        Ordering::Greater => Err(Error::Status {
            component,
            code: info as i64,
            message: format!("matrix singular or factor failed at index {info}"),
        }),
    }
}

/// Check that a vector argument has at least `need` elements: LAPACKE does not (a pivot, tau or eigenvalue buffer one element short is
/// read or written past its end; access violation on AOCL 6.0.68, `tests/generic_lengths.rs`).
fn check_vec(what: &str, len: usize, need: usize) -> Result<()> {
    if len < need {
        return Err(Error::InvalidArgument(format!(
            "{what}: length {len} < {need}"
        )));
    }
    Ok(())
}

/// The first `n` entries of an LU pivot array must be row numbers of the matrix.
fn check_lu_pivots(what: &str, ipiv: &[Int], n: usize) -> Result<()> {
    check_vec(what, ipiv.len(), n)?;
    for (i, &p) in ipiv[..n].iter().enumerate() {
        if p < 1 || p as u64 > n as u64 {
            return Err(Error::InvalidArgument(format!(
                "{what}[{i}] = {p} is not in 1..={n}"
            )));
        }
    }
    Ok(())
}

/// As [`check_lu_pivots`] for Bunch-Kaufman pivots: a 2x2 block is two equal negative entries next to each other.
fn check_bk_pivots(what: &str, ipiv: &[Int], n: usize) -> Result<()> {
    check_vec(what, ipiv.len(), n)?;
    let mut i = 0;
    while i < n {
        let p = ipiv[i];
        let paired = p < 0 && ipiv[..n].get(i + 1) == Some(&p);
        if p == 0 || p.unsigned_abs() as u64 > n as u64 || (p < 0 && !paired) {
            return Err(Error::InvalidArgument(format!(
                "{what}[{i}] = {p} is not a Bunch-Kaufman pivot for order {n}"
            )));
        }
        i += if paired { 2 } else { 1 };
    }
    Ok(())
}

fn check_matrix(
    name: &str,
    layout: Layout,
    rows: usize,
    cols: usize,
    ld: usize,
    slice_len: usize,
) -> Result<()> {
    let (lead, trail) = match layout {
        Layout::RowMajor => (rows, cols),
        Layout::ColMajor => (cols, rows),
    };
    if ld < trail.max(1) {
        return Err(Error::InvalidArgument(format!(
            "{name}: leading dimension {ld} < {trail}"
        )));
    }
    if rows == 0 || cols == 0 {
        return Ok(());
    }
    let needed = (lead - 1) * ld + trail;
    if slice_len < needed {
        return Err(Error::InvalidArgument(format!(
            "{name}: slice length {slice_len} too small (need {needed})"
        )));
    }
    Ok(())
}

// =========================================================================
//   Trait definitions
// =========================================================================

/// Element type usable with the wrapped LAPACK routines.
pub trait Scalar: Copy + Sized + Sealed {
    /// Underlying real precision (f32 for f32 / Complex32, f64 for
    /// f64 / Complex64). Used by ptsv's real-diagonal `d` array.
    type Real: Copy + Sized + Sealed;

    // --- General LU ------------------------------------------------------

    /// Solve `A · X = B` for general `n × n` `A` (LU + back-substitution).
    fn gesv(
        layout: Layout,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        ipiv: &mut [Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// LU factorization with partial pivoting.
    fn getrf(
        layout: Layout,
        m: usize,
        n: usize,
        a: &mut [Self],
        lda: usize,
        ipiv: &mut [Int],
    ) -> Result<()>;

    /// Back-substitute using a prior LU factorization.
    fn getrs(
        layout: Layout,
        trans: Trans,
        n: usize,
        nrhs: usize,
        a: &[Self],
        lda: usize,
        ipiv: &[Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Inverse from a prior LU factorization.
    fn getri(layout: Layout, n: usize, a: &mut [Self], lda: usize, ipiv: &[Int]) -> Result<()>;

    // --- Cholesky --------------------------------------------------------

    /// Solve `A · X = B` for symmetric/Hermitian positive-definite `A`.
    fn posv(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Cholesky factorization.
    fn potrf(layout: Layout, uplo: Uplo, n: usize, a: &mut [Self], lda: usize) -> Result<()>;

    /// Back-substitute using a prior Cholesky factorization.
    fn potrs(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        nrhs: usize,
        a: &[Self],
        lda: usize,
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Inverse from a prior Cholesky factorization.
    fn potri(layout: Layout, uplo: Uplo, n: usize, a: &mut [Self], lda: usize) -> Result<()>;

    // --- Symmetric indefinite (Bunch-Kaufman) ----------------------------

    /// Solve `A · X = B` for symmetric indefinite `A` (real or complex
    /// **symmetric**, NOT Hermitian — for complex Hermitian use
    /// [`ComplexScalar::hesv`]).
    fn sysv(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        ipiv: &mut [Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Bunch-Kaufman factorization.
    fn sytrf(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        a: &mut [Self],
        lda: usize,
        ipiv: &mut [Int],
    ) -> Result<()>;

    /// Back-substitute using a prior Bunch-Kaufman factorization.
    fn sytrs(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        nrhs: usize,
        a: &[Self],
        lda: usize,
        ipiv: &[Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    // --- Banded ----------------------------------------------------------

    /// Solve `A · X = B` for general banded `A`.
    fn gbsv(
        layout: Layout,
        n: usize,
        kl: usize,
        ku: usize,
        nrhs: usize,
        ab: &mut [Self],
        ldab: usize,
        ipiv: &mut [Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Banded LU factorization.
    fn gbtrf(
        layout: Layout,
        m: usize,
        n: usize,
        kl: usize,
        ku: usize,
        ab: &mut [Self],
        ldab: usize,
        ipiv: &mut [Int],
    ) -> Result<()>;

    /// Back-substitute using a prior banded LU factorization.
    fn gbtrs(
        layout: Layout,
        trans: Trans,
        n: usize,
        kl: usize,
        ku: usize,
        nrhs: usize,
        ab: &[Self],
        ldab: usize,
        ipiv: &[Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    // --- Tridiagonal -----------------------------------------------------

    /// Solve `A · X = B` for general tridiagonal `A`.
    fn gtsv(
        layout: Layout,
        n: usize,
        nrhs: usize,
        dl: &mut [Self],
        d: &mut [Self],
        du: &mut [Self],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Solve `A · X = B` for symmetric/Hermitian positive-definite
    /// tridiagonal `A`. The main diagonal `d` is **real**; `e` is the
    /// (sub-/super-)diagonal whose precision matches `Self`.
    fn ptsv(
        layout: Layout,
        n: usize,
        nrhs: usize,
        d: &mut [Self::Real],
        e: &mut [Self],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    // --- Least squares ---------------------------------------------------

    /// Solve `min || A·X − B ||₂` (or transposed equivalents).
    fn gels(
        layout: Layout,
        trans: Trans,
        m: usize,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    // --- QR / LQ ---------------------------------------------------------

    /// QR factorization.
    fn geqrf(
        layout: Layout,
        m: usize,
        n: usize,
        a: &mut [Self],
        lda: usize,
        tau: &mut [Self],
    ) -> Result<()>;

    /// LQ factorization.
    fn gelqf(
        layout: Layout,
        m: usize,
        n: usize,
        a: &mut [Self],
        lda: usize,
        tau: &mut [Self],
    ) -> Result<()>;

    // --- Singular Value Decomposition -----------------------------------

    /// SVD via the QR-iteration algorithm. `s` receives `min(m, n)`
    /// singular values in descending order. The job parameters specify
    /// how much of `U` and `V^H` to compute.
    fn gesvd(
        layout: Layout,
        jobu: SvdJob,
        jobvt: SvdJob,
        m: usize,
        n: usize,
        a: &mut [Self],
        lda: usize,
        s: &mut [Self::Real],
        u: &mut [Self],
        ldu: usize,
        vt: &mut [Self],
        ldvt: usize,
        superb: &mut [Self::Real],
    ) -> Result<()>;

    /// SVD via the divide-and-conquer algorithm (typically faster than
    /// gesvd for large matrices).
    fn gesdd(
        layout: Layout,
        jobz: SvdJob,
        m: usize,
        n: usize,
        a: &mut [Self],
        lda: usize,
        s: &mut [Self::Real],
        u: &mut [Self],
        ldu: usize,
        vt: &mut [Self],
        ldvt: usize,
    ) -> Result<()>;

    // --- Advanced least squares -----------------------------------------

    /// Least squares using SVD (handles rank-deficient `A`). On exit
    /// `rank` is the effective numerical rank.
    fn gelsd(
        layout: Layout,
        m: usize,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        b: &mut [Self],
        ldb: usize,
        s: &mut [Self::Real],
        rcond: Self::Real,
        rank: &mut Int,
    ) -> Result<()>;

    /// Least squares using QR with column pivoting.
    fn gelsy(
        layout: Layout,
        m: usize,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        b: &mut [Self],
        ldb: usize,
        jpvt: &mut [Int],
        rcond: Self::Real,
        rank: &mut Int,
    ) -> Result<()>;
}

/// Whether eigendecomposition / SVD routines compute vectors as well
/// as the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Compute {
    /// Compute eigenvalues / singular values only.
    ValuesOnly,
    /// Compute both values and the corresponding vectors.
    ValuesAndVectors,
}

impl Compute {
    fn job_char(self) -> c_char {
        match self {
            Compute::ValuesOnly => b'N' as c_char,
            Compute::ValuesAndVectors => b'V' as c_char,
        }
    }
}

/// Variant for `gesvd` / `gesdd` controlling how much of `U` and `V^H`
/// is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SvdJob {
    /// Compute the full square `U` (m × m) or `V^H` (n × n) matrices.
    All,
    /// Compute only the leading `min(m, n)` columns of `U` / rows of `V^H`.
    Singular,
    /// Compute the corresponding factor in-place inside `A`.
    Overwrite,
    /// Do not compute that factor.
    None,
}

impl SvdJob {
    fn job_char(self) -> c_char {
        match self {
            SvdJob::All => b'A' as c_char,
            SvdJob::Singular => b'S' as c_char,
            SvdJob::Overwrite => b'O' as c_char,
            SvdJob::None => b'N' as c_char,
        }
    }
}

/// Operations defined only for real precisions.
pub trait RealScalar: Scalar<Real = Self> {
    /// Symmetric eigendecomposition: compute eigenvalues (and optionally
    /// eigenvectors) of an `n × n` symmetric matrix.
    /// On exit, `a` contains the eigenvectors when `compute = ValuesAndVectors`.
    /// `w` receives the eigenvalues in ascending order.
    fn syev(
        layout: Layout,
        compute: Compute,
        uplo: Uplo,
        n: usize,
        a: &mut [Self],
        lda: usize,
        w: &mut [Self],
    ) -> Result<()>;

    /// Non-symmetric eigendecomposition for an `n × n` real matrix.
    /// Eigenvalues come back as `wr + i·wi` (real and imaginary parts);
    /// complex conjugate pairs share consecutive entries.
    /// `vl` and `vr` receive left/right eigenvectors when their respective
    /// `compute_*` flags request them; pass empty slices when not needed.
    fn geev(
        layout: Layout,
        compute_left: Compute,
        compute_right: Compute,
        n: usize,
        a: &mut [Self],
        lda: usize,
        wr: &mut [Self],
        wi: &mut [Self],
        vl: &mut [Self],
        ldvl: usize,
        vr: &mut [Self],
        ldvr: usize,
    ) -> Result<()>;
}

/// Operations defined only for complex precisions.
pub trait ComplexScalar: Scalar {
    /// Hermitian indefinite solve.
    fn hesv(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        nrhs: usize,
        a: &mut [Self],
        lda: usize,
        ipiv: &mut [Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Hermitian Bunch-Kaufman factorization.
    fn hetrf(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        a: &mut [Self],
        lda: usize,
        ipiv: &mut [Int],
    ) -> Result<()>;

    /// Back-substitute using a Hermitian Bunch-Kaufman factorization.
    fn hetrs(
        layout: Layout,
        uplo: Uplo,
        n: usize,
        nrhs: usize,
        a: &[Self],
        lda: usize,
        ipiv: &[Int],
        b: &mut [Self],
        ldb: usize,
    ) -> Result<()>;

    /// Hermitian eigendecomposition: compute eigenvalues (real) and
    /// optionally eigenvectors of an `n × n` Hermitian matrix.
    fn heev(
        layout: Layout,
        compute: Compute,
        uplo: Uplo,
        n: usize,
        a: &mut [Self],
        lda: usize,
        w: &mut [Self::Real],
    ) -> Result<()>;

    /// Non-symmetric complex eigendecomposition.
    /// `w` is the array of complex eigenvalues.
    fn geev(
        layout: Layout,
        compute_left: Compute,
        compute_right: Compute,
        n: usize,
        a: &mut [Self],
        lda: usize,
        w: &mut [Self],
        vl: &mut [Self],
        ldvl: usize,
        vr: &mut [Self],
        ldvr: usize,
    ) -> Result<()>;
}

// =========================================================================
//   Real impl (f32, f64)
// =========================================================================

macro_rules! impl_real {
    (
        $t:ty,
        gesv = $gesv:ident, getrf = $getrf:ident, getrs = $getrs:ident, getri = $getri:ident,
        posv = $posv:ident, potrf = $potrf:ident, potrs = $potrs:ident, potri = $potri:ident,
        sysv = $sysv:ident, sytrf = $sytrf:ident, sytrs = $sytrs:ident,
        gbsv = $gbsv:ident, gbtrf = $gbtrf:ident, gbtrs = $gbtrs:ident,
        gtsv = $gtsv:ident, ptsv = $ptsv:ident,
        gels = $gels:ident, geqrf = $geqrf:ident, gelqf = $gelqf:ident,
        syev = $syev:ident, geev = $geev:ident,
        gesvd = $gesvd:ident, gesdd = $gesdd:ident,
        gelsd = $gelsd:ident, gelsy = $gelsy:ident
    ) => {
        impl Scalar for $t {
            type Real = $t;

            fn gesv(
                layout: Layout,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("gesv: A", layout, n, n, lda, a.len())?;
                check_matrix("gesv: B", layout, n, nrhs, ldb, b.len())?;
                check_vec("gesv: ipiv", ipiv.len(), n)?;
                check_matrix("gesv: A", layout, n, n, lda, a.len())?;
                check_matrix("gesv: B", layout, n, nrhs, ldb, b.len())?;
                if ipiv.len() < n {
                    return Err(Error::InvalidArgument(format!(
                        "gesv: ipiv length {} < n={n}",
                        ipiv.len()
                    )));
                }
                let info = unsafe {
                    sys::$gesv(
                        layout_raw(layout),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn getrf(
                layout: Layout,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                check_matrix("getrf: A", layout, m, n, lda, a.len())?;
                check_vec("getrf: ipiv", ipiv.len(), m.min(n))?;
                check_matrix("getrf: A", layout, m, n, lda, a.len())?;
                if ipiv.len() < m.min(n) {
                    return Err(Error::InvalidArgument(format!(
                        "getrf: ipiv length {} < min(m,n)={}",
                        ipiv.len(),
                        m.min(n)
                    )));
                }
                let info = unsafe {
                    sys::$getrf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn getrs(
                layout: Layout,
                trans: Trans,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("getrs: A", layout, n, n, lda, a.len())?;
                check_matrix("getrs: B", layout, n, nrhs, ldb, b.len())?;
                check_lu_pivots("getrs: ipiv", ipiv, n)?;
                check_matrix("getrs: A", layout, n, n, lda, a.len())?;
                check_matrix("getrs: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$getrs(
                        layout_raw(layout),
                        trans_char(trans),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr(),
                        lda as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn getri(
                layout: Layout,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &[Int],
            ) -> Result<()> {
                check_matrix("getri: A", layout, n, n, lda, a.len())?;
                check_lu_pivots("getri: ipiv", ipiv, n)?;
                check_matrix("getri: A", layout, n, n, lda, a.len())?;
                let info = unsafe {
                    sys::$getri(
                        layout_raw(layout),
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        ipiv.as_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn posv(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("posv: A", layout, n, n, lda, a.len())?;
                check_matrix("posv: B", layout, n, nrhs, ldb, b.len())?;
                check_matrix("posv: A", layout, n, n, lda, a.len())?;
                check_matrix("posv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$posv(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn potrf(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
            ) -> Result<()> {
                check_matrix("potrf: A", layout, n, n, lda, a.len())?;
                check_matrix("potrf: A", layout, n, n, lda, a.len())?;
                let info = unsafe {
                    sys::$potrf(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn potrs(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("potrs: A", layout, n, n, lda, a.len())?;
                check_matrix("potrs: B", layout, n, nrhs, ldb, b.len())?;
                check_matrix("potrs: A", layout, n, n, lda, a.len())?;
                check_matrix("potrs: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$potrs(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr(),
                        lda as Int,
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn potri(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
            ) -> Result<()> {
                check_matrix("potri: A", layout, n, n, lda, a.len())?;
                check_matrix("potri: A", layout, n, n, lda, a.len())?;
                let info = unsafe {
                    sys::$potri(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn sysv(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("sysv: A", layout, n, n, lda, a.len())?;
                check_matrix("sysv: B", layout, n, nrhs, ldb, b.len())?;
                check_vec("sysv: ipiv", ipiv.len(), n)?;
                check_matrix("sysv: A", layout, n, n, lda, a.len())?;
                check_matrix("sysv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$sysv(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn sytrf(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                check_matrix("sytrf: A", layout, n, n, lda, a.len())?;
                check_vec("sytrf: ipiv", ipiv.len(), n)?;
                let info = unsafe {
                    sys::$sytrf(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn sytrs(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("sytrs: A", layout, n, n, lda, a.len())?;
                check_matrix("sytrs: B", layout, n, nrhs, ldb, b.len())?;
                check_bk_pivots("sytrs: ipiv", ipiv, n)?;
                let info = unsafe {
                    sys::$sytrs(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr(),
                        lda as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gbsv(
                layout: Layout,
                n: usize,
                kl: usize,
                ku: usize,
                nrhs: usize,
                ab: &mut [Self],
                ldab: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                let (br, bc) = if layout == Layout::RowMajor {
                    (n, (2 * kl + ku + 1))
                } else {
                    ((2 * kl + ku + 1), n)
                };
                check_matrix("gbsv: AB", layout, br, bc, ldab, ab.len())?;
                check_vec("gbsv: ipiv", ipiv.len(), n)?;
                check_matrix("gbsv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gbsv(
                        layout_raw(layout),
                        n as Int,
                        kl as Int,
                        ku as Int,
                        nrhs as Int,
                        ab.as_mut_ptr(),
                        ldab as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gbtrf(
                layout: Layout,
                m: usize,
                n: usize,
                kl: usize,
                ku: usize,
                ab: &mut [Self],
                ldab: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                let (br, bc) = if layout == Layout::RowMajor {
                    (n, (2 * kl + ku + 1))
                } else {
                    ((2 * kl + ku + 1), n)
                };
                check_matrix("gbtrf: AB", layout, br, bc, ldab, ab.len())?;
                check_vec("gbtrf: ipiv", ipiv.len(), m.min(n))?;
                let info = unsafe {
                    sys::$gbtrf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        kl as Int,
                        ku as Int,
                        ab.as_mut_ptr(),
                        ldab as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn gbtrs(
                layout: Layout,
                trans: Trans,
                n: usize,
                kl: usize,
                ku: usize,
                nrhs: usize,
                ab: &[Self],
                ldab: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                let (br, bc) = if layout == Layout::RowMajor {
                    (n, (2 * kl + ku + 1))
                } else {
                    ((2 * kl + ku + 1), n)
                };
                check_matrix("gbtrs: AB", layout, br, bc, ldab, ab.len())?;
                check_lu_pivots("gbtrs: ipiv", ipiv, n)?;
                check_matrix("gbtrs: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gbtrs(
                        layout_raw(layout),
                        trans_char(trans),
                        n as Int,
                        kl as Int,
                        ku as Int,
                        nrhs as Int,
                        ab.as_ptr(),
                        ldab as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gtsv(
                layout: Layout,
                n: usize,
                nrhs: usize,
                dl: &mut [Self],
                d: &mut [Self],
                du: &mut [Self],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_vec("gtsv: dl", dl.len(), n.saturating_sub(1))?;
                check_vec("gtsv: d", d.len(), n)?;
                check_vec("gtsv: du", du.len(), n.saturating_sub(1))?;
                check_matrix("gtsv: B", layout, n, nrhs, ldb, b.len())?;
                if n > 0 {
                    if d.len() < n {
                        return Err(Error::InvalidArgument(format!(
                            "gtsv: d length {} < n={n}",
                            d.len()
                        )));
                    }
                    if dl.len() < n - 1 || du.len() < n - 1 {
                        return Err(Error::InvalidArgument(format!(
                            "gtsv: dl/du length must be at least n-1 = {}",
                            n - 1
                        )));
                    }
                }
                let info = unsafe {
                    sys::$gtsv(
                        layout_raw(layout),
                        n as Int,
                        nrhs as Int,
                        dl.as_mut_ptr(),
                        d.as_mut_ptr(),
                        du.as_mut_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn ptsv(
                layout: Layout,
                n: usize,
                nrhs: usize,
                d: &mut [Self::Real],
                e: &mut [Self],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_vec("ptsv: d", d.len(), n)?;
                check_vec("ptsv: e", e.len(), n.saturating_sub(1))?;
                check_matrix("ptsv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$ptsv(
                        layout_raw(layout),
                        n as Int,
                        nrhs as Int,
                        d.as_mut_ptr(),
                        e.as_mut_ptr(),
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gels(
                layout: Layout,
                trans: Trans,
                m: usize,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("gels: A", layout, m, n, lda, a.len())?;
                check_matrix("gels: B", layout, m.max(n), nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gels(
                        layout_raw(layout),
                        trans_char(trans),
                        m as Int,
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        b.as_mut_ptr(),
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn geqrf(
                layout: Layout,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                tau: &mut [Self],
            ) -> Result<()> {
                check_matrix("geqrf: A", layout, m, n, lda, a.len())?;
                check_vec("geqrf: tau", tau.len(), m.min(n))?;
                check_matrix("geqrf: A", layout, m, n, lda, a.len())?;
                if tau.len() < m.min(n) {
                    return Err(Error::InvalidArgument(format!(
                        "geqrf: tau length {} < min(m,n)={}",
                        tau.len(),
                        m.min(n)
                    )));
                }
                let info = unsafe {
                    sys::$geqrf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        tau.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn gelqf(
                layout: Layout,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                tau: &mut [Self],
            ) -> Result<()> {
                check_matrix("gelqf: A", layout, m, n, lda, a.len())?;
                check_vec("gelqf: tau", tau.len(), m.min(n))?;
                check_matrix("gelqf: A", layout, m, n, lda, a.len())?;
                if tau.len() < m.min(n) {
                    return Err(Error::InvalidArgument(format!(
                        "gelqf: tau length {} < min(m,n)={}",
                        tau.len(),
                        m.min(n)
                    )));
                }
                let info = unsafe {
                    sys::$gelqf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        tau.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn gesvd(
                layout: Layout,
                jobu: SvdJob,
                jobvt: SvdJob,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                s: &mut [Self::Real],
                u: &mut [Self],
                ldu: usize,
                vt: &mut [Self],
                ldvt: usize,
                superb: &mut [Self::Real],
            ) -> Result<()> {
                check_matrix("gesvd: A", layout, m, n, lda, a.len())?;
                check_vec("gesvd: s", s.len(), m.min(n))?;
                {
                    let c = (match jobu {
                        SvdJob::All => m,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if c > 0 {
                        check_matrix("gesvd: U", layout, m, c, ldu, u.len())?;
                    }
                }
                {
                    let r = (match jobvt {
                        SvdJob::All => n,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if r > 0 {
                        check_matrix("gesvd: VT", layout, r, n, ldvt, vt.len())?;
                    }
                }
                check_vec("gesvd: superb", superb.len(), m.min(n).saturating_sub(1))?;
                let info = unsafe {
                    sys::$gesvd(
                        layout_raw(layout),
                        jobu.job_char(),
                        jobvt.job_char(),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        s.as_mut_ptr(),
                        u.as_mut_ptr(),
                        ldu as Int,
                        vt.as_mut_ptr(),
                        ldvt as Int,
                        superb.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn gesdd(
                layout: Layout,
                jobz: SvdJob,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                s: &mut [Self::Real],
                u: &mut [Self],
                ldu: usize,
                vt: &mut [Self],
                ldvt: usize,
            ) -> Result<()> {
                check_matrix("gesdd: A", layout, m, n, lda, a.len())?;
                check_vec("gesdd: s", s.len(), m.min(n))?;
                {
                    let c = (match jobz {
                        SvdJob::All => m,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if c > 0 {
                        check_matrix("gesdd: U", layout, m, c, ldu, u.len())?;
                    }
                }
                {
                    let r = (match jobz {
                        SvdJob::All => n,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if r > 0 {
                        check_matrix("gesdd: VT", layout, r, n, ldvt, vt.len())?;
                    }
                }
                let info = unsafe {
                    sys::$gesdd(
                        layout_raw(layout),
                        jobz.job_char(),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        s.as_mut_ptr(),
                        u.as_mut_ptr(),
                        ldu as Int,
                        vt.as_mut_ptr(),
                        ldvt as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gelsd(
                layout: Layout,
                m: usize,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
                s: &mut [Self::Real],
                rcond: Self::Real,
                rank: &mut Int,
            ) -> Result<()> {
                check_matrix("gelsd: A", layout, m, n, lda, a.len())?;
                check_matrix("gelsd: B", layout, m.max(n), nrhs, ldb, b.len())?;
                check_vec("gelsd: s", s.len(), m.min(n))?;
                let info = unsafe {
                    sys::$gelsd(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        b.as_mut_ptr(),
                        ldb as Int,
                        s.as_mut_ptr(),
                        rcond,
                        rank,
                    )
                };
                map_info("lapack", info)
            }

            fn gelsy(
                layout: Layout,
                m: usize,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
                jpvt: &mut [Int],
                rcond: Self::Real,
                rank: &mut Int,
            ) -> Result<()> {
                check_matrix("gelsy: A", layout, m, n, lda, a.len())?;
                check_matrix("gelsy: B", layout, m.max(n), nrhs, ldb, b.len())?;
                check_vec("gelsy: jpvt", jpvt.len(), n)?;
                let info = unsafe {
                    sys::$gelsy(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        b.as_mut_ptr(),
                        ldb as Int,
                        jpvt.as_mut_ptr(),
                        rcond,
                        rank,
                    )
                };
                map_info("lapack", info)
            }
        }

        impl RealScalar for $t {
            fn syev(
                layout: Layout,
                compute: Compute,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
                w: &mut [Self],
            ) -> Result<()> {
                check_matrix("syev: A", layout, n, n, lda, a.len())?;
                check_vec("syev: w", w.len(), n)?;
                let info = unsafe {
                    sys::$syev(
                        layout_raw(layout),
                        compute.job_char(),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        w.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn geev(
                layout: Layout,
                compute_left: Compute,
                compute_right: Compute,
                n: usize,
                a: &mut [Self],
                lda: usize,
                wr: &mut [Self],
                wi: &mut [Self],
                vl: &mut [Self],
                ldvl: usize,
                vr: &mut [Self],
                ldvr: usize,
            ) -> Result<()> {
                check_matrix("geev: A", layout, n, n, lda, a.len())?;
                check_vec("geev: wr", wr.len(), n)?;
                check_vec("geev: wi", wi.len(), n)?;
                if compute_left == Compute::ValuesAndVectors {
                    check_matrix("geev: VL", layout, n, n, ldvl, vl.len())?;
                }
                if compute_right == Compute::ValuesAndVectors {
                    check_matrix("geev: VR", layout, n, n, ldvr, vr.len())?;
                }
                let info = unsafe {
                    sys::$geev(
                        layout_raw(layout),
                        compute_left.job_char(),
                        compute_right.job_char(),
                        n as Int,
                        a.as_mut_ptr(),
                        lda as Int,
                        wr.as_mut_ptr(),
                        wi.as_mut_ptr(),
                        vl.as_mut_ptr(),
                        ldvl as Int,
                        vr.as_mut_ptr(),
                        ldvr as Int,
                    )
                };
                map_info("lapack", info)
            }
        }
    };
}

impl_real!(
    f32,
    gesv = LAPACKE_sgesv,
    getrf = LAPACKE_sgetrf,
    getrs = LAPACKE_sgetrs,
    getri = LAPACKE_sgetri,
    posv = LAPACKE_sposv,
    potrf = LAPACKE_spotrf,
    potrs = LAPACKE_spotrs,
    potri = LAPACKE_spotri,
    sysv = LAPACKE_ssysv,
    sytrf = LAPACKE_ssytrf,
    sytrs = LAPACKE_ssytrs,
    gbsv = LAPACKE_sgbsv,
    gbtrf = LAPACKE_sgbtrf,
    gbtrs = LAPACKE_sgbtrs,
    gtsv = LAPACKE_sgtsv,
    ptsv = LAPACKE_sptsv,
    gels = LAPACKE_sgels,
    geqrf = LAPACKE_sgeqrf,
    gelqf = LAPACKE_sgelqf,
    syev = LAPACKE_ssyev,
    geev = LAPACKE_sgeev,
    gesvd = LAPACKE_sgesvd,
    gesdd = LAPACKE_sgesdd,
    gelsd = LAPACKE_sgelsd,
    gelsy = LAPACKE_sgelsy
);
impl_real!(
    f64,
    gesv = LAPACKE_dgesv,
    getrf = LAPACKE_dgetrf,
    getrs = LAPACKE_dgetrs,
    getri = LAPACKE_dgetri,
    posv = LAPACKE_dposv,
    potrf = LAPACKE_dpotrf,
    potrs = LAPACKE_dpotrs,
    potri = LAPACKE_dpotri,
    sysv = LAPACKE_dsysv,
    sytrf = LAPACKE_dsytrf,
    sytrs = LAPACKE_dsytrs,
    gbsv = LAPACKE_dgbsv,
    gbtrf = LAPACKE_dgbtrf,
    gbtrs = LAPACKE_dgbtrs,
    gtsv = LAPACKE_dgtsv,
    ptsv = LAPACKE_dptsv,
    gels = LAPACKE_dgels,
    geqrf = LAPACKE_dgeqrf,
    gelqf = LAPACKE_dgelqf,
    syev = LAPACKE_dsyev,
    geev = LAPACKE_dgeev,
    gesvd = LAPACKE_dgesvd,
    gesdd = LAPACKE_dgesdd,
    gelsd = LAPACKE_dgelsd,
    gelsy = LAPACKE_dgelsy
);

// =========================================================================
//   Complex impl (Complex32, Complex64) — repr(C) compatible with
//   __BindgenComplex<f32/f64> at the LAPACKE FFI boundary.
// =========================================================================

type CC32 = sys::__BindgenComplex<f32>;
type CC64 = sys::__BindgenComplex<f64>;

macro_rules! impl_complex {
    (
        $t:ty, $real:ty, $cc:ty,
        gesv = $gesv:ident, getrf = $getrf:ident, getrs = $getrs:ident, getri = $getri:ident,
        posv = $posv:ident, potrf = $potrf:ident, potrs = $potrs:ident, potri = $potri:ident,
        sysv = $sysv:ident, sytrf = $sytrf:ident, sytrs = $sytrs:ident,
        hesv = $hesv:ident, hetrf = $hetrf:ident, hetrs = $hetrs:ident,
        gbsv = $gbsv:ident, gbtrf = $gbtrf:ident, gbtrs = $gbtrs:ident,
        gtsv = $gtsv:ident, ptsv = $ptsv:ident,
        gels = $gels:ident, geqrf = $geqrf:ident, gelqf = $gelqf:ident,
        heev = $heev:ident, geev = $geev:ident,
        gesvd = $gesvd:ident, gesdd = $gesdd:ident,
        gelsd = $gelsd:ident, gelsy = $gelsy:ident
    ) => {
        impl Scalar for $t {
            type Real = $real;

            fn gesv(
                layout: Layout,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("gesv: A", layout, n, n, lda, a.len())?;
                check_matrix("gesv: B", layout, n, nrhs, ldb, b.len())?;
                check_vec("gesv: ipiv", ipiv.len(), n)?;
                check_matrix("gesv: A", layout, n, n, lda, a.len())?;
                check_matrix("gesv: B", layout, n, nrhs, ldb, b.len())?;
                if ipiv.len() < n {
                    return Err(Error::InvalidArgument(format!(
                        "gesv: ipiv length {} < n={n}",
                        ipiv.len()
                    )));
                }
                let info = unsafe {
                    sys::$gesv(
                        layout_raw(layout),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn getrf(
                layout: Layout,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                check_matrix("getrf: A", layout, m, n, lda, a.len())?;
                check_vec("getrf: ipiv", ipiv.len(), m.min(n))?;
                check_matrix("getrf: A", layout, m, n, lda, a.len())?;
                let info = unsafe {
                    sys::$getrf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn getrs(
                layout: Layout,
                trans: Trans,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("getrs: A", layout, n, n, lda, a.len())?;
                check_matrix("getrs: B", layout, n, nrhs, ldb, b.len())?;
                check_lu_pivots("getrs: ipiv", ipiv, n)?;
                let info = unsafe {
                    sys::$getrs(
                        layout_raw(layout),
                        trans_char(trans),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr() as *const $cc,
                        lda as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn getri(
                layout: Layout,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &[Int],
            ) -> Result<()> {
                check_matrix("getri: A", layout, n, n, lda, a.len())?;
                check_lu_pivots("getri: ipiv", ipiv, n)?;
                let info = unsafe {
                    sys::$getri(
                        layout_raw(layout),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn posv(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("posv: A", layout, n, n, lda, a.len())?;
                check_matrix("posv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$posv(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn potrf(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
            ) -> Result<()> {
                check_matrix("potrf: A", layout, n, n, lda, a.len())?;
                let info = unsafe {
                    sys::$potrf(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn potrs(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("potrs: A", layout, n, n, lda, a.len())?;
                check_matrix("potrs: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$potrs(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr() as *const $cc,
                        lda as Int,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn potri(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
            ) -> Result<()> {
                check_matrix("potri: A", layout, n, n, lda, a.len())?;
                let info = unsafe {
                    sys::$potri(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn sysv(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("sysv: A", layout, n, n, lda, a.len())?;
                check_matrix("sysv: B", layout, n, nrhs, ldb, b.len())?;
                check_vec("sysv: ipiv", ipiv.len(), n)?;
                let info = unsafe {
                    sys::$sysv(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn sytrf(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                check_matrix("sytrf: A", layout, n, n, lda, a.len())?;
                check_vec("sytrf: ipiv", ipiv.len(), n)?;
                let info = unsafe {
                    sys::$sytrf(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn sytrs(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("sytrs: A", layout, n, n, lda, a.len())?;
                check_matrix("sytrs: B", layout, n, nrhs, ldb, b.len())?;
                check_bk_pivots("sytrs: ipiv", ipiv, n)?;
                let info = unsafe {
                    sys::$sytrs(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr() as *const $cc,
                        lda as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gbsv(
                layout: Layout,
                n: usize,
                kl: usize,
                ku: usize,
                nrhs: usize,
                ab: &mut [Self],
                ldab: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                let (br, bc) = if layout == Layout::RowMajor {
                    (n, (2 * kl + ku + 1))
                } else {
                    ((2 * kl + ku + 1), n)
                };
                check_matrix("gbsv: AB", layout, br, bc, ldab, ab.len())?;
                check_vec("gbsv: ipiv", ipiv.len(), n)?;
                check_matrix("gbsv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gbsv(
                        layout_raw(layout),
                        n as Int,
                        kl as Int,
                        ku as Int,
                        nrhs as Int,
                        ab.as_mut_ptr() as *mut $cc,
                        ldab as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gbtrf(
                layout: Layout,
                m: usize,
                n: usize,
                kl: usize,
                ku: usize,
                ab: &mut [Self],
                ldab: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                let (br, bc) = if layout == Layout::RowMajor {
                    (n, (2 * kl + ku + 1))
                } else {
                    ((2 * kl + ku + 1), n)
                };
                check_matrix("gbtrf: AB", layout, br, bc, ldab, ab.len())?;
                check_vec("gbtrf: ipiv", ipiv.len(), m.min(n))?;
                let info = unsafe {
                    sys::$gbtrf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        kl as Int,
                        ku as Int,
                        ab.as_mut_ptr() as *mut $cc,
                        ldab as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn gbtrs(
                layout: Layout,
                trans: Trans,
                n: usize,
                kl: usize,
                ku: usize,
                nrhs: usize,
                ab: &[Self],
                ldab: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                let (br, bc) = if layout == Layout::RowMajor {
                    (n, (2 * kl + ku + 1))
                } else {
                    ((2 * kl + ku + 1), n)
                };
                check_matrix("gbtrs: AB", layout, br, bc, ldab, ab.len())?;
                check_lu_pivots("gbtrs: ipiv", ipiv, n)?;
                check_matrix("gbtrs: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gbtrs(
                        layout_raw(layout),
                        trans_char(trans),
                        n as Int,
                        kl as Int,
                        ku as Int,
                        nrhs as Int,
                        ab.as_ptr() as *const $cc,
                        ldab as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gtsv(
                layout: Layout,
                n: usize,
                nrhs: usize,
                dl: &mut [Self],
                d: &mut [Self],
                du: &mut [Self],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_vec("gtsv: dl", dl.len(), n.saturating_sub(1))?;
                check_vec("gtsv: d", d.len(), n)?;
                check_vec("gtsv: du", du.len(), n.saturating_sub(1))?;
                check_matrix("gtsv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gtsv(
                        layout_raw(layout),
                        n as Int,
                        nrhs as Int,
                        dl.as_mut_ptr() as *mut $cc,
                        d.as_mut_ptr() as *mut $cc,
                        du.as_mut_ptr() as *mut $cc,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn ptsv(
                layout: Layout,
                n: usize,
                nrhs: usize,
                d: &mut [Self::Real],
                e: &mut [Self],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_vec("ptsv: d", d.len(), n)?;
                check_vec("ptsv: e", e.len(), n.saturating_sub(1))?;
                check_matrix("ptsv: B", layout, n, nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$ptsv(
                        layout_raw(layout),
                        n as Int,
                        nrhs as Int,
                        d.as_mut_ptr(),
                        e.as_mut_ptr() as *mut $cc,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gels(
                layout: Layout,
                trans: Trans,
                m: usize,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("gels: A", layout, m, n, lda, a.len())?;
                check_matrix("gels: B", layout, m.max(n), nrhs, ldb, b.len())?;
                let info = unsafe {
                    sys::$gels(
                        layout_raw(layout),
                        trans_char(trans),
                        m as Int,
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn geqrf(
                layout: Layout,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                tau: &mut [Self],
            ) -> Result<()> {
                check_matrix("geqrf: A", layout, m, n, lda, a.len())?;
                check_vec("geqrf: tau", tau.len(), m.min(n))?;
                let info = unsafe {
                    sys::$geqrf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        tau.as_mut_ptr() as *mut $cc,
                    )
                };
                map_info("lapack", info)
            }

            fn gelqf(
                layout: Layout,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                tau: &mut [Self],
            ) -> Result<()> {
                check_matrix("gelqf: A", layout, m, n, lda, a.len())?;
                check_vec("gelqf: tau", tau.len(), m.min(n))?;
                let info = unsafe {
                    sys::$gelqf(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        tau.as_mut_ptr() as *mut $cc,
                    )
                };
                map_info("lapack", info)
            }

            fn gesvd(
                layout: Layout,
                jobu: SvdJob,
                jobvt: SvdJob,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                s: &mut [Self::Real],
                u: &mut [Self],
                ldu: usize,
                vt: &mut [Self],
                ldvt: usize,
                superb: &mut [Self::Real],
            ) -> Result<()> {
                check_matrix("gesvd: A", layout, m, n, lda, a.len())?;
                check_vec("gesvd: s", s.len(), m.min(n))?;
                {
                    let c = (match jobu {
                        SvdJob::All => m,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if c > 0 {
                        check_matrix("gesvd: U", layout, m, c, ldu, u.len())?;
                    }
                }
                {
                    let r = (match jobvt {
                        SvdJob::All => n,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if r > 0 {
                        check_matrix("gesvd: VT", layout, r, n, ldvt, vt.len())?;
                    }
                }
                check_vec("gesvd: superb", superb.len(), m.min(n).saturating_sub(1))?;
                let info = unsafe {
                    sys::$gesvd(
                        layout_raw(layout),
                        jobu.job_char(),
                        jobvt.job_char(),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        s.as_mut_ptr(),
                        u.as_mut_ptr() as *mut $cc,
                        ldu as Int,
                        vt.as_mut_ptr() as *mut $cc,
                        ldvt as Int,
                        superb.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn gesdd(
                layout: Layout,
                jobz: SvdJob,
                m: usize,
                n: usize,
                a: &mut [Self],
                lda: usize,
                s: &mut [Self::Real],
                u: &mut [Self],
                ldu: usize,
                vt: &mut [Self],
                ldvt: usize,
            ) -> Result<()> {
                check_matrix("gesdd: A", layout, m, n, lda, a.len())?;
                check_vec("gesdd: s", s.len(), m.min(n))?;
                {
                    let c = (match jobz {
                        SvdJob::All => m,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if c > 0 {
                        check_matrix("gesdd: U", layout, m, c, ldu, u.len())?;
                    }
                }
                {
                    let r = (match jobz {
                        SvdJob::All => n,
                        SvdJob::Singular => m.min(n),
                        _ => 0,
                    });
                    if r > 0 {
                        check_matrix("gesdd: VT", layout, r, n, ldvt, vt.len())?;
                    }
                }
                let info = unsafe {
                    sys::$gesdd(
                        layout_raw(layout),
                        jobz.job_char(),
                        m as Int,
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        s.as_mut_ptr(),
                        u.as_mut_ptr() as *mut $cc,
                        ldu as Int,
                        vt.as_mut_ptr() as *mut $cc,
                        ldvt as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn gelsd(
                layout: Layout,
                m: usize,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
                s: &mut [Self::Real],
                rcond: Self::Real,
                rank: &mut Int,
            ) -> Result<()> {
                check_matrix("gelsd: A", layout, m, n, lda, a.len())?;
                check_matrix("gelsd: B", layout, m.max(n), nrhs, ldb, b.len())?;
                check_vec("gelsd: s", s.len(), m.min(n))?;
                let info = unsafe {
                    sys::$gelsd(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                        s.as_mut_ptr(),
                        rcond,
                        rank,
                    )
                };
                map_info("lapack", info)
            }

            fn gelsy(
                layout: Layout,
                m: usize,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                b: &mut [Self],
                ldb: usize,
                jpvt: &mut [Int],
                rcond: Self::Real,
                rank: &mut Int,
            ) -> Result<()> {
                check_matrix("gelsy: A", layout, m, n, lda, a.len())?;
                check_matrix("gelsy: B", layout, m.max(n), nrhs, ldb, b.len())?;
                check_vec("gelsy: jpvt", jpvt.len(), n)?;
                let info = unsafe {
                    sys::$gelsy(
                        layout_raw(layout),
                        m as Int,
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                        jpvt.as_mut_ptr(),
                        rcond,
                        rank,
                    )
                };
                map_info("lapack", info)
            }
        }

        impl ComplexScalar for $t {
            fn hesv(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("hesv: A", layout, n, n, lda, a.len())?;
                check_matrix("hesv: B", layout, n, nrhs, ldb, b.len())?;
                check_vec("hesv: ipiv", ipiv.len(), n)?;
                let info = unsafe {
                    sys::$hesv(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_mut_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn hetrf(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
                ipiv: &mut [Int],
            ) -> Result<()> {
                check_matrix("hetrf: A", layout, n, n, lda, a.len())?;
                check_vec("hetrf: ipiv", ipiv.len(), n)?;
                let info = unsafe {
                    sys::$hetrf(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        ipiv.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn hetrs(
                layout: Layout,
                uplo: Uplo,
                n: usize,
                nrhs: usize,
                a: &[Self],
                lda: usize,
                ipiv: &[Int],
                b: &mut [Self],
                ldb: usize,
            ) -> Result<()> {
                check_matrix("hetrs: A", layout, n, n, lda, a.len())?;
                check_matrix("hetrs: B", layout, n, nrhs, ldb, b.len())?;
                check_bk_pivots("hetrs: ipiv", ipiv, n)?;
                let info = unsafe {
                    sys::$hetrs(
                        layout_raw(layout),
                        uplo_char(uplo),
                        n as Int,
                        nrhs as Int,
                        a.as_ptr() as *const $cc,
                        lda as Int,
                        ipiv.as_ptr(),
                        b.as_mut_ptr() as *mut $cc,
                        ldb as Int,
                    )
                };
                map_info("lapack", info)
            }

            fn heev(
                layout: Layout,
                compute: Compute,
                uplo: Uplo,
                n: usize,
                a: &mut [Self],
                lda: usize,
                w: &mut [Self::Real],
            ) -> Result<()> {
                check_matrix("heev: A", layout, n, n, lda, a.len())?;
                check_vec("heev: w", w.len(), n)?;
                let info = unsafe {
                    sys::$heev(
                        layout_raw(layout),
                        compute.job_char(),
                        uplo_char(uplo),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        w.as_mut_ptr(),
                    )
                };
                map_info("lapack", info)
            }

            fn geev(
                layout: Layout,
                compute_left: Compute,
                compute_right: Compute,
                n: usize,
                a: &mut [Self],
                lda: usize,
                w: &mut [Self],
                vl: &mut [Self],
                ldvl: usize,
                vr: &mut [Self],
                ldvr: usize,
            ) -> Result<()> {
                check_matrix("geev: A", layout, n, n, lda, a.len())?;
                check_vec("geev: w", w.len(), n)?;
                if compute_left == Compute::ValuesAndVectors {
                    check_matrix("geev: VL", layout, n, n, ldvl, vl.len())?;
                }
                if compute_right == Compute::ValuesAndVectors {
                    check_matrix("geev: VR", layout, n, n, ldvr, vr.len())?;
                }
                let info = unsafe {
                    sys::$geev(
                        layout_raw(layout),
                        compute_left.job_char(),
                        compute_right.job_char(),
                        n as Int,
                        a.as_mut_ptr() as *mut $cc,
                        lda as Int,
                        w.as_mut_ptr() as *mut $cc,
                        vl.as_mut_ptr() as *mut $cc,
                        ldvl as Int,
                        vr.as_mut_ptr() as *mut $cc,
                        ldvr as Int,
                    )
                };
                map_info("lapack", info)
            }
        }
    };
}

impl_complex!(
    Complex32,
    f32,
    CC32,
    gesv = LAPACKE_cgesv,
    getrf = LAPACKE_cgetrf,
    getrs = LAPACKE_cgetrs,
    getri = LAPACKE_cgetri,
    posv = LAPACKE_cposv,
    potrf = LAPACKE_cpotrf,
    potrs = LAPACKE_cpotrs,
    potri = LAPACKE_cpotri,
    sysv = LAPACKE_csysv,
    sytrf = LAPACKE_csytrf,
    sytrs = LAPACKE_csytrs,
    hesv = LAPACKE_chesv,
    hetrf = LAPACKE_chetrf,
    hetrs = LAPACKE_chetrs,
    gbsv = LAPACKE_cgbsv,
    gbtrf = LAPACKE_cgbtrf,
    gbtrs = LAPACKE_cgbtrs,
    gtsv = LAPACKE_cgtsv,
    ptsv = LAPACKE_cptsv,
    gels = LAPACKE_cgels,
    geqrf = LAPACKE_cgeqrf,
    gelqf = LAPACKE_cgelqf,
    heev = LAPACKE_cheev,
    geev = LAPACKE_cgeev,
    gesvd = LAPACKE_cgesvd,
    gesdd = LAPACKE_cgesdd,
    gelsd = LAPACKE_cgelsd,
    gelsy = LAPACKE_cgelsy
);
impl_complex!(
    Complex64,
    f64,
    CC64,
    gesv = LAPACKE_zgesv,
    getrf = LAPACKE_zgetrf,
    getrs = LAPACKE_zgetrs,
    getri = LAPACKE_zgetri,
    posv = LAPACKE_zposv,
    potrf = LAPACKE_zpotrf,
    potrs = LAPACKE_zpotrs,
    potri = LAPACKE_zpotri,
    sysv = LAPACKE_zsysv,
    sytrf = LAPACKE_zsytrf,
    sytrs = LAPACKE_zsytrs,
    hesv = LAPACKE_zhesv,
    hetrf = LAPACKE_zhetrf,
    hetrs = LAPACKE_zhetrs,
    gbsv = LAPACKE_zgbsv,
    gbtrf = LAPACKE_zgbtrf,
    gbtrs = LAPACKE_zgbtrs,
    gtsv = LAPACKE_zgtsv,
    ptsv = LAPACKE_zptsv,
    gels = LAPACKE_zgels,
    geqrf = LAPACKE_zgeqrf,
    gelqf = LAPACKE_zgelqf,
    heev = LAPACKE_zheev,
    geev = LAPACKE_zgeev,
    gesvd = LAPACKE_zgesvd,
    gesdd = LAPACKE_zgesdd,
    gelsd = LAPACKE_zgelsd,
    gelsy = LAPACKE_zgelsy
);

// =========================================================================
//   Free-function convenience entry points (tightly-packed row-major)
// =========================================================================

pub fn gesv<T: Scalar>(n: usize, a: &mut [T], ipiv: &mut [Int], b: &mut [T]) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::gesv(Layout::RowMajor, n, nrhs, a, n, ipiv, b, nrhs.max(1))
}

pub fn getrf<T: Scalar>(m: usize, n: usize, a: &mut [T], ipiv: &mut [Int]) -> Result<()> {
    T::getrf(Layout::RowMajor, m, n, a, n, ipiv)
}

pub fn getrs<T: Scalar>(trans: Trans, n: usize, a: &[T], ipiv: &[Int], b: &mut [T]) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::getrs(Layout::RowMajor, trans, n, nrhs, a, n, ipiv, b, nrhs.max(1))
}

pub fn getri<T: Scalar>(n: usize, a: &mut [T], ipiv: &[Int]) -> Result<()> {
    T::getri(Layout::RowMajor, n, a, n, ipiv)
}

pub fn posv<T: Scalar>(uplo: Uplo, n: usize, a: &mut [T], b: &mut [T]) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::posv(Layout::RowMajor, uplo, n, nrhs, a, n, b, nrhs.max(1))
}

pub fn potrf<T: Scalar>(uplo: Uplo, n: usize, a: &mut [T]) -> Result<()> {
    T::potrf(Layout::RowMajor, uplo, n, a, n)
}

pub fn potrs<T: Scalar>(uplo: Uplo, n: usize, a: &[T], b: &mut [T]) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::potrs(Layout::RowMajor, uplo, n, nrhs, a, n, b, nrhs.max(1))
}

pub fn sysv<T: Scalar>(
    uplo: Uplo,
    n: usize,
    a: &mut [T],
    ipiv: &mut [Int],
    b: &mut [T],
) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::sysv(Layout::RowMajor, uplo, n, nrhs, a, n, ipiv, b, nrhs.max(1))
}

pub fn hesv<T: ComplexScalar>(
    uplo: Uplo,
    n: usize,
    a: &mut [T],
    ipiv: &mut [Int],
    b: &mut [T],
) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::hesv(Layout::RowMajor, uplo, n, nrhs, a, n, ipiv, b, nrhs.max(1))
}

pub fn gtsv<T: Scalar>(
    n: usize,
    dl: &mut [T],
    d: &mut [T],
    du: &mut [T],
    b: &mut [T],
) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::gtsv(Layout::RowMajor, n, nrhs, dl, d, du, b, nrhs.max(1))
}

pub fn ptsv<T: Scalar>(n: usize, d: &mut [T::Real], e: &mut [T], b: &mut [T]) -> Result<()> {
    if n == 0 {
        return Ok(());
    }
    let nrhs = b.len() / n;
    T::ptsv(Layout::RowMajor, n, nrhs, d, e, b, nrhs.max(1))
}

pub fn gels<T: Scalar>(trans: Trans, m: usize, n: usize, a: &mut [T], b: &mut [T]) -> Result<()> {
    let max_mn = m.max(n);
    let nrhs = b.len().checked_div(max_mn).unwrap_or(0);
    T::gels(Layout::RowMajor, trans, m, n, nrhs, a, n, b, nrhs.max(1))
}

pub fn geqrf<T: Scalar>(m: usize, n: usize, a: &mut [T], tau: &mut [T]) -> Result<()> {
    T::geqrf(Layout::RowMajor, m, n, a, n, tau)
}

pub fn gelqf<T: Scalar>(m: usize, n: usize, a: &mut [T], tau: &mut [T]) -> Result<()> {
    T::gelqf(Layout::RowMajor, m, n, a, n, tau)
}

/// Symmetric eigendecomposition (real precisions). On exit, `a` holds
/// the eigenvectors when `compute = ValuesAndVectors`; `w` holds
/// eigenvalues in ascending order.
pub fn syev<T: RealScalar>(
    compute: Compute,
    uplo: Uplo,
    n: usize,
    a: &mut [T],
    w: &mut [T],
) -> Result<()> {
    T::syev(Layout::RowMajor, compute, uplo, n, a, n, w)
}

/// Hermitian eigendecomposition (complex precisions). `w` is real.
pub fn heev<T: ComplexScalar>(
    compute: Compute,
    uplo: Uplo,
    n: usize,
    a: &mut [T],
    w: &mut [T::Real],
) -> Result<()> {
    T::heev(Layout::RowMajor, compute, uplo, n, a, n, w)
}

/// SVD via the QR-iteration algorithm. Returns the count of converged
/// singular values; pass `superb` of size `min(m, n) - 1`.
pub fn gesvd<T: Scalar>(
    jobu: SvdJob,
    jobvt: SvdJob,
    m: usize,
    n: usize,
    a: &mut [T],
    s: &mut [T::Real],
    u: &mut [T],
    ldu: usize,
    vt: &mut [T],
    ldvt: usize,
    superb: &mut [T::Real],
) -> Result<()> {
    T::gesvd(
        Layout::RowMajor,
        jobu,
        jobvt,
        m,
        n,
        a,
        n,
        s,
        u,
        ldu,
        vt,
        ldvt,
        superb,
    )
}

/// SVD via divide-and-conquer.
pub fn gesdd<T: Scalar>(
    jobz: SvdJob,
    m: usize,
    n: usize,
    a: &mut [T],
    s: &mut [T::Real],
    u: &mut [T],
    ldu: usize,
    vt: &mut [T],
    ldvt: usize,
) -> Result<()> {
    T::gesdd(Layout::RowMajor, jobz, m, n, a, n, s, u, ldu, vt, ldvt)
}

/// SVD-based least squares (handles rank-deficient `A`).
pub fn gelsd<T: Scalar>(
    m: usize,
    n: usize,
    a: &mut [T],
    b: &mut [T],
    s: &mut [T::Real],
    rcond: T::Real,
) -> Result<Int> {
    let max_mn = m.max(n);
    let nrhs = b.len().checked_div(max_mn).unwrap_or(0);
    let mut rank: Int = 0;
    T::gelsd(
        Layout::RowMajor,
        m,
        n,
        nrhs,
        a,
        n,
        b,
        nrhs.max(1),
        s,
        rcond,
        &mut rank,
    )?;
    Ok(rank)
}

/// QR-with-column-pivoting least squares.
pub fn gelsy<T: Scalar>(
    m: usize,
    n: usize,
    a: &mut [T],
    b: &mut [T],
    jpvt: &mut [Int],
    rcond: T::Real,
) -> Result<Int> {
    let max_mn = m.max(n);
    let nrhs = b.len().checked_div(max_mn).unwrap_or(0);
    let mut rank: Int = 0;
    T::gelsy(
        Layout::RowMajor,
        m,
        n,
        nrhs,
        a,
        n,
        b,
        nrhs.max(1),
        jpvt,
        rcond,
        &mut rank,
    )?;
    Ok(rank)
}

// =========================================================================
//   LAPACK extras: triangular ops, factor inverses, generalised eig,
//   non-symmetric eig, QR with column pivoting, matrix norms / copies
// =========================================================================

/// Char passed to LAPACKE for matrix norms: One / Infinity / Frobenius / Max.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Norm {
    /// Maximum absolute value of any matrix element.
    Max,
    /// Maximum column sum (the 1-norm).
    One,
    /// Maximum row sum (the ∞-norm).
    Inf,
    /// Frobenius norm `√(Σ |aᵢⱼ|²)`.
    Frobenius,
}

impl Norm {
    fn raw(self) -> c_char {
        match self {
            Norm::Max => b'M' as c_char,
            Norm::One => b'1' as c_char,
            Norm::Inf => b'I' as c_char,
            Norm::Frobenius => b'F' as c_char,
        }
    }
}

/// Char for `Diag::Unit` / `Diag::NonUnit` triangular flags.
fn diag_char(d: aocl_types::Diag) -> c_char {
    match d {
        aocl_types::Diag::Unit => b'U' as c_char,
        aocl_types::Diag::NonUnit => b'N' as c_char,
    }
}

// ----- Triangular solve / inverse (real and complex) -----------------------

/// Solve `op(A) · X = B` for triangular `A`. (`f64`)
pub fn dtrtrs(
    uplo: Uplo,
    trans: Trans,
    diag: aocl_types::Diag,
    n: usize,
    nrhs: usize,
    a: &[f64],
    lda: usize,
    b: &mut [f64],
    ldb: usize,
) -> Result<()> {
    check_matrix("trtrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("trtrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    let info = unsafe {
        sys::LAPACKE_dtrtrs(
            ROW_MAJOR,
            uplo_char(uplo),
            trans_char(trans),
            diag_char(diag),
            n as Int,
            nrhs as Int,
            a.as_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
        )
    };
    map_info("lapack", info)
}

/// `f32` triangular solve. See [`dtrtrs`].
pub fn strtrs(
    uplo: Uplo,
    trans: Trans,
    diag: aocl_types::Diag,
    n: usize,
    nrhs: usize,
    a: &[f32],
    lda: usize,
    b: &mut [f32],
    ldb: usize,
) -> Result<()> {
    check_matrix("trtrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("trtrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    let info = unsafe {
        sys::LAPACKE_strtrs(
            ROW_MAJOR,
            uplo_char(uplo),
            trans_char(trans),
            diag_char(diag),
            n as Int,
            nrhs as Int,
            a.as_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
        )
    };
    map_info("lapack", info)
}

/// Compute the inverse of a triangular matrix in place. (`f64`)
pub fn dtrtri(
    uplo: Uplo,
    diag: aocl_types::Diag,
    n: usize,
    a: &mut [f64],
    lda: usize,
) -> Result<()> {
    check_matrix("trtri: A", Layout::RowMajor, n, n, lda, a.len())?;
    let info = unsafe {
        sys::LAPACKE_dtrtri(
            ROW_MAJOR,
            uplo_char(uplo),
            diag_char(diag),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
        )
    };
    map_info("lapack", info)
}

/// `f32` triangular inverse. See [`dtrtri`].
pub fn strtri(
    uplo: Uplo,
    diag: aocl_types::Diag,
    n: usize,
    a: &mut [f32],
    lda: usize,
) -> Result<()> {
    check_matrix("trtri: A", Layout::RowMajor, n, n, lda, a.len())?;
    let info = unsafe {
        sys::LAPACKE_strtri(
            ROW_MAJOR,
            uplo_char(uplo),
            diag_char(diag),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
        )
    };
    map_info("lapack", info)
}

/// Compute the inverse of a positive-definite matrix from its Cholesky
/// factor (already produced by [`potrf`]). (`f64`)
pub fn dpotri(uplo: Uplo, n: usize, a: &mut [f64], lda: usize) -> Result<()> {
    check_matrix("potri: A", Layout::RowMajor, n, n, lda, a.len())?;
    let info = unsafe {
        sys::LAPACKE_dpotri(
            ROW_MAJOR,
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
        )
    };
    map_info("lapack", info)
}

/// `f32` Cholesky inverse. See [`dpotri`].
pub fn spotri(uplo: Uplo, n: usize, a: &mut [f32], lda: usize) -> Result<()> {
    check_matrix("potri: A", Layout::RowMajor, n, n, lda, a.len())?;
    let info = unsafe {
        sys::LAPACKE_spotri(
            ROW_MAJOR,
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
        )
    };
    map_info("lapack", info)
}

// ----- Form / apply Q after QR or LQ ---------------------------------------

/// Form the explicit `Q` factor from elementary reflectors produced by
/// [`geqrf`]. `m × n` with `n ≤ m`, `tau` of length `k = min(m, n)`. (`f64`)
pub fn dorgqr(m: usize, n: usize, k: usize, a: &mut [f64], lda: usize, tau: &[f64]) -> Result<()> {
    check_matrix("orgqr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("orgqr: tau", tau.len(), k)?;
    let info = unsafe {
        sys::LAPACKE_dorgqr(
            ROW_MAJOR,
            m as Int,
            n as Int,
            k as Int,
            a.as_mut_ptr(),
            lda as Int,
            tau.as_ptr(),
        )
    };
    map_info("lapack", info)
}

/// `f32` `Q` formation. See [`dorgqr`].
pub fn sorgqr(m: usize, n: usize, k: usize, a: &mut [f32], lda: usize, tau: &[f32]) -> Result<()> {
    check_matrix("orgqr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("orgqr: tau", tau.len(), k)?;
    let info = unsafe {
        sys::LAPACKE_sorgqr(
            ROW_MAJOR,
            m as Int,
            n as Int,
            k as Int,
            a.as_mut_ptr(),
            lda as Int,
            tau.as_ptr(),
        )
    };
    map_info("lapack", info)
}

/// `Complex64` `Q` formation. See [`dorgqr`].
pub fn zungqr(
    m: usize,
    n: usize,
    k: usize,
    a: &mut [Complex64],
    lda: usize,
    tau: &[Complex64],
) -> Result<()> {
    check_matrix("ungqr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("ungqr: tau", tau.len(), k)?;
    let info = unsafe {
        sys::LAPACKE_zungqr(
            ROW_MAJOR,
            m as Int,
            n as Int,
            k as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            tau.as_ptr() as *const sys::__BindgenComplex<f64>,
        )
    };
    map_info("lapack", info)
}

/// `Complex32` `Q` formation. See [`dorgqr`].
pub fn cungqr(
    m: usize,
    n: usize,
    k: usize,
    a: &mut [Complex32],
    lda: usize,
    tau: &[Complex32],
) -> Result<()> {
    check_matrix("ungqr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("ungqr: tau", tau.len(), k)?;
    let info = unsafe {
        sys::LAPACKE_cungqr(
            ROW_MAJOR,
            m as Int,
            n as Int,
            k as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            tau.as_ptr() as *const sys::__BindgenComplex<f32>,
        )
    };
    map_info("lapack", info)
}

// ----- Non-symmetric eigendecomposition (geev) -----------------------------

/// Compute eigenvalues `λᵢ = wr[i] + wi[i]·j` of `A`, optionally with
/// left (`vl`) and/or right (`vr`) eigenvectors. (`f64`)
pub fn dgeev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [f64],
    lda: usize,
    wr: &mut [f64],
    wi: &mut [f64],
    vl: &mut [f64],
    ldvl: usize,
    vr: &mut [f64],
    ldvr: usize,
) -> Result<()> {
    check_matrix("geev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("geev: wr", wr.len(), n)?;
    check_vec("geev: wi", wi.len(), n)?;
    if compute_vl {
        check_matrix("geev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("geev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_dgeev(
            ROW_MAJOR,
            jobvl,
            jobvr,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            wr.as_mut_ptr(),
            wi.as_mut_ptr(),
            vl.as_mut_ptr(),
            ldvl as Int,
            vr.as_mut_ptr(),
            ldvr as Int,
        )
    };
    map_info("lapack", info)
}

/// `f32` non-symmetric eig. See [`dgeev`].
pub fn sgeev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [f32],
    lda: usize,
    wr: &mut [f32],
    wi: &mut [f32],
    vl: &mut [f32],
    ldvl: usize,
    vr: &mut [f32],
    ldvr: usize,
) -> Result<()> {
    check_matrix("geev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("geev: wr", wr.len(), n)?;
    check_vec("geev: wi", wi.len(), n)?;
    if compute_vl {
        check_matrix("geev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("geev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_sgeev(
            ROW_MAJOR,
            jobvl,
            jobvr,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            wr.as_mut_ptr(),
            wi.as_mut_ptr(),
            vl.as_mut_ptr(),
            ldvl as Int,
            vr.as_mut_ptr(),
            ldvr as Int,
        )
    };
    map_info("lapack", info)
}

/// Complex non-symmetric eig: complex eigenvalues `w[i]`. (`Complex64`)
pub fn zgeev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    w: &mut [Complex64],
    vl: &mut [Complex64],
    ldvl: usize,
    vr: &mut [Complex64],
    ldvr: usize,
) -> Result<()> {
    check_matrix("geev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("geev: w", w.len(), n)?;
    if compute_vl {
        check_matrix("geev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("geev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_zgeev(
            ROW_MAJOR,
            jobvl,
            jobvr,
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            w.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            vl.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldvl as Int,
            vr.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldvr as Int,
        )
    };
    map_info("lapack", info)
}

/// `Complex32` non-symmetric eig. See [`zgeev`].
pub fn cgeev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    w: &mut [Complex32],
    vl: &mut [Complex32],
    ldvl: usize,
    vr: &mut [Complex32],
    ldvr: usize,
) -> Result<()> {
    check_matrix("geev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("geev: w", w.len(), n)?;
    if compute_vl {
        check_matrix("geev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("geev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_cgeev(
            ROW_MAJOR,
            jobvl,
            jobvr,
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            w.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            vl.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldvl as Int,
            vr.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldvr as Int,
        )
    };
    map_info("lapack", info)
}

// ----- Generalised symmetric eig (sygv / hegv) -----------------------------

/// Generalised symmetric eigenproblem `A·x = λ·B·x` (or related, per
/// `itype`). `compute_vectors = true` requests eigenvectors in `a`.
/// `B` must be positive definite. (`f64`)
pub fn dsygv(
    itype: Int,
    compute_vectors: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [f64],
    lda: usize,
    b: &mut [f64],
    ldb: usize,
    w: &mut [f64],
) -> Result<()> {
    check_matrix("sygv: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("sygv: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("sygv: w", w.len(), n)?;
    let jobz = if compute_vectors { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_dsygv(
            ROW_MAJOR,
            itype,
            jobz,
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
            w.as_mut_ptr(),
        )
    };
    map_info("lapack", info)
}

/// `f32` generalised symmetric eig. See [`dsygv`].
pub fn ssygv(
    itype: Int,
    compute_vectors: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [f32],
    lda: usize,
    b: &mut [f32],
    ldb: usize,
    w: &mut [f32],
) -> Result<()> {
    check_matrix("sygv: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("sygv: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("sygv: w", w.len(), n)?;
    let jobz = if compute_vectors { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_ssygv(
            ROW_MAJOR,
            itype,
            jobz,
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
            w.as_mut_ptr(),
        )
    };
    map_info("lapack", info)
}

/// Generalised hermitian eigenproblem. (`Complex64`)
pub fn zhegv(
    itype: Int,
    compute_vectors: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    b: &mut [Complex64],
    ldb: usize,
    w: &mut [f64],
) -> Result<()> {
    check_matrix("hegv: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("hegv: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("hegv: w", w.len(), n)?;
    let jobz = if compute_vectors { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_zhegv(
            ROW_MAJOR,
            itype,
            jobz,
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            b.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldb as Int,
            w.as_mut_ptr(),
        )
    };
    map_info("lapack", info)
}

/// `Complex32` generalised hermitian eig. See [`zhegv`].
pub fn chegv(
    itype: Int,
    compute_vectors: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    b: &mut [Complex32],
    ldb: usize,
    w: &mut [f32],
) -> Result<()> {
    check_matrix("hegv: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("hegv: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("hegv: w", w.len(), n)?;
    let jobz = if compute_vectors { b'V' } else { b'N' } as c_char;
    let info = unsafe {
        sys::LAPACKE_chegv(
            ROW_MAJOR,
            itype,
            jobz,
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            b.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldb as Int,
            w.as_mut_ptr(),
        )
    };
    map_info("lapack", info)
}

// ----- QR with column pivoting --------------------------------------------

/// QR factorisation with column pivoting. `jpvt[i] != 0` (1-based) means
/// the `i`-th column is fixed at the front; on output, `jpvt` carries
/// the actual permutation. (`f64`)
pub fn dgeqp3(
    m: usize,
    n: usize,
    a: &mut [f64],
    lda: usize,
    jpvt: &mut [Int],
    tau: &mut [f64],
) -> Result<()> {
    check_matrix("geqp3: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("geqp3: jpvt", jpvt.len(), n)?;
    check_vec("geqp3: tau", tau.len(), m.min(n))?;
    let info = unsafe {
        sys::LAPACKE_dgeqp3(
            ROW_MAJOR,
            m as Int,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            jpvt.as_mut_ptr(),
            tau.as_mut_ptr(),
        )
    };
    map_info("lapack", info)
}

/// `f32` QR with column pivoting. See [`dgeqp3`].
pub fn sgeqp3(
    m: usize,
    n: usize,
    a: &mut [f32],
    lda: usize,
    jpvt: &mut [Int],
    tau: &mut [f32],
) -> Result<()> {
    check_matrix("geqp3: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("geqp3: jpvt", jpvt.len(), n)?;
    check_vec("geqp3: tau", tau.len(), m.min(n))?;
    let info = unsafe {
        sys::LAPACKE_sgeqp3(
            ROW_MAJOR,
            m as Int,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            jpvt.as_mut_ptr(),
            tau.as_mut_ptr(),
        )
    };
    map_info("lapack", info)
}

/// `Complex64` QR with column pivoting. See [`dgeqp3`].
pub fn zgeqp3(
    m: usize,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    jpvt: &mut [Int],
    tau: &mut [Complex64],
) -> Result<()> {
    check_matrix("geqp3: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("geqp3: jpvt", jpvt.len(), n)?;
    check_vec("geqp3: tau", tau.len(), m.min(n))?;
    let info = unsafe {
        sys::LAPACKE_zgeqp3(
            ROW_MAJOR,
            m as Int,
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            jpvt.as_mut_ptr(),
            tau.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        )
    };
    map_info("lapack", info)
}

/// `Complex32` QR with column pivoting. See [`dgeqp3`].
pub fn cgeqp3(
    m: usize,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    jpvt: &mut [Int],
    tau: &mut [Complex32],
) -> Result<()> {
    check_matrix("geqp3: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("geqp3: jpvt", jpvt.len(), n)?;
    check_vec("geqp3: tau", tau.len(), m.min(n))?;
    let info = unsafe {
        sys::LAPACKE_cgeqp3(
            ROW_MAJOR,
            m as Int,
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            jpvt.as_mut_ptr(),
            tau.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        )
    };
    map_info("lapack", info)
}

// ----- Matrix copy and norm ------------------------------------------------

/// Copy a sub-block of a matrix: `B := A` (or just the upper / lower
/// triangle). Use `Uplo::Upper` or `Uplo::Lower` to copy only that
/// triangle, or the value `b'A'` (general full copy) via the alternate
/// underlying char — pass any non-Upper/non-Lower if you need that
/// pathway. (`f64`)
///
/// **Contract (documented, measured: docs/LACPY-MEASUREMENT.md):** only the *referenced* region of `b` is defined
/// (the chosen triangle, or the whole `m x n` block for a full copy); the padding beyond the block is untouched. The
/// *unreferenced* triangle of `b` is **unspecified for row-major** (this wrapper): AOCL 6.0.68, like the reference
/// LAPACKE 3.12.1, copies through a temporary and may overwrite it. Do not rely on it keeping its old values.
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn dlacpy(uplo: Uplo, m: usize, n: usize, a: &[f64], lda: usize, b: &mut [f64], ldb: usize) {
    if let Err(e) = check_matrix("lacpy: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    if let Err(e) = check_matrix("lacpy: B", Layout::RowMajor, m, n, ldb, b.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_dlacpy(
            ROW_MAJOR,
            uplo_char(uplo),
            m as Int,
            n as Int,
            a.as_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
        );
    }
}

/// `f32` matrix copy. See [`dlacpy`].
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn slacpy(uplo: Uplo, m: usize, n: usize, a: &[f32], lda: usize, b: &mut [f32], ldb: usize) {
    if let Err(e) = check_matrix("lacpy: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    if let Err(e) = check_matrix("lacpy: B", Layout::RowMajor, m, n, ldb, b.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_slacpy(
            ROW_MAJOR,
            uplo_char(uplo),
            m as Int,
            n as Int,
            a.as_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
        );
    }
}

/// `Complex64` matrix copy. See [`dlacpy`].
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn zlacpy(
    uplo: Uplo,
    m: usize,
    n: usize,
    a: &[Complex64],
    lda: usize,
    b: &mut [Complex64],
    ldb: usize,
) {
    if let Err(e) = check_matrix("lacpy: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    if let Err(e) = check_matrix("lacpy: B", Layout::RowMajor, m, n, ldb, b.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_zlacpy(
            ROW_MAJOR,
            uplo_char(uplo),
            m as Int,
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f64>,
            lda as Int,
            b.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldb as Int,
        );
    }
}

/// `Complex32` matrix copy. See [`dlacpy`].
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn clacpy(
    uplo: Uplo,
    m: usize,
    n: usize,
    a: &[Complex32],
    lda: usize,
    b: &mut [Complex32],
    ldb: usize,
) {
    if let Err(e) = check_matrix("lacpy: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    if let Err(e) = check_matrix("lacpy: B", Layout::RowMajor, m, n, ldb, b.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_clacpy(
            ROW_MAJOR,
            uplo_char(uplo),
            m as Int,
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f32>,
            lda as Int,
            b.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldb as Int,
        );
    }
}

/// Compute a matrix norm (`Norm::Max`, `One`, `Inf`, `Frobenius`). (`f64`)
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn dlange(norm: Norm, m: usize, n: usize, a: &[f64], lda: usize) -> f64 {
    if let Err(e) = check_matrix("lange: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_dlange(
            ROW_MAJOR,
            norm.raw(),
            m as Int,
            n as Int,
            a.as_ptr(),
            lda as Int,
        )
    }
}

/// `f32` matrix norm. See [`dlange`].
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn slange(norm: Norm, m: usize, n: usize, a: &[f32], lda: usize) -> f32 {
    if let Err(e) = check_matrix("lange: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_slange(
            ROW_MAJOR,
            norm.raw(),
            m as Int,
            n as Int,
            a.as_ptr(),
            lda as Int,
        )
    }
}

/// `Complex64` matrix norm (returns the underlying real). See [`dlange`].
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn zlange(norm: Norm, m: usize, n: usize, a: &[Complex64], lda: usize) -> f64 {
    if let Err(e) = check_matrix("lange: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_zlange(
            ROW_MAJOR,
            norm.raw(),
            m as Int,
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f64>,
            lda as Int,
        )
    }
}

/// `Complex32` matrix norm (returns the underlying real). See [`dlange`].
/// # Panics
///
/// If a buffer is shorter than the shape and leading dimension require: LAPACKE does not check, and the call would read or write
/// past the slice (this function returns a plain value, so it cannot report an error).
pub fn clange(norm: Norm, m: usize, n: usize, a: &[Complex32], lda: usize) -> f32 {
    if let Err(e) = check_matrix("lange: A", Layout::RowMajor, m, n, lda, a.len()) {
        panic!("{e}");
    }
    unsafe {
        sys::LAPACKE_clange(
            ROW_MAJOR,
            norm.raw(),
            m as Int,
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f32>,
            lda as Int,
        )
    }
}

// =========================================================================
//   Advanced eigen / SVD: divide-and-conquer, relative-robust, partial,
//   generalized, Schur, Bunch-Kaufman, condition numbers, Householder
// =========================================================================

/// Range selector for the partial-eigenvalue / partial-SVD routines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Range {
    /// All eigenvalues / singular values.
    All,
    /// Half-open value range `[vl, vu)`.
    Values,
    /// Index range `[il, iu]` (1-based).
    Indices,
}

impl Range {
    fn raw(self) -> c_char {
        match self {
            Range::All => b'A' as c_char,
            Range::Values => b'V' as c_char,
            Range::Indices => b'I' as c_char,
        }
    }
}

/// Macro to compactly define an LAPACKE wrapper that returns
/// `Result<()>` from `info`.
macro_rules! lapack_call {
    ($name:expr, $fn:ident, $($arg:expr),* $(,)?) => {{
        let info = unsafe { sys::$fn($($arg,)*) };
        map_info($name, info)
    }};
}

// ----- syevd: divide-and-conquer symmetric eigen -----
/// Divide-and-conquer symmetric eigendecomposition. (`f64`)
pub fn dsyevd(
    jobz_v: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [f64],
    lda: usize,
    w: &mut [f64],
) -> Result<()> {
    check_matrix("syevd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("syevd: w", w.len(), n)?;
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_dsyevd,
        ROW_MAJOR,
        jobz,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        w.as_mut_ptr()
    )
}
/// `f32` divide-and-conquer eigen. See [`dsyevd`].
pub fn ssyevd(
    jobz_v: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [f32],
    lda: usize,
    w: &mut [f32],
) -> Result<()> {
    check_matrix("syevd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("syevd: w", w.len(), n)?;
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_ssyevd,
        ROW_MAJOR,
        jobz,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        w.as_mut_ptr()
    )
}
/// `Complex64` divide-and-conquer Hermitian eigen. See [`dsyevd`].
pub fn zheevd(
    jobz_v: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    w: &mut [f64],
) -> Result<()> {
    check_matrix("heevd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("heevd: w", w.len(), n)?;
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_zheevd,
        ROW_MAJOR,
        jobz,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        w.as_mut_ptr()
    )
}
/// `Complex32` divide-and-conquer Hermitian eigen. See [`dsyevd`].
pub fn cheevd(
    jobz_v: bool,
    uplo: Uplo,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    w: &mut [f32],
) -> Result<()> {
    check_matrix("heevd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("heevd: w", w.len(), n)?;
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_cheevd,
        ROW_MAJOR,
        jobz,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        w.as_mut_ptr()
    )
}

// ----- syevr/heevr: relative-robust eigen with optional range -----

/// Relative-robust symmetric eigendecomposition with optional range
/// selection. Returns the count of eigenvalues actually computed (in
/// the selected range). (`f64`)
pub fn dsyevr(
    jobz_v: bool,
    range: Range,
    uplo: Uplo,
    n: usize,
    a: &mut [f64],
    lda: usize,
    vl: f64,
    vu: f64,
    il: Int,
    iu: Int,
    abstol: f64,
    w: &mut [f64],
    z: &mut [f64],
    ldz: usize,
    isuppz: &mut [Int],
) -> Result<usize> {
    check_matrix("syevr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("syevr: w", w.len(), n)?;
    if jobz_v {
        check_matrix(
            "syevr: Z",
            Layout::RowMajor,
            n,
            if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            },
            ldz,
            z.len(),
        )?;
    }
    if jobz_v {
        check_vec(
            "syevr: isuppz",
            isuppz.len(),
            2 * (if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            }),
        )?;
    }
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    let mut m: Int = 0;
    let info = unsafe {
        sys::LAPACKE_dsyevr(
            ROW_MAJOR,
            jobz,
            range.raw(),
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            vl,
            vu,
            il,
            iu,
            abstol,
            &mut m,
            w.as_mut_ptr(),
            z.as_mut_ptr(),
            ldz as Int,
            isuppz.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(m as usize)
}

/// `f32` relative-robust eigen. See [`dsyevr`].
pub fn ssyevr(
    jobz_v: bool,
    range: Range,
    uplo: Uplo,
    n: usize,
    a: &mut [f32],
    lda: usize,
    vl: f32,
    vu: f32,
    il: Int,
    iu: Int,
    abstol: f32,
    w: &mut [f32],
    z: &mut [f32],
    ldz: usize,
    isuppz: &mut [Int],
) -> Result<usize> {
    check_matrix("syevr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("syevr: w", w.len(), n)?;
    if jobz_v {
        check_matrix(
            "syevr: Z",
            Layout::RowMajor,
            n,
            if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            },
            ldz,
            z.len(),
        )?;
    }
    if jobz_v {
        check_vec(
            "syevr: isuppz",
            isuppz.len(),
            2 * (if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            }),
        )?;
    }
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    let mut m: Int = 0;
    let info = unsafe {
        sys::LAPACKE_ssyevr(
            ROW_MAJOR,
            jobz,
            range.raw(),
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            vl,
            vu,
            il,
            iu,
            abstol,
            &mut m,
            w.as_mut_ptr(),
            z.as_mut_ptr(),
            ldz as Int,
            isuppz.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(m as usize)
}

/// `Complex64` relative-robust Hermitian eigen. See [`dsyevr`].
pub fn zheevr(
    jobz_v: bool,
    range: Range,
    uplo: Uplo,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    vl: f64,
    vu: f64,
    il: Int,
    iu: Int,
    abstol: f64,
    w: &mut [f64],
    z: &mut [Complex64],
    ldz: usize,
    isuppz: &mut [Int],
) -> Result<usize> {
    check_matrix("heevr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("heevr: w", w.len(), n)?;
    if jobz_v {
        check_matrix(
            "heevr: Z",
            Layout::RowMajor,
            n,
            if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            },
            ldz,
            z.len(),
        )?;
    }
    if jobz_v {
        check_vec(
            "heevr: isuppz",
            isuppz.len(),
            2 * (if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            }),
        )?;
    }
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    let mut m: Int = 0;
    let info = unsafe {
        sys::LAPACKE_zheevr(
            ROW_MAJOR,
            jobz,
            range.raw(),
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            vl,
            vu,
            il,
            iu,
            abstol,
            &mut m,
            w.as_mut_ptr(),
            z.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldz as Int,
            isuppz.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(m as usize)
}

/// `Complex32` relative-robust Hermitian eigen. See [`dsyevr`].
pub fn cheevr(
    jobz_v: bool,
    range: Range,
    uplo: Uplo,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    vl: f32,
    vu: f32,
    il: Int,
    iu: Int,
    abstol: f32,
    w: &mut [f32],
    z: &mut [Complex32],
    ldz: usize,
    isuppz: &mut [Int],
) -> Result<usize> {
    check_matrix("heevr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("heevr: w", w.len(), n)?;
    if jobz_v {
        check_matrix(
            "heevr: Z",
            Layout::RowMajor,
            n,
            if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            },
            ldz,
            z.len(),
        )?;
    }
    if jobz_v {
        check_vec(
            "heevr: isuppz",
            isuppz.len(),
            2 * (if range == Range::Indices {
                (iu - il + 1).max(0) as usize
            } else {
                n
            }),
        )?;
    }
    let jobz = if jobz_v { b'V' } else { b'N' } as c_char;
    let mut m: Int = 0;
    let info = unsafe {
        sys::LAPACKE_cheevr(
            ROW_MAJOR,
            jobz,
            range.raw(),
            uplo_char(uplo),
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            vl,
            vu,
            il,
            iu,
            abstol,
            &mut m,
            w.as_mut_ptr(),
            z.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldz as Int,
            isuppz.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(m as usize)
}

// ----- gesvdx: partial SVD with index/value range -----

/// Partial SVD by value or index range. (`f64`) Returns the number of
/// singular values actually computed.
pub fn dgesvdx(
    jobu_v: bool,
    jobvt_v: bool,
    range: Range,
    m: usize,
    n: usize,
    a: &mut [f64],
    lda: usize,
    vl: f64,
    vu: f64,
    il: Int,
    iu: Int,
    s: &mut [f64],
    u: &mut [f64],
    ldu: usize,
    vt: &mut [f64],
    ldvt: usize,
    superb: &mut [Int],
) -> Result<usize> {
    check_matrix("gesvdx: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gesvdx: s", s.len(), m.min(n))?;
    if jobu_v {
        check_matrix("gesvdx: U", Layout::RowMajor, m, m.min(n), ldu, u.len())?;
    }
    if jobvt_v {
        check_matrix("gesvdx: VT", Layout::RowMajor, m.min(n), n, ldvt, vt.len())?;
    }
    check_vec("gesvdx: superb", superb.len(), 12 * m.min(n))?;
    let jobu = if jobu_v { b'V' } else { b'N' } as c_char;
    let jobvt = if jobvt_v { b'V' } else { b'N' } as c_char;
    let mut ns: Int = 0;
    let info = unsafe {
        sys::LAPACKE_dgesvdx(
            ROW_MAJOR,
            jobu,
            jobvt,
            range.raw(),
            m as Int,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            vl,
            vu,
            il,
            iu,
            &mut ns,
            s.as_mut_ptr(),
            u.as_mut_ptr(),
            ldu as Int,
            vt.as_mut_ptr(),
            ldvt as Int,
            superb.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(ns as usize)
}

/// `f32` partial SVD. See [`dgesvdx`].
pub fn sgesvdx(
    jobu_v: bool,
    jobvt_v: bool,
    range: Range,
    m: usize,
    n: usize,
    a: &mut [f32],
    lda: usize,
    vl: f32,
    vu: f32,
    il: Int,
    iu: Int,
    s: &mut [f32],
    u: &mut [f32],
    ldu: usize,
    vt: &mut [f32],
    ldvt: usize,
    superb: &mut [Int],
) -> Result<usize> {
    check_matrix("gesvdx: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gesvdx: s", s.len(), m.min(n))?;
    if jobu_v {
        check_matrix("gesvdx: U", Layout::RowMajor, m, m.min(n), ldu, u.len())?;
    }
    if jobvt_v {
        check_matrix("gesvdx: VT", Layout::RowMajor, m.min(n), n, ldvt, vt.len())?;
    }
    check_vec("gesvdx: superb", superb.len(), 12 * m.min(n))?;
    let jobu = if jobu_v { b'V' } else { b'N' } as c_char;
    let jobvt = if jobvt_v { b'V' } else { b'N' } as c_char;
    let mut ns: Int = 0;
    let info = unsafe {
        sys::LAPACKE_sgesvdx(
            ROW_MAJOR,
            jobu,
            jobvt,
            range.raw(),
            m as Int,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            vl,
            vu,
            il,
            iu,
            &mut ns,
            s.as_mut_ptr(),
            u.as_mut_ptr(),
            ldu as Int,
            vt.as_mut_ptr(),
            ldvt as Int,
            superb.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(ns as usize)
}

/// `Complex64` partial SVD. See [`dgesvdx`].
pub fn zgesvdx(
    jobu_v: bool,
    jobvt_v: bool,
    range: Range,
    m: usize,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    vl: f64,
    vu: f64,
    il: Int,
    iu: Int,
    s: &mut [f64],
    u: &mut [Complex64],
    ldu: usize,
    vt: &mut [Complex64],
    ldvt: usize,
    superb: &mut [Int],
) -> Result<usize> {
    check_matrix("gesvdx: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gesvdx: s", s.len(), m.min(n))?;
    if jobu_v {
        check_matrix("gesvdx: U", Layout::RowMajor, m, m.min(n), ldu, u.len())?;
    }
    if jobvt_v {
        check_matrix("gesvdx: VT", Layout::RowMajor, m.min(n), n, ldvt, vt.len())?;
    }
    check_vec("gesvdx: superb", superb.len(), 12 * m.min(n))?;
    let jobu = if jobu_v { b'V' } else { b'N' } as c_char;
    let jobvt = if jobvt_v { b'V' } else { b'N' } as c_char;
    let mut ns: Int = 0;
    let info = unsafe {
        sys::LAPACKE_zgesvdx(
            ROW_MAJOR,
            jobu,
            jobvt,
            range.raw(),
            m as Int,
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            vl,
            vu,
            il,
            iu,
            &mut ns,
            s.as_mut_ptr(),
            u.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldu as Int,
            vt.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldvt as Int,
            superb.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(ns as usize)
}

/// `Complex32` partial SVD. See [`dgesvdx`].
pub fn cgesvdx(
    jobu_v: bool,
    jobvt_v: bool,
    range: Range,
    m: usize,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    vl: f32,
    vu: f32,
    il: Int,
    iu: Int,
    s: &mut [f32],
    u: &mut [Complex32],
    ldu: usize,
    vt: &mut [Complex32],
    ldvt: usize,
    superb: &mut [Int],
) -> Result<usize> {
    check_matrix("gesvdx: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gesvdx: s", s.len(), m.min(n))?;
    if jobu_v {
        check_matrix("gesvdx: U", Layout::RowMajor, m, m.min(n), ldu, u.len())?;
    }
    if jobvt_v {
        check_matrix("gesvdx: VT", Layout::RowMajor, m.min(n), n, ldvt, vt.len())?;
    }
    check_vec("gesvdx: superb", superb.len(), 12 * m.min(n))?;
    let jobu = if jobu_v { b'V' } else { b'N' } as c_char;
    let jobvt = if jobvt_v { b'V' } else { b'N' } as c_char;
    let mut ns: Int = 0;
    let info = unsafe {
        sys::LAPACKE_cgesvdx(
            ROW_MAJOR,
            jobu,
            jobvt,
            range.raw(),
            m as Int,
            n as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            vl,
            vu,
            il,
            iu,
            &mut ns,
            s.as_mut_ptr(),
            u.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldu as Int,
            vt.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldvt as Int,
            superb.as_mut_ptr(),
        )
    };
    map_info("lapack", info)?;
    Ok(ns as usize)
}

// ----- ggev: generalised non-symmetric eigenproblem -----

/// Generalised eigenproblem `A·x = λ·B·x`. Real version returns
/// eigenvalues as `(alphar + alphai·j) / beta`. (`f64`)
pub fn dggev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [f64],
    lda: usize,
    b: &mut [f64],
    ldb: usize,
    alphar: &mut [f64],
    alphai: &mut [f64],
    beta: &mut [f64],
    vl: &mut [f64],
    ldvl: usize,
    vr: &mut [f64],
    ldvr: usize,
) -> Result<()> {
    check_matrix("ggev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("ggev: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("ggev: alphar", alphar.len(), n)?;
    check_vec("ggev: alphai", alphai.len(), n)?;
    check_vec("ggev: beta", beta.len(), n)?;
    if compute_vl {
        check_matrix("ggev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("ggev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_dggev,
        ROW_MAJOR,
        jobvl,
        jobvr,
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        b.as_mut_ptr(),
        ldb as Int,
        alphar.as_mut_ptr(),
        alphai.as_mut_ptr(),
        beta.as_mut_ptr(),
        vl.as_mut_ptr(),
        ldvl as Int,
        vr.as_mut_ptr(),
        ldvr as Int
    )
}

/// `f32` generalised eig. See [`dggev`].
pub fn sggev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [f32],
    lda: usize,
    b: &mut [f32],
    ldb: usize,
    alphar: &mut [f32],
    alphai: &mut [f32],
    beta: &mut [f32],
    vl: &mut [f32],
    ldvl: usize,
    vr: &mut [f32],
    ldvr: usize,
) -> Result<()> {
    check_matrix("ggev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("ggev: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("ggev: alphar", alphar.len(), n)?;
    check_vec("ggev: alphai", alphai.len(), n)?;
    check_vec("ggev: beta", beta.len(), n)?;
    if compute_vl {
        check_matrix("ggev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("ggev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_sggev,
        ROW_MAJOR,
        jobvl,
        jobvr,
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        b.as_mut_ptr(),
        ldb as Int,
        alphar.as_mut_ptr(),
        alphai.as_mut_ptr(),
        beta.as_mut_ptr(),
        vl.as_mut_ptr(),
        ldvl as Int,
        vr.as_mut_ptr(),
        ldvr as Int
    )
}

/// `Complex64` generalised eig. Returns single complex `alpha` (no
/// split). See [`dggev`].
pub fn zggev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    b: &mut [Complex64],
    ldb: usize,
    alpha: &mut [Complex64],
    beta: &mut [Complex64],
    vl: &mut [Complex64],
    ldvl: usize,
    vr: &mut [Complex64],
    ldvr: usize,
) -> Result<()> {
    check_matrix("ggev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("ggev: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("ggev: alpha", alpha.len(), n)?;
    check_vec("ggev: beta", beta.len(), n)?;
    if compute_vl {
        check_matrix("ggev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("ggev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_zggev,
        ROW_MAJOR,
        jobvl,
        jobvr,
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        b.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldb as Int,
        alpha.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        beta.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        vl.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldvl as Int,
        vr.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldvr as Int
    )
}

/// `Complex32` generalised eig. See [`zggev`].
pub fn cggev(
    compute_vl: bool,
    compute_vr: bool,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    b: &mut [Complex32],
    ldb: usize,
    alpha: &mut [Complex32],
    beta: &mut [Complex32],
    vl: &mut [Complex32],
    ldvl: usize,
    vr: &mut [Complex32],
    ldvr: usize,
) -> Result<()> {
    check_matrix("ggev: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("ggev: B", Layout::RowMajor, n, n, ldb, b.len())?;
    check_vec("ggev: alpha", alpha.len(), n)?;
    check_vec("ggev: beta", beta.len(), n)?;
    if compute_vl {
        check_matrix("ggev: VL", Layout::RowMajor, n, n, ldvl, vl.len())?;
    }
    if compute_vr {
        check_matrix("ggev: VR", Layout::RowMajor, n, n, ldvr, vr.len())?;
    }
    let jobvl = if compute_vl { b'V' } else { b'N' } as c_char;
    let jobvr = if compute_vr { b'V' } else { b'N' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_cggev,
        ROW_MAJOR,
        jobvl,
        jobvr,
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        b.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldb as Int,
        alpha.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        beta.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        vl.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldvl as Int,
        vr.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldvr as Int
    )
}

// ----- gees: Schur decomposition (no eigenvalue selection callback) -----

/// Schur decomposition `A = Z · T · Zᵀ`. The eigenvalue-selection
/// callback (`select`) is passed `None` here; use the sys crate
/// directly if you need to filter eigenvalues. Returns `sdim`, the
/// number of eigenvalues that satisfied the (absent) selection. (`f64`)
pub fn dgees(
    compute_vs: bool,
    n: usize,
    a: &mut [f64],
    lda: usize,
    wr: &mut [f64],
    wi: &mut [f64],
    vs: &mut [f64],
    ldvs: usize,
) -> Result<usize> {
    check_matrix("gees: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("gees: wr", wr.len(), n)?;
    check_vec("gees: wi", wi.len(), n)?;
    if compute_vs {
        check_matrix("gees: VS", Layout::RowMajor, n, n, ldvs, vs.len())?;
    }
    let jobvs = if compute_vs { b'V' } else { b'N' } as c_char;
    let mut sdim: Int = 0;
    let info = unsafe {
        sys::LAPACKE_dgees(
            ROW_MAJOR,
            jobvs,
            b'N' as c_char,
            None,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            &mut sdim,
            wr.as_mut_ptr(),
            wi.as_mut_ptr(),
            vs.as_mut_ptr(),
            ldvs as Int,
        )
    };
    map_info("lapack", info)?;
    Ok(sdim as usize)
}

/// `f32` Schur decomposition. See [`dgees`].
pub fn sgees(
    compute_vs: bool,
    n: usize,
    a: &mut [f32],
    lda: usize,
    wr: &mut [f32],
    wi: &mut [f32],
    vs: &mut [f32],
    ldvs: usize,
) -> Result<usize> {
    check_matrix("gees: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("gees: wr", wr.len(), n)?;
    check_vec("gees: wi", wi.len(), n)?;
    if compute_vs {
        check_matrix("gees: VS", Layout::RowMajor, n, n, ldvs, vs.len())?;
    }
    let jobvs = if compute_vs { b'V' } else { b'N' } as c_char;
    let mut sdim: Int = 0;
    let info = unsafe {
        sys::LAPACKE_sgees(
            ROW_MAJOR,
            jobvs,
            b'N' as c_char,
            None,
            n as Int,
            a.as_mut_ptr(),
            lda as Int,
            &mut sdim,
            wr.as_mut_ptr(),
            wi.as_mut_ptr(),
            vs.as_mut_ptr(),
            ldvs as Int,
        )
    };
    map_info("lapack", info)?;
    Ok(sdim as usize)
}

// ----- sytrf / sytrs / sytri: Bunch-Kaufman family for symmetric -----

/// Bunch-Kaufman factorisation `A = L·D·Lᵀ` for symmetric indefinite. (`f64`)
pub fn dsytrf(uplo: Uplo, n: usize, a: &mut [f64], lda: usize, ipiv: &mut [Int]) -> Result<()> {
    check_matrix("sytrf: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("sytrf: ipiv", ipiv.len(), n)?;
    lapack_call!(
        "lapack",
        LAPACKE_dsytrf,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        ipiv.as_mut_ptr()
    )
}
/// `f32` Bunch-Kaufman factorisation. See [`dsytrf`].
pub fn ssytrf(uplo: Uplo, n: usize, a: &mut [f32], lda: usize, ipiv: &mut [Int]) -> Result<()> {
    check_matrix("sytrf: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("sytrf: ipiv", ipiv.len(), n)?;
    lapack_call!(
        "lapack",
        LAPACKE_ssytrf,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        ipiv.as_mut_ptr()
    )
}
/// `Complex64` symmetric Bunch-Kaufman factorisation. See [`dsytrf`].
pub fn zsytrf(
    uplo: Uplo,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    ipiv: &mut [Int],
) -> Result<()> {
    check_matrix("sytrf: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("sytrf: ipiv", ipiv.len(), n)?;
    lapack_call!(
        "lapack",
        LAPACKE_zsytrf,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        ipiv.as_mut_ptr()
    )
}
/// `Complex32` symmetric Bunch-Kaufman factorisation. See [`dsytrf`].
pub fn csytrf(
    uplo: Uplo,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    ipiv: &mut [Int],
) -> Result<()> {
    check_matrix("sytrf: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("sytrf: ipiv", ipiv.len(), n)?;
    lapack_call!(
        "lapack",
        LAPACKE_csytrf,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        ipiv.as_mut_ptr()
    )
}

/// Solve after [`dsytrf`].
pub fn dsytrs(
    uplo: Uplo,
    n: usize,
    nrhs: usize,
    a: &[f64],
    lda: usize,
    ipiv: &[Int],
    b: &mut [f64],
    ldb: usize,
) -> Result<()> {
    check_matrix("sytrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("sytrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    check_bk_pivots("sytrs: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_dsytrs,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        nrhs as Int,
        a.as_ptr(),
        lda as Int,
        ipiv.as_ptr(),
        b.as_mut_ptr(),
        ldb as Int
    )
}
/// `f32` solve after [`ssytrf`].
pub fn ssytrs(
    uplo: Uplo,
    n: usize,
    nrhs: usize,
    a: &[f32],
    lda: usize,
    ipiv: &[Int],
    b: &mut [f32],
    ldb: usize,
) -> Result<()> {
    check_matrix("sytrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("sytrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    check_bk_pivots("sytrs: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_ssytrs,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        nrhs as Int,
        a.as_ptr(),
        lda as Int,
        ipiv.as_ptr(),
        b.as_mut_ptr(),
        ldb as Int
    )
}
/// `Complex64` solve after [`zsytrf`].
pub fn zsytrs(
    uplo: Uplo,
    n: usize,
    nrhs: usize,
    a: &[Complex64],
    lda: usize,
    ipiv: &[Int],
    b: &mut [Complex64],
    ldb: usize,
) -> Result<()> {
    check_matrix("sytrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("sytrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    check_bk_pivots("sytrs: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_zsytrs,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        nrhs as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f64>,
        lda as Int,
        ipiv.as_ptr(),
        b.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldb as Int
    )
}
/// `Complex32` solve after [`csytrf`].
pub fn csytrs(
    uplo: Uplo,
    n: usize,
    nrhs: usize,
    a: &[Complex32],
    lda: usize,
    ipiv: &[Int],
    b: &mut [Complex32],
    ldb: usize,
) -> Result<()> {
    check_matrix("sytrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("sytrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    check_bk_pivots("sytrs: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_csytrs,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        nrhs as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f32>,
        lda as Int,
        ipiv.as_ptr(),
        b.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldb as Int
    )
}

/// Inverse from [`dsytrf`].
pub fn dsytri(uplo: Uplo, n: usize, a: &mut [f64], lda: usize, ipiv: &[Int]) -> Result<()> {
    check_matrix("sytri: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_bk_pivots("sytri: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_dsytri,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        ipiv.as_ptr()
    )
}
/// `f32` inverse from [`ssytrf`].
pub fn ssytri(uplo: Uplo, n: usize, a: &mut [f32], lda: usize, ipiv: &[Int]) -> Result<()> {
    check_matrix("sytri: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_bk_pivots("sytri: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_ssytri,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        ipiv.as_ptr()
    )
}
/// `Complex64` inverse from [`zsytrf`].
pub fn zsytri(uplo: Uplo, n: usize, a: &mut [Complex64], lda: usize, ipiv: &[Int]) -> Result<()> {
    check_matrix("sytri: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_bk_pivots("sytri: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_zsytri,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        ipiv.as_ptr()
    )
}
/// `Complex32` inverse from [`csytrf`].
pub fn csytri(uplo: Uplo, n: usize, a: &mut [Complex32], lda: usize, ipiv: &[Int]) -> Result<()> {
    check_matrix("sytri: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_bk_pivots("sytri: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_csytri,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        ipiv.as_ptr()
    )
}

// ----- hetrf / hetrs / hetri: Hermitian Bunch-Kaufman (complex only) -----

/// Hermitian Bunch-Kaufman factorisation. (`Complex64`)
pub fn zhetrf(
    uplo: Uplo,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    ipiv: &mut [Int],
) -> Result<()> {
    check_matrix("hetrf: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("hetrf: ipiv", ipiv.len(), n)?;
    lapack_call!(
        "lapack",
        LAPACKE_zhetrf,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        ipiv.as_mut_ptr()
    )
}
/// `Complex32` Hermitian Bunch-Kaufman. See [`zhetrf`].
pub fn chetrf(
    uplo: Uplo,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    ipiv: &mut [Int],
) -> Result<()> {
    check_matrix("hetrf: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("hetrf: ipiv", ipiv.len(), n)?;
    lapack_call!(
        "lapack",
        LAPACKE_chetrf,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        ipiv.as_mut_ptr()
    )
}
/// `Complex64` solve after [`zhetrf`].
pub fn zhetrs(
    uplo: Uplo,
    n: usize,
    nrhs: usize,
    a: &[Complex64],
    lda: usize,
    ipiv: &[Int],
    b: &mut [Complex64],
    ldb: usize,
) -> Result<()> {
    check_matrix("hetrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("hetrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    check_bk_pivots("hetrs: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_zhetrs,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        nrhs as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f64>,
        lda as Int,
        ipiv.as_ptr(),
        b.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldb as Int
    )
}
/// `Complex32` solve after [`chetrf`].
pub fn chetrs(
    uplo: Uplo,
    n: usize,
    nrhs: usize,
    a: &[Complex32],
    lda: usize,
    ipiv: &[Int],
    b: &mut [Complex32],
    ldb: usize,
) -> Result<()> {
    check_matrix("hetrs: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_matrix("hetrs: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
    check_bk_pivots("hetrs: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_chetrs,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        nrhs as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f32>,
        lda as Int,
        ipiv.as_ptr(),
        b.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldb as Int
    )
}
/// `Complex64` inverse from [`zhetrf`].
pub fn zhetri(uplo: Uplo, n: usize, a: &mut [Complex64], lda: usize, ipiv: &[Int]) -> Result<()> {
    check_matrix("hetri: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_bk_pivots("hetri: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_zhetri,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        ipiv.as_ptr()
    )
}
/// `Complex32` inverse from [`chetrf`].
pub fn chetri(uplo: Uplo, n: usize, a: &mut [Complex32], lda: usize, ipiv: &[Int]) -> Result<()> {
    check_matrix("hetri: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_bk_pivots("hetri: ipiv", ipiv, n)?;
    lapack_call!(
        "lapack",
        LAPACKE_chetri,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        ipiv.as_ptr()
    )
}

// ----- gelss: SVD-based least-squares -----

/// SVD-based least-squares solve. Returns the rank found. (`f64`)
pub fn dgelss(
    m: usize,
    n: usize,
    nrhs: usize,
    a: &mut [f64],
    lda: usize,
    b: &mut [f64],
    ldb: usize,
    s: &mut [f64],
    rcond: f64,
) -> Result<usize> {
    check_matrix("gelss: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_matrix("gelss: B", Layout::RowMajor, m.max(n), nrhs, ldb, b.len())?;
    check_vec("gelss: s", s.len(), m.min(n))?;
    let mut rank: Int = 0;
    let info = unsafe {
        sys::LAPACKE_dgelss(
            ROW_MAJOR,
            m as Int,
            n as Int,
            nrhs as Int,
            a.as_mut_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
            s.as_mut_ptr(),
            rcond,
            &mut rank,
        )
    };
    map_info("lapack", info)?;
    Ok(rank as usize)
}
/// `f32` SVD-LSQ. See [`dgelss`].
pub fn sgelss(
    m: usize,
    n: usize,
    nrhs: usize,
    a: &mut [f32],
    lda: usize,
    b: &mut [f32],
    ldb: usize,
    s: &mut [f32],
    rcond: f32,
) -> Result<usize> {
    check_matrix("gelss: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_matrix("gelss: B", Layout::RowMajor, m.max(n), nrhs, ldb, b.len())?;
    check_vec("gelss: s", s.len(), m.min(n))?;
    let mut rank: Int = 0;
    let info = unsafe {
        sys::LAPACKE_sgelss(
            ROW_MAJOR,
            m as Int,
            n as Int,
            nrhs as Int,
            a.as_mut_ptr(),
            lda as Int,
            b.as_mut_ptr(),
            ldb as Int,
            s.as_mut_ptr(),
            rcond,
            &mut rank,
        )
    };
    map_info("lapack", info)?;
    Ok(rank as usize)
}
/// `Complex64` SVD-LSQ. See [`dgelss`].
pub fn zgelss(
    m: usize,
    n: usize,
    nrhs: usize,
    a: &mut [Complex64],
    lda: usize,
    b: &mut [Complex64],
    ldb: usize,
    s: &mut [f64],
    rcond: f64,
) -> Result<usize> {
    check_matrix("gelss: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_matrix("gelss: B", Layout::RowMajor, m.max(n), nrhs, ldb, b.len())?;
    check_vec("gelss: s", s.len(), m.min(n))?;
    let mut rank: Int = 0;
    let info = unsafe {
        sys::LAPACKE_zgelss(
            ROW_MAJOR,
            m as Int,
            n as Int,
            nrhs as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            lda as Int,
            b.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            ldb as Int,
            s.as_mut_ptr(),
            rcond,
            &mut rank,
        )
    };
    map_info("lapack", info)?;
    Ok(rank as usize)
}
/// `Complex32` SVD-LSQ. See [`dgelss`].
pub fn cgelss(
    m: usize,
    n: usize,
    nrhs: usize,
    a: &mut [Complex32],
    lda: usize,
    b: &mut [Complex32],
    ldb: usize,
    s: &mut [f32],
    rcond: f32,
) -> Result<usize> {
    check_matrix("gelss: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_matrix("gelss: B", Layout::RowMajor, m.max(n), nrhs, ldb, b.len())?;
    check_vec("gelss: s", s.len(), m.min(n))?;
    let mut rank: Int = 0;
    let info = unsafe {
        sys::LAPACKE_cgelss(
            ROW_MAJOR,
            m as Int,
            n as Int,
            nrhs as Int,
            a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            lda as Int,
            b.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            ldb as Int,
            s.as_mut_ptr(),
            rcond,
            &mut rank,
        )
    };
    map_info("lapack", info)?;
    Ok(rank as usize)
}

// ----- ormqr / unmqr: apply Q from QR factorisation -----

/// Apply `Q` from [`geqrf`] to `C`: `C := op(Q) · C` or `C · op(Q)`.
/// `side = b'L'` for left, `b'R'` for right. `trans = b'N'` or `b'T'`. (`f64`)
pub fn dormqr(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[f64],
    lda: usize,
    tau: &[f64],
    c: &mut [f64],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "ormqr: A",
        Layout::RowMajor,
        if side_l { m } else { n },
        k,
        lda,
        a.len(),
    )?;
    check_vec("ormqr: tau", tau.len(), k)?;
    check_matrix("ormqr: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_dormqr,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr(),
        lda as Int,
        tau.as_ptr(),
        c.as_mut_ptr(),
        ldc as Int
    )
}
/// `f32` apply Q from QR. See [`dormqr`].
pub fn sormqr(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[f32],
    lda: usize,
    tau: &[f32],
    c: &mut [f32],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "ormqr: A",
        Layout::RowMajor,
        if side_l { m } else { n },
        k,
        lda,
        a.len(),
    )?;
    check_vec("ormqr: tau", tau.len(), k)?;
    check_matrix("ormqr: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_sormqr,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr(),
        lda as Int,
        tau.as_ptr(),
        c.as_mut_ptr(),
        ldc as Int
    )
}
/// `Complex64` apply Q from QR. `trans = b'N'` or `b'C'` (conj-transpose).
pub fn zunmqr(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[Complex64],
    lda: usize,
    tau: &[Complex64],
    c: &mut [Complex64],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "unmqr: A",
        Layout::RowMajor,
        if side_l { m } else { n },
        k,
        lda,
        a.len(),
    )?;
    check_vec("unmqr: tau", tau.len(), k)?;
    check_matrix("unmqr: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_zunmqr,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f64>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f64>,
        c.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldc as Int
    )
}
/// `Complex32` apply Q from QR. See [`zunmqr`].
pub fn cunmqr(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[Complex32],
    lda: usize,
    tau: &[Complex32],
    c: &mut [Complex32],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "unmqr: A",
        Layout::RowMajor,
        if side_l { m } else { n },
        k,
        lda,
        a.len(),
    )?;
    check_vec("unmqr: tau", tau.len(), k)?;
    check_matrix("unmqr: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_cunmqr,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f32>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f32>,
        c.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldc as Int
    )
}

// ----- orglq / unglq + ormlq / unmlq: form/apply Q from LQ -----

/// Form `Q` from [`gelqf`]. See [`dorgqr`] for analogous QR. (`f64`)
pub fn dorglq(m: usize, n: usize, k: usize, a: &mut [f64], lda: usize, tau: &[f64]) -> Result<()> {
    check_matrix("orglq: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("orglq: tau", tau.len(), k)?;
    lapack_call!(
        "lapack",
        LAPACKE_dorglq,
        ROW_MAJOR,
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_ptr()
    )
}
/// `f32` form Q from LQ. See [`dorglq`].
pub fn sorglq(m: usize, n: usize, k: usize, a: &mut [f32], lda: usize, tau: &[f32]) -> Result<()> {
    check_matrix("orglq: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("orglq: tau", tau.len(), k)?;
    lapack_call!(
        "lapack",
        LAPACKE_sorglq,
        ROW_MAJOR,
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_ptr()
    )
}
/// `Complex64` form Q from LQ. See [`dorglq`].
pub fn zunglq(
    m: usize,
    n: usize,
    k: usize,
    a: &mut [Complex64],
    lda: usize,
    tau: &[Complex64],
) -> Result<()> {
    check_matrix("unglq: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("unglq: tau", tau.len(), k)?;
    lapack_call!(
        "lapack",
        LAPACKE_zunglq,
        ROW_MAJOR,
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f64>
    )
}
/// `Complex32` form Q from LQ. See [`dorglq`].
pub fn cunglq(
    m: usize,
    n: usize,
    k: usize,
    a: &mut [Complex32],
    lda: usize,
    tau: &[Complex32],
) -> Result<()> {
    check_matrix("unglq: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("unglq: tau", tau.len(), k)?;
    lapack_call!(
        "lapack",
        LAPACKE_cunglq,
        ROW_MAJOR,
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f32>
    )
}

/// Apply Q from LQ. (`f64`)
pub fn dormlq(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[f64],
    lda: usize,
    tau: &[f64],
    c: &mut [f64],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "ormlq: A",
        Layout::RowMajor,
        k,
        if side_l { m } else { n },
        lda,
        a.len(),
    )?;
    check_vec("ormlq: tau", tau.len(), k)?;
    check_matrix("ormlq: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_dormlq,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr(),
        lda as Int,
        tau.as_ptr(),
        c.as_mut_ptr(),
        ldc as Int
    )
}
/// `f32` apply Q from LQ. See [`dormlq`].
pub fn sormlq(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[f32],
    lda: usize,
    tau: &[f32],
    c: &mut [f32],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "ormlq: A",
        Layout::RowMajor,
        k,
        if side_l { m } else { n },
        lda,
        a.len(),
    )?;
    check_vec("ormlq: tau", tau.len(), k)?;
    check_matrix("ormlq: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_sormlq,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr(),
        lda as Int,
        tau.as_ptr(),
        c.as_mut_ptr(),
        ldc as Int
    )
}
/// `Complex64` apply Q from LQ. See [`dormlq`].
pub fn zunmlq(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[Complex64],
    lda: usize,
    tau: &[Complex64],
    c: &mut [Complex64],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "unmlq: A",
        Layout::RowMajor,
        k,
        if side_l { m } else { n },
        lda,
        a.len(),
    )?;
    check_vec("unmlq: tau", tau.len(), k)?;
    check_matrix("unmlq: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_zunmlq,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f64>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f64>,
        c.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        ldc as Int
    )
}
/// `Complex32` apply Q from LQ. See [`dormlq`].
pub fn cunmlq(
    side_l: bool,
    trans: Trans,
    m: usize,
    n: usize,
    k: usize,
    a: &[Complex32],
    lda: usize,
    tau: &[Complex32],
    c: &mut [Complex32],
    ldc: usize,
) -> Result<()> {
    check_matrix(
        "unmlq: A",
        Layout::RowMajor,
        k,
        if side_l { m } else { n },
        lda,
        a.len(),
    )?;
    check_vec("unmlq: tau", tau.len(), k)?;
    check_matrix("unmlq: C", Layout::RowMajor, m, n, ldc, c.len())?;
    let side = if side_l { b'L' } else { b'R' } as c_char;
    lapack_call!(
        "lapack",
        LAPACKE_cunmlq,
        ROW_MAJOR,
        side,
        trans_char(trans),
        m as Int,
        n as Int,
        k as Int,
        a.as_ptr() as *const sys::__BindgenComplex<f32>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f32>,
        c.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        ldc as Int
    )
}

// ----- gehrd / gebrd: Hessenberg / bidiagonal reduction -----

/// Reduce general matrix to upper Hessenberg form. (`f64`)
pub fn dgehrd(
    n: usize,
    ilo: Int,
    ihi: Int,
    a: &mut [f64],
    lda: usize,
    tau: &mut [f64],
) -> Result<()> {
    check_matrix("gehrd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("gehrd: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_dgehrd,
        ROW_MAJOR,
        n as Int,
        ilo,
        ihi,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_mut_ptr()
    )
}
/// `f32` Hessenberg reduction. See [`dgehrd`].
pub fn sgehrd(
    n: usize,
    ilo: Int,
    ihi: Int,
    a: &mut [f32],
    lda: usize,
    tau: &mut [f32],
) -> Result<()> {
    check_matrix("gehrd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("gehrd: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_sgehrd,
        ROW_MAJOR,
        n as Int,
        ilo,
        ihi,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_mut_ptr()
    )
}
/// `Complex64` Hessenberg reduction. See [`dgehrd`].
pub fn zgehrd(
    n: usize,
    ilo: Int,
    ihi: Int,
    a: &mut [Complex64],
    lda: usize,
    tau: &mut [Complex64],
) -> Result<()> {
    check_matrix("gehrd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("gehrd: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_zgehrd,
        ROW_MAJOR,
        n as Int,
        ilo,
        ihi,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        tau.as_mut_ptr() as *mut sys::__BindgenComplex<f64>
    )
}
/// `Complex32` Hessenberg reduction. See [`dgehrd`].
pub fn cgehrd(
    n: usize,
    ilo: Int,
    ihi: Int,
    a: &mut [Complex32],
    lda: usize,
    tau: &mut [Complex32],
) -> Result<()> {
    check_matrix("gehrd: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("gehrd: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_cgehrd,
        ROW_MAJOR,
        n as Int,
        ilo,
        ihi,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        tau.as_mut_ptr() as *mut sys::__BindgenComplex<f32>
    )
}

/// Reduce general matrix to bidiagonal form (preprocess for SVD). (`f64`)
pub fn dgebrd(
    m: usize,
    n: usize,
    a: &mut [f64],
    lda: usize,
    d: &mut [f64],
    e: &mut [f64],
    tauq: &mut [f64],
    taup: &mut [f64],
) -> Result<()> {
    check_matrix("gebrd: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gebrd: d", d.len(), m.min(n))?;
    check_vec("gebrd: e", e.len(), m.min(n).saturating_sub(1))?;
    check_vec("gebrd: tauq", tauq.len(), m.min(n))?;
    check_vec("gebrd: taup", taup.len(), m.min(n))?;
    lapack_call!(
        "lapack",
        LAPACKE_dgebrd,
        ROW_MAJOR,
        m as Int,
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        d.as_mut_ptr(),
        e.as_mut_ptr(),
        tauq.as_mut_ptr(),
        taup.as_mut_ptr()
    )
}
/// `f32` bidiag reduction. See [`dgebrd`].
pub fn sgebrd(
    m: usize,
    n: usize,
    a: &mut [f32],
    lda: usize,
    d: &mut [f32],
    e: &mut [f32],
    tauq: &mut [f32],
    taup: &mut [f32],
) -> Result<()> {
    check_matrix("gebrd: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gebrd: d", d.len(), m.min(n))?;
    check_vec("gebrd: e", e.len(), m.min(n).saturating_sub(1))?;
    check_vec("gebrd: tauq", tauq.len(), m.min(n))?;
    check_vec("gebrd: taup", taup.len(), m.min(n))?;
    lapack_call!(
        "lapack",
        LAPACKE_sgebrd,
        ROW_MAJOR,
        m as Int,
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        d.as_mut_ptr(),
        e.as_mut_ptr(),
        tauq.as_mut_ptr(),
        taup.as_mut_ptr()
    )
}
/// `Complex64` bidiag reduction. `d` and `e` are real.
pub fn zgebrd(
    m: usize,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    d: &mut [f64],
    e: &mut [f64],
    tauq: &mut [Complex64],
    taup: &mut [Complex64],
) -> Result<()> {
    check_matrix("gebrd: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gebrd: d", d.len(), m.min(n))?;
    check_vec("gebrd: e", e.len(), m.min(n).saturating_sub(1))?;
    check_vec("gebrd: tauq", tauq.len(), m.min(n))?;
    check_vec("gebrd: taup", taup.len(), m.min(n))?;
    lapack_call!(
        "lapack",
        LAPACKE_zgebrd,
        ROW_MAJOR,
        m as Int,
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        d.as_mut_ptr(),
        e.as_mut_ptr(),
        tauq.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        taup.as_mut_ptr() as *mut sys::__BindgenComplex<f64>
    )
}
/// `Complex32` bidiag reduction. See [`zgebrd`].
pub fn cgebrd(
    m: usize,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    d: &mut [f32],
    e: &mut [f32],
    tauq: &mut [Complex32],
    taup: &mut [Complex32],
) -> Result<()> {
    check_matrix("gebrd: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec("gebrd: d", d.len(), m.min(n))?;
    check_vec("gebrd: e", e.len(), m.min(n).saturating_sub(1))?;
    check_vec("gebrd: tauq", tauq.len(), m.min(n))?;
    check_vec("gebrd: taup", taup.len(), m.min(n))?;
    lapack_call!(
        "lapack",
        LAPACKE_cgebrd,
        ROW_MAJOR,
        m as Int,
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        d.as_mut_ptr(),
        e.as_mut_ptr(),
        tauq.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        taup.as_mut_ptr() as *mut sys::__BindgenComplex<f32>
    )
}

// ----- orgtr/ungtr: form Q from Hessenberg/tridiag reduction -----

/// Form `Q` from a tridiagonal reduction. (`f64`)
pub fn dorgtr(uplo: Uplo, n: usize, a: &mut [f64], lda: usize, tau: &[f64]) -> Result<()> {
    check_matrix("orgtr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("orgtr: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_dorgtr,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_ptr()
    )
}
/// `f32` form Q from tridiag reduction.
pub fn sorgtr(uplo: Uplo, n: usize, a: &mut [f32], lda: usize, tau: &[f32]) -> Result<()> {
    check_matrix("orgtr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("orgtr: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_sorgtr,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_ptr()
    )
}
/// `Complex64` form Q from Hermitian tridiag reduction.
pub fn zungtr(
    uplo: Uplo,
    n: usize,
    a: &mut [Complex64],
    lda: usize,
    tau: &[Complex64],
) -> Result<()> {
    check_matrix("ungtr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("ungtr: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_zungtr,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f64>
    )
}
/// `Complex32` form Q from Hermitian tridiag reduction.
pub fn cungtr(
    uplo: Uplo,
    n: usize,
    a: &mut [Complex32],
    lda: usize,
    tau: &[Complex32],
) -> Result<()> {
    check_matrix("ungtr: A", Layout::RowMajor, n, n, lda, a.len())?;
    check_vec("ungtr: tau", tau.len(), n.saturating_sub(1))?;
    lapack_call!(
        "lapack",
        LAPACKE_cungtr,
        ROW_MAJOR,
        uplo_char(uplo),
        n as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f32>
    )
}

// ----- orgbr/ungbr: form Q (or P) from bidiag reduction -----

/// Which factor of a bidiag reduction to form: Q (left) or P (right).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BidiagVect {
    Q,
    P,
}
impl BidiagVect {
    fn raw(self) -> c_char {
        match self {
            BidiagVect::Q => b'Q' as c_char,
            BidiagVect::P => b'P' as c_char,
        }
    }
}

/// Form `Q` (or `P`) from [`dgebrd`]. (`f64`)
pub fn dorgbr(
    vect: BidiagVect,
    m: usize,
    n: usize,
    k: usize,
    a: &mut [f64],
    lda: usize,
    tau: &[f64],
) -> Result<()> {
    check_matrix("orgbr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec(
        "orgbr: tau",
        tau.len(),
        if matches!(vect, BidiagVect::Q) {
            m.min(k)
        } else {
            n.min(k)
        },
    )?;
    lapack_call!(
        "lapack",
        LAPACKE_dorgbr,
        ROW_MAJOR,
        vect.raw(),
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_ptr()
    )
}
/// `f32` form Q/P from bidiag reduction.
pub fn sorgbr(
    vect: BidiagVect,
    m: usize,
    n: usize,
    k: usize,
    a: &mut [f32],
    lda: usize,
    tau: &[f32],
) -> Result<()> {
    check_matrix("orgbr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec(
        "orgbr: tau",
        tau.len(),
        if matches!(vect, BidiagVect::Q) {
            m.min(k)
        } else {
            n.min(k)
        },
    )?;
    lapack_call!(
        "lapack",
        LAPACKE_sorgbr,
        ROW_MAJOR,
        vect.raw(),
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr(),
        lda as Int,
        tau.as_ptr()
    )
}
/// `Complex64` form Q/P from bidiag reduction.
pub fn zungbr(
    vect: BidiagVect,
    m: usize,
    n: usize,
    k: usize,
    a: &mut [Complex64],
    lda: usize,
    tau: &[Complex64],
) -> Result<()> {
    check_matrix("ungbr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec(
        "ungbr: tau",
        tau.len(),
        if matches!(vect, BidiagVect::Q) {
            m.min(k)
        } else {
            n.min(k)
        },
    )?;
    lapack_call!(
        "lapack",
        LAPACKE_zungbr,
        ROW_MAJOR,
        vect.raw(),
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f64>
    )
}
/// `Complex32` form Q/P from bidiag reduction.
pub fn cungbr(
    vect: BidiagVect,
    m: usize,
    n: usize,
    k: usize,
    a: &mut [Complex32],
    lda: usize,
    tau: &[Complex32],
) -> Result<()> {
    check_matrix("ungbr: A", Layout::RowMajor, m, n, lda, a.len())?;
    check_vec(
        "ungbr: tau",
        tau.len(),
        if matches!(vect, BidiagVect::Q) {
            m.min(k)
        } else {
            n.min(k)
        },
    )?;
    lapack_call!(
        "lapack",
        LAPACKE_cungbr,
        ROW_MAJOR,
        vect.raw(),
        m as Int,
        n as Int,
        k as Int,
        a.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
        lda as Int,
        tau.as_ptr() as *const sys::__BindgenComplex<f32>
    )
}

// ----- gecon/pocon: condition-number estimators -----

/// Reciprocal condition number of a general matrix (after [`getrf`]).
/// `anorm` is the input matrix's `Norm::One` or `Norm::Inf` value
/// (compute via [`dlange`]). (`f64`)
pub fn dgecon(norm: Norm, n: usize, a: &[f64], lda: usize, anorm: f64) -> Result<f64> {
    check_matrix("gecon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f64 = 0.0;
    let info = unsafe {
        sys::LAPACKE_dgecon(
            ROW_MAJOR,
            norm.raw(),
            n as Int,
            a.as_ptr(),
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}
/// `f32` general condition number. See [`dgecon`].
pub fn sgecon(norm: Norm, n: usize, a: &[f32], lda: usize, anorm: f32) -> Result<f32> {
    check_matrix("gecon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f32 = 0.0;
    let info = unsafe {
        sys::LAPACKE_sgecon(
            ROW_MAJOR,
            norm.raw(),
            n as Int,
            a.as_ptr(),
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}
/// `Complex64` general condition number. See [`dgecon`].
pub fn zgecon(norm: Norm, n: usize, a: &[Complex64], lda: usize, anorm: f64) -> Result<f64> {
    check_matrix("gecon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f64 = 0.0;
    let info = unsafe {
        sys::LAPACKE_zgecon(
            ROW_MAJOR,
            norm.raw(),
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f64>,
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}
/// `Complex32` general condition number. See [`dgecon`].
pub fn cgecon(norm: Norm, n: usize, a: &[Complex32], lda: usize, anorm: f32) -> Result<f32> {
    check_matrix("gecon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f32 = 0.0;
    let info = unsafe {
        sys::LAPACKE_cgecon(
            ROW_MAJOR,
            norm.raw(),
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f32>,
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}

/// Reciprocal condition number of a SPD matrix (after [`potrf`]). (`f64`)
pub fn dpocon(uplo: Uplo, n: usize, a: &[f64], lda: usize, anorm: f64) -> Result<f64> {
    check_matrix("pocon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f64 = 0.0;
    let info = unsafe {
        sys::LAPACKE_dpocon(
            ROW_MAJOR,
            uplo_char(uplo),
            n as Int,
            a.as_ptr(),
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}
/// `f32` SPD condition number. See [`dpocon`].
pub fn spocon(uplo: Uplo, n: usize, a: &[f32], lda: usize, anorm: f32) -> Result<f32> {
    check_matrix("pocon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f32 = 0.0;
    let info = unsafe {
        sys::LAPACKE_spocon(
            ROW_MAJOR,
            uplo_char(uplo),
            n as Int,
            a.as_ptr(),
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}
/// `Complex64` SPD/Hermitian condition number. See [`dpocon`].
pub fn zpocon(uplo: Uplo, n: usize, a: &[Complex64], lda: usize, anorm: f64) -> Result<f64> {
    check_matrix("pocon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f64 = 0.0;
    let info = unsafe {
        sys::LAPACKE_zpocon(
            ROW_MAJOR,
            uplo_char(uplo),
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f64>,
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}
/// `Complex32` SPD/Hermitian condition number. See [`dpocon`].
pub fn cpocon(uplo: Uplo, n: usize, a: &[Complex32], lda: usize, anorm: f32) -> Result<f32> {
    check_matrix("pocon: A", Layout::RowMajor, n, n, lda, a.len())?;
    let mut rcond: f32 = 0.0;
    let info = unsafe {
        sys::LAPACKE_cpocon(
            ROW_MAJOR,
            uplo_char(uplo),
            n as Int,
            a.as_ptr() as *const sys::__BindgenComplex<f32>,
            lda as Int,
            anorm,
            &mut rcond,
        )
    };
    map_info("lapack", info)?;
    Ok(rcond)
}

// ----- larfg: generate elementary Householder reflector -----

/// Generate an elementary Householder reflector `H = I − τ·v·vᵀ` such
/// that `H · (α, x)ᵀ = (β, 0…0)ᵀ`. On exit `*alpha = β` and `tau` is
/// returned. (`f64`)
pub fn dlarfg(n: usize, alpha: &mut f64, x: &mut [f64], incx: Int) -> Result<f64> {
    check_vec(
        "larfg: x",
        x.len(),
        if n < 2 {
            0
        } else {
            (n - 2) * (incx.unsigned_abs() as usize) + 1
        },
    )?;
    let mut tau: f64 = 0.0;
    let info = unsafe { sys::LAPACKE_dlarfg(n as Int, alpha, x.as_mut_ptr(), incx, &mut tau) };
    map_info("lapack", info)?;
    Ok(tau)
}
/// `f32` Householder generator. See [`dlarfg`].
pub fn slarfg(n: usize, alpha: &mut f32, x: &mut [f32], incx: Int) -> Result<f32> {
    check_vec(
        "larfg: x",
        x.len(),
        if n < 2 {
            0
        } else {
            (n - 2) * (incx.unsigned_abs() as usize) + 1
        },
    )?;
    let mut tau: f32 = 0.0;
    let info = unsafe { sys::LAPACKE_slarfg(n as Int, alpha, x.as_mut_ptr(), incx, &mut tau) };
    map_info("lapack", info)?;
    Ok(tau)
}
/// `Complex64` Householder generator. See [`dlarfg`].
pub fn zlarfg(
    n: usize,
    alpha: &mut Complex64,
    x: &mut [Complex64],
    incx: Int,
) -> Result<Complex64> {
    check_vec(
        "larfg: x",
        x.len(),
        if n < 2 {
            0
        } else {
            (n - 2) * (incx.unsigned_abs() as usize) + 1
        },
    )?;
    let mut tau = Complex64::ZERO;
    let info = unsafe {
        sys::LAPACKE_zlarfg(
            n as Int,
            alpha as *mut _ as *mut sys::__BindgenComplex<f64>,
            x.as_mut_ptr() as *mut sys::__BindgenComplex<f64>,
            incx,
            &mut tau as *mut _ as *mut sys::__BindgenComplex<f64>,
        )
    };
    map_info("lapack", info)?;
    Ok(tau)
}
/// `Complex32` Householder generator. See [`dlarfg`].
pub fn clarfg(
    n: usize,
    alpha: &mut Complex32,
    x: &mut [Complex32],
    incx: Int,
) -> Result<Complex32> {
    check_vec(
        "larfg: x",
        x.len(),
        if n < 2 {
            0
        } else {
            (n - 2) * (incx.unsigned_abs() as usize) + 1
        },
    )?;
    let mut tau = Complex32::ZERO;
    let info = unsafe {
        sys::LAPACKE_clarfg(
            n as Int,
            alpha as *mut _ as *mut sys::__BindgenComplex<f32>,
            x.as_mut_ptr() as *mut sys::__BindgenComplex<f32>,
            incx,
            &mut tau as *mut _ as *mut sys::__BindgenComplex<f32>,
        )
    };
    map_info("lapack", info)?;
    Ok(tau)
}

// ----- lasrt: sort an array (real only) -----

/// Sort a real vector in increasing (`b'I'`) or decreasing (`b'D'`)
/// order. `id` is the sort direction char. (`f64`)
pub fn dlasrt(id: u8, d: &mut [f64]) -> Result<()> {
    lapack_call!(
        "lapack",
        LAPACKE_dlasrt,
        id as c_char,
        d.len() as Int,
        d.as_mut_ptr()
    )
}
/// `f32` sort. See [`dlasrt`].
pub fn slasrt(id: u8, d: &mut [f32]) -> Result<()> {
    lapack_call!(
        "lapack",
        LAPACKE_slasrt,
        id as c_char,
        d.len() as Int,
        d.as_mut_ptr()
    )
}

// =========================================================================
//   Tests
// =========================================================================

// ----- symmetric tridiagonal eigenproblems and banded positive-definite solve (ROADMAP row 8) -----
/// What the symmetric-tridiagonal eigen routines (`steqr`, `stedc`) do with eigenvectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TridiagVectors {
    /// Eigenvalues only; `z` is not referenced.
    None,
    /// `z` holds an orthogonal matrix on entry (from a prior reduction) and the updated product on exit.
    Update,
    /// `z` is set to the identity, so on exit it holds the eigenvectors of the tridiagonal matrix.
    Identity,
}

impl TridiagVectors {
    fn raw(self) -> c_char {
        match self {
            TridiagVectors::None => b'N' as c_char,
            TridiagVectors::Update => b'V' as c_char,
            TridiagVectors::Identity => b'I' as c_char,
        }
    }
}

fn check_tridiag(
    what: &str,
    compz: TridiagVectors,
    n: usize,
    d: usize,
    e: usize,
    ldz: usize,
    zlen: usize,
) -> Result<()> {
    check_vec(&format!("{what}: d"), d, n)?;
    check_vec(&format!("{what}: e"), e, n.saturating_sub(1))?;
    if compz != TridiagVectors::None {
        check_matrix(&format!("{what}: Z"), Layout::RowMajor, n, n, ldz, zlen)?;
    }
    Ok(())
}

macro_rules! tridiag_real {
    ($t:ty, $sterf:ident, $steqr:ident, $stedc:ident, $sterf_f:ident, $steqr_f:ident, $stedc_f:ident) => {
        /// Eigenvalues of a symmetric tridiagonal matrix (diagonal `d`, off-diagonal `e`, length `n - 1`), ascending in `d` on exit.
        pub fn $sterf_f(n: usize, d: &mut [$t], e: &mut [$t]) -> Result<()> {
            check_tridiag("sterf", TridiagVectors::None, n, d.len(), e.len(), 1, 0)?;
            lapack_call!("lapack", $sterf, n as Int, d.as_mut_ptr(), e.as_mut_ptr())
        }
        /// Eigenvalues (and optionally vectors) of a symmetric tridiagonal matrix by implicit QL/QR; `d` ascending on exit.
        pub fn $steqr_f(
            compz: TridiagVectors,
            n: usize,
            d: &mut [$t],
            e: &mut [$t],
            z: &mut [$t],
            ldz: usize,
        ) -> Result<()> {
            check_tridiag("steqr", compz, n, d.len(), e.len(), ldz, z.len())?;
            lapack_call!(
                "lapack",
                $steqr,
                ROW_MAJOR,
                compz.raw(),
                n as Int,
                d.as_mut_ptr(),
                e.as_mut_ptr(),
                z.as_mut_ptr(),
                ldz as Int
            )
        }
        /// As `steqr`, by divide and conquer.
        pub fn $stedc_f(
            compz: TridiagVectors,
            n: usize,
            d: &mut [$t],
            e: &mut [$t],
            z: &mut [$t],
            ldz: usize,
        ) -> Result<()> {
            check_tridiag("stedc", compz, n, d.len(), e.len(), ldz, z.len())?;
            lapack_call!(
                "lapack",
                $stedc,
                ROW_MAJOR,
                compz.raw(),
                n as Int,
                d.as_mut_ptr(),
                e.as_mut_ptr(),
                z.as_mut_ptr(),
                ldz as Int
            )
        }
    };
}
tridiag_real!(
    f64,
    LAPACKE_dsterf,
    LAPACKE_dsteqr,
    LAPACKE_dstedc,
    dsterf,
    dsteqr,
    dstedc
);
tridiag_real!(
    f32,
    LAPACKE_ssterf,
    LAPACKE_ssteqr,
    LAPACKE_sstedc,
    ssterf,
    ssteqr,
    sstedc
);

macro_rules! pbsv_real {
    ($t:ty, $sys:ident, $name:ident) => {
        /// Solve `A · X = B` for symmetric positive-definite band `A` with `kd` super- or sub-diagonals (row-major; `ab` is
        /// `(kd + 1) x n` with leading dimension `ldab >= n`, `b` is `n x nrhs`).
        pub fn $name(
            uplo: Uplo,
            n: usize,
            kd: usize,
            nrhs: usize,
            ab: &mut [$t],
            ldab: usize,
            b: &mut [$t],
            ldb: usize,
        ) -> Result<()> {
            check_matrix("pbsv: AB", Layout::RowMajor, kd + 1, n, ldab, ab.len())?;
            check_matrix("pbsv: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
            lapack_call!(
                "lapack",
                $sys,
                ROW_MAJOR,
                uplo_char(uplo),
                n as Int,
                kd as Int,
                nrhs as Int,
                ab.as_mut_ptr(),
                ldab as Int,
                b.as_mut_ptr(),
                ldb as Int
            )
        }
    };
}
pbsv_real!(f64, LAPACKE_dpbsv, dpbsv);
pbsv_real!(f32, LAPACKE_spbsv, spbsv);

/// Balancing job for `gebal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceJob {
    /// No balancing (`ilo = 1`, `ihi = n`, `scale = 1`).
    None,
    /// Permute only.
    Permute,
    /// Scale only.
    Scale,
    /// Permute and scale.
    Both,
}

impl BalanceJob {
    fn raw(self) -> c_char {
        match self {
            BalanceJob::None => b'N' as c_char,
            BalanceJob::Permute => b'P' as c_char,
            BalanceJob::Scale => b'S' as c_char,
            BalanceJob::Both => b'B' as c_char,
        }
    }
}

macro_rules! balance_real {
    ($t:ty, $gebal:ident, $hseqr:ident, $lauum:ident, $gebal_f:ident, $hseqr_f:ident, $lauum_f:ident) => {
        /// Balance a general matrix before an eigen solve. Returns `(ilo, ihi)` (1-based); `scale` (length `n`) receives the
        /// permutation and scaling factors.
        pub fn $gebal_f(
            job: BalanceJob,
            n: usize,
            a: &mut [$t],
            lda: usize,
            scale: &mut [$t],
        ) -> Result<(Int, Int)> {
            check_matrix("gebal: A", Layout::RowMajor, n, n, lda, a.len())?;
            check_vec("gebal: scale", scale.len(), n)?;
            let (mut ilo, mut ihi): (Int, Int) = (0, 0);
            lapack_call!(
                "lapack",
                $gebal,
                ROW_MAJOR,
                job.raw(),
                n as Int,
                a.as_mut_ptr(),
                lda as Int,
                &mut ilo,
                &mut ihi,
                scale.as_mut_ptr()
            )?;
            Ok((ilo, ihi))
        }
        /// Eigenvalues (`schur = false`) or the Schur form (`schur = true`) of an upper Hessenberg matrix `h`; `ilo`/`ihi` are
        /// 1-based, as from `gebal`/`gehrd`. `wr`/`wi` (length `n`) receive the eigenvalues; `z` is referenced only when
        /// `compz` is not `None`.
        pub fn $hseqr_f(
            schur: bool,
            compz: TridiagVectors,
            n: usize,
            ilo: Int,
            ihi: Int,
            h: &mut [$t],
            ldh: usize,
            wr: &mut [$t],
            wi: &mut [$t],
            z: &mut [$t],
            ldz: usize,
        ) -> Result<()> {
            check_matrix("hseqr: H", Layout::RowMajor, n, n, ldh, h.len())?;
            check_vec("hseqr: wr", wr.len(), n)?;
            check_vec("hseqr: wi", wi.len(), n)?;
            if compz != TridiagVectors::None {
                check_matrix("hseqr: Z", Layout::RowMajor, n, n, ldz, z.len())?;
            }
            if n > 0 && (ilo < 1 || ihi < ilo || ihi as usize > n) {
                return Err(Error::InvalidArgument(format!(
                    "hseqr: need 1 <= ilo <= ihi <= n, got ilo={ilo} ihi={ihi} n={n}"
                )));
            }
            let job = if schur { b'S' } else { b'E' } as c_char;
            lapack_call!(
                "lapack",
                $hseqr,
                ROW_MAJOR,
                job,
                compz.raw(),
                n as Int,
                ilo,
                ihi,
                h.as_mut_ptr(),
                ldh as Int,
                wr.as_mut_ptr(),
                wi.as_mut_ptr(),
                z.as_mut_ptr(),
                ldz as Int
            )
        }
        /// Compute `U · Uᴴ` (`Lower`: `L · Lᴴ`) for the triangular factor stored in `a`, in place.
        pub fn $lauum_f(uplo: Uplo, n: usize, a: &mut [$t], lda: usize) -> Result<()> {
            check_matrix("lauum: A", Layout::RowMajor, n, n, lda, a.len())?;
            lapack_call!(
                "lapack",
                $lauum,
                ROW_MAJOR,
                uplo_char(uplo),
                n as Int,
                a.as_mut_ptr(),
                lda as Int
            )
        }
    };
}
balance_real!(
    f64,
    LAPACKE_dgebal,
    LAPACKE_dhseqr,
    LAPACKE_dlauum,
    dgebal,
    dhseqr,
    dlauum
);
balance_real!(
    f32,
    LAPACKE_sgebal,
    LAPACKE_shseqr,
    LAPACKE_slauum,
    sgebal,
    shseqr,
    slauum
);

// ----- trevc / ggsvd3 / gtsvx / getrf2 -----

/// Which eigenvectors `trevc` computes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EigenSide {
    /// Right eigenvectors only (`vl` is not referenced).
    Right,
    /// Left eigenvectors only (`vr` is not referenced).
    Left,
    /// Both.
    Both,
}

impl EigenSide {
    fn raw(self) -> c_char {
        match self {
            EigenSide::Right => b'R' as c_char,
            EigenSide::Left => b'L' as c_char,
            EigenSide::Both => b'B' as c_char,
        }
    }
}

/// `n x n` checks for the vector blocks `trevc` references.
fn check_trevc(
    side: EigenSide,
    n: usize,
    t: usize,
    ldt: usize,
    vl: usize,
    ldvl: usize,
    vr: usize,
    ldvr: usize,
) -> Result<()> {
    check_matrix("trevc: T", Layout::RowMajor, n, n, ldt, t)?;
    // LAPACKE checks both leading dimensions even for the side it does not reference.
    if ldvl < n.max(1) || ldvr < n.max(1) {
        return Err(Error::InvalidArgument(format!(
            "trevc: ldvl {ldvl} and ldvr {ldvr} must be at least {n}"
        )));
    }
    if side != EigenSide::Right {
        check_matrix("trevc: VL", Layout::RowMajor, n, n, ldvl, vl)?;
    }
    if side != EigenSide::Left {
        check_matrix("trevc: VR", Layout::RowMajor, n, n, ldvr, vr)?;
    }
    Ok(())
}

macro_rules! trevc_real {
    ($t:ty, $sys:ident, $name:ident) => {
        /// All eigenvectors of an upper quasi-triangular (real Schur form) matrix `t`, row-major. `back_transform` multiplies
        /// them by the Schur vectors already held in `vl`/`vr`. A complex pair takes two columns (real, imaginary part).
        /// Two adjacent non-zero subdiagonal entries are refused: that is not a Schur form.
        pub fn $name(
            side: EigenSide,
            back_transform: bool,
            n: usize,
            t: &[$t],
            ldt: usize,
            vl: &mut [$t],
            ldvl: usize,
            vr: &mut [$t],
            ldvr: usize,
        ) -> Result<()> {
            check_trevc(side, n, t.len(), ldt, vl.len(), ldvl, vr.len(), ldvr)?;
            for i in 2..n {
                if t[i * ldt + i - 1] != 0.0 && t[(i - 1) * ldt + i - 2] != 0.0 {
                    return Err(Error::InvalidArgument(format!(
                        "trevc: T is not quasi-triangular at row {i}"
                    )));
                }
            }
            let howmny = if back_transform { b'B' } else { b'A' } as c_char;
            let mut m: Int = 0;
            lapack_call!(
                "lapack",
                $sys,
                ROW_MAJOR,
                side.raw(),
                howmny,
                std::ptr::null_mut(),
                n as Int,
                t.as_ptr(),
                ldt as Int,
                vl.as_mut_ptr(),
                ldvl as Int,
                vr.as_mut_ptr(),
                ldvr as Int,
                n as Int,
                &mut m
            )
        }
    };
}
trevc_real!(f64, LAPACKE_dtrevc, dtrevc);
trevc_real!(f32, LAPACKE_strevc, strevc);

macro_rules! trevc_complex {
    ($t:ty, $r:ty, $sys:ident, $name:ident) => {
        /// All eigenvectors of an upper triangular (complex Schur form) matrix `t`, row-major. `back_transform` multiplies them
        /// by the Schur vectors already held in `vl`/`vr`. `t` is modified during the call and restored.
        pub fn $name(
            side: EigenSide,
            back_transform: bool,
            n: usize,
            t: &mut [$t],
            ldt: usize,
            vl: &mut [$t],
            ldvl: usize,
            vr: &mut [$t],
            ldvr: usize,
        ) -> Result<()> {
            check_trevc(side, n, t.len(), ldt, vl.len(), ldvl, vr.len(), ldvr)?;
            let howmny = if back_transform { b'B' } else { b'A' } as c_char;
            let mut m: Int = 0;
            lapack_call!(
                "lapack",
                $sys,
                ROW_MAJOR,
                side.raw(),
                howmny,
                std::ptr::null(),
                n as Int,
                t.as_mut_ptr() as *mut sys::__BindgenComplex<$r>,
                ldt as Int,
                vl.as_mut_ptr() as *mut sys::__BindgenComplex<$r>,
                ldvl as Int,
                vr.as_mut_ptr() as *mut sys::__BindgenComplex<$r>,
                ldvr as Int,
                n as Int,
                &mut m
            )
        }
    };
}
trevc_complex!(Complex64, f64, LAPACKE_ztrevc, ztrevc);
trevc_complex!(Complex32, f32, LAPACKE_ctrevc, ctrevc);

/// An optional orthogonal factor of `ggsvd3`: job character, pointer and leading dimension.
fn ggsvd_factor<T>(
    what: &str,
    job: u8,
    order: usize,
    factor: Option<(&mut [T], usize)>,
) -> Result<(c_char, *mut T, Int)> {
    match factor {
        Some((s, ld)) => {
            check_matrix(what, Layout::RowMajor, order, order, ld, s.len())?;
            Ok((job as c_char, s.as_mut_ptr(), ld as Int))
        }
        None => Ok((b'N' as c_char, std::ptr::null_mut(), order.max(1) as Int)),
    }
}

macro_rules! ggsvd3_impl {
    ($t:ty, $r:ty, $elem:ty, $sys:ident, $name:ident) => {
        /// Generalized SVD of the `m x n` matrix `a` and the `p x n` matrix `b` (row-major). `alpha`/`beta` (length `n`) receive
        /// the singular value pairs; `u` (`m x m`), `v` (`p x p`) and `q` (`n x n`) are computed when given, each with its
        /// leading dimension. Returns `(k, l)`: `k + l` is the effective numerical rank of `[A; B]`.
        pub fn $name(
            m: usize,
            n: usize,
            p: usize,
            a: &mut [$t],
            lda: usize,
            b: &mut [$t],
            ldb: usize,
            alpha: &mut [$r],
            beta: &mut [$r],
            u: Option<(&mut [$t], usize)>,
            v: Option<(&mut [$t], usize)>,
            q: Option<(&mut [$t], usize)>,
        ) -> Result<(Int, Int)> {
            check_matrix("ggsvd3: A", Layout::RowMajor, m, n, lda, a.len())?;
            check_matrix("ggsvd3: B", Layout::RowMajor, p, n, ldb, b.len())?;
            check_vec("ggsvd3: alpha", alpha.len(), n)?;
            check_vec("ggsvd3: beta", beta.len(), n)?;
            let (jobu, u, ldu) = ggsvd_factor("ggsvd3: U", b'U', m, u)?;
            let (jobv, v, ldv) = ggsvd_factor("ggsvd3: V", b'V', p, v)?;
            let (jobq, q, ldq) = ggsvd_factor("ggsvd3: Q", b'Q', n, q)?;
            let mut iwork: Vec<Int> = vec![0; n.max(1)];
            let (mut k, mut l): (Int, Int) = (0, 0);
            lapack_call!(
                "lapack",
                $sys,
                ROW_MAJOR,
                jobu,
                jobv,
                jobq,
                m as Int,
                n as Int,
                p as Int,
                &mut k,
                &mut l,
                a.as_mut_ptr() as *mut $elem,
                lda as Int,
                b.as_mut_ptr() as *mut $elem,
                ldb as Int,
                alpha.as_mut_ptr(),
                beta.as_mut_ptr(),
                u as *mut $elem,
                ldu,
                v as *mut $elem,
                ldv,
                q as *mut $elem,
                ldq,
                iwork.as_mut_ptr()
            )?;
            Ok((k, l))
        }
    };
}
ggsvd3_impl!(f64, f64, f64, LAPACKE_dggsvd3, dggsvd3);
ggsvd3_impl!(f32, f32, f32, LAPACKE_sggsvd3, sggsvd3);
ggsvd3_impl!(
    Complex64,
    f64,
    sys::__BindgenComplex<f64>,
    LAPACKE_zggsvd3,
    zggsvd3
);
ggsvd3_impl!(
    Complex32,
    f32,
    sys::__BindgenComplex<f32>,
    LAPACKE_cggsvd3,
    cggsvd3
);

/// Condition report of `gtsvx`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Conditioning<R> {
    /// Estimated reciprocal condition number.
    pub rcond: R,
    /// `rcond` is below machine precision: `x` was computed but should not be trusted.
    pub ill_conditioned: bool,
}

macro_rules! gtsvx_impl {
    ($t:ty, $r:ty, $elem:ty, $sys:ident, $name:ident) => {
        /// Expert tridiagonal solve: solves `op(A) X = B` (row-major `n x nrhs`), with a condition estimate and per-column
        /// forward (`ferr`) and backward (`berr`) error bounds. With `factored`, `dlf`/`df`/`duf`/`du2`/`ipiv` are inputs
        /// from an earlier call (and `ipiv` is validated); otherwise they are outputs.
        pub fn $name(
            factored: bool,
            trans: Trans,
            n: usize,
            nrhs: usize,
            dl: &[$t],
            d: &[$t],
            du: &[$t],
            dlf: &mut [$t],
            df: &mut [$t],
            duf: &mut [$t],
            du2: &mut [$t],
            ipiv: &mut [Int],
            b: &[$t],
            ldb: usize,
            x: &mut [$t],
            ldx: usize,
            ferr: &mut [$r],
            berr: &mut [$r],
        ) -> Result<Conditioning<$r>> {
            let off = n.saturating_sub(1);
            check_vec("gtsvx: dl", dl.len(), off)?;
            check_vec("gtsvx: d", d.len(), n)?;
            check_vec("gtsvx: du", du.len(), off)?;
            check_vec("gtsvx: dlf", dlf.len(), off)?;
            check_vec("gtsvx: df", df.len(), n)?;
            check_vec("gtsvx: duf", duf.len(), off)?;
            check_vec("gtsvx: du2", du2.len(), n.saturating_sub(2))?;
            check_vec("gtsvx: ipiv", ipiv.len(), n)?;
            check_matrix("gtsvx: B", Layout::RowMajor, n, nrhs, ldb, b.len())?;
            check_matrix("gtsvx: X", Layout::RowMajor, n, nrhs, ldx, x.len())?;
            check_vec("gtsvx: ferr", ferr.len(), nrhs)?;
            check_vec("gtsvx: berr", berr.len(), nrhs)?;
            if factored {
                // the factorization only ever interchanges row i with row i or i + 1 (1-based)
                for (i, &piv) in ipiv[..n].iter().enumerate() {
                    let row = i as Int + 1;
                    if piv != row && !(piv == row + 1 && i + 1 < n) {
                        return Err(Error::InvalidArgument(format!(
                            "gtsvx: ipiv[{i}] = {piv} is not a gttrf pivot"
                        )));
                    }
                }
            }
            let fact = if factored { b'F' } else { b'N' } as c_char;
            let mut rcond: $r = 0.0;
            // SAFETY: every array was checked against the length the routine reads or writes, and supplied pivots are in range.
            let info = unsafe {
                sys::$sys(
                    ROW_MAJOR,
                    fact,
                    trans_char(trans),
                    n as Int,
                    nrhs as Int,
                    dl.as_ptr() as *const $elem,
                    d.as_ptr() as *const $elem,
                    du.as_ptr() as *const $elem,
                    dlf.as_mut_ptr() as *mut $elem,
                    df.as_mut_ptr() as *mut $elem,
                    duf.as_mut_ptr() as *mut $elem,
                    du2.as_mut_ptr() as *mut $elem,
                    ipiv.as_mut_ptr(),
                    b.as_ptr() as *const $elem,
                    ldb as Int,
                    x.as_mut_ptr() as *mut $elem,
                    ldx as Int,
                    &mut rcond,
                    ferr.as_mut_ptr(),
                    berr.as_mut_ptr(),
                )
            };
            // info == n + 1: solved, but singular to working precision
            let ill_conditioned = info > 0 && info as usize == n + 1;
            if !ill_conditioned {
                map_info("lapack", info)?;
            }
            Ok(Conditioning {
                rcond,
                ill_conditioned,
            })
        }
    };
}
gtsvx_impl!(f64, f64, f64, LAPACKE_dgtsvx, dgtsvx);
gtsvx_impl!(f32, f32, f32, LAPACKE_sgtsvx, sgtsvx);
gtsvx_impl!(
    Complex64,
    f64,
    sys::__BindgenComplex<f64>,
    LAPACKE_zgtsvx,
    zgtsvx
);
gtsvx_impl!(
    Complex32,
    f32,
    sys::__BindgenComplex<f32>,
    LAPACKE_cgtsvx,
    cgtsvx
);

macro_rules! getrf2_impl {
    ($t:ty, $elem:ty, $sys:ident, $name:ident) => {
        /// Recursive LU factorization with partial pivoting of the row-major `m x n` matrix `a` (same result layout as `getrf`).
        pub fn $name(m: usize, n: usize, a: &mut [$t], lda: usize, ipiv: &mut [Int]) -> Result<()> {
            check_matrix("getrf2: A", Layout::RowMajor, m, n, lda, a.len())?;
            check_vec("getrf2: ipiv", ipiv.len(), m.min(n))?;
            lapack_call!(
                "lapack",
                $sys,
                ROW_MAJOR,
                m as Int,
                n as Int,
                a.as_mut_ptr() as *mut $elem,
                lda as Int,
                ipiv.as_mut_ptr()
            )
        }
    };
}
getrf2_impl!(f64, f64, LAPACKE_dgetrf2, dgetrf2);
getrf2_impl!(f32, f32, LAPACKE_sgetrf2, sgetrf2);
getrf2_impl!(
    Complex64,
    sys::__BindgenComplex<f64>,
    LAPACKE_zgetrf2,
    zgetrf2
);
getrf2_impl!(
    Complex32,
    sys::__BindgenComplex<f32>,
    LAPACKE_cgetrf2,
    cgetrf2
);

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, eps: f64) {
        assert!((a - b).abs() < eps, "|{a} - {b}| > {eps}");
    }

    #[test]
    fn gesv_2x2_f64() {
        let mut a = [2.0_f64, 1.0, 1.0, 3.0];
        let mut b = [1.0_f64, 2.0];
        let mut ipiv = [0 as Int; 2];
        gesv(2, &mut a, &mut ipiv, &mut b).unwrap();
        approx(b[0], 0.2, 1e-12);
        approx(b[1], 0.6, 1e-12);
    }

    #[test]
    fn gesv_singular_returns_error() {
        let mut a = [1.0_f64, 2.0, 2.0, 4.0];
        let mut b = [3.0_f64, 6.0];
        let mut ipiv = [0 as Int; 2];
        let err = gesv(2, &mut a, &mut ipiv, &mut b).unwrap_err();
        match err {
            Error::Status { code, .. } => assert!(code > 0),
            _ => panic!("expected Status error"),
        }
    }

    #[test]
    fn getrf_then_getrs() {
        // A = [[4,3],[6,3]], x_true = [1,1], so b = A·x_true = [7, 9]
        let mut a = [4.0_f64, 3.0, 6.0, 3.0];
        let mut ipiv = [0 as Int; 2];
        getrf(2, 2, &mut a, &mut ipiv).unwrap();
        let mut b = [7.0_f64, 9.0];
        getrs::<f64>(Trans::No, 2, &a, &ipiv, &mut b).unwrap();
        approx(b[0], 1.0, 1e-9);
        approx(b[1], 1.0, 1e-9);
    }

    #[test]
    fn getri_inverse() {
        let mut a = [2.0_f64, 0.0, 0.0, 4.0];
        let mut ipiv = [0 as Int; 2];
        getrf(2, 2, &mut a, &mut ipiv).unwrap();
        getri::<f64>(2, &mut a, &ipiv).unwrap();
        approx(a[0], 0.5, 1e-12);
        approx(a[3], 0.25, 1e-12);
    }

    #[test]
    fn posv_cholesky_solve() {
        let mut a = [4.0_f64, 1.0, 0.0, 3.0];
        let mut b = [1.0_f64, 2.0];
        posv(Uplo::Upper, 2, &mut a, &mut b).unwrap();
        let det = 4.0 * 3.0 - 1.0;
        approx(b[0], (3.0 - 2.0) / det, 1e-12);
        approx(b[1], (8.0 - 1.0) / det, 1e-12);
    }

    #[test]
    fn potrf_then_potrs() {
        let mut a = [4.0_f64, 1.0, 0.0, 3.0];
        potrf(Uplo::Upper, 2, &mut a).unwrap();
        let mut b = [1.0_f64, 2.0];
        potrs::<f64>(Uplo::Upper, 2, &a, &mut b).unwrap();
        let det = 4.0 * 3.0 - 1.0;
        approx(b[0], (3.0 - 2.0) / det, 1e-12);
    }

    #[test]
    fn sysv_solve() {
        // A symmetric = [[1,2],[2,3]] (upper triangle), b = [3, 5] → x = [1, 1]
        let mut a = [1.0_f64, 2.0, 0.0, 3.0];
        let mut b = [3.0_f64, 5.0];
        let mut ipiv = [0 as Int; 2];
        sysv(Uplo::Upper, 2, &mut a, &mut ipiv, &mut b).unwrap();
        approx(b[0], 1.0, 1e-12);
        approx(b[1], 1.0, 1e-12);
    }

    #[test]
    fn gtsv_solve() {
        let mut dl = [1.0_f64, 1.0];
        let mut d = [2.0_f64, 2.0, 2.0];
        let mut du = [1.0_f64, 1.0];
        let mut b = [3.0_f64, 4.0, 3.0];
        gtsv(3, &mut dl, &mut d, &mut du, &mut b).unwrap();
        for v in &b {
            approx(*v, 1.0, 1e-12);
        }
    }

    #[test]
    fn ptsv_solve_real() {
        let mut d = [2.0_f64, 2.0, 2.0];
        let mut e = [1.0_f64, 1.0];
        let mut b = [3.0_f64, 4.0, 3.0];
        ptsv::<f64>(3, &mut d, &mut e, &mut b).unwrap();
        for v in &b {
            approx(*v, 1.0, 1e-12);
        }
    }

    #[test]
    fn gels_overdetermined() {
        let mut a = [1.0_f64, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut b = [1.0_f64, 2.0, 3.0];
        gels::<f64>(Trans::No, 3, 2, &mut a, &mut b).unwrap();
        approx(b[0], 1.0, 1e-12);
        approx(b[1], 2.0, 1e-12);
    }

    #[test]
    fn geqrf_runs() {
        let mut a = [1.0_f64, 2.0, 3.0, 4.0];
        let mut tau = [0.0_f64; 2];
        geqrf::<f64>(2, 2, &mut a, &mut tau).unwrap();
        assert!(tau[0] >= 1.0 && tau[0] <= 2.0, "tau[0]={}", tau[0]);
    }

    #[test]
    fn gesv_complex64_identity() {
        let mut a = [
            Complex64::ONE,
            Complex64::ZERO,
            Complex64::ZERO,
            Complex64::ONE,
        ];
        let mut b = [Complex64::new(3.0, 1.0), Complex64::new(4.0, -1.0)];
        let mut ipiv = [0 as Int; 2];
        gesv(2, &mut a, &mut ipiv, &mut b).unwrap();
        assert_eq!(b[0], Complex64::new(3.0, 1.0));
        assert_eq!(b[1], Complex64::new(4.0, -1.0));
    }

    #[test]
    fn potrf_complex64_then_potrs() {
        let two = Complex64::new(2.0, 0.0);
        let three = Complex64::new(3.0, 0.0);
        let z = Complex64::ZERO;
        let mut a = [two, z, z, three];
        potrf(Uplo::Upper, 2, &mut a).unwrap();
        let mut b = [two, three];
        potrs::<Complex64>(Uplo::Upper, 2, &a, &mut b).unwrap();
        assert!((b[0].re - 1.0).abs() < 1e-12);
        assert!((b[1].re - 1.0).abs() < 1e-12);
    }

    #[test]
    fn dim_mismatch_is_error() {
        let mut a = [1.0_f64; 3];
        let mut ipiv = [0 as Int; 2];
        let mut b = [1.0_f64, 2.0];
        let err = gesv(2, &mut a, &mut ipiv, &mut b).unwrap_err();
        assert!(matches!(err, Error::InvalidArgument(_)));
    }

    // --- Eigenvalues / SVD / advanced least squares -----------------------

    #[test]
    fn syev_diagonal_eigenvalues() {
        // A = diag(3, 1, 2) symmetric; eigenvalues sorted ascending: 1, 2, 3.
        let mut a = [3.0_f64, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0];
        let mut w = [0.0_f64; 3];
        syev(Compute::ValuesOnly, Uplo::Upper, 3, &mut a, &mut w).unwrap();
        approx(w[0], 1.0, 1e-10);
        approx(w[1], 2.0, 1e-10);
        approx(w[2], 3.0, 1e-10);
    }

    #[test]
    fn heev_real_eigenvalues_for_hermitian() {
        // 2×2 Hermitian: [[2, i], [-i, 2]]. Eigenvalues = 1, 3.
        let mut a = [
            Complex64::new(2.0, 0.0),
            Complex64::new(0.0, 1.0),
            Complex64::ZERO,
            Complex64::new(2.0, 0.0),
        ];
        let mut w = [0.0_f64; 2];
        heev(Compute::ValuesOnly, Uplo::Upper, 2, &mut a, &mut w).unwrap();
        approx(w[0], 1.0, 1e-10);
        approx(w[1], 3.0, 1e-10);
    }

    #[test]
    fn gesvd_diagonal_singular_values() {
        // A = diag(2, 3) singular values are [3, 2] (descending).
        let mut a = [2.0_f64, 0.0, 0.0, 3.0];
        let mut s = [0.0_f64; 2];
        let mut u = [0.0_f64; 4];
        let mut vt = [0.0_f64; 4];
        let mut superb = [0.0_f64; 2];
        gesvd::<f64>(
            SvdJob::All,
            SvdJob::All,
            2,
            2,
            &mut a,
            &mut s,
            &mut u,
            2,
            &mut vt,
            2,
            &mut superb,
        )
        .unwrap();
        approx(s[0], 3.0, 1e-10);
        approx(s[1], 2.0, 1e-10);
    }

    #[test]
    fn gesdd_diagonal() {
        let mut a = [4.0_f64, 0.0, 0.0, 1.0];
        let mut s = [0.0_f64; 2];
        let mut u = [0.0_f64; 4];
        let mut vt = [0.0_f64; 4];
        gesdd::<f64>(SvdJob::All, 2, 2, &mut a, &mut s, &mut u, 2, &mut vt, 2).unwrap();
        approx(s[0], 4.0, 1e-10);
        approx(s[1], 1.0, 1e-10);
    }

    #[test]
    fn gelsd_full_rank() {
        // m=3, n=2 overdetermined least squares. A = [[1,0],[0,1],[0,0]],
        // b = [1, 2, 3] → solution [1, 2], singular values [1, 1], rank 2.
        let mut a = [1.0_f64, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut b = [1.0_f64, 2.0, 3.0];
        let mut s = [0.0_f64; 2];
        let rank = gelsd::<f64>(3, 2, &mut a, &mut b, &mut s, -1.0).unwrap();
        assert_eq!(rank, 2);
        approx(b[0], 1.0, 1e-10);
        approx(b[1], 2.0, 1e-10);
    }

    #[test]
    fn gelsy_full_rank() {
        let mut a = [1.0_f64, 0.0, 0.0, 1.0, 0.0, 0.0];
        let mut b = [1.0_f64, 2.0, 3.0];
        let mut jpvt = [0 as Int; 2];
        let rank = gelsy::<f64>(3, 2, &mut a, &mut b, &mut jpvt, -1.0).unwrap();
        assert_eq!(rank, 2);
        approx(b[0], 1.0, 1e-10);
        approx(b[1], 2.0, 1e-10);
    }

    #[test]
    fn tridiag_eigenvalues_and_vectors() {
        let r2 = 2.0_f64.sqrt();
        let want = [2.0 - r2, 2.0, 2.0 + r2];
        let mut d = [2.0_f64, 2.0, 2.0];
        let mut e = [1.0_f64, 1.0];
        dsterf(3, &mut d, &mut e).unwrap();
        for i in 0..3 {
            approx(d[i], want[i], 1e-12);
        }
        for f in [dsteqr, dstedc] {
            let mut d = [2.0_f64, 2.0, 2.0];
            let mut e = [1.0_f64, 1.0];
            let mut z = [0.0_f64; 9];
            f(TridiagVectors::Identity, 3, &mut d, &mut e, &mut z, 3).unwrap();
            for i in 0..3 {
                approx(d[i], want[i], 1e-12);
            }
            // each column of z is a unit vector
            for c in 0..3 {
                let n2: f64 = (0..3).map(|r| z[r * 3 + c] * z[r * 3 + c]).sum();
                approx(n2, 1.0, 1e-12);
            }
        }
        let mut d = [2.0_f32, 2.0, 2.0];
        let mut e = [1.0_f32, 1.0];
        ssterf(3, &mut d, &mut e).unwrap();
        approx(d[1] as f64, 2.0, 1e-5);
        // short buffers are refused, not read past
        assert!(dsterf(3, &mut [2.0; 2], &mut [1.0; 2]).is_err());
        assert!(dsterf(3, &mut [2.0; 3], &mut [1.0; 1]).is_err());
    }

    #[test]
    fn pbsv_tridiagonal_spd() {
        let mut ab = [0.0_f64, 1.0, 1.0, 2.0, 2.0, 2.0];
        let mut b = [3.0_f64, 4.0, 3.0];
        dpbsv(Uplo::Upper, 3, 1, 1, &mut ab, 3, &mut b, 1).unwrap();
        for v in &b {
            approx(*v, 1.0, 1e-12);
        }
        let mut ab = [0.0_f32, 1.0, 1.0, 2.0, 2.0, 2.0];
        let mut b = [3.0_f32, 4.0, 3.0];
        spbsv(Uplo::Upper, 3, 1, 1, &mut ab, 3, &mut b, 1).unwrap();
        approx(b[1] as f64, 1.0, 1e-5);
        assert!(dpbsv(Uplo::Upper, 3, 1, 1, &mut [0.0; 5], 3, &mut [0.0; 3], 1).is_err());
    }

    #[test]
    fn hessenberg_eigenvalues_lauum_gebal() {
        // upper triangular H: eigenvalues are the diagonal
        let mut h = [1.0_f64, 2.0, 3.0, 0.0, 4.0, 5.0, 0.0, 0.0, 6.0];
        let (mut wr, mut wi, mut z) = ([0.0; 3], [0.0; 3], [0.0; 9]);
        dhseqr(
            false,
            TridiagVectors::None,
            3,
            1,
            3,
            &mut h,
            3,
            &mut wr,
            &mut wi,
            &mut z,
            3,
        )
        .unwrap();
        for (w, v) in wr.iter().zip([1.0, 4.0, 6.0]) {
            approx(*w, v, 1e-12);
        }
        assert!(dhseqr(
            false,
            TridiagVectors::None,
            3,
            0,
            3,
            &mut h,
            3,
            &mut wr,
            &mut wi,
            &mut z,
            3
        )
        .is_err());
        assert!(dhseqr(
            false,
            TridiagVectors::None,
            3,
            1,
            3,
            &mut h,
            3,
            &mut [0.0; 2],
            &mut wi,
            &mut z,
            3
        )
        .is_err());
        // U = [[1,2],[0,3]]: U*U^T = [[5,6],[6,9]] (upper triangle stored)
        let mut u = [1.0_f64, 2.0, 0.0, 3.0];
        dlauum(Uplo::Upper, 2, &mut u, 2).unwrap();
        approx(u[0], 5.0, 1e-12);
        approx(u[1], 6.0, 1e-12);
        approx(u[3], 9.0, 1e-12);
        // balancing a diagonal matrix leaves it alone
        let mut a = [1.0_f32, 0.0, 0.0, 2.0];
        let mut sc = [0.0_f32; 2];
        let (ilo, ihi) = sgebal(BalanceJob::Both, 2, &mut a, 2, &mut sc).unwrap();
        assert!(1 <= ilo && ilo <= ihi.max(1) && ihi <= 2);
        approx(a[0] as f64, 1.0, 1e-6);
        approx(a[3] as f64, 2.0, 1e-6);
        assert!(sgebal(BalanceJob::Both, 2, &mut a, 2, &mut [0.0; 1]).is_err());
    }
}
