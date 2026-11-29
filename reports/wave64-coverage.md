# Wave64 coverage: remaining 2× pipes and paired classes

Date: 2026-11-29  
Branch: `perf/wave64-coverage`  
Tip base: `perf/wave64-froxel` @ `5a07fac0`  
Device: Apple M-series (arm64), Series S  
Baselines quoted (not re-measured): run **600** gpu **95.5**; run **830** pre-wave64 gpu **251** (loaded); structural gap host/console **1.62×** (`reports/gpu-structural-gap.md`)

## Verdict

| Claim | Status |
|---|---|
| Remaining 2.00× pipes ranked by frame-3807 wave volume | **CONFIRMED** |
| One-wave multi-D EXEC+ALU paired (drop 1-D froxel gate) | **CONFIRMED** |
| Multi-wave LDS-free ALU without atomics/masks paired | **CONFIRMED** |
| `v_cndmask` of a lane-mask SGPR un-pairable (named floor) | **CONFIRMED** (3 `split_wave` failures) |
| Multi-wave buffer/LDS atomics un-pairable (named floor) | **CONFIRMED** (heap append counts halve) |
| `split_wave` green; suite at 2-failure baseline; corpus 0 regressions | **CONFIRMED** |
| Whole-frame wave ratio falls toward 1.0 | **CONFIRMED** offline (**1.62 → 1.34**) |
| Warm `gpu` falls with the ratio | *see §Measure* |
| Present 320/320 | **ASSUMED** (compute-path; not re-hashed) |

## Remaining 2.00× ranking (frame 3807, FSPX wave64)

Capture `world-522` frame **3807**, host_sg from console tpg × groups; paired status from tip translate (`classify_paired`).

**Before this branch (post-froxel 1-D only):** whole-frame ratio **1.62** (quoted structural gap).

**After tip pairing:** host_sg **1,472,835 → 1,212,466**; console_waves **906,951**; ratio **1.62 → 1.34**.

### Unpaired wave64 host_sg by tpg (after tip)

| host_sg | tpg | notes |
|---:|---|---|
| 274 168 | 8×8×1 | mostly `v_cndmask` / LDS / cross-lane |
| 155 072 | 4×4×4 | mostly LDS + cndmask |
| 68 400 | 16×16×1 | multi-wave LDS / cndmask |
| 46 856 | 256×1×1 | multi-wave LDS/barrier |
| 44 608 | 64×1×1 | cndmask / cross-lane residue |
| 10 640 | 4×64×1 | LDS sibling class |

Wave32 volume (~337k host_sg) stays 1.00× and is not a tax.

### Top unpaired hashes (capture host_sg)

| hash | tpg | host_sg | why unpaired |
|---|---|---:|---|
| `0a8d3c21…` | 4×4×4 | 81 920 | LDS (`ds_`) |
| `6655a352…` | 256×1×1 | 65 280 | LDS + barrier |
| `5f8b2e3b…` | 64×1×1 | 28 800 | `v_cndmask` of masks |
| `5a9b8ff1…` | 8×8×1 | 28 800 | `v_cndmask` of masks |
| `7b30fab1…` | 8×8×1 | 28 800 | LDS + cross-lane |

## Classes paired this branch

| Commit | Class | Spot |
|---|---|---|
| `bd4f433c` | one-wave LDS-free EXEC+ALU, **any** group shape (was 1-D-only froxel) | `0428…` 8×8 64→32; `e09f…` 4×4×4 64→32 |
| `6ce39251` | document `v_cndmask` mask-join floor | — |
| `0ad543d7` | multi-wave LDS-free ALU, no atomics / mask-as-lane-data | `9b74…` 256→128 |
| `4261bc3d` | volume tests expect paired host `[32,1,1]` | fill asserts hold |

Prior (inherited): lockstep; LDS-free console_cf; froxel 1-D (`5a07fac0`).

## Named floors (honest GPU wave floor)

1. **`v_cndmask_b32` of a lane-mask SGPR** (`mask_lane_data`): enabling one-wave pairing through it failed three `split_wave` mask-join tests (`a_mask_of_the_lanes_leaving_a_loop_by_a_uniform_exit_holds_them`, `data_joined_into_a_mask_whose_lanes_write_it_again_in_an_else_is_not_needed`, `a_mask_moved_to_every_lane_before_a_branch_to_a_join_holds_their_lanes`). Stays on halves → **2.00×**.
2. **Buffer / LDS atomics** (`buffer_atomic*`, `ds_append` / `ds_consume`, …) in multi-wave groups: pairing halved append counts (`heap_tests::lanes_of_split_waves_that_swap_counts_at_once_all_append`). Excluded from the ALU-free clause.
3. **LDS without lockstep / sync path**: one-wave LDS uses halves or refuse; multi-wave LDS/barrier stays **2.00×** (dominant remaining fat volume with cndmask).
4. **Ballot-as-number** (`s_bcnt` etc.): sets `console_lanes` → halves unless lockstep/console_cf.

Residual after waves (quoted gpugap): ~1.7× encode/bandwidth even at ratio 1.0.

## Correctness gates

| Gate | Result |
|---|---|
| `cargo test -p victory-gpu 'split_wave_tests::'` | **84 ok** / 0 fail / 1 ignored |
| `cargo test -p victory-gpu` | **648 ok / 2 fail** (baseline mapping-list + revived covered copy) |
| Corpus vs `before-nopaired.tsv` | **0 REGRESSIONS**; newly translated **2**; output changed **213**; other-reason **3** |
| Present 320/320 | **ASSUMED** |

## Measure

### Offline wave ratio (frame 3807 capture) — CONFIRMED

| | host_sg | console_waves | ratio |
|---|---:|---:|---:|
| Before (quoted / recompute) | 1 472 835 | 906 951 | **1.62** |
| After tip pairing | 1 212 466 | 906 951 | **1.34** |

### Live run **982** (280s, arm64 `target-cov-game`, Series S)

- Last frame **3697** (world bind ramp at ~3352; not quiet-box 3807 class).
- Host tpg counts in `gpu passes:`: **32×1×1 = 10 753**, **128×1×1 = 688** (paired); residual **8×8×1 = 3 912**, **64×1×1 = 861**, **4×4×4 = 354** (floors).
- gpu during bind spike max **381**; not comparable to quiet-box **600** gpu **95.5**.

### Live run **983** (intended 420s)

Died at frame **1216** (~43s): `shader-prewarm` panic in `bitcode.rs:1175` then SIGTERM drain. No warm settle. Machine load was **~33** at start.

## Final line

**CONFIRMED** offline wave ratio **1.62 → 1.34**; live paired host `tpg` **32×1×1 / 128×1×1** on run 982; `split_wave` green; suite **648/2**; corpus **0 regressions**; floors named (`v_cndmask_b32` of a lane-mask SGPR; multi-wave buffer/LDS atomics; LDS without lockstep).  
**ASSUMED** present 320/320.  
**BLOCKED** quiet-box warm `gpu` vs quoted **600**/95.5: run 982 stopped at frame 3697 on the world bind ramp (gpu spike, not settled); run 983 aborted early (prewarm panic + SIGTERM) under load ~33.
