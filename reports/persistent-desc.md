# Persistent descriptor mirror — update only what the title wrote

Date: 2026-11-28  
Branch: `arch/persistent-desc` (from `perf/arm-store-hook`)  
Offline design + code + tests only (no game run).

This is **L3** of `reports/console-vs-mac.md` (frame-replay architecture: “Persistent / dirty
descriptor remirror”). The user brief calls the same layer **L1** of that console model.

## Why (console model)

The console GPU reads the title’s descriptor records straight from memory. On Mac the host
**re-scans and re-mirrors** bound tables every submission (`prep` ~51 ms includes remirror). The
title rewrites ~40–82k records a frame into **ring heaps**; most of a ~532k-entry bound scan finds
records that did not change. Dense host entries already live for the heap’s life
(`docs/host-lock-third-pass.md`); the missing piece is **not visiting** clean pages.

## Design

### Flag

`VICTORY_PERSISTENT_DESC=1` — **off by default**. When on (macOS):

1. Arms the same heap dirty signal as `VICTORY_CHANGE_PROPORTIONAL` (store-hook on aarch64 with a
   rebuilt lift runtime; write-watch under Rosetta).
2. After a successful remirror of a bound table, remembers its `(pool gen, resource epoch, spans)`
   in `PersistentTables` (cross-submission; unlike `clean_tables`).
3. Next submission: if that mark still matches **and** the watch is armed and not overflowed,
   `remirror_tables` visits **only** index ranges overlapping dirty pages; host entries on clean
   pages are left alone.
4. Otherwise: full bound span (today’s path), still with per-page skip loads when the signal is up.

Textures are **not** armed by this flag alone (that stays on `VICTORY_CHANGE_PROPORTIONAL`).

### The signal

| Source | When | Precision |
|---|---|---|
| Arm64 **store hook** (`reports/arm-store-hook.md`) | Native host + lift, hook symbols present | Page of each shared/`sst*` store into an armed heap range; no faults |
| Write-watch | Rosetta / no hook | First write fault per page per interval |
| Ring write pointer | — | **Not used.** No host-visible, title-stable ring cursor without game-specific knowledge; dirty pages are the portable oracle |

Consumers: `change_proportional::dirty_only_ok`, `sorted_dirty_pages`, `dirty_index_ranges`.

### The mirror

- Host heap entries (dense stamps / Metal slab ids) **persist** across frames already.
- Persistent mode makes **work** proportional to written pages: no index walk and no record load on
  clean pages once deps are stamped.
- Device `Create*View` / `CopyDescriptors` still call `mirror` and update stamps in place; clean
  pages with current stamps stay correct without a remirror visit.

### Correctness surface

| Must still recheck / full-scan | Why |
|---|---|
| Pool mapping generation change | Stamp `memory` / resolve path invalid |
| Resource epoch / key version | View names a replaced or released resource |
| Span refresh (`spans_made`) | Span-backed buffer views |
| Released heap (`drop_heap`) | Persistent mark invalidated; no plain loads from released memory |
| View-kind / record bytes on a **dirty** page | Re-read and remirror as today |
| Never-armed watch / first interval | No silent skip — full scan |
| Dirty Sites overflow / publish failure | `dirty_overflowed` → full scan |
| Resource epoch bump mid-table | Remainder fails toward full exact loop |

**Fail toward the full scan, never toward skipping.**

**Ordering:** remirror runs under the host lock during submission prep (before encode). Watch ranges
are re-armed **after** submit (`glue`), so dirtiness covers title stores until the next prep — same
interval as change-proportional / sites.

### Arm lift-store prerequisite

The store-hook report: inlines in `rt.h` are baked into each lifted unit at compile time.

| Question | Answer |
|---|---|
| Needed for **this Rust change** offline? | **No** — unit tests use in-tree helpers / do not need the game lift dir |
| Needed for **in-game** store-hook dirty pages? | **Yes** — stale units silently omit `sst*` notes → do not enable dirty-only skips until rebuilt (or keep write-watch) |
| Exact rebuild | See below |

```bash
# From the repo root; LIFT is your VICTORY_LIFT_DIR (outside the repo).
LIFT="${VICTORY_LIFT_DIR:?}"
cp crates/victory-recomp/src/rt.h crates/victory-recomp/src/rt_host.c "$LIFT/rt/"
clang -arch arm64 -O2 -Wno-unused -DRT_MULTI -dynamiclib \
  -I "$LIFT/rt" "$LIFT/rt/rt_host.c" -o "$LIFT/rt/librt.dylib"
# Then recompile lifted image units that #include "rt.h" against that header.
```

**Rebuild cost (estimate, not measured here):** `librt.dylib` alone is seconds; a full unit relift of
the title image is the large cost (tens of minutes class on a shared machine — same as any `rt.h`
inline change). This branch does not require that rebuild to land or to pass offline tests.

## Prediction (falsifiable)

From owned TRACE + offline ceilings (`reports/change-proportional.md`, console-vs-mac L3):

| Metric | Baseline (warm world) | With persistent dirty-only |
|---|---:|---:|
| Records visited / checked | ~532k bound | ~40k dirty-page records (~7.5%) |
| Records mirrored | ~40–82k writes | same order (only writes need writes) |
| `prep` / remirror share of ~51 ms | full scan + mirrors | **most of the scan term off**; mirror term stays with write count |

**Confirm run (human / agent with the game — not done here):**

```bash
# A/B same window, TRACE_FRAME_TIME=1. Prefer store-hook after librt+unit rebuild.
VICTORY_PERSISTENT_DESC=1 VICTORY_TRACE_FRAME_TIME=1 tools/macos/run-native.sh --headless --seconds N <game>
# Compare remirror / prep ms and descriptor remirror checked vs mirrored counts to flag off.
```

Reject if warm frames still show checked ≈ bound (signal never armed, overflow, or deps thrash).

## Offline confirmation

```text
$ cargo test -p victory-gpu --lib dirty_index_ranges_cover_only_overlapping_records_and_merge -- --nocapture
persistent-desc offline: indices 532000 → 40448 (dirty pages 79)
ok

$ cargo test -p victory-gpu -p victory-platform --lib
# victory-gpu: 607 passed; 0 failed; 15 ignored
# victory-platform: 12 passed
# includes dense_quick_mirrors_match_the_reference_host_through_random_writes
```

No game bytes in this report — counts and sizes only.

**In-game confirm:** not run (task: offline only). Verdict for frame ms: **ASSUMED** until a warm A/B with `VICTORY_TRACE_FRAME_TIME=1`.

## Commits (this branch)

1. Code: `VICTORY_PERSISTENT_DESC` + `PersistentTables` + dirty-range remirror + tests  
2. Docs: this report + `docs/native-host.md` blurb (+ `console-vs-mac.md` for L3 context)  
