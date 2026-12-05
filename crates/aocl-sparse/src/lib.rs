//! Safe wrappers for AOCL-Sparse.

#![allow(
    clippy::too_many_arguments,
    reason = "wrappers mirror the C API's argument lists"
)]
#![warn(missing_debug_implementations)]
#![cfg_attr(docsrs, feature(doc_cfg))]
// The Scalar / ComplexScalar traits in this crate are sealed (require
// `aocl_types::sealed::Sealed`), so they cannot be implemented from
// outside this crate. The raw-pointer arguments on a few trait methods
// are FFI plumbing called only by the safe wrappers in this same
// crate; clippy's lint targets the case where a downstream
// implementer might deref a hostile pointer, which can't happen here.
#![allow(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "sealed traits; the raw-pointer arguments are FFI plumbing called only by this crate's wrappers"
)]
// Some `(IndexBase, Vec, Vec, Vec)` return tuples are intentional —
// they mirror what the C API hands back. Aliasing them would obscure
// rather than clarify the underlying data layout.
#![allow(
    clippy::type_complexity,
    reason = "return tuples intentionally mirror what the C API hands back"
)]

use std::ffi::CString;
use std::marker::PhantomData;

pub use aocl_error::{Error, Result};
use aocl_sparse_sys as sys;
use aocl_types::sealed::Sealed;
pub use aocl_types::{Complex32, Complex64, Trans};

pub mod complex;

fn trans_raw(t: Trans) -> sys::aoclsparse_operation {
    match t {
        Trans::No => sys::aoclsparse_operation__aoclsparse_operation_none,
        Trans::T => sys::aoclsparse_operation__aoclsparse_operation_transpose,
        Trans::C => sys::aoclsparse_operation__aoclsparse_operation_conjugate_transpose,
    }
}

fn check_status(component: &'static str, status: sys::aoclsparse_status) -> Result<()> {
    if status == sys::aoclsparse_status__aoclsparse_status_success {
        return Ok(());
    }
    let message = match status {
        s if s == sys::aoclsparse_status__aoclsparse_status_not_implemented => "not implemented",
        s if s == sys::aoclsparse_status__aoclsparse_status_invalid_pointer => "invalid pointer",
        s if s == sys::aoclsparse_status__aoclsparse_status_invalid_size => "invalid size",
        s if s == sys::aoclsparse_status__aoclsparse_status_internal_error => "internal error",
        s if s == sys::aoclsparse_status__aoclsparse_status_invalid_value => "invalid value",
        s if s == sys::aoclsparse_status__aoclsparse_status_invalid_index_value => {
            "invalid index value"
        }
        s if s == sys::aoclsparse_status__aoclsparse_status_maxit => "max iterations reached",
        s if s == sys::aoclsparse_status__aoclsparse_status_user_stop => "user stop",
        s if s == sys::aoclsparse_status__aoclsparse_status_wrong_type => "wrong type",
        s if s == sys::aoclsparse_status__aoclsparse_status_memory_error => "memory error",
        _ => "unknown sparse status",
    }
    .to_string();
    Err(Error::Status {
        component,
        code: status as i64,
        message,
    })
}

/// RAII wrapper for `aoclsparse_mat_descr`.
pub struct MatDescr {
    raw: sys::aoclsparse_mat_descr,
}

impl MatDescr {
    /// Create a fresh descriptor with library defaults.
    pub fn new() -> Result<Self> {
        let mut raw: sys::aoclsparse_mat_descr = std::ptr::null_mut();
        let status = unsafe { sys::aoclsparse_create_mat_descr(&mut raw) };
        check_status("sparse", status)?;
        if raw.is_null() {
            return Err(Error::AllocationFailed("sparse"));
        }
        Ok(MatDescr { raw })
    }

    /// Borrow the underlying handle for raw FFI calls.
    ///
    /// # Safety
    /// The returned pointer is valid only for the lifetime of `self`.
    /// Do not call `aoclsparse_destroy_mat_descr` on it.
    pub fn as_raw(&self) -> sys::aoclsparse_mat_descr {
        self.raw
    }

    /// Set the matrix-type hint (general / symmetric / hermitian /
    /// triangular). Affects which fast paths the library can take.
    pub fn set_type(&mut self, ty: MatType) -> Result<()> {
        let status = unsafe { sys::aoclsparse_set_mat_type(self.raw, ty.raw()) };
        check_status("sparse", status)
    }

    /// Set the index base (zero- or one-based) for column / row arrays.
    pub fn set_index_base(&mut self, base: IndexBase) -> Result<()> {
        let status = unsafe { sys::aoclsparse_set_mat_index_base(self.raw, base.raw()) };
        check_status("sparse", status)
    }

    /// For triangular / symmetric matrices, declare which triangle is
    /// stored (upper or lower).
    pub fn set_fill_mode(&mut self, fill: FillMode) -> Result<()> {
        let status = unsafe { sys::aoclsparse_set_mat_fill_mode(self.raw, fill.raw()) };
        check_status("sparse", status)
    }

    /// For triangular matrices, declare whether the diagonal is unit
    /// (implicit) or non-unit (explicitly stored).
    pub fn set_diag_type(&mut self, diag: DiagType) -> Result<()> {
        let status = unsafe { sys::aoclsparse_set_mat_diag_type(self.raw, diag.raw()) };
        check_status("sparse", status)
    }

    /// Read back the matrix-type hint.
    pub fn ty(&self) -> MatType {
        let raw = unsafe { sys::aoclsparse_get_mat_type(self.raw) };
        MatType::from_raw(raw).unwrap_or(MatType::General)
    }

    /// Read back the index base.
    pub fn index_base(&self) -> IndexBase {
        let raw = unsafe { sys::aoclsparse_get_mat_index_base(self.raw) };
        if raw == sys::aoclsparse_index_base__aoclsparse_index_base_one {
            IndexBase::One
        } else {
            IndexBase::Zero
        }
    }

    /// Read back the fill mode.
    pub fn fill_mode(&self) -> FillMode {
        let raw = unsafe { sys::aoclsparse_get_mat_fill_mode(self.raw) };
        FillMode::from_raw(raw).unwrap_or(FillMode::Lower)
    }

    /// Read back the diagonal-type hint.
    pub fn diag_type(&self) -> DiagType {
        let raw = unsafe { sys::aoclsparse_get_mat_diag_type(self.raw) };
        DiagType::from_raw(raw).unwrap_or(DiagType::NonUnit)
    }
}

/// Storage type of a sparse matrix's nonzero pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MatType {
    General,
    Symmetric,
    Hermitian,
    Triangular,
}

impl MatType {
    fn raw(self) -> sys::aoclsparse_matrix_type {
        match self {
            MatType::General => sys::aoclsparse_matrix_type__aoclsparse_matrix_type_general,
            MatType::Symmetric => sys::aoclsparse_matrix_type__aoclsparse_matrix_type_symmetric,
            MatType::Hermitian => sys::aoclsparse_matrix_type__aoclsparse_matrix_type_hermitian,
            MatType::Triangular => sys::aoclsparse_matrix_type__aoclsparse_matrix_type_triangular,
        }
    }

    fn from_raw(raw: sys::aoclsparse_matrix_type) -> Option<Self> {
        Some(match raw {
            r if r == sys::aoclsparse_matrix_type__aoclsparse_matrix_type_general => {
                MatType::General
            }
            r if r == sys::aoclsparse_matrix_type__aoclsparse_matrix_type_symmetric => {
                MatType::Symmetric
            }
            r if r == sys::aoclsparse_matrix_type__aoclsparse_matrix_type_hermitian => {
                MatType::Hermitian
            }
            r if r == sys::aoclsparse_matrix_type__aoclsparse_matrix_type_triangular => {
                MatType::Triangular
            }
            _ => return None,
        })
    }
}

/// Which triangle of a symmetric / triangular matrix is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FillMode {
    Lower,
    Upper,
}

impl FillMode {
    fn raw(self) -> sys::aoclsparse_fill_mode {
        match self {
            FillMode::Lower => sys::aoclsparse_fill_mode__aoclsparse_fill_mode_lower,
            FillMode::Upper => sys::aoclsparse_fill_mode__aoclsparse_fill_mode_upper,
        }
    }
    fn from_raw(raw: sys::aoclsparse_fill_mode) -> Option<Self> {
        Some(match raw {
            r if r == sys::aoclsparse_fill_mode__aoclsparse_fill_mode_lower => FillMode::Lower,
            r if r == sys::aoclsparse_fill_mode__aoclsparse_fill_mode_upper => FillMode::Upper,
            _ => return None,
        })
    }
}

/// Whether the diagonal of a triangular matrix is implicitly unit
/// (`Unit`) or explicitly stored (`NonUnit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagType {
    Unit,
    NonUnit,
}

impl DiagType {
    fn raw(self) -> sys::aoclsparse_diag_type {
        match self {
            DiagType::Unit => sys::aoclsparse_diag_type__aoclsparse_diag_type_unit,
            DiagType::NonUnit => sys::aoclsparse_diag_type__aoclsparse_diag_type_non_unit,
        }
    }
    fn from_raw(raw: sys::aoclsparse_diag_type) -> Option<Self> {
        Some(match raw {
            r if r == sys::aoclsparse_diag_type__aoclsparse_diag_type_unit => DiagType::Unit,
            r if r == sys::aoclsparse_diag_type__aoclsparse_diag_type_non_unit => DiagType::NonUnit,
            _ => return None,
        })
    }
}

/// Make a deep copy of a `MatDescr` with the same options.
pub fn copy_mat_descr(src: &MatDescr) -> Result<MatDescr> {
    let dest = MatDescr::new()?;
    let status = unsafe { sys::aoclsparse_copy_mat_descr(dest.raw, src.raw) };
    check_status("sparse", status)?;
    Ok(dest)
}

/// Run AOCL-Sparse's analysis / optimization step on a matrix handle.
/// Use this after declaring hints (e.g. `set_mv_hint`) to let the
/// library choose specialised kernels for repeated operations.
pub fn optimize<T: Scalar>(mat: &mut SparseMatrix<T>) -> Result<()> {
    let status = unsafe { sys::aoclsparse_optimize(mat.as_raw()) };
    check_status("sparse", status)
}

/// AOCL-Sparse library version string (e.g. `"AOCL-Sparse 5.1.0"`).
pub fn version() -> &'static str {
    unsafe {
        let p = sys::aoclsparse_get_version();
        if p.is_null() {
            return "";
        }
        std::ffi::CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

impl Drop for MatDescr {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                let _ = sys::aoclsparse_destroy_mat_descr(self.raw);
            }
            self.raw = std::ptr::null_mut();
        }
    }
}

impl std::fmt::Debug for MatDescr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatDescr").finish_non_exhaustive()
    }
}

/// Scalar element type usable with the wrapped sparse routines.
pub trait Scalar: Copy + Sized + Sealed {
    /// `y := α · op(A) · x + β · y` where `A` is in CSR format.
    fn csrmv(
        op: Trans,
        alpha: Self,
        m: usize,
        n: usize,
        csr_val: &[Self],
        csr_col_ind: &[sys::aoclsparse_int],
        csr_row_ptr: &[sys::aoclsparse_int],
        descr: &MatDescr,
        x: &[Self],
        beta: Self,
        y: &mut [Self],
    ) -> Result<()>;

    /// Sparse `y[indx] := α·x + y[indx]`.
    fn axpyi(alpha: Self, x: &[Self], indx: &[sys::aoclsparse_int], y: &mut [Self]) -> Result<()>;

    /// Sparse gather: `x[i] := y[indx[i]]`.
    fn gthr(y: &[Self], indx: &[sys::aoclsparse_int], x: &mut [Self]) -> Result<()>;

    /// Sparse scatter: `y[indx[i]] := x[i]`.
    fn sctr(x: &[Self], indx: &[sys::aoclsparse_int], y: &mut [Self]) -> Result<()>;

    /// Solve `op(A) · y = α · x` where `A` is sparse triangular (CSR).
    fn csrsv(
        op: Trans,
        alpha: Self,
        m: usize,
        csr_val: &[Self],
        csr_col_ind: &[sys::aoclsparse_int],
        csr_row_ptr: &[sys::aoclsparse_int],
        descr: &MatDescr,
        x: &[Self],
        y: &mut [Self],
    ) -> Result<()>;

    /// Convert a CSR matrix to a dense `m × n` matrix.
    fn csr_to_dense(
        m: usize,
        n: usize,
        descr: &MatDescr,
        csr_val: &[Self],
        csr_row_ptr: &[sys::aoclsparse_int],
        csr_col_ind: &[sys::aoclsparse_int],
        a: &mut [Self],
        ld: usize,
        order: Order,
    ) -> Result<()>;

    /// Convert CSR → CSC.
    fn csr_to_csc(
        m: usize,
        n: usize,
        descr: &MatDescr,
        base_csc: IndexBase,
        csr_row_ptr: &[sys::aoclsparse_int],
        csr_col_ind: &[sys::aoclsparse_int],
        csr_val: &[Self],
        csc_row_ind: &mut [sys::aoclsparse_int],
        csc_col_ptr: &mut [sys::aoclsparse_int],
        csc_val: &mut [Self],
    ) -> Result<()>;

    /// `y := α · op(A) · x + β · y` where `A` is in ELLPACK format.
    /// Library only supports `op = aoclsparse_operation_none`.
    fn ellmv(
        op: Trans,
        alpha: Self,
        m: usize,
        n: usize,
        ell_val: &[Self],
        ell_col_ind: &[sys::aoclsparse_int],
        ell_width: usize,
        descr: &MatDescr,
        x: &[Self],
        beta: Self,
        y: &mut [Self],
    ) -> Result<()>;

    /// `y := α · op(A) · x + β · y` where `A` is in BSR format.
    /// `mb`/`nb` are block-row / block-column counts and `bsr_dim` is the
    /// block edge length. Library only supports `op = aoclsparse_operation_none`.
    fn bsrmv(
        op: Trans,
        alpha: Self,
        mb: usize,
        nb: usize,
        bsr_dim: usize,
        bsr_val: &[Self],
        bsr_col_ind: &[sys::aoclsparse_int],
        bsr_row_ptr: &[sys::aoclsparse_int],
        descr: &MatDescr,
        x: &[Self],
        beta: Self,
        y: &mut [Self],
    ) -> Result<()>;

    /// Wrap raw CSR pointers in a fresh `aoclsparse_matrix` handle. The
    /// library does not copy the underlying arrays — keep them alive for as
    /// long as the returned handle is in use.
    fn create_csr(
        base: IndexBase,
        m: usize,
        n: usize,
        nnz: usize,
        row_ptr: *mut sys::aoclsparse_int,
        col_idx: *mut sys::aoclsparse_int,
        val: *mut Self,
    ) -> Result<sys::aoclsparse_matrix>;

    /// Read out a library-owned CSR matrix's metadata and array pointers.
    /// Pointers reference internal storage; do not modify or free them.
    fn export_csr(
        mat: sys::aoclsparse_matrix,
    ) -> Result<(
        IndexBase,
        usize,
        usize,
        usize,
        *mut sys::aoclsparse_int,
        *mut sys::aoclsparse_int,
        *mut Self,
    )>;

    /// ILU(0) smoother: applies one ILU step in place to `x`.
    fn ilu_smoother(
        op: Trans,
        a: sys::aoclsparse_matrix,
        descr: &MatDescr,
        x: &mut [Self],
        b: &[Self],
    ) -> Result<()>;

    /// Initialise an iterative-solver handle for this scalar type.
    fn itsol_init(handle: &mut sys::aoclsparse_itsol_handle) -> Result<()>;

    /// Run the iterative solver's forward (direct) interface.
    fn itsol_solve(
        handle: sys::aoclsparse_itsol_handle,
        n: usize,
        mat: sys::aoclsparse_matrix,
        descr: &MatDescr,
        b: &[Self],
        x: &mut [Self],
        rinfo: &mut [Self; 100],
    ) -> Result<()>;

    /// Sparse-sparse matrix product producing a new CSR matrix. The output
    /// pointer is written through `*out`.
    ///
    /// # Safety
    /// Caller is responsible for the validity of all `aoclsparse_*` handle
    /// arguments and for adopting `*out` (e.g. via
    /// [`SparseMatrix::from_library_owned`]) on success.
    unsafe fn csr2m_ffi(
        op_a: sys::aoclsparse_operation,
        descr_a: sys::aoclsparse_mat_descr,
        a: sys::aoclsparse_matrix,
        op_b: sys::aoclsparse_operation,
        descr_b: sys::aoclsparse_mat_descr,
        b: sys::aoclsparse_matrix,
        request: sys::aoclsparse_request,
        out: *mut sys::aoclsparse_matrix,
    ) -> sys::aoclsparse_status;

