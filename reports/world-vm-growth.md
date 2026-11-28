# World anonymous VM growth (~87k regions / ~6.4 GB)

Branch: `vibe/console-budget-footprint-639`  
Issue: #639 (console-budget footprint; anonymous VM after texture budget)

## Before (run 372 / coordinator 373, world, texture budget held)

`VICTORY_METAL_TEXTURE_BUDGET_MB=4348` + `VICTORY_TEXTURE_DROP_TOP_MIP=1`:

| Tag | Size | Regions |
|---|---:|---:|
| untagged (VM_ALLOCATE) | **6361 MB** | **86974** |
| IOAccelerator (graphics) | 4038 MB | 10362 |
| MALLOC_LARGE | 1942 MB | — |
| MALLOC_SMALL | 1770 MB | — |
| phys_footprint | ~14 GB | — |

Coordinator run 373 (build with `89825d74` gapless title-VA wrap):

| Phase | untagged VM_ALLOCATE | regions | notes |
|---|---:|---:|---|
| load | ~1415 MB | 858 | wrap path working for simple ranges |
| world | **6189 MB** | **80566** | frames wall 3.1 s, fps 0.32; footprint ~14 GB |

Average untagged region ≈ 6361 MB / 86974 ≈ **73 KB** ≈ one 64 KiB title page + Mach region overhead.

## Owning site (proved offline)

`NativeHost::span` → `ComputeBackend::wrap_title_span` → `victory_metal::mem::Stitch`:

1. `mach_vm_allocate` one anonymous range for the view.
2. One `mach_vm_remap` **per Stitch piece**.
3. Each FIXED remap splits the allocation → **one VM region per piece**, kept for the run.

Unit proof: `victory-metal` `stitch_of_n_pages_makes_about_n_vm_regions` (64 remaps → ~64 regions);
`stitch_of_one_contiguous_run_is_about_one_region` (one remap of 64 pages → ≤2 regions).

### Why `resolve_view` fails for the world arena

`PoolTable::resolve` refuses a range over a gap, two pools, or mappings that are not next to
each other in the pool. The documented 174 MiB culling view is **three non-adjacent runs of one
pool** → refusal reason **`pool mappings not adjacent`** (`PoolTable::resolve_refusal`; unit
`a_two_run_pool_view_stitches_one_piece_per_run`).

Gapless + mapped title VA still prefers `wrap_title_memory` (`pieces=0`). When that wrap is not
taken, span logs `wrap_skip`:

| `wrap_skip` | meaning |
|---|---|
| `title_gap` | covering has a title-address hole |
| `title_unmapped` | title VA not readable in this process (unit-test page-table keys) |
| `title_wrap_refused` | Metal `newBufferWithBytesNoCopy` refused the range (multi-region VA) |

`VICTORY_TRACE_MEMORY` buffer lines report stitch piece counts; span-make lines also log
`resolve_refusal`, `wrap_skip`, `layout_pages`, and `pieces`.

## Fix (`96298c38`)

Stitch pieces are **coalesced per contiguous same-pool run**, not per 64 KiB title page
(`coalesce_span_pieces`). Bytes and order are unchanged: each run is still remapped at its
title offset into one anonymous alias.

| Case | pieces before | pieces after |
|---|---:|---:|
| 4 pages = 2 runs of 2 (unit) | 4 | **2** |
| documented 174 MiB / 3 runs | ~2784 | **~3** (ASSUMED; world remeasure blocked) |
| two pools, one page each | 2 | **2** (unchanged; `a_two_pool_view_…`) |

Tests: `coalesce_span_pieces_joins_contiguous_pool_runs`,
`a_two_run_pool_view_stitches_one_piece_per_run` (fails without coalesce: 4 pieces),
`a_mapped_gapless_title_range_wraps_instead_of_stitching`,
`a_two_pool_view_uses_pool_pointers_and_keeps_replaced_spans`,
`heap_tests` + `mirror_tests` green (77 passed).

## After

| Phase | untagged VM_ALLOCATE | regions | IOAccelerator | phys_footprint | notes |
|---|---:|---:|---:|---:|---|
| Before world (372 / 373) | 6189–6361 MB | 80566–86974 | ~4038 MB | ~14 GB | given |
| Load (this tip, ~12 s) | — | — | — | — | crashed before world |
| After world (this tip) | — | — | — | — | **not measured** |

### World remeasure blocked

Headless `x86_64-apple-darwin` victory on this tip with `runs/victory-manual.env` + texture budget
flags still dies before world frames / span TRACE:

```
VIctory: unhandled exception 0xc000001d at image+0x55ff714
```

Same RVA as earlier footprint-639 attempts. Log shows no `memory by kind` / `resolve_refusal` /
`title range over several` lines; never reaches the world. Offline proof of the owning site and
run-coalesce fix stands (Stitch region tests + two-run unit test + heap/mirror green).

Expect once a world run lands: `resolve_refusal=pool mappings not adjacent` on arena spans;
`pieces` near the run count (handful), not `layout_pages`; untagged region count no longer
scaling with streamed title pages from Stitch; IOAccelerator still bounded by the texture budget
flags; 3 s frame stall clears if it was region/lock thrash from ~80k remaps.
