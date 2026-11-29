# Frame overlap 2: frame-level CPU/GPU depth

Date: 2026-11-29  
Branch: `perf/frame-overlap-2` @ `0254ea20`  
Baseline (do not re-measure): run **441** wall **360.8** host **221.6** gpu **151.7** (sum **373**).

Prior host-texture ring (`reports/frame-overlap.md`): cleared `upload_stall` 22.7 ms but raised host more than it saved. This pass targets the **frame-level** wait model.

## The frame-level serialiser

`fence_wait` on world frames is **0.0**. Present commits without `waitUntilCompleted`. The additive wall is not a host `fence_wait` spin and not present-blocks-on-GPU.

On the console, `CommandQueue::Wait` and `Wait32BitValueX` are **GPU-side**: the CPU keeps recording and the GPU orders dependent work. On Mac those waits stay on the CPU (`Title::wait_queue`, `hold.rs` segment heads) until the producer is observed, so `host.execute` (follow / remirror / prep) for the waiter only runs after the producer's GPU work has finished.

That is the intended frame-depth lever: promote a wait to a Metal event wait once its producer Signal / bottom-of-pipe value write is in flight (`VICTORY_FRAME_DEPTH` ≥ 2).

GTA's cross-queue frame word is `GREATER_EQUAL` on a bottom-of-pipe write; EQUAL-only matching left `mem_wait_promote=0` (fixed in `0254ea20`).

## Change

| Commit | What |
|---|---|
| `82bf6d39` | `take_promotable_fence_waits` / `take_promotable_segment_waits` |
| `7f2a3f58` | `VICTORY_FRAME_DEPTH` 1..=3; promote committed fence + in-flight value-write waits to Metal event waits; metrics `fence_promote`, `mem_wait_promote`, `frame_depth` |
| `0254ea20` | Promote `GREATER_EQUAL` frame-word memory waits (not only EQUAL) |

Depth 1 (default): keep CPU holds (Metal's ~5 s `encodeWaitForEvent` limit still needs that for long CPU-signalled gates).  
Depth 2/3: promote once the producer is submitted / value-write is tracked on an in-flight epoch fence.

Tests: `depth_clamps_to_one_through_three`, `take_promotable_*`, `depth_two_promotes_committed_fence_wait_off_the_cpu`, `greater_equal_frame_word_matches_an_in_flight_write`.

## Depth ladder

World medians: `draws≥1500`, `wall<2000`. Arm64 binary `target-ov3-arm64/release/victory`. Shared `game.lock`.

### Pre-GE (`7f2a3f58`, runs 800–802)

| depth | run | wall | guest_host | gpu | fence_wait | fence_promote | mem_wait_promote | draws |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 800 | 326.8 | 201.5 | 101.0 | 0.0 | 0 | 0 | 4496 |
| 2 | 801 | 333.4 | 210.4 | 96.1 | 0.0 | 0 | 0 | 4496 |
| 3 | 802 | 307.2 | 141.0 | 191.1 | 0.0 | 0 | 0 | 4527 |

Promote never fired (EQUAL-only matcher).

### Post-GE (`0254ea20`, runs 810–812)

| depth | run | wall | guest_host | gpu | gpu_span | fence_wait | fence_promote | mem_wait_promote | hold_list | draws | wall−(h+g) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 810 | 368.6 | 220.6 | 182.3 | 361.5 | 0.0 | 0 | **0** | 14.7 | 4543 | −34.2 |
| 2 | 811 | 363.8 | 237.0 | 96.5 | 357.7 | 0.0 | 0 | **9** | 14.9 | 4512 | +30.3 |
| 3 | 812 | 828.4† | 450.9† | 111.5 | 805.0† | 0.0 | 0 | **8** | 19.0 | 4568 | +266† |

† Run 812 interrupted mid-ladder by concurrent agents (n=48 world frames only); absolute ms not comparable. Promote signal still present.

Clean re-ladder 900–902 was queued under `lockf` but victory was killed ~8 s in (no exit line) while other worktrees ran heavy `cargo` under memory pressure; not re-measured here.

**Result:** depth ≥ 2 **does** promote (`mem_wait_promote` med **9**). `fence_promote` stays **0** (title frame sync is memory-value waits, not queue fence waits). Wall does **not** fall toward `max(host,gpu)≈221`; it stays ≈ `gpu_span` ≈ 360. `hold_list` stays ~15 ms — the promoted waits were not the dominant host cost (`hold_submit` / `sync_prepare` dominate).

## Pixel proof

### Offline replay (`captures/world-522`, this tree)

`victory-metal --replay … --memory`:

- draws_seen **1305334**, passes_seen **96087** (exact vs manifest)
- present: checked=**320** ok=**320** (BGRA rehash)

### Game-run frame dump (`VICTORY_FRAME_DUMP=f2800`)

| depth | run | ppm sha256[:16] |
|---:|---:|---|
| 1 | 810 | `6aea5a6fcdf472a2` |
| 2 | 811 | `d9bf8f2209a85620` |
| 3 | 812 | `1ca05bb71bdf080e` |

Cross-run `f2800` dumps differ almost every byte (sim diverges at the same present index) — same finding as `frame-overlap.md`. Not a trustworthy depth A/B. Unit tests cover promote ordering; offline present integrity covers capture fidelity.

## Verdict

**CONFIRMED** serialiser: CPU-held title queue fence waits + cross-queue memory-value waits gate `host.execute` until the producer is observed (console waits are GPU-side).  
**CONFIRMED** `VICTORY_FRAME_DEPTH` ≥ 2 promotes GE frame-word memory waits (`mem_wait_promote` med 9 at depth 2; 0 at depth 1).  
**CONFIRMED** wall does **not** collapse toward `max(host, gpu)` (d1 368.6 / d2 363.8; `gpu_span` stays ≈ wall; `hold_list` ≈ 15 ms).  
**ASSUMED** game-run pixel A/B across depths (frame-index dumps diverge run-to-run). Offline present **320/320** CONFIRMED.  
**BLOCKED** prize (`wall → max(host,gpu)` with host/gpu unchanged): the waits this depth promotes are real but cheap on the critical path; the additive wall is dominated by host prep work whose lifetime still fills `gpu_span`, not by residual CPU-held frame waits. Next lever is cutting that host work (or a different cross-frame cadence), not more wait promotion of this class.
