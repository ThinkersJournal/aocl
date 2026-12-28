//! Array-form (vector) AOCL-LibM entry points: `amd_vrda_*` (f64) and `amd_vrsa_*` (f32).
//!
//! Each function takes input and output slices of equal length and returns
//! `Error::InvalidArgument` on a length mismatch or a length above `c_int::MAX`;
//! nothing reaches the library in either case. The sys declarations come from the
//! AOCL API Guide (see `aocl-math-sys`).
//!
//! Edge inputs (NaN, infinities, signed zero, out-of-domain values) behave as the
//! linked AOCL-LibM does; these wrappers do not check or change them.

use crate::sys;
use crate::{Error, Result};

fn len_of(n: usize, what: &str) -> Result<std::os::raw::c_int> {
    std::os::raw::c_int::try_from(n)
        .map_err(|_| Error::InvalidArgument(format!("{what}: length {n} exceeds c_int::MAX")))
}

fn same(name: &str, lens: &[usize]) -> Result<std::os::raw::c_int> {
    if lens.iter().any(|&l| l != lens[0]) {
        return Err(Error::InvalidArgument(format!(
            "{name}: slice lengths differ: {lens:?}"
        )));
    }
    len_of(lens[0], name)
}

macro_rules! unary {
    ($($(#[$m:meta])* $name:ident: $t:ty => $sys:ident;)*) => {$(
        $(#[$m])*
        pub fn $name(src: &[$t], dst: &mut [$t]) -> Result<()> {
            let n = same(stringify!($name), &[src.len(), dst.len()])?;
            // SAFETY: both slices are valid for `n` elements (lengths checked equal, n <= c_int::MAX).
            unsafe { sys::$sys(n, src.as_ptr(), dst.as_mut_ptr()) };
            Ok(())
        }
    )*};
}

macro_rules! binary {
    ($($(#[$m:meta])* $name:ident: $t:ty => $sys:ident;)*) => {$(
        $(#[$m])*
        pub fn $name(lhs: &[$t], rhs: &[$t], dst: &mut [$t]) -> Result<()> {
            let n = same(stringify!($name), &[lhs.len(), rhs.len(), dst.len()])?;
            // SAFETY: all three slices are valid for `n` elements.
            unsafe { sys::$sys(n, lhs.as_ptr(), rhs.as_ptr(), dst.as_mut_ptr()) };
            Ok(())
        }
    )*};
}

unary! {
    /// `dst[i] = sin(src[i])`.
    sin: f64 => amd_vrda_sin;
    /// `dst[i] = sinf(src[i])`.
    sinf: f32 => amd_vrsa_sinf;
    /// `dst[i] = cos(src[i])`.
    cos: f64 => amd_vrda_cos;
    /// `dst[i] = cosf(src[i])`.
    cosf: f32 => amd_vrsa_cosf;
    /// `dst[i] = tan(src[i])`.
    tan: f64 => amd_vrda_tan;
    /// `dst[i] = tanf(src[i])`.
    tanf: f32 => amd_vrsa_tanf;
    /// `dst[i] = tanh(src[i])`.
    tanh: f64 => amd_vrda_tanh;
    /// `dst[i] = tanhf(src[i])`.
    tanhf: f32 => amd_vrsa_tanhf;
    /// `dst[i] = exp(src[i])`.
    exp: f64 => amd_vrda_exp;
    /// `dst[i] = expf(src[i])`.
    expf: f32 => amd_vrsa_expf;
    /// `dst[i] = exp2(src[i])`.
    exp2: f64 => amd_vrda_exp2;
    /// `dst[i] = exp2f(src[i])`.
    exp2f: f32 => amd_vrsa_exp2f;
    /// `dst[i] = log(src[i])`.
    log: f64 => amd_vrda_log;
    /// `dst[i] = logf(src[i])`.
    logf: f32 => amd_vrsa_logf;
    /// `dst[i] = log2(src[i])`.
    log2: f64 => amd_vrda_log2;
    /// `dst[i] = log2f(src[i])`.
    log2f: f32 => amd_vrsa_log2f;
    /// `dst[i] = sqrt(src[i])`.
    sqrt: f64 => amd_vrda_sqrt;
    /// `dst[i] = sqrtf(src[i])`.
    sqrtf: f32 => amd_vrsa_sqrtf;
    /// `dst[i] = erf(src[i])`.
    erf: f64 => amd_vrda_erf;
    /// `dst[i] = erff(src[i])`.
    erff: f32 => amd_vrsa_erff;
    /// `dst[i] = log10(src[i])`.
    log10: f64 => amd_vrda_log10;
    /// `dst[i] = log10f(src[i])`.
    log10f: f32 => amd_vrsa_log10f;
    /// `dst[i] = log1p(src[i])`.
    log1p: f64 => amd_vrda_log1p;
    /// `dst[i] = log1pf(src[i])`.
    log1pf: f32 => amd_vrsa_log1pf;
    /// `dst[i] = expm1(src[i])`.
    expm1: f64 => amd_vrda_expm1;
    /// `dst[i] = expm1f(src[i])`.
    expm1f: f32 => amd_vrsa_expm1f;
    /// `dst[i] = exp10(src[i])`.
    exp10: f64 => amd_vrda_exp10;
    /// `dst[i] = exp10f(src[i])`.
    exp10f: f32 => amd_vrsa_exp10f;
    /// `dst[i] = cbrt(src[i])`.
    cbrt: f64 => amd_vrda_cbrt;
    /// `dst[i] = cbrtf(src[i])`.
    cbrtf: f32 => amd_vrsa_cbrtf;
    /// `dst[i] = acos(src[i])`.
    acos: f64 => amd_vrda_acos;
    /// `dst[i] = acosf(src[i])`.
    acosf: f32 => amd_vrsa_acosf;
    /// `dst[i] = asin(src[i])`.
    asin: f64 => amd_vrda_asin;
    /// `dst[i] = asinf(src[i])`.
    asinf: f32 => amd_vrsa_asinf;
    /// `dst[i] = atan(src[i])`.
    atan: f64 => amd_vrda_atan;
    /// `dst[i] = atanf(src[i])`.
    atanf: f32 => amd_vrsa_atanf;
    /// `dst[i] = cosh(src[i])`.
    cosh: f64 => amd_vrda_cosh;
    /// `dst[i] = coshf(src[i])`.
    coshf: f32 => amd_vrsa_coshf;
    /// `dst[i] = erfc(src[i])`.
    erfc: f64 => amd_vrda_erfc;
    /// `dst[i] = erfcf(src[i])`.
    erfcf: f32 => amd_vrsa_erfcf;
    /// `dst[i] = fabs(src[i])`.
    fabs: f64 => amd_vrda_fabs;
    /// `dst[i] = fabsf(src[i])`.
    fabsf: f32 => amd_vrsa_fabsf;
    /// `dst[i] = round(src[i])`.
    round: f64 => amd_vrda_round;
    /// `dst[i] = roundf(src[i])`.
    roundf: f32 => amd_vrsa_roundf;
    /// `dst[i] = erfinv(src[i])` (double precision only in AOCL-LibM).
    erfinv: f64 => amd_vrda_erfinv;
    /// `dst[i] = erfcinv(src[i])` (double precision only in AOCL-LibM).
    erfcinv: f64 => amd_vrda_erfcinv;
    /// `dst[i] = cdfnorm(src[i])` (double precision only in AOCL-LibM).
    cdfnorm: f64 => amd_vrda_cdfnorm;
    /// `dst[i] = cdfnorminv(src[i])` (double precision only in AOCL-LibM).
    cdfnorminv: f64 => amd_vrda_cdfnorminv;
}

binary! {
    /// `dst[i] = lhs[i] + rhs[i]`.
    add: f64 => amd_vrda_add;
    /// `dst[i] = lhs[i] + rhs[i]` (single precision).
    addf: f32 => amd_vrsa_addf;
    /// `dst[i] = lhs[i] * rhs[i]`.
    mul: f64 => amd_vrda_mul;
    /// `dst[i] = lhs[i] * rhs[i]` (single precision).
    mulf: f32 => amd_vrsa_mulf;
    /// `dst[i] = div(lhs[i], rhs[i])`.
    div: f64 => amd_vrda_div;
    /// Single-precision `div`.
    divf: f32 => amd_vrsa_divf;
    /// `dst[i] = fmin(lhs[i], rhs[i])`.
    fmin: f64 => amd_vrda_fmin;
    /// Single-precision `fmin`.
    fminf: f32 => amd_vrsa_fminf;
    /// `dst[i] = lhs[i] - rhs[i]`.
    sub: f64 => amd_vrda_sub;
    /// Single-precision `sub`.
    subf: f32 => amd_vrsa_subf;
    /// `dst[i] = lhs[i].powf(rhs[i])`.
    pow: f64 => amd_vrda_pow;
    /// Single-precision `pow`.
    powf: f32 => amd_vrsa_powf;
    /// `dst[i] = fmax(lhs[i], rhs[i])`.
    fmax: f64 => amd_vrda_fmax;
    /// Single-precision `fmax`.
    fmaxf: f32 => amd_vrsa_fmaxf;
}

/// `sin[i] = sin(src[i])` and `cos[i] = cos(src[i])` in one call.
pub fn sincos(src: &[f64], sin: &mut [f64], cos: &mut [f64]) -> Result<()> {
    let n = same("sincos", &[src.len(), sin.len(), cos.len()])?;
    // SAFETY: all three slices are valid for `n` elements, and the two outputs cannot alias.
    unsafe { sys::amd_vrda_sincos(n, src.as_ptr(), sin.as_mut_ptr(), cos.as_mut_ptr()) };
    Ok(())
}

/// `dst[i] = src[i].powf(y)` for one exponent `y`.
pub fn powx(src: &[f64], y: f64, dst: &mut [f64]) -> Result<()> {
    let n = same("powx", &[src.len(), dst.len()])?;
    // SAFETY: both slices are valid for `n` elements.
    unsafe { sys::amd_vrda_powx(n, src.as_ptr(), y, dst.as_mut_ptr()) };
    Ok(())
}

/// Linear fraction: `dst[i] = (scx * x[i] + shx) / (scy * y[i] + shy)`.
#[allow(clippy::too_many_arguments)]
pub fn linearfrac(
    x: &[f64],
    y: &[f64],
    scx: f64,
    shx: f64,
    scy: f64,
    shy: f64,
    dst: &mut [f64],
) -> Result<()> {
    let n = same("linearfrac", &[x.len(), y.len(), dst.len()])?;
    // SAFETY: all three slices are valid for `n` elements.
    unsafe {
        sys::amd_vrda_linearfrac(
            n,
            x.as_ptr(),
            y.as_ptr(),
            scx,
            shx,
            scy,
            shy,
            dst.as_mut_ptr(),
        )
    };
    Ok(())
}

/// `sin[i] = sin(src[i])` and `cos[i] = cos(src[i])` in one call.
pub fn sincosf(src: &[f32], sin: &mut [f32], cos: &mut [f32]) -> Result<()> {
    let n = same("sincosf", &[src.len(), sin.len(), cos.len()])?;
    // SAFETY: all three slices are valid for `n` elements, and the two outputs cannot alias.
    unsafe { sys::amd_vrsa_sincosf(n, src.as_ptr(), sin.as_mut_ptr(), cos.as_mut_ptr()) };
    Ok(())
}

/// `dst[i] = src[i].powf(y)` for one exponent `y`.
pub fn powxf(src: &[f32], y: f32, dst: &mut [f32]) -> Result<()> {
    let n = same("powxf", &[src.len(), dst.len()])?;
    // SAFETY: both slices are valid for `n` elements.
    unsafe { sys::amd_vrsa_powxf(n, src.as_ptr(), y, dst.as_mut_ptr()) };
    Ok(())
}

/// Linear fraction: `dst[i] = (scx * x[i] + shx) / (scy * y[i] + shy)`.
#[allow(clippy::too_many_arguments)]
pub fn linearfracf(
    x: &[f32],
    y: &[f32],
    scx: f32,
    shx: f32,
    scy: f32,
    shy: f32,
    dst: &mut [f32],
) -> Result<()> {
    let n = same("linearfracf", &[x.len(), y.len(), dst.len()])?;
    // SAFETY: all three slices are valid for `n` elements.
    unsafe {
        sys::amd_vrsa_linearfracf(
            n,
            x.as_ptr(),
            y.as_ptr(),
            scx,
            shx,
            scy,
            shy,
            dst.as_mut_ptr(),
        )
    };
    Ok(())
}
