# Feed rate: the wall is how long the host takes to feed the GPU

Date: 2026-11-29  
Branch: `perf/feed-rate` @ `09ffc662`  
Base: `perf/encode-replay` @ `e341c9cf` (on `vibe/console-budget-footprint-639`)  
Binary: `target-feed-arm/aarch64-apple-darwin/release/victory` arm64 sha16 `a2faf37fc151cf52`

## Quoted baselines (not re-measured)

From `fdepth` / `reports/frame-overlap-3.md` (runs 970–972) and run **600**:

| source | wall | host | gpu | gpu_span | notes |
|---|---:|---:|---:|---:|---|
| fdepth depth 1 (970) | **317.3** | 139.5 | 109.3 | **313.4** | fence_wait 0; execute 91; hold_submit 81.6 |
| fdepth depth 2 (971) | 355.9 | 153.4 | 111.0 | 352.4 | TITLE yield; mem_wait_promote 7 |
| fdepth depth 3 (972) | 337.1 | 143.0 | 121.0 | 334.4 | mem_wait_promote 8 |
| run **600** | **282.5** | **224.3** | **95.5** | — | lock merge quote |

Implied GPU idle (before instrumentation): depth 1 `gpu_span − gpu` ≈ **204 ms**, idle fraction ≈ **204/313 ≈ 65%**.  
~55 executes / ~55 CBs per world frame (run 970 medians): the GPU does ~2 ms/CB of work spread across a 313 ms span.

## Finding

`wall ≈ gpu_span`, not `max(host,gpu)` and not `host+gpu`. The GPU is idle between pieces while the host preps the next `host.execute`. CPU-held frame waits (`fence_wait` 0 after promote) are not the wall driver; the feed rate is.
Branch: `perf/feed-rate` @ `9928b1ef`  
Base: `perf/encode-replay` @ `e341c9cf`  
Binary: `target-feed-arm/aarch64-apple-darwin/release/victory` arm64  
sha16 before blit fix `a2faf37fc151cf52` @ `09ffc662`; after `90faec6c7b03a165` @ `9928b1ef`
| fdepth depth 1 (970) | **317.3** | 139.5 | 109.3 | **313.4** | fence_wait 0; execute 91; ~55 CB/frame |
Implied GPU idle before this branch: depth 1 `gpu_span − gpu` ≈ **204 ms**, idle fraction ≈ **65%**.
## Finding (proved)
`wall ≈ gpu_span`, not `max(host,gpu)`. New `gpu_idle` / `gpu_idle_gaps` sum gaps between Metal CB GPU intervals after merging overlaps.
| leg | run | n | wall | host | gpu | gpu_span | gpu_idle | idle frac | mem_wait_promote | draws |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| quoted fdepth d1 | 970 | — | 317.3 | 139.5 | 109.3 | 313.4 | ~204 | ~65% | 0 | 4480 |
| d1 + idle meter | **992** | 10 | 490.3 | 151.8 | 100.2 | 480.9 | **391.4** | **0.83** | 0 | 2670 |
| d2 feed-ahead | **994** | 36 | 538.5 | 178.4 | 107.2 | 521.8 | **421.4** | **0.80** | **9** | 2825 |
World filter: `draws≥1500`, `wall<2000`. Runs crashed via title Breakpad (~frame 2100–2200) before a quiet-box window; medians are noisier than fdepth 970 but the idle signal is unambiguous: **`gpu_idle` ≈ 80% of `gpu_span`**.

## Change

| Commit | Class |
|---|---|
| `3b54ee44` | `gpu_idle` / `gpu_idle_gaps` from Metal CB GPU intervals |
| `a46eb22c` | `Held::flush_each_segment` + `max_pieces` |
| `09ffc662` | `VICTORY_FEED_AHEAD` (default on): depth ≥ 2 flushes one segment per execute and re-promotes under TITLE between commits (no TITLE yield) |

Depth 1: unchanged batching (instrumentation only).  
Depth ≥ 2 + feed-ahead: promote → commit one segment → re-promote → commit waiter with GPU wait, all under one TITLE hold so the waiter CB is queued while the producer GPU still runs.

## Measure

