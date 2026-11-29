# Encode replay: record host work once, skip on unchanged frames

Date: 2026-11-29  
Branch: `perf/encode-replay-fix` (from `perf/encode-replay` @ `e341c9cf`)  
Device: Apple Silicon (arm64 host build)

## Why

Quiet-box / world host is the lock term. Quoted baselines (not re-derived):

| source | wall | host | gpu | notes |
|---|---:|---:|---:|---|
| run **600** | **282.5** | **224.3** | **95.5** | hold_timer 95.1 inside host |
| run **830** (pre-wave64) | **313** | **239** | **251** | takes 42718 |
| run **831** (consolidated) | **362** | **160** | **227** | takes 20857; host fell, wall rose (overlap lost) |
| run **960** (partial, crashed) | — | **~180** | **~91** | takes **13659**, follow_skip **466217**; incomplete fence → rc=3 @ frame 2673 |

`host.execute` / pump remains ~114 ms after lock-holds moved `hold_timer` 95 → ~12. The console driver records once; we re-walk, remirror, and re-encode every present.

## Crash (run 960) and side effect

Timer warned `pending queue work or incomplete fence: fence … signal of 24 requested 6.7s … 26.7s`, then title crash handler rc=3 at frame 2673.

**Side effect that was skipped / mis-replayed:** prep-cache hit on a stream whose fingerprint ignored blit addresses (Copy/Fill hashed only a discriminant). Wrong `Prep` blit pointers wrote the wrong ranges; a memory wait ahead of a held `Signal` never retired, so the Signal stayed unsubmitted. A submit that already carries a wait or fence signal is also treated as side-effect-bearing and must not take the prep cache.

## What landed (biggest skip first)

| Commit theme | Switch | What is skipped / replayed | Still re-done / forced full prep |
|---|---|---|---|
| Pool dirty oracle | `VICTORY_FOLLOW_CHANGED` (default on; `=0` full walk) | Follow signature-checks only views over `PoolTable` dirty ranges; empty dirty (`pool_created` alone) returns immediately. Span refresh peeks the same dirty set. | Texture sync; descriptor remirror (store-hook / `CHANGE_PROPORTIONAL`); full follow when dirty is `Full` |
| Cross-execute prep replay | `VICTORY_ENCODE_REPLAY` (default on; `=0` off) | When pool dirty is empty, **waits and signals are empty**, and a **direct** (non-EI) stream fingerprint matches the previous execute: remirror roots, then reuse the cached `Prep` set (`encode_replay` count). Fence-only executes do not `take_dirty`. | Pass grouping; `submit_passes` Metal encode of a **new** CB; EI streams; **any wait/signal**; residency; texture sync |
| Fingerprint completeness | same | Fingerprint covers roots, views, copy/fill addresses, texture copies, clears, upscales, topology, EI fields | — |
| Same-PSO Metal binds | same switch | Consecutive draws/dispatches in one encoder skip a redundant `set*PipelineState` | Binding roots/heaps; dispatch/draw encode |

Honest limit: Metal cannot recommit an `MTLCommandBuffer`. Full frame ICB encode-once is the next architectural step (see `VICTORY_INDIRECT_COMMANDS`). Prep replay still remirrors so title descriptor stores land. **Named force-submit side effect:** non-empty `waits` or `signals` on `host.execute` (title Signal FIFO items and piece/epoch fences).

## Offline proof

```
cargo test -p victory-gpu --lib encode_replay -- --test-threads=1
cargo test -p victory-gpu --lib identical_list_replays_encode_prep -- --test-threads=1
cargo test -p victory-gpu --lib take_dirty_coalesces
cargo test -p victory-gpu --lib follow_changed_only_resigns
```

| Test | Result |
|---|---|
| `take_dirty_coalesces_maps_and_reports_empty_after_pool_created_alone` | ok |
| `follow_changed_only_resigns_views_over_dirty_ranges` | ok (check 1 / skip 1 vs full check 2) |
| `identical_list_replays_encode_prep_across_executes` | ok (`encode_replayed` rises; GPU words match; signal-free submits) |
| `encode_replay_never_skips_a_submission_with_a_signal` | ok (`encode_replayed` unchanged; fence 7 completes) |
| `distinct_copies_do_not_encode_replay_across_each_other` | ok (different dst → no prep hit) |

Note: full `native::host::mirror_tests` serial run SIGSEGVs in `view_addresses_never_dereference_native_resource_keys` on tip **with and without** this branch (pre-existing order-dependent fault). Isolated runs of that test pass.

## Whole-frame measure

Quarantine: `load` / `pgrep -x victory` / `pgrep -x cargo` clean; `lockf` on shared `/Users/jamalahmed/Desktop/Projects/gta6-as-compat/game.lock`; run **980**; arm64 `target-erfix-arm` sha16 `6f2b04492ed8c117` @ `21c018be`. Wait script requires 1-min load &lt; 5 and no cargo/victory before lockf. (Build finished before queue; other agent's victory held the lock at queue time.)

| leg | run | n | wall | host | execute/pump | gpu | draws | cmds | passes | overlap (wall vs host+gpu) | encode_replay / follow_skip |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|---|
| quoted 600 | 600 | | 282.5 | 224.3 | | 95.5 | | | | additive-ish | — |
| quoted 960 partial | 960 | | — (crashed) | ~180 | | ~91 | | | | — | follow_skip 466217; takes 13659 |
| after fix | 980 | | | | | | | | | | | queued |

### Pixel proof

`VICTORY_FRAME_DUMP=f250,<ppm>` vs run 940 f250.

| pair | sha256 | byte_diffs |
|---|---|---|
| 940 vs 980 f250 | TBD | TBD |

## Status

- **CONFIRMED:** Side-effect gate (waits/signals block prep replay) + full stream fingerprint; unit tests `encode_replay_never_skips_a_submission_with_a_signal`, `distinct_copies_do_not_encode_replay_across_each_other`, `identical_list_replays_encode_prep_across_executes`; arm64 release binary sha16 `6f2b04492ed8c117`.
- **ASSUMED:** Warm world `follow_skip` ≫ `follow_check`; `encode_replay` nonzero on quiet/direct **signal-free** pieces; host/wall fall with overlap preserved vs 600.
- **BLOCKED:** clean whole-frame host/wall/overlap + f250 pixel + no incomplete-fence — run 980 waiting on quiet box / game.lock.
