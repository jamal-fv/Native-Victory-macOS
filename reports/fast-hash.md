# Fast change-detection hash

Branch: `perf/fast-hash` (from `perf/load-intro`). Offline only; no game run.

## Uses (unchanged roles)

| Path | Hash | Role |
|---|---|---|
| `ContentHash` / `ContentHasher` in `native/textures.rs` | change detection | `Tracked::last`, `Watch::seen`, probe samples, scanner, `Job::read` skip, GPU copy-back gate |
| `placed_key` | BLAKE3 | cache / identity key — **unchanged** |
| Shader / DXIL / pipeline keys (`shader_cache`, `pipeline`, `prewarm`, `native/shaders`) | BLAKE3 | cache keys — **unchanged** |
| Wine `texture.rs` subresource `Last::hashes` | BLAKE3 | change detection on the Rosetta path — **unchanged** |

No consumer re-checks bytes on a hash match (`Job::read` skip, `scan_round` dirty, probe/`last`, copy-back). Collision contract is the same 128-bit fingerprint as before; TRACE `by_hash` only groups stats.

## Cause

The prior `ContentHash` mixed one little-endian `u64` at a time with a loop-carried `lo`/`hi` dependency. That is fine under Rosetta (no AVX2 to emulate) but on native arm64 it was far below BLAKE3’s NEON path in the published bench.

Published problem line (`reports/load-intro.md`, cargo test / unoptimized workspace crate, blake3 dep at `opt-level = 2`):

```
hash bench 16 MiB × 8: content=346 MiB/s blake3=1828 MiB/s
```

This session’s before remeasure (same profile): content=246 MiB/s blake3=1829 MiB/s.

## Change

Replace the scalar mixer with a four-lane multiply-shift over 32-byte stripes (XXH64-shaped primes, no new crate). Chunked `update` still matches a whole-buffer hash. Pinned test digests updated. BLAKE3 cache keys left alone.

## Rates (native arm64)

### Cargo test profile (workspace unoptimized; matches the published line)

| Buffer | Before content | After content | After blake3 |
|---|---:|---:|---:|
| fill 1 MiB × 128 | (scaled / not re-swept) | 770 | 2056 |
| fill 4 MiB × 32 | | 789 | 2058 |
| fill 16 MiB × 8 | **246** (was 346 in load-intro) | **788** | 2052 |
| fill 64 MiB × 2 | | 766 | 1970 |
| rand 16 MiB × 8 | | 714 | 1962 |

Debug still understates workspace code vs the opt-2 blake3 dep; useful only as a continuity check with the prior report line.

### Release (what the load / texture sync pay)

| Buffer | Before content (−O3 scalar) | After content (`cargo test --release`) | blake3 (same run) |
|---|---:|---:|---:|
| fill 1 MiB × 128 | 4668 | **15201** | 1936 |
| fill 4 MiB × 32 | 4674 | **15147** | 1942 |
| fill 16 MiB × 8 | 4676 | **15081** | 1970 |
| fill 64 MiB × 2 | 4665 | **15121** | 1967 |
| rand 16 MiB × 8 | 4670 | **15170** | 1949 |

After / before ≈ **3.2×** on the prior ContentHash; after / blake3 ≈ **7.7×**.

## Prediction (110 MiB staging; load hash share)

At the new release rate (~15 080 MiB/s): **110 MiB ≈ 7.3 ms**.

At the prior release ContentHash (~4 670 MiB/s): 110 MiB ≈ 23.6 ms.

At the published problem rate (346 MiB/s cargo-test ContentHash): 110 MiB ≈ 318 ms; at 788 MiB/s after (same profile) ≈ 140 ms.

If the load window’s **34%** hashing term was paid at the old ContentHash rate that the problem line measured, the hash share scales by old/new rate:

- vs release before→after: 34% × (4670/15081) ≈ **10.5%** of that window
- vs published 346→release 15081: 34% × (346/15081) ≈ **0.8%** (mixes profiles; upper-bound cut if the title was somehow on the slow path)

Live load TRACE not taken here (offline rule).

## Confirm (offline)

```bash
export PATH="$(rustup run 1.98.1 rustc --print sysroot)/bin:$PATH"
cargo test -p victory-gpu -p victory-platform
cargo test -p victory-gpu --lib content_hash --release -- --nocapture
```

## Verdict

- **CONFIRMED**
  - `content_hash_*` tests green; release bench ~15 GB/s content vs ~1.95 GB/s blake3.
  - `cargo test -p victory-gpu -p victory-platform`: victory-gpu 607 passed / 15 ignored; victory-platform 12 + 10 passed.
- **ASSUMED**
  - Live load / texture-sync hash ms and the 34% share move with the release rates above (no game run).
- **BLOCKED**
  - none for this cut.
