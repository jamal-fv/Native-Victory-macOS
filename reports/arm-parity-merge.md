# Arm64 parity merge: `origin/main` into `parity/main-merge`

Date: 2026-11-28  
Branch: `parity/main-merge` (worktree `../arm-merge`)  
Base: `base/working-tree-20261127` @ `f5c60df9`  
Merged: `origin/main` @ `26817285` (449 commits ahead of base; base had 102 commits main lacked)

## Goal

Bring the arm64 lift tree onto main's host (`victory-gpu` / `victory-metal` / shader / related HLE host), while keeping lift-specific integration (`victory-recomp`, `victory-rt`, title-thread / TEB / no-Rosetta paths, arm64 `host_posix` adaptations).

## Conflict list and resolutions (38)

Rule used: **main wins for host**; **this branch wins only for genuine arm64/lift**; where both touched the same host path, **main + smallest lift re-apply**.

### `victory-gpu` (16) — took main

| File | Side | Why |
|---|---|---|
| `src/native/addr_tests.rs` | main | host tests |
| `src/native/descriptors.rs` | main | host descriptors |
| `src/native/glue.rs` | main (+ later `hud` stub) | host glue; HUD re-applied after |
| `src/native/heap_tests.rs` | main | host tests |
| `src/native/host.rs` | main | host |
| `src/native/list.rs` | main | host |
| `src/native/memory.rs` | main | host |
| `src/native/shaders.rs` | main | host |
| `src/native/split_wave_tests.rs` | main | host tests |
| `src/native/tests.rs` | main | host tests |
| `src/native/texture_tests.rs` | main | host tests |
| `src/native/textures.rs` | main | host textures |
| `src/native/title.rs` | main | host |
| `src/pipeline.rs` | main | host |
| `src/prewarm.rs` | main (modify/delete) | HEAD deleted; main still has it — restored |
| `src/shader_cache.rs` | main | host |

Also after resolving conflicts, auto-merged non-conflict host files were still API-skewed vs main. **Reset entire** `victory-gpu`, `victory-metal`, `victory-backend`, `victory-formats`, `victory-shader` trees to `origin/main`, then re-applied the lift deltas listed below.

### `victory-shader` (10) — took main

