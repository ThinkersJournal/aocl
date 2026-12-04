//! `csr2ell_*` / `csr2dia_*`: the padded-width argument must be large enough for the matrix.
use aocl_sparse::*;

macro_rules! widths {
    ($m:ident, $t:ty, $ell:ident, $dia:ident) => {
        mod $m {
            use super::*;
            // 8 x 8: row 0 holds all 8 columns, the other rows their diagonal entry (8 diagonals: offsets 0..=7).
            fn csr() -> (Vec<i32>, Vec<i32>, Vec<$t>) {
                let mut ptr = vec![0i32, 8];
                let mut col: Vec<i32> = (0..8).collect();
                for r in 1..8 {
                    col.push(r);
                    ptr.push(col.len() as i32);
                }
                let val = vec![1.0; col.len()];
                (ptr, col, val)
            }
            fn ell(width: usize) -> Result<()> {
                let (p, c, v) = csr();
                let d = MatDescr::new().unwrap();
                let (mut ci, mut cv) = (vec![0i32; 8 * width], vec![0.0; 8 * width]);
                $ell(8, &d, &p, &c, &v, &mut ci, &mut cv, width)
            }
            fn dia(num: usize) -> Result<()> {
                let (p, c, v) = csr();
                let d = MatDescr::new().unwrap();
                let (mut off, mut dv) = (vec![0i32; num], vec![0.0; 8 * num]);
                $dia(8, 8, &d, &p, &c, &v, num, &mut off, &mut dv)
            }
            #[test]
            fn ell_exact_width() {
                ell(8).unwrap();
            }
            #[test]
            fn ell_narrow_width_is_refused() {
                let r = ell(7);
                assert!(matches!(r, Err(Error::InvalidArgument(_))), "{r:?}");
            }
            #[test]
            fn dia_exact_count() {
                dia(8).unwrap();
            }
            #[test]
            fn dia_low_count_is_refused() {
                let r = dia(7);
                assert!(matches!(r, Err(Error::InvalidArgument(_))), "{r:?}");
            }
        }
    };
}
widths!(f64_, f64, csr2ell_f64, csr2dia_f64);
widths!(f32_, f32, csr2ell_f32, csr2dia_f32);
