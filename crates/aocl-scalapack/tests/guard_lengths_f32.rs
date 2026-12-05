//! f32 / Complex32 copy of `guard_lengths.rs` (`ps*` and `pcgesv`; made from it by renaming; same sizes, single MPI rank, 1 x 1 grid,
//! `harness = false`). `<exe> --list` prints the cases, `<exe> --exact <name>` runs one. A short case passes one buffer ONE ELEMENT short at
//! the end of a committed page before a PAGE_NOACCESS page. Measured only with the length checks in place. Windows only; Linux unmeasured.
//! Needs the Intel MPI runtime on PATH.
#[cfg(windows)]
mod imp {
    use aocl_scalapack::*;
    use core::ffi::c_void;

    extern "system" {
        fn VirtualAlloc(addr: *mut c_void, size: usize, ty: u32, prot: u32) -> *mut c_void;
        fn VirtualProtect(addr: *mut c_void, size: usize, prot: u32, old: *mut u32) -> i32;
        fn VirtualFree(addr: *mut c_void, size: usize, ty: u32) -> i32;
    }
    const PAGE: usize = 4096;
    const N: usize = 4;
    const NB: usize = 2;

    /// `init[..n]` copied to the end of a committed page followed by a PAGE_NOACCESS page.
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

    /// Symmetric positive definite N x N, column-major.
    fn spd() -> Vec<f32> {
        (0..N * N)
            .map(|k| {
                let (i, j) = (k % N, k / N);
                if i == j {
                    10.0 + i as f32
                } else {
                    0.5 / (1.0 + (i as f32 - j as f32).abs())
                }
            })
            .collect()
    }
    fn bvec() -> Vec<f32> {
        vec![1.0, 2.0, 3.0, 4.0]
    }
    fn desc(g: &Grid, m: usize, n: usize) -> BlockCyclic {
        BlockCyclic::new(g, m, n, NB, NB.min(n), 0, 0, m.max(1)).unwrap()
    }