| File | Side | Why |
|---|---|---|
| `build.rs` | main | host |
| `src/emit/gfx_refusal_tests.rs` | main | host |
| `src/emit/graphics.rs` | main | host |
| `src/emit/lower.rs` | main | host (also required main's `halves.rs` / `range.rs`) |
| `src/emit/mod.rs` | main | host |
| `src/emit/wave.rs` | main | host |
| `src/io.rs` | main | host |
| `src/lib.rs` | main | host |
| `src/resource.rs` | main | host |
| `src/structure.rs` | main | host |

### `victory-metal` (5) — took main

| File | Side | Why |
|---|---|---|
| `src/archive.rs` | main | host |
| `src/gfx.rs` | main | host |
| `src/metal.rs` | main | host |
| `src/msc.rs` | main | host |
| `tests/resources.rs` | main | host tests |

### `victory-hle` (5) — mixed

| File | Side | Why |
|---|---|---|
| `src/host_posix.rs` | main hunks + keep auto-merged arm64 | Took main's overflow-safe `VirtualAlloc` commit + new tests; kept arm64 exception/SEH/title-thread code outside conflicts |
| `src/host_posix/system.rs` | main (+ test fix) | Host threadpool cancel/re-arm; arm64 test fix: `native::host_callbacks` → `crate::title::host_callbacks` (loader export is x86_64-only) |
| `src/modules/dstorage.rs` | main | Host `SUPPORTED` / `failed()` path |
| `src/modules/xmem.rs` | **combined** | Export `commit_if_reserved` + `forget_physical` for all `not(windows)` (main had x86_64-only; arm64 host needs both) |
| `src/modules/xmem_posix.rs` | main | Overflow-safe commit via `commit_if_reserved` |

### `victory-loader` (1)

| File | Side | Why |
|---|---|---|
| `src/native/image.rs` | main | Took main's unit tests; image mapping comments already cover arm64 |

### `apps/victory` (1)

| File | Side | Why |
|---|---|---|
| `src/main.rs` | **combined** | Keep `mod input` (arm64 input), take `mod warm` (main), keep `mod window` for all macOS; run both `stop_gpu_on_signals()` (main) and x86_64 `DESCRIBE_ADDRESS` (branch) |

## Arm64-specific re-applied on top of main

1. **`xmem.rs`**: `pub(crate) use …::{commit_if_reserved, forget_physical}` for all non-Windows (not x86_64-only).
2. **`apps/victory/src/main.rs`**: `input` + `warm` + macOS `window`; signal stop + crash describe.
3. **`victory-gpu` `object::method_sigs` / `list::method_sigs`**: float-by-value COM method signatures for the arm64 ABI (`clear_dsv` → `"iiifiii>v"`), required by `victory-hle` `title::known_sig`.
4. **`victory-gpu` `native::hud`**: thin stub for the arm64 window-title HUD (`gpu_us` = 0; main's metal has no `take_gpu_us` yet). Exported from `native/mod.rs`.
5. **`host_posix/system.rs`**: `crate::title::call_win64` / `host_callbacks` instead of `victory_loader::native::…` (x86_64-gated); arm64 `call_win64` direct-calls host fns when the runtime is unloaded or the target is not title code.
6. **`host_posix` memory**: took main's overflow-safe `VirtualAlloc` / `reserve_granular` / `VirtualProtect`, semaphore bounds, wait-all duplicate rejection.
7. **`xmem_physical::may_map` / `check_region`**: enabled for all macOS (was x86_64-only on main).
8. **`DebugBreak`**: arm64 lookup stub so api-set resolution matches main's upscaler test.
9. **`gameinput` fallback**: restored `stand_in_pad` (LIVE_PAD) under the mouse-merge path so live-controller tests keep working.

Lift crates left intact from this branch (no conflict / not reset): `victory-recomp`, `victory-rt`, and the bulk of arm64 `victory-hle` / `victory-loader` outside the conflict resolutions above.

## Uncertainties / notes

- **`frame_time` / `dense` / `entries`**: present on `wt-437` (`pr/native-world`), **not** on `origin/main`. This merge brings `origin/main`'s host only, as specified. Further parity with wt-437 is a follow-up.
- **Orphan arm64-only gpu files** still in tree from this branch, unused by main's `native/mod.rs`: `native/perf.rs`, `native/mesh_guards.rs`, `native/mirror_tests.rs`. Harmless (not compiled). Could delete in a cleanup commit.
- **`hud` GPU µs**: stubbed to 0. Porting `take_gpu_us` from the arm64 metal tree is optional polish.
- **`pool_commits` / `back_uncovered_with_pools`**: now unused after taking main's `commit_if_reserved` path (dead_code warnings only).
- **`DebugBreak` on arm64**: lookup stub only (does not raise `EXCEPTION_BREAKPOINT` yet).
- Known flake under high parallelism: `native::tests::texture_tests::multi_mip_array_and_placed_depth_twins_preserve_all_subresources_and_remirror_immediately` (failed once in a full parallel run; passed alone and with `--test-threads=4`).

## Build and test

### Build (CONFIRMED)

```bash
export PATH="/opt/homebrew/bin:$HOME/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin:$PATH"
cargo build --release -p victory -j 6
```

Result: **success** (`Finished release profile … in 9.60s` on the final rebuild). Warnings only (unused window helpers, dead_code in HLE, etc.).

### Tests (CONFIRMED, `--test-threads=4`)

```bash
cargo test -p victory-gpu -p victory-metal -p victory-hle -p victory-shader -- --test-threads=4
```

| Package | Result |
|---|---|
| victory-gpu (lib) | ok. 449 passed; 0 failed; 7 ignored |
| victory-hle (lib) | ok. 298 passed; 0 failed; 1 ignored |
| victory-metal (lib + integration) | ok (incl. 21 integration) |
| victory-shader (lib + bins/tests) | ok. 420 passed; 0 failed; 3 ignored (+ extras) |

Overall process exit: 0.

## What this does *not* do

- Does not run the game.
- Does not touch `../Native-Victory-arm64-recomp` (uncommitted work preserved there).
- Does not merge wt-437 / `pr/native-world` beyond what is already in `origin/main`.
