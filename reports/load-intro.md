# Load / intro: page copies, BLAKE3, cold pipelines

Branch: `perf/load-intro` (from `perf/arm-gpu-attr`). Offline only; no game run.

## What blocks the load / intro (from the code + prior numbers)

| Term | Where | Numbers (prior measurements) | Still on the title frame? |
|---|---|---|---|
| Shader translation | `shader-prewarm` + `Shader::native` | Cold: ~21 600 shaders, ~640 CPU-s; log `shaders prewarmed n=…` | No (pool). Frame waits only inside `FrameBudget` (~10 s) then puts off (`glue::pipe`). |
| Metal library conversion | `pipeline-compile` via `within` | ≥20 ms lines only; warm hits are silent | Only while `compile_wait` budget remains; past it, 20 ms then put off. |
| Metal pipeline compile | `archive::compile_*` on `pipeline-compile` | Single pipelines up to ~2.5 s (task); cold world ~210 compute then ~800 render/mesh | Same as above (`Title::compile_wait` / `metal::within`). |
| Archive **add** + **serialize** | was on the compile path; serialize on `pipeline-archive` | Serialize ~0.5 s; old form: frame waited 21 writes ≈ 10 s | **Was yes** (compile thread did `add` under `changing`, blocked by save’s read lock). **Cut below.** |
| Host texture read/hash/detile | `textures::prepare` off TITLE lock | Load TRACE peak: ~1750 MiB/s batch window; thread-sum hash ~1 s; sample ~34 % in `compress_subtree_*` / `hash_many_neon` | Off the title lock; still steals CPU during load. |
| Title page copies | lifted title code (`memcpy` / string ops) | Same RCA window (~34 % with hash) | Yes — title threads. No host hook without an RVA. |

`cityhash.rs` is host-side CityHash64 for engine compact pipeline-state keys (`victory-game`), not the load hash path.

## Cut 1 — archive add off the compile / `within` waiter

**Cause.** `Archive::{render,mesh,compute}` compiled, then `add` under `changing` write, then returned. `save` holds `changing` read during `serializeToURL` (~0.5 s). A compile finishing during a save blocked on that write lock; `within` waited on the compile job → multi-second intro freezes.

**Change.** Queue Metal adds on the existing `pipeline-archive` thread. Compile path returns the PSO immediately after compile. Tests/drop `save()` flush with a barrier so the file still lands.

**Prediction.** Cold load/intro: no frame wait on archive serialize; `metal: pipeline archive written: … ms` stays on the archive thread only. Warm archive hits unchanged.

**Confirm (offline).** `cargo test -p victory-metal --lib archive::tests` — 4 ok (mesh kept across reopen; compute hit after flush).

## Cut 2 — host load copies: always clear `Watch::dirty` after a submission hash

**Cause.** Sample symbols for the ~34 % BLAKE3 share are the **host** blake3 crate (`compress_subtree_wide`, `hash_many_neon`), not lifted `f_*`. This tree already uses `ContentHash` for change detection. `sync_apply` seeded `seen` but only `dirty.remove` when `insert == Some(same hash)` — a **first** upload left `dirty` set → next prepare re-hashed unchanged (TRACE `unchanged`).

**Change.** Always `seen.insert` + `dirty.remove` after a submission’s whole read. Test: `submission_seen_clears_dirty_on_first_upload`.

**Prediction.** TRACE `unchanged → ~0` on stable post-upload seconds; busy-load off-lock hash ms down by the prior unchanged share (tens–low hundreds of ms/s thread-sum when the stream rewrites once). Title `memcpy` unchanged.

**Confirm (offline).** `cargo test -p victory-gpu` — 607 passed. Texture filter includes the new test and:

```
hash bench 16 MiB × 8: content=346 MiB/s blake3=1828 MiB/s
```

(Native arm64: blake3 NEON is faster; ContentHash stays for change-detection / Rosetta. The load cut is stopping **repeat** hashes, not beating NEON.)

## Lifted title BLAKE3 — not substituted

Searched `lift-arm64/game_scarlett_master` (BLAKE3 IV constants, `blake3` strings, export names) and `rt_host.c` / `rt.h`: **no** liftable hash entrypoint and no runtime hash call on the load path. Title page copies stay in lifted units. A `VICTORY_*` fast-hash switch would need a known RVA (or import) to patch the dispatch table; that was not found offline.

`rt_host.c` was **not** changed. **librt rebuild not required** for these cuts; **lifted units need not be recompiled**.

### librt rebuild command (when `rt_host.c` / `rt.h` *do* change)

```bash
LIFT="${VICTORY_LIFT_DIR:-/Users/jamalahmed/Desktop/Projects/gta6-as-compat/lift-arm64}"
# Prefer repo sources, then install into $LIFT/rt/
cp crates/victory-recomp/src/rt_host.c crates/victory-recomp/src/rt.h "$LIFT/rt/"
clang -arch arm64 -O2 -ffp-contract=off -mcpu=apple-m1 -DRT_TSO -DRT_MULTI -fPIC -shared \
  -o "$LIFT/rt/librt.dylib" "$LIFT/rt/rt_host.c" -Wl,-undefined,dynamic_lookup
```

Only `rt.h` ABI / call-shape changes force recompiling lifted `tu_*.c` units; a `rt_host.c`-only change does not.

## Run that confirms (offline)

```bash
export PATH="$(rustup run 1.98.1 rustc --print sysroot)/bin:$PATH"
cargo test -p victory-metal --lib archive::tests
cargo test -p victory-gpu
cargo test -p victory-platform
cargo test -p victory-recomp --lib
cargo test -p victory-rt --tests   # see BLOCKED note
```

Game confirm (not run here): headless load with `VICTORY_TRACE_TEXTURE_SYNC=1`; expect lower `unchanged` / hash ms; no multi-second gaps aligned with `pipeline archive written`.

## Verdict

- **CONFIRMED**
  - Archive tests: 4 passed (add/flush off compile path).
  - `victory-gpu`: 607 passed; `submission_seen_clears_dirty_on_first_upload` ok; hash bench line above.
  - `victory-platform`: ok; `victory-recomp --lib`: 15 ok.
- **ASSUMED**
  - Live TRACE `unchanged` and intro present-rate move as predicted (no game run).
  - Title memcpy remains a large share of the load window until an RVA hook exists.
- **BLOCKED**
  - Title lifted BLAKE3 substitute: no hash call site / IV in lift tree → no `VICTORY_*` switch.
  - `cargo test -p victory-recomp` integration tests: pre-existing `FuncIn` missing field `entries` (clean tip, unrelated).
  - `victory-rt --test hle`: `lifted_code_calls_the_real_hle_on_arm64` assert `0 == 3` (pre-existing on tip; we did not touch rt).
