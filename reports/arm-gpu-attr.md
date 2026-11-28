# Port GPU-pass attribution onto arm64 (`perf/arm-gpu-attr`)

Date: 2026-11-28  
Branch: `perf/arm-gpu-attr` (from `perf/arm-parallel` @ `f696a569`)  
Tip: `51c04d2f`  
Binary: `target/release/victory` arm64  
SHA-256: `350bba34007c910d5447c4cf7f789762e770afd508923fcbd93b3b28a53cd633`

## Why

Rosetta RCA (`rca/gpu-passes`, `rca/shader-cost`, `rca/fat-cb`) already attributes GPU time per
pass under `VICTORY_TRACE_GPU_PASSES`. The arm64 host (`parity/final` + CPU levers) had none of
that instrumentation, so arm could not be measured the same way. This branch ports attribution
only; it does not run the game.

## `commit_piece` decision

**Keep the arm host signature and semantics; add only `pass_ids` for attribution.**

| Host | Signature |
|---|---|
| Arm (`perf/arm-parallel`) | `fn commit_piece(...) -> std::sync::Arc<Owed>` |
| RCA (`rca/gpu-passes`) | `fn commit_piece(..., pass_ids: Vec<u32>)` → `()` |
| **This branch** | `fn commit_piece(..., pass_ids: Vec<u32>) -> std::sync::Arc<Owed>` |

### Reasoning

Arm’s `submit_passes` needs the returned `Arc<Owed>` as `piece_owed` so that when `next_piece`
fails after a mid-submission piece has already committed, it can
`piece_owed.attach_refund(refund)` for refused fills that must still land in GPU order (#80).
The RCA instrumented host returned `()` and never used that refund path the same way.

Wholesale-taking RCA’s `gfx.rs` would drop that return and break the arm refund path.
Wholesale-keeping arm’s file would omit `pass_ids` / `gpu_passes::{attach,completed}` and leave
attribution unhooked on split pieces.

Resolved call site:

```rust
let pass_ids = std::mem::take(&mut cb_passes);
let piece_owed = self.commit_piece(queue, &cb, owed, piece, tinfo, pass_ids);
```

Dense heap / `frame_time` / `Owed` recovery / piece-event ordering are unchanged. Attribution
hooks (`open` / `cancel` / `attach` / `completed` / one-pass-per-buffer when the env is set)
are additive and idle unless `VICTORY_TRACE_GPU_PASSES=1`.

## Port list

| Commit | Origin | How |
|---|---|---|
| `ae01c594` ← `3c36537b` | `rca/gpu-passes` | Cherry-pick; conflict only in `commit_piece` call + signature (resolved as above). Adds `gpu_passes.rs`, wires `lib.rs`, `glue::present` → `gpu_passes::report()`, docs. |
| `b2a97608` ← `3ffdc7c7` | `rca/shader-cost` | Cherry-pick clean. Compute labels by shader hash (`tpg=` / `groups=`); `name_pipeline` / `name_render_pipeline` also record when the trace is on. |
| `87339214` ← `5c87d4fd` | between shader-cost and fat-cb | Cherry-pick clean. Multi-pipe top-3 labels include `tpg=` / `groups=` (needed for fat-CB RCA parity). |
| `51c04d2f` (from `98c9f97a`) | `rca/fat-cb` | **Manual port of the uncapped dump only.** `log_all_pipes` + `append_pipe` in `gpu_passes.rs`, one call from `pass_label` in `gfx.rs`, docs. **Left behind:** ICB per-command binds, `--cost --uav-tex`, `icb.rs` / `cost.rs` / `tests/resources.rs` changes — those are not attribution. |

## Host markers after port

```
$ rg -c rewound crates/victory-metal/src/metal.rs
3

$ ls crates/victory-metal/src/{frame_time,dense,gpu_passes}.rs crates/victory-gpu/src/native/entries.rs
crates/victory-gpu/src/native/entries.rs
crates/victory-metal/src/dense.rs
crates/victory-metal/src/frame_time.rs
crates/victory-metal/src/gpu_passes.rs
```

## Prove

```
export PATH="/opt/homebrew/bin:$HOME/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin:$PATH"
cargo build --release -p victory -j 6
# Finished `release` profile [optimized + debuginfo] target(s) in 15.72s
# target/release/victory: Mach-O 64-bit executable arm64

cargo test -p victory-metal -p victory-gpu -p victory-platform -p victory-hle -- --test-threads=4
# victory-hle:     605 passed; 0 failed; 15 ignored
# victory-gpu:     301 passed; 0 failed; 1 ignored (+ 2 filtered unit targets ok)
# victory-metal:    76 passed; 0 failed; 1 ignored  (includes gpu_passes::* tests)
# victory-metal integration: 3+9+15+23 passed
# victory-platform: 10 + 12 passed
# 0 failed across the run
```

Behaviour remains off unless `VICTORY_TRACE_GPU_PASSES=1`. Game was not run.

## How to measure arm next

Same as Rosetta RCA: headless run with `VICTORY_TRACE_GPU_PASSES=1` (and usually
`VICTORY_TRACE_FRAME_TIME=1`), then compare `gpu passes:` / `gpu pass pipes:` lines against
the Rosetta RCA reports. Absolute `total_gpu` can inflate under one-pass-per-buffer; kind
shares and top labels are the signal.
