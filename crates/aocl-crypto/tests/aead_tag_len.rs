//! The AEAD tag length is checked.
use aocl_crypto::aead::{Aead, Mode};
use aocl_error::Error;

const KEY: [u8; 32] = [7; 32];
const NONCE: [u8; 12] = [9; 12];
const DATA: [u8; 32] = [3; 32];

fn sealed(mode: Mode) -> (Vec<u8>, Vec<u8>) {
    let mut e = Aead::new(mode, &KEY, &NONCE).unwrap();
    let mut ct = vec![0u8; DATA.len()];
    e.encrypt(&DATA, &mut ct).unwrap();
    let mut tag = vec![0u8; mode.default_tag_len()];
    e.get_tag(&mut tag).unwrap();
    (ct, tag)
}

#[test]
fn aead_tag_length_is_checked_on_verify() {
    for mode in [Mode::AesGcm, Mode::AesCcm, Mode::ChaCha20Poly1305] {
        let (ct, tag) = sealed(mode);
        let open = |t: &[u8]| {
            let mut d = Aead::new(mode, &KEY, &NONCE).unwrap();
            d.verify_and_decrypt(&ct, &mut vec![0u8; ct.len()], t)
        };
        open(&tag).unwrap();
        for n in (0..tag.len()).chain([tag.len() + 1]) {
            let mut t = tag.clone();
            t.resize(n, 0);
            assert!(
                matches!(open(&t), Err(Error::InvalidArgument(_))),
                "{mode:?} tag of {n}"
            );
        }
    }
}

#[test]
fn aead_tag_length_is_checked_on_get_tag() {
    for mode in [Mode::AesGcm, Mode::AesCcm, Mode::ChaCha20Poly1305] {
        let mut e = Aead::new(mode, &KEY, &NONCE).unwrap();
        e.encrypt(&DATA, &mut [0u8; 32]).unwrap();
        let full = mode.default_tag_len();
        for n in (0..full).chain([full + 1]) {
            let mut buf = [0xAAu8; 32];
            assert!(
                matches!(e.get_tag(&mut buf[..n]), Err(Error::InvalidArgument(_))),
                "{mode:?} buffer of {n}"
            );
            assert_eq!(buf, [0xAA; 32], "{mode:?} buffer of {n} was written");
        }
        e.get_tag(&mut vec![0u8; full]).unwrap();
    }
}

#[test]
fn aead_tag_length_follows_new_ccm() {
    let mut e = Aead::new_ccm(&KEY, &NONCE, 32, 8).unwrap();
    e.encrypt(&DATA, &mut [0u8; 32]).unwrap();
    assert!(matches!(
        e.get_tag(&mut [0u8; 12]),
        Err(Error::InvalidArgument(_))
    ));
    e.get_tag(&mut [0u8; 8]).unwrap();
}

#[test]
fn new_ccm_validates_tag_len() {
    for n in (0..=18).chain([32, usize::MAX]) {
        let got = Aead::new_ccm(&KEY, &NONCE, 32, n);
        if (4..=16).contains(&n) && n % 2 == 0 {
            assert!(got.is_ok(), "tag_len {n}");
        } else {
            assert!(matches!(got, Err(Error::InvalidArgument(_))), "tag_len {n}");
        }
    }
}
