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
| Translated int8-dot ISA / MSC regs | **majority of hanger ms** | Fix 4 below |

Plain statement: after removing false stalls and the wide-load dead end, the residual **~4.6× is mostly the translated hanger ISA (dot4c body) under latency-bound Metal execution**. Cutting TGSM 256→64 is real but does not raise `maxTotalThreadsPerThreadgroup`.

## Fix 4 — `v_dot4c` byte-product lowering (`3ad6c604`)

**Class:** one instruction family (`v_dot4c_i32_i8` / `v_dot4_i32_i8`).

**Before (DXIL `Dot4AddI8Packed` → MSC AIR on `2a9c`, 3584 dots):**
per call MSC expands to scalar `lshr+and+trunc+sext` ×8 + `mul`×4 + `add`×4 ≈ **N=40 AIR ops**, no CSE across shared packs (same VGPR re-extracted on the next dot). No `<4 x i8>` / `air.dot` / native int8 DP4A — Apple exposes no integer `dot()`; MoltenVK reports `integerDotProduct4x8BitPackedSignedAccelerated=false`.

**After (emit `shl`/`ashr` extracts + `mul`/`add`, cache sext bytes per DXIL block):**
on `2a9c` AIR: `ashr` 15776, nonzero-`shl` 11832, `mul` 14858 → ≈ **M=16 ops/dot** (CSE reuses shared packed operands; `shl 0` elided). Metallib 661672→444088 (−33%); AIR lines 192273→100969.

**Prediction:** M/N = 16/40 = **0.40** → hangers offline ms ×0.40 if the body is ~100% dots (quoted `--cost` p50 **23.1 ms** → **~9.2 ms**).

**Measured `--cost`:** **BLOCKED** — continuous other-agent victory on `…/gta6-as-compat/game.lock` (wt-trace2 / wt-overlap). Cost A/B script queued via `lockf` (`/tmp/dot4probe/run-cost-ab.sh`).

**Change:** `Lower::dot4_add_i8` + `i8_sext` cache; test `console_tests::v_dot4c_emits_byte_products_not_dot4_add`. Commits `bc01d1b8` / follow-up reports.

## In-game whole-frame / pixel

- Baseline: run **441** wall 360.8 gpu 151.7 (quoted). Run **404** gpu 151.
- After fix 4: **BLOCKED** same GPU lock (no `arm-fast.sh` yet).
- Bar: gpu+wall down, draws/cmds/passes unchanged, pixel-identical.

## Offline correctness

- Unit: `console_tests` (incl. new `v_dot4c_emits_byte_products_not_dot4_add`) green.
- Hanger probe vs half-slot baseline (`/tmp/trans-occ-after.tsv` → `/tmp/dot4-sweep-after.tsv`): **0 regressions**; 4 output hashes changed (`08ae`, `2a9c`, `53ec`, `6962`) — expected (dot IR). `603fc`/`983e` unchanged.
- First-binds corpus (`/tmp/dot4-binds-{before,after}.tsv`, 4128): **0 regressions**; ok 3728 / refused 400 unchanged; 2667 output hashes changed (dot IR + `shl 0` elision in `select_bits`).
- Present 320/320: **pending** (replay on `perf/frame-trace-replay`).

## Commits

1. `metal: --cost replay captured CBV words and table buf-fill`
2. `shader: batch s_buffer_load_dwordxN…` then **reverted**
3. `shader: skip cross-half xchg for constant same-half readlanes`
4. `shader: half-slot console-flow exchanges + mask ballot cache`
5. `shader: expand v_dot4c as CSE'd byte products, not Dot4Add` (fix 4)

## Status

- **CONFIRMED:** MSC Dot4Add = ~40 scalar AIR ops/dot, no native int8 DP4A; after fix M≈16 (M/N=0.40); hanger + first-binds (4128) **0 regressions**; metallib −33% on `2a9c`.
- **ASSUMED:** hangers ms tracks M/N (predict 23.1→~9.2); residual vs console is still HW (1 op vs ~16); bit-identical integer math (Windows valu_tests cover edges; Mac GPU verify pending).
- **BLOCKED:** `--cost` A/B + frame `gpu`/`wall` + present 320/320 — other agents hold `…/gta6-as-compat/game.lock` with back-to-back victory runs. Exact: `pgrep -x victory` never stays clear long enough; cost script queued on that lock.
