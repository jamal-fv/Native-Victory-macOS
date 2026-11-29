# Guest real: fix the metric, measure, spill cut

Date: 2026-11-29  
Branch: `perf/guest-real` @ `1bdd9db0` (from `vibe/console-budget-footprint-639`)  
Device: Apple M3 Max  

Quoted baselines (not re-measured): run **441** wall 360.8; run **600** wall 282.5; **830/831** (313/362).

## 1. Metric fix

### Bug

`guest_max == wall` exactly on every long interval (`guests=0` on most frames) was not “guest is the floor”. Title threads enter once via `call_win64` / `rt_call_guest` and never leave; `charge_open_guest_pures` then charged the whole present interval for every open clock, including time blocked inside HLE imports (Wait/Sleep/etc.).

### Fix (`1bdd9db0`)

- Pause the pure-guest clock on `import_call` (`rt_set_guest_import_hooks` → `guest_import_enter` / `leave`), same idea as the TITLE pause.
- `charge_open` only charges **running** slots (`Some(Instant)`); paused slots are `None` and do not echo wall.
- Pure guest runs iff `GUEST_DEPTH > 0 && IMPORT_DEPTH == 0 && HOST_DEPTH == 0`.

Tests (`cargo test -p victory-metal --lib frame_time`):

| Test | Role |
|---|---|
| `open_guest_entry_without_leave_is_detected` | fails the pairing invariant if enter leaves depth 0 |
| `guest_max_does_not_echo_wall_while_paused_in_import` | sleep while import-paused must not charge ~wall |
| `charge_open_guest_pures_moves_in_flight_time_into_guest` | running open clocks still flush |

## 2. Real guest ms (world window)

Runs: arm64, `VICTORY_TRACE_FRAME_TIME=1`, headless 240s, Series S, shared `game.lock`.  
Outside-repo logs: `runs/guest-real-970/`, `runs/guest-real-971/`.

| Run | Lift dylib | world n | wall med | **guest_max med** | guest sum med | lock_held med | gpu med | guest_max==wall |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **970** (metric only, old spill) | 1474 MB (Nov 28) | 197 | **540.0** | **1.7** | 545.9 | 214.7 | 103.3 | **0/2762** |
| **971** (metric + live spill) | **743 MB** | 41 | 564.8 | **1.4** | 545.0 | 218.3 | 78.1 | **0/2122** |

Menu (970): wall 33.3, **guest_max 0.4** (was 33.3 under the broken metric). The old “console speed” guest_max was almost entirely import waits.

World p99 guest_max (970): **10.5** ms; max **22.0** ms. Critical-path lifted guest is **not** the frame floor.

## 3. Spill cut

Lifter already emitted live-only `SPILL`/`RELOAD` (`6d7bec8d` / `62714314`); shipped `tu_*.c` was rewritten but **208** units were stale vs `obj/`. Recompiled (`-j4`, 1085 s) and relinked `libgame_scarlett_master.dylib`.

| | Before | After |
|---|---:|---:|
| dylib size | 1474 MB | **743 MB** |
| `f_2215ea0` `SPILL()` | full r0..r15 + x0..x15 (sample-era) | **r0,r1,r2,r4,r6 only** (no XMM) |

World before/after (970 → 971): guest_max 1.7 → 1.4; wall 540 → 565. No wall win on this window (971 also shorter / early shader-prewarm panic noise). Spill tax is real in the binary; it is not the world critical path once guest_max is honest.

## 4. Honest floor

On world frames (970): `cpu_guest_plus_held ≈ guest_max + lock_held ≈ 216` ms vs wall **540**; residual ≈ **313** ms. The lifted guest (~2 ms med) is far below 33. **Guest is not the floor.** Lock holds and the residual (import/HLE time outside TITLE, waits, overlap) dominate.

## Verdict

- **CONFIRMED:** `guest_max == wall` was open clocks through import waits; pause-on-import fixes it (0 echoes); world guest_max med **1.7** ms; menu guest_max **0.4** ms; live-spill link halves the dylib; hottest frame’s SPILL is five GPRs.
- **ASSUMED:** residual’s bulk is non-TITLE HLE / waits now excluded from pure guest; next cut is lock_held / residual, not guest codegen.
- **BLOCKED:** none for the metric bar. Spill wall effect not shown on 971 (short world n=41, process noise).
