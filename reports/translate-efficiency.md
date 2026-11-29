# Translated compute efficiency (~4.6× vs console)

## Baseline (do not re-derive)

Run **441** (arm, quoted): wall **360.8** / gpu **151.7** / host **221.6**. Run **404**: wall **336** / gpu **151**. Console same scene ≈ **33 ms** → translated compute ≈ **4.6×** less efficient. Fat CB ≈ **60.3 ms** / 22 cmds (**2.74 ms/cmd**); offline `--cost` with captured CBV reproduces ≈60 ms at **0.7 GB/s** (not bandwidth-bound).

## Occupancy / spill / instruction profile

Device for offline: Apple M3 Max. Captured CBV words from run 441 (480×270 / 240×135 trip fields).

### Fat hangers (own the ~60 ms CB body)

| hash | vgprs | wave64 | tpg | groups | native LDS | host TGSM (before→after) | maxThreads | occ_slots | native s_barrier | waterfall (ff1) | barriers (Lowered) | body shape |
|---|---:|---|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| `2a9c3a0930911a90` | 64 | true | 64 | 507×1×1 | 0 | **256→64** | 64 | 1 | 0 | 0 | 22 | `v_dot4c`×3584 + `s_buffer_load_dwordx16`×236 |
| `53ec7735f2310af8` | 64 | true | 64 | 507×1×1 | 0 | **256→64** | 64 | 1 | 0 | 0 | 22 | dots×3696 + x16×236 |
| `6962fe252045c29a` | 64 | true | 64 | 507×1×1 | 0 | **256→64** | 64 | 1 | 0 | 0 | 18 | dots×5616 + x16×365 |

Bindings: table `slot0×12` UAV + `slot1×19` SRV + root CBV (same family as `08ae`). Host TGSM was wave64 half-exchange scratch; after the half-slot bank fix it is **64 B** (`staticThreadgroupMemoryLength=64`). **`maxTotalThreadsPerThreadgroup` still equals tpg (64)** — register/MSC floor unchanged; `occ_slots≈1` here is “cannot enlarge the group”, not a measured concurrent-group count. Hangers take **console_flow** (`preferred`: outside named-lane / readfirstlane) with **18–22 host barriers** (unique mask ballots × 2). **Not waterfall.** **Not title `s_barrier`.**

### Three first-hash buckets (`rca/three-shaders`)

| hash | role | vgprs | wave64 | tpg | groups (world) | TGSM | barriers | offline body (captured CBV) |
|---|---|---:|---|---|---|---:|---:|---|
| `08aeb5e5c0096fb6` | fat CB first-hash (buffer array) | 48 | false | 32 | 15×270×1 | 0 | 0 | ~7.3 ms (sibling hangers dominate the CB) |
| `983e955837be6c7b` | bulk froxel UAV | 8 | true | 64 | 5×5×33 ×~300 | 0 | 0 | ≈ noop (0.004 ms); **dispatch floor** |
| `603fc8be4bf3c3ca` | bulk tiled light | 40 | true | 64 | 5×5×33 ×~100 | 256→64 | 20 | ≈ 0.007 ms scratch; floor + texture traffic in-game |

## Fix 1 — wide scalar `rawBufferLoad` batching (REVERTED)

**Class:** redundant memory ops from flag/address lowering of `s_buffer_load_dwordxN`.

**Result: NEGATIVE.** DXIL −32% but Metal **regressed 2–5×** on hangers → reverted (`da23c074`). Instruction density is not the Metal limiter.

## Fix 2 — halves-local constant same-half readlane (`227c1b32`)

**Class:** barrier placement for constant `v_readlane` when reach stays in one host half.

**Result:** correct; hangers already preferred console_flow for *outside*-section lane ops, so this does not cut hanger barriers (predicted ~0% on fat CB).

## Fix 3 — one-wave console_flow half-slot exchanges + mask ballot cache (this commit)

**Class:** barrier placement / exchange TGSM (occupancy-adjacent).

