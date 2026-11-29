# `bzip2-pure` design note (aocl-compression; read 2026-11-29 from crates.io and the downloaded .crate files)

**Problem.** `decompress(Codec::Bzip2, ..)` is refused since 0.5.0 (AOCL's decoder faults on 3 of 218 single-bit flips; see `tests/bzip2_upstream_defect.rs`). Valid streams can only be decoded through the `unsafe` `decompress_bzip2_trusted`.

## 1. Decoder candidates (crates.io read 2026-11-29; unsafe = `grep -o unsafe src`, a crude count, not geiger)
| crate | newest | licence | updated | unsafe / src lines | notes |
|---|---|---|---|---|---|
| `bzip2` (backend `libbz2-rs-sys`, its default feature) | 0.6.1 | MIT OR Apache-2.0 | 2025-10-16 | 18 / 1,585 | safe `Read`/`Write` + `Decompress` API; only normal dependency by default is `libbz2-rs-sys` |
| `libbz2-rs-sys` | 0.2.7 | `bzip2-1.0.6` (BSD-style, Seward) | 2026-11-19 | 142 / 7,316 | c2rust-derived port of bzip2 1.0.6, `#![no_std]` + alloc, Trifecta Tech Foundation, 59M downloads |
| `bzip2-rs` | 0.1.2 | MIT/Apache-2.0 | 2021-02-16 | not read | unmaintained 5 years: rejected |
| `bzip3` | 0.13.1 | LGPL-3.0 | | | different format, LGPL: rejected |

**Choice: depend on `bzip2` 0.6 (pure-Rust default backend), optional.** A dependency, nothing vendored, so no copied third-party file; the one new licence text (`bzip2-1.0.6`, requires the notice kept) goes into `THIRD-PARTY-NOTICES.md` and `deny.toml` as a per-crate exception for `libbz2-rs-sys`, not a global allow. Both versions are the newest on crates.io (CireSnave's rule). The 142 unsafe sites are the cost: the safe API is only as safe as that port, so **section 3's sweep is the evidence, not the crate's reputation.**

## 2. Feature design
- `bzip2-pure = ["dep:bzip2"]` on `aocl-compression`. With it, `decompress(Codec::Bzip2, src, dst_len)` decodes with `bzip2::Decompress` into a `dst_len`-bounded buffer (output cap = `dst_len`: a bomb cannot exceed the caller's size; over-long input stream returns `Err`, not truncation). Without it: unchanged refusal, message gains "or enable feature `bzip2-pure`".
- AOCL's bzip2 *encoder* is untouched; `decompress_bzip2_trusted` stays (AOCL path).
- README first paragraph: "0.5.0 regression restored with feature `bzip2-pure`"; the README ships in the crate, so claims go there, not only in the CHANGELOG.

## 3. Tests (red first: written and run failing before the feature code)
1. Round-trip corpus: N streams made by the AOCL encoder (empty, 1 B, runs, random, 1 MiB; levels 1-9); pure decode byte-equal to input AND to AOCL's own trusted decode of the same bytes (second method).
2. The 3 repro streams (byte 22 bit 0, 23 bit 7, 31 bit 0) through the pure decoder: `Err` or valid output, no fault; count printed (n=3), in-process (no child needed); the positive control (the same bytes fault AOCL's decoder) is the existing `tests/bzip2_upstream_defect.rs`.
3. Sweep: for the 109-byte stream, all 872 single-bit flips (the AOCL defect was measured on the 218 flips of bits 0 and 7) and truncation at every byte 0..len: no panic, no fault; plus a bounded-output check.

## 4. Default: recommend **OFF** for the first release
ON restores decode for everyone but adds 2 crates (~8.9k lines, 160 unsafe sites by the crude count) to every build and changes the default behaviour of a safe call; OFF is purely additive (a patch/minor, not Breaking). Flip to ON in the next minor if section 3 is clean and CireSnave prefers it. **CireSnave/PM decide; this is the question.**

## 5. Result (2026-11-29, Windows, AOCL 6.0.68; Linux unmeasured)
`tests/bzip2_pure.rs`, 6 tests. Red first: 3 failed on the refusal (round-trip, truncation, bound) before the body; the other 3 passed vacuously then (an error satisfies them), so only the 3 red ones prove the feature changed behaviour. After: 6 of 6 pass. 27 round-trips equal to input and to AOCL's trusted decode; the 3 faulting flips -> `Err` (invalid data), no fault; 872 flips -> 20 Ok / 852 Err, no panic; all 109 truncations Err; `dst_len` 299 and 0 -> Err. `clippy -D warnings` clean with and without the feature; existing 13 + 4 compression tests pass without it.
NOT measured: Linux; inputs above 1 MiB; the 142 `unsafe` sites inside `libbz2-rs-sys` (the sweep above is the evidence, not an audit).
