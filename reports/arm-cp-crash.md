# Arm64 `VICTORY_CHANGE_PROPORTIONAL` SIGBUS (frame 1)

Date: 2026-11-28  
Branch: `perf/arm-cp-fix`  
Measured failure (not re-derived): `VICTORY_CHANGE_PROPORTIONAL=1` + `VICTORY_PARALLEL_HOST=1` → Bus error: 10 at frame 1; parallel host alone is fine.

## Root cause

On aarch64 the write watch arms pages with `mprotect(PROT_READ)`, but **nothing reopened them on fault**.

| Host | Fault path | Calls `on_write_fault`? |
|---|---|---|
| x86_64 (Rosetta) | `victory-loader` `seh/signal.rs` (installed from TEB setup) | Yes — before SEH |
| aarch64 (native + lift) | `victory-recomp` `rt_host.c` → `title::on_fault` → SEH | **No** (`seh/signal` is `cfg(x86_64)` only) |

So the first title store into an armed heap/texture page delivered SIGSEGV/SIGBUS, the runtime treated it as a guest access violation (or left the default disposition), and the process died with **Bus error: 10**. The ESR WnR bit was a secondary trap: Darwin can surface protection faults as SIGBUS without a reliable write bit; the x86 path’s `err & 2` check is not the arm64 contract.

Secondary risk (fail-toward-full-read, not the crash): arming ranges that are unmapped / NO_ACCESS / past a mapping. `mprotect` fails or a later touch SIGBUS on unmapped memory. Dirty skips must not claim those ranges were watched.

## Fix

1. **`rt_watch_install` / `RtWatchHook`** in `rt_host.c` / `rt.h`: on SIGSEGV/SIGBUS, call the hook with `(si_addr or FAR_EL1, pc)` **before** the SEH redirect. Non-zero ⇒ page reopened, retry at the same PC. No ESR WnR requirement (reads of PROT_READ do not fault).
2. **`victory_rt::install_watch_hook`** + **`title::arm64::install`** registers `on_watch_fault` → `victory_platform::watch::on_write_fault`.
3. **`watch::range_armable` / `armable_ranges`**: skip unmapped / NO_ACCESS / short mappings; `watch` only publishes armable ranges; a failed `mprotect` aborts that arm (opens pages, clears `ARMED`) so skips fail toward a full read. `change_proportional::arm` only records texture keys whose staging passed `range_armable`.

## Reasoning

Failing to reopen is a hard crash; skipping an unarmable range is the design’s existing fallback (unwatched ⇒ full remirror / full texture read). The production hook must live in `rt_host` signal context (same place as x86’s early return), not in `title::on_fault` after `fault_entry` has already replaced PC/SP.

## Tests (native arm64) — CONFIRMED offline

```text
$ cargo test -p victory-platform -p victory-gpu -p victory-hle
# victory-gpu lib:  605 passed; 0 failed; 15 ignored
# victory-hle lib:  301 passed; 0 failed; 1 ignored
# victory-platform lib: 12 passed; 0 failed
#   watch::tests::range_armable_skips_unmapped_and_keeps_writable … ok
#   watch::tests::watch_arms_and_fault_reopens_without_seh_module … ok
# victory-platform conformance: 12 passed
```

Offline only — **do not claim the game is fixed**; a human/agent run with `VICTORY_CHANGE_PROPORTIONAL=1` confirms in-process.

## Note on host rebuild

`rt_watch_install` is a new symbol in the lifted host dylib. A stale host built before this change will fail `dlsym` at load; rebuild/relift so the runtime picks up `rt_host.c`.
