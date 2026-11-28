# GPU per-draw cost: attribution and ICB cut

Date: 2026-11-28  
Branch: `perf/gpu-per-draw-cut` (from `vibe/console-budget-footprint-639`)  
Device: Apple M3 Max (arm64 host)

## Baseline (run 376, untraced, ICB off)

World frame matching the coordinator quote:

| | |
|---|---|
| wall | 316 ms |
| draws | 4515 |
| cmds | 9119 |
| gpu | **160.5 ms** |
| µs/draw | **35.5** |

Warm-window medians on the same log (gpu 120–200, draws ≥4000, n=1260): gpu **163.6**, draws **5849**, dispatches **5174**.

Target for 30 fps: ≤33 ms total ≈ **7 µs/draw**.

## Attribution (run 374, `VICTORY_TRACE_GPU_PASSES=1`)

Absolute `total_gpu` under the switch is inflated (one pass per CB). Kind shares and top labels are the signal. Warm frames with attributed `total_gpu` 140–200 (n=118):

| Kind | Share of attributed GPU |
|---|---:|
| compute | **~89%** |
| mesh | ~7% |
| render | ~3% |
| blit | ~1% |

Median warm frame tops (counts/hashes only):

| Rank | Kind | ms | cmds | Shape |
|---|---|---:|---:|---|
| 1 | compute | **~58** | 22 | 22 distinct pipes; large grids e.g. `15x270`, `120x68`/`tpg=256`, `1013x1` |
| 2 | compute | **~38** | 1241 | bulk `hash×N` (e.g. `983e…×331`); **gates=0** |
| 3 | compute | **~15** | ~800 | more bulk `hash×N` |
| … | mesh | ~1–2 each | hundreds | gated mesh |

Bulk labels previously printed `indirect` whenever a pipe lacked one `groups=` value. That included **varying direct grids**. Commit `79f58aad` prints `mixed` for that case; true EI stays `indirect`. The 1241-cmd pass is **direct + mixed grids**, not EI (gates=0).

### Per-command vs per-workgroup vs per-byte

| Bucket | Evidence | Verdict |
|---|---|---|
| **Fat ~58 ms / 22 cmds (~2.7 ms/cmd)** | Offline `--cost` at the labeled `groups=`/`tpg` for those hashes: **~0.01–0.025 ms** with scratch binds (≈noop). In-game ~100× that. Host analysis: root CBV/SRV, `heap=false`. | **Per-byte / memory volume** under real root views — not ALU, not the dispatch floor. |
| **Bulk ~38+15 ms / ~2000 cmds (~20–30 µs/cmd)** | Offline same hashes at `5x5x33`: **~6 µs** ≈ noop. In-game ~20–30 µs. ICB collapses issue (below) and only moves total GPU ~20–30%. | **Per-command** residual after issue (descriptor/root traffic + remaining Metal per-slot cost). |
| **Mesh ~7%** | High gate counts, small ms/cmd. | Small share; not the 160 ms. |

Three shaders dominate bulk cmd counts in tops (`983e…`, `8f25…`, `c6f6…`); the fat pass is many pipes once each.

## Cut: `VICTORY_INDIRECT_COMMANDS=1`

Port of `perf/arm-icb` onto this tip (`21b62a9d`): consecutive same-pipeline+`tpg` **direct** computes → one ICB `executeCommandsInBuffer` with `inheritBuffers=false` and per-slot root binds. Default off. Tests: victory-metal lib 81 + resources 25 (incl. `icb_direct_*`).

### Measured GPU move

| | ICB off (376) | ICB on (362) |
|---|---:|---:|
| gpu median (world) | **163.6** | **109.9** |
| µs/draw median | **35.5** (at 160.5/4515) | **25.7** |
| dispatches median | ~5174 | ~2644 |
| icb_runs / icb_cmds | 0 / 0 | ~190 / ~1396 |

Delta: **~54 ms** (~33% of 164 ms), **~10 µs/draw**. Matches the coordinator’s “~20%” band (slightly stronger on this window). Engagement is real (`icb_runs≫0`).

Offline `--icb-cost` on this M3 Max (256× `5x5x33`): separate/ICB ≈ **1.34×**, implied floor **~5 µs/cmd** — not the old ~30 µs M1 story. That is why ICB cannot remove most of 160 ms: most of the bill is not issuance.

## Arithmetic: irreducible vs overhead

```
160 ms baseline
− ~50 ms ICB (issue/bind floor on bulk directs)
≈ 110 ms left

of which ≈ 58 ms fat = real memory volume at large groups (offline scratch ≪ in-game)
         ≈ 7–10 ms mesh/render/blit
         ≈ 40+ ms residual bulk per-command work (bindings), not removed by ICB slots
```

**7 µs/draw × 4500 draws ≈ 33 ms.** Even if bulk fell to the offline ~5 µs floor (~10–20 ms) and mesh stayed ~10 ms, the fat ~58 ms alone exceeds 33 ms.

**A draw cannot be assumed cheaper than ~7 µs on this content:** the GPU needs fewer or lighter draws (especially the ~22 fat compute cmds), which conflicts with console-level graphics unless those passes are fixed as wrong host work (oversized views / spins) rather than intended shading. ICB does not touch them (22 different pipes).

## Status

- **CONFIRMED:** kind split (~89% compute); fat = memory volume (offline scratch ≪ in-game); bulk = per-command; ICB engages and cuts ~50 ms / ~10 µs/draw (376→362); M3 floor ~5 µs offline.
- **ASSUMED:** residual ~40 ms bulk after ICB is real descriptor/root traffic per slot (not a second issue floor of 30 µs).
- **BLOCKED:** tip re-measure with this exact binary lost the shared game lock twice to other agents (logs 378/380 were other binaries; no `icb_runs` field). Numbers above use **376 (off)** + **362 (on, ICB engaged)**. Coordinator can re-run on `perf/gpu-per-draw-cut` with `VICTORY_INDIRECT_COMMANDS=1`.

## Commits

1. `21b62a9d` — metal: coalesce direct compute runs via ICB  
2. `79f58aad` — metal: label mixed direct grids apart from indirect  
3. `ac411563` / `cf7257b7` — this report  
