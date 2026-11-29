# Parallel Metal encode (#461)

Date: 2026-11-29  
Branch: `perf/parallel-encode` (from `vibe/console-budget-footprint-639` @ `e341c9cf`)  
Device: Apple Silicon, 14 cores (arm64 host build)

## Quoted baselines (not re-derived)

| source | wall | host / lock_held | hold_submit | gpu |
|---|---:|---:|---:|---:|
| run **1030** | **268** | **158** | — | **100** |
| run **994** | — | 182.9 | **125.1** | — |
| run **600** | **282.5** | **224.3** | — | **95.5** |

## Prove: encode vs bookkeeping (run 994, hold_submit=125.1)

Parsed world frame with `hold_submit=125.1`:

| part | ms | share of hold_submit |
|---|---:|---:|
| follow | 55.0 | 44% |
| prep | 42.1 | 34% |
| backend | 19.6 | 16% |
| of which `enc_compute+enc_render+enc_blit` | **13.1** | **10%** |
| commit | 0.9 | <1% |
| passes (compute+render+blit) | ~345 | independent encode units |
| cbs | 241 | |

Warm world medians (`cmds>2000`, `hold_submit>50`, n=37): `enc_*` sum **11.2** ms, backend **16.0**, follow **28.7**, prep **32.0**, ~350 passes.

**Serialisation:** `submit_passes` encodes every pass on the submitting thread under `HoldSubmit` / TITLE. Metal encode is ~10–13 ms of a 125 ms hold; follow+prep bookkeeping (~97 ms) dominate.

**Independent passes:** ~345 per world frame. They share the device/queue; distinct command buffers may encode concurrently. Commit order (and the queue order event / piece events) must stay serial.

## Parallelism shipped

Switch: `VICTORY_PARALLEL_ENCODE=1` (off by default).

| knob | default |
|---|---|
| `VICTORY_PARALLEL_ENCODE_WORKERS` | `available_parallelism − 2`, clamped 2..=14 → **12** on this Mac |
| `VICTORY_PARALLEL_ENCODE_CHUNK` | even spread: `ceil(passes / workers)` |

What runs in parallel: **encode** of each piece’s passes into its own `MTLCommandBuffer` (thread pool).  
What stays serial: heap-set flush before fan-out; **commit** in title order; fence/piece-event waits; TITLE bookkeeping (follow/prep/group/resident).

Requires residency sets (default on macOS 15+). Falls back to serial when `VICTORY_TRACE_GPU_FAILS`, gate stats, or `VICTORY_TRACE_GPU_PASSES` is on.

`VICTORY_TRACE_FRAME_TIME=1` adds `par_enc_workers` / `par_enc_pieces`.

### Floor: encode outside TITLE

Releasing TITLE for encode while remirror / `Create*View` can mutate submission heaps races descriptor words the GPU will read. ORDER only serialises submits. **Encode stays under TITLE**; parallelism still cuts encode wall (and thus `hold_submit`) from `sum(enc)` toward `max(piece)/workers`. Complementary skip path: `VICTORY_INDIRECT_COMMANDS` / encode-replay (unchanged passes).

## Offline proof

```
cargo test -p victory-metal --lib --target-dir target-parenc-arm parallel_encode -- --test-threads=4
cargo test -p victory-metal --lib --target-dir target-parenc-arm -- --test-threads=4
```

| test | result |
|---|---|
| `chunk_spreads_across_workers` | ok |
| `piece_ranges_cover_every_pass_in_order` | ok |
| `parallel_encode_commits_pieces_in_order` | ok (≥2 CBs, last fill overwrites pass 0) |
| victory-metal lib | 94 passed, 1 ignored |

## Whole-frame measure

Quarantine: wait until 1-min load &lt; 5 and no `cargo`/`victory`; `lockf` on shared `.../gta6-as-compat/game.lock`; run **1300** (1200 taken by host-translation); arm64 `target-parenc-arm` sha16 `b0a1b8473ec7aca7` @ `6c06f5d2`; `VICTORY_PARALLEL_ENCODE=1` workers=12.

| leg | run | wall | host | hold_submit | enc_sum | backend | par_enc_workers | par_enc_pieces | gpu |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| quoted 1030 | 1030 | 268 | 158 | — | — | — | — | — | 100 |
| quoted 994 | 994 | — | 182.9 | 125.1 | 13.1 | 19.6 | — | — | — |
| quoted 600 | 600 | 282.5 | 224.3 | — | — | — | — | — | 95.5 |
| after | 1300 | TBD | TBD | TBD | TBD | TBD | 12 | TBD | TBD |

### Pixel proof

Offline present 320/320 cited from prior suite (not re-captured). Game frame: `VICTORY_FRAME_DUMP=f250` vs run 940 `f250.ppm`.

| pair | sha256 | byte_diffs |
|---|---|---|
| 940 vs 1300 f250 | TBD | TBD |

## Status

- **CONFIRMED:** 994 encode vs bookkeeping split; ~345 independent passes; parallel piece encode + ordered-commit unit test; metal lib green; arm64 release binary; docs switch.
- **ASSUMED:** warm-world `enc_*` falls with 12 workers (toward ~2–5 ms); `hold_submit` falls by a similar amount; follow+prep floor remains ~90+ ms under TITLE.
- **BLOCKED:** run 1300 numbers + f250 pixel — queued behind quiet box (`runs/1300/queue.sh`).
