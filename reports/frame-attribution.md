# Frame attribution: every millisecond owned

Date: 2026-11-28  
Branch: `perf/frame-attribution`  
Run: outside-repo `runs/frame-attr-20261128-214422` (arm64, `VICTORY_TRACE_FRAME_TIME=1`, 210 s headless, Series S).  
No game bytes: ms, counts, glue site names only.

## New metrics (`VICTORY_TRACE_FRAME_TIME=1`, still off by default)

| Field / line | Meaning |
|---|---|
| `guest` | Lifted title CPU outside TITLE (outermost `rt_call_guest`; clock pauses while that thread holds TITLE) |
| `guest_host` | TITLE hold time nested under an open guest entry (overlaps `lock_held`) |
| `guests` | Outermost guest entries in the interval (often 0 after thread start: one long guest call) |
| `frame lock waits:` | Top 8 TITLE acquire sites by wait ms: `file:line n= wait= hold= max_wait=` |
| `frame account:` | `guest`, `guest_host`, `lock_held`, `lock_wait`, `fence_wait`, `present`, `drawable`, `gpu`, `cpu_guest_plus_held` (= guest+lock_held), `residual_wall_minus_cpu` |
| Stuck fence / queue lines | Producer title queue + action + `still held` / `submitted`, optional Metal `cb#serial`; held queues name `head segment\|signal\|fence_wait` |

Rendering-neutral: clocks and atomics only when the switch is on.

## Closing model

On the presenting path:

```
wall ≈ guest + lock_held + residual
residual ≈ presenter lock_wait + non-TITLE HLE + idle/fence sleep + cross-thread noise
```

`guest_host` ⊆ `lock_held` (same holds, guest-thread only).  
`lock_wait` is **summed over all waiting threads** and routinely exceeds `wall` (4× on healthy frames historically; here world medians ~3×).  
`gpu` overlaps CPU and must not be added into `wall`.  
`present` / `drawable` are often `0.0` on world frames: `present` is the `PresentX` glue call (queues into the held FIFO; real Composite is async), and `drawable` is charged on the drawable worker when `nextDrawable` returns, which can fall in another interval.

## World attribution table

World was reached but **stalled** (memory-value waits at segment heads for tens of seconds; run ended exit 3 / Breakpad). No healthy ~300 ms world frame in this window. Closest usable world-ish frame (draws=2562, only interval with non-zero `guest`):

| Owner | ms | Notes |
|---:|---:|---|
| **wall** | **2778.3** | Present-to-present |
| guest (lifted, ex-TITLE) | 33.3 | Title CPU outside the lock |
| lock_held (host under TITLE) | 992.1 | execute 301 (follow+prep+…), sync/hold_sync, timer, list, mirror |
| guest_host (overlap) | 654.9 | TITLE holds on the guest thread |
| lock_wait (all threads) | 3850.6 | Not a wall slice; contention depth |
| gpu (completed CBs) | 2916.0 | Concurrent; inflated vs CPU wall role |
| present / drawable / fence_wait | 0.2 / 0.0 / 0.0 | See above |
| **cpu_guest_plus_held** | **1025.4** | guest + lock_held |
| **residual_wall_minus_cpu** | **1752.9** | Presenter wait/idle while queues blocked on memory values |

World medians (draws≥1500, n=5): wall 9067, guest 0.0, lock_held 2208, lock_wait 6626, execute 630, follow 79, prep 182, sync_prepare 320, hold_sync 545, gpu 5350, draws 2562.

Menu/load frames (n≈3000, draws≈4): wall ~33 ms, guest ~0, lock_held ~1.4 — attribution closes there; the gap appears at world stall.

### Ranked TITLE wait sites (same world-ish frame)

| Site | Role | wait ms | hold ms | n |
|---|---|---:|---:|---:|
| `glue.rs:1269` | `mirror` (descriptor) | 1662 | 45 | 7371 |
| `timer refresh:0` | 1 ms host timer | 553 | 338 | 1495 |
| `glue.rs:3759` | `root_table` → `with_list` | 531 | 4 | 7888 |
| `glue.rs:4260` | `reset_list` | 353 | 3 | 197 |
| `glue.rs:1286` | `mirror_ranges` | 312 | 103 | 4742 |
| `glue.rs:2106` | `dispatch` recording | 112 | 70 | 3192 |

Process-wide wait sum leaders match: mirrors, root_table/list, reset_list, timer, sync apply.

### Fence / queue stalls

Stuck lines named **`head segment`** waiting on memory-value compares (ref stuck while `now` advanced on other queues) for 2–50+ s — not incomplete fence signals in this run. Producer attribution for fence signals is covered by unit test `stuck_names_the_producing_queue_and_action_for_an_incomplete_fence` (queue/action/`still held`).

## Ranked reducible terms (falsifiable)

| # | Term | Observed | Prediction if removed / fixed | Confirm |
|---|---|---|---|---|
| 1 | Memory-value queue stall (segment head waits) | wall 5–25 s world; residual ~1.7–7 s | Clearing the unmet wait (or not dropping its producer) drops wall toward lock_held+guest (~1 s here) | Same window after memory-worker fix; residual_wall_minus_cpu falls with stuck duration |
| 2 | TITLE contention (`lock_wait` ≫ `lock_held`) | ~3–4× on world | Cutting mirror/root_table/list acquire rate (persistent-desc / change-proportional) cuts wait sum ~proportionally; wall falls only for the presenting thread’s wait share | A/B `VICTORY_PERSISTENT_DESC` / `CHANGE_PROPORTIONAL`; compare `frame lock waits:` top sites |
| 3 | `hold_sync` + `sync_prepare` | ~500–800 ms world med | Texture change-signal / probe cuts → matching drop in those fields and lock_held | A/B change-signal off vs on |
| 4 | `execute` (follow+prep+…) | ~300–630 ms | Prep reuse / follow cut → drop in `execute` and `prep`/`follow` | A/B `VICTORY_PREP_REUSE=0` |
| 5 | Pure `guest` | 0–33 ms here | Relift/CPU optimisations show here only; host layers cannot erase it | If guest stays ≪ residual after stall fixed, host still dominates |

## Present / drawable = 0

**CONFIRMED** from this run and code: `PresentX` glue usually only enqueues; Metal present + `nextDrawable` run off the TITLE path / worker, so those counters do not explain the wall residual.

## Verdict

| Claim | Status |
|---|---|
| Guest timer + account line exist and are gated | **CONFIRMED** (guest=33.3 on one world-ish frame; menu frames guest≈0) |
| Lock wait attributed by callsite each present | **CONFIRMED** (`frame lock waits:` mirrors/list/timer dominate) |
| Fence/queue stalls name producer / head kind | **CONFIRMED** for queue heads (`head segment`); fence-signal producer path unit-tested |
| Healthy ~300 ms world arithmetic | **BLOCKED** — world reached but stalled (exit 3); use stalled table above |
| residual after guest+lock_held | **CONFIRMED** as presenter wait/idle under segment stalls, not missing guest CPU |

Commits: `1706b003` (guest + lock waits), `5cb873b1` (fence/queue producer naming), docs+this report.
