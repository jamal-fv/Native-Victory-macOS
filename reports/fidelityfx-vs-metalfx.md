# FidelityFX hangers vs MetalFX replacement

Date: 2026-11-29  
Branch: `perf/metalfx-upscaler` (from `vibe/console-budget-footprint-639` @ `c634b25b`)  
Baseline quoted (do not re-measure): run **441** gpu **151.7** / host **221.6** (`reports/arm-gpu-4x.md`)

## Verdict

**YES — the fat-CB hangers ARE the FidelityFX upscaler** (`amd_fidelityfx_upscaler_xbox.dll`).

Evidence is content identity, not naming heuristics.

## Evidence

### 1. Nested ACCC blobs are byte-identical to the FidelityFX DLL

Kept containers (blake3 short hash = logged pipeline hash) under
`~/.cache/victory/cache/native-shaders/containers/`:

| Logged hash | DXBC size | Nested ACCC (DLL-identical) | DLL `ACCC` offset | tg | wave64 |
|---|---:|---|---:|---|---|
| `2a9c3a0930911a90` | 53092 | size 26280 | 583984 | 64×1×1 | true |
| `53ec7735f2310af8` | 53988 | size 26728 | 610928 | 64×1×1 | true |
| `6962fe252045c29a` | 84580 | size 42024 | 518352 | 64×1×1 | true |

Each hanger DXBC embeds an `ACCC`/`FSPX` program whose bytes match an embedded
shader in `game/drop-in/amd_fidelityfx_upscaler_xbox.dll` exactly. Outer DXBC
wrappers are runtime containers the upscaler registers; the hardware program
inside is AMD FSR.

Sibling fat-CB pipes are the same module:

| Logged hash | Nested DLL match @ | tg | role in fat CB |
|---|---:|---|---|
| `d95f558b98c9a026` | 681712 | 32×1×1 | 15×270 |
| `08aeb5e5c0096fb6` | 499968 | 32×1×1 | 15×270 (first-hash) |
| `6d057adb08fc61d0` | 481920 | 32×1×1 | 15×270 |
| `af1d4ced219adb29` | 699640 | 64×1×1 | 15×540 |

### 2. Shape and CBV dims (upscaler-shaped)

From run 441 / offline `--cost` (`reports/arm-gpu-4x.md`):

- Hangers dispatch **`tpg=64` `groups=507×1×1`** (wave64).
- Root CBV trip dwords: **480×270** (`d95f`/`08ae`) and **240×135** (`2a9c`/`53ec`/`6962`) — FSR intermediate resolutions, not full output.
- ISA: `v_dot4c` counts ≈ 3584 / 3696 / 5616 on the three hangers (int8 dot body).

### 3. Module that creates the PSOs

- On macOS the Windows HLE `modules::fidelityfx` is **`cfg(windows)` only** (`victory-hle` `mod.rs`). There is no host FSR folder path in play.
- The title’s console DLLs are **lifted**: `lift-arm64/amd_fidelityfx_upscaler_xbox/` (+ loader). That image’s embedded ACCC programs are what the hangers carry.
- PSO path: lifted upscaler → `CreateComputePipelineState` / title pipeline bind → native translate of those ACCC containers. First-bind logs show the hashes above at the first world frame.

### 4. `603fc` is NOT a FidelityFX hanger

`603fc8be4bf3c3ca` (compute, size 10120) has a single ACCC with **no** byte match in
`amd_fidelityfx_upscaler_xbox.dll`. Do not fold it into the MetalFX prize; it is a
separate compute pipe (redirect `dot4c` work only for the FFX hashes above).

## Prize (GPU ms a MetalFX replace would remove)

In-game fat CB (run **441**, warm): **60.3 ms** / 22 cmds ≈ **2.74 ms/cmd**, of frame gpu **151.7** (~**40%**).

Offline captured-CBV `--cost` (M3 Max), hangers alone @ `507×1×1`:

| hash | p50 ms |
|---|---:|
| `2a9c` | 21.8 |
| `53ec` | 21.8 |
| `6962` | 16.0 |
| **sum** | **~59.6** |

That matches the in-game fat CB. Sibling FFX pipes add more offline (~1.8+8.5+3.4+5.2) but the fat CB’s dominant bill is the three hangers.

