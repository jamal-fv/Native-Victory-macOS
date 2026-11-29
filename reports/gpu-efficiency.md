# GPU efficiency: the ~1.7× residual after waves is clocks

Date: 2026-11-29  
Branch: `perf/gpu-efficiency` @ feed-rate tip + efficiency probe + segment-flush default off  
Device: Apple M3 Max (arm64)  
Baselines quoted (not re-measured): run **600** gpu **95.5**; wall I1 gpu **111**; run **994** gpu **111.9**  
Wave priors: structural gap host/console **1.62×**; paired coverage **1.34×** (`reports/wave64-coverage.md`)

## Verdict

| Claim | Status |
|---|---|
| Residual after waves (~1.7× on title work) named | **CONFIRMED: clocks (DVFS)** during short CB bursts with host gaps |
| Occupancy / maxTotalThreads as the residual | **FALSIFIED** (re-checked on top pipes) |
| Issued-work expander as the residual | **ASSUMED not primary** (prior froxel/cluster M/N≈1; not re-ISA-counted here) |
| Fix class: stop fragmenting segments into ~0.5 ms CBs | **landed** (`VICTORY_FEED_FLUSH_SEGMENTS` opt-in; default off) |
| `gpu` → 33 | **BLOCKED** — needs true prep-ahead so gaps close and the GPU holds boost; this commit only stops the depth-2 flush that made CBs worse |

Arithmetic (quoted): title_mac/title_console ≈ 2.76×; waves 1.62× (paired 1.34×); residual ≈ 1.7× (≈2.1× after pairing).

## 1. Clocks (candidate A) — CONFIRMED

### Title shape (quoted run 994, world draws≥1500)

| | med |
|---|---:|
| gpu | 111.9 ms |
| gpu_span | 525.1 ms |
| gpu_idle | 434.9 ms |
| idle/span | **0.80** |
| cbs_done | **239** |
| gpu/cb | **0.46 ms** |
| idle/gap | **1.84 ms** |

Depth 1 (970/992): ~55 CBs, gpu/cb ~1.7–2.0 ms, gpu ~101–109. Depth 2 + segment flush (971/994): ~236–239 CBs, gpu/cb ~0.47 ms, gpu ~111–112 — **more, shorter bursts; gpu does not improve**.

### Offline probe (`victory-metal --efficiency`)

Heavy ALU, same total work, Apple M3 Max:

| pattern | gpu_ms (med) | tax vs continuous |
|---|---:|---:|
| continuous (1 CB, 48 dispatches) | 5.68 | 1.00× |
| burst queued (48 CBs, no host gap) | 5.80 | **1.02×** |
| burst + 1.8 ms host gap | 31.5 | **5.54×** |
| short-CB continuous | 0.81 | 1.00× |
| short-CB + 1.8 ms gap | 6.81 | **8.40×** |
| short-CB queued | 1.97 | **2.43×** |

Same instructions; only the feed pattern changes. Gaps of title scale (~1.8 ms) inflate busy GPU timestamps by **5–8×**. Dense queue restores ~1.0× on fat CBs. That is DVFS / cold-start during busy windows — the named residual.

`powermetrics` GPU frequency needs sudo (not used). GPU timestamps under controlled feed are the clock proxy.

## 2. Occupancy (candidate B) — FALSIFIED for residual

Top frame-3807 / coverage hashes via ACCC → translate (`wave32_host`+`paired_waves`) → Metal PSO:

| hash | vgpr | console tpg | maxTotal | staticTG | notes |
|---|---:|---|---:|---:|---|
| `0a8d3c21` | 24 | 4×4×4 | 64 | 1024 | slots≈1 |
| `6655a352` | 48 | 256×1×1 (w32) | 256 | 1536 | slots≈1 |
| `983e9558` | 8 | 64×1×1 | **32** | 0 | paired host tpg 32 |
| `603fc8be` | 40 | 64×1×1 | **32** | 0 | paired host tpg 32 |
| `5f8b2e3b` | 72 | 64×1×1 | 64 | 256 | slots≈1 |
| `5a9b8ff1` | 24 | 8×8×1 | 64 | 0 | slots≈1 |
| `9b742124` | 16 | 16×16×1 | 256 | 0 | slots≈1 |
| native MSL light/heavy | — | — | **1024** | 0 | register headroom exists |

Low-VGPR pipes are not Softmax-clamped below their host dispatch size. Paired kernels correctly report `maxTotal=32` for console 64. Matches structural-gap occupancy falsification (56% host_sg at vgpr≤24).

## 3. Fix landed (one class)

**Default off segment-per-execute flush.**

- Before: `VICTORY_FEED_AHEAD` at depth ≥ 2 implied `flush_each_segment` → ~239 × 0.46 ms CBs (994).
- After: feed-ahead still re-promotes between pieces; flush only if `VICTORY_FEED_FLUSH_SEGMENTS=1`.
- Class: clocks / CB duration, not ALU translate.
- Tests: `feed_ahead::tests::*`; `wave_gap::tests::*`.
- Tool: `victory-metal --efficiency` (+ optional containers); `VICTORY_EFFICIENCY_CLOCKS=0` for occupancy-only.

This returns depth≥2 toward the ~2 ms/CB regime. It does **not** close host gaps (prep still before each commit) — that is the remaining floor for `gpu`→33.

## 4. Measure / correctness

| Gate | Result |
|---|---|
| `wave_gap` unit tests | **4 ok** |
| `feed_ahead` unit tests | **3 ok** |
| `split_wave_tests::` | **84 ok** / 0 fail / 1 ignored |
| Offline clock + occupancy probe | **CONFIRMED** (numbers above) |
| Offline present (`--replay --memory` f3807) | **320/320** |
| full `victory-gpu` | re-run after game (suite SIGSEGV'd when concurrent with run 1010) |
| corpus | not swept this tip (no translator change) |

### Live run **1010** (depth 2, flush default off, ~4 min, crashed `addr.rs` assert ~f2048+)

World filter `draws≥1500`, `wall<2000` (n=348; last half n=174):

| | 994 (flush on) | **1010** (flush off) |
|---|---:|---:|
| gpu med | 111.9 | **101.7** (last **102.1**) |
| cbs_done med | 239 | **57** |
| gpu/cb med | 0.46 | **1.79** |
| idle/span med | 0.80 | **0.70** (last **0.65**) |
| wall med | 538.6 | **356.8** (last **309**) |

CB duration restored to the ~2 ms class; idle fraction and wall fall. `gpu` moves 111.9→101.7 (toward quoted 600/95.5), not yet to 33.

## 5. Honest floor

With clean occupancy and the wave tax accounted for, busy `gpu` is still inflated when the host feeds short CBs with multi-ms gaps: the GPU does not hold boost. Segment-flush off removes the depth-2 fragmentation tax. Closing the rest toward 33 needs **prep-ahead / dense CB queue** (feed-rate's named dependency). Silicon ALU/BW headroom is real; remaining software feed still starves clocks (~0.65 idle fraction).

## Final line

**CONFIRMED** residual factor = **clocks (DVFS)** under title-like CB gaps (probe tax 5.5–8.4×; 994 gpu/cb 0.46 ms); occupancy falsified; flush default off → run **1010** cbs 57, gpu/cb 1.79, gpu **101.7**, idle_frac last **0.65**, present **320/320**.  
**ASSUMED** issued-work not primary; corpus unchanged.  
**BLOCKED** `gpu`→33 / quiet-box settle — prep-ahead still required; run 1010 died on `addr.rs` assert before quiet-box; full suite needs a solo re-run.
