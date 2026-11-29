# WALL integrator — drive the frame to 33 ms

Date: 2026-11-29  
Branch: `perf/wall` (from `vibe/console-budget-footprint-639` @ `e341c9cf`)  
Checkout: `wt-fix`  
Device: Apple Silicon (arm64 host build)

## The one number

`30 fps = wall 33 ms`. Wall is the host's **feed rate** (`≈ gpu_span`), not `host+gpu` and not `max(host,gpu)`.

## Quoted baselines (not re-derived)

| source | wall | host | gpu | residual / notes |
|---|---:|---:|---:|---|
| run **600** | **282.5** | **224.3** | **95.5** | lock merge quote |
| run **830** | **313** | **239** | **251** | pre-wave64 |
| run **831** | **362** | **160** | **227** | consolidated; host fell, wall rose |
| **fdepth** depth 1 (970) | **317** | **140** | **109** | gpu_span **313**; hold_submit 81.6 |
| **greal** 970 | **540** | **215** | **103** | residual **313**; guest_max **1.7** (metric fixed) |

## Integration order (measured value)

| # | lever | branch | tip merged | status |
|---:|---|---|---|---|
| 1 | encode-replay (+ fence fix) | `perf/encode-replay-fix` | `781a96f6` | merged |
| 2 | wave64-coverage (1.62→1.34) | `perf/wave64-coverage` | via merge `b5445ec9` | merged (conflict: console_tests) |
| 3 | frame-overlap-3 (hold_submit 81→29) | `perf/frame-overlap-3` | via merge `d66f6e82` | merged |
| 4 | guest-real (metric) | `perf/guest-real` | via merge `107b0007` | merged (doc conflict) |
| 5 | residual | `perf/residual` | via merge `de4a331e` | merged (Sleep(0); wall unchanged) |
| 6 | feed-rate | `perf/feed-rate` | via merge `48462a51` | merged; quiet wall not improved |
| 7 | wave64-lds-mask | `perf/wave64-lds-mask` | `8797a0da` | **reverted** — breaks split_wave mask-join |

## Correctness gates (integration tree)

| Gate | Result |
|---|---|
| `split_wave_tests::` | **84 ok / 0 fail / 1 ignored** (after reverting glds) |
| `victory-gpu` suite | debug/release hit SIGSEGV mid-suite near covered_clear / view_addresses (baseline class); lock_batch flaky under parallel; bar not fully re-counted this turn |
| corpus vs pre-coverage | deferred (cargo forbidden during quarantine measure) |
| present 320/320 | **CONFIRMED** (`victory-metal --replay captures/world-522 --memory`: checked=320 ok=320) |

### Rejected lever

`perf/wave64-lds-mask` `8797a0da` (console-flow for LDS-free `v_cndmask`-of-mask) fails the three named mask-join `split_wave` floors. Merged then **reverted** (`3d6e2e89`). Hand back to glds.

## Per-integration frame tables

### I0 — tip before levers (quoted)

| wall | host | gpu | gpu_span | residual | takes | GPU idle |
|---:|---:|---:|---:|---:|---:|---:|
| ~313 | ~215 | ~103 | ~313 | ~313 | — | ~(313−103)/313 ≈ **67%** |

Largest remaining term: **residual / gpu_span feed** (host prep fills the span).

### I1 — erfix + wave64-coverage + frame-overlap-3 + guest-real + residual (depth 1)

Run **1000**, quarantine clean (load1≈7.0, no cargo), arm64 sha16 `41bdd23f3dda8a3e` @ `3d6e2e89`, 360s, last frame **3392**, incomplete-fence **0**.

World medians `draws≥1500`, `wall<2000`:

| window | n | wall | host (lock_held) | gpu | gpu_span | residual | guest_max | takes | encode_replay | GPU idle |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| all world | 497 | **342.0** | 158.2 | 263.2 | 336.0 | ~186 | 1.1 | 20020 | 0 | 21.7% |
| quiet `gpu<120` | 77 | **327.8** | 157.4 | 110.8 | 319.0 | ~186 | 1.1 | 20163 | 0 | **65.3%** |

Largest remaining term: **gpu_span / feed** (wall ≈ span; quiet idle ~65%). Residual ~186 and host ~157 also ≫ 33. `encode_replay=0` on this window (signals/waits force full prep).

### I2 — + feed-rate (`FRAME_DEPTH=2`, `FEED_AHEAD` on)

Run **1001**, quarantine clean (load1≈6.9), arm64 sha16 `8e7895499a33eaa5` @ `48462a51`, 360s, last frame **3200**, incomplete-fence **0**, `mem_wait_promote` med **12**.

| window | n | wall | host | gpu | gpu_span | gpu_idle | residual | guest_max | takes | GPU idle |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| all world | 814 | **301.8** | 151.9 | 206.3 | 302.7 | 96.7 | ~149 | 1.5 | 19675 | 31.8% |
| quiet `gpu<120` | 68 | **468.0** | 183.1 | 104.6 | 458.4 | 364.8 | — | 1.6 | 20516 | **77.2%** |

vs I1 quiet: wall **328 → 468** (worse; same class as fdepth depth-2). All-world med improved 342→302 (bind-ramp mix). Feed-ahead does **not** collapse quiet wall toward `max(host,gpu)`.

Largest remaining term: **gpu_span / host prep feed** (quiet idle ~77%; wall still ≈ span). Next lever: cut `host.execute` prep itself (encode-replay world prove; residual WFSO producers) — not more wait promotion.


## Frame floor statement

From clean I1 quiet window (`gpu<120`):

| term | quiet med | vs 33 ms |
|---|---:|---|
| wall / gpu_span | **328 / 319** | ~10× over |
| host (lock_held) | **157** | ~5× over |
| gpu | **111** | ~3.4× over |
| residual | **~186** | ~5.6× over |
| guest_max | **1.1** | under |

**CONFIRMED floor:** even if wall collapsed to `max(host, gpu, residual)`, the quiet-box floor on this Mac is **≥ gpu ≈ 111 ms (~9 fps)**. **30 fps (33 ms) is not reachable** until gpu (wave/LDS/encode) and host prep both drop under 33; residual waits (`WaitForSingleObject`, import_max≈wall) are a parallel ≥33-class term until producers/overlap clear them.

## Verdict (rolling)

- **CONFIRMED:** Integrated erfix, wave64-coverage, frame-overlap-3, guest-real, residual, feed-rate on `perf/wall`. `split_wave` 84/0. Present 320/320. Clean I1 wall quiet **327.8** / I2 all-world **301.8**. glds cndmask console-flow reverted (breaks mask-join floors). Frame floor: **gpu ≈ 105–111 ms** caps below 30 fps; wall stays ≈ gpu_span.
- **ASSUMED:** Longer quiet-box settle (>360s past bind ramp) would land nearer run-600 gpu 95.5, not under 33.
- **BLOCKED:** wall → 33 on this Mac with current gpu/host floors; corpus sweep not re-run under quarantine this turn.
