# GPU pass re-lower: `603fc8be` (clustered lighting UAV)

Date: 2026-11-29  
Branch: `perf/gpu-cluster` @ `0d91a216` + this report  
Device: Apple M3 Max (arm64)  
Capture: `captures/world-522`  
Baselines quoted (not re-measured): run **441** gpu **151.7**; merged **600** gpu **95.5**; run **910** gpu **106.1**.

## 1. Pass identity

| | |
|---|---|
| Hash | `603fc8be4bf3c3ca` |
| Role | Clustered / tiled lighting texture UAV (title compute; not FFX) |
| In-game | **~14 ms** (441 / gpu-after-metalfx rank #4) |
| Offline exclude Δ | **~6.3 ms** after FFX exclude (gpu2 f3700 warm) |
| Capture shape | **99 dispatches / frame** (301 frames in world-522); groups often `228×1×1` / `324×1×1`, also `5×5×33` in `--cost` |
| Native | 547 inst, 800 code dwords, vgprs=40, wave64, tpg=64, native `s_barrier`≈0 |
| Translated | dxil 21784 B, metallib **20856 B**, TGSM exchange `[64 x i32]`, `air.wg.barrier`×22, `simd_ballot`×10 |

## 2. Hot instruction + expansion (the v_dot4c play)

### Native ISA (top)

| opcode | count |
|---|---:|
| `v_mul_f32` | 77 |
| `v_fmac_f32` | 44 |
| `v_sub_f32` | 37 |
| `v_fma_f32` | 28 |
| `v_cndmask_b32` | 21 |
| `v_rcp_f32` | 20 |
| `v_add_f32` | 20 |
| `image_load` | 5 |
| **`v_dot4c_i32_i8`** | **0** |

Contrast hanger `2a9c…`: `v_dot4c_i32_i8`×**3584**. This pass is float FMA/mul/rcp + a handful of texture loads — not int8 dots.

### AIR after translate + MSC (this tip)

| AIR / call | count | maps from |
|---|---:|---|
| `air.fma.f32` | 82 | `v_fma*` / `v_fmac*` |
| `fmul` | 82 | `v_mul_f32` (+ fma pieces) |
| `fsub` | 37 | `v_sub_f32` (1:1) |
| `fdiv` | 20 | `v_rcp_f32` (1÷x; comment: HW rcp is 1 ULP approx) |
| `fadd` | 20 | `v_add_f32` (1:1) |
| `air.read_texture_2d` | 5 | `image_load` (1:1) |
| `air.wg.barrier` | 22 | wave64 console-flow half exchange (not title `s_barrier`) |
| `bitcast` | 807 | translator i32↔f32 model (structural) |
| `select` | 478 | cndmask + EXEC/bounds selects (structural) |

**Hot float+tex expansion:** native ≈ 226 mul/fma/sub/add/rcp + 5 image → AIR ≈ 82+82+37+20+20+5.  
**Ratio M/N ≈ 1.07** on the hot ALU/tex class (not 40→16).

No MSC `Dot4AddI8Packed`-class blob. Metallib 20.8 KB (hanger after v_dot4c fix: ~444 KB).

### `--cost` body (scratch CBV/buf fill)

```
real 5x5x33  p50 0.007 ms
noop 5x5x33  p50 0.007 ms
```

Body ≈ dispatch floor offline; the in-game ~14 ms is **99× dispatch floor + real texture/UAV traffic**, not a fat expanded instruction stream.

## 3. Prediction (before any code change)

| | |
|---|---|
| Hypothesis | Same play as `v_dot4c`: one opcode expands to ≫1 Metal ops without CSE |
| Op counts | Hot class already **N≈M≈1 op/instance**; no candidate with N≫M |
| Predicted cut | **(1 − M/N) ≈ 0%** of pass ALU; pass ms dominated by dispatch×texture |
| vs measured | Pass exclude ~6 ms offline / ~14 ms in-game would **not** move under ALU re-lowering |

**Verdict: already optimal on Metal for instruction lowering.** Remaining cost is a genuine dispatch/texture ISA–host gap (bulk `hash×N`), not a Dot4Add-style expander.

## 4. Code change

**None.** No instruction class met the v_dot4c bar (fat non-CSE'd expansion with a cheaper CSE/native sequence). Re-lowering `v_rcp` to an approximate HW reciprocal would break the emitter's deliberate precise `1/x` and risk non–pixel-identical lighting.

Duplicate `simd_ballot` of the same AIR predicate (`%77` twice → +2 barrier pairs) is a small console-flow coalesce candidate; not this task's instruction-lowering class, and not the pass's ms owner.

## 5. Correctness

| Check | Result |
|---|---|
| Corpus sweep | **N/A (no IR change)** — tip already at `0d91a216`; prior v_dot4c sweep left `603fc` output hash unchanged |
| Present | **320/320** on world-522 GPU replay (gpu2 exclude runs on this capture; re-confirm queued) |
| Integer/fixed | Untouched (no int lowering change) |
| Pixel | No translator delta → pixel-identical by construction |

## 6. Frame `gpu` / `wall`

| | gpu | wall | notes |
|---|---:|---:|---|
| **441** (quoted) | **151.7** | 360.8 | pre-MetalFX |
| **600** (quoted) | **95.5** | — | merged |
| **910** (quoted) | **106.1** | 281.4 | MetalFX |
| This tip / pass | — | — | **no ALU win to ship**; whole-frame A/B not applicable without a code delta |

Offline pass attribution (gpu2, quoted): FFX-exclude **39.6** → +cluster exclude **33.3** (**−6.3** ≈ this pass under replay). In-game share **~14**.

## 7. Status

- **CONFIRMED:** native opcode histogram (no `v_dot4c`); AIR hot float/tex ≈1.07×; metallib 20.8 KB; `--cost` body = noop floor; 99 dispatches/frame; predicted cut 0% from instruction re-lowering.
- **ASSUMED:** in-game ~14 ms continues to be dispatch floor + texture/UAV traffic (matches scratch noop vs ranked exclude).
- **BLOCKED:** fresh offline `--gpu` exclude A/B + game-run wall on this tip — shared `game.lock` held by other agents' `victory` at profile time; measure script queued via `lockf` on `/Users/jamalahmed/Desktop/Projects/gta6-as-compat/game.lock`.
