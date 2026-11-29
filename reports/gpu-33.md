# GPU under 33 ms: clock-held cost, wave tax, occupancy

Date: 2026-11-29  
Branch: `perf/gpu-33` @ prep-ahead tip + wave-ops cherry-picks  
Binary: `target-gpu33-arm/aarch64-apple-darwin/release/victory` arm64  
Device: Apple M3 Max

## Quoted baselines (not re-measured)

| source | gpu | idle_frac | notes |
|---|---:|---:|---|
| **1030** | — | — | hung held-not-submitted |
| **600** | 95.5 | — | quiet-box class |
| **wmodel** | — | — | wave ratio **1.27** |
| **gpueff 994→1010** | 111.9→**101.7** | 0.80→**0.65** | fat CBs; burst tax **5.5–8.4×** cold |

## Commits (this branch)

| commit | class |
|---|---|
| cherry `bd4f433c`…`62f11bd2` | wave pairing (acyclic cndmask, multi-wave ALU, ds_append) onto prep-ahead |
| `fcda51a2` | lock EXEC-narrow LDS unpaired floor (test) |
| `b13af228` | occupancy probe uses **host** PSV0 threads |

## 1. Clock-held GPU cost — CONFIRMED (probe)

`victory-metal --efficiency` (warm GPU):

| pattern | gpu_ms med | tax |
|---|---:|---:|
| continuous | **5.270** | 1.00× |
| burst + 1.8 ms gap | 15.531 | **2.95×** |
| burst queued | 5.367 | 1.02× |
| short-CB + gap | 3.141 | **3.88×** |

Queued ≈ continuous → inflation is gaps/DVFS. Cold gpueff tax **5.5–8.4×** is the full-downclock bound.

**Implied quiet-box no-idle `gpu` from 1010 (101.7, wave ~1.34):**

| | estimate |
|---|---:|
| warm tax 2.95× | **≈ 34.5 ms** |
| × wave 1.27/1.34 | **≈ 32.7 ms** |
| cold tax 5.5× | ≈ 18.5 ms |
| wave → 1.0 @ warm | ≈ 25.7 ms |

Real no-idle cost at today’s wave ratio sits **on the 33 ms bar**.

### Live feed (clock not held)

| run | result |
|---|---|
| **1040** prep-ahead lead | idle_frac **0.28**, gpu med **226** (worse than 1010) — gaps shrink, busy `gpu` does not |
| **1220** paired tip | **SIGSEGV** in MSC `SimplifyCFG` on first-bind `bd7e11bf` (paired DXIL) |
| **1230** `VICTORY_NO_PAIRED_WAVES=1` | past `bd7e11bf`; died ~111s mid-load (no quiet-box settle; no IPS) |

Quiet-box live `gpu` **BLOCKED**. Clock-held number is the probe estimate above.

## 2. Wave tax — CONFIRMED 1.27

Frame 3807 × classify-ops: host_sg **1 153 138** / console **906 951** = **1.27**.

| hash | host | paired? | floor |
|---|---|---|---|
| `5a9b8ff1` | 32×1×1 | yes | acyclic cndmask (cut) |
| `983e9558` | 32×1×1 | yes | froxel ALU |
| `0a8d3c21` | 4×4×4 | no | LDS + EXEC-narrow |
| `6655a352` | 256 | no | LDS + barrier |
| `5f8b2e3b` | 64 | no | cyclic cndmask |
| `bd7e11bf` | 32 when paired | yes→MSC crash | paired DXIL kills converter |

Remaining unpaired floors (not twin-lane bugs this pass): **LDS EXEC-narrow**, **multi-wave atomics**, **cyclic mask-joins**.

## 3. Occupancy — FALSIFIED at wave 1.27

Host-PSV0 probe (`b13af228`): title pipes `occupancy_slots≈1` (maxTotal == host_tpg). Native MSL still maxTotal=1024. Not the residual vs 33.

## 4. Issued work — ASSUMED not primary

Prior M/N≈1; not re-ISA-counted. Re-check only if clock-held live `gpu` stays ≫33 at wave 1.27.

## 5. Pixel proof

| gate | result |
|---|---|
| offline present `--replay --memory` world-522 | **320/320** |
| `console_tests` | **18 ok** |
| game f250 dump | **BLOCKED** (no quiet settle) |

## Floor — is 30 reachable on this Mac?

| layer | value | sets floor? |
|---|---|---|
| Clock-held ALU @ wave 1.27 (warm tax) | **≈ 33 ms** | **yes — equals the bar** |
| Wave 1.27 → 1.0 | ~7 ms | LDS EXEC-narrow + cyclic cndmask + multi-wave atomics |
| Occupancy | slots≈1 | no |
| Title feed | idle 0.28–0.65; measured gpu ~100–226 | inflates busy timestamps |

**Verdict:** 30 fps is reachable on this Mac **only if** the host holds the clock (idle→0 without the 1040-style busy-gpu inflation) **and** either warm DVFS stays ~3× or remaining wave floors fall. With waves at 1.27, the honest **no-idle floor is ≈33 ms** — the op that sets the remaining wave half of that is **LDS without lockstep under EXEC-narrow** (`0a8d3c21`, `6655a352`, …). Prep-ahead lead-commit does not yet deliver that clock hold. Paired live is further **BLOCKED** by MSC SIGSEGV on paired DXIL (`bd7e11bf`).

## Final line

**CONFIRMED** clock-held probe tax **2.95×** (warm) / **5.5–8.4×** (cold quoted); no-idle estimate **≈32.7–34.5 ms** at wave 1.27; wave host_sg **1.27**; occupancy slots≈1 falsified; present **320/320**.  
**ASSUMED** issued-work not primary.  
**BLOCKED** quiet-box live `gpu` (paired MSC SIGSEGV on `bd7e11bf`; unpaired mid-load death); prep-ahead does not hold clocks (1040 gpu 226).
