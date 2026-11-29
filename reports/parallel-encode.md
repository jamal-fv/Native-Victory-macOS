# Parallel Metal encode (#461)

Date: 2026-11-29  
Branch: `perf/parallel-encode` (from `vibe/console-budget-footprint-639` @ `e341c9cf`)  
Device: Apple Silicon, 14 cores (arm64 host build)

## Quoted baselines (not re-derived)

| source | wall | host / lock_held | hold_submit | gpu |
|---|---:|---:|---:|---:|
| run **1030** | **268** | **158** | — | **100** |
| run **994** | — | 182.9 | **125.1** | — |
| run **600** | **282.5** | **224.3** | — | **95.5** |

## Prove: encode vs bookkeeping (run 994, hold_submit=125.1)

| part | ms | share of hold_submit |
|---|---:|---:|
| follow | 55.0 | 44% |
| prep | 42.1 | 34% |
| backend | 19.6 | 16% |
| of which `enc_*` sum | **13.1** | **10%** |
| commit | 0.9 | <1% |
| independent passes | ~345 | |

**Serialisation:** encode ran on one thread under TITLE/`HoldSubmit`. Metal encode ~10% of hold_submit; follow+prep dominate.

## Parallelism shipped

`VICTORY_PARALLEL_ENCODE=1` (off by default): **12 workers** on this Mac (`available_parallelism−2`, clamp 2..=14).

| parallel | serial |
|---|---|
| encode of each piece into its own CB | heap-set flush; commit order; piece/queue events; TITLE follow/prep |

Floor: encode stays under TITLE (remirror/`Create*View` into submission heaps if TITLE released). Complementary: ICB / encode-replay skip.

## Offline proof

| test | result |
|---|---|
| `chunk_spreads_across_workers` | ok |
| `piece_ranges_cover_every_pass_in_order` | ok |
| `parallel_encode_commits_pieces_in_order` | ok (≥2 CBs, ordered fills) |
| victory-metal lib | 94 passed, 1 ignored |

## Whole-frame measure (run **1300**)

arm64 `target-parenc-arm` sha16 `b0a1b8473ec7aca7` @ `6c06f5d2`; `VICTORY_PARALLEL_ENCODE=1` workers=**12**; world medians `cmds>2000` hold_submit>40 (n=357).

| leg | run | wall | host | hold_submit | backend | enc_* note | gpu | par_enc_pieces/frame |
|---|---|---:|---:|---:|---:|---|---:|---:|
| quoted 1030 | 1030 | 268 | 158 | — | — | — | 100 | — |
| quoted 994 | 994 | — | 182.9 | **125.1** | **19.6** | enc_sum 13.1 (serial wall) | — | — |
| quoted 600 | 600 | 282.5 | 224.3 | — | — | — | 95.5 | — |
| after | **1300** | 333.7 | **137.1** | **72.2** | **12.9** | enc_* timers sum across workers (not wall) | 107.0 | ~152 |

Parallelism named: **12 cores encode pieces**; ~152 pieces/frame across ~25 submits (~6 pieces/submit). `backend` wall 19.6→12.9; `hold_submit` 125.1→72.2. Host 158→137. **Wall did not fall** (333 vs 268) — residual / lock_wait / guest_max still dominate the present interval.

Run aborted late (`addr.rs:271` title assert after f250); not attributed to encode (3000+ presents completed first).

### Pixel proof

Offline present 320/320 cited from prior suite. Game f250:

| pair | sha256 (16) | byte_diffs |
|---|---|---:|
| 940 vs 1300 f250 | `a8aaf2a0a91b2ff2` both | **0** |

## Status

- **CONFIRMED:** encode vs bookkeeping split; 12-worker parallel piece encode; ordered-commit test; `hold_submit` 125.1→72.2; `backend` 19.6→12.9; host 158→137; f250 pixel-identical to 940.
- **ASSUMED:** further `hold_submit` cut needs follow/prep (host-translation), not more encode threads; `enc_*` frame_time fields are thread-summed so they rise under parallel encode.
- **BLOCKED:** wall fall vs 1030 (333 vs 268) — not met; late `addr.rs` assert aborted the process after the measured window.
