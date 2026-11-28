# Harvest conflict: nested texture fan-out blew `sync_prepare` ~80×

Date: 2026-11-28  
Branch: `harvest/open-prs` (measurement); `perf/cpu-lock-contention` keeps across-texture only  
Prior: `reports/arm-parallel.md`, `reports/cpu-parallel.md`

## Measured failure (game)

| | wall | sync_prepare | hold_sync | fps |
|---|---:|---:|---:|---:|
| baseline (351) | 509 | 74 | 42 | 1.96 |
| harvest (360) | 7567 | 5986 | 841 | 0.13 |

`sync_prepare` 74 → 5,986 ms (n=46 world frames).

## Mechanism

**Duplicate nested fan-out** — not CHANGE_PROPORTIONAL, not a bad ContentHash.

| Scheme | Where | Fan-out |
|---|---|---|
| Across-texture (`VICTORY_PARALLEL_HOST`) | `textures::prepare` / probe reads | std workers (6, or cores−2 when flag on) |
| Within-texture (harvest `#604/#605/#610`) | `read_into`, `is_all_zero`, `detile_changed`, whole probes | rayon `par_chunks` / `par_iter` for ≥1 MiB |

`Job::read` on each prepare worker called `read_into` → `par_chunks_mut(1 MiB)`. Each chunk takes `PoolTable::read_mapped_with` (shared pool-map mutex). Nesting schedules ~`prepare_threads × rayon_pool` chunk tasks onto one map lock.

Warm memcpy without the map lock did **not** reproduce the loss — the lock (and in-game VM/compressor) makes nesting toxic.

## Pick on this tree

**Keep across-texture `VICTORY_PARALLEL_HOST`.** Harvested within-texture rayon is **not merged** here (inert by absence). If those paths return, gate them behind `VICTORY_TEXTURE_PARALLEL=within` with prepare workers forced to 1 — never both at once.