    /// `C := α · op(A) · B + β · C` where `A` is sparse (CSR via the
    /// matrix handle) and `B`, `C` are dense.
    fn csrmm(
        op: Trans,
        alpha: Self,
        a: sys::aoclsparse_matrix,
        descr: &MatDescr,
        order: Order,
        b: &[Self],
        n: usize,
        ldb: usize,
        beta: Self,
        c: &mut [Self],
        ldc: usize,
    ) -> Result<()>;

    /// `C := op(A) · B` where both `A` and `B` are sparse and `C` is
    /// dense.
    fn spmmd(
        op: Trans,
        a: sys::aoclsparse_matrix,
        b: sys::aoclsparse_matrix,
        layout: Order,
        c: &mut [Self],
        ldc: usize,
    ) -> Result<()>;

    /// `C := α · op_A(A) · op_B(B) + β · C` where both `A` and `B` are
    /// sparse and `C` is dense.
    fn sp2md(
        op_a: Trans,
        descr_a: &MatDescr,
        a: sys::aoclsparse_matrix,
        op_b: Trans,
        descr_b: &MatDescr,
        b: sys::aoclsparse_matrix,
        alpha: Self,
        beta: Self,
        c: &mut [Self],
        layout: Order,
        ldc: usize,
    ) -> Result<()>;

    /// Sparse-sparse `C := α · op(A) + B` returning a fresh CSR handle.
    ///
    /// # Safety
    /// Caller must adopt the resulting `*out` (e.g. via
    /// [`SparseMatrix::from_library_owned`]).
    unsafe fn add_ffi(
        op: sys::aoclsparse_operation,
        a: sys::aoclsparse_matrix,
        alpha: Self,
        b: sys::aoclsparse_matrix,
        out: *mut sys::aoclsparse_matrix,
    ) -> sys::aoclsparse_status;

    /// One step of the (S)SOR / forward / backward Gauss-Seidel
    /// relaxation: `x_new := (1 − ω) x + ω · A⁻¹ (α · b)`.
    fn sorv(
        sor_type: SorType,
        descr: &MatDescr,
        a: sys::aoclsparse_matrix,
        omega: Self,
        alpha: Self,
        x: &mut [Self],
        b: &[Self],
    ) -> Result<()>;
}

/// Sweep direction for [`sorv`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SorType {
    /// Forward Gauss-Seidel sweep.
    Forward,
    /// Backward Gauss-Seidel sweep.
    Backward,
    /// Symmetric (forward + backward) sweep.
    Symmetric,
}

impl SorType {
    pub(crate) fn raw(self) -> sys::aoclsparse_sor_type {
        match self {
            SorType::Forward => sys::aoclsparse_sor_type__aoclsparse_sor_forward,
            SorType::Backward => sys::aoclsparse_sor_type__aoclsparse_sor_backward,
            SorType::Symmetric => sys::aoclsparse_sor_type__aoclsparse_sor_symmetric,
        }
    }
}

