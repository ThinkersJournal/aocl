//! Sparse creators validate array lengths: `create_csc_*` / `create_tcsr_*` for the four element types, 3 x 3 diagonal, every array
//! ending before a PAGE_NOACCESS page. Exact lengths are accepted; one element short, or a pointer array that is inconsistent, is
//! `InvalidArgument`. One process per test shows each case alone. Windows only; Linux unmeasured.
#![cfg(windows)]
#![allow(
    clippy::type_complexity,
    clippy::too_many_arguments,
    reason = "test helpers mirror the long signatures of the wrappers under test"
)]
use aocl_sparse::*;
use core::ffi::c_void;

extern "system" {
    fn VirtualAlloc(addr: *mut c_void, size: usize, ty: u32, prot: u32) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, prot: u32, old: *mut u32) -> i32;
    fn VirtualFree(addr: *mut c_void, size: usize, ty: u32) -> i32;
}
const PAGE: usize = 4096;
type I = i32;

/// Run `f` with a COPY of `src[..n]` that ENDS at a committed page, the next page being PAGE_NOACCESS.
fn at_guard<T: Copy, R>(src: &[T], n: usize, f: impl FnOnce(&mut [T]) -> R) -> R {
    assert!(n <= src.len() && n * core::mem::size_of::<T>() <= PAGE);
    unsafe {
        let base = VirtualAlloc(core::ptr::null_mut(), 2 * PAGE, 0x3000, 0x04);
        assert!(!base.is_null());
        let mut old = 0u32;
        assert_ne!(
            VirtualProtect(
                (base as *mut u8).add(PAGE) as *mut c_void,
                PAGE,
                0x01,
                &mut old
            ),
            0
        );
        let start = (base as *mut u8).add(PAGE - n * core::mem::size_of::<T>()) as *mut T;
        let s = core::slice::from_raw_parts_mut(start, n);
        s.copy_from_slice(&src[..n]);
        let r = f(s);
        VirtualFree(base, 0, 0x8000);
        r
    }
}

const P: [I; 4] = [0, 1, 2, 3];
const C: [I; 3] = [0, 1, 2];

fn refused<R>(r: Result<R>) {
    assert!(matches!(r.map(|_| ()), Err(Error::InvalidArgument(_))));
}

macro_rules! creators {
    ($m:ident, $t:ty, $csc:path, $tcsr:path, $one:expr) => {
        mod $m {
            use super::*;
            fn csc(nnz: usize, cp: &[I], ri: &[I], vl: usize) -> Result<()> {
                let v: [$t; 3] = [$one; 3];
                at_guard(cp, cp.len(), |cp| {
                    at_guard(ri, ri.len(), |ri| {
                        at_guard(&v, vl, |v| {
                            $csc(IndexBase::Zero, 3, 3, nnz, cp, ri, v).map(|_| ())
                        })
                    })
                })
            }
            fn tcsr(nnz: usize, p: [&[I]; 2], c: [&[I]; 2], vl: [usize; 2]) -> Result<()> {
                let v: [$t; 3] = [$one; 3];
                at_guard(p[0], p[0].len(), |pl| {
                    at_guard(p[1], p[1].len(), |pu| {
                        at_guard(c[0], c[0].len(), |cl| {
                            at_guard(c[1], c[1].len(), |cu| {
                                at_guard(&v, vl[0], |a| {
                                    at_guard(&v, vl[1], |b| {
                                        $tcsr(IndexBase::Zero, 3, 3, nnz, pl, pu, cl, cu, a, b)
                                            .map(|_| ())
                                    })
                                })
                            })
                        })
                    })
                })
            }
            #[test]
            fn exact_lengths_are_accepted() {
                csc(3, &P, &C, 3).unwrap();
                tcsr(3, [&P, &P], [&C, &C], [3, 3]).unwrap();
            }
            #[test]
            fn csc_short_pointer_array() {
                refused(csc(3, &P[..3], &C, 3));
            }
            #[test]
            fn csc_short_index_array() {
                refused(csc(3, &P, &C[..2], 3));
            }
            #[test]
            fn csc_short_value_array() {
                refused(csc(3, &P, &C, 2));
            }
            #[test]
            fn csc_inconsistent_pointers() {
                refused(csc(3, &[0, 1000, 1000, 3], &C, 3));
                refused(csc(3, &[0, 1, 2, 1000], &C, 3));
                refused(csc(1000, &P, &C, 3));
            }
            #[test]
            fn tcsr_short_pointer_arrays() {
                refused(tcsr(3, [&P[..3], &P], [&C, &C], [3, 3]));
                refused(tcsr(3, [&P, &P[..3]], [&C, &C], [3, 3]));
            }
            #[test]
            fn tcsr_short_index_arrays() {
                refused(tcsr(3, [&P, &P], [&C[..2], &C], [3, 3]));
                refused(tcsr(3, [&P, &P], [&C, &C[..2]], [3, 3]));
            }
            #[test]
            fn tcsr_short_value_arrays() {
                refused(tcsr(3, [&P, &P], [&C, &C], [2, 3]));
                refused(tcsr(3, [&P, &P], [&C, &C], [3, 2]));
            }
            #[test]
            fn tcsr_inconsistent_pointers() {
                refused(tcsr(3, [&[0, 1000, 1000, 3], &P], [&C, &C], [3, 3]));
                refused(tcsr(3, [&P, &[0, 1, 2, 1000]], [&C, &C], [3, 3]));
            }
            #[test]
            fn tcsr_oversized_nnz_does_not_fault() {
                assert!(tcsr(1000, [&P, &P], [&C, &C], [3, 3]).is_err());
            }
        }
    };
}
creators!(real64, f64, create_csc_f64, create_tcsr_f64, 1.0);
creators!(real32, f32, create_csc_f32, create_tcsr_f32, 1.0);
creators!(
    complex64,
    Complex64,
    complex::create_csc_c64,
    complex::create_tcsr_c64,
    Complex64::new(1.0, 0.0)
);
creators!(
    complex32,
    Complex32,
    complex::create_csc_c32,
    complex::create_tcsr_c32,
    Complex32::new(1.0, 0.0)
);
