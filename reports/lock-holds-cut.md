# TITLE hold cut (timer / sync / submit)

Branch: `perf/lock-holds-cut` (from `vibe/console-budget-footprint-639` @ `82ff433e`)  
Worktree: `upstream/wt-lhold2`

## Commits (one class each)

| | hash | class |
|---|---|---|
| 1 | `af694c64` | timer: skip pump when nothing held; backoff on fence-only wakes |
| 2 | `746e3356` | gpu: run keep_named descriptor scans outside TITLE |
| 3 | `8f1d2153` | gpu: skip redundant resolve_lists under HoldSubmit |

Prior on branch (from lock-architecture): `4e2197c2` mirror queue, `af55aef3` keep_named/probe HoldSync split.

## Quoted baseline (not re-measured) — run **600**

| | host / lock_held | hold_timer | hold_sync | hold_submit |
|---|---:|---:|---:|---:|
| run **600** | **224.3** | **95.1** | **63.2** | **34.4** |

Site table (run 600 `frame lock waits:`):

| site | role | n | wait | hold |
|---|---|---:|---:|---:|
| timer refresh | bg pump | 69 | — | 95.1 |
| HoldSync names / begin | names_wanted + probe_jobs | 17 | — | 47.6 |
| HoldSubmit | submit_synced / execute | 17 | — | 34.4 |
| sync_apply | uploads | 16 | — | 13.8 |
| apply_probes | good shape | 17 | 88.9 | 2.0 |

## Hold split per site

### hold_timer (timer refresh)

| under TITLE | after / outside |
|---|---|
| fence `completed` + guest sync; `Title::pump` → **`host.execute`** when `holds()` | empty held: no TimerPump; fence-only wake backs off (not 1 ms forever) |

**Invariant forced:** deferred `host.execute` mutates `NativeHost` (follow/prep/encode) and must exclude concurrent mirror/record — stays under TITLE. try_lock + idle backoff (already in tip) cut wait/empty polls; this commit only avoids pump when nothing is held and stops fence-only from pinning the 1 ms tick. Remaining hold_timer ≈ timer's share of execute.

### hold_sync (names_wanted 47.6 + sync_apply 13.8)

| under TITLE | after / outside |
|---|---|
| `names_wanted` check, list/held snapshots, `keep_named_keys` (realize + stamp); `probe_jobs` / `begin_sync`; `sync_apply_bookkeep` | **`resources_named`** (safe_read + view table); probe reads; `PendingUploads::run_offlock` with `BLOCK_TITLE_PUMP` |

**Invariant:** `begin_sync` / realize / bookkeep mutate shared texture maps under TITLE. Uploads leave TITLE only while the timer pump is blocked.

### hold_submit

| under TITLE | before / after |
|---|---|
| `gpu_written`, `ensure_queue`, `submit_synced` → **pump / host.execute**, `let_named_go` | **before:** DREW mutex; **after:** watch arm; skip second `resolve_lists` when keep_named already snapped |

**Invariant forced:** `host.execute` on the submit path stays under TITLE (same as timer).

## Unit tests

- `keep_named_offlock_scan_matches_locked_keep_named`
- `lock_batch_tests` (timer backoff, block_title_pump, mirror_ranges plans, pending mirror flush)
- `sync_apply_bookkeep_then_offlock_upload_fills_texture`

## Build

arm64 release: `target-lhold-arm/aarch64-apple-darwin/release/victory` sha16 `be60af89a31fd7c3` @ `8f1d2153`

## Whole-frame measure (run 940)

`VICTORY_TRACE_FRAME_TIME=1`, budget 4348, `VICTORY_FRAME_DUMP=f250`, lockf on shared `game.lock`, 360 s. Queued behind run 931.

| leg | wall | lock_held / host | hold_timer | hold_sync | hold_submit | gpu | draws | cmds | passes | notes |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| quoted 600 | — | 224.3 | 95.1 | 63.2 | 34.4 | — | — | — | — | quote only |
| after 940 | — | — | — | — | — | — | — | — | — | pending |

### Pixel proof

Pending f250 vs prior same-pose dump when run 940 finishes.

## Status

- **CONFIRMED:** commits + unit tests green; arm64 binary `be60af89a31fd7c3`; hold split as above; run 600 quote.
- **ASSUMED:** world window shows names_wanted site hold down; fence-only timer ticks fall; `gpu`/`draws`/`cmds`/`passes` flat.
- **BLOCKED:** after numbers + pixel — measure run 940 in flight / queued.
