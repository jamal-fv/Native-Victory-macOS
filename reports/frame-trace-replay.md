# Full-run trace + offline CPU / GPU / memory replay

Date: 2026-11-29  
Branch: `perf/frame-trace-replay`  
Base: `vibe/console-budget-footprint-639` @ `c634b25b`  
Device: Apple M3 Max

## Why

Every host/GPU/memory change was costing a 5.5-minute game run behind a shared lock.
Mandate: **capture once, then unlimited offline iteration with no game and no lock**.
Correctness (counts/pixels) came first; this revision makes the replay a **performance
model** with an honest absolute-vs-relative envelope.

## What landed

| Commit theme | Change |
|---|---|
| single-frame capture | `VICTORY_TRACE_FRAME` (`195b2b4a`) |
| single-frame replay | `--replay` through `submit_passes` (`815203c3`) |
| run capture | `VICTORY_TRACE_RUN` CPU/GPU/memory window (`0d2ea3ce`) |
| run replay modes | `--cpu` / `--gpu` / `--memory`, present hash, blob reuse (`59202a98`) |
| **GPU perf model** | execute-batched submit + Metal GPU timestamps (`78e0a2f4`) |
| exclude-pipe A/B | comma-separated `--exclude-pipe` (`follow-up`) |

## Offline loop

```bash
victory-metal --replay <dir> --gpu --frames 3700
victory-metal --replay <dir> --gpu --frames 3700 --exclude-pipe h1,h2,h3
victory-metal --replay <dir> --cpu
victory-metal --replay <dir> --memory
```

Baseline quotes (**do not re-measure**): run **441** wall 360.8 host 221.6 gpu 151.7;
run **404** wall 336 gpu 151.

Capture used for all offline numbers: `captures/world-522` (start 3600, count 320;
dispatches 1,019,304; draws 1,305,334; passes 96,087; dump_fraction 0.5547). No re-capture.

---

## 1. GPU model fix

**Bug:** offline `--gpu` called `submit_passes` + fence **once per dispatch** (~1199
submits/frame) and timed wall-clock waits → f3600 **605.7 ms** vs baseline **151.7**.

**Fix (`78e0a2f4`):**
- Split the command stream on capture execute boundaries (cmd run → pass markers).
- Group consecutive runnable dispatches into `Pass::Compute` batches (host-like).
- One `submit_passes` + one fence **per execute** (~16–17 submits/frame).
- `gpu_ms` = Metal `GPUStart`/`GPUEnd` (same counter as in-game `gpu=`), after a warmup round.
- Draw/blit/clear noted as `skipped_non_compute` (no RT/texture bytes in the dump).

| | submits | gpu_ms (f3600) |
|---|---|---|
| Old per-dispatch fence | 1199 | **605.7** |
| Batched execute submit | 17 | **~212** (still high — see absolute) |

---

## 2. Host-model verdict

In-game `host` ≈ `lock_held` (**221.6** on 441) = mirror + prep + sync/fence holds under TITLE.

| Offline **can** time | Offline **cannot** (needs guest + title pools) |
|---|---|
| root-arg VA remap | `mirror_ms` |
| consumed blob load + reuse | full `prep_ms` (heaps, draws, indirect) |
| PSO translate/create | lock_wait / guest / guest_host |
| encode CPU next to submit | residency / sync probe / timer pump |

Warm `--gpu` `host_ms` ≈ **1–2 ms**/frame vs 221.6. Absolute host/wall are **not** offline;
`--cpu` / warm host_ms are **relative A/B** for remap/blob/PSO only.

---

## 3. Envelope (absolute vs relative)

| Subsystem | Predicts | Tolerance | Gap |
|---|---|---|---|
| **GPU** | **Relative** deltas on runnable compute; **absolute ballpark** on quiet mid-window frames | A/B: quiet noise; absolute aim **25% or 2 ms** (~37.9 ms) around 151.7 | No heap/indirect/missing-shader (~⅔ of dispatches); no draw/blit/clear encode; f3600 runnable thread-mix overweights |
| **CPU/host** | **Relative** remap/blob/PSO only | A/B quiet noise | Not absolute vs 221.6 |
| **Memory** | **Absolute** present BGRA identity; blob reload A/B | bit-exact hash | Bytes outside consumed root views |
| **Wall** | **Not offline** | — | Needs guest + present |

### Quiet-box absolute GPU vs 151.7 (tol 37.9 ms)

| Frame | load₁ | offline gpu | Δ vs 151.7 | in tol? |
|---|---|---|---|---|
| 3600 | ~3.7–5.0 | **211–214** | +60 | **NO** — named skip-mix overweight |
| 3700 | ~4–5.5 | **108–128** | −24…−44 | **often YES** (e.g. 120.7 in-band) |
| 3800 | ~5.4 | **121** | −30.5 | **YES** (sample) |

**Named reason absolute is not guaranteed on every frame:** only the non-heap /
non-indirect / shader-present compute subset runs; render/blit/clear GPU work is absent.
Use mid-window frames for absolute ballpark; use any frame for **relative** A/B.

---

## 4. Predicted-vs-actual delta proof

**Change:** skip four fat compute pipes that offline can run:
`39ef10815cb825a0,a5c970cce63a623f,930673812f30c756,af1d4ced219adb29`.

### Offline (world-522 `--frames 3700`, batched GPU model)

| | gpu_ms | dispatches |
|---|---|---|
| A full | **127.840** | 1128 |
| B `--exclude-pipe` (four hashes) | **103.342** | 1124 |
| **Predicted Δ** | **−24.5 ms** | −4 |

### Game (quarantined `arm-fast.sh`, same arm64 `victory` binary)

| Run | env | last-64 gpu mean | median |
|---|---|---|---|
| **545** | default | **156.28** | 156.8 |
| **561** | `VICTORY_SKIP_PIPELINES=`(same four) | **135.91** | 136.5 |
| **Actual Δ** | | **−20.4 ms** | **−20.3 ms** |

Predicted −24.5 vs actual −20.4: **same sign, within ~4 ms (~17%)**. Loop is real for
compute-pipe GPU deltas the offline path can encode.

(Single-pipe skip `39ef…` alone was too small in-game vs inflated f3600 offline cost;
four-pipe set is the matched proof. `VICTORY_PASSES_PER_BUFFER=1` moved +7 offline /
+20 in-game — same sign, larger in-game because the game splits render/blit passes
offline cannot encode.)

---

## Correctness (still confirmed)

| Claim | Status |
|---|---|
| Counts draws/passes; dispatches+skips | **CONFIRMED** |
| Present offline full-BGRA rehash 320/320 | **CONFIRMED** |
| Blob-reuse host_ms A/B | **CONFIRMED** (4060 vs 4228) |

---

## Status

| Claim | Status |
|---|---|
| Batched GPU submit (execute fence, Metal timestamps) | **CONFIRMED** — 17 submits, 214 vs old 605.7 |
| Absolute gpu within 25%/2ms of 151.7 every frame | **NAMED GAP** — skip mix; mid-window often in-band, f3600 high |
| Host absolute vs 221.6 | **NAMED GAP** — mirror/prep/sync not offline; A/B only |
| Envelope table | **CONFIRMED** |
| Offline predicted Δ (4-pipe skip) | **CONFIRMED** −24.5 ms |
| Game actual Δ matching prediction | **CONFIRMED** −20.4 ms (runs 545→561) |
| Pixel regenerate from cmds alone | **BLOCKED** — needs draw/RT/texture state |