**Change:**
- Console-flow SCC/EXEC branches use `any_mask` (cached ballot per mask Value) instead of fresh `any_lane` ballots.
- One-wave console_flow `xchg` is **2×8 half-slots** (not 64 full slots); `wide_read_lane` uses the half-slot shape; `batch_exchanges(2, 8)` after lower.
- Test: `console_tests::a_whole_wave_section_outside_the_sum_simulator_uses_console_flow` asserts `barriers ≤ 4`.

**Structural ladder (Metal PSO, M3 Max):**

| hash | TGSM before | TGSM after | maxThreads | barriers (Lowered) |
|---|---:|---:|---:|---:|
| `2a9c…` | 256 | **64** | 64 (unchanged) | 22 |
| `53ec…` | 256 | **64** | 64 | 22 |
| `6962…` | 256 | **64** | 64 | 18 |

Static barrier *count* on hangers stays high (unique EXEC masks); the win is **4× less threadgroup memory** per group. Absolute ms pending quarantined A/B (overlap victory held the GPU).

## Addressable share of the 4.6×

| Lever | Likely cut of the 4.6× | Notes |
|---|---|---|
| Wide-load batching | **0** (falsified: Metal slower) | — |
| Halves-local same-half readlane | ~0 on hangers | Helps other shaders |
| Console-flow half-slot TGSM (this) | small | Concurrent residency; maxThreads still 64 |
| Barrier count on hangers (22) | moderate if sites drop | Unique-mask ballots; needs CFG-level coalesce |
| Translated int8-dot ISA / MSC regs | **majority of hanger ms** | `v_dot4c`×thousands at 0.7 GB/s — **compiler project** |

Plain statement: after removing false stalls and the wide-load dead end, the residual **~4.6× is mostly the translated hanger ISA (dot4c body) under latency-bound Metal execution**. Cutting TGSM 256→64 is real but does not raise `maxTotalThreadsPerThreadgroup`. Closing the console gap needs register/occupancy work inside MSC or better dot/SMEM lowering — a **compiler project**.

## In-game whole-frame / pixel

- Baseline: run **441** wall 360.8 gpu 151.7 (quoted).
- After fix: **pending** quarantined `arm-fast.sh` + frame-index dump A/B (GPU held by `wt-overlap` victory at profile time).
- Bar: gpu+wall down, draws/cmds/passes unchanged, pixel-identical.

## Offline correctness

- Unit: `console_tests`, `wave_cost_tests` green.
- Hanger probe sweep (`/tmp/trans-occ-{before,after}.tsv`, 6 containers): **0 regressions**; 4 output hashes changed (`2a9c`, `53ec`, `6962`, `603fc`) — expected (half-slot `xchg` IR + `any_mask` ballot sites). `08ae`/`983e` unchanged.
- Replay present 320/320 + relative `--gpu`: **pending** (GPU held).

## Commits

1. `metal: --cost replay captured CBV words and table buf-fill`
2. `shader: batch s_buffer_load_dwordxN…` then **reverted**
3. `shader: skip cross-half xchg for constant same-half readlanes`
4. `shader: half-slot console-flow exchanges + mask ballot cache` (this)

## Status

- **CONFIRMED:** hanger profile (vgpr=64, console_flow, barriers 18–22, TGSM 256→64, maxThreads=64); wide-load Metal regression; PSO TGSM=64 after this fix on `2a9c`.
- **ASSUMED:** 983e/603fc remain dispatch-floor dominated; ICB still the bulk lever; TGSM cut may help concurrent groups without moving maxThreads.
- **BLOCKED:** relative `--gpu` A/B and absolute game ladder — `pgrep -x victory` held by wt-overlap (`target-overlap/release/victory`, etime ~4h). Exact: quarantine forbids dual-run. Replay lives on `perf/frame-trace-replay` (wt-trace2); cherry-pick of `e598d1ff` conflicted in `halves.rs` / missing `wave_cost_tests.rs` — needs a clean merge before replay A/B.
