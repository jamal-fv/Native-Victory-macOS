# Prove 258 triage (next-000258.log)

Binary: `target-next/release/victory` sha16 `cb7c0e3cfb19b61b` (2026-11-26 23:52). Env: `runs/victory-manual.env` (workers=4, `METAL_RESIDENCY_SETS=0`).

| # | Issue | Verdict | Action |
|---|-------|---------|--------|
| A | DStorage `status entry is still pending` ×1904 | FIX NOW (env) | `victory-manual.env` now `VICTORY_DSTORAGE_WORKERS=6` (was 4 on prove). Pending during archive load is expected; workers=4 stretches polls. Deeper scheduler redesign PARK. |
| B | Intro 6–12 fps cliffs with `METAL_RESIDENCY_SETS=0` | FIX NOW (env) | `victory-manual.env` now `unset VICTORY_METAL_RESIDENCY_SETS` (36 GiB → heap sets). Prove forced `=0` → useResource-per-encoder cliffs. Re-force `=0` only under jetsam. |
| C | Refused shaders ×720 (vertex hashes ×60) | PARK | Translator limits: descriptor dword1 mask/merge, lane-mask joins, LDS/cross-lane after wave split, plus ~49 XPC compile interrupts. Needs prologue/shader research + MSC stability. |
| D | `upload_texture skipped: D32FloatS8` ×5 | FIX NOW (code) | Prove binary predated watch exclusion path used at sync. Strengthened `realize`/`jobs` depth filters; soft-skip already in tree as belt-and-suspenders. Ported origin/main test. |
| E | Rectangle-list without fourth corner | FIX NOW (code) | Drift from `origin/main`: described `Pipe::Render` kept `rect=true`. Now resets `rect=false` → `Topology::Triangles` + normal draw. Test ported. |

Indirect rectangle-list drops remain PARK (need record rewrite for fourth corner).

## Patches applied this turn

- `crates/victory-gpu/src/native/glue.rs`: described rect-list → `rect=false` / Triangles (origin/main parity); `install_test_render_pipeline` for tests.
- `crates/victory-gpu/src/native/textures.rs`: stronger depth skip in `realize` + `jobs` (DXGI numbers / `DEPTH_STENCIL` flag).
- `crates/victory-gpu/src/native/texture_tests.rs`: ported `depth_textures_are_not_*` + `described_rectangle_list_*`.
- `crates/victory-metal/src/metal.rs`: `PassSubmission { label: None }` so compute submit matches backend struct (unrelated WIP compile gap).
- `runs/victory-manual.env`: already has workers=6 + unset residency (prove used workers=4 + SET=0).

## Test status

Side-build `cargo check/test -p victory-gpu` blocked by pre-existing WIP drift (SamplerDesc `min_mag`, `BlitOp::TextureCopy`, shader compile-wait fields, etc.). Patches themselves match origin/main for E; D filters are additive. Re-test after the WIP tree compiles.
