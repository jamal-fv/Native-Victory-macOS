# Frame overlap 3: restore max(host, gpu) after consolidation

Date: 2026-11-29  
Branch: `perf/frame-overlap-3` @ `7de54aed` + report  
Base: `vibe/console-budget-footprint-639` @ `6064911f` (`VICTORY_FRAME_DEPTH` already merged via `584dde6b`)  
Binary: `target-fdepth-arm/aarch64-apple-darwin/release/victory` arm64 sha16 `99aabd9fb17a36be`

## Quoted baselines (not re-measured)

| run | note | wall | host | gpu | host+gpu | overlap (sum−wall) |
|---:|---|---:|---:|---:|---:|---:|
| **830** | pre-wave64 | **313** | **239** | **251** | 490 | **~177** |
| **831** | consolidated | **362** | **160** | **227** | 387 | **~25** |
| **600** | lock merge quote | **282.5** | **224.3** | **95.5** | — | — |

Consolidation cut host (−79) but lost overlap, so wall went **up** (+49).

## The serialiser

**CONFIRMED:** deferred `Title::pump` → `host.execute` batches consecutive ready segments into **one** Metal submission. All follow/prep runs before any `cb.commit`, so GPU of earlier lists cannot overlap prep of later ones. After lock-holds consolidation, more work lands in that deferred batch under a single TITLE hold (`hold_submit` / timer pump ~80–110 ms), so wall tracks `gpu_span` and barely undercuts `host+gpu`.

CPU-held frame waits remain a second, cheaper serialiser (overlap-2); promoting them alone does not collapse wall when prep fills `gpu_span`.

## Change

| Commit | Class |
|---|---|
| `29367d6a` | `Held`: `flush_each_segment` + `max_pieces`; unit tests |
| `fe3f5605` | `Title::hold_segments` / `pump_budget`; depth≥2 one segment per execute |
| `8d350f43` | Submit releases TITLE between pieces; timer skips sleep while another piece is ready |
| `7de54aed` | `docs/native-host.md` FRAME_DEPTH note |

Depth 1: unchanged batching + CPU holds.  
Depth 2/3: promote waits (overlap-2) **and** one-segment executes with TITLE yield between pieces.

## Depth ladder

World medians: `draws≥1500`, `wall<2000`. Shared `game.lock`. Budget 4348 + drop top mip. Runs **970–972**.

| depth | run | wall | host | gpu | fence_wait | gpu_span | mem_wait_promote | execute | hold_submit | draws | wall−(h+g) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 970 | **317.3** | 139.5 | 109.3 | 0.0 | 313.4 | **0** | 91.0 | **81.6** | 4480 | **+68.5** |
| 2 | 971 | **355.9** | 153.4 | 111.0 | 0.0 | 352.4 | **7** | 105.3 | **29.2** | 4483 | **+91.5** |
| 3 | 972 | **337.1** | 143.0 | 121.0 | 0.0 | 334.4 | **8** | 90.8 | **27.4** | 4496 | **+73.1** |

Overlap fraction vs `max(host,gpu)`: d1 wall−max = **+177.8**; d2 **+202.5**; d3 **+194.1** (wall still ≈ `gpu_span`, not max).

### What moved

- `mem_wait_promote` 0 → 7/8 at depth ≥2 (promote still fires).
- `hold_submit` **81.6 → 29.2 / 27.4** (TITLE yield between pieces **CONFIRMED**).
- `execute` / `pump` stay ~90–105 ms; wall does **not** fall (d2 worse than d1).
- draws ~4480–4496 flat; `fence_wait` 0.

### Remaining serialiser (named)

Even with one-segment commits, the host keeps prepping the next piece without idle: `execute` ≈ 90–105 ms still fills `gpu_span` ≈ wall. TITLE yield cuts `hold_submit` but does not create a host gap long enough for GPU to become the critical path. Wall also sits **above** `host+gpu` (residual ~70–90 ms outside `guest_host`+`gpu`).

A wait that must still serialise: none of the promoted GE frame-word waits are the wall driver (`fence_wait` 0; promote cheap). The wall driver is continuous host prep inside `host.execute`.

## Pixel proof

### Offline replay (`captures/world-522`)

`victory-metal --replay … --memory`:

- draws_seen **1305334**, passes_seen **96087**
- present: checked=**320** ok=**320** (BGRA rehash)

### Game-run frame dump

| depth | run | dump | ppm sha256[:16] | bytes |
|---:|---:|---|---|---:|
| 1 | 970 | f2800 | — (last frame **2560**, index not reached) | — |
| 2 | 971 | f2400 | `f73565094622c479` | 6220817 |
| 3 | 972 | f2400 | `8ea26af4d58c0122` | 6220817 |

Cross-run f2400 dumps differ (sim diverges at the same present index) — same finding as overlap-2. Offline present integrity is the trustworthy pixel proof.

## Verdict

- **CONFIRMED** serialiser: batched deferred `host.execute` prep before commit; consolidation parked more work there under TITLE.
- **CONFIRMED** depth≥2: `mem_wait_promote` 7–8; `hold_submit` 81→29; unit tests green; offline present 320/320.
- **ASSUMED** game-run pixel A/B across depths (index dumps diverge run-to-run).
- **BLOCKED** prize (`wall → max(host,gpu)` with host/gpu/counts flat): wall stays ≈ `gpu_span` (317–356); depth 2 raised wall. Remaining serialiser = continuous host prep filling `gpu_span` (execute ~90–105 ms), not residual CPU-held frame waits.
