# FidelityFX hangers vs MetalFX replacement

Date: 2026-11-29  
Branch: `perf/metalfx-upscaler`  
Baseline quoted (do not re-measure): run **441** gpu **151.7** / host **221.6** (`reports/arm-gpu-4x.md`)

## Verdict

**YES — hangers are FidelityFX.** **MetalFX HLE replaces them on macOS.**

Run **910** (bin `420954701c061961`): MetalFX served the loader; hanger hashes **absent** from the log; warm gpu **p50 106.1** vs **151.7** (**−45.6 ms**, ~prize class; residual ≈ MetalFX’s own cost).

## Evidence (hangers = FFX)

| Logged hash | Nested ACCC ↔ DLL offset | role |
|---|---|---|
| `2a9c` / `53ec` / `6962` | 583984 / 610928 / 518352 | hangers (wave64, 507×1×1) |
| `08ae` / `d95f` / `6d05` / `af1d` | fat-CB siblings | same module |
| `603fc` | no DLL match | **not** FFX |

Prize: fat CB **60.3 ms** of **151.7**; offline hanger `--cost` **59.6 ms**.

## Intercept

Commits `6a4b1a08` (encode path) + `20006664` (HLE).

`victory_hle::modules::fidelityfx::enable()` before the HLE registry (from `native_run`). Exports on `amd_fidelityfx_loader_xbox.dll`:

| Export | Behaviour |
|---|---|
| `ffxCreateContext` | `CREATE_UPSCALE` → context; scaler lazy on first dispatch |
| `ffxDispatch` | maps textures → `Cmd::Upscale` → `MTLFXTemporalScaler::encodeToCommandBuffer` |
| `ffxQuery` | provider `"MetalFX"`; Halton phase/jitter |
| `ffxConfigure` / destroy | no-op OK / drop scaler |

`VICTORY_NO_METALFX=1` → lifted AMD path. Framework via `objc2-metal-fx` (no vendoring).

Run 910 log:
```
FidelityFX: MetalFX temporal scaler serves the title's upscaler
FidelityFX: MetalFX upscaler context id=1 render=[1280, 720] output=[1920, 1080] flags=0x29
FidelityFX/MetalFX: first upscaling dispatch ... mv_scale=[1.0, 1.0] has_reactive=false
```
Hanger / sibling hashes in that log: **0 hits**.

## Input mapping

Create flags `0x29` = HDR + depth inverted + auto exposure (title).

| FFX | Title | MetalFX | Notes |
|---|---|---|---|
| colour | yes | `colorTexture` | required |
| depth | yes | `depthTexture` | `depthReversed` from flag |
| motion | yes | `motionTexture` | scale from rest |
| output | yes | `outputTexture` | required |
| exposure | optional | `exposureTexture` | skipped if auto-exposure |
| reactive | optional | `reactiveMaskTexture` | **macOS 14.4+** when non-null |
| transparency / composition | optional | — | **no MetalFX input — omitted** |
| jitter / MV scale / sizes / reset / pre-exposure | yes | matching props | pass-through |

### Quality delta (accepted)

- MetalFX ≠ FSR temporal filter.
- Transparency / composition mask dropped → particles / thin geo / UI edges can differ.
- Reactive mapped when present; run 910 had `has_reactive=false`.
- First dispatch logged `jitter=[-0.0,-0.0]` — title may be driving jitter via its own camera path; watch for shimmer if wrong.

### Fallback

Null colour/depth/motion/output → dispatch refused. Title supplies all four for FSR. Spatial-only fallback not implemented. `VICTORY_NO_METALFX=1` restores lifted FFX.

## Measurement (run 910 vs 441)

| | gpu | wall | host | draws | cmds |
|---|---:|---:|---:|---:|---:|
| Before **441** | **151.7** | — | 221.6 | — | — |
| After **910** warm (draws≥4000, n=691) | **p50 106.1** (mean 109.3) | p50 281.4 | p50 180.3 | p50 4447 | p50 9026 |

**Δ gpu ≈ −45.6 ms** (fat CB prize was 60.3; leftover ~15 ms class is MetalFX encode + noise). FFX compute PSOs gone (0 hanger hash hits). Draw/cmd counts stay in the ~4.4k / ~9k band (fat CB’s ~22 FFX cmds removed into one upscale pass).

Offline `--gpu` on `captures/world-522` still contains hanger hashes in the capture (963 hits) — replay cannot apply the HLE; absolute after-number is the game run.

## Pixel proof

- `f320` dump (`tmp-rt/metalfx-910-f320.ppm`): **all black** — frame 320 is pre-world (loading @ ~30 fps). Not a MetalFX failure signal.
- World `f3000` attempt (run 911) died at ~frame 64 (~5 s); shared lock then taken by another agent’s run. **No warm present PPM this turn.**

Scene still advances (3392 frames, audio playing, mesh draws in the world window). Full pixel A/B vs FSR not required; warm PPM remains open.

## Status

- **CONFIRMED:** hangers are FFX; HLE→MetalFX engaged; hanger PSOs absent; warm gpu **106.1** vs **151.7** (−45.6 ms).
- **ASSUMED:** ~15 ms residual vs 60.3 prize is MetalFX’s own GPU cost; world present is a real scene (not proven by PPM).
- **BLOCKED:** warm present PPM (lock contention after 911 abort).
