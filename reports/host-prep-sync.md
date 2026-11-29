# Host prep + sync cut (GPU detile)

Branch: `perf/host-prep-sync` (from `vibe/console-budget-footprint-639` @ `0d91a216`)  
Tip: `9ecd96be`

## Quoted baseline (not re-measured)

| source | wall | host | gpu |
|---|---:|---:|---:|
| run **441** | 360.8 | **221.6** (`guest_host`) | **151.7** |

Model split used in the task brief: follow ~71 / **prep ~74** / **sync ~74** / backend ~18
→ **prep+sync ≈ 148 ms** (largest host term). That is the ~219 MB/frame CPU texture path:
read tiled title bytes → hash → CPU `Layout::detile` → `replaceRegion` / upload.

Actual `VICTORY_TRACE_FRAME_TIME` medians on the same **441** log (draws≥1500, n=1535), for
field naming (do not re-quote as a new baseline wall/host):

| follow | prep | sync_prepare | hold_sync | backend | guest_host | gpu |
|---:|---:|---:|---:|---:|---:|---:|
| 48.1 | 47.8 | 66.3 | 74.3 | 42.1 | **221.6** | **151.7** |

`sync_prepare` + `hold_sync` ≈ **140.6 ms** — the texture staging/detile/upload bill the model
calls prep+sync. Neither term was cut on tip `0d91a216` before this branch. (`prep` here is
execute remirror/prep, not texture prepare.)

## Change

Reuse macimage `Layout::runs` (already on tip: `0eba7058`) + host-cut GPU detile, with the
batch-flush fix so we do **not** regress to wait-per-texture:

1. `VICTORY_GPU_DETILE` (default on): sampled textures that resolve to one pool run plan
   `Layout::runs` in `prepare` (no CPU linear staging) and `upload_texture_runs` wraps the
   title pages and blits on the GPU into the texture the GPU reads.
2. One blit command buffer per `sync_apply` (`flush_texture_uploads`) — host-cut measured
   wait-per-texture at **sync_prepare 227 / hold_sync 855**; batch restores one wait.
3. DXGI 115 and sparse maps stay on the CPU path.

Commit: `9ecd96be` `gpu: detile from wrapped title pages (batched blit)`.

## Offline proof

| check | result |
|---|---|
| `cargo test -p victory-formats --lib runs_match_detile` | ok |
| `cargo test -p victory-gpu --lib gpu_detile_runs_match_cpu_detile` | ok — **byte_diffs 0** |
| arm64 release build (`target-hsync-arm`, `aarch64-apple-darwin`) | ok, sha16 `aeca8d6eb47bc17d` |
| `victory-host-replay` synth `host-synth-follow` `--follow-changed` | host **230.5** IN_BAND vs 221.6±55.4; follow 37.1 / sync **193.4** (hash stand-in over sizes — **named gap**: offline sync does not model GPU detile) |

## Whole-frame game A/B

| leg | n | wall | host | follow | prep | sync_prepare | hold_sync | backend | gpu | draws | cmds | passes_c |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| quoted 441 | 1535 | 360.8 | **221.6** | ~71† | ~74† | 66.3 | 74.3 | ~18† | 151.7 | 4326 | 8651 | 107 |
| after GPU detile | — | — | — | — | — | — | — | — | — | — | — | — |

† model split from the brief; field medians in the table above.

Attempted arm-fast runs on this binary (shared `game.lock`, high ids):

| run | launch (UTC) | last log | frames | draws_max | note |
|---|---|---|---:|---:|---|
| 960 | 13:09:52 | 13:09:59 | 77 | 1 | dead ~7s; no `ARM EXIT` |
| 980 | 13:23:18 | 13:23:27 | 200 | 2 | dead ~9s; no `ARM EXIT` |
| 990 | 13:34:53 | 13:35:02 | 194 | 2 | dead ~9s; no `ARM EXIT` |

No DiagnosticReports for these exits. Harness never printed `ARM EXIT` → process tree killed
before the script returned (foreign `victory` / ladder on `wt-ov3` held the machine; lock
contended). **No world window** (draws≥1500) on this binary this session.

## How close to host ~33

Even with GPU detile landing cleanly, honest residual on the host path:

| term | after GPU detile | why it remains |
|---|---|---|
| follow | ~47 (already cut elsewhere) | dirty-range resign; not this commit |
| prep (remirror) | ~48 on 441 fields | needs write oracle; prefer `VICTORY_FOLLOW_CHANGED` dirty pool ranges |
| sync hash | still full CPU read of changed tiled bytes | change detection |
| hold_sync wait | one blit-CB wait per `sync_apply` | until detiles fold into title submit CBs |
| backend | ~18–42 | encode; not this commit |
| DXGI 115 / sparse | CPU detile | cannot GPU-wrap |

**prep+sync cannot fall to a few ms from this change alone** while hash + remirror + one GPU wait
remain. Toward host ~33 needs those residuals cut too; GPU detile removes the **219 MB CPU
staging/detile/upload** slice of sync, not the whole host.

## Status

- **CONFIRMED**: tip baseline quote 441 (host 221.6 / gpu 151.7); prep+sync are the texture
  staging terms (`sync_prepare`+`hold_sync` ≈ 140.6 on 441 fields); `Layout::runs` /
  `gpu_detile_runs_match_cpu_detile` **byte_diffs 0**; batched GPU detile committed; arm64
  build green; offline host replay IN_BAND (sync hash stand-in named gap).
- **ASSUMED**: on a quiet world window, `sync_prepare` / `hold_sync` fall vs 441 while
  `gpu` / `draws` / `cmds` / `passes_compute` stay flat; wall falls with host.
- **BLOCKED**: whole-frame host/wall after numbers and game pixel dump A/B — runs 960/980/990
  killed at ~7–9 s (menu, draws_max≤2); shared machine `wt-ov3` frame-overlap ladder held
  `game.lock` / foreign `victory`. No `pkill` from this worker. Re-queue arm-fast when the
  lock is idle for ≥330 s.
