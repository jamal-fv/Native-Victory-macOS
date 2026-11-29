# Residual: name the ~313 ms gap and cut Sleep(0)

Date: 2026-11-29  
Branch: `perf/residual`  
Device: Apple M3 Max  

Quoted baselines (not re-measured): run **600** wall 282.5 host 224.3 gpu 95.5; **greal 970** wall 540 host 214.7 gpu 103.3 residual ~313.

## What residual is

```
residual_wall_minus_cpu = wall − (guest_max + lock_held)
```

TITLE is a mutex, so `lock_held` ≈ wall time with the lock. Residual is wall time **outside TITLE**. Present / drawable / `fence_wait` stay ~0 on world frames. Presenter `lock_wait` overlaps holders' `lock_held` and does **not** explain the arithmetic.

## Profile (run 990 — attribution)

Arm64 `target-resid-arm`, `VICTORY_TRACE_FRAME_TIME=1`, headless ~240s, Series S, shared `game.lock`.  
Commits: `eaf07602` (guest-import pause), `d62b7f39` / `4cb9cdf1` (import attribution).  
Log: `runs/990/`. World then memory-value segment stall; tables use the first 30 world frames (`draws≥1500`, `wall<2000`).

| | world med (n=30) |
|---|---:|
| wall | 498.7 |
| guest_max | 2.6 |
| lock_held (host) | 177.6 |
| gpu | 67.8 |
| **residual** | **307.6** |
| import (sum) | 13834 |
| import_max | 498.7 (= wall) |
| import_wait | 12507 |
| draws | 1712 |
| submits | 21 |

`import` / `import_wait` are **sums over threads**. `import_max` equals `wall`: a title thread sits in an outermost import for the whole present interval.

### Top 5 by median ms (world)

| # | Import | med ms (sum) | med n | med max | Class |
|---|---|---:|---:|---:|---|
| 1 | `KERNEL32.dll!WaitForSingleObject` | **10671** | 1784 | 498.7 | wait |
| 2 | `…synch…!SleepConditionVariableCS` | **1213** | 30 | 498.7 | wait |
| 3 | `…synch…!Sleep` | **759** | **18537** | 155.8 | wait |
| 4–5 | `host@…` vtable thunks | ~90–260 | hundreds+ | varies | non-wait HLE |

New diagnostics (off unless `VICTORY_TRACE_FRAME_TIME=1`): metrics `import` / `import_max` / `import_wait` / `imports`, and a `frame imports:` top-8 line. Name via `rt_current_import`.

## Cut: Sleep(0) → yield (`099fb704`)

Win32 `Sleep(0)` yields the time slice; `std::thread::sleep(0)` may return without yielding. World frames issue ~18k `Sleep` calls. Match Win32 with `yield_now()`. Test: `sleep_zero_yields_without_sleeping_a_millisecond`.

## After (run 991 — same window)

Same harness, Sleep(0) yield binary. First 30 world frames:

| | 990 | 991 | Δ |
|---|---:|---:|---:|
| wall | 498.7 | 542.1 | +43 (noise / earlier stall mix) |
| residual | 307.6 | 320.8 | +13 |
| guest_max | 2.6 | 1.4 | |
| lock_held | 177.6 | 181.6 | ~flat |
| gpu | 67.8 | 69.6 | ~flat |
| draws | 1712 | 1704 | ~flat |
| submits | 21 | 21 | same |
| Sleep **n** | **18537** | **11673** | **−37%** |
| Sleep ms (sum) | 758.8 | 755.7 | flat |
| WFSO ms (sum) | 10671 | 11061 | flat / noise |
| import_max | 498.7 | 542.1 | still = wall |

Sleep call storm cut; **residual wall did not fall** — still pinned by `WaitForSingleObject` (`import_max ≈ wall`).

## Pixel proof

| Run | file | sha256[:16] |
|---|---|---|
| 990 | `runs/990/f250.ppm` | `a8aaf2a0a91b2ff2` |
| 991 | `runs/991/f250.ppm` | `a8aaf2a0a91b2ff2` |

**Byte-identical** f250 dumps (menu/setup present). Sleep(0) is scheduling-only.

## Honest limit

Residual **is** the title's wait-class HLE outside TITLE: `WaitForSingleObject` (+ SleepCV) holding threads for whole frames while queues sit on memory-value compares (same family as frame-overlap). Naming it does not remove it; Sleep(0) yield only trims the Sleep call storm. Further residual **wall** cuts need producer/overlap progress, not import-thunk tax.

## Commits

| Commit | What |
|---|---|
| `eaf07602` | Pause pure guest on import (greal metric) |
| `d62b7f39` | `import` / `import_max` / `import_wait` + `frame imports:` |
| `4cb9cdf1` | `current_import_ptr` as `extern "C"` |
| `099fb704` | Sleep(0) → yield |
| *(this)* | `reports/residual.md` |
