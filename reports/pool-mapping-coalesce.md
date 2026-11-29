# Title pool mapping coalesce (#639)

Branch: `vibe/console-budget-footprint-639`  
Commits: `7f646f46` (hle extend-on-map), `ae69f2c7` (PoolTable coalesce)

## Problem (run 374, `VICTORY_TRACE_MEMORY=1`)

Span/alias fix landed (`0 stitched`, `pieces=0`). Remaining Mach regions are the title's own
pool mappings:

| | title pools | mappings | span |
|---|---:|---:|---|
| Before (374, world) | 60 / 7767 MiB | **87162** | 838 wraps, 0 stitched |

Footprint (task brief / vmmap): untagged `VM_ALLOCATE` ~7.6 GB / ~118,310 regions (~67 KB/region).

Each title page/run was a separate `mach_vm_map` → one Mach region; the pool table kept one entry
per observer `mapped` event (~91 KB/mapping).

## Rule

When the title maps a range that is contiguous in **title address**, contiguous in **pool offset**,
and the mapping covering the page before it is still one **READ_WRITE** Mach region, **extend**
that mapping with one remap of the combined run instead of a new `mach_vm_map`. Join only inside
one title reservation (do not merge adjacent independent aliases).

**Split-on-unmap / protect / decommit:** a later unmap, protect or `VirtualFree(MEM_DECOMMIT)` of
part of a coalesced run must take effect. The host cuts the view (unmap) or changes protection on
the overlap (protect / decommit); the next extend refuses if the predecessor is no longer one
READ_WRITE region. Splitting is required, not optional.

## Fix

1. `xmem_physical::map` — `extend_adjacent` + `absorb_successor` (same reservation only); fresh
   scatter and `map_alias` map whole contiguous pool runs in one call.
2. `PoolTable::mapped` — join predecessor/successor with the same predicate so TRACE mapping
   counts scale with runs.

## Tests

| Test | Covers |
|---|---|
| `adjacent_page_maps_coalesce_into_one_view_and_region` | extend → one view / ~1 region; unmap middle splits; protect of one end leaves the other |
| `decommit_over_a_coalesced_run_keeps_pool_views_no_access` | `MEM_DECOMMIT` over middle of a coalesced run |
| `mapped_coalesces_adjacent_same_pool_runs_and_unmapped_splits_them` | PoolTable join + split-on-unmap |
| `a_range_over_adjacent_mappings_resolves_when_the_pool_continues` | still resolves; now one table entry for three pages |

## After (remeasure)

_Pending coordinator-style arm64 run with `VICTORY_TRACE_MEMORY=1` + `VICTORY_TRACE_FRAME_TIME=1`._

| | title pools mappings | untagged regions | world frame wall |
|---|---:|---:|---:|
| Before (374) | ~87162 | ~118310 | ~300–380 ms |
| After | — | — | — |

Target: mappings scale with **runs**, not pages.
