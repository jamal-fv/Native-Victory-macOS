# Execute cost: where ~200 ms/frame goes, and a cut

Date: 2026-11-28  
Branch: `perf/execute-cost` (from `perf/arm-gpu-attr`)  
Offline only (no game run). Numbers below are from existing world logs
`main-next-000348` (Rosetta) and `next-000351` (arm64), plus the new
`VICTORY_TRACE_FRAME_TIME` parts this branch adds.

## Target (given; not re-derived)

```
arm64    (run 351): wall 483  lock_held 298  execute 201  sync_prepare 71  GPU 105
Rosetta  (run 348): wall 425  lock_held 331  execute ~208 sync_prepare 95  GPU 175
```

`execute` is the largest single CPU item once the GPU is only 22–43% busy.
Neither `CHANGE_PROPORTIONAL` nor `PARALLEL_HOST` touches it.

## Where the 200 ms goes (existing counters, world-ish frames)

World-ish = `execute > 150` and `cmds > 2000`, wall `< 2000` (arm) / all world-ish (Rosetta).
Medians:

| Part | Run 348 (Rosetta) | Run 351 (arm64) | Notes |
|---|---:|---:|---|
| `execute` | 187.7 | 209.6 | Sum over `executes` (~28–40) per present |
| `prep` | 62.7 (33%) | 51.1 (24%) | Per-command resolve / remirror / root args |
| nested `remirror` | 38.0 | 27.2 | Inside `prep`; O(bound tables)×cmds, mitigated by `table_clean` |
| `backend` | 62.6 (34%) | 26.5 (13%) | `submit_passes` (enc_* + commit + CB setup) |
| nested `enc_*`+`commit` | ~30 | ~12 | Metal encode is small vs prep/gap on arm |
| **gap** `execute−prep−backend` | **72.9 (33%)** | **129.7 (63%)** | Untimed before this branch |
| of which `refresh_spans`+`twin` | ~8.5 | ~19.4 | Already timed; rest was opaque |

Gap residual after `refresh_spans`+`twin` ≈ **110 ms** on arm, weakly correlated with
`cmds` (r≈0.14): a large fixed-ish cost of building `Dispatch`/`Draw`/`Pass` from prep
(and empty fence-signal executes from `Title::pump`), not of Metal encode.

**Why each part is O(submitted), not O(changed):**

1. **`prep` / `remirror`** — every kept draw/dispatch remirrors its bound tables and rebuilds
   root argument bytes, even when the previous command in the same submission used the same
   PSO, heaps and root slots. `table_clean` skips *scans* within one preparation scope; it
   does not skip `translated_args` / resolve.
2. **Pass construction (former gap)** — every kept command cloned `RootArgs` into
   `Dispatch`/`Draw` and allocated a `resources` Vec, regardless of identity with the previous
   command.
3. **`backend` / `enc_*`** — one Metal bind+dispatch per command in the pass (encode is cheap
   on arm; Rosetta pays more in ObjC). Bound to everything submitted.

## Instrumentation (commit 1)

Under `VICTORY_TRACE_FRAME_TIME=1` (still off by default):

| Field | Meaning |
|---|---|
| `follow` | `follow_title_pages` |
| `group` | Twin copies + pass grouping + building `Dispatch`/`Draw`/`Pass` from prep |
| `resident` | `make_resident` |
| `prep_reuse` | Count of preparations replayed (see below) |

`execute ≈ refresh_spans + follow + prep + group + resident + backend` (overlapping nested
timers still apply for remirror/twin/enc_*).

## Cut (commit 2)

**`VICTORY_PREP_REUSE` (default on; `=0` restores full prep).**

When a kept draw/dispatch has the same PSO, binding, root slots, heaps and threads as the
previous kept command in this `execute` (groups may differ if the binding does not embed
`DISPATCH_THREADS`), remirror + `translated_args` are skipped and the previous `Prep` is
cloned; only indirect/count addresses are re-resolved. Root args are then **moved** into
`Dispatch`/`Draw` (no second clone).

Test: `consecutive_identical_dispatches_reuse_prep` — eight identical affine dispatches,
`prep_reused ≥ 7`, GPU output matches a fresh prep.

## Falsifiable predictions (coordinator run)

| Change | Predicted `execute` drop (world med) | Confirm |
|---|---|---|
| Prep reuse on long identical compute runs | **15–35 ms** off `prep` (and matching drop in `execute`); `prep_reuse` thousands/frame when title re-records the same root | A/B: default vs `VICTORY_PREP_REUSE=0`, same window, `VICTORY_TRACE_FRAME_TIME=1` |
| Moving RootArgs into passes (no clone) | **5–15 ms** off `group` / gap | Same A/B; `group` should fall even when `prep_reuse=0` |
| Combined | **~25–50 ms** off `execute` on arm if reuse rate is high; less if most cmds change roots/groups with `DISPATCH_THREADS` | Run after this branch lands; compare medians of world-ish frames |

If `prep_reuse` stays near 0 on a warm world frame, reject the “title re-records identically”
half of the claim for that scene (roots/groups change every command). If `group` stays
≈110 ms with reuse on and RootArgs moved, the residual is elsewhere (fence-only CBs,
allocator traffic in `resources` Vecs) — next lever.

## Prove (offline)

```
export PATH="$(rustup run 1.98.1 rustc --print sysroot)/bin:$PATH"
cargo test -p victory-gpu -p victory-metal -p victory-platform -p victory-hle -j6 -- --test-threads=4
```

```
victory-hle:      606 passed; 0 failed; 15 ignored
victory-gpu:      301 passed; 0 failed; 1 ignored (+ named reuse test ok)
victory-metal:     76 passed; 0 failed; 1 ignored (+ mesh/render/resources ok)
victory-platform:  10 + 12 passed
consecutive_identical_dispatches_reuse_prep ... ok
```

Game was not run. Tip: `a238601c`.
