//! CMAC known answers (NIST SP 800-38B examples; RFC 4493 for the 16-byte key) and the `AesKeyLen` / key length pairing.
use aocl_crypto::mac::{AesKeyLen, Mac, MacKind};

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

const KEY16: &str = "2b7e151628aed2a6abf7158809cf4f3c";
const KEY24: &str = "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b";
const KEY32: &str = "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4";
const BLOCK: &str = "6bc1bee22e409f96e93d7e117393172a";

fn tag(k: AesKeyLen, key: &str, msg: &str) -> Vec<u8> {
    let mut m = Mac::new(MacKind::Cmac(k), &unhex(key)).unwrap();
    m.update(&unhex(msg)).unwrap();
    m.finalize().unwrap()
}

#[test]
fn bits128_known_answers() {
    assert_eq!(
        tag(AesKeyLen::Bits128, KEY16, ""),
        unhex("bb1d6929e95937287fa37d129b756746")
    );
    assert_eq!(
        tag(AesKeyLen::Bits128, KEY16, BLOCK),
        unhex("070a16b46b4d4144f79bdd9dd04a287c")
    );
}

#[test]
fn bits192_known_answers() {
    assert_eq!(
        tag(AesKeyLen::Bits192, KEY24, ""),
        unhex("d17ddf46adaacde531cac483de7a9367")
    );
    assert_eq!(
        tag(AesKeyLen::Bits192, KEY24, BLOCK),
        unhex("9e99a7bf31e710900662f65e617c5184")
    );
}

#[test]
fn bits256_known_answers() {
    assert_eq!(
        tag(AesKeyLen::Bits256, KEY32, ""),
        unhex("028962f61b7bf89efc6b551f4667d983")
    );
    assert_eq!(
        tag(AesKeyLen::Bits256, KEY32, BLOCK),
        unhex("28a7023f452e8f82bd4bf28d8c37c35c")
    );
}

#[test]
fn only_the_requested_key_length_is_accepted() {
    for (k, want) in [
        (AesKeyLen::Bits128, 16),
        (AesKeyLen::Bits192, 24),
        (AesKeyLen::Bits256, 32),
    ] {
        for n in 0..=33 {
            let ok = Mac::new(MacKind::Cmac(k), &vec![7u8; n]).is_ok();
            assert_eq!(ok, n == want, "{k:?} with a {n}-byte key");
        }
    }
}