    type Out = Result<()>;
    type Case = (&'static str, fn() -> Out);

    fn lwork_of(f: impl Fn(&mut [f32], Int) -> Out) -> usize {
        let mut w = [0.0f32; 1];
        f(&mut w, -1).unwrap();
        w[0] as usize + 16
    }
    fn psgesv_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a, mut b, mut ip) = (spd(), bvec(), vec![0 as Int; 6]);
        psgesv(
            N,
            1,
            &mut a,
            1,
            1,
            &desc(&g, N, N),
            &mut ip,
            &mut b,
            1,
            1,
            &desc(&g, N, 1),
        )
    }
    fn psgesv_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut b, mut ip) = (bvec(), vec![0 as Int; 6]);
        at_guard(&spd(), N * N - 1, |a| {
            psgesv(
                N,
                1,
                a,
                1,
                1,
                &desc(&g, N, N),
                &mut ip,
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgesv_short_b() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a, mut ip) = (spd(), vec![0 as Int; 6]);
        at_guard(&bvec(), N - 1, |b| {
            psgesv(
                N,
                1,
                &mut a,
                1,
                1,
                &desc(&g, N, N),
                &mut ip,
                b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgesv_short_ipiv() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a, mut b) = (spd(), bvec());
        at_guard(&[0 as Int; 6], 5, |ip| {
            psgesv(
                N,
                1,
                &mut a,
                1,
                1,
                &desc(&g, N, N),
                ip,
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgesv_n_exceeds_desc() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut b = bvec();
        let mut ip = vec![0 as Int; 6];
        at_guard(&spd(), N * N, |a| {
            psgesv(
                N + 1,
                1,
                a,
                1,
                1,
                &desc(&g, N, N),
                &mut ip,
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgesv_ia_past_desc() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut b = bvec();
        let mut ip = vec![0 as Int; 6];
        at_guard(&spd(), N * N, |a| {
            psgesv(
                N,
                1,
                a,
                3,
                1,
                &desc(&g, N, N),
                &mut ip,
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgemm_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (a, b, mut c) = (spd(), spd(), spd());
        psgemm(
            Trans::No,
            Trans::No,
            N,
            N,
            N,
            1.0,
            &a,
            1,
            1,
            &desc(&g, N, N),
            &b,
            1,
            1,
            &desc(&g, N, N),
            0.0,
            &mut c,
            1,
            1,
            &desc(&g, N, N),
        )
    }
    fn psgemm_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (b, mut c) = (spd(), spd());
        at_guard(&spd(), N * N - 1, |a| {
            psgemm(
                Trans::No,
                Trans::No,
                N,
                N,
                N,
                1.0,
                a,
                1,
                1,
                &desc(&g, N, N),
                &b,
                1,
                1,
                &desc(&g, N, N),
                0.0,
                &mut c,
                1,
                1,
                &desc(&g, N, N),
            )
        })
    }
    fn psgemm_short_b() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (a, mut c) = (spd(), spd());
        at_guard(&spd(), N * N - 1, |b| {
            psgemm(
                Trans::No,
                Trans::No,
                N,
                N,
                N,
                1.0,
                &a,
                1,
                1,
                &desc(&g, N, N),
                b,
                1,
                1,
                &desc(&g, N, N),
                0.0,
                &mut c,
                1,
                1,
                &desc(&g, N, N),
            )
        })
    }
    fn psgemm_short_c() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (a, b) = (spd(), spd());
        at_guard(&spd(), N * N - 1, |c| {
            psgemm(
                Trans::No,
                Trans::No,
                N,
                N,
                N,
                1.0,
                &a,
                1,
                1,
                &desc(&g, N, N),
                &b,
                1,
                1,
                &desc(&g, N, N),
                0.0,
                c,
                1,
                1,
                &desc(&g, N, N),
            )
        })
    }
    fn psgemm_n_exceeds_desc() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (a, b) = (spd(), spd());
        at_guard(&spd(), N * N, |c| {
            psgemm(
                Trans::No,
                Trans::No,
                N,
                N + 1,
                N,
                1.0,
                &a,
                1,
                1,
                &desc(&g, N, N),
                &b,
                1,
                1,
                &desc(&g, N, N),
                0.0,
                c,
                1,
                1,
                &desc(&g, N, N),
            )
        })
    }
    fn pspotrf_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut a = spd();
        pspotrf(Uplo::Lower, N, &mut a, 1, 1, &desc(&g, N, N))
    }
    fn pspotrf_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        at_guard(&spd(), N * N - 1, |a| {
            pspotrf(Uplo::Lower, N, a, 1, 1, &desc(&g, N, N))
        })
    }
    fn pspotrf_n_exceeds_desc() -> Out {
        let g = Grid::new(1, 1).unwrap();
        at_guard(&spd(), N * N, |a| {
            pspotrf(Uplo::Lower, N + 1, a, 1, 1, &desc(&g, N, N))
        })
    }
    fn psgetrf_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a, mut ip) = (spd(), vec![0 as Int; 6]);
        psgetrf(N, N, &mut a, 1, 1, &desc(&g, N, N), &mut ip)
    }
    fn psgetrf_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut ip = vec![0 as Int; 6];
        at_guard(&spd(), N * N - 1, |a| {
            psgetrf(N, N, a, 1, 1, &desc(&g, N, N), &mut ip)
        })
    }
    fn psgetrf_short_ipiv() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut a = spd();
        at_guard(&[0 as Int; 6], 5, |ip| {
            psgetrf(N, N, &mut a, 1, 1, &desc(&g, N, N), ip)
        })
    }
    fn psgetrf_n_exceeds_desc() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut ip = vec![0 as Int; 6];
        at_guard(&spd(), N * N, |a| {
            psgetrf(N, N + 1, a, 1, 1, &desc(&g, N, N), &mut ip)
        })
    }
    fn psgetrs_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a, mut ip, mut b) = (spd(), vec![0 as Int; 6], bvec());
        psgetrf(N, N, &mut a, 1, 1, &desc(&g, N, N), &mut ip).unwrap();
        psgetrs(
            Trans::No,
            N,
            1,
            &a,
            1,
            1,
            &desc(&g, N, N),
            &ip,
            &mut b,
            1,
            1,
            &desc(&g, N, 1),
        )
    }
    fn psgetrs_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a0, mut ip0) = (spd(), vec![0 as Int; 6]);
        psgetrf(N, N, &mut a0, 1, 1, &desc(&g, N, N), &mut ip0).unwrap();
        let mut b = bvec();
        at_guard(&a0, N * N - 1, |a| {
            psgetrs(
                Trans::No,
                N,
                1,
                a,
                1,
                1,
                &desc(&g, N, N),
                &ip0,
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgetrs_short_b() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a0, mut ip0) = (spd(), vec![0 as Int; 6]);
        psgetrf(N, N, &mut a0, 1, 1, &desc(&g, N, N), &mut ip0).unwrap();
        at_guard(&bvec(), N - 1, |b| {
            psgetrs(
                Trans::No,
                N,
                1,
                &a0,
                1,
                1,
                &desc(&g, N, N),
                &ip0,
                b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn psgetrs_short_ipiv() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a0, mut ip0) = (spd(), vec![0 as Int; 6]);
        psgetrf(N, N, &mut a0, 1, 1, &desc(&g, N, N), &mut ip0).unwrap();
        let mut b = bvec();
        at_guard(&ip0, 5, |ip| {
            psgetrs(
                Trans::No,
                N,
                1,
                &a0,
                1,
                1,
                &desc(&g, N, N),
                ip,
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn pspotrs_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (mut a, mut b) = (spd(), bvec());
        pspotrf(Uplo::Lower, N, &mut a, 1, 1, &desc(&g, N, N)).unwrap();
        pspotrs(
            Uplo::Lower,
            N,
            1,
            &a,
            1,
            1,
            &desc(&g, N, N),
            &mut b,
            1,
            1,
            &desc(&g, N, 1),
        )
    }
    fn pspotrs_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut a0 = spd();
        pspotrf(Uplo::Lower, N, &mut a0, 1, 1, &desc(&g, N, N)).unwrap();
        let mut b = bvec();
        at_guard(&a0, N * N - 1, |a| {
            pspotrs(
                Uplo::Lower,
                N,
                1,
                a,
                1,
                1,
                &desc(&g, N, N),
                &mut b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn pspotrs_short_b() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let mut a0 = spd();
        pspotrf(Uplo::Lower, N, &mut a0, 1, 1, &desc(&g, N, N)).unwrap();
        at_guard(&bvec(), N - 1, |b| {
            pspotrs(
                Uplo::Lower,
                N,
                1,
                &a0,
                1,
                1,
                &desc(&g, N, N),
                b,
                1,
                1,
                &desc(&g, N, 1),
            )
        })
    }
    fn pssyev_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut wv, mut z) = (spd(), vec![0.0; N], vec![0.0; N * N]);
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                w,
                l,
            )
        });
        let (mut a, mut wv, mut z, mut w) = (spd(), vec![0.0; N], vec![0.0; N * N], vec![0.0; lw]);
        pssyev(
            EigCompute::ValuesAndVectors,
            Uplo::Lower,
            N,
            &mut a,
            1,
            1,
            &da,
            &mut wv,
            &mut z,
            1,
            1,
            &da,
            &mut w,
            lw as Int,
        )
    }
    fn pssyev_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut wv, mut z) = (spd(), vec![0.0; N], vec![0.0; N * N]);
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                w,
                l,
            )
        });
        let mut wv = vec![0.0; N];
        let mut z = vec![0.0; N * N];
        let mut w = vec![0.0; lw];
        at_guard(&spd(), N * N - 1, |a| {
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                &mut w,
                lw as Int,
            )
        })
    }
    fn pssyev_short_w() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut wv, mut z) = (spd(), vec![0.0; N], vec![0.0; N * N]);
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                w,
                l,
            )
        });
        let mut a = spd();
        let mut z = vec![0.0; N * N];
        let mut w = vec![0.0; lw];
        at_guard(&[0.0; N], N - 1, |x| {
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                x,
                &mut z,
                1,
                1,
                &da,
                &mut w,
                lw as Int,
            )
        })
    }
    fn pssyev_short_z() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut wv, mut z) = (spd(), vec![0.0; N], vec![0.0; N * N]);
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                w,
                l,
            )
        });
        let mut a = spd();
        let mut wv = vec![0.0; N];
        let mut w = vec![0.0; lw];
        at_guard(&[0.0; N * N], N * N - 1, |x| {
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                x,
                1,
                1,
                &da,
                &mut w,
                lw as Int,
            )
        })
    }
    fn pssyev_short_work() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut wv, mut z) = (spd(), vec![0.0; N], vec![0.0; N * N]);
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                w,
                l,
            )
        });
        let mut a = spd();
        let mut wv = vec![0.0; N];
        let mut z = vec![0.0; N * N];
        at_guard(&vec![0.0; lw], lw - 1, |x| {
            pssyev(
                EigCompute::ValuesAndVectors,
                Uplo::Lower,
                N,
                &mut a,
                1,
                1,
                &da,
                &mut wv,
                &mut z,
                1,
                1,
                &da,
                x,
                lw as Int,
            )
        })
    }
    fn psgels_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let db = desc(&g, N, 1);
        let lw = lwork_of(|w, l| {
            let (mut a, mut b) = (spd(), bvec());
            psgels(
                Trans::No,
                N,
                N,
                1,
                &mut a,
                1,
                1,
                &da,
                &mut b,
                1,
                1,
                &db,
                w,
                l,
            )
        });
        let (mut a, mut b, mut w) = (spd(), bvec(), vec![0.0; lw]);
        psgels(
            Trans::No,
            N,
            N,
            1,
            &mut a,
            1,
            1,
            &da,
            &mut b,
            1,
            1,
            &db,
            &mut w,
            lw as Int,
        )
    }
    fn psgels_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let db = desc(&g, N, 1);
        let lw = lwork_of(|w, l| {
            let (mut a, mut b) = (spd(), bvec());
            psgels(
                Trans::No,
                N,
                N,
                1,
                &mut a,
                1,
                1,
                &da,
                &mut b,
                1,
                1,
                &db,
                w,
                l,
            )
        });
        let (mut b, mut w) = (bvec(), vec![0.0; lw]);
        at_guard(&spd(), N * N - 1, |a| {
            psgels(
                Trans::No,
                N,
                N,
                1,
                a,
                1,
                1,
                &da,
                &mut b,
                1,
                1,
                &db,
                &mut w,
                lw as Int,
            )
        })
    }
    fn psgels_short_b() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let db = desc(&g, N, 1);
        let lw = lwork_of(|w, l| {
            let (mut a, mut b) = (spd(), bvec());
            psgels(
                Trans::No,
                N,
                N,
                1,
                &mut a,
                1,
                1,
                &da,
                &mut b,
                1,
                1,
                &db,
                w,
                l,
            )
        });
        let (mut a, mut w) = (spd(), vec![0.0; lw]);
        at_guard(&bvec(), N - 1, |b| {
            psgels(
                Trans::No,
                N,
                N,
                1,
                &mut a,
                1,
                1,
                &da,
                b,
                1,
                1,
                &db,
                &mut w,
                lw as Int,
            )
        })
    }
    fn psgels_short_work() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let db = desc(&g, N, 1);
        let lw = lwork_of(|w, l| {
            let (mut a, mut b) = (spd(), bvec());
            psgels(
                Trans::No,
                N,
                N,
                1,
                &mut a,
                1,
                1,
                &da,
                &mut b,
                1,
                1,
                &db,
                w,
                l,
            )
        });
        let (mut a, mut b) = (spd(), bvec());
        at_guard(&vec![0.0; lw], lw - 1, |w| {
            psgels(
                Trans::No,
                N,
                N,
                1,
                &mut a,
                1,
                1,
                &da,
                &mut b,
                1,
                1,
                &db,
                w,
                lw as Int,
            )
        })
    }
    fn psgeqrf_control() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut t) = (spd(), vec![0.0; N]);
            psgeqrf(N, N, &mut a, 1, 1, &da, &mut t, w, l)
        });
        let (mut a, mut t, mut w) = (spd(), vec![0.0; N], vec![0.0; lw]);
        psgeqrf(N, N, &mut a, 1, 1, &da, &mut t, &mut w, lw as Int)
    }
    fn psgeqrf_short_a() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut t) = (spd(), vec![0.0; N]);
            psgeqrf(N, N, &mut a, 1, 1, &da, &mut t, w, l)
        });
        let (mut t, mut w) = (vec![0.0; N], vec![0.0; lw]);
        at_guard(&spd(), N * N - 1, |a| {
            psgeqrf(N, N, a, 1, 1, &da, &mut t, &mut w, lw as Int)
        })
    }
    fn psgeqrf_short_tau() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut t) = (spd(), vec![0.0; N]);
            psgeqrf(N, N, &mut a, 1, 1, &da, &mut t, w, l)
        });
        let (mut a, mut w) = (spd(), vec![0.0; lw]);
        at_guard(&[0.0; N], N - 1, |t| {
            psgeqrf(N, N, &mut a, 1, 1, &da, t, &mut w, lw as Int)
        })
    }
    fn psgeqrf_short_work() -> Out {
        let g = Grid::new(1, 1).unwrap();
        let da = desc(&g, N, N);
        let lw = lwork_of(|w, l| {
            let (mut a, mut t) = (spd(), vec![0.0; N]);
            psgeqrf(N, N, &mut a, 1, 1, &da, &mut t, w, l)
        });
        let (mut a, mut t) = (spd(), vec![0.0; N]);
        at_guard(&vec![0.0; lw], lw - 1, |w| {
            psgeqrf(N, N, &mut a, 1, 1, &da, &mut t, w, lw as Int)
        })
    }

    fn zmat() -> Vec<[f32; 2]> {
        spd().iter().map(|&x| [x, 0.0]).collect()
    }
    fn zvec() -> Vec<[f32; 2]> {
        bvec().iter().map(|&x| [x, 1.0]).collect()
    }
    fn zsolve(a: &mut [[f32; 2]], ip: &mut [Int], b: &mut [[f32; 2]]) -> Out {
        let g = Grid::new(1, 1).unwrap();
        let (da, db) = (desc(&g, N, N), desc(&g, N, 1));
        pcgesv(N, 1, a, 1, 1, &da, ip, b, 1, 1, &db)
    }
    fn pcgesv_control() -> Out {
        zsolve(&mut zmat(), &mut [0 as Int; 6], &mut zvec())
    }
    fn pcgesv_short_a() -> Out {
        at_guard(&zmat(), N * N - 1, |a| {
            zsolve(a, &mut [0 as Int; 6], &mut zvec())
        })
    }
    fn pcgesv_short_b() -> Out {
        at_guard(&zvec(), N - 1, |b| {
            zsolve(&mut zmat(), &mut [0 as Int; 6], b)
        })
    }
    fn pcgesv_short_ipiv() -> Out {
        at_guard(&[0 as Int; 6], 5, |ip| zsolve(&mut zmat(), ip, &mut zvec()))
    }

    const CASES: &[Case] = &[
        ("psgesv_control", psgesv_control),
        ("psgesv_short_a", psgesv_short_a),
        ("psgesv_short_b", psgesv_short_b),
        ("psgesv_short_ipiv", psgesv_short_ipiv),
        ("psgesv_n_exceeds_desc", psgesv_n_exceeds_desc),
        ("psgesv_ia_past_desc", psgesv_ia_past_desc),
        ("psgemm_control", psgemm_control),
        ("psgemm_short_a", psgemm_short_a),
        ("psgemm_short_b", psgemm_short_b),
        ("psgemm_short_c", psgemm_short_c),
        ("psgemm_n_exceeds_desc", psgemm_n_exceeds_desc),
        ("pspotrf_control", pspotrf_control),
        ("pspotrf_short_a", pspotrf_short_a),
        ("pspotrf_n_exceeds_desc", pspotrf_n_exceeds_desc),
        ("psgetrf_control", psgetrf_control),
        ("psgetrf_short_a", psgetrf_short_a),
        ("psgetrf_short_ipiv", psgetrf_short_ipiv),
        ("psgetrf_n_exceeds_desc", psgetrf_n_exceeds_desc),
        ("psgetrs_control", psgetrs_control),
        ("psgetrs_short_a", psgetrs_short_a),
        ("psgetrs_short_b", psgetrs_short_b),
        ("psgetrs_short_ipiv", psgetrs_short_ipiv),
        ("pspotrs_control", pspotrs_control),
        ("pspotrs_short_a", pspotrs_short_a),
        ("pspotrs_short_b", pspotrs_short_b),
        ("pssyev_control", pssyev_control),
        ("pssyev_short_a", pssyev_short_a),
        ("pssyev_short_w", pssyev_short_w),
        ("pssyev_short_z", pssyev_short_z),
        ("pssyev_short_work", pssyev_short_work),
        ("psgels_control", psgels_control),
        ("psgels_short_a", psgels_short_a),
        ("psgels_short_b", psgels_short_b),
        ("psgels_short_work", psgels_short_work),
        ("psgeqrf_control", psgeqrf_control),
        ("psgeqrf_short_a", psgeqrf_short_a),
        ("psgeqrf_short_tau", psgeqrf_short_tau),
        ("psgeqrf_short_work", psgeqrf_short_work),
        ("pcgesv_control", pcgesv_control),
        ("pcgesv_short_a", pcgesv_short_a),
        ("pcgesv_short_b", pcgesv_short_b),
        ("pcgesv_short_ipiv", pcgesv_short_ipiv),
    ];

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--list") {
            for (n, _) in CASES {
                println!("{n}: test");
            }
            return;
        }
        let pos = args
            .iter()
            .position(|a| a == "--exact")
            .expect("--exact <name>");
        let name = &args[pos + 1];
        let (_, f) = CASES.iter().find(|(n, _)| n == name).expect("unknown case");
        let r = f();
        if name.ends_with("_control") {
            r.unwrap();
        } else {
            // every non-control case passes an argument the descriptor / lwork says is too small (or outside the matrix): refused before the call
            assert!(matches!(r, Err(Error::InvalidArgument(_))), "{name}: {r:?}");
        }
        blacs_exit(false);
    }
}

#[cfg(windows)]
fn main() {
    imp::main()
}

/// `harness = false` needs a `main` on every target; the cases are Windows-only (guard pages via VirtualAlloc).
#[cfg(not(windows))]
fn main() {}
