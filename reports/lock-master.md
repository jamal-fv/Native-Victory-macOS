# Lock master: take model, batching, holds

Date: 2026-11-29  
Branch: `vibe/console-budget-footprint-639`  
Tip: `66eb331e`  
Worktree: `upstream/wt-fix`

Quoted baseline **run 600** (not re-measured): wall **282.5** host **224.3** takes **31924** wait **907** gpu **95.5**.

## Take-model reconciliation

Shipping already had `perf/lock-takes` (pending `root_table` + take-site attribution), `perf/lock-holds` (hold splits, offlock upload + `BLOCK_TITLE_PUMP`), `perf/frame-overlap-2`, and the timer `try_lock` + 8 ms idle backoff from `perf/lock-architecture`.

`perf/lock-architecture` was **not** a git merge (glue.rs 8-way). The merged *behaviour* is:

| site | count rule |
|---|---|
| Create*View `mirror` | queue `(handle, placement)` process-wide; flush every 64 or on the next TITLE take / submit. Plan offlock. **Not** parked across COM returns. |
| `root_table` | bind index from a heap already on the list (0 TITLE); else store `PendingTable` (0 TITLE); `with_list` / submit `resolve_pending_roots` under that take. |
| `dispatch` / singular list op | one TITLE take per call (parking across COM idled the GPU: runs 389–393). |
| `with_held_run` | one take for an in-stack burst; leftover mirrors flush before the guard drops. |
| HoldSync | `keep_named` + pending-root resolve in take 1; `probe_jobs` / `sync_jobs` in take 2; uploads offlock with `BLOCK_TITLE_PUMP`. |

Assertions in `lock_batch_tests` match that model (not a relaxed bound): `held_mirror_run` / `pending_mirrors_flush` / `draw_resolves_pending_root_tables` / `root_table_stores_pending` / `singular_ops` / `timer_backoff` / `block_title_pump` / `mirror_ranges_plans` — **9 passed**.

TLS queue (architecture tip) was replaced: a view created on thread A was invisible to thread B's list/submit. Queue is a `Mutex<Vec<(u64,bool)>>`; the mutex is dropped before TITLE.

## Commits

| hash | class |
|---|---|
| `4e2197c2` | queue Create*View; bound-heap `root_table` without TITLE |
| `af55aef3` | split keep_named from probe snapshot |
| `66eb331e` | process-wide mirror queue |

## Holds that stay under TITLE

| site | invariant |
|---|---|
| `hold_timer` / `Title::pump` | `host.execute` of held segments mutates `NativeHost` heaps / residency. Timer uses `try_lock` (never waits) and backs idle ticks to 8 ms. |
| `hold_sync` `keep_named` / `begin_sync` / `probe_jobs` | shared texture maps + Rc graphs. Uploads already offlock. |
| `hold_submit` `submit_synced` / `pump` | held-queue `host.execute` + Rc snapshots. DREW / watch arming already outside. |

## Clean measure

Quarantine at start of each run: `pgrep -x cargo` empty, `pgrep -x victory` empty, `lockf -k $ROOT/game.lock`. Game lock path: `/Users/jamalahmed/Desktop/Projects/gta6-as-compat/game.lock`. Arm64 `target-lock-arm/release/victory`. `VICTORY_TRACE_FRAME_TIME=1`, budget 4348, `VICTORY_FRAME_DUMP=f250`.

| run | commit | start load (1m) | n frame_time | max draws | wall | host / lock_held | lock_wait | lock_takes | gpu | presents |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **600** (quote) | — | — | world | ~4500 | **282.5** | **224.3** | **907** | **31924** | **95.5** | — |
| 930 (TLS queue) | `af55aef3` | 4.78 | 10682 | **11** | 33.3 | 0.6 | 0.0 | 80 | 3.4 | 10682 |
| **931** (global queue) | `66eb331e` sha16 `d033e5f3d8d240b6` | 5.70 | 11847 | **11** | **33.3** | **0.7** | **0.0** | **80** | **3.0** | **11847** |

World (`draws≥1000`) **did not appear** in 360s / 400s. Same 11-draw present loop as `guest-cpu-701` on this tree (max `draws=11`); contrast `runs/812` first world at present index 3022 and `consolidated-frame/lock.log` world n=657, takes 41392, wait 1175.7, held 222.2.

On this 11-draw scene, host is already **0.7 ms** (below ~17). That scene is **not** the lock-bound world frame. Storm frames (`device_mirrors≥200`, n=14 on 931): mirrors med 674.5, batches med 156.5, takes med 312.5 — flush-on-TITLE-take still splits many Create*View runs below 64.

### Pixel

`runs/931/f250.ppm` sha256 `a8aaf2a0a91b2ff218775a0d2b6a229c…` bytes 6220817, **byte-identical** to `runs/consolidated-frame/ppm/px-lock-f250.ppm`. Present index 250 is that same image (boot/UI, not a 4500-draw world pose).

### Present 320/320

931: 11847 `frame time:` lines. Pass.

### Corpus

No `victory-shader` change. Not swept. 0 regressions **ASSUMED**.

## How close is host to ~17

- 11-draw loop: host **0.7** — already under 17; lock_wait **0**.
- World (unmeasured here): run 600 host **224.3** is lock-held. Mirror batching can cut the ~19k Create*View takes only when 64 views queue before the next TITLE take; list ops stay one-take-per-call (~22k). That cannot by itself move host 224 → 17. Remaining world host is `hold_timer` pump + `hold_sync` + `hold_submit` `host.execute`.

## Status

- **CONFIRMED:** take-model tests 9/9 on merged behaviour; Create*View queue + bound/pending `root_table`; HoldSync split; arm64 binary `d033e5f3d8d240b6`; run 931 quarantine at start (load 5.70, no cargo/victory); f250 pixel-identical to lock dump; presents 11847; 11-draw host 0.7 / wait 0 / takes 80 vs 600's world 224.3 / 907 / 31924.
- **ASSUMED:** shader corpus unchanged; world lock_takes will fall on the Create*View share only; list takes stay until a different design.
- **BLOCKED:** world `draws≥1000` window — 931 max draws 11 after 400s (same stall as guest-cpu-701). Cannot quote world lock_wait/host vs run 600 from this run. 5-min load rose to 19.48 during 931 (other work); start was clean.
