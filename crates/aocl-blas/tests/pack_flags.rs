//! Guard-page cases for `?gemm_pack` / `?gemm_compute` beyond `pack_lengths.rs`: both layouts, both transposes, and each operand
//! packed (`CblasPacked`) or not. Every buffer ends before a PAGE_NOACCESS page. Exact lengths must give the naive product; a
//! packed buffer one element short must be refused. Windows only; Linux unmeasured.
#![cfg(windows)]
use aocl_blas::*;
use core::ffi::c_void;

extern "system" {
    fn VirtualAlloc(addr: *mut c_void, size: usize, ty: u32, prot: u32) -> *mut c_void;
    fn VirtualProtect(addr: *mut c_void, size: usize, prot: u32, old: *mut u32) -> i32;
    fn VirtualFree(addr: *mut c_void, size: usize, ty: u32) -> i32;
}
const PAGE: usize = 4096;
fn at_guard<T: Copy, R>(init: &[T], n: usize, f: impl FnOnce(&mut [T]) -> R) -> R {
    assert!(n <= init.len() && n * core::mem::size_of::<T>() <= PAGE);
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
        for (i, v) in init.iter().take(n).enumerate() {
            start.add(i).write(*v);
        }
        let r = f(core::slice::from_raw_parts_mut(start, n));
        VirtualFree(base, 0, 0x8000);
        r
    }
}
const M: usize = 6;
const N: usize = 5;
const K: usize = 4;
const NO: i32 = 111;
const T: i32 = 112;
const PACKED: i32 = 151;

macro_rules! flags {
    ($name:ident, $t:ty, $size:ident, $pack:ident, $compute:ident) => {
        #[test]
        fn $name() {
            let av = |i: usize, p: usize| (1 + i * K + p) as $t;
            let bv = |p: usize, j: usize| ((p * N + j) % 7) as $t - 2.0;
            for layout in [Layout::RowMajor, Layout::ColMajor] {
                for (ta, tb) in [(false, false), (true, false), (false, true), (true, true)] {
                    // stored shape of A is (r, c); `row` says whether rows are contiguous
                    let row = matches!(layout, Layout::RowMajor);
                    let store = |r: usize, c: usize, f: &dyn Fn(usize, usize) -> $t| {
                        let mut v = vec![0 as $t; r * c];
                        for i in 0..r {
                            for j in 0..c {
                                v[if row { i * c + j } else { j * r + i }] = f(i, j);
                            }
                        }
                        (v, if row { c } else { r })
                    };
                    let (a, lda) = if ta {
                        store(K, M, &|p, i| av(i, p))
                    } else {
                        store(M, K, &av)
                    };
                    let (b, ldb) = if tb {
                        store(N, K, &|j, p| bv(p, j))
                    } else {
                        store(K, N, &bv)
                    };
                    let ldc = if row { N } else { M };
                    for (pa, pb) in [(false, false), (true, false), (false, true), (true, true)] {
                        let tag = format!("row={row} ta={ta} tb={tb} pa={pa} pb={pb}");
                        let op = |id,
                                  trans: bool,
                                  src: &[$t],
                                  ld: usize,
                                  packed: bool|
                         -> (Vec<$t>, i32) {
                            if !packed {
                                return (src.to_vec(), if trans { T } else { NO });
                            }
                            let len = $size(id, M, N, K).div_ceil(core::mem::size_of::<$t>());
                            let tr = if trans { Trans::T } else { Trans::No };
                            let zero = vec![0 as $t; len];
                            let out = at_guard(src, src.len(), |s| {
                                at_guard(&zero, len, |d| {
                                    $pack(layout, id, tr, M, N, K, 1.0, s, ld, d).unwrap();
                                    d.to_vec()
                                })
                            });
                            (out, PACKED)
                        };
                        let (oa, fa) = op(PackId::A, ta, &a, lda, pa);
                        let (ob, fb) = op(PackId::B, tb, &b, ldb, pb);
                        let zero = [0 as $t; M * N];
                        let run = |la: usize, lb: usize| {
                            at_guard(&oa, la, |a| {
                                at_guard(&ob, lb, |b| {
                                    at_guard(&zero, M * N, |c| {
                                        $compute(
                                            layout, fa, fb, M, N, K, a, lda, b, ldb, 0.0, c, ldc,
                                        )
                                        .map(|()| c.to_vec())
                                    })
                                })
                            })
                        };
                        let c = run(oa.len(), ob.len()).unwrap();
                        for i in 0..M {
                            for j in 0..N {
                                let want: $t = (0..K).map(|p| av(i, p) * bv(p, j)).sum();
                                let got = c[if row { i * N + j } else { j * M + i }];
                                assert_eq!(got, want, "{tag} ({i},{j})");
                            }
                        }
                        if pa {
                            assert!(
                                run(oa.len() - 1, ob.len()).is_err(),
                                "{tag}: short packed A"
                            );
                        }
                        if pb {
                            assert!(
                                run(oa.len(), ob.len() - 1).is_err(),
                                "{tag}: short packed B"
                            );
                        }
                    }
                }
            }
        }
    };
}
flags!(
    flags_f64,
    f64,
    dgemm_pack_get_size,
    dgemm_pack,
    dgemm_compute
);
flags!(
    flags_f32,
    f32,
    sgemm_pack_get_size,
    sgemm_pack,
    sgemm_compute
);
