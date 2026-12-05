//! Multi-dimensional transforms and plans: a size whose element or byte count does not fit must be refused.
use aocl_fft::*;

// 2^22 * 2^22 * 2^20 = 2^64.
const BIG: (usize, usize, usize) = (1 << 22, 1 << 22, 1 << 20);

macro_rules! sizes {
    ($m:ident, $t:ty, $plan:ident, $d2:ident, $d3:ident) => {
        mod $m {
            use super::*;
            fn refused<T: std::fmt::Debug>(r: Result<T>) {
                assert!(matches!(r, Err(Error::InvalidArgument(_))), "{r:?}");
            }
            #[test]
            fn small_controls() {
                let mut d: Vec<[$t; 2]> = vec![[0.0; 2]; 8];
                $d3(Direction::Forward, 2, 2, 2, &mut d).unwrap();
                $d2(Direction::Forward, 2, 4, &mut d).unwrap();
                $plan::dft_3d(2, 2, 2, Direction::Forward).unwrap();
                $plan::dft_2d(2, 4, Direction::Forward).unwrap();
            }
            #[test]
            fn in_place_3d() {
                refused($d3(Direction::Forward, BIG.0, BIG.1, BIG.2, &mut []));
            }
            #[test]
            fn plan_3d() {
                refused($plan::dft_3d(BIG.0, BIG.1, BIG.2, Direction::Forward));
            }
            #[test]
            fn plan_2d() {
                refused($plan::dft_2d(1 << 30, 1 << 30, Direction::Forward));
            }
        }
    };
}
sizes!(f64_, f64, Plan, dft_2d_inplace, dft_3d_inplace);
sizes!(f32_, f32, PlanF32, dft_2d_inplace_f32, dft_3d_inplace_f32);
