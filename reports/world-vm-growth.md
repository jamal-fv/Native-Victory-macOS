# World anonymous VM growth (~87k regions / ~6.4 GB)

Branch: `vibe/console-budget-footprint-639`  
Issue: #639 (console-budget footprint; anonymous VM after texture budget)

## Before (run 372, world, texture budget held)

`VICTORY_METAL_TEXTURE_BUDGET_MB=4348` + `VICTORY_TEXTURE_DROP_TOP_MIP=1`:

| Tag | Size | Regions |
|---|---:|---:|
| untagged (VM_ALLOCATE) | **6361 MB** | **86974** |
| IOAccelerator (graphics) | 4038 MB | 10362 |
| MALLOC_LARGE | 1942 MB | — |
| MALLOC_SMALL | 1770 MB | — |
| phys_footprint | ~14 GB | — |

At load the same process was ~7.08 GB (VM_ALLOCATE 1712 MB). World frames: ~7 in ~5 min; `lock_wait` ~60 s summed.

Average untagged region ≈ 6361 MB / 86974 ≈ **73 KB** ≈ one 64 KiB title page + Mach region overhead.

## Owning site (proved offline)

`NativeHost::span` → `ComputeBackend::wrap_title_span` → `victory_metal::mem::Stitch`:

1. `mach_vm_allocate` one anonymous range for the view.
2. One `mach_vm_remap` **per pool piece** (typically one 64 KiB title page).
3. Each FIXED remap splits the allocation → **one VM region per piece**, kept for the run (and until GPU work on retired spans finishes).

Unit proof: `victory-metal` `stitch_of_n_pages_makes_about_n_vm_regions` (64 remaps → ~64 regions).

`title_alias` / `wrap_title_memory` over an already-mapped title VA adds **no** new anonymous regions (documented for #258; footprint unchanged through a 174 MiB wrap). Gapless multi-pool views were taking the Stitch path first, so the cheap wrap never ran for world arenas.

`VICTORY_TRACE_MEMORY` buffer lines now report:

- pool mapping count
- `N stitched with P pieces` vs `title wraps` (`pieces=0`)

So a world log can show stitch piece count tracking the untagged region growth.

## Fix

For a gapless covering whose title VA is mapped readable in this process, `span` uses `wrap_title_memory` on that VA (`pieces=0`). Unmapped / non-local title VAs (unit-test page-table keys) and gapped ranges still Stitch pool pointers.

Test: `a_mapped_gapless_title_range_wraps_instead_of_stitching` (fails without the preference: two stitch pieces). Existing `a_two_pool_view_uses_pool_pointers_and_keeps_replaced_spans` still stitches fake VAs.

## After

| Phase | untagged VM_ALLOCATE | regions | IOAccelerator | phys_footprint | notes |
|---|---:|---:|---:|---:|---|
| Before world (run 372) | 6361 MB | 86974 | 4038 MB | ~14 GB | given |
| Load (this tip, ~75 s) | 160 MB | 373 | ~16 KB | ~0.3 GB | crashed before world |
| After world (this tip) | — | — | — | — | **not measured** |

### World remeasure blocked

Headless `x86_64-apple-darwin` victory on this tip (arm env + `VICTORY_LIFT_DIR=…/lift-arm64`, budget flags set) dies at ~+75 s / frame 0:

```
VIctory: unhandled exception 0xc000001d at image+0x55ff714
```

Same RVA as the earlier footprint-639 attempt on this branch (before the span change). No `memory by kind` / span lines; never reaches the world. Offline proof of the owning site and fix stands (Stitch region test + mapped wrap unit test).

Expect once a world run lands: stitch piece count near 0 on gapless arena views; untagged region count no longer scaling with streamed title pages from Stitch; IOAccelerator still bounded by the texture budget flags.
