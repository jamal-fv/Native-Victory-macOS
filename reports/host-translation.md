# Host translation: why 158 ms vs guest 1.7 ms

Branch: `perf/host-translation` (from `vibe/console-budget-footprint-639` @ `e341c9cf`)  
Commits: `329c100a` (follow page-cover early-out), `f6c3bc54` (ICB pool reuse)

## Quoted baselines (not re-measured)

| source | wall | host | gpu | notes |
|---|---:|---:|---:|---|
| run **1030** | **268** | **158** | **100** | cbs 17, idle 0.60 |
| run **994** | — | **182.9** | — | **hold_submit 125.1** |
| run **600** | **282.5** | **224.3** | **95.5** | — |

Guest scale quoted in the task: **1.7 ms**. Host at 158 is **~93×**.

## Breakdown of host ≈ 158–183 (run 994, hold_submit=125.1 frame)

TITLE holds on that frame (sums ≈ lock_held 182.9):

| # | counter | ms | What it actually does | Mac-native? |
|---|---|---:|---|---|
| 1 | **hold_submit** (= execute ≈ pump) | **125.1** | Under TITLE: `follow_title_pages` + per-cmd prep/remirror + `submit_passes` Metal encode+commit | No — console GPU reads title memory; we re-translate every submit |
| 2 | **hold_sync** | **39.2** | Texture probe snapshot / begin_sync / apply bookkeep under TITLE (`sync_prepare` 93 is offlock) | Partially — uploads already offlock; probe/apply still serial under TITLE |
| 3 | **hold_mirror** | **14.6** | Device `Create*View` / descriptor mirror writes under TITLE | No — console has no IR heap remirror |

### Inside hold_submit 125.1 (same frame)

| part | ms | What |
|---|---:|---|
| **follow** | **55.0** | Walk `title_views` against pool dirty; resign overlapping buffer views |
| **prep** | **42.1** | Remirror bound tables + root args per kept cmd |
| **backend** | **19.6** | Metal CB encode+commit (`enc_compute` 4.2 + `enc_render` 7.8 + `enc_blit` 1.1 + `commit` 0.9) |
| group / twin / refresh | ~8 | Pass construction / depth twins / span refresh |

So **hold_submit is not “CB encode”**. Metal encode is ~14–20 ms. The 125 ms is mostly **follow + prep** under the global TITLE lock, serial on one core.

On that frame: `follow_check=0`, `follow_skip≈678k` — dirty pages existed but **no** followed buffer view overlapped them, yet follow still scanned every title_view. That is work the Mac-native form does not do.

`encode_replay=0`, `prep_reuse=0`, `icb_runs=0` (ICB flag off): reuse paths were not engaged.

## What translation does that it should not

1. **Full title_view walk on miss dirty** — O(views) under TITLE when dirty hits nothing followed. Console: no follow.
2. **Re-prep / remirror every kept command** every submit — console: GPU reads descriptor heaps in place.
3. **New Metal CB (+ new ICB alloc) every submit** — Mac-native reuse is a retained **ICB** (cannot recommit `MTLCommandBuffer`). Coalesce path already exists (`VICTORY_INDIRECT_COMMANDS`); it still allocated a fresh ICB each run.
4. **Serial encode under TITLE** on one of 14 cores — issue #461; encode itself is the small third of hold_submit, so parallel encode alone cannot close 93×.
5. **TITLE as a global lock** around follow+prep+encode — Mac model is a queue; ORDER already serializes commits.

## Mechanisms fixed (this branch)

### Commit 1 — `329c100a` follow page-cover early-out

Maintain a refcounted 4 KiB page cover of every `title_views` entry. When `FOLLOW_CHANGED` dirty ranges miss that cover, **bulk-skip** (count `follow_skip += n`) and return — no O(views) walk.

Test: `follow_skips_walk_when_dirty_misses_every_title_view` (+ existing `follow_changed_only_resigns_views_over_dirty_ranges`).

Predicted: frames like 994’s follow 55 → ~0 when dirty misses views; `hold_submit` / `host` fall by that amount. When dirty hits views, path unchanged.

### Commit 2 — `f6c3bc54` ICB pool reuse

`IcbPool`: take power-of-two ICBs from a free-list, `hold` until CB work mark is done, `reclaim` in `let_go_of_done`. Encode path uses the pool instead of `newIndirectCommandBuffer` every coalesce run.

Test: `icb_pool_reuses_after_reclaim`. Engages when `VICTORY_INDIRECT_COMMANDS=1` (still default off so title-visible counts stay flat unless the flag is on).

Honest limit: pooling cuts alloc churn on the coalesce path; it does **not** skip Metal encode on unchanged streams (that needs cross-frame ICB re-execute — next step after encode-replay). Backend ~20 ms remains the encode floor without that.

## After measure

| leg | run | wall | host | hold_submit | follow | gpu | cbs | draws | cmds | notes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| quoted 1030 | 1030 | 268 | 158 | — | — | 100 | 17 | — | — | quote |
| quoted 994 | 994 | — | 182.9 | 125.1 | 55.0 | — | 241 | 4602 | 9572 | quote |
| after | **1202** | | | | | | | | | queued (quiet then lockf) |

arm64 binary: `target-htrans-arm/.../victory` sha16 `5738411cd7a17b8e` @ `f6c3bc54` (+ report commit).

Run **1200** aborted (foreign `wt-parenc` victory contended; binary-scoped kill of ours only). No world window.

### Pixel proof

Offline present **320/320** cited from `reports/frame-trace-replay.md` (not re-captured).  
Game frame dump: pending `dumps/htrans-1202/f250` vs prior same-pose when 1202 finishes.

## Honest floor (if host stays ≫ guest)

Even with follow miss-dirty gone and ICB pooled:

| residual under TITLE | ~ms (994 class) | Required for guest-scale |
|---|---:|---|
| prep / remirror | ~42 | persistent / change-only descriptors |
| backend encode | ~20 | cross-frame ICB re-execute (not just pool) |
| hold_sync | ~39 | further offlock / change-proportional textures |
| hold_mirror | ~15 | persistent IR heaps |

ICB pool + parallel encode alone cannot take 158 → 1.7; they address the ~20 ms encode term and alloc churn. The 93× is architectural re-translation.

## Status

- **CONFIRMED:** breakdown from run 994; follow miss-dirty O(views) with check=0; commits `329c100a` / `f6c3bc54`; unit tests green; arm64 binary built.
- **ASSUMED:** follow early-out cuts ~follow ms on miss-dirty frames; ICB pool neutral on host with ICB off.
- **BLOCKED:** after wall/host/hold_submit + pixel — run **1202** queued behind shared machine (`wt-parenc` held victory); fill table when `runs/1202/victory.log` completes.
