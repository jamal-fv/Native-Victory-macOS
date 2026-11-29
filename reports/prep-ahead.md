# Prep-ahead / burst commit: keep the GPU fed

Date: 2026-11-29  
Branch: `perf/prep-ahead-2` @ `9ce01187`  
Binary: `target-prepahead2-arm/aarch64-apple-darwin/release/victory` arm64 sha16 `adfa1fe72993e214`  
Device: Apple M3 Max

## Quoted baselines (not re-measured)

| source | wall | gpu | cbs | idle/span | notes |
|---|---:|---:|---:|---:|---|
| **994** (flush on) | 538.6 | 111.9 | 239 | **0.80** | short CBs; DVFS tax |
| **1010** (flush off) | 309 (last) | 101.7 | 57 | **0.65** (last) | fat CBs; residual idle |
| **600** | 282.5 | 95.5 | — | — | lock merge quote |

## 1. Idle breakdown (named)

| idle class | meter | meaning |
|---|---|---|
| Host prep between commits | `feed_gap` | wall between real `MTLCommandBuffer::commit` calls |
| Title dependency | `dep_stall` | held work that cannot promote/run (memory/fence wait) |
| GPU queue empty | `gpu_idle` / `gpu_idle_gaps` | gaps between Metal CB GPU intervals (merged) |

### Fractions (world `draws≥1500`, `wall<2000`)

| run | tip | idle/span | dep_stall | dep / idle | idle/gap | notes |
|---|---|---:|---:|---:|---:|---|
| 1031 | defer-all | **0.79** | 0.7 ms | **~0.2%** | ~7.5 ms | encode-all before any commit |
| **1040** last | lead+burst | **0.29** | 0.3 ms | **~0.3%** | ~2.0 ms | first CB immediate |

**CONFIRMED:** the residual after fat CBs is **host feed gaps**, not title waits. Genuine title dependency floor is `dep_stall` ≪ 1 ms (~0.3% of idle). Remaining idle after lead+burst is still host time **between** pump bursts (~2 ms/gap × ~44 gaps).

## 2. Change

| Commit | Class |
|---|---|
| `7c09662e` | `VICTORY_PREP_AHEAD`: burst defer + `feed_gap` / `dep_stall` / `burst_cbs` |
| `4009faad` | flush deferred CBs when pump stalls on a CPU-polled memory wait |
| `9ce01187` | **lead commit**: first CB of a burst commits immediately; tail defers then gapless flush |

Defer-all (1030/1031) inverted the feed: GPU idle for the whole encode window (1030 hung held-not-submitted; 1031 idle_frac **0.79**). Lead-commit starts the GPU while the host encodes the rest; the tail burst removes host gaps between those commits.

Tests: `gfx::owed_tests::commit_burst_feeds_lead_then_defers_tail`; `feed_ahead::tests::*`.

## 3. Measure

### Live runs (world filter)

| run | tip | n | wall | gpu | cbs | idle/span | gpu/cb | burst_cbs | dep_stall |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 994 (quoted) | flush on | 36 | 538.6 | 111.9 | 239 | 0.80 | 0.46 | — | — |
| 1010 last | flush off | 174 | **309** | **102.1** | 56 | **0.65** | 1.82 | — | — |
| 1031 last | defer-all | 30 | 538 | 112.8 | 60 | **0.79** | 1.86 | 60 | 0.7 |
| **1040** all | lead+burst | 371 | 327.6 | 212.2 | 57 | **0.34** | 3.72 | 19 | 0.4 |
| **1040** last | lead+burst | 186 | **312.5** | **226.2** | 56.5 | **0.29** | 4.00 | 21 | 0.3 |

Counts (draws / dispatches / cbs) match 1010 within noise (~4545 / ~4870 / ~57).

### What moved

- **idle_frac** 0.65 → **0.29** (last half): lead+burst closes in-pump commit gaps.
- **wall** ~309 → ~312: **flat** (still ≈ `gpu_span`).
- **gpu** 102 → **226**: former idle is filled with busy GPU time; busy ms did **not** fall toward 15–30. `kernel` 209 → 593; `cb_latency` 497 → 1978 (deeper queue).
- Remaining ~0.28 idle at ~2 ms/gap is still title-scale host gaps **between** pumps — prep is still under TITLE / between pump calls, not overlapped with GPU outside the lock.

### Pixel proof

| Gate | Result |
|---|---|
| Offline `--replay captures/world-522 --memory` | present **checked=320 ok=320** (BGRA rehash); draws_seen 1305334 passes_seen 96087 |
| Game `VICTORY_FRAME_DUMP=250` | **missed** — same `addr.rs` assert as 1010 before dump |

## 4. Honest floor

| Claim | Status |
|---|---|
| Host prep gaps dominate residual idle (not title deps) | **CONFIRMED** (`dep_stall` ~0.3% of idle) |
| Lead+burst cuts idle_frac | **CONFIRMED** 0.65 → 0.29 |
| Continuous feed → `gpu` → un-downclocked ~15–30 | **not observed** — `gpu` rose as idle fell; wall flat |
| Prep outside TITLE (next class) | **remaining** — needed to erase ~2 ms inter-pump gaps |

Title ordering floor that remains inside a pump: memory waits that force `flush_commit_burst` then re-promote (`dep_stall` + stall flush). That is milliseconds, not the 0.28 idle fraction.

## Final line

**CONFIRMED** idle breakdown (host `feed_gap` ≫ `dep_stall`); defer-all regresses; lead+burst → run **1040** idle_frac last **0.29** (from 1010 **0.65**), cbs **57**, draws ~unchanged, offline present **320/320**.  
**ASSUMED** deeper CB queue (`cb_latency`↑) is acceptable side-effect of burst tail.  
**BLOCKED** `gpu`↓ / `wall`↓ / idle→0 — busy ms filled the closed gaps instead of falling; remaining ~2 ms/gap needs prep **outside TITLE**; game dump blocked by `addr.rs` assert.
