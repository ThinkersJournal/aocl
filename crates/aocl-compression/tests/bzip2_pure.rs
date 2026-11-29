//! `bzip2-pure`: the safe `decompress(Codec::Bzip2, ..)` decodes with a pure-Rust decoder (`bzip2` 0.6, backend `libbz2-rs-sys`).
//! Written red first (run without the feature body: every test failed on the refusal). Evidence for the feature's safety is section 3 of
//! `docs/bzip2-pure-design.md`: round-trips against two decoders, the 3 streams that fault AOCL's decoder, every bit flip, every truncation.
#![cfg(feature = "bzip2-pure")]
use aocl_compression::*;

const STREAM_HEX: &str = "425a683531415926535907348c3300000060007ffffff820007051a1a0000004529a4f4651a6268c1a9de0970c86f4a8c4c1c14c44c871125513c8f884d1283384c81f6a6c31507407513718a29b0977d13a4be826e3384e01b13a21d21da126cd8fe2ee48a70a1200e6918660";

fn stream() -> Vec<u8> {
    (0..STREAM_HEX.len() / 2)
        .map(|i| u8::from_str_radix(&STREAM_HEX[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}
fn data() -> Vec<u8> {
    (0..300u32).map(|i| (i % 7 + (i / 40) * 3) as u8).collect()
}
fn corpus() -> Vec<Vec<u8>> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = |n: usize| -> Vec<u8> {
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect()
    };
    vec![
        vec![],
        vec![7],
        vec![0; 100_000],
        b"abcabcabc".repeat(5000),
        data(),
        rnd(1),
        rnd(255),
        rnd(4096),
        rnd(1 << 20),
    ]
}

#[test]
fn valid_streams_round_trip_and_match_aocl_decoder() {
    let mut n = 0;
    for d in corpus() {
        for level in [1, 5, 9] {
            let z = compress(Codec::Bzip2, &d, level).unwrap();
            let got = decompress(Codec::Bzip2, &z, d.len()).unwrap();
            assert_eq!(got, d, "len {} level {level}", d.len());
            // second method: AOCL's own decoder on the same bytes (valid stream: trusted entry is sound)
            // SAFETY: `z` was produced by `compress` just above.
            let aocl = unsafe { decompress_bzip2_trusted(&z, d.len()) }.unwrap();
            assert_eq!(got, aocl);
            n += 1;
        }
    }
    println!("round-trips: {n}");
}

#[test]
fn the_three_streams_that_fault_aocl_return_without_fault() {
    for (byte, bit) in [(22usize, 0u8), (23, 7), (31, 0)] {
        let mut s = stream();
        s[byte] ^= 1 << bit;
        let r = decompress(Codec::Bzip2, &s, 300);
        println!("flip {byte}:{bit} -> {:?}", r.as_ref().map(|v| v.len()));
        if let Ok(v) = r {
            assert!(v.len() <= 300);
        }
    }
}

#[test]
fn every_single_bit_flip_returns_without_panic_and_within_bound() {
    let s = stream();
    let (mut ok, mut err) = (0, 0);
    for byte in 0..s.len() {
        for bit in 0..8 {
            let mut f = s.clone();
            f[byte] ^= 1 << bit;
            match decompress(Codec::Bzip2, &f, 300) {
                Ok(v) => {
                    assert!(v.len() <= 300);
                    ok += 1;
                }
                Err(_) => err += 1,
            }
        }
    }
    println!("flips: {} ok {ok} err {err}", s.len() * 8);
    assert_eq!(ok + err, s.len() * 8);
}

#[test]
fn every_truncation_is_an_error() {
    let s = stream();
    for len in 0..s.len() {
        assert!(
            decompress(Codec::Bzip2, &s[..len], 300).is_err(),
            "len {len}"
        );
    }
    assert_eq!(decompress(Codec::Bzip2, &s, 300).unwrap(), data());
}

#[test]
fn output_larger_than_dst_len_is_an_error_not_a_truncation() {
    let s = stream();
    assert!(decompress(Codec::Bzip2, &s, 299).is_err());
    assert!(decompress(Codec::Bzip2, &s, 0).is_err());
    // a bigger bound is fine and the result is trimmed to the real length
    assert_eq!(decompress(Codec::Bzip2, &s, 4096).unwrap(), data());
}

#[test]
fn garbage_and_empty_input_are_errors() {
    assert!(decompress(Codec::Bzip2, &[], 10).is_err());
    assert!(decompress(Codec::Bzip2, b"not a bzip2 stream at all", 10).is_err());
}
