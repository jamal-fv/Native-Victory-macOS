# Guest CPU: why it sits at console speed

Date: 2026-11-29  
Branch: `perf/guest-cpu` @ `65e17525` (from `vibe/console-budget-footprint-639` / `0d91a216`)  
Device: Apple M3 Max  

Baselines (do not re-measure): run **441** wall 360.8 host 221.6 gpu 151.7; merged build run **600** wall 284 gpu 100.

## 1. Real guest ms (the account bug)

`frame account: guest=0.0` with `residual ≈ wall` was an accounting bug: pure guest lived in a per-thread clock until TITLE or `guest_leave`, so long-lived `rt_call_guest` never flushed at present.

| Fix | Commit |
|---|---|
| Charge open pure-guest clocks in `report()`, capped to the present interval | `c8187f75` |
| `guest` = sum across threads; `guest_max` = hottest thread; residual uses `guest_max+lock_held` | `3b726753` |

### Run 700 (arm64, `VICTORY_TRACE_FRAME_TIME=1`, headless 330s, Series S, budget flags)

Outside-repo log: `runs/guest-cpu-700/victory.log` (commit `c8187f75` binary — sum-only guest, pre-`guest_max`).

Menu/boot window (draws≤11, n≈9600 presents, wall med **33.3** ms):

| Metric | Value |
|---|---|
| wall med | **33.3** ms (~30 fps cadence) |
| guest **sum** med | **~1710** ms |
| guest/wall | **~52** → ~52 title threads busy in the interval |
| implied **guest_max** | **≈ wall − lock_held ≈ 33** ms |
| lock_held med | **~0.4–0.8** ms |

So the critical-path guest is **~33 ms** on this window — “at console speed”. Aggregate guest CPU is ~52× that (parallel title threads), which is why a naive sum blew past wall and made residual negative before `guest_max`.

World frames (draws≥1500): **not reached** in run 700 (max frame-time `draws=11`; native frame ~9600 still boot/menu). After-run wall on a world window is **BLOCKED** on a longer world prove behind the shared lock.

## 2. Hot spots (sample, addresses only)

`sample` 3s on pid during run 700 → `runs/guest-cpu-700/sample-brief.txt` (no game bytes).

| Rank | Symbol | Mentions | Notes |
|---|---|---:|---|
| 1 | `f_2215ea0` | 50 | Hottest title frame |
| 2 | `f_4d9f6c0` | 22 | |
| 3 | `f_221c1f0` | 19 | |
| 4 | `f_6d8da0` | 13 | |
| 5 | `f_225110` | 12 | |
| — | `rt_dispatch` | 78+12 | Runtime hash dispatch |
| — | `rt_note_store_n` / stub | 11+13 | Store-hook path when armed |
| — | `rt_call_guest` | 56 | Entry |

Image share (mentions): `libgame_scarlett_master` 777, `victory` 2020, `libsystem` 636, `librt` 166, Metal 254.

### Instruction mix of `f_2215ea0` (lifted ARM64, size 2056 B / 515 insns)

| Class | Count |
|---|---:|
| `ldr`/`str` | 99 / 100 |
| `ldp`/`stp` | 65 / 62 |
| `ldapr`/`stlr` | 2 / 1 |
| `bl` | 7 |
| `dmb` | 5 |

**CONFIRMED:** the hottest guest frame is **spill/reload dominated**, not RT_TSO atomics (`ldar`/`stlr` nearly absent here). Clang flags for the lift (`-mllvm -disable-machine-sink -mllvm -enable-misched=false`) plus the `Cpu*` ABI explain the spill tax. RT_TSO remains a tax on other shapes (copy microbench 2.4× in `docs/recompiler.md`) but is **not** the top sample’s story.

## 3. Why “console speed” on a ~2× CPU

| Candidate | Verdict |
|---|---|
| Recompiler/JIT quality (spills, dispatch) | **CONFIRMED** primary on the hot sample: spill-heavy `f_*` + hot `rt_dispatch` |
| HLE overhead | **ASSUMED** secondary; `VICTORY_PROFILE` lines did not appear in run 700 (filter/env); TITLE holds were ≪1 ms on this window |
| Guest-side sync serialising threads | **ASSUMED** not the menu bottleneck: ~52 threads contribute guest sum; critical path is one thread’s ~33 ms (includes any Wait/Sleep still inside pure guest) |
| RT_TSO vectorisation tax | **ASSUMED** real for memcpy-like loops elsewhere; not the top hotspot’s insn mix |
| Hardware TSO for native processes | Unavailable without a private kext (`docs/recompiler.md`); not used |

Honest floor for 30: if every guest thread already burns a full 33 ms of wall on the present cadence, cutting guest toward ~16 ms needs **codegen / dispatch** wins on the hot `f_*` path (or proving that 33 ms is mostly wait inside guest — needs world `guest_max` with HLE pauses).

## 4. Fix shipped (one class)

| Commit | Class |
|---|---|
| `65e17525` | `rt_dispatch` one-entry TLS inline cache (last target → fn / import) |

Behaviour-neutral: same lookup result, skip hash on repeat targets. Needs **librt rebuild** (`-DRT_TSO -DRT_MULTI`) into `$VICTORY_LIFT_DIR/rt/librt.dylib` before an after-run; lifted `tu_*.o` unchanged.

## 5. Whole-frame before / after

| | guest_max | guest sum | wall | gpu | notes |
|---|---:|---:|---:|---:|---|
| Before (run **700**, menu) | ~33 (implied) | ~1710 | **33.3** | — | max draws=11; world not reached |
| After (run **701**, menu, +dispatch IC + `guest_max`) | **33.3** | **1762.9** | **33.3** | 3.4 | n=12425; max draws=11; world not reached |

Menu is **30 fps cadence-locked**: `guest_max == wall` before and after. The TLS IC does not move that window (expected if the hot thread is filling / waiting out the present interval). World before/after still **BLOCKED** (neither run left draws≤11 in 330–420 s).

Quoted prior world (not re-measured): 441 wall 360.8 / 600 wall 284 gpu 100.

After sample (`runs/guest-cpu-701/sample-after.txt`) was too thin to re-rank `rt_dispatch` (process mostly present-idle at sample time).

## 6. Tests

`cargo test -p victory-metal --lib frame_time`: 3 passed (incl. open-guest charge + cap).  
Dispatch IC: no new unit test in C runtime; correctness = same resolve path on miss.

## Verdict

- **CONFIRMED:** guest=0.0 was unflushed open clocks; `guest_max` on menu is **33.3 ms** (= wall); hottest title symbol `f_2215ea0` is spill-heavy (ldr/str/ldp/stp, not TSO); `rt_dispatch` was a top runtime hotspot on the before sample; TLS IC + librt rebuild shipped; menu wall unchanged after IC (cadence-locked).
- **ASSUMED:** on a compute-bound world frame (wall ≫ 33), dispatch IC and/or a hot-`tu` recompile without sink/misched disables would cut `guest_max`; HLE share of menu 33 ms may include Wait inside pure guest.
- **BLOCKED:** world `guest_max` / wall before–after (runs 700/701 never exceeded draws=11).