macro_rules! impl_scalar {
    (
        $t:ty,
        csrmv = $csrmv:ident,
        axpyi = $axpyi:ident,
        gthr = $gthr:ident,
        sctr = $sctr:ident,
        csrsv = $csrsv:ident,
        csr2dense = $csr2dense:ident,
        csr2csc = $csr2csc:ident,
        ellmv = $ellmv:ident,
        bsrmv = $bsrmv:ident,
        create_csr = $create_csr:ident,
        export_csr = $export_csr:ident,
        ilu_smoother = $ilu_smoother:ident,
        itsol_init = $itsol_init:ident,
        itsol_solve = $itsol_solve:ident,
        csr2m = $csr2m:ident,
        csrmm = $csrmm:ident,
        spmmd = $spmmd:ident,
        sp2md = $sp2md:ident,
        add = $add:ident,
        sorv = $sorv:ident
    ) => {
        impl Scalar for $t {
            fn csrmv(
                op: Trans,
                alpha: Self,
                m: usize,
                n: usize,
                csr_val: &[Self],
                csr_col_ind: &[sys::aoclsparse_int],
                csr_row_ptr: &[sys::aoclsparse_int],
                descr: &MatDescr,
                x: &[Self],
                beta: Self,
                y: &mut [Self],
            ) -> Result<()> {
                if csr_row_ptr.len() != m + 1 {
                    return Err(Error::InvalidArgument(format!(
                        "csrmv: csr_row_ptr length {} != m+1 = {}",
                        csr_row_ptr.len(),
                        m + 1
                    )));
                }
                let nnz = csr_val.len();
                if csr_col_ind.len() != nnz {
                    return Err(Error::InvalidArgument(format!(
                        "csrmv: csr_col_ind length {} != csr_val length {}",
                        csr_col_ind.len(),
                        nnz
                    )));
                }
                let (x_len, y_len) = match op {
                    Trans::No => (n, m),
                    Trans::T | Trans::C => (m, n),
                };
                if x.len() < x_len {
                    return Err(Error::InvalidArgument(format!(
                        "csrmv: x length {} < expected {x_len}",
                        x.len()
                    )));
                }
                if y.len() < y_len {
                    return Err(Error::InvalidArgument(format!(
                        "csrmv: y length {} < expected {y_len}",
                        y.len()
                    )));
                }

                let status = unsafe {
                    sys::$csrmv(
                        trans_raw(op),
                        &alpha,
                        m as sys::aoclsparse_int,
                        n as sys::aoclsparse_int,
                        nnz as sys::aoclsparse_int,
                        csr_val.as_ptr(),
                        csr_col_ind.as_ptr(),
                        csr_row_ptr.as_ptr(),
                        descr.as_raw(),
                        x.as_ptr(),
                        &beta,
                        y.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn axpyi(
                alpha: Self,
                x: &[Self],
                indx: &[sys::aoclsparse_int],
                y: &mut [Self],
            ) -> Result<()> {
                let status = unsafe {
                    sys::$axpyi(
                        x.len() as sys::aoclsparse_int,
                        alpha,
                        x.as_ptr(),
                        indx.as_ptr(),
                        y.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn gthr(y: &[Self], indx: &[sys::aoclsparse_int], x: &mut [Self]) -> Result<()> {
                let status = unsafe {
                    sys::$gthr(
                        x.len() as sys::aoclsparse_int,
                        y.as_ptr(),
                        x.as_mut_ptr(),
                        indx.as_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn sctr(x: &[Self], indx: &[sys::aoclsparse_int], y: &mut [Self]) -> Result<()> {
                let status = unsafe {
                    sys::$sctr(
                        x.len() as sys::aoclsparse_int,
                        x.as_ptr(),
                        indx.as_ptr(),
                        y.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn csrsv(
                op: Trans,
                alpha: Self,
                m: usize,
                csr_val: &[Self],
                csr_col_ind: &[sys::aoclsparse_int],
                csr_row_ptr: &[sys::aoclsparse_int],
                descr: &MatDescr,
                x: &[Self],
                y: &mut [Self],
            ) -> Result<()> {
                if csr_row_ptr.len() != m + 1 {
                    return Err(Error::InvalidArgument(format!(
                        "csrsv: csr_row_ptr length {} != m+1 = {}",
                        csr_row_ptr.len(),
                        m + 1
                    )));
                }
                if x.len() < m || y.len() < m {
                    return Err(Error::InvalidArgument(format!(
                        "csrsv: x.len()={}, y.len()={}, m={m}",
                        x.len(),
                        y.len()
                    )));
                }
                let status = unsafe {
                    sys::$csrsv(
                        trans_raw(op),
                        &alpha,
                        m as sys::aoclsparse_int,
                        csr_val.as_ptr(),
                        csr_col_ind.as_ptr(),
                        csr_row_ptr.as_ptr(),
                        descr.as_raw(),
                        x.as_ptr(),
                        y.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn csr_to_dense(
                m: usize,
                n: usize,
                descr: &MatDescr,
                csr_val: &[Self],
                csr_row_ptr: &[sys::aoclsparse_int],
                csr_col_ind: &[sys::aoclsparse_int],
                a: &mut [Self],
                ld: usize,
                order: Order,
            ) -> Result<()> {
                let status = unsafe {
                    sys::$csr2dense(
                        m as sys::aoclsparse_int,
                        n as sys::aoclsparse_int,
                        descr.as_raw(),
                        csr_val.as_ptr(),
                        csr_row_ptr.as_ptr(),
                        csr_col_ind.as_ptr(),
                        a.as_mut_ptr(),
                        ld as sys::aoclsparse_int,
                        order.raw(),
                    )
                };
                check_status("sparse", status)
            }

            fn csr_to_csc(
                m: usize,
                n: usize,
                descr: &MatDescr,
                base_csc: IndexBase,
                csr_row_ptr: &[sys::aoclsparse_int],
                csr_col_ind: &[sys::aoclsparse_int],
                csr_val: &[Self],
                csc_row_ind: &mut [sys::aoclsparse_int],
                csc_col_ptr: &mut [sys::aoclsparse_int],
                csc_val: &mut [Self],
            ) -> Result<()> {
                let nnz = csr_val.len();
                let status = unsafe {
                    sys::$csr2csc(
                        m as sys::aoclsparse_int,
                        n as sys::aoclsparse_int,
                        nnz as sys::aoclsparse_int,
                        descr.as_raw(),
                        base_csc.raw(),
                        csr_row_ptr.as_ptr(),
                        csr_col_ind.as_ptr(),
                        csr_val.as_ptr(),
                        csc_row_ind.as_mut_ptr(),
                        csc_col_ptr.as_mut_ptr(),
                        csc_val.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn ellmv(
                op: Trans,
                alpha: Self,
                m: usize,
                n: usize,
                ell_val: &[Self],
                ell_col_ind: &[sys::aoclsparse_int],
                ell_width: usize,
                descr: &MatDescr,
                x: &[Self],
                beta: Self,
                y: &mut [Self],
            ) -> Result<()> {
                let nnz = ell_val.len();
                if ell_col_ind.len() != nnz {
                    return Err(Error::InvalidArgument(format!(
                        "ellmv: ell_col_ind length {} != ell_val length {nnz}",
                        ell_col_ind.len()
                    )));
                }
                let needed = m.checked_mul(ell_width).ok_or_else(|| {
                    Error::InvalidArgument("ellmv: m * ell_width overflows".into())
                })?;
                if nnz < needed {
                    return Err(Error::InvalidArgument(format!(
                        "ellmv: ell_val length {nnz} < m*ell_width = {needed}"
                    )));
                }
                let (x_len, y_len) = match op {
                    Trans::No => (n, m),
                    Trans::T | Trans::C => (m, n),
                };
                if x.len() < x_len || y.len() < y_len {
                    return Err(Error::InvalidArgument(format!(
                        "ellmv: x.len()={}, y.len()={}, expected ({x_len}, {y_len})",
                        x.len(),
                        y.len()
                    )));
                }
                let status = unsafe {
                    sys::$ellmv(
                        trans_raw(op),
                        &alpha,
                        m as sys::aoclsparse_int,
                        n as sys::aoclsparse_int,
                        nnz as sys::aoclsparse_int,
                        ell_val.as_ptr(),
                        ell_col_ind.as_ptr(),
                        ell_width as sys::aoclsparse_int,
                        descr.as_raw(),
                        x.as_ptr(),
                        &beta,
                        y.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn bsrmv(
                op: Trans,
                alpha: Self,
                mb: usize,
                nb: usize,
                bsr_dim: usize,
                bsr_val: &[Self],
                bsr_col_ind: &[sys::aoclsparse_int],
                bsr_row_ptr: &[sys::aoclsparse_int],
                descr: &MatDescr,
                x: &[Self],
                beta: Self,
                y: &mut [Self],
            ) -> Result<()> {
                if bsr_row_ptr.len() != mb + 1 {
                    return Err(Error::InvalidArgument(format!(
                        "bsrmv: bsr_row_ptr length {} != mb+1 = {}",
                        bsr_row_ptr.len(),
                        mb + 1
                    )));
                }
                let block_area = bsr_dim.checked_mul(bsr_dim).ok_or_else(|| {
                    Error::InvalidArgument("bsrmv: bsr_dim*bsr_dim overflows".into())
                })?;
                let nnzb = bsr_col_ind.len();
                if bsr_val.len() < nnzb * block_area {
                    return Err(Error::InvalidArgument(format!(
                        "bsrmv: bsr_val length {} < nnzb*bsr_dim^2 = {}",
                        bsr_val.len(),
                        nnzb * block_area
                    )));
                }
                let (x_len, y_len) = match op {
                    Trans::No => (nb * bsr_dim, mb * bsr_dim),
                    Trans::T | Trans::C => (mb * bsr_dim, nb * bsr_dim),
                };
                if x.len() < x_len || y.len() < y_len {
                    return Err(Error::InvalidArgument(format!(
                        "bsrmv: x.len()={}, y.len()={}, expected ({x_len}, {y_len})",
                        x.len(),
                        y.len()
                    )));
                }
                let status = unsafe {
                    sys::$bsrmv(
                        trans_raw(op),
                        &alpha,
                        mb as sys::aoclsparse_int,
                        nb as sys::aoclsparse_int,
                        bsr_dim as sys::aoclsparse_int,
                        bsr_val.as_ptr(),
                        bsr_col_ind.as_ptr(),
                        bsr_row_ptr.as_ptr(),
                        descr.as_raw(),
                        x.as_ptr(),
                        &beta,
                        y.as_mut_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn create_csr(
                base: IndexBase,
                m: usize,
                n: usize,
                nnz: usize,
                row_ptr: *mut sys::aoclsparse_int,
                col_idx: *mut sys::aoclsparse_int,
                val: *mut Self,
            ) -> Result<sys::aoclsparse_matrix> {
                let mut raw: sys::aoclsparse_matrix = std::ptr::null_mut();
                let status = unsafe {
                    sys::$create_csr(
                        &mut raw,
                        base.raw(),
                        m as sys::aoclsparse_int,
                        n as sys::aoclsparse_int,
                        nnz as sys::aoclsparse_int,
                        row_ptr,
                        col_idx,
                        val,
                    )
                };
                check_status("sparse", status)?;
                if raw.is_null() {
                    return Err(Error::AllocationFailed("sparse"));
                }
                Ok(raw)
            }

            fn export_csr(
                mat: sys::aoclsparse_matrix,
            ) -> Result<(
                IndexBase,
                usize,
                usize,
                usize,
                *mut sys::aoclsparse_int,
                *mut sys::aoclsparse_int,
                *mut Self,
            )> {
                let mut base: sys::aoclsparse_index_base = 0;
                let mut m: sys::aoclsparse_int = 0;
                let mut n: sys::aoclsparse_int = 0;
                let mut nnz: sys::aoclsparse_int = 0;
                let mut row_ptr: *mut sys::aoclsparse_int = std::ptr::null_mut();
                let mut col_ind: *mut sys::aoclsparse_int = std::ptr::null_mut();
                let mut val: *mut Self = std::ptr::null_mut();
                let status = unsafe {
                    sys::$export_csr(
                        mat,
                        &mut base,
                        &mut m,
                        &mut n,
                        &mut nnz,
                        &mut row_ptr,
                        &mut col_ind,
                        &mut val,
                    )
                };
                check_status("sparse", status)?;
                let base_e = if base == sys::aoclsparse_index_base__aoclsparse_index_base_one {
                    IndexBase::One
                } else {
                    IndexBase::Zero
                };
                Ok((
                    base_e,
                    m as usize,
                    n as usize,
                    nnz as usize,
                    row_ptr,
                    col_ind,
                    val,
                ))
            }

            fn ilu_smoother(
                op: Trans,
                a: sys::aoclsparse_matrix,
                descr: &MatDescr,
                x: &mut [Self],
                b: &[Self],
            ) -> Result<()> {
                let mut precond_csr_val: *mut Self = std::ptr::null_mut();
                let status = unsafe {
                    sys::$ilu_smoother(
                        trans_raw(op),
                        a,
                        descr.as_raw(),
                        &mut precond_csr_val,
                        std::ptr::null(),
                        x.as_mut_ptr(),
                        b.as_ptr(),
                    )
                };
                check_status("sparse", status)
            }

            fn itsol_init(handle: &mut sys::aoclsparse_itsol_handle) -> Result<()> {
                let status = unsafe { sys::$itsol_init(handle) };
                check_status("sparse", status)
            }

            fn itsol_solve(
                handle: sys::aoclsparse_itsol_handle,
                n: usize,
                mat: sys::aoclsparse_matrix,
                descr: &MatDescr,
                b: &[Self],
                x: &mut [Self],
                rinfo: &mut [Self; 100],
            ) -> Result<()> {
                if b.len() < n || x.len() < n {
                    return Err(Error::InvalidArgument(format!(
                        "itsol_solve: b.len()={}, x.len()={}, n={n}",
                        b.len(),
                        x.len()
                    )));
                }
                let status = unsafe {
                    sys::$itsol_solve(
                        handle,
                        n as sys::aoclsparse_int,
                        mat,
                        descr.as_raw(),
                        b.as_ptr(),
                        x.as_mut_ptr(),
                        rinfo.as_mut_ptr(),
                        None,
                        None,
                        std::ptr::null_mut(),
                    )
                };
                check_status("sparse", status)
            }

            unsafe fn csr2m_ffi(
                op_a: sys::aoclsparse_operation,
                descr_a: sys::aoclsparse_mat_descr,
                a: sys::aoclsparse_matrix,
                op_b: sys::aoclsparse_operation,
                descr_b: sys::aoclsparse_mat_descr,
                b: sys::aoclsparse_matrix,
                request: sys::aoclsparse_request,
                out: *mut sys::aoclsparse_matrix,
            ) -> sys::aoclsparse_status {
                sys::$csr2m(op_a, descr_a, a, op_b, descr_b, b, request, out)
            }

            fn csrmm(
                op: Trans,
                alpha: Self,
                a: sys::aoclsparse_matrix,
                descr: &MatDescr,
                order: Order,
                b: &[Self],
                n: usize,
                ldb: usize,
                beta: Self,
                c: &mut [Self],
                ldc: usize,
            ) -> Result<()> {
                let status = unsafe {
                    sys::$csrmm(
                        trans_raw(op),
                        alpha,
                        a,
                        descr.as_raw(),
                        order.raw(),
                        b.as_ptr(),
                        n as sys::aoclsparse_int,
                        ldb as sys::aoclsparse_int,
                        beta,
                        c.as_mut_ptr(),
                        ldc as sys::aoclsparse_int,
                    )
                };
                check_status("sparse", status)
            }

            fn spmmd(
                op: Trans,
                a: sys::aoclsparse_matrix,
                b: sys::aoclsparse_matrix,
                layout: Order,
                c: &mut [Self],
                ldc: usize,
            ) -> Result<()> {
                let status = unsafe {
                    sys::$spmmd(
                        trans_raw(op),
                        a,
                        b,
                        layout.raw(),
                        c.as_mut_ptr(),
                        ldc as sys::aoclsparse_int,
                    )
                };
                check_status("sparse", status)
            }

            fn sp2md(
                op_a: Trans,
                descr_a: &MatDescr,
                a: sys::aoclsparse_matrix,
                op_b: Trans,
                descr_b: &MatDescr,
                b: sys::aoclsparse_matrix,
                alpha: Self,
                beta: Self,
                c: &mut [Self],
                layout: Order,
                ldc: usize,
            ) -> Result<()> {
                let status = unsafe {
                    sys::$sp2md(
                        trans_raw(op_a),
                        descr_a.as_raw(),
                        a,
                        trans_raw(op_b),
                        descr_b.as_raw(),
                        b,
                        alpha,
                        beta,
                        c.as_mut_ptr(),
                        layout.raw(),
                        ldc as sys::aoclsparse_int,
                    )
                };
                check_status("sparse", status)
            }

            unsafe fn add_ffi(
                op: sys::aoclsparse_operation,
                a: sys::aoclsparse_matrix,
                alpha: Self,
                b: sys::aoclsparse_matrix,
                out: *mut sys::aoclsparse_matrix,
            ) -> sys::aoclsparse_status {
                sys::$add(op, a, alpha, b, out)
            }

            fn sorv(
                sor_type: SorType,
                descr: &MatDescr,
                a: sys::aoclsparse_matrix,
                omega: Self,
                alpha: Self,
                x: &mut [Self],
                b: &[Self],
            ) -> Result<()> {
                let status = unsafe {
                    sys::$sorv(
                        sor_type.raw(),
                        descr.as_raw(),
                        a,
                        omega,
                        alpha,
                        x.as_mut_ptr(),
                        b.as_ptr(),
                    )
                };
                check_status("sparse", status)
            }
        }
    };
}

impl_scalar!(
    f32,
    csrmv = aoclsparse_scsrmv,
    axpyi = aoclsparse_saxpyi,
    gthr = aoclsparse_sgthr,
    sctr = aoclsparse_ssctr,
    csrsv = aoclsparse_scsrsv,
    csr2dense = aoclsparse_scsr2dense,
    csr2csc = aoclsparse_scsr2csc,
    ellmv = aoclsparse_sellmv,
    bsrmv = aoclsparse_sbsrmv,
    create_csr = aoclsparse_create_scsr,
    export_csr = aoclsparse_export_scsr,
    ilu_smoother = aoclsparse_silu_smoother,
    itsol_init = aoclsparse_itsol_s_init,
    itsol_solve = aoclsparse_itsol_s_solve,
    csr2m = aoclsparse_scsr2m,
    csrmm = aoclsparse_scsrmm,
    spmmd = aoclsparse_sspmmd,
    sp2md = aoclsparse_ssp2md,
    add = aoclsparse_sadd,
    sorv = aoclsparse_ssorv
);
impl_scalar!(
    f64,
    csrmv = aoclsparse_dcsrmv,
    axpyi = aoclsparse_daxpyi,
    gthr = aoclsparse_dgthr,
    sctr = aoclsparse_dsctr,
    csrsv = aoclsparse_dcsrsv,
    csr2dense = aoclsparse_dcsr2dense,
    csr2csc = aoclsparse_dcsr2csc,
    ellmv = aoclsparse_dellmv,
    bsrmv = aoclsparse_dbsrmv,
    create_csr = aoclsparse_create_dcsr,
    export_csr = aoclsparse_export_dcsr,
    ilu_smoother = aoclsparse_dilu_smoother,
    itsol_init = aoclsparse_itsol_d_init,
    itsol_solve = aoclsparse_itsol_d_solve,
    csr2m = aoclsparse_dcsr2m,
    csrmm = aoclsparse_dcsrmm,
    spmmd = aoclsparse_dspmmd,
    sp2md = aoclsparse_dsp2md,
    add = aoclsparse_dadd,
    sorv = aoclsparse_dsorv
);

/// Compute `y := α · A · x + β · y` for a CSR matrix `A`.
pub fn csrmv<T: Scalar>(
    alpha: T,
    m: usize,
    n: usize,
    csr_val: &[T],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_row_ptr: &[sys::aoclsparse_int],
    descr: &MatDescr,
    x: &[T],
    beta: T,
    y: &mut [T],
) -> Result<()> {
    check_csr_arrays(
        "csrmv",
        m,
        Some(n),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    T::csrmv(
        Trans::No,
        alpha,
        m,
        n,
        csr_val,
        csr_col_ind,
        csr_row_ptr,
        descr,
        x,
        beta,
        y,
    )
}

// =========================================================================
//   Sparse vector operations (axpyi, gather/scatter)
// =========================================================================

/// Sparse `y[indx] := α·x + y[indx]` (sparse vector AXPY).
///
/// `x` and `indx` must have equal length (`nnz`); each `indx[i]` indexes
/// into `y`.
pub fn axpyi<T: Scalar>(
    alpha: T,
    x: &[T],
    indx: &[sys::aoclsparse_int],
    y: &mut [T],
) -> Result<()> {
    if x.len() != indx.len() {
        return Err(Error::InvalidArgument(format!(
            "axpyi: x.len()={}, indx.len()={}",
            x.len(),
            indx.len()
        )));
    }
    check_index_vector("axpyi", indx.len(), indx, y.len())?;
    T::axpyi(alpha, x, indx, y)
}

/// Sparse gather: `x[i] := y[indx[i]]` for `i ∈ [0, nnz)`.
pub fn gthr<T: Scalar>(y: &[T], indx: &[sys::aoclsparse_int], x: &mut [T]) -> Result<()> {
    if x.len() != indx.len() {
        return Err(Error::InvalidArgument(format!(
            "gthr: x.len()={}, indx.len()={}",
            x.len(),
            indx.len()
        )));
    }
    check_index_vector("gthr", indx.len(), indx, y.len())?;
    T::gthr(y, indx, x)
}

/// Sparse scatter: `y[indx[i]] := x[i]` for `i ∈ [0, nnz)`.
pub fn sctr<T: Scalar>(x: &[T], indx: &[sys::aoclsparse_int], y: &mut [T]) -> Result<()> {
    if x.len() != indx.len() {
        return Err(Error::InvalidArgument(format!(
            "sctr: x.len()={}, indx.len()={}",
            x.len(),
            indx.len()
        )));
    }
    check_index_vector("sctr", indx.len(), indx, y.len())?;
    T::sctr(x, indx, y)
}

// =========================================================================
//   Sparse triangular solve (csrsv)
// =========================================================================

/// Solve `op(A) · y = α · x` where `A` is sparse triangular in CSR
/// format. The triangle is determined by the `descr`'s fill mode (set
/// via the `aoclsparse_set_mat_*` C-API; defaults to upper, non-unit).
pub fn csrsv<T: Scalar>(
    op: Trans,
    alpha: T,
    m: usize,
    csr_val: &[T],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_row_ptr: &[sys::aoclsparse_int],
    descr: &MatDescr,
    x: &[T],
    y: &mut [T],
) -> Result<()> {
    check_csr_arrays(
        "csrsv",
        m,
        Some(m),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    T::csrsv(op, alpha, m, csr_val, csr_col_ind, csr_row_ptr, descr, x, y)
}

// =========================================================================
//   Format conversion: csr → dense, csr → csc
// =========================================================================

/// Storage order used when converting from CSR to a dense matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    RowMajor,
    ColMajor,
}

impl Order {
    pub(crate) fn raw(self) -> sys::aoclsparse_order {
        match self {
            Order::RowMajor => sys::aoclsparse_order__aoclsparse_order_row,
            Order::ColMajor => sys::aoclsparse_order__aoclsparse_order_column,
        }
    }
}

/// Convert a CSR sparse matrix to a dense `m × n` matrix in `out`.
pub fn csr_to_dense<T: Scalar>(
    m: usize,
    n: usize,
    descr: &MatDescr,
    csr_val: &[T],
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    a: &mut [T],
    ld: usize,
    order: Order,
) -> Result<()> {
    if csr_row_ptr.len() != m + 1 {
        return Err(Error::InvalidArgument(format!(
            "csr_to_dense: csr_row_ptr length {} != m+1 = {}",
            csr_row_ptr.len(),
            m + 1
        )));
    }
    let needed = match order {
        Order::RowMajor => m.saturating_sub(1) * ld + n,
        Order::ColMajor => n.saturating_sub(1) * ld + m,
    };
    if a.len() < needed {
        return Err(Error::InvalidArgument(format!(
            "csr_to_dense: A length {} < needed {needed}",
            a.len()
        )));
    }
    T::csr_to_dense(m, n, descr, csr_val, csr_row_ptr, csr_col_ind, a, ld, order)
}

/// Convert a CSR matrix to CSC. Output arrays must be pre-sized.
pub fn csr_to_csc<T: Scalar>(
    m: usize,
    n: usize,
    descr: &MatDescr,
    base_csc: IndexBase,
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_val: &[T],
    csc_row_ind: &mut [sys::aoclsparse_int],
    csc_col_ptr: &mut [sys::aoclsparse_int],
    csc_val: &mut [T],
) -> Result<()> {
    let nnz = csr_val.len();
    if csr_col_ind.len() != nnz || csc_row_ind.len() < nnz || csc_val.len() < nnz {
        return Err(Error::InvalidArgument(format!(
            "csr_to_csc: nnz mismatch (csr_val={}, csr_col_ind={}, csc_row_ind={}, csc_val={})",
            nnz,
            csr_col_ind.len(),
            csc_row_ind.len(),
            csc_val.len()
        )));
    }
    if csr_row_ptr.len() != m + 1 || csc_col_ptr.len() != n + 1 {
        return Err(Error::InvalidArgument(format!(
            "csr_to_csc: row_ptr length {} != m+1 = {} or col_ptr length {} != n+1 = {}",
            csr_row_ptr.len(),
            m + 1,
            csc_col_ptr.len(),
            n + 1
        )));
    }
    T::csr_to_csc(
        m,
        n,
        descr,
        base_csc,
        csr_row_ptr,
        csr_col_ind,
        csr_val,
        csc_row_ind,
        csc_col_ptr,
        csc_val,
    )
}

/// Index base for sparse-format index arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndexBase {
    /// 0-based indexing (C convention).
    Zero,
    /// 1-based indexing (Fortran convention).
    One,
}

impl IndexBase {
    fn raw(self) -> sys::aoclsparse_index_base {
        match self {
            IndexBase::Zero => sys::aoclsparse_index_base__aoclsparse_index_base_zero,
            IndexBase::One => sys::aoclsparse_index_base__aoclsparse_index_base_one,
        }
    }
}

// =========================================================================
//   ELLPACK and BSR mat-vec
// =========================================================================

/// Compute `y := α · op(A) · x + β · y` for an ELLPACK-format `A`.
///
/// `ell_val` and `ell_col_ind` each have length `m * ell_width`, where rows
/// shorter than `ell_width` are padded.
///
/// AOCL only implements `op = Trans::No` for ELLPACK at present.
pub fn ellmv<T: Scalar>(
    op: Trans,
    alpha: T,
    m: usize,
    n: usize,
    ell_val: &[T],
    ell_col_ind: &[sys::aoclsparse_int],
    ell_width: usize,
    descr: &MatDescr,
    x: &[T],
    beta: T,
    y: &mut [T],
) -> Result<()> {
    let slots = m * ell_width;
    check_len("ellmv", "ell_val", ell_val.len(), slots)?;
    check_len("ellmv", "ell_col_ind", ell_col_ind.len(), slots)?;
    let b = base_offset(descr.index_base());
    if let Some(&bad) = ell_col_ind[..slots].iter().find(|&&c| {
        let q = i64::from(c) - b;
        q != -1 && (q < 0 || q as usize >= n) // -1 relative to the base is the padding slot of `csr2ell`
    }) {
        return Err(Error::InvalidArgument(format!(
            "ellmv: column index {bad} outside the matrix (n = {n}, base {:?})",
            descr.index_base()
        )));
    }
    T::ellmv(
        op,
        alpha,
        m,
        n,
        ell_val,
        ell_col_ind,
        ell_width,
        descr,
        x,
        beta,
        y,
    )
}

/// Compute `y := α · op(A) · x + β · y` for a BSR-format `A`.
///
/// `mb` and `nb` count blocks (so `A` is `mb·bsr_dim × nb·bsr_dim`).
/// `bsr_val` is laid out as `nnzb` consecutive `bsr_dim × bsr_dim` blocks.
///
/// AOCL only implements `op = Trans::No` for BSR at present.
pub fn bsrmv<T: Scalar>(
    op: Trans,
    alpha: T,
    mb: usize,
    nb: usize,
    bsr_dim: usize,
    bsr_val: &[T],
    bsr_col_ind: &[sys::aoclsparse_int],
    bsr_row_ptr: &[sys::aoclsparse_int],
    descr: &MatDescr,
    x: &[T],
    beta: T,
    y: &mut [T],
) -> Result<()> {
    if bsr_dim == 0 {
        return Err(Error::InvalidArgument("bsrmv: bsr_dim is 0".into()));
    }
    check_csr_arrays(
        "bsrmv",
        mb,
        Some(nb),
        descr.index_base(),
        bsr_row_ptr,
        bsr_col_ind,
        bsr_val.len() / (bsr_dim * bsr_dim),
    )?;
    T::bsrmv(
        op,
        alpha,
        mb,
        nb,
        bsr_dim,
        bsr_val,
        bsr_col_ind,
        bsr_row_ptr,
        descr,
        x,
        beta,
        y,
    )
}

// =========================================================================
//   High-level matrix handle (aoclsparse_matrix)
// =========================================================================

/// Stage of a multi-pass sparse-sparse matrix product (see [`csr2m`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Analyse only; reserve nnz count without writing values.
    NnzCount,
    /// Compute values, given a prior `NnzCount` call.
    Finalize,
    /// Single-shot full computation.
    FullComputation,
}

impl Stage {
    fn raw(self) -> sys::aoclsparse_request {
        match self {
            Stage::NnzCount => sys::aoclsparse_request__aoclsparse_stage_nnz_count,
            Stage::Finalize => sys::aoclsparse_request__aoclsparse_stage_finalize,
            Stage::FullComputation => sys::aoclsparse_request__aoclsparse_stage_full_computation,
        }
    }
}

enum CsrStorage<T: Scalar> {
    /// Arrays are owned by the Rust side (we keep them alive until drop).
    Owned {
        _row_ptr: Vec<sys::aoclsparse_int>,
        _col_ind: Vec<sys::aoclsparse_int>,
        _val: Vec<T>,
    },
    /// Arrays are owned by the library; only the handle needs destroying.
    LibraryOwned,
}

/// RAII wrapper around an `aoclsparse_matrix` handle holding a CSR matrix.
///
/// Construct from raw CSR vectors with [`SparseMatrix::from_csr`] (the
/// values are copied into the wrapper) or as the result of an operation
/// like [`csr2m`].
pub struct SparseMatrix<T: Scalar> {
    raw: sys::aoclsparse_matrix,
    #[allow(dead_code, reason = "kept alive so the library can keep its pointers")]
    storage: CsrStorage<T>,
    base: IndexBase,
    m: usize,
    n: usize,
    nnz: usize,
}

impl<T: Scalar> SparseMatrix<T> {
    /// Build a new matrix handle from CSR arrays. The arrays are copied
    /// into the wrapper; the caller's slices are not retained.
    pub fn from_csr(
        base: IndexBase,
        m: usize,
        n: usize,
        row_ptr: &[sys::aoclsparse_int],
        col_ind: &[sys::aoclsparse_int],
        val: &[T],
    ) -> Result<Self> {
        if row_ptr.len() != m + 1 {
            return Err(Error::InvalidArgument(format!(
                "from_csr: row_ptr length {} != m+1 = {}",
                row_ptr.len(),
                m + 1
            )));
        }
        let nnz = val.len();
        if col_ind.len() != nnz {
            return Err(Error::InvalidArgument(format!(
                "from_csr: col_ind length {} != val length {nnz}",
                col_ind.len()
            )));
        }
        let mut row_ptr = row_ptr.to_vec();
        let mut col_ind = col_ind.to_vec();
        let mut val = val.to_vec();
        let raw = T::create_csr(
            base,
            m,
            n,
            nnz,
            row_ptr.as_mut_ptr(),
            col_ind.as_mut_ptr(),
            val.as_mut_ptr(),
        )?;
        Ok(Self {
            raw,
            storage: CsrStorage::Owned {
                _row_ptr: row_ptr,
                _col_ind: col_ind,
                _val: val,
            },
            base,
            m,
            n,
            nnz,
        })
    }

    /// Adopt a handle returned by an AOCL routine that allocates its own
    /// CSR storage (e.g. `aoclsparse_dcsr2m`). The library will free the
    /// arrays when the handle is destroyed.
    ///
    /// # Safety
    /// `raw` must be a valid `aoclsparse_matrix` whose internal storage is
    /// owned by the AOCL library and whose precision matches `T`.
    pub unsafe fn from_library_owned(raw: sys::aoclsparse_matrix) -> Result<Self> {
        if raw.is_null() {
            return Err(Error::AllocationFailed("sparse"));
        }
        let (base, m, n, nnz, _, _, _) = T::export_csr(raw)?;
        Ok(Self {
            raw,
            storage: CsrStorage::LibraryOwned,
            base,
            m,
            n,
            nnz,
        })
    }

    /// `(m, n)` dimensions of the matrix.
    pub fn dims(&self) -> (usize, usize) {
        (self.m, self.n)
    }

    /// Number of explicitly stored non-zeros.
    pub fn nnz(&self) -> usize {
        self.nnz
    }

    /// Index base used by this matrix's row-pointer and column-index arrays.
    pub fn base(&self) -> IndexBase {
        self.base
    }

    /// Borrow the raw underlying handle for raw FFI calls.
    ///
    /// # Safety
    /// The returned pointer is valid only for the lifetime of `self`.
    /// Do not call `aoclsparse_destroy` on it.
    pub fn as_raw(&self) -> sys::aoclsparse_matrix {
        self.raw
    }

    /// Read out the CSR contents as freshly allocated `Vec`s.
    pub fn export_csr(
        &self,
    ) -> Result<(
        IndexBase,
        Vec<sys::aoclsparse_int>,
        Vec<sys::aoclsparse_int>,
        Vec<T>,
    )> {
        let (base, m, _, nnz, row_ptr, col_ind, val) = T::export_csr(self.raw)?;
        let row_ptr = unsafe { std::slice::from_raw_parts(row_ptr, m + 1).to_vec() };
        let col_ind = unsafe { std::slice::from_raw_parts(col_ind, nnz).to_vec() };
        let val = unsafe { std::slice::from_raw_parts(val, nnz).to_vec() };
        Ok((base, row_ptr, col_ind, val))
    }

    // --- Hints: tell the analysis pass how the matrix will be used.
    // Pair with `optimize()` to actually run the analysis.

    /// Hint that mat-vec (`mv`) will be called `expected_calls` times in
    /// the given orientation `op`.
    pub fn set_mv_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_mv_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for triangular solve (`trsv`).
    pub fn set_sv_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_sv_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for sparse-dense matrix multiply (`csrmm`).
    pub fn set_mm_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_mm_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for sparse-sparse matrix multiply (`csr2m`).
    pub fn set_2m_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_2m_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for sparse triangular solve with multiple right-hand sides
    /// (`trsm`). `order` is the layout of the dense `B`/`X` matrices.
    pub fn set_sm_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        order: Order,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_sm_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                order.raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for ILU smoothing.
    pub fn set_lu_smoother_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_lu_smoother_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for symmetric Gauss-Seidel.
    pub fn set_symgs_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_symgs_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for the fused dot-mat-vec routine.
    pub fn set_dotmv_hint(
        &mut self,
        op: Trans,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_dotmv_hint(
                self.raw,
                trans_raw(op),
                descr.as_raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }

    /// Hint for SOR / Gauss-Seidel sweeps.
    pub fn set_sorv_hint(
        &mut self,
        sor_type: SorType,
        descr: &MatDescr,
        expected_calls: usize,
    ) -> Result<()> {
        let status = unsafe {
            sys::aoclsparse_set_sorv_hint(
                self.raw,
                descr.as_raw(),
                sor_type.raw(),
                expected_calls as sys::aoclsparse_int,
            )
        };
        check_status("sparse", status)
    }
}

impl<T: Scalar> Drop for SparseMatrix<T> {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe {
                let _ = sys::aoclsparse_destroy(&mut self.raw);
            }
            self.raw = std::ptr::null_mut();
        }
    }
}

impl<T: Scalar> std::fmt::Debug for SparseMatrix<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SparseMatrix")
            .field("m", &self.m)
            .field("n", &self.n)
            .field("nnz", &self.nnz)
            .field("base", &self.base)
            .finish()
    }
}

// =========================================================================
//   Sparse-sparse matrix product (csr2m)
// =========================================================================

/// Compute `C := op_A(A) · op_B(B)` between two CSR matrices, returning a
/// freshly allocated CSR result. Both inputs must have matching scalar
/// precision; complex precisions are not yet exposed by these wrappers.
///
/// Use `Stage::FullComputation` for a one-shot call. The two-stage form
/// (`NnzCount` followed by `Finalize`) is for repeated multiplies sharing
/// the same sparsity pattern.
pub fn csr2m<T: Scalar>(
    op_a: Trans,
    descr_a: &MatDescr,
    a: &SparseMatrix<T>,
    op_b: Trans,
    descr_b: &MatDescr,
    b: &SparseMatrix<T>,
    stage: Stage,
) -> Result<SparseMatrix<T>> {
    let mut c_raw: sys::aoclsparse_matrix = std::ptr::null_mut();
    let status = unsafe {
        // We need a per-precision dispatch. Encode by calling the matching
        // FFI symbol via a small helper trait.
        T::csr2m_ffi(
            trans_raw(op_a),
            descr_a.as_raw(),
            a.raw,
            trans_raw(op_b),
            descr_b.as_raw(),
            b.raw,
            stage.raw(),
            &mut c_raw,
        )
    };
    check_status("sparse", status)?;
    unsafe { SparseMatrix::from_library_owned(c_raw) }
}

// =========================================================================
//   Sparse-dense matrix products (csrmm, spmmd, sp2md)
// =========================================================================

/// Compute `C := α · op(A) · B + β · C` where `A` is sparse (CSR via the
/// matrix handle) and `B`, `C` are dense matrices laid out per `order`.
///
/// `n` is the number of columns of `B` (and `C`). `ldb` and `ldc` are
/// the leading dimensions of `B` and `C` respectively.
pub fn csrmm<T: Scalar>(
    op: Trans,
    alpha: T,
    a: &SparseMatrix<T>,
    descr: &MatDescr,
    order: Order,
    b: &[T],
    n: usize,
    ldb: usize,
    beta: T,
    c: &mut [T],
    ldc: usize,
) -> Result<()> {
    let (ar, ac) = opdims(op, a.m, a.n);
    check_dense("csrmm", "B", order, ac, n, ldb, b.len())?;
    check_dense("csrmm", "C", order, ar, n, ldc, c.len())?;
    T::csrmm(op, alpha, a.as_raw(), descr, order, b, n, ldb, beta, c, ldc)
}

/// Compute `C := op(A) · B` where both `A` and `B` are sparse and `C` is
/// a dense matrix. `ldc` is the leading dimension of `C` per `layout`.
pub fn spmmd<T: Scalar>(
    op: Trans,
    a: &SparseMatrix<T>,
    b: &SparseMatrix<T>,
    layout: Order,
    c: &mut [T],
    ldc: usize,
) -> Result<()> {
    let (ar, _) = opdims(op, a.m, a.n);
    check_dense("spmmd", "C", layout, ar, b.n, ldc, c.len())?;
    T::spmmd(op, a.as_raw(), b.as_raw(), layout, c, ldc)
}

/// Compute `C := α · op_A(A) · op_B(B) + β · C` where both `A` and `B`
/// are sparse and `C` is dense.
pub fn sp2md<T: Scalar>(
    op_a: Trans,
    descr_a: &MatDescr,
    a: &SparseMatrix<T>,
    op_b: Trans,
    descr_b: &MatDescr,
    b: &SparseMatrix<T>,
    alpha: T,
    beta: T,
    c: &mut [T],
    layout: Order,
    ldc: usize,
) -> Result<()> {
    let (ar, _) = opdims(op_a, a.m, a.n);
    let (_, bc) = opdims(op_b, b.m, b.n);
    check_dense("sp2md", "C", layout, ar, bc, ldc, c.len())?;
    T::sp2md(
        op_a,
        descr_a,
        a.as_raw(),
        op_b,
        descr_b,
        b.as_raw(),
        alpha,
        beta,
        c,
        layout,
        ldc,
    )
}

// =========================================================================
//   Sparse-sparse addition and SOR sweep
// =========================================================================

/// Compute `C := α · op(A) + B` returning a fresh sparse CSR matrix.
pub fn add<T: Scalar>(
    op: Trans,
    a: &SparseMatrix<T>,
    alpha: T,
    b: &SparseMatrix<T>,
) -> Result<SparseMatrix<T>> {
    let mut c_raw: sys::aoclsparse_matrix = std::ptr::null_mut();
    let status = unsafe { T::add_ffi(trans_raw(op), a.as_raw(), alpha, b.as_raw(), &mut c_raw) };
    check_status("sparse", status)?;
    unsafe { SparseMatrix::from_library_owned(c_raw) }
}

/// One step of (S)SOR / forward / backward Gauss-Seidel relaxation:
/// `x_new := (1 − ω) x + ω · A⁻¹ (α · b)`. Useful as a smoother
/// inside iterative-solver loops.
pub fn sorv<T: Scalar>(
    sor_type: SorType,
    descr: &MatDescr,
    a: &SparseMatrix<T>,
    omega: T,
    alpha: T,
    x: &mut [T],
    b: &[T],
) -> Result<()> {
    if x.len() < a.dims().1 || b.len() < a.dims().0 {
        return Err(Error::InvalidArgument(format!(
            "sorv: x.len()={}, b.len()={}, dims=({}, {})",
            x.len(),
            b.len(),
            a.dims().0,
            a.dims().1
        )));
    }
    T::sorv(sor_type, descr, a.as_raw(), omega, alpha, x, b)
}

// =========================================================================
//   ILU smoother
// =========================================================================

// =========================================================================
//   Real high-level mat-vec / triangular solve / triangular multi-RHS solve
// =========================================================================

/// Real high-level mat-vec `y := α · op(A) · x + β · y` against a
/// `SparseMatrix<f64>` handle (per-precision; complex variants live in
/// the [`complex`] submodule).
pub fn mv_f64(
    op: Trans,
    alpha: f64,
    a: &SparseMatrix<f64>,
    descr: &MatDescr,
    x: &[f64],
    beta: f64,
    y: &mut [f64],
) -> Result<()> {
    let (xl, yl) = mv_lens(op, a.m, a.n);
    check_len("mv_f64", "x", x.len(), xl)?;
    check_len("mv_f64", "y", y.len(), yl)?;
    let status = unsafe {
        sys::aoclsparse_dmv(
            trans_raw(op),
            &alpha,
            a.as_raw(),
            descr.as_raw(),
            x.as_ptr(),
            &beta,
            y.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` mat-vec via the matrix-handle interface. See [`mv_f64`].
pub fn mv_f32(
    op: Trans,
    alpha: f32,
    a: &SparseMatrix<f32>,
    descr: &MatDescr,
    x: &[f32],
    beta: f32,
    y: &mut [f32],
) -> Result<()> {
    let (xl, yl) = mv_lens(op, a.m, a.n);
    check_len("mv_f32", "x", x.len(), xl)?;
    check_len("mv_f32", "y", y.len(), yl)?;
    let status = unsafe {
        sys::aoclsparse_smv(
            trans_raw(op),
            &alpha,
            a.as_raw(),
            descr.as_raw(),
            x.as_ptr(),
            &beta,
            y.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Solve `op(A) · x = α · b` for sparse triangular `A` against a
/// `SparseMatrix<f64>` handle. The fill mode and unit/non-unit diag
/// must be set on `descr` first.
pub fn trsv_f64(
    op: Trans,
    alpha: f64,
    a: &SparseMatrix<f64>,
    descr: &MatDescr,
    b: &[f64],
    x: &mut [f64],
) -> Result<()> {
    check_len("trsv_f64", "b", b.len(), a.m)?;
    check_len("trsv_f64", "x", x.len(), a.m)?;
    let status = unsafe {
        sys::aoclsparse_dtrsv(
            trans_raw(op),
            alpha,
            a.as_raw(),
            descr.as_raw(),
            b.as_ptr(),
            x.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` triangular solve. See [`trsv_f64`].
pub fn trsv_f32(
    op: Trans,
    alpha: f32,
    a: &SparseMatrix<f32>,
    descr: &MatDescr,
    b: &[f32],
    x: &mut [f32],
) -> Result<()> {
    check_len("trsv_f32", "b", b.len(), a.m)?;
    check_len("trsv_f32", "x", x.len(), a.m)?;
    let status = unsafe {
        sys::aoclsparse_strsv(
            trans_raw(op),
            alpha,
            a.as_raw(),
            descr.as_raw(),
            b.as_ptr(),
            x.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Multi-RHS triangular solve: `op(A) · X = α · B` for `n_rhs`
/// right-hand sides, `B`/`X` dense `m × n_rhs`.
pub fn trsm_f64(
    op: Trans,
    alpha: f64,
    a: &SparseMatrix<f64>,
    descr: &MatDescr,
    order: Order,
    b: &[f64],
    n_rhs: usize,
    ldb: usize,
    x: &mut [f64],
    ldx: usize,
) -> Result<()> {
    check_dense("trsm", "B", order, a.m, n_rhs, ldb, b.len())?;
    check_dense("trsm", "X", order, a.m, n_rhs, ldx, x.len())?;
    let status = unsafe {
        sys::aoclsparse_dtrsm(
            trans_raw(op),
            alpha,
            a.as_raw(),
            descr.as_raw(),
            order.raw(),
            b.as_ptr(),
            n_rhs as sys::aoclsparse_int,
            ldb as sys::aoclsparse_int,
            x.as_mut_ptr(),
            ldx as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// `f32` multi-RHS triangular solve. See [`trsm_f64`].
pub fn trsm_f32(
    op: Trans,
    alpha: f32,
    a: &SparseMatrix<f32>,
    descr: &MatDescr,
    order: Order,
    b: &[f32],
    n_rhs: usize,
    ldb: usize,
    x: &mut [f32],
    ldx: usize,
) -> Result<()> {
    check_dense("trsm", "B", order, a.m, n_rhs, ldb, b.len())?;
    check_dense("trsm", "X", order, a.m, n_rhs, ldx, x.len())?;
    let status = unsafe {
        sys::aoclsparse_strsm(
            trans_raw(op),
            alpha,
            a.as_raw(),
            descr.as_raw(),
            order.raw(),
            b.as_ptr(),
            n_rhs as sys::aoclsparse_int,
            ldb as sys::aoclsparse_int,
            x.as_mut_ptr(),
            ldx as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// Sparse vector dot product: `Σᵢ x[i] · y[indx[i]]`. `x` and `indx`
/// must have the same length (the nnz count).
pub fn doti_f64(x: &[f64], indx: &[sys::aoclsparse_int], y: &[f64]) -> Result<f64> {
    if x.len() != indx.len() {
        return Err(Error::InvalidArgument(format!(
            "doti: x.len()={} != indx.len()={}",
            x.len(),
            indx.len()
        )));
    }
    check_index_vector("doti", indx.len(), indx, y.len())?;
    let r = unsafe {
        sys::aoclsparse_ddoti(
            x.len() as sys::aoclsparse_int,
            x.as_ptr(),
            indx.as_ptr(),
            y.as_ptr(),
        )
    };
    Ok(r)
}

/// `f32` sparse dot. See [`doti_f64`].
pub fn doti_f32(x: &[f32], indx: &[sys::aoclsparse_int], y: &[f32]) -> Result<f32> {
    if x.len() != indx.len() {
        return Err(Error::InvalidArgument(format!(
            "doti: x.len()={} != indx.len()={}",
            x.len(),
            indx.len()
        )));
    }
    check_index_vector("doti", indx.len(), indx, y.len())?;
    let r = unsafe {
        sys::aoclsparse_sdoti(
            x.len() as sys::aoclsparse_int,
            x.as_ptr(),
            indx.as_ptr(),
            y.as_ptr(),
        )
    };
    Ok(r)
}

// =========================================================================
//   CSR ↔ ELL / DIA / BSR conversions, COO / CSC creators, value mutators,
//   block-CSR mat-vec, symmetric Gauss-Seidel
// =========================================================================

/// Convert CSR → ELLPACK. `ell_width` is the chosen padded row length;
/// caller must allocate `ell_col_ind` and `ell_val` of size
/// `m * ell_width`. (`f64`)
pub fn csr2ell_f64(
    m: usize,
    descr: &MatDescr,
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_val: &[f64],
    ell_col_ind: &mut [sys::aoclsparse_int],
    ell_val: &mut [f64],
    ell_width: usize,
) -> Result<()> {
    check_csr_arrays(
        "csr2ell",
        m,
        None,
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    let cells = check_ell_width("csr2ell", m, csr_row_ptr, ell_width)?;
    check_len("csr2ell", "ell_col_ind", ell_col_ind.len(), cells)?;
    check_len("csr2ell", "ell_val", ell_val.len(), cells)?;
    let status = unsafe {
        sys::aoclsparse_dcsr2ell(
            m as sys::aoclsparse_int,
            descr.as_raw(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            csr_val.as_ptr(),
            ell_col_ind.as_mut_ptr(),
            ell_val.as_mut_ptr(),
            ell_width as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// `f32` CSR → ELLPACK. See [`csr2ell_f64`].
pub fn csr2ell_f32(
    m: usize,
    descr: &MatDescr,
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_val: &[f32],
    ell_col_ind: &mut [sys::aoclsparse_int],
    ell_val: &mut [f32],
    ell_width: usize,
) -> Result<()> {
    check_csr_arrays(
        "csr2ell",
        m,
        None,
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    let cells = check_ell_width("csr2ell", m, csr_row_ptr, ell_width)?;
    check_len("csr2ell", "ell_col_ind", ell_col_ind.len(), cells)?;
    check_len("csr2ell", "ell_val", ell_val.len(), cells)?;
    let status = unsafe {
        sys::aoclsparse_scsr2ell(
            m as sys::aoclsparse_int,
            descr.as_raw(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            csr_val.as_ptr(),
            ell_col_ind.as_mut_ptr(),
            ell_val.as_mut_ptr(),
            ell_width as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// Convert CSR → DIA (diagonal storage). `dia_offset` and `dia_val`
/// must be pre-allocated; `dia_num_diag` is the number of distinct
/// diagonals. (`f64`)
pub fn csr2dia_f64(
    m: usize,
    n: usize,
    descr: &MatDescr,
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_val: &[f64],
    dia_num_diag: usize,
    dia_offset: &mut [sys::aoclsparse_int],
    dia_val: &mut [f64],
) -> Result<()> {
    check_csr_arrays(
        "csr2dia",
        m,
        Some(n),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    let base = descr.index_base();
    let cells = check_dia_count("csr2dia", m, base, csr_row_ptr, csr_col_ind, dia_num_diag)?;
    check_len("csr2dia", "dia_offset", dia_offset.len(), dia_num_diag)?;
    check_len("csr2dia", "dia_val", dia_val.len(), cells)?;
    let status = unsafe {
        sys::aoclsparse_dcsr2dia(
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            descr.as_raw(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            csr_val.as_ptr(),
            dia_num_diag as sys::aoclsparse_int,
            dia_offset.as_mut_ptr(),
            dia_val.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` CSR → DIA. See [`csr2dia_f64`].
pub fn csr2dia_f32(
    m: usize,
    n: usize,
    descr: &MatDescr,
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_val: &[f32],
    dia_num_diag: usize,
    dia_offset: &mut [sys::aoclsparse_int],
    dia_val: &mut [f32],
) -> Result<()> {
    check_csr_arrays(
        "csr2dia",
        m,
        Some(n),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    let base = descr.index_base();
    let cells = check_dia_count("csr2dia", m, base, csr_row_ptr, csr_col_ind, dia_num_diag)?;
    check_len("csr2dia", "dia_offset", dia_offset.len(), dia_num_diag)?;
    check_len("csr2dia", "dia_val", dia_val.len(), cells)?;
    let status = unsafe {
        sys::aoclsparse_scsr2dia(
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            descr.as_raw(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            csr_val.as_ptr(),
            dia_num_diag as sys::aoclsparse_int,
            dia_offset.as_mut_ptr(),
            dia_val.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Compute the number of nonzero blocks (`bsr_nnz`) and `bsr_row_ptr`
/// for a CSR → BSR conversion with the given `block_dim`.
pub fn csr2bsr_nnz(
    m: usize,
    n: usize,
    descr: &MatDescr,
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    block_dim: usize,
    bsr_row_ptr: &mut [sys::aoclsparse_int],
) -> Result<usize> {
    if block_dim == 0 {
        return Err(Error::InvalidArgument("csr2bsr_nnz: block_dim is 0".into()));
    }
    check_csr_arrays(
        "csr2bsr_nnz",
        m,
        Some(n),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_col_ind.len(),
    )?;
    check_len(
        "csr2bsr_nnz",
        "bsr_row_ptr",
        bsr_row_ptr.len(),
        m.div_ceil(block_dim) + 1,
    )?;
    let mut bsr_nnz: sys::aoclsparse_int = 0;
    let status = unsafe {
        sys::aoclsparse_csr2bsr_nnz(
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            descr.as_raw(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            block_dim as sys::aoclsparse_int,
            bsr_row_ptr.as_mut_ptr(),
            &mut bsr_nnz,
        )
    };
    check_status("sparse", status)?;
    Ok(bsr_nnz as usize)
}

/// Convert CSR → BSR. Run [`csr2bsr_nnz`] first to size the output. (`f64`)
///
/// `block_order` is the storage order of the values inside each block. It is a required argument of AOCL-sparse 5.3
/// (`aoclsparse_dcsr2bsr`); the 5.1 header the docs.rs bindings came from did not have it.
pub fn csr2bsr_f64(
    m: usize,
    n: usize,
    descr: &MatDescr,
    block_order: Order,
    csr_val: &[f64],
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    block_dim: usize,
    bsr_val: &mut [f64],
    bsr_row_ptr: &mut [sys::aoclsparse_int],
    bsr_col_ind: &mut [sys::aoclsparse_int],
) -> Result<()> {
    if block_dim == 0 {
        return Err(Error::InvalidArgument("csr2bsr: block_dim is 0".into()));
    }
    check_csr_arrays(
        "csr2bsr",
        m,
        Some(n),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    let mb = m.div_ceil(block_dim);
    check_len("csr2bsr", "bsr_row_ptr", bsr_row_ptr.len(), mb + 1)?;
    let mut count_ptr = vec![0 as sys::aoclsparse_int; mb + 1];
    let nnzb = csr2bsr_nnz(
        m,
        n,
        descr,
        csr_row_ptr,
        csr_col_ind,
        block_dim,
        &mut count_ptr,
    )?;
    check_len(
        "csr2bsr",
        "bsr_val",
        bsr_val.len(),
        nnzb * block_dim * block_dim,
    )?;
    check_len("csr2bsr", "bsr_col_ind", bsr_col_ind.len(), nnzb)?;
    let status = unsafe {
        sys::aoclsparse_dcsr2bsr(
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            descr.as_raw(),
            block_order.raw(),
            csr_val.as_ptr(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            block_dim as sys::aoclsparse_int,
            bsr_val.as_mut_ptr(),
            bsr_row_ptr.as_mut_ptr(),
            bsr_col_ind.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` CSR → BSR. See [`csr2bsr_f64`].
pub fn csr2bsr_f32(
    m: usize,
    n: usize,
    descr: &MatDescr,
    block_order: Order,
    csr_val: &[f32],
    csr_row_ptr: &[sys::aoclsparse_int],
    csr_col_ind: &[sys::aoclsparse_int],
    block_dim: usize,
    bsr_val: &mut [f32],
    bsr_row_ptr: &mut [sys::aoclsparse_int],
    bsr_col_ind: &mut [sys::aoclsparse_int],
) -> Result<()> {
    if block_dim == 0 {
        return Err(Error::InvalidArgument("csr2bsr: block_dim is 0".into()));
    }
    check_csr_arrays(
        "csr2bsr",
        m,
        Some(n),
        descr.index_base(),
        csr_row_ptr,
        csr_col_ind,
        csr_val.len(),
    )?;
    let mb = m.div_ceil(block_dim);
    check_len("csr2bsr", "bsr_row_ptr", bsr_row_ptr.len(), mb + 1)?;
    let mut count_ptr = vec![0 as sys::aoclsparse_int; mb + 1];
    let nnzb = csr2bsr_nnz(
        m,
        n,
        descr,
        csr_row_ptr,
        csr_col_ind,
        block_dim,
        &mut count_ptr,
    )?;
    check_len(
        "csr2bsr",
        "bsr_val",
        bsr_val.len(),
        nnzb * block_dim * block_dim,
    )?;
    check_len("csr2bsr", "bsr_col_ind", bsr_col_ind.len(), nnzb)?;
    let status = unsafe {
        sys::aoclsparse_scsr2bsr(
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            descr.as_raw(),
            block_order.raw(),
            csr_val.as_ptr(),
            csr_row_ptr.as_ptr(),
            csr_col_ind.as_ptr(),
            block_dim as sys::aoclsparse_int,
            bsr_val.as_mut_ptr(),
            bsr_row_ptr.as_mut_ptr(),
            bsr_col_ind.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Block-CSR mat-vec with a per-block bitmask. `masks[i]` is a u8 bit
/// pattern indicating which rows of block `i` participate. `n_rows_blk`
/// is the block height. (`f64`)
pub fn blkcsrmv_f64(
    op: Trans,
    alpha: f64,
    m: usize,
    n: usize,
    masks: &[u8],
    csr_val: &[f64],
    csr_col_ind: &[sys::aoclsparse_int],
    csr_row_ptr: &[sys::aoclsparse_int],
    descr: &MatDescr,
    x: &[f64],
    beta: f64,
    y: &mut [f64],
    n_rows_blk: usize,
) -> Result<()> {
    let (xl, yl) = mv_lens(op, m, n);
    check_len("blkcsrmv", "x", x.len(), xl)?;
    check_len("blkcsrmv", "y", y.len(), yl)?;
    check_blkcsr_arrays(
        "blkcsrmv",
        descr.index_base(),
        m,
        n,
        n_rows_blk,
        masks,
        csr_val.len(),
        csr_col_ind,
        csr_row_ptr,
    )?;
    let nnz = csr_val.len();
    let status = unsafe {
        sys::aoclsparse_dblkcsrmv(
            trans_raw(op),
            &alpha,
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            nnz as sys::aoclsparse_int,
            masks.as_ptr(),
            csr_val.as_ptr(),
            csr_col_ind.as_ptr(),
            csr_row_ptr.as_ptr(),
            descr.as_raw(),
            x.as_ptr(),
            &beta,
            y.as_mut_ptr(),
            n_rows_blk as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// Symmetric Gauss-Seidel sweep `x := x + α · D⁻¹ (b − A·x)` against a
/// symmetric matrix handle. (`f64`)
///
/// **`alpha` (measured, AOCL 6.0.68, docs/SPARSE-WRAPPER-FINDINGS-20261127.md):** the library documents `op(A) x = α b`, but
/// from a zero initial guess `x` the result does not depend on `alpha` (α = 1, 2, 3 gave the same `x`); from a non-zero guess it
/// does (non-linearly). Do not rely on `alpha` scaling the right-hand side; scale `b` yourself.
pub fn symgs_f64(
    op: Trans,
    a: &SparseMatrix<f64>,
    descr: &MatDescr,
    alpha: f64,
    b: &[f64],
    x: &mut [f64],
) -> Result<()> {
    check_len("symgs_f64", "b", b.len(), a.m)?;
    check_len("symgs_f64", "x", x.len(), a.n)?;
    let status = unsafe {
        sys::aoclsparse_dsymgs(
            trans_raw(op),
            a.as_raw(),
            descr.as_raw(),
            alpha,
            b.as_ptr(),
            x.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` symmetric Gauss-Seidel. See [`symgs_f64`].
pub fn symgs_f32(
    op: Trans,
    a: &SparseMatrix<f32>,
    descr: &MatDescr,
    alpha: f32,
    b: &[f32],
    x: &mut [f32],
) -> Result<()> {
    check_len("symgs_f32", "b", b.len(), a.m)?;
    check_len("symgs_f32", "x", x.len(), a.n)?;
    let status = unsafe {
        sys::aoclsparse_ssymgs(
            trans_raw(op),
            a.as_raw(),
            descr.as_raw(),
            alpha,
            b.as_ptr(),
            x.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Fused Gauss-Seidel + matrix-vector: produces both the updated `x`
/// and `y := A·x` in one pass. (`f64`)
pub fn symgs_mv_f64(
    op: Trans,
    a: &SparseMatrix<f64>,
    descr: &MatDescr,
    alpha: f64,
    b: &[f64],
    x: &mut [f64],
    y: &mut [f64],
) -> Result<()> {
    check_len("symgs_mv_f64", "b", b.len(), a.m)?;
    check_len("symgs_mv_f64", "x", x.len(), a.n)?;
    check_len("symgs_mv_f64", "y", y.len(), a.m)?;
    let status = unsafe {
        sys::aoclsparse_dsymgs_mv(
            trans_raw(op),
            a.as_raw(),
            descr.as_raw(),
            alpha,
            b.as_ptr(),
            x.as_mut_ptr(),
            y.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` fused symmetric Gauss-Seidel + mat-vec. See [`symgs_mv_f64`].
pub fn symgs_mv_f32(
    op: Trans,
    a: &SparseMatrix<f32>,
    descr: &MatDescr,
    alpha: f32,
    b: &[f32],
    x: &mut [f32],
    y: &mut [f32],
) -> Result<()> {
    check_len("symgs_mv_f32", "b", b.len(), a.m)?;
    check_len("symgs_mv_f32", "x", x.len(), a.n)?;
    check_len("symgs_mv_f32", "y", y.len(), a.m)?;
    let status = unsafe {
        sys::aoclsparse_ssymgs_mv(
            trans_raw(op),
            a.as_raw(),
            descr.as_raw(),
            alpha,
            b.as_ptr(),
            x.as_mut_ptr(),
            y.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Set a single value at `(row_idx, col_idx)` in a CSR matrix handle.
/// Element must already exist in the sparsity pattern. (`f64`)
pub fn set_value_f64(
    a: &mut SparseMatrix<f64>,
    row_idx: i32,
    col_idx: i32,
    val: f64,
) -> Result<()> {
    let status = unsafe {
        sys::aoclsparse_dset_value(
            a.as_raw(),
            row_idx as sys::aoclsparse_int,
            col_idx as sys::aoclsparse_int,
            val,
        )
    };
    check_status("sparse", status)
}

/// `f32` set_value. See [`set_value_f64`].
pub fn set_value_f32(
    a: &mut SparseMatrix<f32>,
    row_idx: i32,
    col_idx: i32,
    val: f32,
) -> Result<()> {
    let status = unsafe {
        sys::aoclsparse_sset_value(
            a.as_raw(),
            row_idx as sys::aoclsparse_int,
            col_idx as sys::aoclsparse_int,
            val,
        )
    };
    check_status("sparse", status)
}

/// Update the values array of a CSR handle without rebuilding.
/// `len = nnz`; the new values must respect the existing sparsity
/// pattern. (`f64`)
pub fn update_values_f64(a: &mut SparseMatrix<f64>, val: &mut [f64]) -> Result<()> {
    let status = unsafe {
        sys::aoclsparse_dupdate_values(
            a.as_raw(),
            val.len() as sys::aoclsparse_int,
            val.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` update_values. See [`update_values_f64`].
pub fn update_values_f32(a: &mut SparseMatrix<f32>, val: &mut [f32]) -> Result<()> {
    let status = unsafe {
        sys::aoclsparse_supdate_values(
            a.as_raw(),
            val.len() as sys::aoclsparse_int,
            val.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

// =========================================================================
//   Fused dot + mat-vec, sparse rotations, strided gather/scatter,
//   symmetric rank-k, symmetric triple product
// =========================================================================

/// Fused dot product and mat-vec: `y := α · op(A) · x + β · y` and
/// `d := xᵀ · y` (or `d := xᴴ · y` for complex). Saves one pass over
/// the matrix versus calling `mv` then `dot` separately. (`f64`)
pub fn dotmv_f64(
    op: Trans,
    alpha: f64,
    a: &SparseMatrix<f64>,
    descr: &MatDescr,
    x: &[f64],
    beta: f64,
    y: &mut [f64],
    d: &mut f64,
) -> Result<()> {
    let (xl, yl) = mv_lens(op, a.m, a.n);
    check_len("dotmv_f64", "x", x.len(), xl)?;
    check_len("dotmv_f64", "y", y.len(), yl)?;
    let status = unsafe {
        sys::aoclsparse_ddotmv(
            trans_raw(op),
            alpha,
            a.as_raw(),
            descr.as_raw(),
            x.as_ptr(),
            beta,
            y.as_mut_ptr(),
            d,
        )
    };
    check_status("sparse", status)
}

/// `f32` fused dot + mat-vec. See [`dotmv_f64`].
pub fn dotmv_f32(
    op: Trans,
    alpha: f32,
    a: &SparseMatrix<f32>,
    descr: &MatDescr,
    x: &[f32],
    beta: f32,
    y: &mut [f32],
    d: &mut f32,
) -> Result<()> {
    let (xl, yl) = mv_lens(op, a.m, a.n);
    check_len("dotmv_f32", "x", x.len(), xl)?;
    check_len("dotmv_f32", "y", y.len(), yl)?;
    let status = unsafe {
        sys::aoclsparse_sdotmv(
            trans_raw(op),
            alpha,
            a.as_raw(),
            descr.as_raw(),
            x.as_ptr(),
            beta,
            y.as_mut_ptr(),
            d,
        )
    };
    check_status("sparse", status)
}

/// Symmetric rank-k update from a sparse matrix:
/// `C := α · op(A) · op(A)ᵀ + β · C` (real) /
/// `C := α · op(A) · op(A)ᴴ + β · C` (complex). `C` is dense. (`f64`)
pub fn syrkd_f64(
    op_a: Trans,
    a: &SparseMatrix<f64>,
    alpha: f64,
    beta: f64,
    c: &mut [f64],
    order_c: Order,
    ldc: usize,
) -> Result<()> {
    let (r, _) = opdims(op_a, a.m, a.n);
    check_dense("syrkd", "C", order_c, r, r, ldc, c.len())?;
    let status = unsafe {
        sys::aoclsparse_dsyrkd(
            trans_raw(op_a),
            a.as_raw(),
            alpha,
            beta,
            c.as_mut_ptr(),
            order_c.raw(),
            ldc as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// `f32` symmetric rank-k update from sparse `A`. See [`syrkd_f64`].
pub fn syrkd_f32(
    op_a: Trans,
    a: &SparseMatrix<f32>,
    alpha: f32,
    beta: f32,
    c: &mut [f32],
    order_c: Order,
    ldc: usize,
) -> Result<()> {
    let (r, _) = opdims(op_a, a.m, a.n);
    check_dense("syrkd", "C", order_c, r, r, ldc, c.len())?;
    let status = unsafe {
        sys::aoclsparse_ssyrkd(
            trans_raw(op_a),
            a.as_raw(),
            alpha,
            beta,
            c.as_mut_ptr(),
            order_c.raw(),
            ldc as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// Symmetric triple product from a sparse `A` and dense `B`:
/// `C := α · op(A) · B · op(A)ᵀ + β · C`. (`f64`)
pub fn syprd_f64(
    op_a: Trans,
    a: &SparseMatrix<f64>,
    b: &[f64],
    order_b: Order,
    ldb: usize,
    alpha: f64,
    beta: f64,
    c: &mut [f64],
    order_c: Order,
    ldc: usize,
) -> Result<()> {
    let (bd, cd) = if op_a == Trans::No {
        (a.n, a.m)
    } else {
        (a.m, a.n)
    };
    check_dense("syprd", "B", order_b, bd, bd, ldb, b.len())?;
    check_dense("syprd", "C", order_c, cd, cd, ldc, c.len())?;
    let status = unsafe {
        sys::aoclsparse_dsyprd(
            trans_raw(op_a),
            a.as_raw(),
            b.as_ptr(),
            order_b.raw(),
            ldb as sys::aoclsparse_int,
            alpha,
            beta,
            c.as_mut_ptr(),
            order_c.raw(),
            ldc as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// `f32` symmetric triple product. See [`syprd_f64`].
pub fn syprd_f32(
    op_a: Trans,
    a: &SparseMatrix<f32>,
    b: &[f32],
    order_b: Order,
    ldb: usize,
    alpha: f32,
    beta: f32,
    c: &mut [f32],
    order_c: Order,
    ldc: usize,
) -> Result<()> {
    let (bd, cd) = if op_a == Trans::No {
        (a.n, a.m)
    } else {
        (a.m, a.n)
    };
    check_dense("syprd", "B", order_b, bd, bd, ldb, b.len())?;
    check_dense("syprd", "C", order_c, cd, cd, ldc, c.len())?;
    let status = unsafe {
        sys::aoclsparse_ssyprd(
            trans_raw(op_a),
            a.as_raw(),
            b.as_ptr(),
            order_b.raw(),
            ldb as sys::aoclsparse_int,
            alpha,
            beta,
            c.as_mut_ptr(),
            order_c.raw(),
            ldc as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// Length of `x` and `y` that `op(A)` (`m x n`) needs for a mat-vec: `y := op(A) x` has `m` rows for `op = No` and `n` for `T`/`C`.
pub(crate) fn mv_lens(op: Trans, m: usize, n: usize) -> (usize, usize) {
    match op {
        Trans::No => (n, m),
        Trans::T | Trans::C => (m, n),
    }
}

/// The library does not check the length of the dense vectors it is handed (found in review of #45: a short `x` or `y` is read or
/// written past its end; access violation on AOCL 6.0.68, `tests/vector_lengths.rs`). `Err` unless `have >= need`.
pub(crate) fn check_len(name: &str, what: &str, have: usize, need: usize) -> Result<()> {
    if have < need {
        return Err(Error::InvalidArgument(format!(
            "{name}: {what}.len()={have}, the matrix needs {need}"
        )));
    }
    Ok(())
}

/// Validate one pointer / index / value triple of a CSC or TCSR creator before the library sees it: `ptr` has `major + 1`
/// entries, runs non-decreasing from the index base, and `idx` and `val` cover both its last entry and `min_len`.
pub(crate) fn check_creator_arrays(
    name: &str,
    base: IndexBase,
    major: usize,
    min_len: usize,
    ptr: &[sys::aoclsparse_int],
    idx_len: usize,
    val_len: usize,
) -> Result<()> {
    let entries = major
        .checked_add(1)
        .ok_or_else(|| Error::InvalidArgument(format!("{name}: dimension overflows")))?;
    check_len(name, "pointer array", ptr.len(), entries)?;
    let ptr = &ptr[..entries];
    let b = base_offset(base);
    if i64::from(ptr[0]) != b || ptr.windows(2).any(|w| w[1] < w[0]) {
        return Err(Error::InvalidArgument(format!(
            "{name}: the pointer array must start at the index base and be non-decreasing"
        )));
    }
    let need = ((i64::from(ptr[major]) - b) as usize).max(min_len);
    check_len(name, "index array", idx_len, need)?;
    check_len(name, "value array", val_len, need)
}

fn base_offset(base: IndexBase) -> i64 {
    match base {
        IndexBase::Zero => 0,
        IndexBase::One => 1,
    }
}

/// Validate the block-CSR arrays of `blkcsrmv` (made by `aoclsparse_csr2blkcsr`; structure MEASURED on AOCL 6.0.68 with `n_rows_blk` = 4: the
/// block row pointer `brp` has `m + 1` entries and `brp[m] - brp[0]` is the number of 8-column blocks; `bci[k]` is the first column of
/// block `k` (any column, e.g. 9 or 12, not a multiple of 8); `masks` holds `n_rows_blk` bytes per block, one per row, bit `j` set when the
/// row has a value in column `bci[k] + j`; `bv` holds one value per set bit). The library trusts all of it: a short `x`, `y`, `masks`, `bv` or
/// `bci`, a block column that puts a set bit past `n` and a `brp` entry past the arrays read or write outside them (access violation,
/// `tests/blk_lengths.rs`).
pub(crate) fn check_blkcsr_arrays(
    name: &str,
    base: IndexBase,
    m: usize,
    n: usize,
    n_rows_blk: usize,
    masks: &[u8],
    bv_len: usize,
    bci: &[sys::aoclsparse_int],
    brp: &[sys::aoclsparse_int],
) -> Result<()> {
    if n_rows_blk == 0 {
        return Err(Error::InvalidArgument(format!("{name}: n_rows_blk is 0")));
    }
    check_len(name, "brp", brp.len(), m + 1)?;
    let b = base_offset(base);
    if i64::from(brp[0]) != b {
        return Err(Error::InvalidArgument(format!(
            "{name}: brp[0] = {} but the index base is {b}",
            brp[0]
        )));
    }
    let mut prev = i64::from(brp[0]);
    for &p in &brp[1..=m] {
        if i64::from(p) < prev {
            return Err(Error::InvalidArgument(format!(
                "{name}: brp is not non-decreasing"
            )));
        }
        prev = i64::from(p);
    }
    let nb = (i64::from(brp[m]) - b) as usize;
    check_len(name, "bci", bci.len(), nb)?;
    let need_masks = nb
        .checked_mul(n_rows_blk)
        .ok_or_else(|| Error::InvalidArgument(format!("{name}: block count overflows")))?;
    check_len(name, "masks", masks.len(), need_masks)?;
    let mut bits = 0usize;
    for k in 0..nb {
        let c0 = i64::from(bci[k]) - b;
        for row in 0..n_rows_blk {
            let mask = masks[k * n_rows_blk + row];
            bits += mask.count_ones() as usize;
            if mask != 0 {
                let top = 7 - mask.leading_zeros() as i64; // highest set bit
                let low = mask.trailing_zeros() as i64;
                if c0 + low < 0 || c0 + top >= n as i64 {
                    return Err(Error::InvalidArgument(format!(
                        "{name}: block {k} row {row}: mask {mask:#04x} at column {c0} reaches outside [0, {n})"
                    )));
                }
            }
        }
    }
    check_len(name, "bv", bv_len, bits)
}

/// Validate the CSR arrays handed straight to a raw-array routine (no handle: `create_csr` is what refuses a malformed matrix, and
/// these routines bypass it): `row_ptr` has `m + 1` entries, is non-decreasing from a non-negative start, its last entry does not
/// exceed `col_ind` or `val`, and every column index of a stored entry lies in `[base, base + n)`. The library trusts all of this: a
/// column index past `n` or a `row_ptr` entry past the arrays reads outside them (access violation on AOCL 6.0.68,
/// `tests/raw_array_lengths.rs`).
pub(crate) fn check_csr_arrays(
    name: &str,
    m: usize,
    n: Option<usize>,
    base: IndexBase,
    row_ptr: &[sys::aoclsparse_int],
    col_ind: &[sys::aoclsparse_int],
    val_len: usize,
) -> Result<()> {
    check_len(name, "csr_row_ptr", row_ptr.len(), m + 1)?;
    let b = base_offset(base);
    let mut prev = i64::MIN;
    for &p in &row_ptr[..=m] {
        let q = i64::from(p) - b;
        if q < 0 || q < prev {
            return Err(Error::InvalidArgument(format!(
                "{name}: csr_row_ptr is not non-decreasing from the index base ({base:?}): entry {p}"
            )));
        }
        prev = q;
    }
    let (first, last) = (
        (i64::from(row_ptr[0]) - b) as usize,
        (i64::from(row_ptr[m]) - b) as usize,
    );
    if last > col_ind.len() || last > val_len {
        return Err(Error::InvalidArgument(format!(
            "{name}: csr_row_ptr says {last} stored entries, csr_col_ind has {} and csr_val has {val_len}",
            col_ind.len()
        )));
    }
    if let Some(n) = n {
        if let Some(&bad) = col_ind[first..last].iter().find(|&&c| {
            let q = i64::from(c) - b;
            q < 0 || q as usize >= n
        }) {
            return Err(Error::InvalidArgument(format!(
                "{name}: column index {bad} outside [{b}, {}) (n = {n}, base {base:?})",
                b + n as i64
            )));
        }
    }
    Ok(())
}

/// `ell_width` must hold the longest row (`row_ptr` already validated); returns `m * ell_width`.
fn check_ell_width(
    name: &str,
    m: usize,
    row_ptr: &[sys::aoclsparse_int],
    width: usize,
) -> Result<usize> {
    let longest = row_ptr[..=m]
        .windows(2)
        .map(|w| (i64::from(w[1]) - i64::from(w[0])) as usize)
        .max()
        .unwrap_or(0);
    if width < longest {
        return Err(Error::InvalidArgument(format!(
            "{name}: ell_width {width} is smaller than the longest row ({longest})"
        )));
    }
    m.checked_mul(width)
        .ok_or_else(|| Error::InvalidArgument(format!("{name}: m * ell_width overflows")))
}

/// `dia_num_diag` must hold every diagonal that has a stored entry (CSR arrays already validated); returns `m * dia_num_diag`.
fn check_dia_count(
    name: &str,
    m: usize,
    base: IndexBase,
    row_ptr: &[sys::aoclsparse_int],
    col_ind: &[sys::aoclsparse_int],
    num: usize,
) -> Result<usize> {
    let b = base_offset(base);
    let mut diagonals = std::collections::HashSet::new();
    for (row, w) in row_ptr[..=m].windows(2).enumerate() {
        let (first, last) = (
            (i64::from(w[0]) - b) as usize,
            (i64::from(w[1]) - b) as usize,
        );
        for &c in &col_ind[first..last] {
            diagonals.insert(i64::from(c) - b - row as i64);
        }
    }
    if num < diagonals.len() {
        return Err(Error::InvalidArgument(format!(
            "{name}: dia_num_diag {num} is smaller than the number of diagonals ({})",
            diagonals.len()
        )));
    }
    m.checked_mul(num)
        .ok_or_else(|| Error::InvalidArgument(format!("{name}: m * dia_num_diag overflows")))
}

/// Shape of `op(A)` for an `m x n` matrix: `(rows, cols)`.
pub(crate) fn opdims(op: Trans, m: usize, n: usize) -> (usize, usize) {
    match op {
        Trans::No => (m, n),
        Trans::T | Trans::C => (n, m),
    }
}

/// Validate a dense `rows x cols` matrix argument with leading dimension `ld` in `order`: `ld` must be at least the minor extent and the
/// buffer must hold `(major - 1) * ld + minor` elements. The library does not check this (a buffer one element short is an access
/// violation on AOCL 6.0.68, `tests/dense_lengths.rs`). An empty matrix reads nothing.
pub(crate) fn check_dense(
    name: &str,
    what: &str,
    order: Order,
    rows: usize,
    cols: usize,
    ld: usize,
    len: usize,
) -> Result<()> {
    if rows == 0 || cols == 0 {
        return Ok(());
    }
    let (major, minor) = match order {
        Order::ColMajor => (cols, rows),
        Order::RowMajor => (rows, cols),
    };
    if ld < minor {
        return Err(Error::InvalidArgument(format!(
            "{name}: {what} has ld={ld}, the {rows}x{cols} {order:?} matrix needs at least {minor}"
        )));
    }
    let need = (major - 1) * ld + minor;
    if len < need {
        return Err(Error::InvalidArgument(format!(
            "{name}: {what}.len()={len}, the {rows}x{cols} {order:?} matrix with ld={ld} needs {need}"
        )));
    }
    Ok(())
}

/// Validate an index array before the library sees it (found in review of #45: only `roti` was checked). The library does not
/// check: a negative or too-large index reads or writes outside the dense vector (heap corruption observed on AOCL 6.0.68), and
/// fewer indices than values reads past the end of `indx`. Indices are ZERO-based (these routines take no index-base argument).
pub(crate) fn check_index_vector(
    name: &str,
    nnz: usize,
    indx: &[sys::aoclsparse_int],
    dense_len: usize,
) -> Result<()> {
    if indx.len() != nnz {
        return Err(Error::InvalidArgument(format!(
            "{name}: {nnz} values but {} indices",
            indx.len()
        )));
    }
    if let Some(bad) = indx.iter().find(|&&i| i < 0 || (i as usize) >= dense_len) {
        return Err(Error::InvalidArgument(format!(
            "{name}: index {bad} outside the dense vector (len {dense_len})"
        )));
    }
    Ok(())
}

/// Validate a strided access `dense[i * stride]` for `i in 0..nnz`: the stride must be positive (the library refuses it otherwise
/// too) and the last element must lie inside the dense vector.
pub(crate) fn check_stride(name: &str, nnz: usize, stride: i32, dense_len: usize) -> Result<()> {
    if nnz == 0 {
        return Ok(());
    }
    if stride <= 0 {
        return Err(Error::InvalidArgument(format!(
            "{name}: stride {stride} is not positive"
        )));
    }
    let last = (nnz - 1).checked_mul(stride as usize);
    if last.map_or(true, |l| l >= dense_len) {
        return Err(Error::InvalidArgument(format!(
            "{name}: {nnz} elements at stride {stride} do not fit in a dense vector of length {dense_len}"
        )));
    }
    Ok(())
}

fn check_roti(name: &str, nnz: usize, indx: &[sys::aoclsparse_int], y_len: usize) -> Result<()> {
    check_index_vector(name, nnz, indx, y_len)
}

/// Sparse rotation: simultaneously rotate `(x, y)` at indices `indx`
/// by `(c, s)`. `x` is sparse with `indx` indices into the dense `y`. (`f64`)
///
/// **Index base: zero-based, always.** `aoclsparse_?roti` takes no index-base argument and no descriptor (AOCL guide,
/// `aoclsparse_?roti()`: signature `(nnz, x, indx, y, c, s)`; its example uses `indx = {0, 3, 6, 7, 9}`), and the real library
/// rotates `y[indx[i]]` with `indx[i]` counted from 0 (measured on AOCL 6.0.68). A one-based vector (indices `1..=len`) is
/// therefore rejected with `InvalidArgument` when it reaches index `y.len()`; subtract 1 first.
pub fn roti_f64(
    x: &mut [f64],
    indx: &[sys::aoclsparse_int],
    y: &mut [f64],
    c: f64,
    s: f64,
) -> Result<()> {
    check_roti("roti_f64", x.len(), indx, y.len())?;
    let status = unsafe {
        sys::aoclsparse_droti(
            x.len() as sys::aoclsparse_int,
            x.as_mut_ptr(),
            indx.as_ptr(),
            y.as_mut_ptr(),
            c,
            s,
        )
    };
    check_status("sparse", status)
}

/// `f32` sparse rotation. See [`roti_f64`].
pub fn roti_f32(
    x: &mut [f32],
    indx: &[sys::aoclsparse_int],
    y: &mut [f32],
    c: f32,
    s: f32,
) -> Result<()> {
    check_roti("roti_f32", x.len(), indx, y.len())?;
    let status = unsafe {
        sys::aoclsparse_sroti(
            x.len() as sys::aoclsparse_int,
            x.as_mut_ptr(),
            indx.as_ptr(),
            y.as_mut_ptr(),
            c,
            s,
        )
    };
    check_status("sparse", status)
}

/// Strided sparse gather: `x[i] := y[i · stride]` for `i ∈ [0, nnz)`. (`f64`)
pub fn gthrs_f64(y: &[f64], x: &mut [f64], stride: i32) -> Result<()> {
    check_stride("gthrs_f64", x.len(), stride, y.len())?;
    let status = unsafe {
        sys::aoclsparse_dgthrs(
            x.len() as sys::aoclsparse_int,
            y.as_ptr(),
            x.as_mut_ptr(),
            stride as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}
/// `f32` strided gather. See [`gthrs_f64`].
pub fn gthrs_f32(y: &[f32], x: &mut [f32], stride: i32) -> Result<()> {
    check_stride("gthrs_f32", x.len(), stride, y.len())?;
    let status = unsafe {
        sys::aoclsparse_sgthrs(
            x.len() as sys::aoclsparse_int,
            y.as_ptr(),
            x.as_mut_ptr(),
            stride as sys::aoclsparse_int,
        )
    };
    check_status("sparse", status)
}

/// Strided sparse scatter: `y[i · stride] := x[i]`. (`f64`)
pub fn sctrs_f64(x: &[f64], y: &mut [f64], stride: i32) -> Result<()> {
    check_stride("sctrs_f64", x.len(), stride, y.len())?;
    let status = unsafe {
        sys::aoclsparse_dsctrs(
            x.len() as sys::aoclsparse_int,
            x.as_ptr(),
            stride as sys::aoclsparse_int,
            y.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}
/// `f32` strided scatter. See [`sctrs_f64`].
pub fn sctrs_f32(x: &[f32], y: &mut [f32], stride: i32) -> Result<()> {
    check_stride("sctrs_f32", x.len(), stride, y.len())?;
    let status = unsafe {
        sys::aoclsparse_ssctrs(
            x.len() as sys::aoclsparse_int,
            x.as_ptr(),
            stride as sys::aoclsparse_int,
            y.as_mut_ptr(),
        )
    };
    check_status("sparse", status)
}

/// Gather-and-zero: copy `y[indx[i]]` into `x[i]` and zero the source.
/// (`f64`)
pub fn gthrz_f64(y: &mut [f64], indx: &[sys::aoclsparse_int], x: &mut [f64]) -> Result<()> {
    check_index_vector("gthrz_f64", x.len(), indx, y.len())?;
    let status = unsafe {
        sys::aoclsparse_dgthrz(
            x.len() as sys::aoclsparse_int,
            y.as_mut_ptr(),
            x.as_mut_ptr(),
            indx.as_ptr(),
        )
    };
    check_status("sparse", status)
}
/// `f32` gather-and-zero. See [`gthrz_f64`].
pub fn gthrz_f32(y: &mut [f32], indx: &[sys::aoclsparse_int], x: &mut [f32]) -> Result<()> {
    check_index_vector("gthrz_f32", x.len(), indx, y.len())?;
    let status = unsafe {
        sys::aoclsparse_sgthrz(
            x.len() as sys::aoclsparse_int,
            y.as_mut_ptr(),
            x.as_mut_ptr(),
            indx.as_ptr(),
        )
    };
    check_status("sparse", status)
}

/// `f32` SOR / forward / backward Gauss-Seidel sweep. The existing
/// generic [`sorv`] dispatches to this via the Scalar trait; this is
/// a per-precision direct alias.
pub fn sorv_f32(
    sor_type: SorType,
    descr: &MatDescr,
    a: &SparseMatrix<f32>,
    omega: f32,
    alpha: f32,
    x: &mut [f32],
    b: &[f32],
) -> Result<()> {
    if x.len() < a.dims().1 || b.len() < a.dims().0 {
        return Err(Error::InvalidArgument(format!(
            "sorv_f32: x.len()={}, b.len()={}, dims=({}, {})",
            x.len(),
            b.len(),
            a.dims().0,
            a.dims().1
        )));
    }
    let status = unsafe {
        sys::aoclsparse_ssorv(
            sor_type.raw(),
            descr.as_raw(),
            a.as_raw(),
            omega,
            alpha,
            x.as_mut_ptr(),
            b.as_ptr(),
        )
    };
    check_status("sparse", status)
}

// =========================================================================
//   TCSR (triangular CSR): two parallel CSRs, one for L, one for U
// =========================================================================

/// Build a TCSR matrix handle from two CSR sub-arrays describing the
/// strict-lower (`*_L`) and strict-upper (`*_U`) parts. (`f64`)
pub fn create_tcsr_f64(
    base: IndexBase,
    m: usize,
    n: usize,
    nnz: usize,
    row_ptr_l: &mut [sys::aoclsparse_int],
    row_ptr_u: &mut [sys::aoclsparse_int],
    col_idx_l: &mut [sys::aoclsparse_int],
    col_idx_u: &mut [sys::aoclsparse_int],
    val_l: &mut [f64],
    val_u: &mut [f64],
) -> Result<sys::aoclsparse_matrix> {
    check_creator_arrays(
        "create_tcsr_f64",
        base,
        m,
        0,
        row_ptr_l,
        col_idx_l.len(),
        val_l.len(),
    )?;
    check_creator_arrays(
        "create_tcsr_f64",
        base,
        m,
        0,
        row_ptr_u,
        col_idx_u.len(),
        val_u.len(),
    )?;
    let mut raw: sys::aoclsparse_matrix = std::ptr::null_mut();
    let status = unsafe {
        sys::aoclsparse_create_dtcsr(
            &mut raw,
            base.raw(),
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            nnz as sys::aoclsparse_int,
            row_ptr_l.as_mut_ptr(),
            row_ptr_u.as_mut_ptr(),
            col_idx_l.as_mut_ptr(),
            col_idx_u.as_mut_ptr(),
            val_l.as_mut_ptr(),
            val_u.as_mut_ptr(),
        )
    };
    check_status("sparse", status)?;
    if raw.is_null() {
        return Err(Error::AllocationFailed("sparse"));
    }
    Ok(raw)
}

/// `f32` TCSR creator. See [`create_tcsr_f64`].
pub fn create_tcsr_f32(
    base: IndexBase,
    m: usize,
    n: usize,
    nnz: usize,
    row_ptr_l: &mut [sys::aoclsparse_int],
    row_ptr_u: &mut [sys::aoclsparse_int],
    col_idx_l: &mut [sys::aoclsparse_int],
    col_idx_u: &mut [sys::aoclsparse_int],
    val_l: &mut [f32],
    val_u: &mut [f32],
) -> Result<sys::aoclsparse_matrix> {
    check_creator_arrays(
        "create_tcsr_f32",
        base,
        m,
        0,
        row_ptr_l,
        col_idx_l.len(),
        val_l.len(),
    )?;
    check_creator_arrays(
        "create_tcsr_f32",
        base,
        m,
        0,
        row_ptr_u,
        col_idx_u.len(),
        val_u.len(),
    )?;
    let mut raw: sys::aoclsparse_matrix = std::ptr::null_mut();
    let status = unsafe {
        sys::aoclsparse_create_stcsr(
            &mut raw,
            base.raw(),
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            nnz as sys::aoclsparse_int,
            row_ptr_l.as_mut_ptr(),
            row_ptr_u.as_mut_ptr(),
            col_idx_l.as_mut_ptr(),
            col_idx_u.as_mut_ptr(),
            val_l.as_mut_ptr(),
            val_u.as_mut_ptr(),
        )
    };
    check_status("sparse", status)?;
    if raw.is_null() {
        return Err(Error::AllocationFailed("sparse"));
    }
    Ok(raw)
}

// =========================================================================
//   CSC creators (real)
// =========================================================================

/// Build a CSC matrix handle. Column-major analogue of CSR. (`f64`)
pub fn create_csc_f64(
    base: IndexBase,
    m: usize,
    n: usize,
    nnz: usize,
    col_ptr: &mut [sys::aoclsparse_int],
    row_idx: &mut [sys::aoclsparse_int],
    val: &mut [f64],
) -> Result<sys::aoclsparse_matrix> {
    check_creator_arrays(
        "create_csc_f64",
        base,
        n,
        nnz,
        col_ptr,
        row_idx.len(),
        val.len(),
    )?;
    let mut raw: sys::aoclsparse_matrix = std::ptr::null_mut();
    let status = unsafe {
        sys::aoclsparse_create_dcsc(
            &mut raw,
            base.raw(),
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            nnz as sys::aoclsparse_int,
            col_ptr.as_mut_ptr(),
            row_idx.as_mut_ptr(),
            val.as_mut_ptr(),
        )
    };
    check_status("sparse", status)?;
    if raw.is_null() {
        return Err(Error::AllocationFailed("sparse"));
    }
    Ok(raw)
}
/// `f32` CSC creator. See [`create_csc_f64`].
pub fn create_csc_f32(
    base: IndexBase,
    m: usize,
    n: usize,
    nnz: usize,
    col_ptr: &mut [sys::aoclsparse_int],
    row_idx: &mut [sys::aoclsparse_int],
    val: &mut [f32],
) -> Result<sys::aoclsparse_matrix> {
    check_creator_arrays(
        "create_csc_f32",
        base,
        n,
        nnz,
        col_ptr,
        row_idx.len(),
        val.len(),
    )?;
    let mut raw: sys::aoclsparse_matrix = std::ptr::null_mut();
    let status = unsafe {
        sys::aoclsparse_create_scsc(
            &mut raw,
            base.raw(),
            m as sys::aoclsparse_int,
            n as sys::aoclsparse_int,
            nnz as sys::aoclsparse_int,
            col_ptr.as_mut_ptr(),
            row_idx.as_mut_ptr(),
            val.as_mut_ptr(),
        )
    };
    check_status("sparse", status)?;
    if raw.is_null() {
        return Err(Error::AllocationFailed("sparse"));
    }
    Ok(raw)
}

/// Memory-usage hint to give the analysis pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryUsage {
    /// Minimise extra memory; favour smaller working sets.
    Minimal,
    /// Allow the library to use additional memory if it speeds things up.
    Unrestricted,
}

impl MemoryUsage {
    fn raw(self) -> sys::aoclsparse_memory_usage {
        match self {
            MemoryUsage::Minimal => sys::aoclsparse_memory_usage__aoclsparse_memory_usage_minimal,
            MemoryUsage::Unrestricted => {
                sys::aoclsparse_memory_usage__aoclsparse_memory_usage_unrestricted
            }
        }
    }
}

/// Tell the library how much extra memory it may consume on this
/// matrix. Pair with [`optimize`].
pub fn set_memory_hint<T: Scalar>(mat: &mut SparseMatrix<T>, policy: MemoryUsage) -> Result<()> {
    let status = unsafe { sys::aoclsparse_set_memory_hint(mat.as_raw(), policy.raw()) };
    check_status("sparse", status)
}

/// Apply one ILU(0) smoothing step in-place to `x`, with right-hand side `b`.
///
/// On the first call against a matrix this also factorizes; subsequent
/// calls re-use the cached factors stored on the matrix handle.
pub fn ilu_smoother<T: Scalar>(
    op: Trans,
    a: &SparseMatrix<T>,
    descr: &MatDescr,
    x: &mut [T],
    b: &[T],
) -> Result<()> {
    if x.len() < a.n || b.len() < a.m {
        return Err(Error::InvalidArgument(format!(
            "ilu_smoother: x.len()={}, b.len()={}, dims=({}, {})",
            x.len(),
            b.len(),
            a.m,
            a.n
        )));
    }
    T::ilu_smoother(op, a.raw, descr, x, b)
}

// =========================================================================
//   Iterative solver (CG / GMRES) — direct interface
// =========================================================================

/// RAII handle for the AOCL-Sparse iterative-solver suite.
///
/// Configure the solver type and tolerances with [`IterSolver::set_option`]
/// (e.g. `set_option("iterative method", "cg")` or `"gmres"`), then call
/// [`IterSolver::solve`] with the system matrix and right-hand side.
pub struct IterSolver<T: Scalar> {
    handle: sys::aoclsparse_itsol_handle,
    _marker: PhantomData<T>,
}

impl<T: Scalar> IterSolver<T> {
    /// Initialise a new iterative-solver handle for this scalar type.
    pub fn new() -> Result<Self> {
        let mut handle: sys::aoclsparse_itsol_handle = std::ptr::null_mut();
        T::itsol_init(&mut handle)?;
        if handle.is_null() {
            return Err(Error::AllocationFailed("sparse"));
        }
        Ok(Self {
            handle,
            _marker: PhantomData,
        })
    }

    /// Set a string-keyed solver option. See AOCL-Sparse's
    /// `aoclsparse_itsol_option_set` for the full option list. Common
    /// keys: `"iterative method"` (`"cg"`/`"gmres"`/`"pcg"`), `"cg
    /// iteration limit"`, `"cg rel tolerance"`, `"gmres preconditioner"`.
    pub fn set_option(&mut self, name: &str, value: &str) -> Result<()> {
        let c_name = CString::new(name)
            .map_err(|_| Error::InvalidArgument("set_option: name has interior NUL".into()))?;
        let c_value = CString::new(value)
            .map_err(|_| Error::InvalidArgument("set_option: value has interior NUL".into()))?;
        let status = unsafe {
            sys::aoclsparse_itsol_option_set(self.handle, c_name.as_ptr(), c_value.as_ptr())
        };
        check_status("sparse", status)
    }

    /// Solve `A · x = b`. On entry `x` should hold an initial guess (zero
    /// is fine if you have nothing better); on success it contains the
    /// approximate solution. Returns the solver's `rinfo[100]` array of
    /// statistics (iteration counts, residual norms, etc.).
    pub fn solve(
        &mut self,
        mat: &SparseMatrix<T>,
        descr: &MatDescr,
        b: &[T],
        x: &mut [T],
    ) -> Result<Box<[T; 100]>>
    where
        T: Default,
    {
        let n = mat.n;
        if mat.m != mat.n {
            return Err(Error::InvalidArgument(format!(
                "iterative solve requires square matrix; got ({}, {})",
                mat.m, mat.n
            )));
        }
        let mut rinfo: Box<[T; 100]> = Box::new([T::default(); 100]);
        T::itsol_solve(self.handle, n, mat.raw, descr, b, x, &mut rinfo)?;
        Ok(rinfo)
    }
}

impl<T: Scalar> Drop for IterSolver<T> {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                sys::aoclsparse_itsol_destroy(&mut self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

impl<T: Scalar> std::fmt::Debug for IterSolver<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IterSolver").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csrmv_2x2_identity_f64() {
        let val = [1.0_f64, 1.0];
        let col: [sys::aoclsparse_int; 2] = [0, 1];
        let rowptr: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let x = [3.0_f64, 4.0];
        let mut y = [0.0_f64; 2];
        let descr = MatDescr::new().unwrap();
        csrmv(1.0_f64, 2, 2, &val, &col, &rowptr, &descr, &x, 0.0, &mut y).unwrap();
        assert!((y[0] - 3.0).abs() < 1e-12);
        assert!((y[1] - 4.0).abs() < 1e-12);
    }

    #[test]
    fn csrmv_simple_2x3() {
        let val = [1.0_f64, 2.0, 3.0];
        let col: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let rowptr: [sys::aoclsparse_int; 3] = [0, 2, 3];
        let x = [1.0_f64; 3];
        let mut y = [0.0_f64; 2];
        let descr = MatDescr::new().unwrap();
        csrmv(1.0_f64, 2, 3, &val, &col, &rowptr, &descr, &x, 0.0, &mut y).unwrap();
        assert!((y[0] - 3.0).abs() < 1e-12, "got {}", y[0]);
        assert!((y[1] - 3.0).abs() < 1e-12, "got {}", y[1]);
    }

    #[test]
    fn dim_mismatch_is_error() {
        let val = [1.0_f64];
        let col: [sys::aoclsparse_int; 1] = [0];
        let rowptr: [sys::aoclsparse_int; 2] = [0, 1];
        let x = [1.0_f64];
        let mut y = [0.0_f64; 2];
        let descr = MatDescr::new().unwrap();
        let err = csrmv(1.0_f64, 2, 1, &val, &col, &rowptr, &descr, &x, 0.0, &mut y).unwrap_err();
        matches!(err, Error::InvalidArgument(_));
    }

    #[test]
    fn axpyi_scatter() {
        // y = [10, 20, 30, 40], x = [1, 2], indx = [0, 2], α = 3
        // → y[0] += 3·1 = 13; y[2] += 3·2 = 36
        let mut y = [10.0_f64, 20.0, 30.0, 40.0];
        let x = [1.0_f64, 2.0];
        let indx: [sys::aoclsparse_int; 2] = [0, 2];
        axpyi(3.0_f64, &x, &indx, &mut y).unwrap();
        assert_eq!(y, [13.0, 20.0, 36.0, 40.0]);
    }

    #[test]
    fn gthr_scatter_round_trip() {
        // Gather from y at indx → x; scatter x at indx → into a fresh y2.
        let y = [10.0_f64, 20.0, 30.0, 40.0];
        let indx: [sys::aoclsparse_int; 2] = [1, 3];
        let mut x = [0.0_f64; 2];
        gthr(&y, &indx, &mut x).unwrap();
        assert_eq!(x, [20.0, 40.0]);

        let mut y2 = [0.0_f64; 4];
        sctr(&x, &indx, &mut y2).unwrap();
        assert_eq!(y2, [0.0, 20.0, 0.0, 40.0]);
    }

    #[test]
    fn add_identity_plus_identity_is_2_diag() {
        // A = B = 2x2 identity; C = 1·A + B = 2·I.
        let val = [1.0_f64, 1.0];
        let col: [sys::aoclsparse_int; 2] = [0, 1];
        let rp: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let a = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 2, 2, &rp, &col, &val).unwrap();
        let b = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 2, 2, &rp, &col, &val).unwrap();
        let c = add(Trans::No, &a, 1.0, &b).unwrap();
        let (_, _, _, val_c) = c.export_csr().unwrap();
        // Both diagonal entries should equal 2.
        assert_eq!(val_c.len(), 2);
        for v in &val_c {
            assert!((v - 2.0).abs() < 1e-12, "got {v}, want 2.0");
        }
    }

    #[test]
    fn csrmm_2x2_identity_against_2x3_dense() {
        // 2×2 identity sparse A; 2×3 dense B; C = A · B should equal B.
        // Row-major: ldb = ldc = 3.
        let val = [1.0_f64, 1.0];
        let col: [sys::aoclsparse_int; 2] = [0, 1];
        let rp: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let a = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 2, 2, &rp, &col, &val).unwrap();
        let descr = MatDescr::new().unwrap();
        let b: [f64; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut c = [0.0_f64; 6];
        csrmm(
            Trans::No,
            1.0,
            &a,
            &descr,
            Order::RowMajor,
            &b,
            3,
            3,
            0.0,
            &mut c,
            3,
        )
        .unwrap();
        for (got, want) in c.iter().zip(b.iter()) {
            assert!((got - want).abs() < 1e-12, "got {got}, want {want}");
        }
    }

    #[test]
    fn spmmd_identity_squared_yields_identity_dense() {
        // 3×3 identity * 3×3 identity = 3×3 identity dense.
        let val = [1.0_f64; 3];
        let col: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let rp: [sys::aoclsparse_int; 4] = [0, 1, 2, 3];
        let a = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 3, 3, &rp, &col, &val).unwrap();
        let b = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 3, 3, &rp, &col, &val).unwrap();
        let mut c = [0.0_f64; 9];
        spmmd(Trans::No, &a, &b, Order::RowMajor, &mut c, 3).unwrap();
        // Row-major identity matrix.
        let expected = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        for (got, want) in c.iter().zip(expected.iter()) {
            assert!((got - want).abs() < 1e-12, "got {got}, want {want}");
        }
    }

    #[test]
    fn ellmv_2x3_f64() {
        // 2×3: [[1, 0, 2], [3, 4, 0]]; ell_width = 2 (max nnz/row).
        // Padding indices/values for the "missing" slot use index 0, value 0.
        let val: [f64; 4] = [1.0, 2.0, 3.0, 4.0];
        let col: [sys::aoclsparse_int; 4] = [0, 2, 0, 1];
        let descr = MatDescr::new().unwrap();
        let x = [10.0_f64, 20.0, 30.0];
        let mut y = [0.0_f64; 2];
        ellmv(
            Trans::No,
            1.0_f64,
            2,
            3,
            &val,
            &col,
            2,
            &descr,
            &x,
            0.0,
            &mut y,
        )
        .unwrap();
        // y[0] = 1*10 + 2*30 = 70; y[1] = 3*10 + 4*20 = 110
        assert!((y[0] - 70.0).abs() < 1e-12, "got {}", y[0]);
        assert!((y[1] - 110.0).abs() < 1e-12, "got {}", y[1]);
    }

    #[test]
    fn bsrmv_2x2_blocks_f64() {
        // 4×4 matrix laid out as 2×2 blocks of size 2×2:
        // block (0,0) = [[1,0],[0,1]] (identity), block (1,1) = [[2,0],[0,2]]
        // bsr_dim = 2, mb = 2, nb = 2, nnzb = 2
        let val: [f64; 8] = [1.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 2.0];
        let col: [sys::aoclsparse_int; 2] = [0, 1];
        let rp: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let descr = MatDescr::new().unwrap();
        let x = [1.0_f64, 2.0, 3.0, 4.0];
        let mut y = [0.0_f64; 4];
        bsrmv(
            Trans::No,
            1.0_f64,
            2,
            2,
            2,
            &val,
            &col,
            &rp,
            &descr,
            &x,
            0.0,
            &mut y,
        )
        .unwrap();
        // y = diag([1,1,2,2]) * x = [1, 2, 6, 8]
        assert!((y[0] - 1.0).abs() < 1e-12);
        assert!((y[1] - 2.0).abs() < 1e-12);
        assert!((y[2] - 6.0).abs() < 1e-12);
        assert!((y[3] - 8.0).abs() < 1e-12);
    }

    #[test]
    fn sparse_matrix_round_trip() {
        // 2×3 matrix [[1,0,2],[0,3,0]]
        let val = [1.0_f64, 2.0, 3.0];
        let col: [sys::aoclsparse_int; 3] = [0, 2, 1];
        let rp: [sys::aoclsparse_int; 3] = [0, 2, 3];
        let mat = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 2, 3, &rp, &col, &val).unwrap();
        assert_eq!(mat.dims(), (2, 3));
        assert_eq!(mat.nnz(), 3);
        assert_eq!(mat.base(), IndexBase::Zero);
        let (base, rp2, col2, val2) = mat.export_csr().unwrap();
        assert_eq!(base, IndexBase::Zero);
        assert_eq!(rp2, [0, 2, 3]);
        assert_eq!(col2, [0, 2, 1]);
        assert_eq!(val2, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn csr2m_identity_squared_is_identity() {
        // 3×3 identity in CSR.
        let val = [1.0_f64; 3];
        let col: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let rp: [sys::aoclsparse_int; 4] = [0, 1, 2, 3];
        let a = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 3, 3, &rp, &col, &val).unwrap();
        let b = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 3, 3, &rp, &col, &val).unwrap();
        let descr = MatDescr::new().unwrap();
        let c = csr2m(
            Trans::No,
            &descr,
            &a,
            Trans::No,
            &descr,
            &b,
            Stage::FullComputation,
        )
        .unwrap();
        assert_eq!(c.dims(), (3, 3));
        let (_, rp_c, col_c, val_c) = c.export_csr().unwrap();
        assert_eq!(rp_c, [0, 1, 2, 3]);
        assert_eq!(col_c, [0, 1, 2]);
        for v in &val_c {
            assert!((v - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn iter_solver_cg_diagonal_3x3() {
        // Solve diag(2,2,2) · x = b, with b = [4, 6, 10]; expected x = [2, 3, 5].
        let val = [2.0_f64, 2.0, 2.0];
        let col: [sys::aoclsparse_int; 3] = [0, 1, 2];
        let rp: [sys::aoclsparse_int; 4] = [0, 1, 2, 3];
        let mat = SparseMatrix::<f64>::from_csr(IndexBase::Zero, 3, 3, &rp, &col, &val).unwrap();

        let descr = MatDescr::new().unwrap();
        unsafe {
            sys::aoclsparse_set_mat_type(
                descr.as_raw(),
                sys::aoclsparse_matrix_type__aoclsparse_matrix_type_symmetric,
            );
        }

        let b = [4.0_f64, 6.0, 10.0];
        let mut x = [0.0_f64; 3];
        let mut solver = IterSolver::<f64>::new().unwrap();
        solver.set_option("iterative method", "cg").unwrap();
        solver.set_option("cg rel tolerance", "1e-10").unwrap();
        solver.set_option("cg iteration limit", "200").unwrap();
        solver.solve(&mat, &descr, &b, &mut x).unwrap();
        assert!((x[0] - 2.0).abs() < 1e-6, "x[0] = {}", x[0]);
        assert!((x[1] - 3.0).abs() < 1e-6, "x[1] = {}", x[1]);
        assert!((x[2] - 5.0).abs() < 1e-6, "x[2] = {}", x[2]);
    }

    /// 4x4 CSR with two diagonal 2x2 blocks, `[[1,2],[3,4]]` and `[[5,6],[7,8]]`: asymmetric inside each block, so
    /// the in-block storage order shows in `bsr_val` (row-major 1,2,3,4 / column-major 1,3,2,4).
    #[test]
    fn csr2bsr_block_order_f64_and_f32() {
        let col: [sys::aoclsparse_int; 8] = [0, 1, 0, 1, 2, 3, 2, 3];
        let rowptr: [sys::aoclsparse_int; 5] = [0, 2, 4, 6, 8];
        let descr = MatDescr::new().unwrap();
        let mut bsr_rowptr = [0 as sys::aoclsparse_int; 3];
        let nnzb = csr2bsr_nnz(4, 4, &descr, &rowptr, &col, 2, &mut bsr_rowptr).unwrap();
        assert_eq!(nnzb, 2);
        assert_eq!(bsr_rowptr, [0, 1, 2]);

        let val64: Vec<f64> = (1..=8).map(f64::from).collect();
        let val32: Vec<f32> = (1..=8).map(|v| v as f32).collect();
        let row_major = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
        let col_major = [1.0, 3.0, 2.0, 4.0, 5.0, 7.0, 6.0, 8.0];
        for (order, want) in [(Order::RowMajor, row_major), (Order::ColMajor, col_major)] {
            let mut rp = bsr_rowptr; // `bsr_row_ptr` comes from the `csr2bsr_nnz` step
            let mut ci = [0 as sys::aoclsparse_int; 2];
            let mut bv = [0.0_f64; 8];
            csr2bsr_f64(
                4, 4, &descr, order, &val64, &rowptr, &col, 2, &mut bv, &mut rp, &mut ci,
            )
            .unwrap();
            assert_eq!((rp, ci), ([0, 1, 2], [0, 1]), "{order:?}");
            assert_eq!(bv, want, "f64 {order:?}");

            let mut rp = bsr_rowptr; // `bsr_row_ptr` comes from the `csr2bsr_nnz` step
            let mut ci = [0 as sys::aoclsparse_int; 2];
            let mut bv = [0.0_f32; 8];
            csr2bsr_f32(
                4, 4, &descr, order, &val32, &rowptr, &col, 2, &mut bv, &mut rp, &mut ci,
            )
            .unwrap();
            let want32: Vec<f32> = want.iter().map(|&v| v as f32).collect();
            assert_eq!(bv.to_vec(), want32, "f32 {order:?}");
        }
    }

    #[test]
    fn csr_to_dense_round_trip() {
        // 2×3 CSR: [[1,0,2],[0,3,0]] → val=[1,2,3], col=[0,2,1], rp=[0,2,3]
        let val = [1.0_f64, 2.0, 3.0];
        let col: [sys::aoclsparse_int; 3] = [0, 2, 1];
        let rp: [sys::aoclsparse_int; 3] = [0, 2, 3];
        let descr = MatDescr::new().unwrap();
        let mut dense = [0.0_f64; 6];
        csr_to_dense::<f64>(
            2,
            3,
            &descr,
            &val,
            &rp,
            &col,
            &mut dense,
            3,
            Order::RowMajor,
        )
        .unwrap();
        assert_eq!(dense, [1.0, 0.0, 2.0, 0.0, 3.0, 0.0]);
    }
}
