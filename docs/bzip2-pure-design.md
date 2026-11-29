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

## 6. Fuzz run (2026-11-29, Windows; evidence, NOT proof)
libFuzzer + AddressSanitizer (nightly, `cargo-fuzz` 0.13.2) through the safe `decompress(Codec::Bzip2, ..)` entry with `bzip2-pure`; byte 0 of each input picks `dst_len` from 0 / 1 / 300 / 4096 / 65536 / 1 MiB. One core, below-normal priority. Seeds: 24 valid streams (the 27 of section 5 minus the three 1 MiB ones, dropped because they ran at 2 execs/s) + the 3 crash-flip streams; inputs capped at 200,000 bytes; sha256 of the seeds kept with the run.
- Run 1: 488,476 executions (about 41 min, 200/s), stopped by one *timeout*: a 118-byte input that libFuzzer timed at 12 s against its 10 s limit on the busy box. Replayed alone: 5-8 ms in a release build, 0.5 s under ASan, returns `Err` (invalid data); a valid seed takes 76 us. Reading: not a hang; a CPU amplification of about 100x per input byte, bounded by the 900k block size and by `dst_len`, plus scheduler stalls on a contended core.
- Run 2 (timeout raised to 60 s, same corpus): 1,003,326 executions in 7,204 s (139/s), 0 crashes, 0 out-of-memory, 0 timeouts; 2 slow-unit files (libFuzzer saves a unit that looks slow; slowest stall seen 15 s): replayed alone, a 36-byte input takes 0.15 ms (`Err`, invalid data) and a 70-byte input takes 6 ms (`Err`, "longer than dst_len": a 70-byte stream that wants more than 1 MiB is refused at the bound). Final coverage 1,283 features / 3,801 ft, corpus 431 units; peak RSS 354 MB.
- Total: 1,491,802 executions: 1 timeout report (run 1: the 118-byte input; 12 s under load at the fuzz harness; replay 5-8 ms unsanitized, about 0.5 s under ASan: about 100x CPU amplification relative to input size, bounded, returns `Err`), 2 slow-unit files (replays above), 0 crashes, 0 OOMs, 0 reproducible hangs. Budget stated: 2 h 41 min of one niced core. Zero findings in a stated budget is evidence, not proof: it does not cover Linux, inputs over 200 kB, or the `unsafe` code of `libbz2-rs-sys`, which is not audited.
- Artifacts (not in the repo): `C:/Projects/.lane-state/aocl-bzip2-fuzz/fuzz` (harness `fuzz_targets/decode.rs`, `replay.rs`, `seed-corpus.sha256`, `artifacts/`, logs). sha256: run-1 timeout `8cb19435ee2ab0dcd6a2d06b69b7646cc37f043a8d1d69814d6a7042da97efed`; run-2 slow units `004d9fae056466bfd42106891bdf0c3b73a62ceac2d9bd4dc21b704328ad7b8a`, `2345184d06da5e9ff3394136bd35e76e266145dc0c088bbf74584702a7fe56fe`.
- Default stays OFF (PM ruled). This run is the evidence a later ON decision would start from; it does not by itself justify ON.
- **What an attacker gets:** a 118-byte input that costs about 5-8 ms of release CPU (0.5 s under ASan), against 76 us for a valid stream of similar size: a DoS-shaped property of the decoder (CPU roughly 100x the input size, bounded by the block size and `dst_len`). Callers decoding untrusted bzip2 should bound input sizes and `dst_len` and run the decode under a timeout.