**Expected save if MetalFX replaces the upscaler dispatch:** about **~60 ms** of the **151.7** gpu (fat CB gone). Residual frame gpu would still include the rest of the scene (~90 ms class before other work moves).

Offline full-frame `--gpu` on `captures/world-522` was **not** re-run here: `victory` held the shared game lock / GPU. Hanger offline costs and run 441 already bound the prize; world-522 `commands.jsonl` contains the hanger hashes (1284 hits) so a later `--gpu` attribution can confirm pass labels without a new title boot.

## Replacement path (scope — not implemented this turn)

### Where to intercept

Title → `amd_fidelityfx_loader_xbox.dll` exports:

- `ffxCreateContext` / `ffxDestroyContext` / `ffxConfigure` / `ffxQuery` / `ffxDispatch`

Windows already has this HLE in `crates/victory-hle/src/modules/fidelityfx.rs` (serves PC `amd_fidelityfx_upscaler_dx12.dll` when `VICTORY_FIDELITYFX_DIR` is set). On macOS that module is compiled out, so the **lifted** AMD code runs and emits the hangers.

**Mac path:** enable a macOS HLE for the same five exports that:

1. On `ffxCreateContext` (`CREATE_UPSCALE`): build `MTLFXTemporalScaler` (system `MetalFX.framework` — no vendoring) from `max_render` / `max_output` / flags.
2. On `ffxDispatch` (`DISPATCH_UPSCALE`): map title resources → Metal textures and `encode(commandBuffer:)` instead of recording AMD compute.
3. Leave the lifted upscaler image unloaded / never dispatch its PSOs (skip or stub the console backend so CreateComputePipeline for FSR never runs).

Alternate (worse): `VICTORY_SKIP_PIPELINES` on the hanger hashes — drops work but leaves a wrong/blank upscale; only useful as a GPU A/B, not a product path.

### Input mapping (title FFX → MetalFX)

From `DispatchUpscale` (HLE comments + struct): resources `[7]` then `rest[18]` (jitter, MV scale, sizes, sharpen, frame time, pre-exposure, reset, camera, flags).

| FFX dispatch field | MetalFX (`MTLFXTemporalScaler`) | Notes |
|---|---|---|
| colour | `colorTexture` | Required |
| depth | `depthTexture` | Required for temporal; set `isDepthReversed` to match title |
| motion vectors | `motionTexture` | Required; apply `motionVectorScaleX/Y` (sign / resolution) |
| output | `outputTexture` | Required |
| exposure | `exposureTexture` (optional) | Map if non-null |
| reactive mask | — | **No MetalFX equivalent** — omit (quality delta) |
| transparency / composition mask | — | **No MetalFX equivalent** — omit |
| jitter (rest) | `jitterOffsetX/Y` | Must be pixel offsets in ±0.5 cycle as MetalFX expects |
| MV scale (rest) | `motionVectorScaleX/Y` | Convert title space → render-pixel space |
| render / output sizes | `inputContentWidth/Height`, descriptor input/output | From create + dispatch |
| reset | `reset` | Pass through |
| sharpen / camera near-far / frame time | partial | Camera can inform depth interpretation; sharpen is post / ignored |

`MTLFXSpatialScaler` only needs colour→output (no depth/MV). The title’s FSR path is temporal (depth + MV + jitter present) → **TemporalScaler** is the right API. Spatial is a degraded fallback if MV/depth host copies are missing.

### Honest gaps

- Reactive + transparency masks have no MetalFX inputs → edge/UI stability can differ.
- Motion-vector convention and depth reverse must be proven with a present dump, not assumed.
- Exposure / HDR / colour space must match what the title feeds FFX.
- Until the HLE exists, **no present-dump proof** that the scene still looks right — quality change is accepted for playability, but must be verified after intercept.

## Quality

MetalFX ≠ FSR: different temporal filter, no reactive/transparency masks. Allowed per brief. Proof after implementation: present dump (warm frame) still shows the scene; pixel A/B vs FSR not required to match.

## Status

**CONFIRMED:** hangers `2a9c` / `53ec` / `6962` (and fat-CB siblings `08ae` / `d95f` / `6d05` / `af1d`) are FidelityFX upscaler compute; prize ≈ **60 ms** of **151.7** gpu; replace via macOS HLE on `amd_fidelityfx_loader_xbox.dll` → `MTLFXTemporalScaler`; `603fc` is not FFX.
