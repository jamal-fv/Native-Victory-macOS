# Lock-batch redesign: drop the pending queue

## Defect in the pending-queue design

`VICTORY_LOCK_BATCH` queued `mirror` / `root_table` / `dispatch` into
`PENDING_MIRRORS` / `PENDING_LIST` (a second global `Mutex`), then
`take_pending_for` partitioned the whole vec on every take. Ops applied on a
later TITLE take → reordering and GPU idle (`gpu ≈ wall`).

| run | design | n | wall | cmds | draws | passes_c | gpu | lock_wait | lock_takes |
|-----|--------|---|------|------|-------|----------|-----|-----------|------------|
| 380 | baseline (pre-batch) | 211 | 544 | 9156 | 4548 | 107 | 171 | 1790 | 43188 |
| 389 | pending queue | 221 | 872 | 9046 | 4480 | 87 | 728 | 1051 | 12173 |
| 390 | + Close/submit drain | 193 | 1119 | 9029 | 4460 | 87 | 1078 | 1078 | 12224 |

`PENDING_LIST` / `PENDING_MIRRORS` / `take_pending_for` / `apply_pending_list_op`
are deleted.

## Attempt: park TITLE across COM returns (run 393)

Hold `TitleGuard` in TLS across consecutive same-target FFI calls, apply
immediately. `lock_wait` fell; wall/gpu did not.

| run | n | wall | cmds | draws | passes_c | gpu | lock_wait | lock_takes |
|-----|---|------|------|-------|----------|-----|-----------|------------|
| 393 | 271 | 814 | 9063 | 4519 | 87 | 774 | 1088 | 12059 |

Parking TITLE through the game's inter-call gaps blocks timer/submit
(`hold_timer` 11→96, `passes_c` 107→87). Rejected.

## Replacement (shipped)

- Singular `mirror` / `root_table` / `dispatch` / `with_list`: one TITLE take,
  apply immediately, release (no cross-COM park).
- Explicit `with_held_run` shares one take for a same-target burst **inside one
  call stack** (tests + `mirror_ranges` fallback). Soft limit 256 ops.
- `Close` / `submit` / `locked` call `end_held_run`.

### World medians (quarantined, draws≥1000)

| run | design | n | wall | cmds | draws | passes_c | gpu | lock_wait | lock_takes |
|-----|--------|---|------|------|-------|----------|-----|-----------|------------|
| 380 | baseline | 211 | 544 | 9156 | 4548 | 107 | 171 | 1790 | 43188 |
| 404 | no-park immediate | 207 | 336 | 9163 | 4549 | 107 | 151 | 1239 | 42891 |

404: `diag-404.log`, 180 s PID-scoped, budget 4348, no concurrent cargo/game.
`wall` 336 < 544, `gpu` 151 ≈ 171, `passes_c` 107, `cmds`/`draws`/`dispatches`
match baseline within noise. `lock_wait` 1239 (below baseline 1790; not as low
as the unsafe pending/cross-COM ~1050 because acquires are not coalesced across
COM returns).

### Site table (404, mid-world)

Low per-site waits once the frame is in the world; `lock_takes` ≈ baseline
(singular takes). Cross-COM coalesce is intentionally absent.

### Before/after call sites

| site | pending-queue | shipped |
|------|---------------|---------|
| `mirror` | push `PENDING_MIRRORS` | `with_run_title(Mirror)` one take + apply |
| `root_table` / `dispatch` | push `PENDING_LIST` | `with_run_list` one take + apply |
| `with_list` | drain pending then take | same-list `with_run_list` |
| `mirror_ranges` (batch off) | loop `mirror` | `with_held_run(Mirror)` around the loop |
| Close / submit | drain pending | `end_held_run` only |

## Pixel proof

Wall-clock `VICTORY_FRAME_DUMP` at t=200s for LOCK_BATCH on vs off is **not**
frame-aligned (different presents at that second):

- on:  sha256 `5007676baae82de3…`  bytes 6220817
- off: sha256 `9f5b0586cd5f9427…`  bytes 6220817
- byte_diffs 3052199 (timing skew, not a useful identity check)

Ordering bar from work counts on 404 vs 380: cmds 9163/9156, draws 4549/4548,
passes_c 107/107, dispatches 4881/4883.

## Unit tests

`native::glue::lock_batch_tests`: `with_held_run` one take for many ops;
singular COM calls do not park TITLE across calls; `finish_list` ends an open run.
