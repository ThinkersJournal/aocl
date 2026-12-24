//! AES-SIV: every documented key size (32, 48 and 64 bytes) works, output is deterministic, the library reads only the key
//! buffer it is given, and the RFC 5297 appendix A.1 vector is reproduced.
use aocl_crypto::aead::{Aead, Mode};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn hx(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A 16-byte IV argument computed from `seed` (the library requires one; SIV output does not depend on it).
fn iv_arg(seed: u8) -> [u8; 16] {
    core::array::from_fn(|i| (i as u8).wrapping_mul(seed | 1))
}

/// Encrypt `pt` with associated data `ad`; returns `(tag, ciphertext)` as hex.
fn siv(key: &[u8], iv: &[u8], ad: &[u8], pt: &[u8]) -> Result<(String, String), aocl_error::Error> {
    let mut a = Aead::new(Mode::AesSiv, key, iv)?;
    a.set_aad(ad)?;
    let mut ct = vec![0u8; pt.len()];
    a.encrypt(pt, &mut ct)?;
    let mut t = [0u8; 16];
    a.get_tag(&mut t)?;
    Ok((hx(&t), hx(&ct)))
}

/// RFC 5297 appendix A.1 (AES-128-SIV, 32-byte key). The 16-byte IV argument is required by the library and does not
/// change the SIV output.
#[test]
fn rfc5297_a1() {
    let key = hex("fffefdfcfbfaf9f8f7f6f5f4f3f2f1f0f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff");
    let ad = hex("101112131415161718191a1b1c1d1e1f2021222324252627");
    let pt = hex("112233445566778899aabbccddee");
    for iv in [iv_arg(1), iv_arg(31)] {
        let (t, c) = siv(&key, &iv, &ad, &pt).unwrap();
        assert_eq!(t, "85632d07c6e8f37f950acd320a2ecc93");
        assert_eq!(c, "40c02b9690c4dc04daef7f6afe5c");
    }
}

#[test]
fn key_sizes_32_48_64_are_deterministic() {
    for n in [32usize, 48, 64] {
        let key: Vec<u8> = (0..n as u8).collect();
        let a = siv(&key, &iv_arg(9), b"hdr", &[3u8; 40]).unwrap();
        let b = siv(&key, &iv_arg(9), b"hdr", &[3u8; 40]).unwrap();
        assert_eq!(a, b, "key length {n}");
    }
}

#[test]
fn other_key_lengths_are_refused() {
    for n in [0usize, 16, 31, 33, 47, 63, 65] {
        let key = vec![1u8; n];
        assert!(
            matches!(
                siv(&key, &iv_arg(9), b"", &[3u8; 8]),
                Err(aocl_error::Error::InvalidArgument(_))
            ),
            "key length {n}"
        );
    }
}

#[cfg(windows)]
mod guard {
    use core::ffi::c_void;
    extern "system" {
        fn VirtualAlloc(a: *mut c_void, s: usize, t: u32, p: u32) -> *mut c_void;
        fn VirtualProtect(a: *mut c_void, s: usize, p: u32, o: *mut u32) -> i32;
    }
    const PAGE: usize = 4096;
    /// A copy of `src` ending at a committed page that is followed by a PAGE_NOACCESS page.
    pub fn at_guard(src: &[u8]) -> &'static mut [u8] {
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
            let s =
                core::slice::from_raw_parts_mut((base as *mut u8).add(PAGE - src.len()), src.len());
            s.copy_from_slice(src);
            s
        }
    }
}

/// Keys of every size, each ending exactly at a no-access page: the session uses only the bytes it was given.
#[cfg(windows)]
#[test]
fn key_buffer_is_read_only_to_its_length() {
    for n in [32usize, 48, 64] {
        let key = guard::at_guard(&vec![0x42u8; n]);
        siv(key, &iv_arg(9), b"hdr", &[3u8; 40]).unwrap();
    }
}
