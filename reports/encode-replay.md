# Encode replay: record host work once, skip on unchanged frames

Date: 2026-11-29  
Branch: `perf/encode-replay` (from `vibe/console-budget-footprint-639` @ `6064911f`)  
Device: Apple Silicon (arm64 host build)

## Why

Quiet-box / world host is the lock term. Quoted baselines (not re-derived):

| source | wall | host | gpu | notes |
|---|---:|---:|---:|---|
| run **600** | **282.5** | **224.3** | **95.5** | hold_timer 95.1 inside host |
| run **830** (pre-wave64) | **313** | **239** | **251** | takes 42718 |
| run **831** (consolidated) | **362** | **160** | **227** | takes 20857; host fell, wall rose (overlap lost) |

`host.execute` / pump remains ~114 ms after lock-holds moved `hold_timer` 95 → ~12. The console driver records once; we re-walk, remirror, and re-encode every present.

## What landed (biggest skip first)

| Commit theme | Switch | What is skipped / replayed | Still re-done |
|---|---|---|---|
| Pool dirty oracle | `VICTORY_FOLLOW_CHANGED` (default on; `=0` full walk) | Follow signature-checks only views over `PoolTable` dirty ranges; empty dirty (`pool_created` alone) returns immediately. Span refresh peeks the same dirty set. | Texture sync; descriptor remirror (store-hook / `CHANGE_PROPORTIONAL`); full follow when dirty is `Full` |
| Cross-execute prep replay | `VICTORY_ENCODE_REPLAY` (default on; `=0` off) | When pool dirty is empty and a **direct** (non-EI) stream fingerprint matches the previous execute: remirror roots, then reuse the cached `Prep` set (`encode_replay` count). Fence-only executes do not `take_dirty`. | Pass grouping; `submit_passes` Metal encode of a **new** CB; EI streams; wait/signal; residency; texture sync |
| Same-PSO Metal binds | same switch | Consecutive draws/dispatches in one encoder skip a redundant `set*PipelineState` | Binding roots/heaps; dispatch/draw encode |

Honest limit: Metal cannot recommit an `MTLCommandBuffer`. Full frame ICB encode-once is the next architectural step (see `VICTORY_INDIRECT_COMMANDS`). Prep replay still remirrors so title descriptor stores land.

## Offline proof

```
cargo test -p victory-gpu --lib take_dirty_coalesces
cargo test -p victory-gpu --lib follow_changed_only_resigns
cargo test -p victory-gpu --lib identical_list_replays_encode_prep
cargo test -p victory-gpu --lib consecutive_identical_dispatches_reuse_prep
cargo test -p victory-metal --lib
```

| Test | Result |
|---|---|
| `take_dirty_coalesces_maps_and_reports_empty_after_pool_created_alone` | ok |
| `follow_changed_only_resigns_views_over_dirty_ranges` | ok (check 1 / skip 1 vs full check 2) |
| `identical_list_replays_encode_prep_across_executes` | ok (`encode_replayed` rises; GPU words match) |
| `consecutive_identical_dispatches_reuse_prep` | ok |
| victory-metal lib | 91 passed, 1 ignored |

Note: full `native::host::mirror_tests` serial run SIGSEGVs in `view_addresses_never_dereference_native_resource_keys` on tip **with and without** this branch (pre-existing order-dependent fault). Isolated runs of that test pass.

## Whole-frame measure

Quarantine: `load` / `pgrep -x victory` / `pgrep -x cargo` clean; `lockf` on shared `/Users/jamalahmed/Desktop/Projects/gta6-as-compat/game.lock`; run **950**; arm64 `target-encreplay-arm` sha16 `31970eb52c5d7aa4` @ `8cd7a1e2`. Wait script requires 1-min load &lt; 5 and no cargo/victory before lockf.

| leg | run | n | wall | host | execute/pump | gpu | draws | cmds | passes | overlap (wall vs host+gpu) | encode_replay / follow_skip |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| quoted 600 | 600 | | 282.5 | 224.3 | | 95.5 | | | | additive-ish | — |
| quoted 830 | 830 | | 313 | 239 | | 251 | | | | wall &lt; sum | — |
| quoted 831 | 831 | | 362 | 160 | | 227 | | | | wall ≥ sum (lost) | — |
| after | 950 | | | | | | | | | | | queued |

### Pixel proof

`VICTORY_FRAME_DUMP=f250,<ppm>` vs run 940 f250; offline present 320/320 cited from `reports/frame-trace-replay.md` (not re-captured).

| pair | sha256 | byte_diffs |
|---|---|---|
| 940 vs 950 f250 | TBD | TBD |

## Status

- **CONFIRMED:** DirtyRanges + FOLLOW_CHANGED unit tests; encode-replay prep reuse unit test (pixel-identical GPU words); Metal same-PSO skip; docs switches; arm64 release binary.
- **ASSUMED:** Warm world `follow_skip` ≫ `follow_check`; `encode_replay` nonzero on quiet/direct pieces; host ms falls with overlap preserved (wall ≤ host+gpu or improved).
- **BLOCKED:** after numbers + f250 pixel — run 950 waiting for quiet box (machine load was 13–22 with other agents' `cargo`); will fill when lockf + 360s headless finishes.
