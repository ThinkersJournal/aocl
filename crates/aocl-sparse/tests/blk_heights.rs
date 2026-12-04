//! Guard-page cases for `blkcsrmv_f64` at block heights other than 4 (8 x 16 matrix, every buffer ends before a PAGE_NOACCESS
//! page). Heights 1, 2, 4: the converter builds them and the product matches the dense one. Heights 3, 5, 8, 16: the converter
//! refuses, and a hand-built one-block structure is refused by the library with `y` untouched. Windows only; Linux unmeasured.
#![cfg(windows)]
#![allow(
    clippy::type_complexity,
    clippy::too_many_arguments,
    reason = "test helpers mirror the long signatures of the wrappers under test"
)]
use aocl_sparse::*;
use aocl_sparse_sys as sys;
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

fn descr() -> MatDescr {
    let mut d = MatDescr::new().unwrap();
    d.set_type(MatType::General).unwrap();
    d.set_index_base(IndexBase::Zero).unwrap();
    d
}
const M: usize = 8;
const N: usize = 16;

/// Each buffer ends at a guard page. `h` rows per block; valid structure from the library's converter, or (converter refuses `h`)
/// a hand-built one-block structure that satisfies the wrapper's checks.
fn height(h: usize) {
    let dense: Vec<Vec<f64>> = (0..M)
        .map(|r| {
            (0..N)
                .map(|j| {
                    if (r * 7 + j * 3) % 5 == 0 {
                        1.0 + (r * N + j) as f64
                    } else {
                        0.0
                    }
                })
                .collect()
        })
        .collect();
    let (mut rp, mut ci, mut v) = (vec![0 as I], vec![], vec![]);
    for r in &dense {
        for (j, x) in r.iter().enumerate() {
            if *x != 0.0 {
                ci.push(j as I);
                v.push(*x);
            }
        }
        rp.push(ci.len() as I);
    }
    let (mut brp, mut bci, mut bv, mut masks) = (
        vec![0 as I; 256],
        vec![0 as I; 256],
        vec![0.0f64; 256],
        vec![0u8; 512],
    );
    let st = unsafe {
        sys::aoclsparse_csr2blkcsr(
            M as I,
            N as I,
            v.len() as I,
            rp.as_ptr(),
            ci.as_ptr(),
            v.as_ptr(),
            brp.as_mut_ptr(),
            bci.as_mut_ptr(),
            bv.as_mut_ptr(),
            masks.as_mut_ptr(),
            h as I,
            0,
        )
    };
    let built = st == 0;
    if !built {
        brp = vec![1; M + 1];
        brp[0] = 0;
        bci = vec![0];
        masks = vec![1u8; h];
        bv = vec![1.0; h];
    }
    let nb = brp[M] as usize;
    let nv = if built { v.len() } else { h };
    let x: Vec<f64> = (0..N).map(|j| 1.0 + j as f64 * 0.5).collect();
    let y0 = [0.25f64; M];
    at_guard(&masks, nb * h, |mk| {
        at_guard(&bv, nv, |bv| {
            at_guard(&bci, nb, |bc| {
                at_guard(&brp, M + 1, |bp| {
                    at_guard(&x, N, |x| {
                        at_guard(&y0, M, |y| {
                            let r = blkcsrmv_f64(
                                Trans::No,
                                1.0,
                                M,
                                N,
                                mk,
                                bv,
                                bc,
                                bp,
                                &descr(),
                                x,
                                0.0,
                                y,
                                h,
                            );
                            assert_eq!(built, matches!(h, 1 | 2 | 4), "h={h}: converter");
                            if built {
                                r.unwrap();
                                for (d, got) in dense.iter().zip(y.iter()) {
                                    let want: f64 = (0..N).map(|j| d[j] * x[j]).sum();
                                    assert!((got - want).abs() < 1e-9, "h={h}: {got} vs {want}");
                                }
                            } else {
                                assert!(r.is_err(), "h={h}: accepted");
                                assert_eq!(y, y0, "h={h}: y written");
                            }
                        })
                    })
                })
            })
        })
    });
}
#[test]
fn h1() {
    height(1);
}
#[test]
fn h2() {
    height(2);
}
#[test]
fn h3() {
    height(3);
}
#[test]
fn h4() {
    height(4);
}
#[test]
fn h5() {
    height(5);
}
#[test]
fn h8() {
    height(8);
}
#[test]
fn h16() {
    height(16);
}
