# Arm64 change signal: per-frame host cost ∝ what the title wrote

Date: 2026-11-28  
Branch: `perf/arm-change-signal` (from `parity/final`)  
Extends: `../wt-arch/reports/change-proportional.md` / `reports/change-proportional.md`

## Root cause (established; not re-derived)

A world frame is ~420–520 ms of **host CPU**, dominated by work that scales with what is
**bound**, not what **changed**:

| Term | Cost | Bound-scaling today |
|---|---|---|
| Texture sync | ~200 ms; ~110 MiB re-read / hashed / detiled | Native path hashes and reads whole staging ranges; under Rosetta `fault_tracking()` is false so even the block tracker cannot see writes |
| Descriptor remirror | ~82k records / ~532k table entries checked | Title rewrites ~40k records/frame with plain stores; no device call reports them |

`reports/change-proportional.md` shipped a flag-gated write-watch dirty skip for **descriptor
heaps** only, and refused texture pools under Rosetta (issue #1: masked-store straddle hang).
On **arm64** (native host + lift) that refusal does not apply: faults resume, and the lift's
stores are ours. This design extends the same flag to textures there.

## How a title store reaches the host

Two mechanisms can mark a page (or a record / texture) dirty. This task ships **(A)** and
specifies **(B)** as a separate deliverable — it is not half-built here.

### (A) Write watch — shipped under `VICTORY_CHANGE_PROPORTIONAL=1`

`crates/victory-platform/src/watch.rs`: `mprotect` pages read-only → title store faults →
loader `seh/signal` → `on_write_fault` → open page RW, record page base in the dirty table
(`DIRTY`, 4096 slots), return so the store retries.

| | Descriptors | Textures (arm64 only) |
|---|---|---|
| Ranges armed | Each live heap's record span (`NativeHost::heap_ranges`) | Staging `[base, base+size)` of watched textures that fit after heaps in the 64-slot range table |
| When armed | End of `ExecuteCommandLists` / glue submit (after remirror + sync have consumed the prior interval's dirty set) | Same call: heaps first, then texture ranges into remaining slots |
| Page size | OS page: **16 KiB** native arm64; 4 KiB under Rosetta x86-64 | Same |
| Cost per first write | One fault + `mprotect` + dirty-table insert; later stores to the opened page are free until the next arm | Same |
| Cost when idle | None beyond the RO protection (reads of RO pages are fine; prepare still reads) | Same |

**Why write watch for this task:** it already exists, is signal-safe, is proven on descriptor
heaps (`VICTORY_TRACE_DESCRIPTORS=sites`), and on arm64 has no Rosetta EmulateForward hang.
Dirty pages are the shared oracle remirror and texture sync both consult.

### (B) Lifter store hook — separate deliverable (not built here)

The arm64 lift (`crates/victory-recomp`) owns every store the title makes. A later task can
emit a cheap call (or bit-set) on stores whose effective address falls in a watched range,
feeding the **same** dirty-page table (or a denser record/texture key set) without a fault.

| | Write watch (A) | Store hook (B) |
|---|---|---|
| Needs lifter change | No | Yes |
| Per-write cost | Fault + mprotect on first write/page/interval | A few instructions per watched store (or per first store/page if the hook mirrors the open-once rule) |
| Correctness surface | Same as sites diagnostic | Must cover every store the lift emits into watched memory (including SIMD / unaligned) |
| Fallback | Overflow / unwatched → full read | Missed hook → silent skip (**unacceptable**); must fail toward full read |

**Deliverable for (B):** a lifter pass that, when `VICTORY_CHANGE_PROPORTIONAL=1`, instruments
stores into ranges published by the host (or a compact bloom/bitset of watched page bases),
calls into `victory_platform::watch::mark_dirty` (or a batch API), and is proven with offline
litmus tests that every store into a watched page dirties it. Until that lands, (A) alone is
the dirty oracle.

## Address → key mapping

| Kind | Fault / dirty page | Host lookup |
|---|---|---|
| Descriptor | `page = addr & !(page_size - 1)` | `heap_at(addr)` → `(heap, index)`; every record whose `[handle, handle+step)` overlaps `page` is dirty. Remirror only those (plus never-mirrored / dep-invalid). Already in `skip_clean_record`. |
| Texture | same page base | Texture key whose staging `[base, base+len)` covers `page` (`Watch.entries` in `textures.rs`). A key with **any** overlapping dirty page is dirty for the interval. |

Host (device) writes into a watched page also open it and mark it dirty; a later remirror /
sync of that page is then a cheap stamp match if the device path already updated the host
view. Preferable later: clear dirtiness around known host writes so device traffic does not
inflate the dirty set (not required for correctness).

## Correctness

**Must still do** (unchanged when the flag is off; still required when on):

1. Mirror any bound descriptor whose bytes / pool generation / resource epoch no longer match
   the last stamp; mirror never-mirrored entries.
2. Honour mapping / resource / span dependency invalidation (`clean_tables` deps).
3. Device `Create*View` / `CopyDescriptors` paths that already call `mirror` keep doing so.
4. First interval after enable (watch never armed): treat all bound pages as dirty (full scan).
5. Upload any texture never successfully uploaded (`unloaded`), and any texture whose staging
   was **not** in the armed range set for the interval (unwatched → fully dirty).
6. When the dirty table overflows, or `armed()` is false: full remirror / full texture read for
   that interval.

**May skip when the flag is on, the watch was armed for the previous interval, and dirtiness
did not overflow:**

1. Bound descriptor records on pages with no write fault since the last arm **and** a current
   stamp against current deps — do not load or compare those bytes.
2. On aarch64: textures that were armed, already uploaded, and have **no** dirty page
   overlapping their staging — do not enter `prepare` (no read / hash / detile).

**Not claimed this ship:** page-granular read inside a dirty texture (only dirty pages of a
large staging range). A single dirty page still causes a whole-texture `Job::read`. The offline
measurement prints the page-level ceiling; a tiled cache + partial detile is a follow-up. Key-
level skip is what removes the ~110 MiB when most bound textures are untouched.

**Why a skipped read cannot lose a GPU-needed update:** a title store into an armed page must
fault (or, under (B), hit the hook) before the store completes; that marks the page dirty;
sync/remirror run before the next arm and therefore see the mark. An unarmed range is treated
as dirty. Overflow forces a full scan. The only silent-loss mode would be a store that neither
faults nor hooks into a range we claimed was watched — (A) prevents that by `mprotect`; (B)
must prove the same.

## Arm-specific path vs Rosetta

| | Rosetta (x86_64 host) | Arm64 native + lift (`cfg(target_arch = "aarch64")`) |
|---|---|---|
| Descriptor dirty skip | Yes, flag-gated (plain-store dominant; residual straddle documented in change-proportional.md) | Yes |
| Texture ranges armed | **No** — same hang class as issue #1 | **Yes** when the flag is on |
| `VICTORY_CHANGE_PROPORTIONAL` | Heaps only | Heaps + textures |
| Page size in model | 4 KiB | 16 KiB |

Gate for texture arming and skip: `change_proportional::enabled() && cfg!(target_arch = "aarch64")`.
(`victory_gpu::fault_tracking` is the Windows/Wine block tracker; the native macOS host has no
that module — aarch64 is the portable stand-in for “faults resume”.) Rosetta x86_64 builds keep
today's descriptor-only behaviour.

## Fallback (fail toward full read)

| Condition | Behaviour |
|---|---|
| Flag off | Today's full remirror / full texture sync path |
| Watch never armed this process | No skips |
| Dirty table overflow (`dirty_overflowed`) | No skips this interval |
| Heap / texture past the 64 range slots | That heap/texture treated as fully dirty (full check / full read) |
| Texture not in the armed-key set | Full read (even if some other texture's page dirtied) |
| Not aarch64 (Rosetta x86_64 host) | Textures not armed; descriptor path unchanged |

Never: “unwatched ⇒ assume clean.”

## Prototype shape (this branch)

1. **Design** — this file.
2. **`change_proportional`**: `textures_ok()` (= flag ∧ aarch64); `skip_clean_texture`; remember
   which texture keys were armed; pure helpers + **arm64 16 KiB** offline measurement tests.
3. **`glue` submit**: when the flag is on, `watch(heaps ++ texture_ranges)` (heaps first);
   record armed texture keys. When only sites is on, heaps alone as today.
4. **`textures` sync**: when `textures_ok` and armed, drop already-uploaded keys whose staging
   has no dirty page from the job set.
5. **Docs** — `VICTORY_CHANGE_PROPORTIONAL` blurb in `docs/native-host.md` updated for arm64
   textures.

Default remains **off**. No game run required to verify the gate or the work math.

## Offline measurement (no game)

Modelled frame, OS page as parameter (4 KiB Rosetta / 16 KiB arm64):

| Surface | All bound | Dirty-only | Notes |
|---|---|---|---|
| Descriptor records checked | 532 000 | ~40 064 (4 KiB) / ~40 448 (16 KiB) | 16 KiB / 32 B = 512 records/page → 40k changed ⇒ 79 dirty pages ⇒ 79×512 checked |
| Texture bytes (key-level: 1/10 of textures dirty) | ~110 MiB | ~11 MiB | Matches key-level skip |
| Texture bytes (page-level ceiling, 1/10 pages) | ~110 MiB | ~11 MiB | Follow-up; printed by the ignored test |

Unit tests always on; ignored test prints both page sizes under `--ignored --nocapture`.

## Store-hook follow-up (explicit deliverable)

**Title:** Lifter store hook for change-proportional dirty pages  
**Repo surface:** `crates/victory-recomp` (+ thin API on `victory_platform::watch`)  
**Acceptance:** offline litmus — every store into a watched page marks it dirty without needing
`mprotect`; overflow / uninstrumented class fails toward full read; flag default off; no game
bytes in the repo.  
**Out of scope here:** any lifter IR / emit change in this branch.