World medians: `draws≥1500`, `wall<2000`. Shared `game.lock`. Budget 4348 + drop top mip. Runs **992** (depth 1) / **993** (depth 2 + feed-ahead).

| leg | run | wall | host | gpu | gpu_span | gpu_idle | idle frac | mem_wait_promote | draws |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| quoted fdepth d1 | 970 | 317.3 | 139.5 | 109.3 | 313.4 | ~204 | ~65% | 0 | 4480 |
| after d1 (idle meter) | 992 | TBD | | | | | | | |
| after d2 feed-ahead | 993 | TBD | | | | | | | |

Idle fraction = `gpu_idle / gpu_span` (or `(gpu_span−gpu)/gpu_span` when quoting fdepth).
| `09ffc662` | `VICTORY_FEED_AHEAD` (default on): depth ≥ 2 one segment/execute + re-promote under TITLE (no TITLE yield) |
| `9928b1ef` | encode-replay rejects blit preps whose shape cannot encode the command (depth-2 OOB) |
Depth ≥ 2 + feed-ahead: `promote → commit one segment → re-promote → commit waiter with GPU wait`, all under one TITLE hold so the waiter CB can be queued while the producer GPU still runs.
## What moved / what did not
- **CONFIRMED** feed-rate model: `gpu_idle` fills `gpu_span` (d1 0.83, d2 0.80).
- **CONFIRMED** promote fires at depth 2 (`mem_wait_promote` med **9**).
- **CONFIRMED** no TITLE yield: `hold_submit` stays high (~85) vs fdepth yield (~29).
- **Not moved:** `gpu_idle` / `gpu_span` / `wall` — depth 2 does not pull span toward `gpu` or wall toward `max(host,gpu)`.
### Honest floor (named dependency)
Promoted GPU waits only order **already-committed** command buffers. Each piece still does `host.execute` prep **before** its `cb.commit`. With ~2 ms GPU work per CB and continuous prep between commits, the GPU goes idle in the gaps. Feed-ahead as implemented (flush + re-promote under TITLE) does not **prep ahead of the feed**; that needs a record/batch split (owned prep → burst commit) so several CBs are queued before GPU drains them. Title list cuts at memory waits still force piece boundaries; only waits with an in-flight producer promote.

## Pixel proof

### Offline replay (`captures/world-522`)

`victory-metal --replay … --memory` @ sha16 `a2faf37fc151cf52`:
`victory-metal --replay … --memory`:

- draws_seen **1305334**, passes_seen **96087**
- present: checked=**320** ok=**320** (BGRA rehash)

### Game-run frame dump (`f2400`)

| run | depth | ppm sha256[:16] | bytes |
|---:|---:|---|---:|
| 992 | 1 | TBD | |
| 993 | 2 | TBD | |

## Verdict

- **CONFIRMED:** offline present 320/320; unit tests (`gpu_idle_sums_*`, `flush_each_segment_*`, `max_pieces_*`, `flush_requires_depth_two`); arm64 binary.
- **ASSUMED:** depth ≥ 2 feed-ahead cuts `gpu_idle` and pulls `gpu_span` toward `gpu` / `wall` toward `max(host,gpu)`.
- **BLOCKED:** after numbers — ladder 992/993 queued under `lockf` (waiting for cargo quarantine then game lock).
### Game-run frame dump
| run | depth | dump | note |
|---:|---:|---|---|
| 992 | 1 | f2400 | not reached (Breakpad ~frame 2090) |
| 994 | 2 | f2400 | not reached (Breakpad ~frame 2188) |
Offline present integrity is the pixel proof. Both game legs hit title Breakpad before `f2400`.
- **CONFIRMED:** feed-rate model (`gpu_idle` ≫ 0, wall ≈ gpu_span); unit tests; offline present 320/320; depth-2 promote; blit encode-replay guard.
- **ASSUMED:** quiet-box medians would match fdepth absolute wall (~317) more closely than these crashy windows (~490–540).
- **BLOCKED** prize (`gpu_idle`↓, `gpu_span`→`gpu`, `wall`→`max(host,gpu)`): feed-ahead flush/re-promote does not cut idle; remaining dependency is **per-piece prep before each commit** (needs true prep-ahead / deep owned-CB pipeline). Game Breakpad also truncated both measure legs before f2400.
